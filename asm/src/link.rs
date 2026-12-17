//! The linker: combines the sections of our objects, places them,
//! resolves symbols and relocates. The rules, and the probes that showed
//! them, are in NOTES.md.

use std::collections::HashMap;

use crate::abs::{Abs, AbsSection};
use crate::expr::{NameOp, UnOp};
use crate::obj::{Object, SymDef};
use crate::value::{FixKind, RExpr};

/// One `-sc` item: section names (wildcards allowed), an optional
/// content type, and an optional start address.
#[derive(Clone, Debug)]
pub struct ScItem {
    pub names: Vec<String>,
    pub kind: Option<String>,
    pub addr: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub sc: Vec<ScItem>,
    /// -ro / -ra areas: name -> (start, end)
    pub areas: HashMap<String, (u32, u32)>,
    pub entry: Option<String>,
}

/// Parses one `-sc` argument: `A+B/code=0x1000,C=0x2000,...`.
pub fn parse_sc(arg: &str, areas: &HashMap<String, (u32, u32)>) -> Result<Vec<ScItem>, String> {
    let mut out = Vec::new();
    for item in arg.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let (lhs, rhs) = match item.split_once('=') {
            Some((l, r)) => (l, Some(r.trim())),
            None => (item, None),
        };
        let mut parts = lhs.split('/');
        let names: Vec<String> = parts.next().unwrap_or("").split('+').map(|s| s.trim().trim_matches('"').to_string()).collect();
        let mut kind = None;
        for p in parts {
            let p = p.trim().to_ascii_uppercase();
            if !matches!(p.as_str(), "BYTE" | "WORD" | "PAGE") {
                kind = Some(p);
            }
        }
        let addr = match rhs {
            None => None,
            Some(r) => Some(match areas.get(r) {
                Some((s, _)) => *s,
                None => parse_num(r).ok_or_else(|| format!("bad address {r}"))?,
            }),
        };
        out.push(ScItem { names, kind, addr });
    }
    Ok(out)
}

pub fn parse_num(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()
    } else if let Some(h) = s.strip_prefix("H'").or_else(|| s.strip_prefix("h'")) {
        u32::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok()
    }
}

fn wild(pat: &str, s: &str) -> bool {
    match pat.split_once('*') {
        None => pat == s,
        Some((a, rest)) => {
            if !s.starts_with(a) {
                return false;
            }
            let s = &s[a.len()..];
            (0..=s.len()).any(|i| wild(rest, &s[i..]))
        }
    }
}

/// A section after combining: the pieces of every module that has it.
#[derive(Clone, Debug)]
struct Combined {
    name: String,
    kind: String,
    common: bool,
    locate: Option<u32>,
    /// (module, section index in the module)
    pieces: Vec<(usize, usize)>,
    addr: Option<u32>,
    size: u32,
}

pub struct Linked {
    pub abs: Abs,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub map: String,
}

fn align_up(a: u32, al: u32) -> u32 {
    if al <= 1 { a } else { a.div_ceil(al) * al }
}

pub fn link(objs: &[Object], opt: &Options) -> Linked {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    // located sections: a name given twice (W1307L, once a name)
    // (vector probes twofiles, reset8, defvect2: FLNK907S's messages)
    {
        let mut loc: Vec<(u32, u32, &str)> = Vec::new();
        for o in objs {
            for s in &o.sections {
                if let Some(a) = s.locate {
                    loc.push((a, s.size, s.name.as_str()));
                }
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut dup: Vec<&str> = Vec::new();
        for &(_, _, n) in &loc {
            if seen.contains(&n) {
                if !dup.contains(&n) {
                    dup.push(n);
                }
            } else {
                seen.push(n);
            }
        }
        for n in dup {
            warnings.push(format!("*** W1307L: Duplicate section name exist ({})", n));
        }
    }

    // combine sections in order of first appearance
    let mut comb: Vec<Combined> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for (m, o) in objs.iter().enumerate() {
        for (i, s) in o.sections.iter().enumerate() {
            let common = s.kind.eq_ignore_ascii_case("COMMON");
            if s.locate.is_some() {
                comb.push(Combined {
                    name: s.name.clone(),
                    kind: s.kind.clone(),
                    common,
                    locate: s.locate,
                    pieces: vec![(m, i)],
                    addr: s.locate,
                    size: s.size,
                });
                continue;
            }
            match by_name.get(&s.name) {
                Some(&c) => comb[c].pieces.push((m, i)),
                None => {
                    by_name.insert(s.name.clone(), comb.len());
                    comb.push(Combined {
                        name: s.name.clone(),
                        kind: s.kind.clone(),
                        common,
                        locate: None,
                        pieces: vec![(m, i)],
                        addr: None,
                        size: 0,
                    });
                }
            }
        }
    }

    // where each piece goes
    let mut piece_addr: HashMap<(usize, usize), u32> = HashMap::new();
    let place = |c: &mut Combined, at: u32, piece_addr: &mut HashMap<(usize, usize), u32>| -> u32 {
        if c.common {
            let al = objs[c.pieces[0].0].sections[c.pieces[0].1].align;
            let start = align_up(at, al);
            let mut size = 0;
            for &(m, i) in &c.pieces {
                piece_addr.insert((m, i), start);
                size = size.max(objs[m].sections[i].size);
            }
            c.addr = Some(start);
            c.size = size;
            return start + size;
        }
        let mut cur = at;
        let mut start = None;
        for &(m, i) in &c.pieces {
            let s = &objs[m].sections[i];
            cur = align_up(cur, s.align);
            start.get_or_insert(cur);
            piece_addr.insert((m, i), cur);
            cur += s.size;
        }
        let start = start.unwrap_or(at);
        c.addr = Some(start);
        c.size = cur - start;
        cur
    };
    for c in comb.iter_mut().filter(|c| c.locate.is_some()) {
        piece_addr.insert(c.pieces[0], c.locate.unwrap());
    }
    let mut cursor = 0u32;
    for item in &opt.sc {
        if let Some(a) = item.addr {
            cursor = a;
        }
        for pat in &item.names {
            for k in 0..comb.len() {
                let c = &comb[k];
                if c.locate.is_some() || c.addr.is_some() || !wild(pat, &c.name) {
                    continue;
                }
                if let Some(t) = &item.kind {
                    if !c.kind.eq_ignore_ascii_case(t) {
                        continue;
                    }
                }
                let mut c = comb[k].clone();
                cursor = place(&mut c, cursor, &mut piece_addr);
                comb[k] = c;
                if !pat.contains('*') {
                    break;
                }
            }
        }
    }
    // the rest follow the last placed section, in order of appearance
    for k in 0..comb.len() {
        if comb[k].addr.is_none() {
            let mut c = comb[k].clone();
            cursor = place(&mut c, cursor, &mut piece_addr);
            comb[k] = c;
        }
    }
    // a section over the end of its 64 KB bank (E4364L) or of memory
    // (W1306L); then each pair that overlaps, located or placed, by start
    // address, ties in object order (W1308L). One wholly past the end:
    // FLNK907S says nothing
    for c in &comb {
        let (a, end) = (c.addr.unwrap_or(0) as u64, c.addr.unwrap_or(0) as u64 + c.size as u64);
        if c.size > 0 && a <= 0xFF_FFFF && (a & 0xFFFF) + c.size as u64 > 0x1_0000 {
            errors.push(format!("*** E4364L: Exceeded maximum bank address ({})", c.name));
            if end > 0x100_0000 {
                warnings.push(format!("*** W1306L: Exceeded maximum address ({})", c.name));
            }
        }
    }
    {
        let mut by_addr: Vec<(u32, u32, &str)> = comb.iter().filter(|c| c.size > 0).map(|c| {
            // (what runs over the bank's end not counted (link probe 3))
            let a = c.addr.unwrap_or(0);
            (a, c.size.min(0x1_0000 - (a & 0xFFFF)), c.name.as_str())
        }).collect();
        by_addr.sort_by_key(|x| x.0);
        for (i, &(a, sa, na)) in by_addr.iter().enumerate() {
            for &(_, _, nb) in by_addr[i + 1..].iter().take_while(|x| x.0 < a + sa) {
                warnings.push(format!("*** W1308L: Overlap located section ({}, {})", na, nb));
            }
        }
    }
    // section starts by name, for section names used as terms
    let sec_start: HashMap<String, (u32, u32)> =
        comb.iter().filter(|c| c.locate.is_none()).map(|c| (c.name.clone(), (c.addr.unwrap(), c.size))).collect();

    // symbols
    let mut globals: HashMap<String, i64> = HashMap::new();
    let mut gsec: HashMap<String, u32> = HashMap::new();
    for (m, o) in objs.iter().enumerate() {
        for s in &o.symbols {
            if !s.global {
                continue;
            }
            let (v, base) = match s.def {
                SymDef::Abs(v) => (v, None),
                SymDef::Rel(i, off) => {
                    let b = piece_addr[&(m, i)];
                    (b as i64 + off, Some(objs_section_start(&comb, m, i)))
                }
            };
            if globals.insert(s.name.clone(), v).is_some() {
                errors.push(format!("*** E4317L: Duplicate symbol ({})", s.name));
            }
            if let Some(b) = base {
                gsec.insert(s.name.clone(), b);
            }
        }
    }
    // only symbols a field needs must be defined: FLNK907S says nothing
    // about a declared symbol that no field uses
    let mut undefined: Vec<String> = Vec::new();
    let mut unres: Vec<(usize, u32, String)> = Vec::new();

    // relocate: data records get their addresses, fixes are applied
    let mut records: Vec<(u32, Vec<u8>)> = Vec::new();
    for (m, o) in objs.iter().enumerate() {
        let first = records.len();
        // where each (section, offset) lands in this module's records
        let mut index: HashMap<usize, Vec<(u32, usize)>> = HashMap::new();
        for (sec, off, bytes) in &o.records {
            let base = piece_addr[&(m, *sec)];
            index.entry(*sec).or_default().push((*off, records.len()));
            records.push((base + off, bytes.clone()));
        }
        for v in index.values_mut() {
            v.sort();
        }
        for (i, s) in o.sections.iter().enumerate() {
            let base = piece_addr[&(m, i)];
            for f in &s.fixes {
                let ctx = Ctx { m, piece_addr: &piece_addr, globals: &globals, gsec: &gsec, sec_start: &sec_start, comb: &comb };
                let Some(v) = ctx.eval(&f.e) else {
                    let mut names = Vec::new();
                    ext_names(&f.e, &mut names);
                    for n in names {
                        // (one line a reference, as FLNK907S: in object
                        // order, then line order (probe unres))
                        if !globals.contains_key(&n) {
                            unres.push((m, f.line, format!("*** {}({}) E4305L: Unresolved external symbol ({n})", o.source, f.line)));
                            // (FLNK907S: E4305L, with the file and line of the first
                            // reference (rt probes: "drv.asm(136) E4305L"))
                            if !undefined.contains(&n) {
                                undefined.push(n);
                            }
                        }
                    }
                    continue;
                };
                let v = v as i32 as i64;
                let at = base + f.off;
                let Some(list) = index.get(&i) else { continue };
                let k = match list.binary_search_by(|(off, _)| off.cmp(&f.off)) {
                    Ok(k) => k,
                    Err(0) => continue,
                    Err(k) => k - 1,
                };
                let (roff, ri) = list[k];
                debug_assert!(ri >= first);
                let rel = (f.off - roff) as usize;
                let buf = &mut records[ri].1;
                if rel + f.kind.size() > buf.len() {
                    continue;
                }
                let msg = |code: &str, what: String| format!("*** {}({}) {code}: {what}", o.source, f.line);
                let out_of = |v: i64| format!("Value out of range (0x{:08X})", v as u32);
                match f.kind {
                    FixKind::U8 | FixKind::S8 => {
                        if !(-128..=255).contains(&v) {
                            errors.push(msg("E4329L", out_of(v)));
                        }
                        buf[rel] = v as u8;
                    }
                    FixKind::Dir8 => buf[rel] = v as u8,
                    FixKind::U16 => buf[rel..rel + 2].copy_from_slice(&(v as u16).to_le_bytes()),
                    FixKind::J16 => {
                        if (v as u32 >> 16) & 0xFF != (at >> 16) & 0xFF {
                            errors.push(msg("E4368L", format!("Referenced other bank symbol ({})", sym_name(&f.e))));
                        }
                        buf[rel..rel + 2].copy_from_slice(&(v as u16).to_le_bytes());
                    }
                    FixKind::U24 => buf[rel..rel + 3].copy_from_slice(&(v as u32).to_le_bytes()[..3]),
                    FixKind::U32 => buf[rel..rel + 4].copy_from_slice(&(v as u32).to_le_bytes()),
                    FixKind::Pc8(end) => {
                        let d = v - (base as i64 + end);
                        let d = d as i32 as i64;
                        if !(-128..=127).contains(&d) {
                            errors.push(msg("E4329L", out_of(d)));
                        }
                        buf[rel] = d as u8;
                    }
                    FixKind::Pc16(end) => {
                        let d = v - (base as i64 + end);
                        buf[rel..rel + 2].copy_from_slice(&(d as u16).to_le_bytes());
                    }
                    FixKind::U4 => {
                        if !(-8..=15).contains(&v) {
                            errors.push(msg("E4329L", out_of(v)));
                        }
                        buf[rel] = (buf[rel] & 0xF0) | (v as u8 & 0x0F);
                    }
                    FixKind::Bit(_) | FixKind::BitDir => {
                        let n = if let FixKind::Bit(n) = f.kind { n as usize } else { 1 };
                        let addr = v >> 3;
                        if f.kind == FixKind::Bit(1) && !(-128..=255).contains(&addr) {
                            errors.push(msg("E4329L", out_of(addr)));
                        }
                        buf[rel] = (buf[rel] & !7) | (v as u8 & 7);
                        for j in 0..n {
                            buf[rel + 1 + j] = (addr >> (8 * j)) as u8;
                        }
                    }
                }
            }
        }
    }
    unres.sort_by_key(|x| (x.0, x.1));
    errors.extend(unres.into_iter().map(|x| x.2));

    let mut abs = Abs { records, ..Default::default() };
    let mut placed: Vec<&Combined> = comb.iter().collect();
    placed.sort_by_key(|c| c.addr.unwrap_or(0));
    for c in &placed {
        abs.sections.push(AbsSection { name: c.name.clone(), kind: c.kind.clone(), start: c.addr.unwrap_or(0), size: c.size });
    }
    let mut names: Vec<_> = globals.iter().collect();
    names.sort();
    for (n, v) in names {
        abs.symbols.push((n.clone(), *v as u32 & 0xFFFFFF));
    }
    if let Some(e) = &opt.entry {
        match globals.get(e) {
            Some(v) => abs.entry = Some(*v as u32),
            None => abs.entry = parse_num(e),
        }
    }
    let map = make_map(&placed, &abs);
    Linked { abs, errors, warnings, map }
}

fn objs_section_start(comb: &[Combined], m: usize, i: usize) -> u32 {
    comb.iter().find(|c| c.pieces.contains(&(m, i))).and_then(|c| c.addr).unwrap_or(0)
}

fn ext_names(e: &RExpr, out: &mut Vec<String>) {
    match e {
        RExpr::Ext(n) => out.push(n.clone()),
        RExpr::Bin(_, a, b) => {
            ext_names(a, out);
            ext_names(b, out);
        }
        RExpr::Un(_, a) | RExpr::Name(_, a) => ext_names(a, out),
        _ => {}
    }
}

fn sym_name(e: &RExpr) -> String {
    match e {
        RExpr::Ext(n) | RExpr::SecName(n) => n.clone(),
        RExpr::Bin(_, a, b) => {
            let x = sym_name(a);
            if x.is_empty() { sym_name(b) } else { x }
        }
        RExpr::Un(_, a) | RExpr::Name(_, a) => sym_name(a),
        _ => String::new(),
    }
}

struct Ctx<'a> {
    m: usize,
    piece_addr: &'a HashMap<(usize, usize), u32>,
    globals: &'a HashMap<String, i64>,
    gsec: &'a HashMap<String, u32>,
    sec_start: &'a HashMap<String, (u32, u32)>,
    comb: &'a [Combined],
}

impl Ctx<'_> {
    fn eval(&self, e: &RExpr) -> Option<i64> {
        Some(match e {
            RExpr::Const(v) => *v,
            RExpr::Label(s, o) => self.piece_addr[&(self.m, *s)] as i64 + o,
            RExpr::Ext(n) => *self.globals.get(n)?,
            RExpr::Sec(s) => objs_section_start(self.comb, self.m, *s) as i64,
            RExpr::SecName(n) => self.sec_start.get(n)?.0 as i64,
            RExpr::Size(n) => self.sec_start.get(n)?.1 as i64,
            RExpr::Un(op, a) => {
                let a = self.eval(a)?;
                match op {
                    UnOp::Neg => a.wrapping_neg(),
                    UnOp::Plus => a,
                    UnOp::Not => !a,
                    UnOp::LNot => (a == 0) as i64,
                }
            }
            RExpr::Bin(op, a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                (op.apply(a, b)? as i32) as i64
            }
            RExpr::Name(op, a) => {
                let v = self.eval(a)?;
                match op {
                    NameOp::Bnksym => (v >> 16) & 0xFF,
                    NameOp::Bnksec => {
                        let base = match &**a {
                            RExpr::Ext(n) => self.gsec.get(n).map(|b| *b as i64).unwrap_or(v),
                            RExpr::Label(s, _) => objs_section_start(self.comb, self.m, *s) as i64,
                            _ => v,
                        };
                        (base >> 16) & 0xFF
                    }
                    NameOp::Page => (v >> 8) & 0xFF,
                    NameOp::Bitadr => v >> 3,
                    NameOp::Bitpos => v & 7,
                    NameOp::Sizeof => v,
                }
            }
        })
    }
}

fn make_map(placed: &[&Combined], abs: &Abs) -> String {
    let mut s = String::from("S_Addr. -E_Addr.   Size      Section Type Al     Sec.\n");
    for c in placed {
        let a = c.addr.unwrap_or(0);
        let end = if c.size == 0 { "........".to_string() } else { format!("{:08X}", a + c.size - 1) };
        let attr = if c.locate.is_some() { "ABS" } else { "REL" };
        s += &format!("{a:08X}-{end}  {:08X}  {:<5} {attr}  {}\n", c.size, c.kind, c.name);
    }
    s += "\nSymbol Value        Symbol Name\n";
    for (n, v) in &abs.symbols {
        s += &format!(" {v:08X}(ABS)      {n}\n");
    }
    s
}
