//! -O 0: the helper calls a word expression makes (a signed `%` or `/`,
//! CALLP MODW / DIVW) are all made first, in the order written, each kept in
//! a register of its own; then the rest is worked out from them, its own
//! values kept in the registers of those already read (`(i % 4) * 5 +
//! (i % 5)`: `.. CALLP MODW; MOVW RW0, A; .. CALLP MODW; MOVW RW1, A; MOVN
//! A, #5; MULUW A, RW0; ADDW A, RW1`) (NOHXORD; gold probes pa93 ag93_b,
//! ag93_d, ag93_e).
use super::*;
use std::cell::RefCell;

thread_local! {
    /// A helper being made first.
    static HOISTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What stands for each helper's value, and its register.
    static HELD: RefCell<Vec<(VarRef, Mem)>> = const { RefCell::new(vec![]) };
    /// NOHXPLAIN1: the node made the plain way, and the second try.
    static HXSKIP: std::cell::Cell<*const Expr> = const { std::cell::Cell::new(std::ptr::null()) };
    static HXCMP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A helper being made first, with the registers of those before it held.
pub(super) fn hoisting() -> bool {
    HOISTING.with(|h| h.get())
}

/// The register holding a helper's value made beforehand.
pub(super) fn held(e: &Expr) -> Option<Mem> {
    let ExprKind::Var(v) = &e.kind else { return None };
    HELD.with(|h| h.borrow().iter().find(|(w, _)| Rc::ptr_eq(v, w)).map(|(_, r)| r.clone()))
}

fn stand(e: &Expr) -> (VarRef, Expr) {
    let ty = e.ty.unqual();
    let v: VarRef = crate::ast::newvar(Var { name: ".hx".into(), ty: ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: 0, used: true, label: None, line: 0, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 });
    let x = Expr { line: e.line, kind: ExprKind::Var(v.clone()), ty };
    (v, x)
}

/// A helper's register: a word's RWn or a long's RLn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum HR {
    W(usize),
    L(usize),
}

impl HR {
    fn words(&self) -> Vec<usize> {
        match self {
            HR::W(r) => vec![*r],
            HR::L(n) => vec![2 * n, 2 * n + 1],
        }
    }
    fn long(&self) -> bool {
        matches!(self, HR::L(_))
    }
    fn name(&self) -> String {
        match self {
            HR::W(r) => format!("RW{}", r),
            HR::L(n) => format!("RL{}", n),
        }
    }
    /// Every name reaching its words.
    fn aliases(&self) -> Vec<String> {
        let mut v = vec![];
        for w in self.words() {
            v.push(format!("RW{}", w));
            v.push(format!("RL{}", w / 2));
            if w >= 4 {
                v.push(format!("R{}", 2 * (w - 4)));
                v.push(format!("R{}", 2 * (w - 4) + 1));
            }
        }
        v.sort();
        v.dedup();
        v
    }
}

struct HxState {
    rt: usize,
    tm: u8,
    n0: usize,
    lab: u32,
    pend: u8,
    used: Option<[bool; 8]>,
    nh: usize,
    // (a pending table address after a helper call (byte_call_store): put
    // back when the lines it went into are dropped)
    ca: Option<(*const Expr, String, &'static str)>,
    tn: Option<usize>,
}

fn toks(a: &str) -> Vec<&str> {
    a.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()).collect()
}

/// The line names register `r` other than as the one written by a plain
/// move into it.
fn reads_reg(l: &Line, r: &str) -> bool {
    match l {
        Line::Ins(o, a) => {
            let t = toks(a);
            if !t.iter().any(|x| *x == r) {
                return false;
            }
            let dst = a.split(',').next().unwrap_or("").trim();
            let pure_mov = matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVN" | "MOVX" | "MOVEA" | "MOVZ") && dst == r;
            // (the destination named again in the source: read too)
            !pure_mov || a.split_once(',').map_or(false, |(_, src)| toks(src).iter().any(|x| *x == r))
        }
        Line::Br(_, a, _) => toks(a).iter().any(|x| *x == r),
        _ => false,
    }
}

/// The line writes register `r` (its destination, or a call's).
fn writes(l: &Line, r: &str) -> bool {
    match l {
        Line::Ins(o, a) => {
            if o.starts_with("CALL") {
                // (a helper keeps RW0-RW7 but for a long one's RL2 operand)
                return false;
            }
            if matches!(o.as_str(), "CMP" | "CMPW" | "CMPL" | "PUSHW" | "BTST" | "CBNE" | "CWBNE") {
                return false;
            }
            let dst = a.split(',').next().unwrap_or("").trim();
            dst == r || matches!(o.as_str(), "POPW") && toks(a).iter().any(|x| *x == r)
        }
        _ => false,
    }
}

fn hx_put(e: &Expr, subs: &[(*const Expr, Expr)]) -> Expr {
    if let Some((_, x)) = subs.iter().find(|(p, _)| std::ptr::eq(*p, e)) {
        return x.clone();
    }
    let kind = match &e.kind {
        ExprKind::Cast(x, i) => ExprKind::Cast(Box::new(hx_put(x, subs)), *i),
        ExprKind::Un(o, x) => ExprKind::Un(*o, Box::new(hx_put(x, subs))),
        ExprKind::Bin(o, a, b) => ExprKind::Bin(*o, Box::new(hx_put(a, subs)), Box::new(hx_put(b, subs))),
        _ => return e.clone(),
    };
    Expr { kind, ty: e.ty.clone(), line: e.line }
}

fn has_cond(e: &Expr) -> bool {
    let mut c = false;
    crate::ast::walk_expr(e, &mut |y| c |= matches!(y.kind, ExprKind::Cond(..)));
    c
}

fn word(e: &Expr, m: &Model) -> bool {
    (e.ty.is_integer() || e.ty.is_ptr() && !e.ty.is_far_ptr(m)) && e.ty.size(m) == 2 && !e.ty.is_float() && !e.ty.is_array()
}

/// A helper call's node: a signed word `%` or `/`.
fn is_helper(e: &Expr, m: &Model) -> bool {
    matches!(&e.kind, ExprKind::Bin(BinOp::Div | BinOp::Mod, a, b) if e.ty.is_integer() && e.ty.is_signed() && e.ty.size(m) == 2 && a.ty.size(m) == 2 && b.ty.size(m) == 2 && a.ty.is_integer() && b.ty.is_integer())
}

/// Nothing in `e` calls, branches, or reads or writes a volatile.
fn plain(e: &Expr, steps: bool) -> bool {
    let mut bad = false;
    crate::ast::walk_expr(e, &mut |y| {
        bad |= y.ty.q & (Q_VOLATILE | Q_IO) != 0
            || y.ty.is_float()
            || matches!(y.kind, ExprKind::Call(..) | ExprKind::Cond(..) | ExprKind::Comma(..) | ExprKind::Assign(..) | ExprKind::Builtin(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..))
            || !steps && matches!(y.kind, ExprKind::IncDec(..));
    });
    !bad
}

impl<'a> Gen<'a> {
    /// The helper nodes of `e`, in the order made; None for an expression
    /// not made of word operations alone.
    fn hx_leaves<'e>(&self, e: &'e Expr, out: &mut Vec<&'e Expr>) -> Option<()> {
        let m = &self.m;
        if is_helper(e, m) {
            let ExprKind::Bin(_, a, b) = &e.kind else { unreachable!() };
            // (a helper inside: not so)
            if calls_helper(a) || calls_helper(b) || !plain(e, true) {
                return None;
            }
            out.push(e);
            return Some(());
        }
        match &e.kind {
            ExprKind::Const(_) => Some(()),
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.ty.q & (Q_VOLATILE | Q_IO) != 0 || vb.ty.is_float() || vb.ty.is_func() || vb.ty.is_struct() || vb.ty.size(m) > 2 && !vb.ty.is_array() {
                    return None;
                }
                Some(())
            }
            ExprKind::Cast(x, _) if word(e, m) && (x.ty.is_integer() || x.ty.is_ptr() && !x.ty.is_far_ptr(m)) && x.ty.size(m) <= 2 && !x.ty.is_float() => self.hx_leaves(x, out),
            ExprKind::Un(UnOp::Neg | UnOp::Not, x) if word(e, m) => self.hx_leaves(x, out),
            ExprKind::Bin(op, a, b) if word(e, m) => {
                match op {
                    BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Mul | BinOp::Shl | BinOp::Shr => {}
                    _ => return None,
                }
                if op == &BinOp::Sub && a.ty.is_ptr() && b.ty.is_ptr() {
                    return None;
                }
                self.hx_leaves(a, out)?;
                self.hx_leaves(b, out)
            }
            ExprKind::Addr(x) if matches!(&x.kind, ExprKind::Var(v) if { let vb = v.borrow(); vb.global || vb.storage == Storage::Static }) && word(e, m) => Some(()),
            // (anything else read: no helper in it, nor a call)
            ExprKind::Member(_, _, _, None) | ExprKind::Deref(_) if e.ty.is_integer() && e.ty.size(m) <= 2 => {
                if calls_helper(e) || !plain(e, false) {
                    return None;
                }
                Some(())
            }
            _ => None,
        }
    }

    /// `e`, a word operation making two helper calls or more (or one not
    /// made first), made as gold makes it at -O 0; false if not such a one.
    pub(super) fn hx_order(&mut self, e: &Expr) -> bool {
        // (not with a table address pending after a helper call: made as
        // byte_call_store places it (wpall csh27 `buf[j] = 'a' + j % 5`:
        // the address was lost))
        if self.level() != 0 || self.f16 || self.call_addr.is_some() || HXSKIP.with(|k| std::ptr::eq(k.get(), e)) || !word(e, &self.m) || std::env::var("NOHXORD").is_ok() {
            return false;
        }
        let ExprKind::Bin(op, ra, rb) = &e.kind else { return false };
        if is_cmp(*op) || is_helper(e, &self.m) {
            return false;
        }
        let mut hs: Vec<&Expr> = vec![];
        if self.hx_leaves(e, &mut hs).is_none() || hs.is_empty() {
            return false;
        }
        // (the last one the right operand of the whole, its left one a
        // leaf: left to the operation, made last)
        let mut n = hs.len();
        let sa = strip_casts(ra);
        if std::ptr::eq(strip_casts(rb), hs[n - 1]) && (hs[..n - 1].iter().any(|h| std::ptr::eq(*h, sa)) || const_of(ra).is_some() || !calls_helper(ra) && self.is_simple(ra)) {
            n -= 1;
        }
        if n == 0 {
            return false;
        }
        let hs = &hs[..n];
        let st = self.hx_save();
        let Some((subs, regs)) = self.hx_hoist(hs) else { self.hx_restore(st); return false };
        let rest = hx_put(e, &subs);
        let n1 = self.out.len();
        let used1 = self.f.as_ref().map(|f| f.used);
        self.ev(&rest);
        let ok = self.hx_check(n1, &regs) && !self.hx_ran_out(st.n0);
        HELD.with(|h| h.borrow_mut().truncate(st.nh));
        self.rt = st.rt;
        self.taken_mask = st.tm;
        // (one only, the rest starting from it: made as it was)
        let first = self.out[n1..].iter().find_map(|l| if let Line::Ins(o, a) = l { Some((o.clone(), a.clone())) } else { None });
        if !ok || n == 1 && matches!(&first, Some((o, a)) if o == "MOVW" && *a == format!("A, {}", regs[0].name())) {
            self.hx_restore(st);
            return false;
        }
        self.hx_rename(n1, &regs, used1);
        // (one only, made first the plain way too, the same lines up to its
        // call: the plain way, no register kept (NOHXPLAIN1; gold
        // arrgen_99017 f5, arrgen_99033 f2 `rp[(2 - 1 - k % 2)]`: CALLP MODW;
        // MOVN A, #1; SUBW A; NEGW A))
        if n == 1 && !HXCMP.with(|c| c.get()) && std::env::var("NOHXPLAIN1").is_err() {
            let hx: Vec<Line> = self.out[st.n0..].to_vec();
            let c = hx.iter().position(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL")));
            if let Some(c) = c {
                let pre: Vec<Line> = hx[..=c].to_vec();
                self.hx_restore(st);
                let st2 = self.hx_save();
                HXSKIP.with(|k| k.set(e as *const Expr));
                self.ev(e);
                HXSKIP.with(|k| k.set(std::ptr::null()));
                let plain = &self.out[st2.n0..];
                if plain.len() > pre.len() && plain[..pre.len()] == pre[..] && !self.hx_ran_out(st2.n0) {
                    return true;
                }
                self.hx_restore(st2);
                HXCMP.with(|c| c.set(true));
                let r = self.hx_order(e);
                HXCMP.with(|c| c.set(false));
                return r;
            }
        }
        true
    }

    /// -O 0, near data: `*p = v`, the address or the value making helper
    /// calls: the address's helpers first, then the value's, each kept;
    /// then the address, then the rest of the value (`ga[k % 5] = (a / b)
    /// & m`: CALLP MODW, RW0; CALLP DIVL, RL2; the address from RW0 into
    /// RW0; MOVL A, RL2; the mask) (NOHXSTORE; gold probe pa93 ag93_v).
    pub(super) fn hx_store(&mut self, l: &Expr, r: &Expr, ty: &Ty) -> bool {
        if self.level() != 0 || self.f16 || self.m.far_data || self.rt != 0 || self.call_addr.is_some() || std::env::var("NOHXSTORE").is_ok() {
            return false;
        }
        let m = self.m.clone();
        let ExprKind::Deref(p) = &l.kind else { return false };
        let sz = ty.size(&m);
        if !ty.is_integer() || ty.is_ptr() || !matches!(sz, 2 | 4) || l.ty.q & (Q_VOLATILE | Q_IO) != 0 || r.ty.size(&m) != sz || !r.ty.is_integer() || r.ty.is_ptr() {
            return false;
        }
        if !word(p, &m) || !p.ty.is_ptr() {
            return false;
        }
        let mut ha: Vec<&Expr> = vec![];
        if self.hx_leaves(p, &mut ha).is_none() {
            return false;
        }
        let mut hv: Vec<&Expr> = vec![];
        let okv = if sz == 4 { self.hxl_leaves(r, &mut hv) } else { self.hx_leaves(r, &mut hv) };
        if okv.is_none() || hv.is_empty() {
            return false;
        }
        // (the value a helper alone, the address none: made as it was)
        if ha.is_empty() && hv.len() == 1 && std::ptr::eq(strip_casts(r), hv[0]) {
            return false;
        }
        // (the address a plain pointer variable: not so)
        let sp = strip_casts(p);
        if ha.is_empty() && matches!(sp.kind, ExprKind::Var(_)) {
            return false;
        }
        let mut hs = ha.clone();
        hs.extend(hv.iter().copied());
        let st = self.hx_save();
        let Some((subs, regs)) = self.hx_hoist(&hs) else { self.hx_restore(st); return false };
        let p2 = hx_put(p, &subs);
        let r2 = hx_put(r, &subs);
        let n1 = self.out.len();
        let used1 = self.f.as_ref().map(|f| f.used);
        self.ev(&p2);
        let ra = self.rt;
        self.use_reg(ra);
        self.emit("MOVW", &format!("RW{}, A", ra));
        let tm = self.taken_mask;
        self.taken_mask |= 1 << ra;
        self.bump(1);
        if self.rt > 7 || regs.iter().any(|h| h.words().contains(&self.rt)) {
            self.rt = [4, 5, 6, 7].into_iter().find(|w| *w != ra && !regs.iter().any(|h| h.words().contains(w))).unwrap_or(7);
        }
        self.ev(&r2);
        self.taken_mask = tm;
        self.store_mem(&Mem::Reg(ra as u8, 0), ty);
        let ok = self.hx_check(n1, &regs) && !self.hx_ran_out(st.n0);
        HELD.with(|h| h.borrow_mut().truncate(st.nh));
        self.rt = st.rt;
        self.taken_mask = st.tm;
        // (the address register not written again before the store)
        let an = format!("RW{}", ra);
        let wr = self.out[n1..].iter().enumerate().filter(|(_, l)| writes(l, &an)).count();
        if !ok || wr != 1 {
            self.hx_restore(st);
            return false;
        }
        self.hx_rename(n1, &regs, used1);
        true
    }

    /// Out of registers somewhere since `n0` (made as before then).
    fn hx_ran_out(&self, n0: usize) -> bool {
        self.out[n0..].iter().any(|l| matches!(l, Line::Ins(o, a) if o == "???" || toks(a).iter().any(|t| matches!(*t, "RW8" | "RW9" | "RW10" | "RL4" | "RL5"))))
    }

    fn hx_save(&self) -> HxState {
        HxState { rt: self.rt, tm: self.taken_mask, n0: self.out.len(), lab: self.label_n, pend: self.pend, used: self.f.as_ref().map(|f| f.used), nh: HELD.with(|h| h.borrow().len()), ca: self.call_addr.clone(), tn: self.f.as_ref().map(|f| f.temp_next) }
    }

    fn hx_restore(&mut self, st: HxState) {
        HELD.with(|h| h.borrow_mut().truncate(st.nh));
        self.rt = st.rt;
        self.taken_mask = st.tm;
        self.out.truncate(st.n0);
        self.call_addr = st.ca;
        if let (Some(f), Some(t)) = (self.f.as_mut(), st.tn) {
            f.temp_next = t;
        }
        self.label_n = st.lab;
        self.pend = st.pend;
        if let (Some(f), Some(u)) = (self.f.as_mut(), st.used) {
            f.used = u;
        }
    }

    /// The helpers made, in order, each into its register: words in RW0,
    /// RW1 while free, then the last in RW4 and the others from RW7 down; a
    /// long in RL0 while free, else the last in RL2 and the others in RL3
    /// (RL2 being a long helper's operand) (gold probes pa93 ag93_e e8, e9,
    /// ag93_v v1-v3, v7).
    fn hx_hoist(&mut self, hs: &[&Expr]) -> Option<(Vec<(*const Expr, Expr)>, Vec<HR>)> {
        let m = self.m.clone();
        let mut low: Vec<usize> = [0usize, 1].into_iter().filter(|w| *w >= self.rt && self.taken_mask & (1 << w) == 0).collect();
        let mut busy: Vec<usize> = vec![];
        let mut hi = vec![7usize, 6, 5];
        let mut regs = vec![];
        for (i, h) in hs.iter().enumerate() {
            let last = i + 1 == hs.len();
            let long = h.ty.size(&m) == 4;
            let r = if !long {
                if !low.is_empty() {
                    HR::W(low.remove(0))
                } else if last {
                    HR::W(4)
                } else if hi.is_empty() {
                    return None;
                } else {
                    HR::W(hi.remove(0))
                }
            } else if low.len() == 2 {
                low.clear();
                HR::L(0)
            } else if last {
                HR::L(2)
            } else {
                hi.retain(|w| *w != 6 && *w != 7);
                HR::L(3)
            };
            for w in r.words() {
                if busy.contains(&w) || self.taken_mask & (1 << w) != 0 {
                    return None;
                }
                busy.push(w);
            }
            regs.push(r);
        }
        let mut subs: Vec<(*const Expr, Expr)> = vec![];
        let rt0 = self.rt;
        let mut live: Vec<usize> = vec![];
        for (h, r) in hs.iter().zip(&regs) {
            // (made with the registers before it kept)
            let tm = self.taken_mask;
            for w in &live {
                self.taken_mask |= 1 << w;
            }
            self.rt = [0usize, 1, 4, 5, 6, 7].into_iter().find(|w| *w >= rt0 && !live.contains(w)).unwrap_or(7);
            let hz = HOISTING.with(|x| x.replace(true));
            self.ev(h);
            HOISTING.with(|x| x.set(hz));
            self.taken_mask = tm;
            self.rt = rt0;
            live.extend(r.words());
            for w in r.words() {
                self.use_reg(w);
            }
            self.emit(if r.long() { "MOVL" } else { "MOVW" }, &format!("{}, A", r.name()));
            let (v, x) = stand(h);
            HELD.with(|hd| hd.borrow_mut().push((v, Mem::Sym(r.name(), 0, Space::Near))));
            subs.push((*h as *const Expr, x));
        }
        for r in &regs {
            for w in r.words() {
                self.taken_mask |= 1 << w;
            }
        }
        // (the rest's own registers past those held)
        self.rt = [0usize, 1, 4, 5, 6, 7].into_iter().find(|w| *w >= self.rt && !busy.contains(w)).unwrap_or(8);
        if self.rt > 7 {
            return None;
        }
        Some((subs, regs))
    }

    /// Each register held read in the rest, none written before its last
    /// read.
    fn hx_check(&self, n1: usize, regs: &[HR]) -> bool {
        for r in regs {
            let names = r.aliases();
            let last = (n1..self.out.len()).rev().find(|&i| names.iter().any(|nm| reads_reg(&self.out[i], nm)));
            let Some(last) = last else { return false };
            if self.out[n1..=last].iter().any(|l| names.iter().any(|nm| writes(l, nm)) || matches!(l, Line::Label(_) | Line::Br(..))) {
                return false;
            }
        }
        true
    }

    /// -O 0: an operation with a ?: for an operand, the other a variable or
    /// a constant: the ?: made into its temporary first, then the operation
    /// made as with a local variable there (`x - (c ? y : z)`: the ?:, then
    /// MOVL A, _x; SUBL A, @RW3+-4; `(c ? y : z) + 1`: MOVN A, #1; ZEXTW;
    /// ADDL A, @RW3+-4) (NOCTOPND; gold probe pa93 ag93_t, ag93_u).
    pub(super) fn cond_operand(&mut self, op: BinOp, a: &Expr, b: &Expr, whole: &Expr) -> bool {
        if self.level() != 0 || self.f.is_none() || std::env::var("NOCTOPND").is_ok() || is_cmp(op) || matches!(op, BinOp::LAnd | BinOp::LOr) {
            return false;
        }
        let m = self.m.clone();
        let okty = |x: &Expr| x.ty.is_integer() && !x.ty.is_ptr() && !x.ty.is_float() && matches!(x.ty.size(&m), 1 | 2 | 4);
        if !okty(whole) || !okty(a) || !okty(b) {
            return false;
        }
        let tcond = |x: &Expr| matches!(x.kind, ExprKind::Cond(..)) && okty(x) && !CONDLA.with(|c| c.borrow().contains(&(x as *const Expr)));
        // (a byte widened: loaded after the ?: (gold flowgen 99011 f0))
        let wsz = whole.ty.size(&m);
        let leaf = |x: &Expr| x.ty.q & (Q_VOLATILE | Q_IO) == 0 && (x.ty.size(&m) == wsz || matches!(x.kind, ExprKind::Const(_))) && match &x.kind {
            ExprKind::Const(_) => true,
            ExprKind::Var(v) => !v.borrow().name.starts_with('.'),
            ExprKind::Member(y, _, _, None) => matches!(&y.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')),
            _ => false,
        };
        let (sa, sb) = (strip_casts(a), strip_casts(b));
        let first = if tcond(sb) && leaf(sa) {
            sb
        } else if tcond(sa) && !has_cond(b) {
            sa
        } else {
            return false;
        };
        let t = self.cond_to_temp(first);
        let (v, x) = stand(first);
        let nh = HELD.with(|h| h.borrow().len());
        HELD.with(|h| h.borrow_mut().push((v, t.clone())));
        let subs = vec![(first as *const Expr, x)];
        let (a2, b2) = (hx_put(a, &subs), hx_put(b, &subs));
        let w2 = Expr { kind: ExprKind::Bin(op, Box::new(a2.clone()), Box::new(b2.clone())), ty: whole.ty.clone(), line: whole.line };
        self.binop(op, &a2, &b2, &whole.ty, &w2);
        HELD.with(|h| h.borrow_mut().truncate(nh));
        true
    }

    /// The long helper nodes of `e` (a long division, remainder or product),
    /// in the order made; None for an expression not made of long
    /// operations alone.
    fn hxl_leaves<'e>(&self, e: &'e Expr, out: &mut Vec<&'e Expr>) -> Option<()> {
        let m = &self.m;
        let long = |x: &Expr| x.ty.is_integer() && !x.ty.is_ptr() && x.ty.size(m) == 4 && !x.ty.is_float();
        if !long(e) {
            return None;
        }
        match &e.kind {
            ExprKind::Bin(BinOp::Div | BinOp::Mod, a, b) if long(a) && long(b) => {
                if calls_helper(a) || calls_helper(b) || !plain(e, false) {
                    return None;
                }
                out.push(e);
                Some(())
            }
            ExprKind::Bin(BinOp::Mul, a, b) if calls_helper(e) => {
                if calls_helper(a) || calls_helper(b) || !plain(e, false) || !long(a) || !long(b) {
                    return None;
                }
                out.push(e);
                Some(())
            }
            ExprKind::Const(_) => Some(()),
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.ty.q & (Q_VOLATILE | Q_IO) != 0 || vb.ty.is_float() || vb.ty.is_struct() || vb.ty.is_func() {
                    return None;
                }
                Some(())
            }
            ExprKind::Cast(x, _) => {
                if x.ty.is_float() || x.ty.size(m) > 4 || calls_helper(x) || !plain(x, false) {
                    return None;
                }
                if long(x) {
                    return self.hxl_leaves(x, out);
                }
                (x.ty.is_integer() && !x.ty.is_ptr()).then_some(())
            }
            ExprKind::Un(UnOp::Neg | UnOp::Not, x) => self.hxl_leaves(x, out),
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor), a, b) => {
                let _ = op;
                self.hxl_leaves(a, out)?;
                self.hxl_leaves(b, out)
            }
            ExprKind::Bin(BinOp::Shl | BinOp::Shr, a, b) => {
                if calls_helper(b) || !plain(b, false) || b.ty.size(m) > 2 {
                    return None;
                }
                self.hxl_leaves(a, out)
            }
            ExprKind::Member(_, _, _, None) | ExprKind::Deref(_) => {
                if calls_helper(e) || !plain(e, false) {
                    return None;
                }
                Some(())
            }
            _ => None,
        }
    }

    /// The rest's own values (`MOVW RWs, A`) kept in the registers of the
    /// helpers' values already read, the lowest first (gold probe pa93
    /// ag93_d d3-d5, d13, ag93_e e2).
    fn hx_rename(&mut self, n1: usize, regs: &[HR], used1: Option<[bool; 8]>) {
        let n2 = self.out.len();
        // (straight code only)
        if self.out[n1..n2].iter().any(|l| !matches!(l, Line::Ins(..) | Line::Dbg(_))) {
            return;
        }
        let hwords: Vec<usize> = regs.iter().flat_map(|r| r.words()).collect();
        // (when each held word is free: after its value's last read)
        let free_at: Vec<(usize, usize)> = regs.iter().flat_map(|r| {
            let names = r.aliases();
            let last = (n1..n2).rev().find(|&i| names.iter().any(|nm| reads_reg(&self.out[i], nm))).unwrap_or(n2);
            r.words().into_iter().map(move |w| (w, last))
        }).collect();
        let mut taken: Vec<(usize, usize)> = vec![];
        let mut dels: Vec<usize> = vec![];
        let mut i = n1;
        while i < n2 {
            let def = match &self.out[i] {
                Line::Ins(o, a) if o == "MOVW" && a.len() == 6 && a.starts_with("RW") && a.ends_with(", A") => a[2..3].parse::<usize>().ok(),
                _ => None,
            };
            let Some(s) = def.filter(|s| !hwords.contains(s)) else { i += 1; continue };
            let sn = format!("RW{}", s);
            // (a word register only, no long or byte name of it in the rest)
            let other: Vec<String> = HR::W(s).aliases().into_iter().filter(|x| *x != sn).collect();
            if self.out[n1..n2].iter().any(|l| other.iter().any(|nm| reads_reg(l, nm) || writes(l, nm))) {
                i += 1;
                continue;
            }
            let next_def = (i + 1..n2).find(|&j| writes(&self.out[j], &sn)).unwrap_or(n2);
            let Some(end) = (i + 1..next_def).rev().find(|&j| reads_reg(&self.out[j], &sn)) else { i += 1; continue };
            let free: Vec<usize> = free_at.iter().filter(|(w, lr)| *lr < i && !taken.iter().any(|(t, u)| t == w && *u >= i)).map(|(w, _)| *w).collect();
            let Some(&c) = free.iter().min() else { i += 1; continue };
            let cn = format!("RW{}", c);
            for j in i..=end {
                if let Line::Ins(_, a) = &mut self.out[j] {
                    if toks(a).iter().any(|x| *x == sn) {
                        *a = a.split_inclusive(|ch: char| !ch.is_ascii_alphanumeric()).map(|p| { let (w, rest) = p.split_at(p.trim_end_matches(|ch: char| !ch.is_ascii_alphanumeric()).len()); if w == sn { format!("{}{}", cn, rest) } else { p.to_string() } }).collect();
                    }
                }
            }
            taken.push((c, end));
            // (OPW A, RWc; MOVW RWc, A  ->  OPW RWc, A)
            if i > n1 {
                if let Line::Ins(po, pa) = &self.out[i - 1] {
                    if matches!(po.as_str(), "ADDW" | "ANDW" | "ORW" | "XORW") && *pa == format!("A, {}", cn) {
                        let po = po.clone();
                        self.out[i - 1] = Line::Ins(po, format!("{}, A", cn));
                        dels.push(i);
                    }
                }
            }
            i += 1;
        }
        for &d in dels.iter().rev() {
            self.out.remove(d);
        }
        // (a register no longer named: not saved)
        if let (Some(f), Some(u1)) = (self.f.as_mut(), used1) {
            for r in 0..8 {
                if f.used[r] && !u1[r] && !hwords.contains(&r) {
                    let names = HR::W(r).aliases();
                    if !self.out[n1..].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if toks(a).iter().any(|t| names.iter().any(|n| n == t)))) {
                        f.used[r] = false;
                    }
                }
            }
        }
    }

    /// NOCSPADDR (see cond_addr_spill): the pointer and the index spilled,
    /// the value with the address made again after its last ?:, the store.
    pub(super) fn cas_store(&mut self, l: &Expr, r: &Expr) -> bool {
        let Some(slot) = CASLOT.with(|c| c.borrow().get(&(r as *const Expr)).copied()) else { return false };
        let Some((kind, n, last)) = cond_addr_spill(l, r) else { return false };
        let m = self.m.clone();
        let far = m.far_data;
        let ty = l.ty.unqual();
        let sz = ty.size(&m);
        let f = self.f.as_ref().unwrap();
        if slot + n > f.temp_sizes.len() || f.temp_next > slot {
            return false;
        }
        // (RW0, RW1 not held outside: the address is made again there)
        if self.rt != 0 || self.taken_mask & 0x3 != 0 {
            return false;
        }
        let off = |k: usize, f: &Fn| -> i32 { -(f.temp_sizes[k..].iter().sum::<u32>() as i32) };
        let s0 = Mem::Frame(off(slot, f));
        let s1 = if n == 2 { Some(Mem::Frame(off(slot + 1, f))) } else { None };
        let (mv, add) = if far { ("MOVL", "ADDL") } else { ("MOVW", "ADDW") };
        // (the parts and the address made again)
        let (parts, disp): (Vec<&Expr>, i32) = match kind {
            0 => {
                let (pb, d) = ptr_disp(l).unwrap();
                (vec![strip_casts(pb)], d)
            }
            _ => {
                let ExprKind::Deref(p) = &l.kind else { return false };
                let ExprKind::Bin(BinOp::Add, base, idx) = &p.kind else { return false };
                if kind == 1 { (vec![&**idx], 0) } else { (vec![strip_casts(base), &**idx], 0) }
            }
        };
        let psz = if far { 4 } else { 2 };
        if parts.iter().any(|x| x.ty.size(&m) != psz) {
            return false;
        }
        // (near, a word through the pointer itself: the pointer read into A
        // at the store (gold probe pa93 ag93_c c6, c11))
        let a_form = !far && kind == 0 && sz == 2 && disp == 0;
        let mut lines: Vec<Line> = vec![];
        let ins = |o: &str, a: String| Line::Ins(o.to_string(), a);
        match kind {
            0 if far => {
                lines.push(ins("MOVL", format!("A, {}", s0.fmt())));
                lines.push(ins("MOVL", "RL0, A".into()));
            }
            0 => {
                if !a_form {
                    lines.push(ins("MOVW", format!("RW0, {}", s0.fmt())));
                }
            }
            1 => {
                let ExprKind::Deref(p) = &l.kind else { return false };
                let ExprKind::Bin(_, base, _) = &p.kind else { return false };
                let ExprKind::Addr(g) = &strip_casts(base).kind else { return false };
                let Some(Mem::Sym(name, 0, _)) = self.mem_operand(g) else { return false };
                lines.push(ins(mv, format!("A, #{}", name)));
                lines.push(ins(add, format!("A, {}", s0.fmt())));
                lines.push(ins(mv, format!("{}, A", if far { "RL0" } else { "RW0" })));
            }
            _ => {
                lines.push(ins(mv, format!("A, {}", s0.fmt())));
                lines.push(ins(add, format!("A, {}", s1.as_ref().unwrap().fmt())));
                lines.push(ins(mv, format!("{}, A", if far { "RL0" } else { "RW0" })));
            }
        }
        let st = self.hx_save();
        let tn = self.f.as_ref().unwrap().temp_next;
        let rt = self.rt;
        for (k, x) in parts.iter().enumerate() {
            self.ev(x);
            let sl = if k == 0 { s0.clone() } else { s1.clone().unwrap() };
            self.store_mem(&sl, &x.ty);
        }
        let hooked = !lines.is_empty();
        if hooked {
            CAS_HOOK.with(|c| *c.borrow_mut() = Some((last, lines)));
        }
        CAS_AT.with(|c| c.set(None));
        self.ev(r);
        let left = CAS_HOOK.with(|c| c.borrow_mut().take());
        let at = CAS_AT.with(|c| c.take());
        // (the address register not written after it is made again, nor
        // named before it)
        let names = ["RW0", "RW1", "RL0"];
        // (nor read after it: a value kept there over the ?: (wpall m12
        // `p->u = (short)(head->v & (c ? x : y))`))
        let clash = match at {
            Some(i) => self.out[i..].iter().any(|x| names.iter().any(|nm| writes(x, nm) || reads_reg(x, nm))),
            None => a_form && self.out[st.n0..].iter().any(|x| names.iter().any(|nm| writes(x, nm))),
        };
        if left.is_some() || hooked && at.is_none() || clash || self.hx_ran_out(st.n0) {
            self.hx_restore(st);
            self.f.as_mut().unwrap().temp_next = tn;
            self.rt = rt;
            return false;
        }
        if a_form {
            self.emit("MOVW", &format!("A, {}", s0.fmt()));
            self.emit("MOVW", "@AL, AH");
        } else if far && sz == 4 {
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.emit("MOVW", "A, RW1");
            self.emit("MOV", "ADB, A");
            self.emit("MOVL", "A, RL2");
            self.store_mem(&Mem::Adb(0, disp), &ty);
        } else if far {
            self.store_mem(&Mem::RegL(0, disp), &ty);
        } else {
            self.store_mem(&Mem::Reg(0, disp), &ty);
        }
        let f = self.f.as_mut().unwrap();
        f.temp_next = f.temp_next.max(slot + n);
        true
    }

    /// NOFXHROW (see the far element store): true when made.
    pub(super) fn far_helper_row(&mut self, l: &Expr, r: &Expr, ty: &Ty) -> bool {
        if self.rt != 0 || self.f16 || !self.m.far_data || ty.size(&self.m) != 4 || !ty.is_integer() || ty.is_ptr() || l.ty.q & (Q_VOLATILE | Q_IO) != 0 || r.ty.size(&self.m) != 4 || !r.ty.is_integer() || r.ty.is_ptr() || has_call(r) {
            return false;
        }
        let mut hv: Vec<&Expr> = vec![];
        let ok = self.hxl_leaves(r, &mut hv);
        if ok.is_none() || hv.len() != 1 || hv[0].ty.size(&self.m) != 4 || std::ptr::eq(strip_casts(r), hv[0]) {
            return false;
        }
        // (nothing read through an address in the rest: the index spilled
        // to the frame then (gold g99603 f0))
        let q = true;
        let (mut nr, mut nh) = (0, 0);
        crate::ast::walk_expr(r, &mut |e| if matches!(e.kind, ExprKind::Deref(_) | ExprKind::Member(..)) && self.mem_operand(e).is_none() { nr += 1; });
        crate::ast::walk_expr(hv[0], &mut |e| if matches!(e.kind, ExprKind::Deref(_) | ExprKind::Member(..)) && self.mem_operand(e).is_none() { nh += 1; });
        if !q || nr != nh {
            return false;
        }
        let st = self.hx_save();
        let Some((sym, dd, sh)) = self.far_dst_index_h(l, true) else {
            self.hx_restore(st);
            return false;
        };
        let n1 = self.out.len();
        let (lab1, pend1, used1) = (self.label_n, self.pend, self.f.as_ref().map(|f| f.used));
        // (a register the helper's operand takes: RW4, else RW7 (gold probe
        // pa93 ag93_g g1, the pointer in RW7 beside the divisor in RL2))
        for rt in [4, 7] {
            self.out.truncate(n1);
            self.label_n = lab1;
            self.pend = pend1;
            if let (Some(f), Some(u)) = (self.f.as_mut(), used1) {
                f.used = u;
            }
            self.taken_mask = st.tm | 0x03;
            self.rt = rt;
            let hz = HOISTING.with(|x| x.replace(true));
            self.ev(hv[0]);
            HOISTING.with(|x| x.set(hz));
            if !self.hx_ran_out(n1) {
                break;
            }
        }
        self.use_reg(6);
        self.use_reg(7);
        self.emit("MOVL", "RL3, A");
        let n2 = self.out.len();
        self.emit("MOVL", "A, RL0");
        self.emit("MOV", &format!("R0, #{}", sh));
        self.emit("LSLL", "A, R0");
        self.emit("ADDL", &format!("A, #{}", fmt_sym_off(&sym, dd as i64)));
        self.taken_mask = st.tm | 0xC0;
        self.rt = 0;
        self.emit("MOVL", "RL0, A");
        let (v, x) = stand(hv[0]);
        HELD.with(|h| h.borrow_mut().push((v, Mem::Sym("RL3".into(), 0, Space::Near))));
        let r2 = hx_put(r, &[(hv[0] as *const Expr, x)]);
        self.taken_mask |= 0xC3;
        self.rt = 4;
        let n3 = self.out.len();
        self.ev(&r2);
        HELD.with(|h| h.borrow_mut().truncate(st.nh));
        self.taken_mask = st.tm;
        self.rt = 0;
        let bad = self.hx_ran_out(st.n0)
            || self.out[n1..n2 - 1].iter().any(|x| ["RW0", "RW1", "RL0"].iter().any(|nm| writes(x, nm)))
            || self.out[n3..].iter().any(|x| ["RW0", "RW1", "RL0", "RW6", "RW7", "RL3"].iter().any(|nm| writes(x, nm)))
            || !self.out[n3..].iter().any(|x| reads_reg(x, "RL3"))
            // (the rest nothing (`& 0xFFFFFFFF`): the helper's value alone,
            // made as before (gold g99604 f1))
            || self.out[n3..].iter().filter(|x| matches!(x, Line::Ins(..))).count() <= 1
            || self.out[n1..].iter().any(|x| matches!(x, Line::Label(_) | Line::Br(..)) || matches!(x, Line::Ins(o, _) if o == "CALL" || o == "CALLV"));
        if bad {
            self.hx_restore(st);
            return false;
        }
        self.use_reg(4);
        self.use_reg(5);
        self.emit("MOVL", "RL2, A");
        self.emit("MOVW", "A, RW1");
        self.emit("MOV", "ADB, A");
        self.emit("MOVL", "A, RL2");
        self.store_mem(&Mem::Adb(0, 0), ty);
        true
    }

    /// -O 0, far data: a long global `op` a value read through a far
    /// pointer: the global first, in RL0, then the value, then `OPL A,
    /// RL0`; `g + *p`: MOVL A, RL0; ADDL A, ADB:@RW4 (NOFLLEFTP; gold probe
    /// pa93 ag93_j j4, j11, ag93_h h1).
    pub(super) fn far_left_first(&mut self, op: BinOp, a: &Expr, b: &Expr, whole: &Expr) -> bool {
        if !self.m.far_data || self.level() != 0 || self.f16 || self.rt != 0 || self.taken_mask & 0x03 != 0 || std::env::var("NOFLLEFTP").is_ok() || !matches!(op, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) {
            return false;
        }
        let m = self.m.clone();
        let sa = strip_casts(a);
        if whole.ty.size(&m) != 4 || !whole.ty.is_integer() || whole.ty.is_ptr() || a.ty.size(&m) != 4 || b.ty.size(&m) != 4 || !b.ty.is_integer() || b.ty.is_ptr() || sa.ty.size(&m) != 4 {
            return false;
        }
        if !matches!(&sa.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.') && v.borrow().ty.q & (Q_VOLATILE | Q_IO) == 0) || !matches!(self.mem_operand(sa), Some(Mem::Sym(..))) {
            return false;
        }
        // (a member through a far pointer variable, alone: as `*p`, at its
        // displacement (NOFLLEFTM; gold probe pa93 ag93_n n16))
        let sb0 = strip_casts(b);
        let memb = matches!(sb0.kind, ExprKind::Member(_, _, _, None)) && std::ptr::eq(sb0, b) && sb0.ty.size(&m) == 4 && std::env::var("NOFLLEFTM").is_err()
            && matches!(ptr_disp(sb0), Some((p, d)) if (0..=255).contains(&d) && matches!(&p.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')) && p.ty.is_far_ptr(&m) && self.mem_operand(p).is_some());
        // (the value: plain, reading through far pointer variables only)
        let mut q = true;
        let mut n = 0;
        crate::ast::walk_expr(b, &mut |e| match &e.kind {
            ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Call(..) | ExprKind::Builtin(..) | ExprKind::Cond(..) | ExprKind::Comma(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr | BinOp::Div | BinOp::Mod | BinOp::Mul, ..) | ExprKind::Member(..) => q = false,
            ExprKind::Deref(p) => {
                n += 1;
                if !matches!(&p.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')) || !p.ty.is_far_ptr(&m) || self.mem_operand(p).is_none() {
                    q = false;
                }
            }
            _ => if e.ty.q & (Q_VOLATILE | Q_IO) != 0 || e.ty.is_float() { q = false; },
        });
        if !memb && (!q || n != 1) || has_call(b) || calls_helper(b) {
            return false;
        }
        let ins = match op { BinOp::Add => "ADDL", BinOp::And => "ANDL", BinOp::Or => "ORL", _ => "XORL" };
        let st = self.hx_save();
        self.ev(a);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        self.taken_mask |= 0x03;
        self.rt = 4;
        let sb = strip_casts(b);
        let n1 = self.out.len();
        match &sb.kind {
            _ if memb => {
                let (p, d) = ptr_disp(sb).unwrap();
                self.ev(p);
                self.use_reg(4);
                self.emit("MOVW", "RW4, A");
                self.emit0("SWAPW");
                self.emit("MOV", "ADB, A");
                self.emit("MOVL", "A, RL0");
                self.emit(ins, &format!("A, {}", Mem::Adb(4, d).fmt()));
            }
            ExprKind::Deref(p) if sb.ty.size(&m) == 4 && std::ptr::eq(sb, b) => {
                self.ev(p);
                self.use_reg(4);
                self.emit("MOVW", "RW4, A");
                self.emit0("SWAPW");
                self.emit("MOV", "ADB, A");
                self.emit("MOVL", "A, RL0");
                self.emit(ins, "A, ADB:@RW4");
            }
            _ => {
                self.ev(b);
                self.emit(ins, "A, RL0");
            }
        }
        self.rt = 0;
        self.taken_mask = st.tm;
        if self.hx_ran_out(st.n0) || self.out[n1..].iter().any(|x| ["RW0", "RW1", "RL0"].iter().any(|nm| writes(x, nm))) {
            self.hx_restore(st);
            return false;
        }
        true
    }

    /// -O 0, far data: a long global `op` a value holding one far element
    /// at a computed index: the index first, in RL0, the global in RL3,
    /// the element's address in RW0 and ADB, then `MOVL A, RL3; OPL A,
    /// ADB:@RW0` (the element alone) or the value and `OPL A, RL3`
    /// (NOFLLEFTE; gold probe pa93 ag93_j j7-j9).
    pub(super) fn far_left_elem(&mut self, op: BinOp, a: &Expr, b: &Expr, whole: &Expr) -> bool {
        if !self.m.far_data || self.level() != 0 || self.f16 || self.rt != 0 || self.taken_mask & 0xC3 != 0 || std::env::var("NOFLLEFTE").is_ok() || !matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
            return false;
        }
        let m = self.m.clone();
        let sa = strip_casts(a);
        if whole.ty.size(&m) != 4 || !whole.ty.is_integer() || whole.ty.is_ptr() || a.ty.size(&m) != 4 || b.ty.size(&m) != 4 || !b.ty.is_integer() || b.ty.is_ptr() || sa.ty.size(&m) != 4 {
            return false;
        }
        if !matches!(&sa.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.') && v.borrow().ty.q & (Q_VOLATILE | Q_IO) == 0) || !matches!(self.mem_operand(sa), Some(Mem::Sym(..))) {
            return false;
        }
        // (the value: plain, its one read through an address the element)
        let mut q = true;
        let mut el: Vec<*const Expr> = vec![];
        crate::ast::walk_expr(b, &mut |e| match &e.kind {
            ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Call(..) | ExprKind::Builtin(..) | ExprKind::Cond(..) | ExprKind::Comma(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Member(..) => q = false,
            ExprKind::Deref(_) => el.push(e as *const Expr),
            _ => if e.ty.q & (Q_VOLATILE | Q_IO) != 0 || e.ty.is_float() { q = false; },
        });
        if !q || el.len() != 1 || has_call(b) || calls_helper(b) {
            return false;
        }
        let e = unsafe { &*el[0] };
        if e.ty.size(&m) != 4 || !e.ty.is_integer() || e.ty.q & (Q_VOLATILE | Q_IO) != 0 {
            return false;
        }
        let Some((_, ix, _)) = far_indexed(e, &m) else { return false };
        // (the index plain: no reads through addresses, no helper)
        let mut qi = true;
        crate::ast::walk_expr(ix, &mut |x| if matches!(x.kind, ExprKind::Deref(_) | ExprKind::Member(..)) { qi = false; });
        let bare = std::ptr::eq(strip_casts(b), e);
        if !qi || calls_helper(ix) || !bare && op == BinOp::Sub {
            return false;
        }
        let st = self.hx_save();
        let Some((sym, dd, sh)) = self.far_dst_index_h(e, false) else {
            self.hx_restore(st);
            return false;
        };
        self.taken_mask |= 0x03;
        self.rt = 4;
        self.ev(a);
        self.use_reg(6);
        self.use_reg(7);
        self.emit("MOVL", "RL3, A");
        self.taken_mask |= 0xC0;
        self.emit("MOVL", "A, RL0");
        self.emit("MOV", &format!("R0, #{}", sh));
        self.emit("LSLL", "A, R0");
        self.emit("ADDL", &format!("A, #{}", fmt_sym_off(&sym, dd as i64)));
        self.rt = 0;
        self.taken_mask = st.tm | 0xC0;
        self.emit("MOVW", "RW0, A");
        self.emit0("SWAPW");
        self.emit("MOV", "ADB, A");
        let ins = match op { BinOp::Add => "ADDL", BinOp::Sub => "SUBL", BinOp::And => "ANDL", BinOp::Or => "ORL", _ => "XORL" };
        let n3 = self.out.len();
        if bare {
            self.emit("MOVL", "A, RL3");
            self.emit(ins, "A, ADB:@RW0");
        } else {
            let (v, x) = stand(e);
            HELD.with(|h| h.borrow_mut().push((v, Mem::Adb(0, 0))));
            let b2 = hx_put(b, &[(e as *const Expr, x)]);
            self.taken_mask |= 0x03;
            self.rt = 4;
            self.ev(&b2);
            HELD.with(|h| h.borrow_mut().truncate(st.nh));
            self.emit(ins, "A, RL3");
        }
        self.rt = 0;
        self.taken_mask = st.tm;
        let bad = self.hx_ran_out(st.n0)
            || self.out[n3..].iter().any(|x| ["RW0", "RW1", "RL0", "RW6", "RW7", "RL3"].iter().any(|nm| writes(x, nm)) || matches!(x, Line::Label(_) | Line::Br(..)) || matches!(x, Line::Ins(o, a) if o.starts_with("CALL") || o == "MOV" && a.starts_with("ADB")));
        if bad {
            self.hx_restore(st);
            return false;
        }
        true
    }

    /// NOLANDOPND (see binop): true when made.
    pub(super) fn land_operand(&mut self, op: BinOp, a: &Expr, b: &Expr, whole: &Expr) -> bool {
        if self.f.is_none() || std::env::var("NOLANDOPND").is_ok() || is_cmp(op) || matches!(op, BinOp::LAnd | BinOp::LOr) || self.f16 {
            return false;
        }
        let m = self.m.clone();
        let okty = |x: &Expr| x.ty.is_integer() && !x.ty.is_ptr() && matches!(x.ty.size(&m), 1 | 2 | 4);
        if !okty(whole) || !okty(a) || !okty(b) {
            return false;
        }
        let land = |x: &Expr| matches!(x.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && x.ty.size(&m) == 2;
        let (sa, sb) = (peel_int(a), peel_int(b));
        let plain = |x: &Expr| { let mut q = true; crate::ast::walk_expr(x, &mut |y| q &= !matches!(y.kind, ExprKind::Call(..) | ExprKind::Cond(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Comma(..) | ExprKind::Builtin(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && !y.ty.is_float() && y.ty.q & (Q_VOLATILE | Q_IO) == 0); q };
        let leaf = |x: &Expr| matches!(&x.kind, ExprKind::Const(_)) || matches!(&x.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')) && x.ty.q & (Q_VOLATILE | Q_IO) == 0;
        let spill = land_spill_left(op, a, b);
        let (lnd, other_left) = if land(sb) && (spill.is_some() || leaf(sa)) {
            (sb, true)
        } else if land(sa) && plain(b) && !land(sb) {
            (sa, false)
        } else {
            return false;
        };
        let st = self.hx_save();
        let tn = self.f.as_ref().unwrap().temp_next;
        let mut subs: Vec<(*const Expr, Expr)> = vec![];
        let nh = HELD.with(|h| h.borrow().len());
        if spill.is_some() {
            let sl = self.spill_slot_n(1);
            self.ev(a);
            self.store_mem(&sl, &a.ty);
            let (v, x) = stand(a);
            HELD.with(|h| h.borrow_mut().push((v, sl)));
            subs.push((a as *const Expr, x));
        }
        self.ev(lnd);
        if spill.is_some() {
            self.f.as_mut().unwrap().temp_next += 1;
        }
        let t = match self.out.last() {
            Some(Line::Ins(o, x)) if o == "MOVW" && x.starts_with("A, @RW3+") => x[8..].parse::<i32>().ok().map(Mem::Frame),
            _ => None,
        };
        let Some(t) = t else {
            self.hx_restore(st);
            self.f.as_mut().unwrap().temp_next = tn;
            return false;
        };
        self.out.pop();
        let (v, x) = stand(lnd);
        HELD.with(|h| h.borrow_mut().push((v, t)));
        subs.push((lnd as *const Expr, x));
        let a2 = hx_put_all(a, &subs);
        let b2 = hx_put_all(b, &subs);
        // (the value on the left, the right computed: the right first, as
        // the left operand (gold probe pa93 ag93_s s7))
        if !other_left && matches!(op, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) && !leaf(strip_casts(b)) && whole.ty.size(&m) == 4 && self.rt == 0 && self.taken_mask & 0x03 == 0 {
            self.ev(&b2);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            let tm = self.taken_mask;
            self.taken_mask |= 0x03;
            self.rt = 4;
            self.ev(&a2);
            self.rt = 0;
            self.taken_mask = tm;
            let ins = match op { BinOp::Add => "ADDL", BinOp::And => "ANDL", BinOp::Or => "ORL", _ => "XORL" };
            self.emit(ins, "A, RL0");
            HELD.with(|h| h.borrow_mut().truncate(nh));
            return true;
        }
        let w2 = Expr { kind: ExprKind::Bin(op, Box::new(a2.clone()), Box::new(b2.clone())), ty: whole.ty.clone(), line: whole.line };
        self.binop(op, &a2, &b2, &whole.ty, &w2);
        HELD.with(|h| h.borrow_mut().truncate(nh));
        true
    }

    /// A far global read directly (a variable, converted or not, or a
    /// member of one): its symbol, for a bank hint (members: NOBNKMEMB).
    pub(super) fn bnk_name(&mut self, e: &Expr, memb: bool) -> Option<String> {
        let mut y = e;
        while let ExprKind::Cast(z, _) = &y.kind {
            if !z.ty.is_integer() || z.ty.is_ptr() {
                break;
            }
            y = z;
        }
        if y.ty.q & (Q_VOLATILE | Q_IO) != 0 || y.ty.is_float() {
            return None;
        }
        let ok = match &y.kind {
            ExprKind::Var(v) => !v.borrow().name.starts_with('.') && v.borrow().ty.q & (Q_VOLATILE | Q_IO) == 0,
            ExprKind::Member(b, _, _, None) => memb && std::env::var("NOBNKMEMB").is_err() && matches!(&b.kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.') && v.borrow().ty.q & (Q_VOLATILE | Q_IO) == 0),
            _ => false,
        };
        if !ok {
            return None;
        }
        match self.mem_operand(y) {
            Some(Mem::Sym(n, _, _)) => Some(n),
            _ => None,
        }
    }
}


/// `e` with the nodes in `subs` put in, at any depth (the node itself too).
fn hx_put_all(e: &Expr, subs: &[(*const Expr, Expr)]) -> Expr {
    hx_put(e, subs)
}

/// `e` without its integer conversions.
pub(super) fn peel_int(e: &Expr) -> &Expr {
    let mut y = e;
    while let ExprKind::Cast(z, _) = &y.kind {
        if !z.ty.is_integer() || z.ty.is_ptr() {
            break;
        }
        y = z;
    }
    y
}

/// An element of a far global array: its symbol, its index terms (each the
/// long index and its scale) and its constant displacement.
struct FarEl<'e> {
    sym: String,
    terms: Vec<(&'e Expr, i64)>,
    disp: i64,
}

fn far_el<'e>(e: &'e Expr, m: &Model) -> Option<FarEl<'e>> {
    let ExprKind::Deref(p) = &e.kind else { return None };
    if !p.ty.is_far_ptr(m) {
        return None;
    }
    fn flat<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>, d: &mut i64) -> Option<()> {
        match &e.kind {
            ExprKind::Bin(BinOp::Add, a, b) if e.ty.is_ptr() || e.ty.is_integer() && e.ty.size(&Model::default()) == 4 && (a.ty.size(&Model::default()) == 4 && b.ty.size(&Model::default()) == 4) => {
                flat(a, out, d)?;
                flat(b, out, d)
            }
            ExprKind::Cast(x, _) if e.ty.is_ptr() && x.ty.is_ptr() => flat(x, out, d),
            _ => {
                if let Some(c) = const_of(e) {
                    *d += c;
                } else {
                    out.push(e);
                }
                Some(())
            }
        }
    }
    let mut ts = vec![];
    let mut disp = 0;
    flat(p, &mut ts, &mut disp)?;
    let mut sym = None;
    let mut terms = vec![];
    for t in ts {
        if let ExprKind::Addr(x) = &t.kind {
            let ExprKind::Var(v) = &x.kind else { return None };
            let vb = v.borrow();
            if sym.is_some() || !vb.ty.is_array() || !(vb.global || vb.storage == Storage::Static) || vb.ty.q & (Q_VOLATILE | Q_IO) != 0 {
                return None;
            }
            sym = Some(glabel(vb.id, &vb.name, vb.storage == Storage::Static));
            continue;
        }
        if t.ty.is_ptr() || !t.ty.is_integer() || t.ty.size(m) != 4 {
            return None;
        }
        let (x, k) = match &t.kind {
            ExprKind::Bin(BinOp::Mul, x, k) => match const_of(k) {
                Some(c) if c > 1 => (&**x, c),
                _ => return None,
            },
            ExprKind::Bin(BinOp::Shl, x, k) => match const_of(k) {
                Some(c) if (1..8).contains(&c) => (&**x, 1i64 << c),
                _ => return None,
            },
            _ => (t, 1),
        };
        terms.push((x, k));
    }
    Some(FarEl { sym: sym?, terms, disp })
}

/// An index worked out at -O 0: locals, parameters and constants, word
/// arithmetic and its helpers, nothing else read.
fn ix_plain(e: &Expr) -> bool {
    let mut ok = true;
    crate::ast::walk_expr(e, &mut |y| {
        ok &= match &y.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                !vb.global && vb.storage != Storage::Static && vb.storage != Storage::Extern && vb.ty.q & (Q_VOLATILE | Q_IO) == 0 && !vb.ty.is_array() && !vb.ty.is_float() && vb.ty.size(&Model::default()) <= 2
            }
            ExprKind::Const(_) | ExprKind::Cast(..) | ExprKind::Un(UnOp::Neg | UnOp::Not, _) => true,
            ExprKind::Bin(op, _, _) => !matches!(op, BinOp::LAnd | BinOp::LOr) && !y.ty.is_float(),
            _ => false,
        };
    });
    ok
}

impl<'a> Gen<'a> {
    /// -O 0, far data: `a[i] = f(b[j][k])`, the value one element of a far
    /// global read at computed indices, a helper in some index: every index
    /// first (the destination's into RL0, the row scaled into RL3, the
    /// column into RL2, RL2 only for the last with no call or shift after
    /// it), then the destination's address into RL0, the element's into
    /// RL2, the element read through it, the rest, the store (NOFARIXST;
    /// gold probes pa99 ag99_v v3, v4, v8, ag99_w w1, w2, w5-w7, w10, w12;
    /// pa93 ag93_r2's open item).
    pub(super) fn far_ix_store(&mut self, l: &Expr, r: &Expr, ty: &Ty) -> bool {
        if self.level() != 0 || self.f16 || !self.m.far_data || self.rt != 0 || self.taken_mask != 0 || self.call_addr.is_some() || std::env::var("NOFARIXST").is_ok() {
            return false;
        }
        let m = self.m.clone();
        let sz = ty.size(&m);
        if !ty.is_integer() || ty.is_ptr() || !matches!(sz, 1 | 2) || l.ty.q & (Q_VOLATILE | Q_IO) != 0 || !r.ty.is_integer() {
            return false;
        }
        let Some(dst) = far_el(l, &m) else { return false };
        if dst.terms.len() != 1 {
            return false;
        }
        // (the value's one far element)
        let mut els: Vec<*const Expr> = vec![];
        crate::ast::walk_expr(r, &mut |y| {
            if let ExprKind::Deref(_) = &y.kind {
                els.push(y as *const Expr);
            }
        });
        // (the element's own address: its operands read too)
        let [e] = els[..] else { return false };
        // (a node of r, which outlives this call)
        let e: &Expr = unsafe { &*e };
        let Some(src) = far_el(e, &m) else { return false };
        let esz = e.ty.size(&m);
        if !e.ty.is_integer() || !matches!(esz, 1 | 2) || e.ty.q & (Q_VOLATILE | Q_IO) != 0 || src.disp != 0 || src.terms.is_empty() || src.terms.len() > 2 {
            return false;
        }
        // (the rest: nothing read but the element, no helper)
        {
            let mut other2 = false;
            crate::ast::walk_expr(r, &mut |y| {
                if std::ptr::eq(y, e) {
                    return;
                }
                other2 |= matches!(y.kind, ExprKind::Deref(_));
            });
            let (_, x) = stand(e);
            let rest = hx_put(r, &[(e as *const Expr, x)]);
            let mut glob = false;
            crate::ast::walk_expr(&rest, &mut |y| match &y.kind {
                ExprKind::Var(v) => {
                    let vb = v.borrow();
                    glob |= vb.global || vb.storage == Storage::Static || vb.storage == Storage::Extern || vb.ty.q & (Q_VOLATILE | Q_IO) != 0;
                }
                ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Cond(..) | ExprKind::Comma(..) | ExprKind::Builtin(..) | ExprKind::Member(..) | ExprKind::Addr(_) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) => glob = true,
                _ => glob |= y.ty.is_float(),
            });
            if calls_helper(&rest) || other2 || glob {
                return false;
            }
        }
        let all: Vec<(&Expr, i64)> = dst.terms.iter().chain(src.terms.iter()).copied().collect();
        // (an index worked out, or a helper: else the plain way (pa99
        // ag99_w w13 `iv[k] = iv[i] + 1`, pa93 ag93_r2 x7 `ti[i & 7] = ti[k & 7] + 1`))
        let var_ix = |x: &Expr| matches!(&strip_casts(x).kind, ExprKind::Var(_));
        if !all.iter().all(|(x, _)| ix_plain(x)) || !all.iter().any(|(x, k)| calls_helper(x) || *k > 1 && k & (k - 1) != 0 || !var_ix(x)) {
            return false;
        }
        // (a row scaled by a helper: a local alone, or a helper inside)
        let simple = |x: &Expr| matches!(&strip_casts(x).kind, ExprKind::Var(_));
        for (x, k) in &all {
            let mul = *k > 1 && k & (k - 1) != 0;
            if mul && (*k > 15 || !(simple(x) || calls_helper(x))) {
                return false;
            }
        }
        // (two: the row, a product, then the column, a byte's, unscaled)
        let vs: Vec<(&Expr, i64)> = if src.terms.len() == 2 {
            let (a, b) = (src.terms[0], src.terms[1]);
            let row = |t: &(&Expr, i64)| t.1 > 1 && t.1 & (t.1 - 1) != 0;
            let (rw, cl) = if row(&a) && b.1 == 1 { (a, b) } else if row(&b) && a.1 == 1 { (b, a) } else { return false };
            vec![rw, cl]
        } else {
            src.terms.clone()
        };
        let pow2 = |k: i64| k > 1 && k & (k - 1) == 0;
        let shifts = pow2(dst.terms[0].1) || vs.iter().any(|t| pow2(t.1));
        // (each value term's register: RL2 for one with no call or shift
        // after it, else RL3)
        let mut regs: Vec<u8> = vec![];
        for (n, _) in vs.iter().enumerate() {
            let later_call = vs[n + 1..].iter().any(|(x, k)| calls_helper(x) || *k > 1 && k & (k - 1) != 0);
            let r = if !later_call && !shifts && !regs.contains(&2) { 2 } else if !regs.contains(&3) { 3 } else { return false };
            regs.push(r);
        }
        // (one term in RL3: only with a shift after it)
        if vs.len() == 1 && regs[0] == 3 && !pow2(vs[0].1) {
            return false;
        }
        if vs.len() == 2 && regs != [3, 2] {
            return false;
        }
        let st = self.hx_save();
        let ix = |g: &mut Self, x: &Expr, k: i64, hold: u8| {
            let mul = k > 1 && k & (k - 1) != 0;
            let tm = g.taken_mask;
            g.taken_mask |= hold;
            let widen = |g: &mut Self, x: &Expr| {
                g.ev(x);
                if x.ty.size(&g.m) <= 2 {
                    g.emit0(if x.ty.is_signed() { "EXTW" } else { "ZEXTW" });
                }
            };
            if mul {
                let h = "MULUL";
                if simple(x) {
                    g.emit("MOVN", &format!("A, #{}", k));
                    g.emit0("ZEXTW");
                    g.use_reg(4);
                    g.use_reg(5);
                    g.emit("MOVL", "RL2, A");
                    widen(g, x);
                } else {
                    widen(g, x);
                    g.use_reg(4);
                    g.use_reg(5);
                    g.emit("MOVL", "RL2, A");
                    g.emit("MOVN", &format!("A, #{}", k));
                    g.emit0("ZEXTW");
                }
                g.call_helper(h);
            } else {
                widen(g, x);
            }
            g.taken_mask = tm;
        };
        // (the indices)
        ix(self, dst.terms[0].0, dst.terms[0].1, 0);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        let mut hold: u8 = 0x03;
        for ((x, k), r) in vs.iter().zip(&regs) {
            ix(self, x, *k, hold);
            self.use_reg(2 * *r as usize);
            self.use_reg(2 * *r as usize + 1);
            self.emit("MOVL", &format!("RL{}, A", r));
            hold |= 3 << (2 * r);
        }
        // (the destination's address)
        let sh = |k: i64| k.trailing_zeros();
        if pow2(dst.terms[0].1) {
            self.emit("MOVL", "A, RL0");
            self.emit("MOV", &format!("R0, #{}", sh(dst.terms[0].1)));
            self.emit("LSLL", "A, R0");
            self.emit("ADDL", &format!("A, #{}", dst.sym));
        } else {
            self.emit("MOVL", &format!("A, #{}", dst.sym));
            self.emit("ADDL", "A, RL0");
        }
        self.emit("MOVL", "RL0, A");
        // (the element's)
        if vs.len() == 2 {
            self.emit("MOVL", "A, RL3");
            self.emit("ADDL", "A, RL2");
            self.emit("ADDL", &format!("A, #{}", src.sym));
        } else if regs[0] == 3 {
            self.emit("MOVL", "A, RL3");
            self.emit("MOV", &format!("R0, #{}", sh(vs[0].1)));
            self.emit("LSLL", "A, R0");
            self.emit("ADDL", &format!("A, #{}", src.sym));
        } else {
            self.emit("MOVL", &format!("A, #{}", src.sym));
            self.emit("ADDL", "A, RL2");
        }
        self.emit("MOVL", "RL2, A");
        // (the rest, the element read through RL2)
        let (v, x) = stand(e);
        HELD.with(|h| h.borrow_mut().push((v, Mem::RegL(2, 0))));
        let rest = hx_put(r, &[(e as *const Expr, x)]);
        // (a cast to the stored size: the store narrows it)
        let mut rest = &rest;
        while let ExprKind::Cast(y, _) = &rest.kind {
            if rest.ty.is_integer() && rest.ty.size(&m) == sz && y.ty.is_integer() && y.ty.size(&m) >= sz {
                rest = y;
            } else {
                break;
            }
        }
        let rest = rest.clone();
        let tm = self.taken_mask;
        self.taken_mask |= 0x33;
        self.rt = 4;
        self.ev(&rest);
        self.rt = 0;
        self.taken_mask = tm;
        self.store_mem(&Mem::RegL(0, dst.disp as i32), ty);
        HELD.with(|h| h.borrow_mut().truncate(st.nh));
        if self.hx_ran_out(st.n0) {
            self.hx_restore(st);
            return false;
        }
        true
    }
}

/// A far global array element's address: its symbol, the constant
/// displacement and the long index terms as written (each whole, its
/// scaling with it).
fn far_terms<'e>(e: &'e Expr, m: &Model) -> Option<(String, i64, Vec<&'e Expr>, Option<&'e Expr>)> {
    let ExprKind::Deref(p) = &e.kind else { return None };
    if !p.ty.is_far_ptr(m) {
        return None;
    }
    fn flat<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>, d: &mut i64) -> Option<()> {
        match &e.kind {
            ExprKind::Bin(BinOp::Add, a, b) if e.ty.is_ptr() || e.ty.is_integer() && e.ty.size(&Model::default()) == 4 && (a.ty.size(&Model::default()) == 4 && b.ty.size(&Model::default()) == 4) => {
                flat(a, out, d)?;
                flat(b, out, d)
            }
            ExprKind::Cast(x, _) if e.ty.is_ptr() && x.ty.is_ptr() => flat(x, out, d),
            _ => {
                if let Some(c) = const_of(e) {
                    *d += c;
                } else {
                    out.push(e);
                }
                Some(())
            }
        }
    }
    let mut ts = vec![];
    let mut disp = 0;
    flat(p, &mut ts, &mut disp)?;
    let mut sym = None;
    let mut base = None;
    let mut terms = vec![];
    for t in ts {
        if let ExprKind::Addr(x) = &t.kind {
            let ExprKind::Var(v) = &x.kind else { return None };
            let vb = v.borrow();
            if sym.is_some() || !vb.ty.is_array() || vb.ty.q & (Q_VOLATILE | Q_IO) != 0 {
                return None;
            }
            if vb.global || vb.storage == Storage::Static {
                sym = Some(glabel(vb.id, &vb.name, vb.storage == Storage::Static));
            } else if vb.storage == Storage::Auto && !vb.param && std::env::var("NOFXULOC").is_err() {
                // (a local array: its address made from the frame)
                sym = Some(String::new());
                base = Some(t);
            } else {
                return None;
            }
            continue;
        }
        if t.ty.is_ptr() || !t.ty.is_integer() || t.ty.size(m) != 4 {
            return None;
        }
        terms.push(t);
    }
    Some((sym?, disp, terms, base))
}

/// A term's word index under its widening and its power-of-two scaling
/// (none for a product made by MULL): the index and the scale.
fn term_word<'e>(t: &'e Expr, m: &Model) -> Option<(&'e Expr, i64)> {
    let (x, k) = match &t.kind {
        ExprKind::Bin(BinOp::Mul, x, k) => match const_of(k) {
            Some(c) if c > 1 && c & (c - 1) == 0 => (&**x, c),
            _ => return None,
        },
        ExprKind::Bin(BinOp::Shl, x, k) => match const_of(k) {
            Some(c) if (1..8).contains(&c) => (&**x, 1i64 << c),
            _ => return None,
        },
        _ => (t, 1),
    };
    let ExprKind::Cast(w, _) = &x.kind else { return None };
    if !w.ty.is_integer() || w.ty.is_ptr() || w.ty.size(m) != 2 || x.ty.size(m) != 4 {
        return None;
    }
    Some((&**w, k))
}

/// An index worked out of word variables (globals too) and constants
/// with word arithmetic and its helpers, nothing else read.
fn ix_words(e: &Expr) -> bool {
    let mut ok = true;
    crate::ast::walk_expr(e, &mut |y| {
        ok &= match &y.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                vb.ty.q & (Q_VOLATILE | Q_IO) == 0 && !vb.ty.is_array() && !vb.ty.is_float() && !vb.ty.is_ptr() && vb.ty.size(&Model::default()) <= 2
            }
            ExprKind::Const(_) | ExprKind::Cast(..) | ExprKind::Un(UnOp::Neg | UnOp::Not, _) => true,
            ExprKind::Bin(op, _, _) => !matches!(op, BinOp::LAnd | BinOp::LOr) && !y.ty.is_float(),
            _ => false,
        };
    });
    ok
}

/// The same index, structurally.
fn same_ix(a: &Expr, b: &Expr) -> bool {
    if a.ty.size(&Model::default()) != b.ty.size(&Model::default()) || a.ty.is_signed() != b.ty.is_signed() {
        return false;
    }
    match (&a.kind, &b.kind) {
        (ExprKind::Bin(o1, a1, b1), ExprKind::Bin(o2, a2, b2)) => o1 == o2 && same_ix(a1, a2) && same_ix(b1, b2),
        (ExprKind::Un(o1, a1), ExprKind::Un(o2, a2)) => o1 == o2 && same_ix(a1, a2),
        (ExprKind::Cast(a1, _), ExprKind::Cast(a2, _)) => same_ix(a1, a2),
        (ExprKind::Const(k1), ExprKind::Const(k2)) => k1 == k2,
        (ExprKind::Var(v1), ExprKind::Var(v2)) => Rc::ptr_eq(v1, v2),
        _ => false,
    }
}

/// A short form of `e` (DBGFXU).
pub(super) fn sx(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Var(v) => v.borrow().name.to_string(),
        ExprKind::Const(c) => c.to_string(),
        ExprKind::Cast(x, _) => format!("({}){}", e.ty.size(&Model::default()), sx(x)),
        ExprKind::Bin(op, a, b) => format!("({} {:?} {})", sx(a), op, sx(b)),
        ExprKind::Un(op, a) => format!("{:?}{}", op, sx(a)),
        ExprKind::Deref(a) => format!("*{}", sx(a)),
        ExprKind::Addr(a) => format!("&{}", sx(a)),
        ExprKind::Assign(op, a, b) => format!("({} ={:?} {})", sx(a), op, sx(b)),
        _ => "?".to_string(),
    }
}

/// A unit's register.
fn unit_reg_names(r: &HR) -> Vec<&'static str> {
    match r {
        HR::W(0) => vec!["RW0", "RL0"],
        HR::W(1) => vec!["RW1", "RL0"],
        HR::W(4) => vec!["RW4", "RL2", "R0", "R1"],
        HR::L(0) => vec!["RW0", "RW1", "RL0"],
        HR::L(2) => vec!["RW4", "RW5", "RL2", "R0", "R1", "R2", "R3"],
        HR::L(3) => vec!["RW6", "RW7", "RL3", "R4", "R5", "R6", "R7"],
        _ => vec![],
    }
}

impl<'a> Gen<'a> {
    /// -O 1 and -O 3, far data: `D = V`, D an element of a far global
    /// array, V reading one other element, every index term of both calling
    /// a helper: the helper units first, in the order written (an element
    /// with two such terms: each term whole, scaled; with one: its product
    /// by MULL whole, else the word helper alone), each into a register
    /// (words in RW0, RW1 while free, the last in RW4; longs in RL0 while
    /// free, the last in RL2, the others in RL3); then the destination's
    /// address, then the element's, each into the first of RL0, RL2, RL3
    /// free and kept from what follows; the element read, the rest, the
    /// store (NOFXUNIT; gold probes pa102 ag102_g h2-h5, h7, h8, h10-h12,
    /// h14, ag102_b b2, b6, ag102_e e3; gold spills to the frame where
    /// these do not fit (h1, h9): not so here).
    pub(super) fn far_unit_store<'e>(&mut self, l: &'e Expr, r: &'e Expr, ty: &Ty) -> bool {
        if !(1..=3).contains(&self.level()) || self.f16 || !self.m.far_data || self.rt != 0 || self.taken_mask != 0 || self.call_addr.is_some() || std::env::var("NOFXUNIT").is_ok() {
            return false;
        }
        let m = self.m.clone();
        if std::env::var("DBGFXU").is_ok() {
            eprintln!("FXU {} = {}", sx(l), sx(r));
        }
        let sz = ty.size(&m);
        if !ty.is_integer() || ty.is_ptr() || !matches!(sz, 1 | 2) || l.ty.q & (Q_VOLATILE | Q_IO) != 0 || !r.ty.is_integer() || r.ty.is_ptr() {
            return false;
        }
        let Some((dsym, ddisp, dterms, dbase)) = far_terms(l, &m) else { return false };
        // (the value's one element)
        let mut els: Vec<*const Expr> = vec![];
        crate::ast::walk_expr(r, &mut |y| {
            if let ExprKind::Deref(_) = &y.kind {
                els.push(y as *const Expr);
            }
        });
        let [e] = els[..] else { return false };
        // (a node of r, which outlives this call)
        let e: &Expr = unsafe { &*e };
        let Some((ssym, sdisp, sterms, sbase)) = far_terms(e, &m) else { return false };
        // (local arrays: both, and no displacement)
        let local = dbase.is_some();
        if local != sbase.is_some() || local && (ddisp != 0 || sdisp != 0) {
            return false;
        }
        let esz = e.ty.size(&m);
        if !e.ty.is_integer() || e.ty.is_ptr() || !matches!(esz, 1 | 2) || e.ty.q & (Q_VOLATILE | Q_IO) != 0 {
            return false;
        }
        // (every term a helper's, each index worked out of locals and
        // constants alone)
        let all: Vec<&Expr> = dterms.iter().chain(sterms.iter()).copied().collect();
        if dterms.is_empty() || sterms.is_empty() || all.iter().any(|t| !calls_helper(t) || has_call(t) || !ix_words(t)) {
            return false;
        }
        // (the rest: nothing read but the element and locals, no helper)
        let (sv, sx) = stand(e);
        let rest = hx_put(r, &[(e as *const Expr, sx)]);
        {
            let mut bad = calls_helper(&rest);
            crate::ast::walk_expr(&rest, &mut |y| match &y.kind {
                ExprKind::Var(v) => {
                    let vb = v.borrow();
                    bad |= (vb.global || vb.storage == Storage::Static || vb.storage == Storage::Extern) || vb.ty.q & (Q_VOLATILE | Q_IO) != 0;
                }
                ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Cond(..) | ExprKind::Comma(..) | ExprKind::Builtin(..) | ExprKind::Member(..) | ExprKind::Addr(_) | ExprKind::Deref(_) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) => bad = true,
                _ => bad |= y.ty.is_float(),
            });
            if bad {
                return false;
            }
        }
        // (the units: per element, (unit, its term, word scale))
        struct El<'e> {
            sym: String,
            disp: i64,
            terms: Vec<&'e Expr>,
            units: Vec<(&'e Expr, i64)>,
        }
        let mk = |sym: String, disp: i64, terms: Vec<&'e Expr>| -> Option<El<'e>> {
            let mut units = vec![];
            if terms.len() >= 2 {
                for t in &terms {
                    units.push((*t, 0));
                }
            } else {
                let t = terms[0];
                match term_word(t, &m) {
                    Some((w, k)) if is_helper(strip_casts(w), &m) && std::ptr::eq(strip_casts(w), w) => units.push((w, k)),
                    Some(_) => return None,
                    None => {
                        // (a product by MULL)
                        let ExprKind::Bin(BinOp::Mul, _, k) = &t.kind else { return None };
                        const_of(k.as_ref()).filter(|c| *c > 1 && c & (c - 1) != 0)?;
                        units.push((t, 0));
                    }
                }
            }
            Some(El { sym, disp, terms, units })
        };
        // (a node of l and r, which outlive this call)
        let (Some(de), Some(se)) = (mk(dsym, ddisp, dterms), mk(ssym, sdisp, sterms)) else { return false };
        let els = [de, se];
        // (a term the same as one before: that one's register (gold probe
        // ag102_b b2: `g1[gi % 3][gj % 5] = g3[k % 3][gj % 5]`))
        let mut units: Vec<(&Expr, i64)> = vec![];
        let mut uses: Vec<Vec<usize>> = vec![vec![], vec![]];
        let mut alias: Vec<(*const Expr, usize)> = vec![];
        for (k, el) in els.iter().enumerate() {
            for u in &el.units {
                match units.iter().position(|(x, s)| *s == u.1 && same_ix(x, u.0)) {
                    Some(i) if std::env::var("NOFXUSAME").is_err() => {
                        alias.push((u.0 as *const Expr, i));
                        uses[k].push(i);
                    }
                    _ => {
                        uses[k].push(units.len());
                        units.push(*u);
                    }
                }
            }
        }
        // (four: two rows and two columns, gold probes ag102_h i1, i3, i4,
        // i7, i8: the rows in the frame, the columns in RL3 and RL2
        // (NOFXU4))
        let four = units.len() == 4 && uses[0].len() == 2 && uses[1].len() == 2 && uses[1].iter().all(|i| *i >= 2) && std::env::var("NOFXU4").is_err();
        if units.len() < 2 || units.len() > 3 && !four || local && !four {
            return false;
        }
        // (the registers: none a register variable's)
        let rv: Vec<u8> = self.reg_vars.values().copied().collect();
        let free = |w: usize| !rv.contains(&(w as u8));
        let mut low: Vec<usize> = [0usize, 1].into_iter().filter(|w| free(*w)).collect();
        let mut regs: Vec<HR> = vec![];
        let mut slots: Vec<Option<i32>> = vec![None; units.len()];
        let frame0 = self.f.as_ref().map(|f| (f.frame, f.hsum_slots, f.fxu_slots));
        if four {
            if !(0..8).all(free) || units.iter().any(|(u, _)| u.ty.size(&m) != 4) {
                return false;
            }
            let fr = self.f.as_mut().unwrap();
            let b = if local {
                // (local arrays: a third slot for the destination's
                // address, gold probe ag102_j k1, k2 (NOFXULOC))
                if fr.fxu_slots.is_none() {
                    fr.frame += 12;
                    fr.fxu_slots = Some(-fr.frame);
                }
                fr.fxu_slots.unwrap()
            } else {
                if fr.hsum_slots.is_none() {
                    fr.frame += 8;
                    fr.hsum_slots = Some(-fr.frame);
                }
                fr.hsum_slots.unwrap()
            };
            slots = vec![Some(b), None, Some(b + 4), None];
            // (a slot's stand-in register: none of the eight)
            regs = vec![HR::L(9), HR::L(3), HR::L(10), HR::L(2)];
        }
        for (i, (u, _)) in units.iter().enumerate() {
            if four {
                break;
            }
            let last = i + 1 == units.len();
            let long = u.ty.size(&m) == 4;
            let r = if !long {
                if !low.is_empty() {
                    HR::W(low.remove(0))
                } else if last && free(4) {
                    HR::W(4)
                } else {
                    return false;
                }
            } else if low.len() == 2 {
                low.clear();
                HR::L(0)
            } else if last && free(4) && free(5) {
                HR::L(2)
            } else if free(6) && free(7) && !regs.contains(&HR::L(3)) {
                HR::L(3)
            } else {
                return false;
            };
            regs.push(r);
        }
        let st = self.hx_save();
        // (the units, each made with those before it kept)
        let mut live: Vec<usize> = vec![];
        let mut subs: Vec<(*const Expr, Expr)> = vec![];
        for ((u, _), r) in units.iter().zip(&regs) {
            let tm = self.taken_mask;
            for w in &live {
                self.taken_mask |= 1 << w;
            }
            self.rt = [0usize, 1, 4, 5, 6, 7].into_iter().find(|w| !live.contains(w)).unwrap_or(7);
            let hz = HOISTING.with(|x| x.replace(true));
            self.ev(u);
            HOISTING.with(|x| x.set(hz));
            self.taken_mask = tm;
            self.rt = 0;
            let (v, x) = stand(u);
            if let Some(off) = slots[subs.len()] {
                self.emit("MOVL", &format!("@RW3+{}, A", off));
                HELD.with(|hd| hd.borrow_mut().push((v, Mem::Frame(off))));
            } else {
                live.extend(r.words());
                for w in r.words() {
                    self.use_reg(w);
                }
                self.emit(if r.long() { "MOVL" } else { "MOVW" }, &format!("{}, A", r.name()));
                HELD.with(|hd| hd.borrow_mut().push((v, Mem::Sym(r.name(), 0, Space::Near))));
            }
            subs.push((*u as *const Expr, x));
        }
        for (p, i) in &alias {
            let x = subs[*i].1.clone();
            subs.push((*p, x));
        }
        // (local arrays: the destination's address into its slot, the
        // element's into RL0, the destination's read back into RL0 for
        // the store)
        if local {
            let (Some(a), Some(b)) = (slots[0], slots[2]) else { self.hx_restore(st); self.fxu_undo(frame0); return false };
            let c = b + 4;
            let (Some(db), Some(sb)) = (dbase, sbase) else { unreachable!() };
            let n0 = self.out.len();
            self.rt = 0;
            self.taken_mask = 0xf0;
            self.ev(db);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.emit("MOVL", &format!("A, @RW3+{}", a));
            self.emit("ADDL", "A, RL3");
            self.emit("ADDL", "A, RL0");
            self.emit("MOVL", &format!("@RW3+{}, A", c));
            self.taken_mask = 0x30;
            self.ev(sb);
            self.emit("MOVL", "RL3, A");
            self.emit("MOVL", &format!("A, @RW3+{}", b));
            self.emit("ADDL", "A, RL2");
            self.emit("ADDL", "A, RL3");
            self.emit("MOVL", "RL0, A");
            self.taken_mask = 0;
            let bad = self.out[n0..].iter().filter(|l| matches!(l, Line::Ins(o, _) if o != "MOVL" && o != "ADDL")).any(|l| ["RL2", "RW4", "RW5", "R0", "R1", "R2", "R3", "RL3", "RW6", "RW7"].iter().any(|n| writes(l, n)));
            HELD.with(|h| h.borrow_mut().push((sv, Mem::RegL(0, 0))));
            let mut rest = &rest;
            while let ExprKind::Cast(y, _) = &rest.kind {
                if rest.ty.is_integer() && rest.ty.size(&m) == sz && y.ty.is_integer() && y.ty.size(&m) >= sz {
                    rest = y;
                } else {
                    break;
                }
            }
            let rest = rest.clone();
            self.taken_mask = 0x03;
            self.rt = 4;
            let nr = self.out.len();
            self.ev(&rest);
            self.rt = 0;
            self.taken_mask = 0;
            let clob = self.out[nr..].iter().any(|l| ["RL0", "RW0", "RW1"].iter().any(|n| writes(l, n)));
            self.emit("MOVW", &format!("RW0, @RW3+{}", c));
            self.emit("MOVW", &format!("RW1, @RW3+{}", c + 2));
            self.store_mem(&Mem::RegL(0, 0), ty);
            HELD.with(|h| h.borrow_mut().truncate(st_nh(&st)));
            if bad || clob || self.hx_ran_out(st_n0(&st)) {
                self.hx_restore(st);
                self.fxu_undo(frame0);
                return false;
            }
            return true;
        }
        // (an element's address into A from its held units)
        let addr = |g: &mut Self, el: &El, subs: &[(*const Expr, Expr)]| {
            let s = |d: i64| if d == 0 { el.sym.clone() } else { format!("{}{:+}", el.sym, d) };
            if el.terms.len() >= 2 {
                for (i, t) in el.terms.iter().enumerate() {
                    let x = hx_put(t, subs);
                    if i == 0 {
                        g.ev(&x);
                    } else {
                        let Some(h) = held(&x) else { return false };
                        g.emit("ADDL", &format!("A, {}", h.fmt()));
                    }
                }
                g.emit("ADDL", &format!("A, #{}", s(el.disp)));
            } else if el.units[0].1 == 0 {
                let x = hx_put(el.terms[0], subs);
                let Some(Mem::Sym(n, _, _)) = held(&x) else { return false };
                if el.disp == 0 {
                    g.emit("MOVL", &format!("A, #{}", s(0)));
                    g.emit("ADDL", &format!("A, {}", n));
                } else {
                    g.emit("MOVL", &format!("A, {}", n));
                    g.emit("ADDL", &format!("A, #{}", s(el.disp)));
                }
            } else {
                let x = hx_put(el.terms[0], subs);
                g.ev(&x);
                g.emit("ADDL", &format!("A, #{}", s(el.disp)));
            }
            true
        };
        // (the element's address made first, to see what it sets: the
        // destination's register not one it overwrites)
        let regs_of = |k: usize| -> Vec<HR> { uses[k].iter().map(|i| regs[*i]).collect() };
        let probe = self.hx_save();
        let ok = addr(self, &els[1], &subs);
        let s_lines: Vec<Line> = self.out[probe.n0..].to_vec();
        self.hx_restore(probe);
        if !ok {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        }
        let sets = |ls: &[Line], names: &[&str]| ls.iter().any(|l| names.iter().any(|n| writes(l, n)));
        let cands: [(u8, HR); 3] = [(0, HR::L(0)), (2, HR::L(2)), (3, HR::L(3))];
        let s_regs = regs_of(1);
        let busy = |rr: &HR, held: &[HR]| -> bool {
            let ws = rr.words();
            held.iter().any(|h| h.words().iter().any(|w| ws.contains(w)))
        };
        let pick = |held: &[HR], avoid: &[Line]| -> Option<u8> {
            cands.iter().find(|(n, h)| {
                !busy(h, held) && h.words().iter().all(|w| free(*w)) && !sets(avoid, &unit_reg_names(&HR::L(*n as usize)))
            }).map(|(n, _)| *n)
        };
        let Some(dr) = pick(&s_regs, &s_lines) else {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        };
        // (the destination's address; the value's units not overwritten)
        let nd = self.out.len();
        if !addr(self, &els[0], &subs) {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        }
        if s_regs.iter().any(|h| sets(&self.out[nd..], &unit_reg_names(h))) {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        }
        self.use_reg(2 * dr as usize);
        self.use_reg(2 * dr as usize + 1);
        self.emit("MOVL", &format!("RL{}, A", dr));
        let Some(sr) = pick(&[HR::L(dr as usize)], &[]) else {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        };
        let ns = self.out.len();
        addr(self, &els[1], &subs);
        if sets(&self.out[ns..], &unit_reg_names(&HR::L(dr as usize))) {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        }
        self.use_reg(2 * sr as usize);
        self.use_reg(2 * sr as usize + 1);
        self.emit("MOVL", &format!("RL{}, A", sr));
        // (the rest, the element read through its register)
        HELD.with(|h| h.borrow_mut().push((sv, Mem::RegL(sr, 0))));
        let mut rest = &rest;
        while let ExprKind::Cast(y, _) = &rest.kind {
            if rest.ty.is_integer() && rest.ty.size(&m) == sz && y.ty.is_integer() && y.ty.size(&m) >= sz {
                rest = y;
            } else {
                break;
            }
        }
        let rest = rest.clone();
        let tm = self.taken_mask;
        self.taken_mask |= 3 << (2 * dr);
        self.rt = if dr == 2 { 6 } else { 4 };
        let nr = self.out.len();
        self.ev(&rest);
        self.rt = 0;
        self.taken_mask = tm;
        let clob = sets(&self.out[nr..], &unit_reg_names(&HR::L(dr as usize)));
        self.store_mem(&Mem::RegL(dr, 0), ty);
        HELD.with(|h| h.borrow_mut().truncate(st_nh(&st)));
        if clob || self.hx_ran_out(st_n0(&st)) {
            self.hx_restore(st);
            self.fxu_undo(frame0);
            return false;
        }
        true
    }
}

impl<'a> Gen<'a> {
    /// The frame as it was before far_unit_store's slots.
    fn fxu_undo(&mut self, frame0: Option<(i32, Option<i32>, Option<i32>)>) {
        if let (Some(f), Some((fr, hs, xs))) = (self.f.as_mut(), frame0) {
            f.frame = fr;
            f.hsum_slots = hs;
            f.fxu_slots = xs;
        }
    }
}

fn st_nh(s: &HxState) -> usize {
    s.nh
}

fn st_n0(s: &HxState) -> usize {
    s.n0
}
