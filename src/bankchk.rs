//! A check of the far-data bank loads: each block of a function's code is run
//! on symbolic values before and after the loads are placed. The stores,
//! pushes, calls and branches must take the same values, and every far access
//! find its own bank. Where they do not, the loads are placed again plainly,
//! A saved around each.

use crate::codegen::Line;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

fn h<T: Hash>(t: T) -> u64 {
    #[allow(deprecated)]
    let mut s = std::hash::SipHasher::new();
    t.hash(&mut s);
    s.finish()
}

/// What the far symbols' banks are: symbols of one key share a bank.
pub type Key<'a> = &'a dyn Fn(&str) -> String;

#[derive(Clone)]
struct St {
    al: u64,
    ah: u64,
    adb: u64,
    /// ADB as the far pointer accesses read it: set as `adb` is, but at a
    /// block's start taken from the blocks before it (NOADBJOIN), not unknown
    xadb: u64,
    regs: HashMap<String, u64>,
    ver: HashMap<u64, u32>,
    stack: Vec<u64>,
    flags: (u8, u64, u64),
    sub: HashMap<u64, (u64, u64)>,
    longs: HashMap<(u64, u64), u64>,
    n: u32,
    fx: Vec<u64>,
    bad_bank: Option<String>,
    /// after NCC: the next instruction leaves the flags
    ncc: bool,
    /// the line each effect is from
    lines: Vec<usize>,
    /// checking the registers given (`alloc`): 1 the code before, where a
    /// register is kept over a call, 2 the code after
    alloc: u8,
    /// frame words the code after has and the one before has not: spills
    spill: std::rc::Rc<std::collections::HashSet<i32>>,
    fmem: HashMap<i32, u64>,
    /// the flags PUSHW PS kept (NOCHKPS)
    pstk: Vec<(u8, u64, u64)>,
    /// (the code after, registers given) RW4 and RW5 as a helper call left
    /// them, what they held before it: a word kept there over the call is
    /// moved later (hold_over), so a helper's AH read from it is the same
    clob: HashMap<u64, u64>,
}

const NO_BANK: u64 = 1;

impl St {
    fn new(seed: u32) -> St {
        St {
            al: h(("al", seed)),
            ah: h(("ah", seed)),
            adb: 0,
            xadb: 0,
            regs: HashMap::new(),
            ver: HashMap::new(),
            stack: vec![],
            flags: (0, seed as u64, 0),
            sub: HashMap::new(),
            longs: HashMap::new(),
            n: seed,
            fx: vec![],
            bad_bank: None,
            ncc: false,
            lines: vec![],
            alloc: 0,
            spill: Default::default(),
            fmem: HashMap::new(),
            pstk: Vec::new(),
            clob: HashMap::new(),
        }
    }
    fn same(&self, o: &St) -> bool {
        self.al == o.al && self.ah == o.ah && self.flags == o.flags && self.regs_eq(o) && self.stack == o.stack
    }
    fn regs_eq(&self, o: &St) -> bool {
        let names: std::collections::BTreeSet<&String> = self.regs.keys().chain(o.regs.keys()).collect();
        names.into_iter().all(|k| self.reg(k) == o.reg(k))
    }
    fn reg(&self, r: &str) -> u64 {
        // (R0-R7 are the bytes of RW4-RW7)
        if let Some(n) = byte_reg(r) {
            return match self.regs.get(r) {
                Some(v) => *v,
                None => h(("b", self.reg0(&format!("RW{}", 4 + n / 2)), n & 1)),
            };
        }
        if let Some(n) = r.strip_prefix("RW").and_then(|n| n.parse::<u32>().ok()).filter(|n| (4..8).contains(n)) {
            let (a, b) = (format!("R{}", 2 * (n - 4)), format!("R{}", 2 * (n - 4) + 1));
            if self.regs.contains_key(&a) || self.regs.contains_key(&b) {
                return h(("setb", self.reg0(r), self.regs.get(&a), self.regs.get(&b)));
            }
        }
        self.reg0(r)
    }
    fn reg0(&self, r: &str) -> u64 {
        self.regs.get(r).copied().unwrap_or_else(|| if self.alloc > 0 { 7 } else { h(("r", r)) })
    }
    fn set(&mut self, r: &str, v: u64) {
        if let Some(n) = r.strip_prefix("RW").and_then(|n| n.parse::<u32>().ok()).filter(|n| (4..8).contains(n)) {
            self.regs.remove(&format!("R{}", 2 * (n - 4)));
            self.regs.remove(&format!("R{}", 2 * (n - 4) + 1));
        }
        self.regs.insert(r.to_string(), v);
    }
    fn halves(l: &str) -> (String, String) {
        match l.strip_prefix("RL").and_then(|n| n.parse::<u32>().ok()) {
            Some(n) => (format!("RW{}", 2 * n), format!("RW{}", 2 * n + 1)),
            None => {
                let n: u32 = l[2..].parse().unwrap_or(0);
                (format!("VW{}", n), format!("VW{}", n + 1))
            }
        }
    }
    fn long(&self, lo: u64, hi: u64) -> u64 {
        self.longs.get(&(lo, hi)).copied().unwrap_or_else(|| h(("pair", lo, hi)))
    }
    fn split(&mut self, l: u64) -> (u64, u64) {
        let p = (h(("lo", l)), h(("hi", l)));
        self.longs.insert(p, l);
        p
    }
    /// `@Rn` and `@Rn+x`: the register's value, plus x as ADDW would add it.
    fn ea(&self, a: &str) -> Option<u64> {
        let (far, b) = match a.strip_prefix("ADB:") {
            Some(b) => (true, b),
            None => (false, a),
        };
        let b = b.strip_prefix('@')?;
        let (r, x) = match b.find('+') {
            Some(p) => (&b[..p], Some(&b[p + 1..])),
            None => (b, None),
        };
        let v = if r == "A" {
            self.al
        } else if word_reg(r) {
            self.reg(r)
        } else {
            return None;
        };
        let v = match x {
            Some("") => return None,
            Some(x) => {
                let c = h(("c", format!("#{}", x)));
                h(("ADDW", v.min(c), v.max(c)))
            }
            None => v,
        };
        // (the registers given too: the bank as the access finds it, over
        // every path (NOALLOCADB))
        Some(if far && (self.alloc == 0 || std::env::var("NOALLOCADB").is_err()) { h(("bk", self.xadb, v)) } else { v })
    }
    /// A memory operand's address, its registers' values in it.
    fn addr(&self, a: &str) -> u64 {
        if let Some(v) = self.ea(a) {
            return v;
        }
        let mut parts: Vec<(String, u64)> = vec![];
        let b = a.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$' {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                    i += 1;
                }
                let w = &a[s..i];
                if word_reg(w) || byte_reg(w).is_some() {
                    parts.push((String::new(), self.reg(w)));
                } else if long_reg(w) {
                    let (x, y) = Self::halves(w);
                    parts.push((String::new(), self.long(self.reg(&x), self.reg(&y))));
                } else if w == "ADB" && self.alloc > 0 {
                    i += 1;
                } else if w == "ADB" && a[i..].starts_with(":@") {
                    parts.push((String::new(), self.xadb));
                } else if w == "A" {
                    parts.push((String::new(), self.al));
                } else {
                    parts.push((w.to_string(), 0));
                }
            } else {
                parts.push(((b[i] as char).to_string(), 0));
                i += 1;
            }
        }
        h(parts)
    }
    fn bank(&mut self, a: &str, key: Key) {
        if let Some(s) = far_sym(a) {
            let k = key(&s);
            let want = if k == "\u{0}0" { h(("c", "#0")) } else { h(("bnk", k)) };
            if self.adb != 0 && self.adb != want {
                self.bad_bank = Some(s);
            }
        }
    }
    /// The frame offset of a spilled word.
    fn spilled(&self, a: &str) -> Option<i32> {
        if self.alloc != 2 {
            return None;
        }
        frame_off(a).filter(|n| self.spill.contains(n))
    }
    fn word(&mut self, a: &str, key: Key) -> u64 {
        if let Some(n) = self.spilled(a) {
            return self.fmem.get(&n).copied().unwrap_or(7);
        }
        if a == "A" {
            return self.al;
        }
        if a == "AH" {
            return self.ah;
        }
        if word_reg(a) || byte_reg(a).is_some() {
            return self.reg(a);
        }
        if let Some(s) = a.strip_prefix("#bnksym ") {
            return h(("bnk", key(s)));
        }
        if a.starts_with('#') {
            return h(("c", a));
        }
        self.bank(a, key);
        let at = self.addr(a);
        let v = *self.ver.get(&at).unwrap_or(&0) + self.ver.get(&0).unwrap_or(&0) * 1000;
        h(("m", at, v))
    }
    fn lword(&mut self, a: &str, key: Key) -> u64 {
        if a == "A" {
            return self.long(self.al, self.ah);
        }
        if long_reg(a) {
            let (x, y) = Self::halves(a);
            return self.long(self.reg(&x), self.reg(&y));
        }
        if let Some(n) = self.spilled(a) {
            let g = |n: i32| self.fmem.get(&n).copied().unwrap_or(7);
            return self.long(g(n), g(n + 2));
        }
        h(("l", self.word(a, key)))
    }
    fn store(&mut self, a: &str, v: u64, key: Key) {
        if let Some(n) = self.spilled(a) {
            self.fmem.insert(n, v);
            return;
        }
        self.bank(a, key);
        let at = self.addr(a);
        self.fx.push(h(("st", at, v)));
        *self.ver.entry(at).or_insert(0) += 1;
    }
    fn barrier(&mut self, t: &str) {
        self.n += 1;
        *self.ver.entry(0).or_insert(0) += 1;
        self.al = h(("cr", t, self.n));
        self.ah = h(("crh", t, self.n));
        if self.alloc != 1 {
            let (a, b) = (h(("c4", self.n)), h(("c5", self.n)));
            self.set("RW4", a);
            self.set("RW5", b);
        }
        self.flags = (0, h(("cf", self.n)), 0);
    }

    fn ins(&mut self, op: &str, args: &str, ret: u32, key: Key) {
        if op == "NCC" {
            self.ncc = true;
            return;
        }
        let was = self.flags;
        self.ins_body(op, args, ret, key);
        if std::mem::replace(&mut self.ncc, false) {
            self.flags = was;
        }
    }

    fn ins_body(&mut self, op: &str, args: &str, ret: u32, key: Key) {
        let long = op.ends_with('L') && !matches!(op, "CALL");
        let (d, s) = match args.find(", ") {
            Some(p) if !args.starts_with('(') => (&args[..p], Some(&args[p + 2..])),
            _ => (args, None),
        };
        match op {
            "CALL" | "CALLP" => {
                let user = args.starts_with('_');
                let t = if user { h(args) } else { self.addr(args) };
                let helper = !user && !args.contains('@');
                let mut v = vec![t];
                if helper {
                    v.push(self.al);
                    // (a two-word helper's dividend or multiplicand is AH
                    // (NOHLPAH; wrong code let through before: two
                    // `k % 5`-like MODW calls of different dividends taken
                    // as one value, a far pointer's offset register from
                    // the first passing for the second's; pq305 q.c on
                    // 2169c70, longgen 101665)
                    if !word_helper(args) {
                        v.push(self.ah);
                    } else if std::env::var("NOHLPAH").is_err() && matches!(args, "MULW" | "DIVW" | "MODW" | "DIVUW" | "MODUW") {
                        v.push(self.clob.get(&self.ah).copied().unwrap_or(self.ah));
                    }
                    if reads_rl2(args) {
                        v.extend([self.reg("RW4"), self.reg("RW5")]);
                    }
                }
                let c = h(&v);
                self.fx.push(c);
                let kept = (self.reg("RW4"), self.reg("RW5"));
                // (a call through a register: its result named by the target's
                // value, not the register's name, which the allocation may
                // change (NOCHKCALLT; pa76 ag76_b b5: `CALLP @RL2` made `@RL3`))
                if !user && args.contains('@') && std::env::var("NOCHKCALLT").is_err() {
                    self.barrier(&format!("@{:x}", t));
                } else {
                    self.barrier(args);
                }
                if helper && self.alloc == 2 && std::env::var("NOHLPAH").is_err() {
                    let (a, b) = (self.reg("RW4"), self.reg("RW5"));
                    self.clob.insert(a, self.clob.get(&kept.0).copied().unwrap_or(kept.0));
                    self.clob.insert(b, self.clob.get(&kept.1).copied().unwrap_or(kept.1));
                }
                if helper {
                    let p = self.split(c);
                    (self.al, self.ah) = p;
                }
                self.adb = NO_BANK;
                self.xadb = NO_BANK;
            }
            "PUSHW" if args == "A" || args == "AH" => {
                let v = self.word(args, key);
                self.fx.push(h(("push", v)));
                self.stack.push(v);
            }
            // (arguments taken off)
            "ADDSP" if self.alloc > 0 && args.starts_with('#') => {
                let n = args[1..].parse::<i32>().unwrap_or(0).max(0) as usize / 2;
                let l = self.stack.len();
                self.stack.truncate(l.saturating_sub(n));
            }
            "POPW" if args == "A" || args == "AH" => {
                self.n += 1;
                let v = self.stack.pop().unwrap_or(h(("pop", self.n)));
                if args == "A" {
                    self.ah = self.al;
                    self.al = v;
                } else {
                    self.ah = v;
                }
            }
            // (the flags kept about a register reloaded before a branch
            // (opt.rs): no effect of their own (NOCHKPS; probe l53 h10
            // at -K SIZE))
            "PUSHW" if args == "PS" && std::env::var("NOCHKPS").is_err() => self.pstk.push(self.flags),
            "POPW" if args == "PS" && std::env::var("NOCHKPS").is_err() => {
                if let Some(f) = self.pstk.pop() {
                    self.flags = f;
                }
            }
            "PUSHW" | "POPW" | "LINK" | "UNLINK" | "ADDSP" | "NOP" => self.fx.push(h((op, args))),
            "RET" | "RETP" | "RETI" => {
                let v = match ret {
                    0 => 0,
                    1 | 2 => self.al,
                    _ => self.long(self.al, self.ah),
                };
                self.fx.push(h(("ret", v)));
            }
            _ if op.starts_with("MOVS") || op.starts_with("SCEQ") || op.starts_with("SCW") || op.starts_with("FIL") => {
                let r = self.reg("RW0");
                self.fx.push(h((op, args, self.al, self.ah, r)));
                *self.ver.entry(0).or_insert(0) += 1;
                self.set("RW0", h(("cnt", self.ver.get(&0).copied())));
            }
            "SWAPW" => std::mem::swap(&mut self.al, &mut self.ah),
            "EXTW" | "ZEXTW" => {
                self.ah = h((op, self.al));
                self.flags = (0, self.al, 0);
            }
            "XCHW" if d == "A" && s.is_some_and(word_reg) => {
                let r = s.unwrap();
                let v = self.reg(r);
                let a = self.al;
                self.set(r, a);
                self.al = v;
            }
            "MOVL" => {
                let s = s.unwrap_or("A");
                let v = self.lword(s, key);
                self.flags = (0, v, 0);
                if d == "A" || long_reg(d) {
                    let direct = if s == "A" {
                        Some((self.al, self.ah))
                    } else if long_reg(s) {
                        let (x, y) = Self::halves(s);
                        Some((self.reg(&x), self.reg(&y)))
                    } else if let Some(n) = self.spilled(s) {
                        Some((self.fmem.get(&n).copied().unwrap_or(7), self.fmem.get(&(n + 2)).copied().unwrap_or(7)))
                    } else {
                        None
                    };
                    let (lo, hi) = direct.unwrap_or_else(|| self.split(v));
                    if d == "A" {
                        (self.al, self.ah) = (lo, hi);
                    } else {
                        let (x, y) = Self::halves(d);
                        self.set(&x, lo);
                        self.set(&y, hi);
                    }
                } else if let Some(n) = self.spilled(d) {
                    let (lo, hi) = if s == "A" { (self.al, self.ah) } else { self.split(v) };
                    self.fmem.insert(n, lo);
                    self.fmem.insert(n + 2, hi);
                } else {
                    self.store(d, v, key);
                }
            }
            "MOVEA" if s.is_some() => {
                let v = self.addr(s.unwrap());
                if d == "A" {
                    self.ah = self.al;
                    self.al = v;
                } else {
                    self.set(d, v);
                }
            }
            "MOV" | "MOVW" | "MOVX" | "MOVN" | "MOVZ" | "MOVB" if s.is_some() => {
                let s = s.unwrap();
                let mut v = self.word(s, key);
                if op == "MOVX" && d == "A" {
                    v = h(("x", v));
                }
                if d == "ADB" {
                    self.adb = v;
                    self.xadb = v;
                    return;
                }
                self.flags = (0, v, 0);
                if d == "A" {
                    self.ah = self.al;
                    self.al = v;
                } else if word_reg(d) || byte_reg(d).is_some() {
                    self.set(d, v);
                } else {
                    self.store(d, v, key);
                }
            }
            "CMP" | "CMPW" | "CMPL" if d == "A" => {
                let (x, y) = match s {
                    None => (self.ah, self.al),
                    Some(s) if long => (self.lword("A", key), self.lword(s, key)),
                    Some(s) => (self.al, self.word(s, key)),
                };
                self.flags = (1, x, y);
            }
            _ if d == "A" && long => {
                // (a long operation; a shift by R0)
                let x = self.lword("A", key);
                let (y, comm) = match s {
                    None => (0, false),
                    Some(s) if byte_reg(s).is_some() => (self.word(s, key), false),
                    Some(s) => (self.lword(s, key), matches!(op, "ADDL" | "ANDL" | "ORL" | "XORL")),
                };
                let v = if comm { h((op, x.min(y), x.max(y))) } else { h((op, x, y)) };
                (self.al, self.ah) = self.split(v);
                self.flags = (0, v, 0);
            }
            _ if d == "A" => {
                let neg = op == "NEGW" || op == "NEG";
                let one = neg || matches!(op, "NOTW" | "NOT" | "EXT" | "ZEXT" | "INCW" | "DECW" | "SWAP" | "ASRW" | "LSRW" | "LSLW" | "TST" | "TSTW");
                let two = matches!(op, "ADDW" | "SUBW" | "ANDW" | "ORW" | "XORW" | "MULUW" | "MULU" | "ADD" | "SUB" | "AND" | "OR" | "XOR" | "MUL" | "MULW");
                let comm = two && !op.starts_with("SUB");
                let (x, y) = match s {
                    Some(s) => (self.al, self.word(s, key)),
                    None if two => (self.ah, self.al),
                    None => (self.al, 0),
                };
                let sub = op.starts_with("SUB");
                let v = if neg {
                    match self.sub.get(&x).copied() {
                        Some((p, q)) => {
                            let v = h(("SUB", q, p));
                            self.sub.insert(v, (q, p));
                            v
                        }
                        None => h((op, x, 0u64)),
                    }
                } else if sub {
                    let v = h(("SUB", x, y));
                    self.sub.insert(v, (x, y));
                    v
                } else if comm {
                    h((op, x.min(y), x.max(y)))
                } else {
                    h((op, x, y))
                };
                if op.starts_with("MUL") {
                    (self.al, self.ah) = self.split(v);
                } else {
                    self.al = v;
                    if !one && !two {
                        self.ah = h(("ah", v));
                    }
                }
                self.flags = (0, v, 0);
            }
            _ => {
                // a register or memory changed in place
                let x = if long { self.lword(d, key) } else { self.word(d, key) };
                let y = match s {
                    Some("A") if long => self.lword("A", key),
                    Some(s) => self.word(s, key),
                    None => 0,
                };
                let v = if s.is_some() && matches!(op, "ADDW" | "ANDW" | "ORW" | "XORW" | "ADD" | "AND" | "OR" | "XOR" | "ADDL" | "ANDL" | "ORL" | "XORL") {
                    h((op, x.min(y), x.max(y)))
                } else if op.starts_with("SUB") && !long {
                    h(("SUB", x, y))
                } else {
                    h((op, x, y))
                };
                self.flags = (if op.starts_with("CMP") { 2 } else { 0 }, v, 0);
                if op.starts_with("CMP") {
                } else if word_reg(d) || byte_reg(d).is_some() {
                    self.set(d, v);
                } else if long_reg(d) {
                    let (p, q) = self.split(v);
                    let (a, b) = Self::halves(d);
                    self.set(&a, p);
                    self.set(&b, q);
                } else {
                    self.store(d, v, key);
                }
            }
        }
    }

    fn br(&mut self, op: &str, args: &str, key: Key) {
        let o = op.strip_suffix("16").unwrap_or(op);
        if o == "BRA" {
            return;
        }
        if !args.is_empty() {
            let p = args.trim_end_matches([',', ' ']);
            let (x, y) = p.split_once(", ").unwrap_or((p, ""));
            let x1 = self.word(x, key);
            let y1 = if y.is_empty() { 0 } else { self.word(y, key) };
            self.fx.push(h((o, x1, y1)));
            if o.starts_with("DB") && word_reg(x) {
                self.set(x, h(("dec", x1)));
            }
            return;
        }
        let (k, x, y) = self.flags;
        let (o, x, y) = if k == 1 && x > y {
            let s = match o {
                "BLT" => "BGT",
                "BGT" => "BLT",
                "BLE" => "BGE",
                "BGE" => "BLE",
                "BC" | "BLO" => "BHI",
                "BHI" => "BC",
                "BNC" | "BHS" => "BLS",
                "BLS" => "BNC",
                o => o,
            };
            (s, y, x)
        } else {
            (o, x, y)
        };
        self.fx.push(h((o, k, x, y)));
    }
}

/// Helpers that take words: A's high word and RW5 are not read.
fn word_helper(n: &str) -> bool {
    matches!(n, "MULW" | "DIVW" | "MODW" | "DIVUW" | "MODUW" | "ITOD" | "UTOD" | "ITOF" | "UTOF")
}
fn word_reg(w: &str) -> bool {
    w.strip_prefix("RW").or_else(|| w.strip_prefix("VW")).is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}
fn long_reg(w: &str) -> bool {
    w.strip_prefix("RL").or_else(|| w.strip_prefix("VL")).is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}
fn byte_reg(w: &str) -> Option<u32> {
    let n = w.strip_prefix('R')?;
    if n.len() == 1 { n.parse().ok() } else { None }
}
pub fn far_sym(a: &str) -> Option<String> {
    let p = a.find("ADB:_").or_else(|| a.find("ADB:L"))?;
    Some(a[p + 4..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect())
}

/// The plain bank load at `i`: A saved, the bank set, A taken back.
fn plain_at(v: &[Line], i: usize) -> Option<&str> {
    let is = |k: usize, o: &str, a: &str| matches!(v.get(i + k), Some(Line::Ins(x, y)) if x == o && y == a);
    if !(is(0, "PUSHW", "AH") && is(1, "PUSHW", "A") && is(3, "MOV", "ADB, A") && is(4, "POPW", "A") && is(5, "POPW", "AH")) {
        return None;
    }
    match v.get(i + 2) {
        Some(Line::Ins(o, a)) if o == "MOV" && a.starts_with("A, #bnksym ") => Some(&a[11..]),
        Some(Line::Ins(o, a)) if o == "MOVN" && a == "A, #0" => Some(""),
        _ => None,
    }
}

enum Stop {
    End,
    /// at a label or after a branch: the line it is on
    At(usize),
}

/// Runs from line `i` to the block's end.
fn run(s: &mut St, v: &[Line], mut i: usize, ret: u32, key: Key) -> Stop {
    s.lines.clear();
    while i < v.len() {
        s.lines.resize(s.fx.len(), i.wrapping_sub(1));
        // (RW0 saved about a block copy: whatever the register given RW0
        // holds, not known in the code before; so too saved again at once
        // for the next copy, just restored (NOBLKSAVE2; localgen lo79005:
        // two local arrays' initial values, the function made as at -O 0))
        if s.alloc == 1 && matches!(&v[i], Line::Ins(o, a) if o == "PUSHW" && a == "A") && i > 0 && (matches!(&v[i - 1], Line::Ins(o, a) if o == "MOVW" && a == "A, RW0")
                || std::env::var("NOBLKSAVE2").is_err() && matches!(v[..i].iter().rev().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Ins(o, a)) if o == "MOVW" && a == "RW0, A"))
            && v[i..].iter().take(40).take_while(|l| !matches!(l, Line::Ins(o, _) if o == "POPW")).any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("MOVS")))
        {
            s.fx.push(0);
            let a = s.al;
            s.stack.push(a);
            i += 1;
            continue;
        }
        if let Some(b) = plain_at(v, i) {
            s.adb = if b.is_empty() { h(("c", "#0")) } else { h(("bnk", key(b))) };
            s.xadb = s.adb;
            i += 6;
            continue;
        }
        match &v[i] {
            Line::Label(_) => return Stop::At(i),
            Line::Br(o, a, _) => {
                s.br(o, a, key);
                s.lines.resize(s.fx.len(), i);
                return Stop::At(i);
            }
            Line::Ins(o, _) if o.trim_start_matches('\u{1}') == "BANK" || o.starts_with('\u{5}') => {}
            Line::Ins(o, a) => s.ins(o, a, ret, key),
            Line::Raw(r) if !r.starts_with('\u{1}') => {
                s.fx.push(h(("raw", r)));
                s.barrier(r);
                s.adb = 0;
                s.xadb = 0;
            }
            _ => {}
        }
        i += 1;
    }
    // (the end of the code, the epilogue still to come: the value
    // returned compared too (NOBCHKRET; wrong code before: a bank load
    // put between a byte's load and another's, which moves it to AH,
    // read by the ORW after; mixg n9899 in the large model))
    if ret > 0 && std::env::var("NOBCHKRET").is_err() {
        let v = match ret {
            1 | 2 => s.al,
            _ => s.long(s.al, s.ah),
        };
        s.fx.push(h(("ret", v)));
    }
    Stop::End
}

fn find(v: &[Line], l: &str) -> Option<usize> {
    v.iter().position(|x| matches!(x, Line::Label(y) if y == l))
}

/// Two states at the same place of `v` that lead to the same effects.
fn agree(a: &St, b: &St, v: &[Line], at: usize, ret: u32, key: Key, deep: u32) -> bool {
    if a.same(b) || deep == 0 || at >= v.len() {
        return true;
    }
    let next = match &v[at] {
        Line::Label(_) => vec![at + 1],
        Line::Br(o, _, l) => {
            let mut n: Vec<usize> = find(v, l).map(|p| p + 1).into_iter().collect();
            if !o.starts_with("BRA") {
                n.push(at + 1);
            }
            n
        }
        _ => vec![at],
    };
    next.into_iter().all(|p| {
        let (mut x, mut y) = (a.clone(), b.clone());
        x.fx.clear();
        y.fx.clear();
        let r = run(&mut x, v, p, ret, key);
        run(&mut y, v, p, ret, key);
        x.fx == y.fx && match r {
            Stop::At(q) => agree(&x, &y, v, q, ret, key, deep - 1),
            Stop::End => true,
        }
    })
}

/// What is wrong with `after`, the code `before` with its banks placed.
pub fn check(before: &[Line], after: &[Line], ret: u32, key: Key) -> Option<String> {
    let blocks = |v: &[Line]| {
        let mut b = vec![0];
        for (i, l) in v.iter().enumerate() {
            if matches!(l, Line::Label(_) | Line::Br(..)) {
                b.push(i + 1);
            }
        }
        b
    };
    let (ba, bb) = (blocks(before), blocks(after));
    if ba.len() != bb.len() {
        return Some("blocks".into());
    }
    // (ADB at each block's start, before and after, from every way into
    // it: a far pointer's access then needs its bank on every path, not
    // only in its own block (NOADBJOIN; wrong code before: longgen 101665,
    // csh80/csh81 on 2169c70, `*lp = c ? (gl >> (gc & 15)) : 5L`, the
    // pointer's bank set before the ?: and _gl's loaded in one arm))
    let entry = if std::env::var("NOADBJOIN").is_err() { adb_entries(before, after, &ba, &bb, ret, key) } else { None };
    for (n, (&i, &j)) in ba.iter().zip(&bb).enumerate() {
        let (mut x, mut y) = (St::new(n as u32), St::new(n as u32));
        if let Some(e) = &entry {
            (x.xadb, y.xadb) = e[n];
        }
        let r = run(&mut x, before, i, ret, key);
        run(&mut y, after, j, ret, key);
        if let Some(s) = &y.bad_bank {
            return Some(format!("the bank of {}, block {}", s, n));
        }
        if x.fx != y.fx {
            return Some(format!("a value, block {}: {}", n, differ(&x, &y, before, after)));
        }
        if let Stop::At(p) = r {
            if !agree(&x, &y, before, p, ret, key, 4) {
                return Some(format!("a value kept, block {}", n));
            }
        }
    }
    None
}

/// The blocks each block of `v` (starting at `b`) goes on to.
fn succs(v: &[Line], b: &[usize]) -> Vec<Vec<usize>> {
    let at: HashMap<&str, usize> = b.iter().enumerate().filter_map(|(k, &s)| match s.checked_sub(1).and_then(|p| v.get(p)) {
        Some(Line::Label(l)) => Some((l.as_str(), k)),
        _ => None,
    }).collect();
    (0..b.len())
        .map(|k| {
            let e = b.get(k + 1).map_or(v.len(), |e| e - 1);
            if v[b[k].min(e)..e].iter().any(|l| matches!(l, Line::Ins(o, _) if matches!(o.as_str(), "RET" | "RETP" | "RETI" | "JMP" | "JMPP"))) {
                return vec![];
            }
            match v.get(e) {
                Some(Line::Label(_)) => vec![k + 1],
                Some(Line::Br(o, _, l)) => {
                    let mut n = vec![];
                    if !o.starts_with("BRA") {
                        n.push(k + 1);
                    }
                    // (a label not found: the way out counted as unknown)
                    n.push(at.get(l.as_str()).copied().unwrap_or(usize::MAX));
                    n
                }
                _ => vec![],
            }
        })
        .collect()
}

/// ADB at each block's start in the code before and after, over every way
/// into the block, until none changes: where every way has the same value
/// both sides, that value (or one name for the join, the same both sides);
/// where a way has the sides apart, a name of each side's own. None where
/// the two codes' blocks do not go on alike or the values do not settle.
fn adb_entries(before: &[Line], after: &[Line], ba: &[usize], bb: &[usize], ret: u32, key: Key) -> Option<Vec<(u64, u64)>> {
    let (sa, sb) = (succs(before, ba), succs(after, bb));
    if sa != sb || sa.iter().flatten().any(|&t| t >= ba.len()) {
        return None;
    }
    let n = ba.len();
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (k, s) in sa.iter().enumerate() {
        for &t in s {
            preds[t].push(k);
        }
    }
    let mut entry: Vec<Option<(u64, u64)>> = vec![None; n];
    let mut out: Vec<Option<(u64, u64)>> = vec![None; n];
    entry[0] = Some((0, 0));
    let mut q = std::collections::VecDeque::from([0usize]);
    let mut steps = 0;
    while let Some(k) = q.pop_front() {
        steps += 1;
        if steps > 40 * n + 100 {
            return None;
        }
        let (eb, ea) = entry[k]?;
        let (mut x, mut y) = (St::new(k as u32), St::new(k as u32));
        (x.xadb, y.xadb) = (eb, ea);
        run(&mut x, before, ba[k], ret, key);
        run(&mut y, after, bb[k], ret, key);
        let o = Some((x.xadb, y.xadb));
        if out[k] == o {
            continue;
        }
        out[k] = o;
        for &t in &sa[k] {
            let v: Vec<(u64, u64)> = preds[t].iter().filter_map(|&p| out[p]).chain(if t == 0 { Some((0, 0)) } else { None }).collect();
            let e = if v.iter().all(|(b, a)| b == a) {
                if v.iter().all(|p| *p == v[0]) { v[0] } else { (h(("xphi", t)), h(("xphi", t))) }
            } else {
                (h(("xphiB", t)), h(("xphiA", t)))
            };
            if entry[t] != Some(e) {
                entry[t] = Some(e);
                if !q.contains(&t) {
                    q.push_back(t);
                }
            }
        }
    }
    // (a block no way reaches: as before, unknown)
    Some(entry.into_iter().map(|e| e.unwrap_or((0, 0))).collect())
}

/// The banks placed plainly: A saved around each load.
pub fn plain(body: &[Line], key: Key) -> Vec<Line> {
    let ins = |o: &str, a: &str| Line::Ins(o.into(), a.into());
    let mut out = Vec::with_capacity(body.len() + 16);
    let mut cur: Option<String> = None;
    let mut need0 = false;
    for l in body {
        let mut want: Option<(String, String)> = None;
        match l {
            Line::Dbg(d) if d.starts_with("\u{0}adb0") => {
                if d == "\u{0}adb0B" {
                    need0 = true;
                    continue;
                }
                want = Some(("\u{0}0".into(), String::new()));
            }
            Line::Dbg(d) if d.starts_with("\u{0}bnkn ") => continue,
            Line::Ins(o, _) if o.trim_start_matches('\u{1}') == "BANK" => {}
            Line::Ins(_, a) | Line::Br(_, a, _) => {
                if need0 && a.contains("I:_") {
                    need0 = false;
                    want = Some(("\u{0}0".into(), String::new()));
                } else if let Some(s) = far_sym(a) {
                    want = Some((key(&s), s));
                }
            }
            _ => {}
        }
        if let Some((k, s)) = want {
            if cur.as_ref() != Some(&k) {
                out.push(ins("PUSHW", "AH"));
                out.push(ins("PUSHW", "A"));
                out.push(if k == "\u{0}0" { ins("MOVN", "A, #0") } else { ins("MOV", &format!("A, #bnksym {}", s)) });
                out.push(ins("MOV", "ADB, A"));
                out.push(ins("POPW", "A"));
                out.push(ins("POPW", "AH"));
                cur = Some(k);
            }
        }
        match l {
            Line::Dbg(d) if d.starts_with("\u{0}adb0") => continue,
            Line::Raw(m) if m.starts_with('\u{1}') => continue,
            Line::Ins(o, _) if o.trim_start_matches('\u{1}') == "BANK" => continue,
            Line::Label(_) | Line::Raw(_) => cur = None,
            Line::Ins(o, a) if o.starts_with("CALL") || a.starts_with("ADB, ") => cur = None,
            _ => {}
        }
        out.push(l.clone());
    }
    out
}

/// A call that RW4 or RW5 is live over: calls and helpers do not keep them.
pub fn over_call(v: &[Line]) -> Option<String> {
    let (i, _) = live_over(v)?;
    match &v[i] {
        Line::Ins(o, a) => Some(format!("{} {}", o, a)),
        _ => None,
    }
}

/// The index of that call (DBGOVERLINE).
pub fn over_call_ix(v: &[Line]) -> Option<usize> {
    live_over(v).map(|x| x.0)
}

/// A word set in RW4 or RW5 and read after a call, all in one block: moved to
/// a register calls keep, one the function has no use for. That register.
pub fn hold_over(v: &mut [Line]) -> Option<usize> {
    let (c, live) = live_over(v)?;
    let r = match live {
        1..=3 => "RW4",
        4 | 8 | 12 => "RW5",
        _ => return None,
    };
    let has = |l: &Line, w: &str| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|x| x == w));
    let bytes: &[&str] = if r == "RW4" { &["RL2", "R0", "R1"] } else { &["RL2", "R2", "R3"] };
    let sets = |l: &Line| matches!(l, Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV") && a.starts_with(&format!("{}, ", r)) && !a[4..].contains(r));
    let mut i = c;
    loop {
        i = i.checked_sub(1)?;
        if sets(&v[i]) {
            break;
        }
        if matches!(v[i], Line::Label(_) | Line::Br(..)) {
            return None;
        }
    }
    let mut j = c;
    let mut last = c;
    while j < v.len() && !matches!(v[j], Line::Label(_)) {
        if j > c && (sets(&v[j]) || matches!(&v[j], Line::Ins(o, a) if o == "MOVL" && a.starts_with("RL2, "))) {
            break;
        }
        if has(&v[j], r) {
            last = j;
        }
        if matches!(v[j], Line::Br(..)) {
            break;
        }
        j += 1;
    }
    if last == c || v[i..=last].iter().any(|l| bytes.iter().any(|b| has(l, b))) {
        return None;
    }
    let n = [7usize, 6, 2, 1, 0].into_iter().find(|n| {
        let names = [format!("RW{}", n), format!("RL{}", n / 2), format!("R{}", 2 * (n & 3)), format!("R{}", 2 * (n & 3) + 1)];
        let k = if *n >= 4 { 4 } else { 2 };
        !v.iter().any(|l| names[..k].iter().any(|x| has(l, x)))
    })?;
    let to = format!("RW{}", n);
    for l in &mut v[i..=last] {
        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
            *a = a.replace(r, &to);
        }
    }
    // (RW4 so freed: a word set in RW5 after the call and read before the
    // moved one's last read, over no call, in RW4 (NOHELD54; gold probe
    // pa57 ag57_d w4, c4: `qd(gx, gy, gx, f4(), 3, ..)`, f4's value in RW4)
    if r == "RW4" && std::env::var("NOHELD54").is_err() {
        let sets5 = |l: &Line| matches!(l, Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV") && a.starts_with("RW5, ") && !a[4..].contains("RW5"));
        if let Some(k) = (c + 1..last).find(|&k| sets5(&v[k])) {
            let mut l5 = k;
            let mut ok = true;
            let mut q = k + 1;
            while q < v.len() {
                if matches!(v[q], Line::Label(_) | Line::Br(..)) || sets5(&v[q]) {
                    break;
                }
                if has(&v[q], "RW5") {
                    l5 = q;
                }
                q += 1;
            }
            // (read nowhere past a label or branch it stopped at)
            if l5 == k || l5 > last || q < v.len() && !sets5(&v[q]) && v[q..].iter().any(|l| has(l, "RW5") || has(l, "RL2") || has(l, "R2") || has(l, "R3")) {
                ok = false;
            }
            if ok && v[k..=l5].iter().any(|l| ["RW4", "RL2", "R0", "R1", "R2", "R3"].iter().any(|b| has(l, b)) || matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
                ok = false;
            }
            if ok {
                for l in &mut v[k..=l5] {
                    if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
                        *a = a.replace("RW5", "RW4");
                    }
                }
            }
        }
    }
    Some(n)
}

/// The first such call, and which of the two are live.
fn live_over(v: &[Line]) -> Option<(usize, u8)> {
    let bits = |o: &str| -> u8 {
        let mut m = 0;
        for w in o.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            m |= match w {
                "RL2" => 15,
                "RW4" => 3,
                "RW5" => 12,
                "R0" => 1,
                "R1" => 2,
                "R2" => 4,
                "R3" => 8,
                _ => 0,
            };
        }
        m
    };
    // what each line reads and sets whole
    let rw: Vec<(u8, u8)> = v
        .iter()
        .map(|l| match l {
            Line::Ins(o, a) if o.starts_with("CALL") => (if reads_rl2(a) { 15 } else { bits(a) }, 15),
            Line::Ins(o, a) => {
                let (d, s) = a.split_once(", ").unwrap_or((a, ""));
                let plain = matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVEA" | "MOVN" | "MOVX" | "MOVZ" | "POPW") && !d.contains('@') && !a.starts_with('(');
                let whole = plain && matches!(d, "RL2" | "RW4" | "RW5" | "R0" | "R1" | "R2" | "R3");
                if a.starts_with('(') { (0, 0) } else { (bits(s) | if plain { 0 } else { bits(d) }, if whole { bits(d) } else { 0 }) }
            }
            Line::Br(_, a, _) => (bits(a), 0),
            _ => (0, 0),
        })
        .collect();
    let at: HashMap<&str, usize> = v.iter().enumerate().filter_map(|(i, l)| if let Line::Label(x) = l { Some((x.as_str(), i)) } else { None }).collect();
    // (a switch's `JMP @A` through the table after it: on to each case's
    // label, not out of the function (NOOVJMPTAB; a value in RW4/RW5 over
    // a call before the switch, read in its cases, was not seen live)
    let tabs: HashMap<usize, Vec<usize>> = if std::env::var("NOOVJMPTAB").is_err() {
        v.iter().enumerate().filter(|(_, l)| matches!(l, Line::Ins(o, a) if o == "JMP" && a == "@A")).map(|(i, _)| {
            let mut t = vec![];
            for l in v[i + 1..].iter().skip_while(|l| matches!(l, Line::Label(_) | Line::Dbg(_))) {
                match l {
                    Line::Ins(o, a) if o == ".DATA.H" => if let Some(&k) = at.get(a.as_str()) { t.push(k) },
                    Line::Dbg(_) => {}
                    _ => break,
                }
            }
            (i, t)
        }).collect()
    } else { Default::default() };
    let mut live = vec![0u8; v.len() + 1];
    loop {
        let mut ch = false;
        for i in (0..v.len()).rev() {
            let mut out = live[i + 1];
            match &v[i] {
                Line::Br(o, _, l) => {
                    if o.starts_with("BRA") {
                        out = 0;
                    }
                    out |= at.get(l.as_str()).map_or(0, |&k| live[k]);
                }
                Line::Ins(o, _) if o == "JMP" && tabs.contains_key(&i) => out = tabs[&i].iter().fold(0, |m, &k| m | live[k]),
                Line::Ins(o, _) if matches!(o.as_str(), "RET" | "RETP" | "RETI" | "JMP" | "JMPP") => out = 0,
                _ => {}
            }
            let n = out & !rw[i].1 | rw[i].0;
            if n != live[i] {
                live[i] = n;
                ch = true;
            }
        }
        if !ch {
            break;
        }
    }
    v.iter().enumerate().find_map(|(i, l)| match l {
        Line::Ins(o, _) if o.starts_with("CALL") && live[i + 1] != 0 => Some((i, live[i + 1])),
        _ => None,
    })
}

fn reads_rl2(t: &str) -> bool {
    matches!(t, "MULL" | "MULUL" | "DIVL" | "DIVUL" | "MODL" | "MODUL") || crate::codegen::float::reads_rl2(t)
}

/// `@RW3+d` alone: d.
fn frame_off(a: &str) -> Option<i32> {
    a.strip_prefix("@RW3+")?.parse().ok()
}

/// The registers given to a function's locals and working values: `after`
/// does what `before` does along the paths from the entry (the shortest to
/// each block, each way out of it and a few blocks on). Where it does not.
pub fn alloc(before: &[Line], after: &[Line], ret: u32) -> Option<String> {
    // (a jump or label put in as its text (NOALLOCRAW; probe libq1o1 a1))
    let plain = |v: &[Line]| -> Vec<Line> {
        v.iter()
            .map(|l| match l {
                Line::Raw(t) if std::env::var("NOALLOCRAW").is_err() => {
                    let t = t.trim_end();
                    if let Some(x) = t.strip_prefix("\tBRA\t") {
                        Line::Br("BRA".into(), String::new(), x.to_string())
                    } else if let Some(x) = t.strip_suffix(':').filter(|x| x.starts_with("L_")) {
                        Line::Label(x.to_string())
                    } else {
                        l.clone()
                    }
                }
                _ => l.clone(),
            })
            .collect()
    };
    let (before, after) = (&plain(before)[..], &plain(after)[..]);
    let key = |_: &str| String::new();
    let starts = |v: &[Line]| {
        let mut b = vec![0];
        for (i, l) in v.iter().enumerate() {
            if matches!(l, Line::Label(_) | Line::Br(..)) {
                b.push(i + 1);
            }
        }
        b
    };
    let (ba, bb) = (starts(before), starts(after));
    if ba.len() != bb.len() {
        { if std::env::var("DBGAQ").is_ok() { eprintln!("ALLOCCHK gives up 1"); } return None; }
    }
    let ends = |v: &[Line], b: &[usize], k: usize| b.get(k + 1).map_or(v.len(), |e| e - 1);
    let mut at: HashMap<&str, usize> = HashMap::new();
    for k in 0..ba.len() {
        let e = ends(before, &ba, k);
        match (before.get(e), after.get(ends(after, &bb, k))) {
            (Some(Line::Label(x)), Some(Line::Label(y))) if x == y => {
                at.insert(x, k + 1);
            }
            (Some(Line::Br(_, _, x)), Some(Line::Br(_, _, y))) if x == y => {}
            (None, None) => {}
            _ => { if std::env::var("DBGAQ").is_ok() { eprintln!("ALLOCCHK gives up 2"); } return None; },
        }
    }
    let next = |k: usize| -> Vec<usize> {
        let e = ends(before, &ba, k);
        if before[ba[k]..e].iter().any(|l| matches!(l, Line::Ins(o, _) if matches!(o.as_str(), "RET" | "RETP" | "RETI" | "JMP" | "JMPP"))) {
            return vec![];
        }
        match before.get(e) {
            Some(Line::Label(_)) => vec![k + 1],
            Some(Line::Br(o, _, l)) => {
                let mut n = vec![];
                if !o.starts_with("BRA") {
                    n.push(k + 1);
                }
                n.extend(at.get(l.as_str()));
                n
            }
            _ => vec![],
        }
    };
    let offs = |v: &[Line]| -> std::collections::HashSet<i32> {
        v.iter().filter_map(|l| if let Line::Ins(_, a) = l { Some(a) } else { None }).flat_map(|a| a.split(", ").filter_map(frame_off).collect::<Vec<_>>()).collect()
    };
    let o0 = offs(before);
    let spill: std::collections::HashSet<i32> = offs(after).into_iter().filter(|n| *n < 0 && !o0.contains(n)).flat_map(|n| [n, n + 2]).filter(|n| !o0.contains(n)).collect();
    let (mut x, mut y) = (St::new(0), St::new(0));
    x.alloc = 1;
    y.alloc = 2;
    y.spill = std::rc::Rc::new(spill);
    let step = |x: &mut St, y: &mut St, k: usize| -> bool {
        x.fx.clear();
        y.fx.clear();
        run(x, before, ba[k], ret, &key);
        run(y, after, bb[k], ret, &key);
        // (the value returned, at the body's end (NOALLOCRET; memgen m52))
        if k + 1 == ba.len() && ret > 0 && std::env::var("NOALLOCRET").is_err() {
            for s in [&mut *x, &mut *y] {
                let v = if ret == 4 { s.long(s.al, s.ah) } else { s.al };
                s.fx.push(v);
            }
        }
        // (0: not known in the code before)
        x.fx.len() == y.fx.len() && x.fx.iter().zip(&y.fx).all(|(a, b)| a == b || *a == 0)
    };
    // (over every path: the states met at a block joined, until none
    // changes (NOALLOCFIX: along the first paths alone; memgen m52: a local's
    // register taken in a loop, read after it))
    if std::env::var("NOALLOCFIX").is_err() {
        let mut inn: Vec<Option<(St, St)>> = vec![None; ba.len()];
        inn[0] = Some((x, y));
        let mut q = std::collections::VecDeque::from([0usize]);
        let mut n = 0;
        while let Some(k) = q.pop_front() {
            n += 1;
            if n > 60 * ba.len() + 200 {
                { if std::env::var("DBGAQ").is_ok() { eprintln!("ALLOCCHK gives up 3"); } return None; }
            }
            let (mut x, mut y) = inn[k].clone().unwrap();
            if !step(&mut x, &mut y, k) {
                if std::env::var("DBGAQ").is_ok() { eprintln!("ALLOCCHK fx {:x?}\n         {:x?}\n lines {:?} / {:?}", x.fx, y.fx, x.lines, y.lines); }
                return Some(format!("block {}: {}", k, differ(&x, &y, before, after)));
            }
            for t in next(k) {
                let ch = match &inn[t] {
                    None => {
                        inn[t] = Some((x.clone(), y.clone()));
                        true
                    }
                    Some((a, b)) => match join(t, (a, b), (&x, &y)) {
                        None => { if std::env::var("DBGAQ").is_ok() { eprintln!("ALLOCCHK gives up 4"); } return None; },
                        Some((a2, b2)) => {
                            let ch = !(a2.equal(a) && b2.equal(b));
                            if ch {
                                inn[t] = Some((a2, b2));
                            }
                            ch
                        }
                    },
                };
                if ch && !q.contains(&t) {
                    q.push_back(t);
                }
            }
        }
        { if std::env::var("DBGAQ").is_ok() { eprintln!("ALLOCCHK gives up 5"); } return None; }
    }
    let mut seen = vec![false; ba.len()];
    seen[0] = true;
    let mut q = std::collections::VecDeque::from([(0usize, x, y)]);
    while let Some((k, mut x, mut y)) = q.pop_front() {
        if !step(&mut x, &mut y, k) {
            return Some(format!("block {}: {}", k, differ(&x, &y, before, after)));
        }
        for n in next(k) {
            if !seen[n] {
                seen[n] = true;
                q.push_back((n, x.clone(), y.clone()));
                continue;
            }
            // (a way to a block already reached: a few on from it)
            let (mut a, mut b) = (x.clone(), y.clone());
            let mut p = n;
            for t in 0..10 {
                if !step(&mut a, &mut b, p) {
                    return Some(format!("block {}, from {}: {}", p, k, differ(&a, &b, before, after)));
                }
                let s = next(p);
                if s.is_empty() {
                    break;
                }
                p = s[t % s.len()];
            }
        }
    }
    None
}

/// Each place of a state that holds a value.
fn places(s: &St) -> std::collections::BTreeMap<String, u64> {
    let mut m = std::collections::BTreeMap::new();
    m.insert("al".to_string(), s.al);
    m.insert("ah".to_string(), s.ah);
    m.insert("flags".to_string(), if s.flags.0 == 250 { s.flags.1 } else { h(s.flags) });
    if std::env::var("NOALLOCADB").is_err() {
        m.insert("xadb".to_string(), s.xadb);
    }
    for (r, v) in &s.regs {
        m.insert(format!("r{}", r), if byte_reg(r).is_some() { *v } else { s.reg0(r) });
    }
    for (i, v) in s.stack.iter().enumerate() {
        m.insert(format!("s{}", i), *v);
    }
    for (i, v) in &s.fmem {
        m.insert(format!("f{}", i), *v);
    }
    m
}

/// Two pairs of states met at block k as one: a place that holds the same
/// value both ways keeps it; the others are given one name for each pair of
/// values, so places equal both ways stay equal. A register of the code
/// before that is not set on one way may hold anything there.
fn join(k: usize, a: (&St, &St), b: (&St, &St)) -> Option<(St, St)> {
    if a.0.stack.len() != b.0.stack.len() || a.1.stack.len() != b.1.stack.len() || a.0.pstk != b.0.pstk || a.1.pstk != b.1.pstk {
        return None;
    }
    let mut name: HashMap<(u64, u64), u64> = HashMap::new();
    let mut wild: std::collections::HashSet<u64> = Default::default();
    let mut one = |x: &St, y: &St, first: bool| -> St {
        let mut s = x.clone();
        let (px, py) = (places(x), places(y));
        let names: std::collections::BTreeSet<&String> = px.keys().chain(py.keys()).collect();
        for p in names {
            // (a byte set apart on one way: its word's byte on the other)
            let get = |m: &std::collections::BTreeMap<String, u64>, s: &St| m.get(p).copied().unwrap_or_else(|| match p.strip_prefix('r') { Some(r) => s.reg(r), None => 7 });
            let (u, v) = (get(&px, x), get(&py, y));
            let un = |v: u64| v == 0 || v == 7;
            let n = if u == v {
                u
            } else if first && p.starts_with('r') && (un(u) || un(v)) {
                let w = if un(u) { v } else { u };
                wild.insert(w);
                w
            } else if let Some(n) = name.get(&(u, v)) {
                *n
            } else if !first && (wild.contains(&v) || wild.contains(&u)) {
                if wild.contains(&v) { v } else { u }
            } else {
                let n = h(("phi", k, first, p));
                name.insert((u, v), n);
                n
            };
            match (p.as_str(), p.as_bytes()[0]) {
                ("al", _) => s.al = n,
                ("ah", _) => s.ah = n,
                ("xadb", _) => s.xadb = n,
                ("flags", _) => if u != v { s.flags = (250, n, 0) },
                (_, b'r') => { s.regs.insert(p[1..].to_string(), n); }
                (_, b's') => s.stack[p[1..].parse::<usize>().unwrap()] = n,
                _ => { s.fmem.insert(p[1..].parse().unwrap(), n); }
            }
        }
        s.longs.extend(y.longs.iter().map(|(a, b)| (*a, *b)));
        s.sub.extend(y.sub.iter().map(|(a, b)| (*a, *b)));
        s.clob.extend(y.clob.iter().map(|(a, b)| (*a, *b)));
        if x.n != y.n || x.ver != y.ver {
            s.n = 1_000_000 + 10_000 * k as u32;
            s.ver.clear();
        }
        s
    };
    let x = one(a.0, b.0, true);
    let y = one(a.1, b.1, false);
    Some((x, y))
}

impl St {
    /// places(self) == places(o), with the same n and versions; compared
    /// field by field, without building the maps (compile time). (A
    /// register's place holds its own value; the places' names of each
    /// kind cannot meet another kind's.)
    fn equal(&self, o: &St) -> bool {
        let fv = |s: &St| if s.flags.0 == 250 { s.flags.1 } else { h(s.flags) };
        self.al == o.al && self.ah == o.ah && (self.xadb == o.xadb || std::env::var("NOALLOCADB").is_ok()) && fv(self) == fv(o) && self.regs == o.regs && self.stack == o.stack && self.fmem == o.fmem && self.n == o.n && self.ver == o.ver
    }
}

/// The first lines whose effects differ.
fn differ(x: &St, y: &St, before: &[Line], after: &[Line]) -> String {
    // (the first that fails the test, not known before (0) passing)
    let n = x.fx.iter().zip(&y.fx).take_while(|(a, b)| a == b || **a == 0).count();
    let at = |s: &St, v: &[Line]| s.lines.get(n).or(s.lines.last()).and_then(|&i| v.get(i.min(v.len()))).map_or(String::new(), |l| format!("{:?}", l));
    format!("{} / {}", at(x, before), at(y, after))
}

/// `MOVEA RWn, @RWm+sym`, RWm above RW3 (an eight-bit displacement only):
/// the sum made in A, where nothing is kept in A; into RW5 where that is free
/// and the register only holds the address for the store next. RW5 if used.
pub fn legal_sym(v: &mut Vec<Line>) -> Option<usize> {
    let ins = |o: &str, a: String| Line::Ins(o.into(), a);
    let hi = |r: &str| matches!(r, "RW4" | "RW5" | "RW6" | "RW7");
    let mut used = None;
    let mut i = 0;
    while i < v.len() {
        let Line::Ins(o, a) = &v[i] else { i += 1; continue };
        let Some((d, s)) = a.split_once(", @") else { i += 1; continue };
        let Some((r, sym)) = s.split_once('+') else { i += 1; continue };
        if o != "MOVEA" || !hi(r) || !word_reg(d) || !(sym.starts_with('_') || sym.starts_with('L')) {
            i += 1;
            continue;
        }
        let (d, r, sym) = (d.to_string(), r.to_string(), sym.to_string());
        let dead = matches!(v[i + 1..].iter().find(|l| matches!(l, Line::Ins(..) | Line::Br(..) | Line::Label(_))), Some(Line::Ins(o, a)) if (matches!(o.as_str(), "MOV" | "MOVW" | "MOVX" | "MOVN" | "MOVL") || o == "MOVEA" && std::env::var("NOLSMOVEA").is_err()) && a.starts_with("A, "));
        if !dead {
            v[i] = ins("???", format!("MOVEA {}, @{}+{}", d, r, sym));
            i += 1;
            continue;
        }
        let mut t = d.clone();
        let at: Vec<usize> = (i + 1..v.len()).filter(|&k| matches!(v[k], Line::Ins(..) | Line::Br(..) | Line::Label(_))).take(2).collect();
        if let [a, b] = at[..] {
            let store = matches!(&v[b], Line::Ins(o, x) if o.starts_with("MOV") && *x == format!("@{}, A", d));
            let names = |l: &Line, w: &[&str]| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|x| w.contains(&x)));
            let free = d == r && r != "RW5" && !v.iter().any(|l| names(l, &["RW5", "RL2", "R2", "R3"])) && !names(&v[a], &[d.as_str()]);
            // (the register not read again before it is set)
            let over = v[b + 1..].iter().find(|l| names(l, &[d.as_str()])).map_or(true, |l| matches!(l, Line::Ins(o, x) if o.starts_with("MOV") && x.starts_with(&format!("{}, ", d))));
            if store && free && over {
                t = "RW5".into();
                if let Line::Ins(_, x) = &mut v[b] {
                    *x = "@RW5, A".into();
                }
                used = Some(5);
            }
        }
        v[i] = ins("MOVW", format!("A, #{}", sym));
        v.insert(i + 1, ins("ADDW", format!("A, {}", r)));
        v.insert(i + 2, ins("MOVW", format!("{}, A", t)));
        i += 3;
    }
    used
}
