//! The assembler proper: statements, symbols, sections, passes.

use std::collections::HashMap;

use crate::encode::{self, Ctx, Ev, Fix};
use crate::expr::{BinOp, Expr, NameOp, UnOp, char_escape, parse_expr};
use crate::obj::{ObjFix, ObjSection, ObjSym, Object, SymDef};
use crate::syntax::{self, Operand, parse_line, parse_operand};
use crate::value::{FixKind, RExpr, Val};

#[derive(Clone, Debug)]
pub struct Stmt {
    pub line: usize,
    pub label: Option<String>,
    pub op: Option<String>,
    pub operands: Vec<String>,
    pub rest: String,
}

#[derive(Clone, Debug, PartialEq)]
enum SymVal {
    Abs(i64),
    Label(usize, i64),
}

#[derive(Clone, Debug)]
struct Sym {
    val: Option<SymVal>,
    /// statement index of the definition
    def: Option<usize>,
    global: bool,
    import: bool,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub kind: String,
    pub align: u32,
    pub locate: Option<u32>,
    pub lc: i64,
    pub size: i64,
    /// (offset, bytes) runs of initialised data
    pub chunks: Vec<(i64, Vec<u8>)>,
    pub fixes: Vec<(i64, Fix)>,
}

impl Section {
    fn put(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Some((off, v)) = self.chunks.last_mut() {
            if *off + v.len() as i64 == self.lc {
                v.extend_from_slice(bytes);
                self.lc += bytes.len() as i64;
                self.size = self.size.max(self.lc);
                return;
            }
        }
        self.chunks.push((self.lc, bytes.to_vec()));
        self.lc += bytes.len() as i64;
        self.size = self.size.max(self.lc);
    }
    fn skip(&mut self, n: i64) {
        self.lc += n;
        self.size = self.size.max(self.lc);
    }
}

/// One line of the listing-like dump: what the statement produced.
#[derive(Clone, Debug)]
pub struct DumpLine {
    pub line: usize,
    pub section: Option<usize>,
    pub loc: i64,
    pub bytes: Vec<u8>,
    /// the kinds of relocatable value on the line, as FASM907S's listing
    /// flags them: I (external), S (section term), R (label); empty if none
    pub flag: String,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub line: usize,
    pub msg: String,
}

pub struct Asm {
    stmts: Vec<Stmt>,
    syms: HashMap<String, Sym>,
    pub sections: Vec<Section>,
    cur: Option<usize>,
    /// statement being assembled
    at: usize,
    pass: u32,
    long: Vec<bool>,
    changed: bool,
    pub program: String,
    pub libraries: Vec<String>,
    pub diags: Vec<Diag>,
    pub warnings: Vec<Diag>,
    /// an error found while evaluating an expression that still lets the
    /// statement assemble (FASM907S keeps its bytes)
    soft_err: Option<String>,
    pub dump: Vec<DumpLine>,
    /// instruction operands, parsed once
    parsed: Vec<Option<Result<Vec<Operand>, String>>>,
    ended: bool,
    /// initialised data in the order it was emitted: (section, offset,
    /// bytes). A record grows while output stays in one section and is
    /// contiguous, up to 255 bytes, and never splits a unit (an
    /// instruction, a piece of an expansion, a data item).
    pub records: Vec<(usize, i64, Vec<u8>)>,
    /// the next output starts a new record
    rec_break: bool,
    /// bytes of FASM relocation entries in the current record
    rec_reloc: u32,
    /// source line of each fixup, by section and offset
    pub fix_lines: Vec<(usize, i64, usize)>,
}

/// Reads source text into statements: joins continuation lines and
/// removes comments.
pub fn read_source(text: &str) -> Vec<Stmt> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut pending = String::new();
    let mut pending_line = 0;
    for (i, raw) in text.lines().enumerate() {
        let raw = raw.trim_end_matches('\r');
        let s = syntax::strip_comments(raw, &mut in_block);
        if pending.is_empty() {
            pending_line = i + 1;
        }
        let t = s.trim_end();
        if let Some(body) = t.strip_suffix('\\') {
            pending.push_str(body);
            continue;
        }
        pending.push_str(&s);
        let l = parse_line(&pending);
        out.push(Stmt { line: pending_line, label: l.label, op: l.op, operands: l.operands, rest: l.rest });
        pending.clear();
    }
    out
}

fn is_debug_directive(op: &str) -> bool {
    op.starts_with("._")
}

impl Asm {
    pub fn new(stmts: Vec<Stmt>) -> Asm {
        let n = stmts.len();
        Asm {
            stmts,
            syms: HashMap::new(),
            sections: Vec::new(),
            cur: None,
            at: 0,
            pass: 0,
            long: vec![false; n],
            changed: false,
            program: String::new(),
            libraries: Vec::new(),
            diags: Vec::new(),
            warnings: Vec::new(),
            soft_err: None,
            dump: Vec::new(),
            parsed: vec![None; n],
            ended: false,
            records: Vec::new(),
            rec_break: false,
            rec_reloc: 0,
            fix_lines: Vec::new(),
        }
    }

    fn sym(&mut self, name: &str) -> &mut Sym {
        self.syms
            .entry(name.to_string())
            .or_insert(Sym { val: None, def: None, global: false, import: false })
    }

    /// Records where each symbol is defined, before the first pass.
    fn prescan(&mut self) {
        for i in 0..self.stmts.len() {
            let st = self.stmts[i].clone();
            if let Some(l) = &st.label {
                let s = self.sym(l);
                if s.def.is_none() {
                    s.def = Some(i);
                }
            }
            if let Some(op) = &st.op {
                let u = op.to_ascii_uppercase();
                if u == ".END" {
                    break;
                }
            }
        }
    }

    pub fn run(&mut self) {
        self.prescan();
        let mut pass = 1;
        loop {
            self.pass = pass;
            self.one_pass();
            if pass > 1 && !self.changed {
                break;
            }
            if pass > 60 {
                self.diags.push(Diag { line: 0, msg: "branch relaxation did not converge".into() });
                break;
            }
            pass += 1;
        }
    }

    fn one_pass(&mut self) {
        for s in &mut self.sections {
            s.lc = 0;
            s.size = 0;
            s.chunks.clear();
            s.fixes.clear();
        }
        self.cur = None;
        self.changed = false;
        self.records.clear();
        self.rec_break = false;
        self.rec_reloc = 0;
        self.fix_lines.clear();
        self.diags.clear();
        self.warnings.clear();
        self.dump.clear();
        self.ended = false;
        for i in 0..self.stmts.len() {
            if self.ended {
                break;
            }
            self.at = i;
            let st = self.stmts[i].clone();
            let before = self.cur.map(|c| self.sections[c].lc);
            self.soft_err = None;
            let r = self.stmt(i, &st);
            if let Err(msg) = r.and(self.soft_err.take().map_or(Ok(()), Err)) {
                self.diags.push(Diag { line: st.line, msg });
            }
            let _ = before;
        }
    }

    fn soft(&mut self, msg: &str) {
        if self.soft_err.is_none() {
            self.soft_err = Some(msg.to_string());
        }
    }

    /// `a:b` used as a value (probe p5): the byte holding bit b counted
    /// from byte a. E4516A when b is not a multiple of 8 (the bytes are
    /// kept); a negative, forward or relocatable bit part gives 0.
    fn ev_colon(&mut self, ea: &Expr, eb: &Expr, fwd: &mut bool) -> Result<Val, String> {
        const ILL: &str = "E4516A: Illegal term in expression";
        if matches!(ea, Expr::Bin(BinOp::Colon, ..)) {
            self.soft(ILL);
            return Ok(Val::Abs(0));
        }
        let a = self.ev(ea, fwd)?;
        let mut bf = false;
        let b = self.ev(eb, &mut bf)?;
        if bf {
            *fwd = true;
        }
        let b = match b {
            Val::Abs(b) if !bf => b,
            _ => {
                self.soft(ILL);
                return Ok(Val::Abs(0));
            }
        };
        if b < 0 {
            self.soft("E4516A: Illegal term in expression (bit position value)");
            return Ok(Val::Abs(0));
        }
        if b % 8 != 0 {
            self.soft(ILL);
        }
        Ok(match a {
            Val::Abs(a) => Val::Abs(w32(BinOp::Colon.apply(a, b).unwrap())),
            Val::Rel(r) => Val::Rel(if b % 8 == 0 { r.add_const(b >> 3) } else { r }),
        })
    }

    fn is_section_name(&self, name: &str) -> bool {
        self.sections.iter().any(|s| s.name == name)
    }

    fn define_label(&mut self, name: &str, i: usize) -> Result<(), String> {
        let v = match self.cur {
            Some(c) => {
                let s = &self.sections[c];
                match s.locate {
                    Some(base) => SymVal::Abs(base as i64 + s.lc),
                    None => SymVal::Label(c, s.lc),
                }
            }
            None => return Err("E4220A: label outside a section".into()),
        };
        self.set_sym(name, v, i)
    }

    fn set_sym(&mut self, name: &str, v: SymVal, i: usize) -> Result<(), String> {
        let s = self.sym(name);
        if s.def != Some(i) && s.def.is_some() {
            return Err(format!("E4106A: Symbol already defined ({name})"));
        }
        s.def = Some(i);
        if s.val.as_ref() != Some(&v) {
            s.val = Some(v);
            self.changed = true;
        }
        Ok(())
    }

    fn stmt(&mut self, i: usize, st: &Stmt) -> Result<(), String> {
        let op = st.op.as_deref().map(|s| s.to_ascii_uppercase());
        let opu = op.as_deref().unwrap_or("");
        // .EQU and .REG take the label as their name
        if opu == ".EQU" || opu == ".SET" {
            let name = st.label.clone().ok_or("E4223A: .EQU needs a name")?;
            let e = parse_expr(&st.rest)?;
            let ev = self.eval_expr(&e)?;
            let v = match ev.val {
                Val::Abs(v) => SymVal::Abs(v),
                Val::Rel(RExpr::Label(s, o)) => SymVal::Label(s, o),
                Val::Rel(_) => return Err("E4529A: .EQU needs an absolute or simple relative value".into()),
            };
            self.set_sym(&name, v, i)?;
            self.dump.push(DumpLine { line: st.line, section: None, loc: 0, bytes: vec![], flag: String::new() });
            return Ok(());
        }
        if let Some(l) = &st.label {
            if opu != ".SECTION" {
                self.define_label(l, i)?;
            }
        }
        if op.is_none() {
            return Ok(());
        }
        if is_debug_directive(opu) {
            return Ok(());
        }
        if opu.starts_with('.') {
            return self.directive(i, st, opu);
        }
        if opu.starts_with('#') {
            return Ok(());
        }
        self.instruction(i, st)
    }

    fn need_section(&self) -> Result<usize, String> {
        self.cur.ok_or_else(|| "E4220A: no .SECTION before code".to_string())
    }

    fn directive(&mut self, _i: usize, st: &Stmt, op: &str) -> Result<(), String> {
        let (base, size) = match op.split_once('.') {
            _ if op.len() > 1 => {
                let body = &op[1..];
                match body.split_once('.') {
                    Some((b, s)) => (b.to_string(), Some(s.to_string())),
                    None => (body.to_string(), None),
                }
            }
            _ => (op.to_string(), None),
        };
        match base.as_str() {
            "PROGRAM" => {
                self.program = st.rest.trim().to_string();
            }
            "END" => {
                self.ended = true;
            }
            "LIBRARY" => {
                let s = st.rest.trim().trim_matches('"').to_string();
                if self.pass == 1 {
                    self.libraries.push(s);
                }
            }
            "GLOBAL" | "EXPORT" | "IMPORT" => {
                for n in &st.operands {
                    let s = self.sym(n.trim());
                    if base == "IMPORT" {
                        s.import = true;
                    } else {
                        s.global = true;
                    }
                }
            }
            "SECTION" => self.section(st)?,
            "ALIGN" => {
                // ends the current data record, even when it moves nothing
                self.rec_break = true;
                let c = self.need_section()?;
                let n = self.abs_operand(&st.rest)?;
                if n > 0 {
                    let s = &mut self.sections[c];
                    let base = s.locate.unwrap_or(0) as i64;
                    let addr = base + s.lc;
                    let pad = (n - addr.rem_euclid(n)) % n;
                    s.skip(pad);
                    // the section keeps its ALIGN value: FASM907S only warns
                    if (n as u32) > s.align && s.locate.is_none() {
                        self.warnings.push(Diag {
                            line: st.line,
                            msg: "W1572A: Bigger value than boundary value set with ALIGN value of .SECTION directive cannot be set".into(),
                        });
                    }
                }
                if let Some(l) = &st.label {
                    self.define_label(l, self.at)?;
                }
            }
            "SKIP" => {
                // ends the current data record, even when it moves nothing
                self.rec_break = true;
                let c = self.need_section()?;
                let n = self.abs_operand(&st.rest)?;
                self.sections[c].skip(n);
            }
            "ORG" => {
                // ends the current data record, even when it moves nothing
                self.rec_break = true;
                let c = self.need_section()?;
                let n = self.abs_operand(&st.rest)?;
                let s = &mut self.sections[c];
                let base = s.locate.unwrap_or(0) as i64;
                s.lc = n - base;
                s.size = s.size.max(s.lc);
            }
            "DATA" | "BYTE" | "HALF" | "LONG" | "WORD" | "EXTEND" => {
                let sz = match (base.as_str(), size.as_deref()) {
                    ("BYTE", _) | (_, Some("B")) => 1,
                    ("HALF", _) | ("WORD", _) | (_, Some("H")) | (_, Some("W")) | ("DATA", None) => 2,
                    ("EXTEND", _) | (_, Some("E")) => 3,
                    ("LONG", _) | (_, Some("L")) => 4,
                    _ => return Err(format!("E4600A: bad size in {op}")),
                };
                self.data(st, sz)?;
            }
            "DATAB" => {
                let sz = match size.as_deref() {
                    Some("B") => 1,
                    Some("H") | Some("W") | None => 2,
                    Some("E") => 3,
                    Some("L") => 4,
                    _ => return Err(format!("E4600A: bad size in {op}")),
                };
                self.datab(st, sz)?;
            }
            "SDATA" | "ASCII" => self.sdata(st)?,
            "RES" => {
                // ends the current data record, even when it moves nothing
                self.rec_break = true;
                let sz = match size.as_deref() {
                    Some("B") => 1,
                    Some("H") | Some("W") | None => 2,
                    Some("E") => 3,
                    Some("L") => 4,
                    _ => return Err(format!("E4600A: bad size in {op}")),
                };
                let c = self.need_section()?;
                let n = self.abs_operand(&st.rest)?;
                let loc = self.sections[c].lc;
                self.sections[c].skip(n * sz);
                self.dump.push(DumpLine { line: st.line, section: Some(c), loc, bytes: vec![], flag: String::new() });
            }
            // floating-point data: .FDATA.S/.FDATA.D values (bit patterns
            // H'..., or decimal numbers), .FRES.S/.FRES.D room for n of them
            "FDATA" => {
                let sz = match size.as_deref() {
                    Some("S") => 4,
                    Some("D") => 8,
                    _ => return Err(format!("E4600A: bad size in {op}")),
                };
                let mut bytes = Vec::new();
                for o in &st.operands {
                    let v = float_bits(o.trim(), sz).ok_or_else(|| format!("E4510A: floating-point constant expected ({})", o.trim()))?;
                    bytes.extend_from_slice(&v.to_le_bytes()[..sz]);
                }
                let units = vec![sz; bytes.len() / sz];
                self.emit_units(st, &bytes, Vec::new(), &units)?;
            }
            "FRES" => {
                self.rec_break = true;
                let sz = match size.as_deref() {
                    Some("S") => 4,
                    Some("D") => 8,
                    _ => return Err(format!("E4600A: bad size in {op}")),
                };
                let c = self.need_section()?;
                let n = self.abs_operand(&st.rest)?;
                let loc = self.sections[c].lc;
                self.sections[c].skip(n * sz);
                self.dump.push(DumpLine { line: st.line, section: Some(c), loc, bytes: vec![], flag: String::new() });
            }
            // listing control and other directives without effect on code
            "LIST" | "FORM" | "TITLE" | "HEADING" | "PAGE" | "SPACE" | "DEBUG" => {}
            _ => return Err(format!("E4600A: Invalid operation mnemonic ({})", st.op.as_deref().unwrap_or(""))),
        }
        Ok(())
    }

    fn abs_operand(&mut self, s: &str) -> Result<i64, String> {
        let e = parse_expr(s.trim())?;
        let ev = self.eval_expr(&e)?;
        ev.known().ok_or_else(|| "E4529A: absolute expression required".to_string())
    }

    fn section(&mut self, st: &Stmt) -> Result<(), String> {
        let name = st.operands.first().ok_or("E4225A: section name missing")?.trim().to_string();
        let mut kind = "CODE".to_string();
        let mut align = 2u32;
        let mut locate = None;
        for o in st.operands.iter().skip(1) {
            let o = o.trim();
            let u = o.to_ascii_uppercase();
            if let Some(v) = u.strip_prefix("ALIGN=") {
                let _ = v;
                align = self.abs_operand(&o[6..])? as u32;
            } else if u.starts_with("LOCATE=") {
                locate = Some(self.abs_operand(&o[7..])? as u32);
            } else {
                kind = u;
            }
        }
        let idx = match self.sections.iter().position(|s| s.name == name) {
            Some(i) => i,
            None => {
                self.sections.push(Section {
                    name: name.clone(),
                    kind,
                    align,
                    locate,
                    lc: 0,
                    size: 0,
                    chunks: Vec::new(),
                    fixes: Vec::new(),
                });
                self.sections.len() - 1
            }
        };
        self.cur = Some(idx);
        if let Some(l) = &st.label {
            self.define_label(l, self.at)?;
        }
        Ok(())
    }

    fn emit(&mut self, st: &Stmt, bytes: &[u8], fixes: Vec<Fix>) -> Result<(), String> {
        self.emit_units(st, bytes, fixes, &[bytes.len()])
    }

    fn emit_units(&mut self, st: &Stmt, bytes: &[u8], fixes: Vec<Fix>, units: &[usize]) -> Result<(), String> {
        let c = self.need_section()?;
        {
            let start = self.sections[c].lc;
            let mut at = start;
            let mut k = 0;
            for &u in units {
                if u == 0 {
                    continue;
                }
                let piece = &bytes[k..k + u];
                let brk = std::mem::take(&mut self.rec_break);
                match self.records.last_mut() {
                    Some((rs, ro, rb)) if !brk && *rs == c && *ro + rb.len() as i64 == at && rb.len() + u <= 255 => {
                        rb.extend_from_slice(piece)
                    }
                    _ => {
                        self.records.push((c, at, piece.to_vec()));
                        self.rec_reloc = 0;
                    }
                }
                // FASM907S closes a record after the unit that takes its
                // relocation entries past 1996 bytes
                let size: u32 = fixes
                    .iter()
                    .filter(|f| f.off >= k && f.off < k + u)
                    .map(|f| fasm_entry_size(f, start))
                    .sum();
                self.rec_reloc += size;
                if self.rec_reloc > 1996 {
                    self.rec_break = true;
                }
                k += u;
                at += u as i64;
            }
            debug_assert_eq!(k, bytes.len());
        }
        let s = &mut self.sections[c];
        let loc = s.lc;
        let flag = fix_flags(fixes.iter());
        for f in fixes {
            self.fix_lines.push((c, loc + f.off as i64, st.line));
            s.fixes.push((loc + f.off as i64, f));
        }
        s.put(bytes);
        let loc_abs = loc + s.locate.unwrap_or(0) as i64;
        self.dump.push(DumpLine { line: st.line, section: Some(c), loc: loc_abs, bytes: bytes.to_vec(), flag });
        Ok(())
    }

    fn data(&mut self, st: &Stmt, sz: usize) -> Result<(), String> {
        let mut bytes = Vec::new();
        let mut fixes = Vec::new();
        for o in &st.operands {
            let e = parse_expr(o)?;
            let ev = self.eval_expr(&e)?;
            push_value(&mut bytes, &mut fixes, &ev, sz);
        }
        let units = vec![sz; bytes.len() / sz.max(1)];
        self.emit_units(st, &bytes, fixes, &units)
    }

    fn datab(&mut self, st: &Stmt, sz: usize) -> Result<(), String> {
        if st.operands.len() != 2 {
            return Err("E4532A: Illegal number of operands".into());
        }
        let n = self.abs_operand(&st.operands[0])?;
        let e = parse_expr(&st.operands[1])?;
        let ev = self.eval_expr(&e)?;
        let mut bytes = Vec::new();
        let mut fixes = Vec::new();
        for _ in 0..n {
            push_value(&mut bytes, &mut fixes, &ev, sz);
        }
        let units = vec![sz; bytes.len() / sz.max(1)];
        self.emit_units(st, &bytes, fixes, &units)
    }

    fn sdata(&mut self, st: &Stmt) -> Result<(), String> {
        let mut bytes = Vec::new();
        for o in &st.operands {
            let b = o.trim().as_bytes();
            if b.len() < 2 || b[0] != b'"' || b[b.len() - 1] != b'"' {
                return Err("E4510A: string expected".into());
            }
            let inner = &b[1..b.len() - 1];
            let mut j = 0;
            while j < inner.len() {
                let (c, nj) = char_escape(inner, j).ok_or("bad string")?;
                bytes.push(c);
                j = nj;
            }
        }
        let units = vec![1; bytes.len()];
        self.emit_units(st, &bytes, vec![], &units)
    }

    fn instruction(&mut self, i: usize, st: &Stmt) -> Result<(), String> {
        if self.parsed[i].is_none() {
            let r: Result<Vec<Operand>, String> = st.operands.iter().map(|o| parse_operand(o)).collect();
            self.parsed[i] = Some(r);
        }
        let ops = match self.parsed[i].as_ref().unwrap() {
            Ok(o) => o.clone(),
            Err(e) => {
                let e = e.clone();
                // keep the location counter moving as FASM does
                let _ = self.emit(st, &[0], vec![]);
                return Err(e);
            }
        };
        let mn = st.op.clone().unwrap();
        let r = encode::encode(&mn, &ops, self);
        match r {
            Ok(enc) => {
                if enc.went_long && !self.long[i] {
                    self.long[i] = true;
                    self.changed = true;
                }
                // listing flags go by listing line: one per piece of an
                // expanded pseudo-instruction
                let pieces: Vec<(usize, usize)> = if enc.expansion.is_empty() {
                    vec![(0, enc.bytes.len())]
                } else {
                    enc.expansion.iter().map(|(a, n, _)| (*a, *n)).collect()
                };
                let mut flags = String::new();
                for (a, n) in pieces {
                    // one flag per listing line: I over S over R
                    let f = fix_flags(enc.fixes.iter().filter(|f| f.off >= a && f.off < a + n));
                    if let Some(c) = ['I', 'S', 'R'].into_iter().find(|c| f.contains(*c)) {
                        if !flags.contains(c) {
                            flags.push(c);
                        }
                    }
                }
                // each piece of an expansion is a unit of its own; a
                // prefix byte belongs to the first piece
                let mut units: Vec<usize> = enc.expansion.iter().map(|(_, n, _)| *n).collect();
                let sum: usize = units.iter().sum();
                if units.is_empty() {
                    units.push(enc.bytes.len());
                } else if sum < enc.bytes.len() {
                    units[0] += enc.bytes.len() - sum;
                }
                self.emit_units(st, &enc.bytes, enc.fixes, &units)?;
                if let Some(d) = self.dump.last_mut() {
                    d.flag = flags;
                }
                if let Some(e) = enc.errs.into_iter().next() {
                    return Err(e);
                }
                Ok(())
            }
            Err(e) => {
                let _ = self.emit(st, &[0], vec![]);
                Err(e)
            }
        }
    }

    // --- expression evaluation ---------------------------------------------

    pub fn eval_expr(&mut self, e: &Expr) -> Result<Ev, String> {
        let mut fwd = false;
        let v = self.ev(e, &mut fwd)?;
        let rpn = match v {
            Val::Abs(_) => 0,
            Val::Rel(_) => self.rpn_size(e).0,
        };
        Ok(Ev { val: v, fwd, rpn })
    }

    /// The size of FASM907S's object-file form of an expression, and its
    /// value if it is absolute (FASM folds absolute parts): a constant is
    /// 3 bytes and its value in 1, 2 or 4 bytes; an external or a section
    /// 3 bytes; a label a section, its offset and '+'; an operator 1 byte.
    fn rpn_size(&mut self, e: &Expr) -> (u32, Option<i64>) {
        fn csz(v: i64) -> u32 {
            let n = if v < 0 {
                if v >= -128 { 1 } else if v >= -32768 { 2 } else { 4 }
            } else if v <= 0xFF {
                1
            } else if v <= 0xFFFF {
                2
            } else {
                4
            };
            3 + n
        }
        let konst = |v: i64| (csz(v), Some(v));
        match e {
            Expr::Num(n) => konst(w32(*n)),
            Expr::Sym(name) => {
                if let Some(i) = self.sections.iter().position(|s| &s.name == name) {
                    return match self.sections[i].locate {
                        Some(a) => konst(a as i64),
                        None => (3, None),
                    };
                }
                match self.syms.get(name).and_then(|s| s.val.clone()) {
                    Some(SymVal::Abs(v)) => konst(v),
                    Some(SymVal::Label(sec, off)) => match self.sections[sec].locate {
                        Some(a) => konst(a as i64 + off),
                        None => (3 + csz(off) + 1, None),
                    },
                    None => (3, None),
                }
            }
            Expr::Loc => {
                let Some(c) = self.cur else { return (3, None) };
                let s = &self.sections[c];
                match s.locate {
                    Some(a) => konst(a as i64 + s.lc),
                    None => (3 + csz(s.lc) + 1, None),
                }
            }
            Expr::Un(op, a) => {
                let (n, v) = self.rpn_size(a);
                match v {
                    Some(v) => {
                        let r = match op {
                            UnOp::Neg => v.wrapping_neg(),
                            UnOp::Plus => v,
                            UnOp::Not => !v,
                            UnOp::LNot => (v == 0) as i64,
                        };
                        konst(w32(r))
                    }
                    None => (n + 1, None),
                }
            }
            Expr::Bin(op, a, b) => {
                let (na, va) = self.rpn_size(a);
                let (nb, vb) = self.rpn_size(b);
                match (va, vb) {
                    (Some(x), Some(y)) => match op.apply(x, y) {
                        Some(r) => konst(w32(r)),
                        None => (na + nb + 1, None),
                    },
                    _ => (na + nb + 1, None),
                }
            }
            Expr::Name(_, name) => {
                let (n, v) = self.rpn_size(&Expr::Sym(name.clone()));
                match v {
                    Some(_) => (n, v),
                    None => (n + 1, None),
                }
            }
        }
    }

    fn sym_value(&mut self, name: &str, fwd: &mut bool) -> Result<Val, String> {
        if let Some(i) = self.sections.iter().position(|s| s.name == name) {
            return Ok(match self.sections[i].locate {
                Some(a) => Val::Abs(a as i64),
                None => Val::Rel(RExpr::Sec(i)),
            });
        }
        let at = self.at;
        let s = self.sym(name).clone();
        match s.def {
            Some(d) => {
                if d >= at {
                    *fwd = true;
                }
                match s.val {
                    Some(SymVal::Abs(v)) => Ok(Val::Abs(v)),
                    Some(SymVal::Label(sec, off)) => Ok(Val::Rel(RExpr::Label(sec, off))),
                    // not yet placed (first pass)
                    None => Ok(Val::Rel(RExpr::Ext(name.to_string()))),
                }
            }
            None => {
                *fwd = true;
                Ok(Val::Rel(RExpr::Ext(name.to_string())))
            }
        }
    }

    fn ev(&mut self, e: &Expr, fwd: &mut bool) -> Result<Val, String> {
        Ok(match e {
            Expr::Num(n) => Val::Abs(w32(*n)),
            Expr::Sym(s) => self.sym_value(s, fwd)?,
            Expr::Loc => {
                let c = self.need_section()?;
                let s = &self.sections[c];
                match s.locate {
                    Some(a) => Val::Abs(a as i64 + s.lc),
                    None => Val::Rel(RExpr::Label(c, s.lc)),
                }
            }
            Expr::Un(op, a) => {
                let a = self.ev(a, fwd)?;
                match (op, a) {
                    (UnOp::Neg, Val::Abs(v)) => Val::Abs(w32(v.wrapping_neg())),
                    (UnOp::Plus, v) => v,
                    (UnOp::Not, Val::Abs(v)) => Val::Abs(w32(!v)),
                    (UnOp::LNot, Val::Abs(v)) => Val::Abs((v == 0) as i64),
                    (op, Val::Rel(r)) => Val::Rel(RExpr::Un(*op, Box::new(r))),
                }
            }
            Expr::Bin(op, ea, eb) => {
                let is_colon = |x: &Expr| matches!(x, Expr::Bin(BinOp::Colon, ..));
                if *op == BinOp::Colon {
                    return self.ev_colon(ea, eb, fwd);
                }
                let a = self.ev(ea, fwd)?;
                let b = self.ev(eb, fwd)?;
                // a bit value is only an offset: other operators on it give 0
                if !matches!(op, BinOp::Add | BinOp::Sub) && (is_colon(ea) || is_colon(eb)) {
                    self.soft("E4516A: Illegal term in expression");
                    return Ok(Val::Abs(0));
                }
                match (a, b) {
                    (Val::Abs(x), Val::Abs(y)) => {
                        Val::Abs(w32(op.apply(x, y).ok_or("E4519A: Division by zero")?))
                    }
                    (Val::Rel(r), Val::Abs(y)) if *op == BinOp::Add => Val::Rel(r.add_const(y)),
                    (Val::Rel(r), Val::Abs(y)) if *op == BinOp::Sub => Val::Rel(r.add_const(-y)),
                    (Val::Abs(x), Val::Rel(r)) if *op == BinOp::Add => Val::Rel(r.add_const(x)),
                    // two labels of one section are a fixed distance apart
                    (Val::Rel(RExpr::Label(s1, o1)), Val::Rel(RExpr::Label(s2, o2)))
                        if *op == BinOp::Sub && s1 == s2 =>
                    {
                        Val::Abs(w32(o1 - o2))
                    }
                    (a, b) => Val::Rel(RExpr::Bin(*op, Box::new(to_rexpr(a)), Box::new(to_rexpr(b)))),
                }
            }
            Expr::Name(op, n) => {
                let v = match op {
                    NameOp::Sizeof => {
                        *fwd = true;
                        Val::Rel(RExpr::Size(n.clone()))
                    }
                    NameOp::Bnksec => {
                        let v = self.sym_value(n, fwd)?;
                        match v {
                            Val::Abs(a) => Val::Abs((a >> 16) & 0xFF),
                            Val::Rel(r) => Val::Rel(RExpr::Name(NameOp::Bnksec, Box::new(r))),
                        }
                    }
                    _ => {
                        if *op == NameOp::Page && self.is_section_name(n) && self.soft_err.is_none() {
                            self.soft_err = Some(format!(
                                "E4751A: Terms other than the section symbol are described in the page operator ({n})"
                            ));
                        }
                        let v = self.sym_value(n, fwd)?;
                        match (op, v) {
                            (NameOp::Bnksym, Val::Abs(a)) => Val::Abs((a >> 16) & 0xFF),
                            (NameOp::Page, Val::Abs(a)) => Val::Abs((a >> 8) & 0xFF),
                            (_, Val::Abs(a)) => Val::Abs(a),
                            (op, Val::Rel(r)) => Val::Rel(RExpr::Name(*op, Box::new(r))),
                        }
                    }
                };
                v
            }
        })
    }

    // --- results ---------------------------------------------------------------

    pub fn object(&self, source: &str) -> Object {
        let mut o = Object { module: self.program.clone(), source: source.to_string(), ..Default::default() };
        for s in &self.sections {
            o.sections.push(ObjSection {
                name: s.name.clone(),
                kind: s.kind.clone(),
                align: s.align,
                locate: s.locate,
                size: s.size as u32,
                fixes: Vec::new(),
            });
        }
        for (i, s) in self.sections.iter().enumerate() {
            for (off, f) in &s.fixes {
                let line = self
                    .fix_lines
                    .iter()
                    .find(|(c, o, _)| *c == i && o == off)
                    .map(|x| x.2 as u32)
                    .unwrap_or(0);
                o.sections[i].fixes.push(ObjFix { off: *off as u32, kind: f.kind, e: f.e.clone(), line });
            }
        }
        o.records = self.records.iter().map(|(c, a, b)| (*c, *a as u32, b.clone())).collect();
        let mut names: Vec<&String> = self.syms.keys().collect();
        names.sort();
        for n in names {
            let s = &self.syms[n];
            match (&s.val, s.def) {
                (Some(v), Some(_)) => {
                    let def = match v {
                        SymVal::Abs(a) => SymDef::Abs(*a),
                        SymVal::Label(sec, off) => SymDef::Rel(*sec, *off),
                    };
                    o.symbols.push(ObjSym { name: n.clone(), global: s.global, def });
                }
                _ => {
                    if s.global || s.import || self.referenced(n) {
                        o.externs.push(n.clone());
                    }
                }
            }
        }
        o.libraries = self.libraries.clone();
        o
    }

    fn referenced(&self, n: &str) -> bool {
        self.sections.iter().any(|s| s.fixes.iter().any(|(_, f)| refs(&f.e, n)))
    }
}

fn refs(e: &RExpr, n: &str) -> bool {
    match e {
        RExpr::Ext(x) => x == n,
        RExpr::Un(_, a) | RExpr::Name(_, a) => refs(a, n),
        RExpr::Bin(_, a, b) => refs(a, n) || refs(b, n),
        _ => false,
    }
}

/// Listing flags of a line's fixes, one letter per kind: I if a field
/// uses an external (or another module's section), else S if it uses a
/// section term (a section name, SIZEOF, BNKSEC), else R.
fn fix_flags<'a>(fixes: impl Iterator<Item = &'a Fix>) -> String {
    let mut out = String::new();
    for f in fixes {
        let c = if has_ext(&f.e) {
            'I'
        } else if has_sec(&f.e) {
            'S'
        } else {
            'R'
        };
        if !out.contains(c) {
            out.push(c);
        }
    }
    out
}

fn has_sec(e: &RExpr) -> bool {
    match e {
        RExpr::Sec(_) | RExpr::Size(_) => true,
        RExpr::Un(_, a) | RExpr::Name(_, a) => has_sec(a),
        RExpr::Bin(_, a, b) => has_sec(a) || has_sec(b),
        _ => false,
    }
}

fn has_ext(e: &RExpr) -> bool {
    match e {
        RExpr::Ext(_) | RExpr::SecName(_) => true,
        RExpr::Un(_, a) | RExpr::Name(_, a) => has_ext(a),
        RExpr::Bin(_, a, b) => has_ext(a) || has_ext(b),
        _ => false,
    }
}

/// The size of the relocation entries FASM907S writes for a field: a
/// header, the field offset, a (position, width) pair per field byte, the
/// source line, a count, the expression and an end mark. A `dir` field
/// also has `& 0xFF`, an 8-bit branch `- (start) - n`, and a relocatable
/// bit address two entries (bit number and address). `start` is the
/// statement's offset in its section.
fn fasm_entry_size(f: &Fix, start: i64) -> u32 {
    fn csz(v: i64) -> u32 {
        3 + if v < 0 {
            if v >= -128 { 1 } else if v >= -32768 { 2 } else { 4 }
        } else if v <= 0xFF {
            1
        } else if v <= 0xFFFF {
            2
        } else {
            4
        }
    }
    let e = |pairs: u32, rpn: u32| 7 + 2 * pairs + rpn;
    match f.kind {
        FixKind::U8 | FixKind::S8 | FixKind::U4 => e(1, f.rpn),
        FixKind::Dir8 => e(1, f.rpn + 5),
        FixKind::U16 | FixKind::J16 | FixKind::Pc16(_) => e(2, f.rpn),
        FixKind::U24 => e(3, f.rpn),
        FixKind::U32 => e(4, f.rpn),
        FixKind::Pc8(end) => e(1, f.rpn + (3 + csz(start) + 1) + 1 + csz(end - start) + 1),
        FixKind::Bit(1) => e(1, f.rpn) + e(1, f.rpn),
        FixKind::Bit(_) => e(1, f.rpn) + e(2, f.rpn),
        FixKind::BitDir => e(1, f.rpn) + e(1, f.rpn + 5),
    }
}

/// Expressions are evaluated with 32-bit precision (manual 7.11).
fn w32(v: i64) -> i64 {
    v as i32 as i64
}

fn to_rexpr(v: Val) -> RExpr {
    match v {
        Val::Abs(x) => RExpr::Const(x),
        Val::Rel(r) => r,
    }
}

fn push_value(bytes: &mut Vec<u8>, fixes: &mut Vec<Fix>, ev: &Ev, sz: usize) {
    let off = bytes.len();
    match &ev.val {
        Val::Abs(v) => {
            for i in 0..sz {
                bytes.push((*v >> (8 * i)) as u8);
            }
        }
        Val::Rel(r) => {
            bytes.extend(std::iter::repeat_n(0, sz));
            let kind = match sz {
                1 => FixKind::U8,
                2 => FixKind::U16,
                3 => FixKind::U24,
                _ => FixKind::U32,
            };
            fixes.push(Fix { off, kind, e: r.clone(), rpn: ev.rpn });
        }
    }
}

impl Ctx for Asm {
    fn eval(&mut self, e: &Expr) -> Result<Ev, String> {
        self.eval_expr(e)
    }
    fn pc(&self) -> i64 {
        match self.cur {
            Some(c) => self.sections[c].lc + self.sections[c].locate.unwrap_or(0) as i64,
            None => 0,
        }
    }
    fn section(&self) -> usize {
        self.cur.unwrap_or(usize::MAX)
    }
    fn located(&self) -> bool {
        self.cur.map(|c| self.sections[c].locate.is_some()).unwrap_or(false)
    }
    fn first_pass(&self) -> bool {
        self.pass == 1
    }
    fn force_long(&self) -> bool {
        self.long[self.at]
    }
    fn warn(&mut self, msg: String) {
        let line = self.stmts[self.at].line;
        self.warnings.push(Diag { line, msg });
    }
}

/// A floating-point constant's bits: H'... (or 0x...) as the bit pattern,
/// else a decimal number (an optional F' prefix) rounded to the size.
fn float_bits(t: &str, sz: usize) -> Option<u64> {
    let u = t.to_ascii_uppercase();
    let hex = u.strip_prefix("H'").or_else(|| u.strip_prefix("0X")).map(|h| h.trim_end_matches('\''));
    if let Some(h) = hex {
        let v = u64::from_str_radix(h, 16).ok()?;
        return if sz == 4 && v > 0xFFFF_FFFF { None } else { Some(v) };
    }
    let d = u.strip_prefix("F'").unwrap_or(&u);
    let x: f64 = d.parse().ok()?;
    Some(if sz == 4 { (x as f32).to_bits() as u64 } else { x.to_bits() })
}
