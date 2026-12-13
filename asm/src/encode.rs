//! Instruction encoding for the F2MC-16LX.
//!
//! Opcodes come from the F2MC-16LX programming manual (appendix C,
//! instruction maps); the choice between alternative encodings of one
//! source form (short forms, d8 or d16 displacements, relaxed branches)
//! was learnt by running FASM907S on probe files (see NOTES.md).

use crate::expr::Expr;
use crate::syntax::{Bank, Opd, Operand, Reg, Spec};
use crate::value::{FixKind, RExpr, Val};

#[derive(Clone, Debug)]
pub struct Fix {
    /// offset of the field within the instruction
    pub off: usize,
    pub kind: FixKind,
    pub e: RExpr,
    /// size of FASM907S's form of the expression in its object file
    /// (decides where FASM ends a data record; see NOTES.md)
    pub rpn: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Enc {
    pub bytes: Vec<u8>,
    pub fixes: Vec<Fix>,
    /// lines of a pseudo-instruction's expansion, for the listing
    pub expansion: Vec<(usize, usize, String)>,
    /// a relaxed branch chose its long form
    pub went_long: bool,
    /// errors found while encoding; the bytes are still emitted, as
    /// FASM does
    pub errs: Vec<String>,
}

/// An evaluated expression.
#[derive(Clone, Debug)]
pub struct Ev {
    pub val: Val,
    /// contains a forward reference
    pub fwd: bool,
    /// size of FASM907S's object-file form of the expression
    pub rpn: u32,
}

impl Ev {
    /// The absolute value, if it is known now (absolute and no forward
    /// reference).
    pub fn known(&self) -> Option<i64> {
        match &self.val {
            Val::Abs(v) if !self.fwd => Some(*v),
            _ => None,
        }
    }
}

pub trait Ctx {
    fn eval(&mut self, e: &Expr) -> Result<Ev, String>;
    /// location of the start of the instruction, in the current section
    fn pc(&self) -> i64;
    fn section(&self) -> usize;
    /// the current section has a fixed address (LOCATE=)
    fn located(&self) -> bool;
    fn first_pass(&self) -> bool;
    /// whether a relaxable branch at this statement must use its long form
    fn force_long(&self) -> bool;
    fn warn(&mut self, msg: String);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    B,
    W,
    L,
}

struct E<'a> {
    cx: &'a mut dyn Ctx,
    out: Enc,
    /// the encoded instruction starts after these prefix bytes
    prefix: Option<u8>,
}

type R<T> = Result<T, String>;

fn bad<T>(msg: &str) -> R<T> {
    Err(msg.to_string())
}

impl<'a> E<'a> {
    fn err(&mut self, m: &str) {
        if !self.cx.first_pass() {
            self.out.errs.push(m.to_string());
        }
    }
    fn b(&mut self, v: u8) {
        self.out.bytes.push(v);
    }
    fn pos(&self) -> usize {
        self.out.bytes.len()
    }
    /// Emits a field of `n` bytes holding `ev`, little endian.
    fn field(&mut self, ev: &Ev, n: usize, kind: FixKind) {
        let off = self.pos();
        match &ev.val {
            Val::Abs(v) => {
                for i in 0..n {
                    self.b((*v >> (8 * i)) as u8);
                }
            }
            Val::Rel(r) => {
                for _ in 0..n {
                    self.b(0);
                }
                self.out.fixes.push(Fix { off, kind, e: r.clone(), rpn: ev.rpn });
            }
        }
    }
    /// An 8-bit signed displacement.
    fn d8(&mut self, e: &Expr) -> R<()> {
        let ev = self.cx.eval(e)?;
        if let Some(v) = ev.known() {
            if !(-128..=127).contains(&v) {
                self.err("E4541A: Value out of range");
            }
        }
        self.field(&ev, 1, FixKind::S8);
        Ok(())
    }
    /// A short-direct address: the linker keeps only its low byte and
    /// does not check the rest.
    fn dir(&mut self, e: &Expr) -> R<()> {
        let ev = self.cx.eval(e)?;
        self.field(&ev, 1, FixKind::Dir8);
        Ok(())
    }
    /// A JMP or CALL target in the current bank: the linker checks that
    /// it is in the bank of the instruction.
    fn jmp16(&mut self, e: &Expr) -> R<()> {
        let ev = self.cx.eval(e)?;
        self.field(&ev, 2, FixKind::J16);
        Ok(())
    }
    fn imm(&mut self, e: &Expr, n: usize) -> R<()> {
        let ev = self.cx.eval(e)?;
        let kind = match n {
            1 => FixKind::U8,
            2 => FixKind::U16,
            3 => FixKind::U24,
            _ => FixKind::U32,
        };
        self.field(&ev, n, kind);
        Ok(())
    }
    /// A relative branch displacement at the end of the instruction
    /// (the instruction ends right after this byte unless `after` more
    /// bytes follow).
    fn rel8(&mut self, e: &Expr, after: usize) -> R<()> {
        let ev = self.cx.eval(e)?;
        let end = self.pc_after(1 + after);
        self.rel8_ev(&ev, end)
    }
    fn pc_after(&self, extra: usize) -> i64 {
        let pre = self.prefix.is_some() as usize;
        self.cx.pc() + (pre + self.out.bytes.len() + extra) as i64
    }
    /// The displacement to a target the assembler can resolve itself.
    fn local_disp(&self, ev: &Ev, end: i64) -> Option<i64> {
        let sec = self.cx.section();
        match &ev.val {
            Val::Rel(RExpr::Label(s, off)) if *s == sec && !self.cx.located() => Some(off - end),
            Val::Abs(v) if self.cx.located() => Some(v - end),
            _ => None,
        }
    }
    fn rel8_ev(&mut self, ev: &Ev, end: i64) -> R<()> {
        if let Some(d) = self.local_disp(ev, end) {
            self.b(d as u8);
            if !(-128..=127).contains(&d) {
                self.err("E4541A: Value out of range");
            }
            return Ok(());
        }
        if self.cx.first_pass() && ev.fwd && matches!(&ev.val, Val::Rel(RExpr::Ext(_))) {
            // not yet placed
            self.b(0);
            return Ok(());
        }
        match &ev.val {
            Val::Abs(v) => {
                // absolute target: relocated by the linker
                let off = self.pos();
                self.b(0);
                self.out.fixes.push(Fix { off, kind: FixKind::Pc8(end), e: RExpr::Const(*v), rpn: ev.rpn });
                Ok(())
            }
            Val::Rel(r) => {
                let off = self.pos();
                self.b(0);
                self.out.fixes.push(Fix { off, kind: FixKind::Pc8(end), e: r.clone(), rpn: ev.rpn });
                Ok(())
            }
        }
    }

    /// Emits the operand's bank prefix unless it names the default bank
    /// of the addressing mode (FASM leaves such prefixes out; an I/O
    /// address has no bank, so its prefix is dropped too).
    /// A 4-bit operand in the low half of the opcode (CALLV, MOVN). A
    /// forward-referenced absolute value is used as it is.
    fn nibble(&mut self, op: u8, ev: &Ev, check: bool) -> R<()> {
        match &ev.val {
            Val::Abs(v) => {
                if check && !(0..=15).contains(v) {
                    self.err("E4541A: Value out of range");
                }
                self.b(op | (*v as u8 & 0xF));
            }
            Val::Rel(r) => {
                let at = self.pos();
                self.b(op);
                self.out.fixes.push(Fix { off: at, kind: FixKind::U4, e: r.clone(), rpn: ev.rpn });
            }
        }
        Ok(())
    }
    fn set_bank_op(&mut self, o: &Operand) -> R<()> {
        let Some(b) = o.bank else { return Ok(()) };
        let def = match &o.opd {
            Opd::AtRW(n) | Opd::AtRWInc(n) | Opd::AtRWDisp(n, _) => {
                Some([Bank::Dtb, Bank::Dtb, Bank::Adb, Bank::Spb][(*n % 4) as usize])
            }
            Opd::AtRWIdx(_) | Opd::AtA => Some(Bank::Dtb),
            Opd::AtPC(_) => Some(Bank::Pcb),
            Opd::Mem(Spec::I, ..) => return Ok(()),
            Opd::Mem(..) => Some(Bank::Dtb),
            _ => None,
        };
        if def == Some(b) {
            return Ok(());
        }
        self.set_bank(Some(b))
    }
    fn set_bank(&mut self, b: Option<Bank>) -> R<()> {
        if let Some(b) = b {
            if self.prefix.is_some() {
                return bad("two bank prefixes");
            }
            self.prefix = Some(b.prefix());
        }
        Ok(())
    }

    /// The ea field: returns the 5-bit code and emits nothing; call
    /// `ea_ext` after the opcode bytes to emit the extension.
    fn ea(&mut self, o: &Operand, w: W) -> R<EaCode> {
        self.set_bank_op(o)?;
        self.ea_opd(&o.opd, w)
    }
    fn ea_opd(&mut self, o: &Opd, w: W) -> R<EaCode> {
        Ok(match (o, w) {
            (Opd::R(n), W::B) => EaCode::plain(*n),
            (Opd::RW(n), W::W) => EaCode::plain(*n),
            (Opd::RL(n), W::L) => EaCode::plain(2 * n),
            (Opd::AtRW(n), _) if *n <= 3 => EaCode::plain(8 + n),
            (Opd::AtRW(n), _) => EaCode { code: 0x10 + n, ext: Ext::D8(Ev { val: Val::Abs(0), fwd: false, rpn: 0 }) },
            (Opd::AtRWInc(n), _) if *n <= 3 => EaCode::plain(0x0C + n),
            (Opd::AtRWDisp(n, e), _) => {
                let ev = self.cx.eval(e)?;
                match ev.known() {
                    Some(v) if (-128..=127).contains(&v) => EaCode { code: 0x10 + n, ext: Ext::D8(ev) },
                    _ if *n <= 3 => EaCode { code: 0x18 + n, ext: Ext::D16(ev) },
                    _ => EaCode { code: 0x10 + n, ext: Ext::D8(ev) },
                }
            }
            (Opd::AtRWIdx(n), _) => EaCode::plain(0x1C + n),
            (Opd::AtPC(e), _) => {
                let ev = self.cx.eval(e)?;
                EaCode { code: 0x1E, ext: Ext::Pc16(ev) }
            }
            (Opd::Mem(Spec::None | Spec::D, e, None), _) => {
                let ev = self.cx.eval(e)?;
                EaCode { code: 0x1F, ext: Ext::A16(ev) }
            }
            _ => return bad("E4535A: Illegal addressing mode"),
        })
    }
    fn ea_ext(&mut self, c: &EaCode, _after: usize) -> R<()> {
        match &c.ext {
            Ext::None => {}
            Ext::D8(ev) => {
                match ev.known() {
                    Some(v) if !(-128..=127).contains(&v) => self.err("E4541A: Value out of range"),
                    None if matches!(ev.val, Val::Abs(_)) => self.err("E4541A: Value out of range"),
                    _ => {}
                }
                self.field(ev, 1, FixKind::S8)
            }
            Ext::D16(ev) => {
                if let Some(v) = ev.known() {
                    if !(-32768..=32767).contains(&v) {
                        self.err("E4541A: Value out of range");
                    }
                }
                self.field(ev, 2, FixKind::U16)
            }
            Ext::A16(ev) => self.field(ev, 2, FixKind::U16),
            // @PC+disp: FASM writes the expression's value as the
            // displacement, also for a label (it is not made relative)
            Ext::Pc16(ev) => self.field(ev, 2, FixKind::U16),
        }
        Ok(())
    }
    fn ea_ins(&mut self, op1: u8, op2: u8, o: &Operand, w: W) -> R<()> {
        let c = self.ea(o, w)?;
        self.b(op1);
        self.b(op2 | c.code);
        self.ea_ext(&c, 0)
    }
}

#[derive(Debug)]
enum Ext {
    None,
    D8(Ev),
    D16(Ev),
    A16(Ev),
    Pc16(Ev),
}

#[derive(Debug)]
struct EaCode {
    code: u8,
    ext: Ext,
}

impl EaCode {
    fn plain(code: u8) -> EaCode {
        EaCode { code, ext: Ext::None }
    }
    fn ext_len(&self) -> usize {
        match self.ext {
            Ext::None => 0,
            Ext::D8(_) => 1,
            _ => 2,
        }
    }
}

fn is_reg(o: &Operand, r: Reg) -> bool {
    o.bank.is_none() && o.opd == Opd::Reg(r)
}
fn is_a(o: &Operand) -> bool {
    is_reg(o, Reg::A)
}
fn imm(o: &Operand) -> Option<&Expr> {
    match &o.opd {
        Opd::Imm(e) if o.bank.is_none() => Some(e),
        _ => None,
    }
}
fn mem(o: &Operand, spec: Spec) -> Option<&Expr> {
    match &o.opd {
        Opd::Mem(s, e, None) if *s == spec => Some(e),
        _ => None,
    }
}
fn addr16(o: &Operand) -> Option<&Expr> {
    match &o.opd {
        Opd::Mem(Spec::None | Spec::D, e, None) => Some(e),
        _ => None,
    }
}
fn is_ea(o: &Operand, w: W) -> bool {
    match (&o.opd, w) {
        (Opd::R(_), W::B) | (Opd::RW(_), W::W) | (Opd::RL(_), W::L) => true,
        (Opd::AtRW(_) | Opd::AtRWInc(_) | Opd::AtRWDisp(..) | Opd::AtRWIdx(_) | Opd::AtPC(_), _) => true,
        (Opd::Mem(Spec::None | Spec::D, _, None), _) => true,
        _ => false,
    }
}

/// condition codes of Bcc, F0..FF
pub fn bcc(m: &str) -> Option<u8> {
    Some(match m {
        "BZ" | "BEQ" => 0xF0,
        "BNZ" | "BNE" => 0xF1,
        "BC" | "BLO" => 0xF2,
        "BNC" | "BHS" => 0xF3,
        "BN" => 0xF4,
        "BP" => 0xF5,
        "BV" => 0xF6,
        "BNV" => 0xF7,
        "BT" => 0xF8,
        "BNT" => 0xF9,
        "BLT" => 0xFA,
        "BGE" => 0xFB,
        "BLE" => 0xFC,
        "BGT" => 0xFD,
        "BLS" => 0xFE,
        "BHI" => 0xFF,
        _ => return None,
    })
}

fn bcc_name(op: u8) -> &'static str {
    [
        "BEQ", "BNE", "BC", "BNC", "BN", "BP", "BV", "BNV", "BT", "BNT", "BLT", "BGE", "BLE", "BGT", "BLS",
        "BHI",
    ][(op & 0xF) as usize]
}

pub fn encode(mn: &str, ops: &[Operand], cx: &mut dyn Ctx) -> R<Enc> {
    let mut e = E { cx, out: Enc::default(), prefix: None };
    let m = mn.to_ascii_uppercase();
    // outside the bit instructions, `addr:bit` is an expression (probe p5)
    let folded: Vec<Operand>;
    let bitm = m.strip_suffix("16").unwrap_or(&m);
    let ops = if matches!(bitm, "MOVB" | "SETB" | "CLRB" | "BBC" | "BBS" | "SBBS" | "WBTS" | "WBTC") {
        ops
    } else {
        folded = ops
            .iter()
            .map(|o| match &o.opd {
                Opd::Mem(s, a, Some(b)) => Operand {
                    opd: Opd::Mem(*s, Expr::Bin(crate::expr::BinOp::Colon, Box::new(a.clone()), Box::new(b.clone())), None),
                    ..o.clone()
                },
                _ => o.clone(),
            })
            .collect();
        &folded
    };
    encode_in(&mut e, &m, ops)?;
    if let Some(p) = e.prefix {
        e.out.bytes.insert(0, p);
        for f in &mut e.out.fixes {
            f.off += 1;
        }
    }
    Ok(e.out)
}

fn n_ops(ops: &[Operand], n: usize) -> R<()> {
    if ops.len() != n {
        return bad("E4532A: Illegal number of operands");
    }
    Ok(())
}

/// Encodes a relaxable branch (Bcc16, BRA16, ...). `short` emits the
/// short form; the long form is the condition reversed over a JMP.
fn relax(e: &mut E, short: &dyn Fn(&mut E) -> R<()>, rev: &dyn Fn(&mut E) -> R<()>, target: &Expr, name: &str, revname: &str) -> R<()> {
    let ev = e.cx.eval(target)?;
    let first = e.cx.first_pass();
    let local = e.local_disp(&ev, 0).is_some() || (first && matches!(&ev.val, Val::Rel(RExpr::Ext(_))) && ev.fwd);
    let can_short = !e.cx.force_long() && local;
    if can_short {
        // try the short form
        let save = e.out.clone();
        let save_prefix = e.prefix;
        let ok = short(e).is_ok() && e.out.errs.len() == save.errs.len();
        if ok {
            let n = e.out.bytes.len() - save.bytes.len();
            e.out.expansion.push((save.bytes.len(), n, name.to_string()));
            return Ok(());
        }
        e.out = save;
        e.prefix = save_prefix;
    }
    e.out.went_long = true;
    let s0 = e.out.bytes.len();
    if !revname.is_empty() {
        rev(e)?;
        let n1 = e.out.bytes.len() - s0;
        e.out.expansion.push((s0, n1, revname.to_string()));
    }
    let s1 = e.out.bytes.len();
    e.b(0x62);
    e.field(&ev, 2, FixKind::J16);
    e.out.expansion.push((s1, 3, "JMP".into()));
    Ok(())
}

fn encode_in(e: &mut E, m: &str, ops: &[Operand]) -> R<()> {
    let o = |i: usize| -> &Operand { &ops[i] };
    // no-operand and fixed instructions
    let fixed: Option<&[u8]> = match (m, ops.len()) {
        ("NOP", 0) => Some(&[0x00]),
        ("INT9", 0) => Some(&[0x01]),
        ("PCB", 0) => Some(&[0x04]),
        ("DTB", 0) => Some(&[0x05]),
        ("ADB", 0) => Some(&[0x06]),
        ("SPB", 0) => Some(&[0x07]),
        ("UNLINK", 0) => Some(&[0x09]),
        ("CMR", 0) => Some(&[0x10]),
        ("NCC", 0) => Some(&[0x11]),
        ("EXT", 0) => Some(&[0x14]),
        ("ZEXT", 0) => Some(&[0x15]),
        ("SWAP", 0) => Some(&[0x16]),
        ("EXTW", 0) => Some(&[0x1C]),
        ("ZEXTW", 0) => Some(&[0x1D]),
        ("SWAPW", 0) => Some(&[0x1E]),
        ("RETP", 0) => Some(&[0x66]),
        ("RET", 0) => Some(&[0x67]),
        ("RETI", 0) => Some(&[0x6B]),
        _ => None,
    };
    let fixed = fixed.or(match (m, ops.len()) {
        ("EXT", 1) | ("ZEXT", 1) | ("SWAP", 1) | ("EXTW", 1) | ("ZEXTW", 1) | ("SWAPW", 1) if is_a(&ops[0]) => {
            e.cx.warn("W1535A: Meaningless description (A)".into());
            match m {
                "EXT" => Some(&[0x14u8][..]),
                "ZEXT" => Some(&[0x15][..]),
                "SWAP" => Some(&[0x16][..]),
                "EXTW" => Some(&[0x1C][..]),
                "ZEXTW" => Some(&[0x1D][..]),
                _ => Some(&[0x1E][..]),
            }
        }
        _ => None,
    });
    if let Some(b) = fixed {
        e.out.bytes.extend_from_slice(b);
        return Ok(());
    }
    // instructions whose only operand is A (or another fixed register)
    if ops.len() == 1 && ops[0].bank.is_none() {
        if let Opd::Reg(r) = ops[0].opd {
            let one: Option<&[u8]> = match (m, r) {
                ("ADDDC", Reg::A) => Some(&[0x02]),
                ("NEG", Reg::A) => Some(&[0x03]),
                ("NEGW", Reg::A) => Some(&[0x0B]),
                ("LSLW" | "SHLW", Reg::A) => Some(&[0x0C]),
                ("ASRW", Reg::A) => Some(&[0x0E]),
                ("LSRW" | "SHRW", Reg::A) => Some(&[0x0F]),
                ("SUBDC", Reg::A) => Some(&[0x12]),
                ("ADDC", Reg::A) => Some(&[0x22]),
                ("CMP", Reg::A) => Some(&[0x23]),
                ("DIVU", Reg::A) => Some(&[0x26]),
                ("MULU", Reg::A) => Some(&[0x27]),
                ("ADDW", Reg::A) => Some(&[0x28]),
                ("SUBW", Reg::A) => Some(&[0x29]),
                ("CMPW", Reg::A) => Some(&[0x2B]),
                ("ANDW", Reg::A) => Some(&[0x2C]),
                ("ORW", Reg::A) => Some(&[0x2D]),
                ("XORW", Reg::A) => Some(&[0x2E]),
                ("MULUW", Reg::A) => Some(&[0x2F]),
                ("SUBC", Reg::A) => Some(&[0x32]),
                ("NOT", Reg::A) => Some(&[0x37]),
                ("NOTW", Reg::A) => Some(&[0x3F]),
                ("PUSHW", Reg::A) => Some(&[0x4C]),
                ("PUSHW", Reg::AH) => Some(&[0x4D]),
                ("PUSHW", Reg::PS) => Some(&[0x4E]),
                ("POPW", Reg::A) => Some(&[0x5C]),
                ("POPW", Reg::AH) => Some(&[0x5D]),
                ("POPW", Reg::PS) => Some(&[0x5E]),
                ("ROLC", Reg::A) => Some(&[0x6F, 0x07]),
                ("RORC", Reg::A) => Some(&[0x6F, 0x17]),
                ("MUL", Reg::A) => Some(&[0x6F, 0x78]),
                ("MULW", Reg::A) => Some(&[0x6F, 0x79]),
                ("DIV", Reg::A) => Some(&[0x6F, 0x7A]),
                _ => None,
            };
            if let Some(b) = one {
                e.out.bytes.extend_from_slice(b);
                return Ok(());
            }
        }
    }
    if ops.len() == 1 && is_a(&ops[0]) {
        let x: Option<(u8, usize)> = match m {
            "INC" => Some((0x30, 1)),
            "DEC" => Some((0x31, 1)),
            "INCW" => Some((0x38, 2)),
            "DECW" => Some((0x39, 2)),
            "INCL" => Some((0x18, 4)),
            "DECL" => Some((0x19, 4)),
            _ => None,
        };
        if let Some((op, n)) = x {
            e.b(op);
            e.b(1);
            for _ in 1..n {
                e.b(0);
            }
            return Ok(());
        }
    }
    if ops.len() == 1 && m == "JCTX" && ops[0].opd == Opd::AtA {
        e.b(0x13);
        return Ok(());
    }

    // relative branches
    if let Some(op) = bcc(m) {
        n_ops(ops, 1)?;
        let t = mem(o(0), Spec::None).ok_or("E4535A: Illegal addressing mode")?;
        e.b(op);
        return e.rel8(t, 0);
    }
    if m == "BRA" {
        n_ops(ops, 1)?;
        let t = mem(o(0), Spec::None).ok_or("E4535A: Illegal addressing mode")?;
        e.b(0x60);
        return e.rel8(t, 0);
    }
    if let Some(base) = m.strip_suffix("16") {
        if let Some(op) = bcc(base) {
            n_ops(ops, 1)?;
            let t = mem(o(0), Spec::None).ok_or("E4535A: Illegal addressing mode")?.clone();
            let t2 = t.clone();
            let rop = op ^ 1;
            return relax(
                e,
                &|e: &mut E| {
                    e.b(op);
                    e.rel8(&t, 0)
                },
                &|e: &mut E| {
                    e.b(rop);
                    e.b(3);
                    Ok(())
                },
                &t2,
                bcc_name(op),
                bcc_name(rop),
            );
        }
        if (base == "CBNE" || base == "CWBNE") && ops.len() == 3 && is_a(o(0)) {
            let word = base == "CWBNE";
            let v = imm(o(1)).ok_or("E4535A: Illegal addressing mode")?.clone();
            let v2 = v.clone();
            let t = mem(o(2), Spec::None).ok_or("E4535A: Illegal addressing mode")?.clone();
            let t2 = t.clone();
            let n = if word { 2 } else { 1 };
            return relax(
                e,
                &|e: &mut E| {
                    e.b(if word { 0x3A } else { 0x2A });
                    e.imm(&v, n)?;
                    e.rel8(&t, 0)
                },
                &|e: &mut E| {
                    e.b(if word { 0x3B } else { 0x33 });
                    e.imm(&v2, n)?;
                    e.b(0xF0);
                    e.b(3);
                    Ok(())
                },
                &t2,
                base,
                if word { "CMPW" } else { "CMP" },
            );
        }
        if base == "BRA" {
            n_ops(ops, 1)?;
            let t = mem(o(0), Spec::None).ok_or("E4535A: Illegal addressing mode")?.clone();
            let t2 = t.clone();
            return relax(
                e,
                &|e: &mut E| {
                    e.b(0x60);
                    e.rel8(&t, 0)
                },
                &|_e: &mut E| Ok(()),
                &t2,
                "BRA",
                "",
            );
        }
        if base == "BBC" || base == "BBS" {
            n_ops(ops, 2)?;
            let t = mem(o(1), Spec::None).ok_or("E4535A: Illegal addressing mode")?.clone();
            let t2 = t.clone();
            let bitop = o(0).clone();
            let bitop2 = o(0).clone();
            let (sb, lb) = if base == "BBC" { (0x80u8, 0xA0u8) } else { (0xA0, 0x80) };
            let revname = if base == "BBC" { "BBS" } else { "BBC" };
            return relax(
                e,
                &|e: &mut E| bitins(e, sb, &bitop, Some(&t)),
                &|e: &mut E| {
                    bitins(e, lb, &bitop2, None)?;
                    e.b(3);
                    Ok(())
                },
                &t2,
                base,
                revname,
            );
        }
    }

    match m {
        "JMP" | "CALL" => {
            n_ops(ops, 1)?;
            if o(0).opd == Opd::AtA && m == "JMP" {
                e.b(0x61);
                return Ok(());
            }
            if let Some(t) = addr16(o(0)) {
                e.b(if m == "JMP" { 0x62 } else { 0x64 });
                return e.jmp16(t);
            }
            if let Opd::Indirect(inner) = &o(0).opd {
                e.set_bank_op(o(0))?;
                let c = e.ea_opd(inner, W::W)?;
                e.b(0x73);
                e.b(if m == "JMP" { 0x00 } else { 0x20 } | c.code);
                return e.ea_ext(&c, 0);
            }
            // @RWi etc: register-indirect forms are written with one '@'
            let inner = at_to_ear(&o(0).opd, W::W);
            if let Some(inner) = inner {
                e.set_bank_op(o(0))?;
                let c = e.ea_opd(&inner, W::W)?;
                e.b(0x73);
                e.b(if m == "JMP" { 0x00 } else { 0x20 } | c.code);
                return e.ea_ext(&c, 0);
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "JMPP" | "CALLP" => {
            n_ops(ops, 1)?;
            if let Some(t) = addr16(o(0)) {
                e.b(if m == "JMPP" { 0x63 } else { 0x65 });
                return e.imm(t, 3);
            }
            if let Opd::Indirect(inner) = &o(0).opd {
                e.set_bank_op(o(0))?;
                let c = e.ea_opd(inner, W::L)?;
                e.b(0x71);
                e.b(if m == "JMPP" { 0x00 } else { 0x20 } | c.code);
                return e.ea_ext(&c, 0);
            }
            if let Some(inner) = at_to_ear(&o(0).opd, W::L) {
                e.set_bank_op(o(0))?;
                let c = e.ea_opd(&inner, W::L)?;
                e.b(0x71);
                e.b(if m == "JMPP" { 0x00 } else { 0x20 } | c.code);
                return e.ea_ext(&c, 0);
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "INT" => {
            n_ops(ops, 1)?;
            if let Some(v) = imm(o(0)) {
                e.b(0x68);
                let ev = e.cx.eval(v)?;
                if let Some(n) = ev.known() {
                    if !(0..=255).contains(&n) {
                        e.err("E4541A: Value out of range");
                    }
                }
                e.field(&ev, 1, FixKind::U8);
                return Ok(());
            }
            if let Some(t) = addr16(o(0)) {
                e.b(0x69);
                return e.imm(t, 2);
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "INTP" => {
            n_ops(ops, 1)?;
            let t = addr16(o(0)).ok_or("E4535A: Illegal addressing mode")?;
            e.b(0x6A);
            return e.imm(t, 3);
        }
        "CALLV" => {
            n_ops(ops, 1)?;
            let v = imm(o(0)).ok_or("E4535A: Illegal addressing mode")?;
            let ev = e.cx.eval(v)?;
            return e.nibble(0xE0, &ev, true);
        }
        "MV" | "MVW" => {
            n_ops(ops, 2)?;
            if !is_a(o(0)) {
                return bad("E4535A: Illegal addressing mode");
            }
            let v = imm(o(1)).ok_or("E4535A: Illegal addressing mode")?;
            let ev = e.cx.eval(v)?;
            let k = ev.known();
            if let Some(n) = k {
                let ok = if m == "MV" { (-128..=255).contains(&n) } else { (-32768..=65535).contains(&n) };
                if !ok {
                    e.err("E4541A: Value out of range");
                }
            }
            if m == "MV" {
                if let Some(n) = k {
                    if (0..=15).contains(&n) {
                        e.b(0xD0 | n as u8);
                        return Ok(());
                    }
                }
                e.b(0x42);
                e.field(&ev, 1, FixKind::U8);
                return Ok(());
            }
            match k {
                Some(n) if (0..=0xFF).contains(&n) => {
                    e.b(0x42);
                    e.b(n as u8);
                }
                Some(n) if (-128..=-1).contains(&n) || (0xFF80..=0xFFFF).contains(&n) => {
                    e.b(0x43);
                    e.b(n as u8);
                }
                _ => {
                    e.b(0x4A);
                    e.field(&ev, 2, FixKind::U16);
                }
            }
            return Ok(());
        }
        "LINK" => {
            n_ops(ops, 1)?;
            let v = imm(o(0)).ok_or("E4535A: Illegal addressing mode")?;
            e.b(0x08);
            return e.imm(v, 1);
        }
        "ADDSP" => {
            n_ops(ops, 1)?;
            let v = imm(o(0)).ok_or("E4535A: Illegal addressing mode")?;
            let ev = e.cx.eval(v)?;
            match ev.known() {
                Some(n) if (-128..=127).contains(&n) => {
                    e.b(0x17);
                    e.field(&ev, 1, FixKind::U8);
                }
                _ => {
                    e.b(0x1F);
                    e.field(&ev, 2, FixKind::U16);
                }
            }
            return Ok(());
        }
        "MOVN" => {
            n_ops(ops, 2)?;
            if is_a(o(0)) {
                if let Some(v) = imm(o(1)) {
                    let ev = e.cx.eval(v)?;
                    return e.nibble(0xD0, &ev, false);
                }
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "PUSHW" | "POPW" => {
            n_ops(ops, 1)?;
            if let Opd::RegList(mask) = o(0).opd {
                e.b(if m == "PUSHW" { 0x4F } else { 0x5F });
                e.b(mask);
                return Ok(());
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "MOVSI" | "MOVSD" | "MOVSWI" | "MOVSWD" => {
            n_ops(ops, 2)?;
            let d = bank_of(o(0)).ok_or("E4535A: Illegal addressing mode")?;
            let s = bank_of(o(1)).ok_or("E4535A: Illegal addressing mode")?;
            let base = match m {
                "MOVSI" => 0x00,
                "MOVSD" => 0x10,
                "MOVSWI" => 0x20,
                _ => 0x30,
            };
            e.b(0x6E);
            e.b(base | d.index() << 2 | s.index());
            return Ok(());
        }
        "SCEQI" | "SCEQD" | "SCWEQI" | "SCWEQD" | "FILSI" | "FILSWI" => {
            n_ops(ops, 1)?;
            let b = bank_of(o(0)).ok_or("E4535A: Illegal addressing mode")?;
            let base = match m {
                "SCEQI" => 0x80,
                "SCEQD" => 0x90,
                "SCWEQI" => 0xA0,
                "SCWEQD" => 0xB0,
                "FILSI" => 0xC0,
                _ => 0xE0,
            };
            e.b(0x6E);
            e.b(base | b.index());
            return Ok(());
        }
        "MOVB" | "SETB" | "CLRB" | "BBC" | "BBS" | "SBBS" | "WBTS" | "WBTC" => {
            return bitop(e, m, ops);
        }
        "CBNE" | "CWBNE" => {
            n_ops(ops, 3)?;
            let word = m == "CWBNE";
            let v = imm(o(1)).ok_or("E4535A: Illegal addressing mode")?;
            let t = mem(o(2), Spec::None).ok_or("E4535A: Illegal addressing mode")?;
            let n = if word { 2 } else { 1 };
            if is_a(o(0)) {
                e.b(if word { 0x3A } else { 0x2A });
                e.imm(v, n)?;
                return e.rel8(t, 0);
            }
            if matches!(o(0).opd, Opd::AtRWInc(_)) {
                e.err("E4629A: Syntax error");
            }
            let c = e.ea(o(0), if word { W::W } else { W::B })?;
            e.b(0x70);
            e.b(if word { 0x40 } else { 0xE0 } | c.code);
            e.ea_ext(&c, n + 1)?;
            e.imm(v, n)?;
            return e.rel8(t, 0);
        }
        "DBNZ" | "DWBNZ" => {
            n_ops(ops, 2)?;
            let word = m == "DWBNZ";
            let t = mem(o(1), Spec::None).ok_or("E4535A: Illegal addressing mode")?;
            let c = e.ea(o(0), if word { W::W } else { W::B })?;
            e.b(if word { 0x76 } else { 0x74 });
            e.b(0xE0 | c.code);
            e.ea_ext(&c, 1)?;
            return e.rel8(t, 0);
        }
        _ => {}
    }

    // single-operand ea instructions
    if ops.len() == 1 {
        let (op1, op2, w) = match m {
            "INC" => (0x72, 0x40, W::B),
            "DEC" => (0x72, 0x60, W::B),
            "INCW" => (0x73, 0x40, W::W),
            "DECW" => (0x73, 0x60, W::W),
            "INCL" => (0x71, 0x40, W::L),
            "DECL" => (0x71, 0x60, W::L),
            "ROLC" => (0x72, 0x00, W::B),
            "RORC" => (0x72, 0x20, W::B),
            "NEG" => (0x75, 0x60, W::B),
            "NEGW" => (0x77, 0x60, W::W),
            "NOT" => (0x75, 0xE0, W::B),
            "NOTW" => (0x77, 0xE0, W::W),
            _ => return bad("E4600A: Invalid operation mnemonic"),
        };
        return e.ea_ins(op1, op2, o(0), w);
    }
    if ops.len() != 2 {
        return bad("E4532A: Illegal number of operands");
    }
    let (a, b) = (o(0), o(1));

    // shifts by R0
    if is_a(a) && b.bank.is_none() && b.opd == Opd::R(0) {
        let x = match m {
            "LSLW" | "SHLW" => Some(0x0C),
            "LSLL" => Some(0x1C),
            "LSL" => Some(0x2C),
            "ASRW" => Some(0x0E),
            "ASRL" => Some(0x1E),
            "ASR" => Some(0x2E),
            "LSRW" | "SHRW" => Some(0x0F),
            "LSRL" => Some(0x1F),
            "LSR" => Some(0x2F),
            "NRML" => Some(0x2D),
            _ => None,
        };
        if let Some(x) = x {
            e.b(0x6F);
            e.b(x);
            return Ok(());
        }
    }

    if is_a(a) {
        if let Some(v) = imm(b) {
            let x = match m {
                "LSLW" | "SHLW" => Some(0x08),
                "ASRW" => Some(0x0A),
                "LSRW" | "SHRW" => Some(0x0B),
                "LSLL" => Some(0x18),
                "ASRL" => Some(0x1A),
                "LSRL" => Some(0x1B),
                _ => None,
            };
            if let Some(x) = x {
                // the encoding exists; FASM907S rejects it for this CPU
                // under the LSx names but takes the SHLW/SHRW aliases
                if m != "SHLW" && m != "SHRW" {
                    e.err("E4629A: Syntax error");
                }
                e.b(0x6F);
                e.b(x);
                return e.imm(v, 1);
            }
        }
    }
    match m {
        "MOV" => return mov(e, a, b),
        "MOVX" => return movx(e, a, b),
        "MOVW" => return movw(e, a, b),
        "MOVL" => return movl(e, a, b),
        "MOVEA" => {
            if is_a(a) {
                return e.ea_ins(0x71, 0xE0, b, W::W);
            }
            if let Opd::RW(i) = a.opd {
                return e.ea_ins(0x79, i << 5, b, W::W);
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "XCH" => {
            if is_a(a) {
                return e.ea_ins(0x72, 0xE0, b, W::B);
            }
            if let Opd::R(i) = a.opd {
                return e.ea_ins(0x7E, i << 5, b, W::B);
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "XCHW" => {
            if is_a(a) && is_reg(b, Reg::T) {
                e.b(0x1E);
                return Ok(());
            }
            if is_a(a) {
                return e.ea_ins(0x73, 0xE0, b, W::W);
            }
            if let Opd::RW(i) = a.opd {
                return e.ea_ins(0x7F, i << 5, b, W::W);
            }
            return bad("E4535A: Illegal addressing mode");
        }
        "AND" | "OR" if is_reg(a, Reg::CCR) => {
            let v = imm(b).ok_or("E4535A: Illegal addressing mode")?;
            e.b(if m == "AND" { 0x24 } else { 0x25 });
            return e.imm(v, 1);
        }
        _ => {}
    }

    // arithmetic: A, #imm / A, dir / A, ea / ea, A
    struct Ar {
        imm: Option<(u8, usize)>,
        dir: Option<u8>,
        a_ea: Option<(u8, u8)>,
        ea_a: Option<(u8, u8)>,
        w: W,
    }
    let ar = match m {
        "ADD" => Ar { imm: Some((0x30, 1)), dir: Some(0x20), a_ea: Some((0x74, 0x00)), ea_a: Some((0x75, 0x00)), w: W::B },
        "SUB" => Ar { imm: Some((0x31, 1)), dir: Some(0x21), a_ea: Some((0x74, 0x20)), ea_a: Some((0x75, 0x20)), w: W::B },
        "ADDC" => Ar { imm: None, dir: None, a_ea: Some((0x74, 0x40)), ea_a: None, w: W::B },
        "CMP" => Ar { imm: Some((0x33, 1)), dir: None, a_ea: Some((0x74, 0x60)), ea_a: None, w: W::B },
        "AND" => Ar { imm: Some((0x34, 1)), dir: None, a_ea: Some((0x74, 0x80)), ea_a: Some((0x75, 0x80)), w: W::B },
        "OR" => Ar { imm: Some((0x35, 1)), dir: None, a_ea: Some((0x74, 0xA0)), ea_a: Some((0x75, 0xA0)), w: W::B },
        "XOR" => Ar { imm: Some((0x36, 1)), dir: None, a_ea: Some((0x74, 0xC0)), ea_a: Some((0x75, 0xC0)), w: W::B },
        "SUBC" => Ar { imm: None, dir: None, a_ea: Some((0x75, 0x40)), ea_a: None, w: W::B },
        "ADDW" => Ar { imm: Some((0x38, 2)), dir: None, a_ea: Some((0x76, 0x00)), ea_a: Some((0x77, 0x00)), w: W::W },
        "SUBW" => Ar { imm: Some((0x39, 2)), dir: None, a_ea: Some((0x76, 0x20)), ea_a: Some((0x77, 0x20)), w: W::W },
        "ADDCW" => Ar { imm: None, dir: None, a_ea: Some((0x76, 0x40)), ea_a: None, w: W::W },
        "CMPW" => Ar { imm: Some((0x3B, 2)), dir: None, a_ea: Some((0x76, 0x60)), ea_a: None, w: W::W },
        "ANDW" => Ar { imm: Some((0x3C, 2)), dir: None, a_ea: Some((0x76, 0x80)), ea_a: Some((0x77, 0x80)), w: W::W },
        "ORW" => Ar { imm: Some((0x3D, 2)), dir: None, a_ea: Some((0x76, 0xA0)), ea_a: Some((0x77, 0xA0)), w: W::W },
        "XORW" => Ar { imm: Some((0x3E, 2)), dir: None, a_ea: Some((0x76, 0xC0)), ea_a: Some((0x77, 0xC0)), w: W::W },
        "SUBCW" => Ar { imm: None, dir: None, a_ea: Some((0x77, 0x40)), ea_a: None, w: W::W },
        "ADDL" => Ar { imm: Some((0x18, 4)), dir: None, a_ea: Some((0x70, 0x00)), ea_a: None, w: W::L },
        "SUBL" => Ar { imm: Some((0x19, 4)), dir: None, a_ea: Some((0x70, 0x20)), ea_a: None, w: W::L },
        "CMPL" => Ar { imm: Some((0x1B, 4)), dir: None, a_ea: Some((0x70, 0x60)), ea_a: None, w: W::L },
        "ANDL" => Ar { imm: None, dir: None, a_ea: Some((0x70, 0x80)), ea_a: None, w: W::L },
        "ORL" => Ar { imm: None, dir: None, a_ea: Some((0x70, 0xA0)), ea_a: None, w: W::L },
        "XORL" => Ar { imm: None, dir: None, a_ea: Some((0x70, 0xC0)), ea_a: None, w: W::L },
        "MULU" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0x00)), ea_a: None, w: W::B },
        "MULUW" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0x20)), ea_a: None, w: W::W },
        "MUL" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0x40)), ea_a: None, w: W::B },
        "MULW" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0x60)), ea_a: None, w: W::W },
        "DIVU" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0x80)), ea_a: None, w: W::B },
        "DIVUW" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0xA0)), ea_a: None, w: W::W },
        "DIV" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0xC0)), ea_a: None, w: W::B },
        "DIVW" => Ar { imm: None, dir: None, a_ea: Some((0x78, 0xE0)), ea_a: None, w: W::W },
        _ => return bad("E4600A: Invalid operation mnemonic"),
    };
    if is_a(a) {
        if let (Some((op, n)), Some(v)) = (ar.imm, imm(b)) {
            e.b(op);
            return e.imm(v, n);
        }
        if let (Some(op), Some(v)) = (ar.dir, mem(b, Spec::S)) {
            e.set_bank_op(b)?;
            e.b(op);
            return e.dir(v);
        }
        if let Some((op1, op2)) = ar.a_ea {
            if is_ea(b, ar.w) {
                return e.ea_ins(op1, op2, b, ar.w);
            }
        }
    }
    if is_a(b) {
        if let Some((op1, op2)) = ar.ea_a {
            if is_ea(a, ar.w) {
                return e.ea_ins(op1, op2, a, ar.w);
            }
        }
    }
    bad("E4535A: Illegal addressing mode")
}

/// In JMP/CALL, `@RWi` names the register holding the address (ea mode
/// 0-7); `@@RWi` is the memory-indirect form.
fn at_to_ear(o: &Opd, w: W) -> Option<Opd> {
    match (o, w) {
        (Opd::AtRW(n), W::W) => Some(Opd::RW(*n)),
        (Opd::AtRLDisp(n, _, false), W::L) => Some(Opd::RL(*n)),
        _ => None,
    }
}

fn bank_of(o: &Operand) -> Option<Bank> {
    match o.opd {
        Opd::Reg(Reg::PCB) => Some(Bank::Pcb),
        Opd::Reg(Reg::DTB) => Some(Bank::Dtb),
        Opd::Reg(Reg::ADB) => Some(Bank::Adb),
        Opd::Reg(Reg::SPB) => Some(Bank::Spb),
        _ => None,
    }
}

/// Emits a bit instruction: 6C, op + bp (+8 for dir, +0x18 for addr16),
/// then the address and an optional branch.
fn bitins(e: &mut E, base: u8, o: &Operand, rel: Option<&Expr>) -> R<()> {
    let (spec, ex, bit) = match &o.opd {
        Opd::Mem(s, ex, Some(bit)) => (*s, ex, bit),
        _ => return bad("E4535A: Illegal addressing mode"),
    };
    e.set_bank_op(o)?;
    let bev = e.cx.eval(bit)?;
    let bitv = bev.known().unwrap_or(0);
    let mut av = e.cx.eval(ex)?;
    // a bit position of 8 or more moves the address on
    let (add, bp) = (bitv.div_euclid(8), bitv.rem_euclid(8) as u8);
    if add != 0 {
        av.val = match av.val {
            Val::Abs(v) => Val::Abs(v + add),
            Val::Rel(r) => Val::Rel(r.add_const(add)),
        };
    }
    // WBTS and WBTC take only I/O addresses; SBBS only 16-bit ones
    if matches!(base, 0xC0 | 0xE0) && rel.is_none() && (spec == Spec::S || o.bank.is_some()) {
        e.err("E4756A: Invalid address modifier");
    }
    if base == 0xE0 && rel.is_some() && spec != Spec::None && spec != Spec::D {
        e.err("E4756A: Invalid address modifier");
    }
    let spec = if matches!(base, 0xC0 | 0xE0) && rel.is_none() && spec != Spec::S { Spec::I } else { spec };
    let (off, n) = match spec {
        Spec::I => (0x00, 1),
        Spec::S => (0x08, 1),
        _ => (0x18, 2),
    };
    if spec == Spec::I && !matches!(base, 0x00 | 0x20 | 0x40 | 0x60 | 0x80 | 0xA0 | 0xC0 | 0xE0) {
        return bad("E4535A: Illegal addressing mode");
    }
    e.b(0x6C);
    match &av.val {
        Val::Abs(v) => {
            e.b(base + off + bp);
            for i in 0..n {
                e.b((*v >> (8 * i)) as u8);
            }
        }
        Val::Rel(r) => {
            // the linker writes the bit number into the opcode and the
            // byte address into the field: the expression is a bit address
            let at = e.pos();
            e.b(base + off);
            for _ in 0..n {
                e.b(0);
            }
            let ba = RExpr::Bin(
                crate::expr::BinOp::Add,
                Box::new(RExpr::Bin(crate::expr::BinOp::Mul, Box::new(r.clone()), Box::new(RExpr::Const(8)))),
                Box::new(RExpr::Const(bp as i64)),
            );
            let kind = if spec == Spec::S { FixKind::BitDir } else { FixKind::Bit(n as u8) };
            // FASM writes the address, then the bit number and the ':'
            // operator unless the bit number is 0, then BITPOS or BITADR
            let rpn = av.rpn + 1 + if bitv != 0 { 6 } else { 0 };
            e.out.fixes.push(Fix { off: at, kind, e: ba, rpn });
        }
    }
    if let Some(t) = rel {
        e.rel8(t, 0)?;
    }
    Ok(())
}

fn bitop(e: &mut E, m: &str, ops: &[Operand]) -> R<()> {
    match m {
        "MOVB" => {
            n_ops(ops, 2)?;
            if is_a(&ops[0]) {
                return bitins(e, 0x00, &ops[1], None);
            }
            if is_a(&ops[1]) {
                return bitins(e, 0x20, &ops[0], None);
            }
            bad("E4535A: Illegal addressing mode")
        }
        "CLRB" => {
            n_ops(ops, 1)?;
            bitins(e, 0x40, &ops[0], None)
        }
        "SETB" => {
            n_ops(ops, 1)?;
            bitins(e, 0x60, &ops[0], None)
        }
        "BBC" | "BBS" | "SBBS" => {
            n_ops(ops, 2)?;
            let t = mem(&ops[1], Spec::None).ok_or("E4535A: Illegal addressing mode")?;
            let base = match m {
                "BBC" => 0x80,
                "BBS" => 0xA0,
                _ => 0xE0,
            };
            bitins(e, base, &ops[0], Some(t))
        }
        "WBTS" | "WBTC" => {
            n_ops(ops, 1)?;
            bitins(e, if m == "WBTS" { 0xC0 } else { 0xE0 }, &ops[0], None)
        }
        _ => unreachable!(),
    }
}

fn brg(r: Reg) -> Option<u8> {
    Some(match r {
        Reg::DTB => 0,
        Reg::ADB => 1,
        Reg::SSB => 2,
        Reg::USB => 3,
        Reg::DPR => 4,
        Reg::PCB => 6,
        _ => return None,
    })
}

fn mov(e: &mut E, a: &Operand, b: &Operand) -> R<()> {
    // MOV brg,#imm8 has an encoding (6F 50+r) that FASM907S still emits
    // but rejects for this CPU; PCB is not accepted at all
    if let (Opd::Reg(r), Opd::Imm(v)) = (&a.opd, &b.opd) {
        let code = match r {
            Reg::DTB => Some(0),
            Reg::ADB => Some(1),
            Reg::SSB => Some(2),
            Reg::USB => Some(3),
            Reg::DPR => Some(4),
            Reg::SPB => Some(5),
            Reg::PCB => return bad("E4802A: Invalid register"),
            _ => None,
        };
        if let Some(c) = code {
            e.err("E4629A: Syntax error");
            e.b(0x6F);
            e.b(0x50 + c);
            let ev = e.cx.eval(v)?;
            e.field(&ev, 1, FixKind::U8);
            return Ok(());
        }
    }
    if is_a(a) {
        match &b.opd {
            Opd::Imm(v) if b.bank.is_none() => {
                e.b(0x42);
                return e.imm(v, 1);
            }
            Opd::R(i) if b.bank.is_none() => {
                e.b(0x80 + i);
                return Ok(());
            }
            Opd::Reg(r) if b.bank.is_none() => {
                if let Some(x) = brg(*r) {
                    e.b(0x6F);
                    e.b(x);
                    return Ok(());
                }
            }
            Opd::AtA => {
                e.set_bank_op(b)?;
                e.b(0x6F);
                e.b(0x05);
                return Ok(());
            }
            Opd::AtRLDisp(n, d, _) => {
                e.set_bank_op(b)?;
                e.b(0x6F);
                e.b(0x40 + 2 * n);
                return e.d8(d);
            }
            Opd::Mem(Spec::S, v, None) => {
                e.set_bank_op(b)?;
                e.b(0x40);
                return e.dir(v);
            }
            Opd::Mem(Spec::I, v, None) => {
                e.set_bank_op(b)?;
                e.b(0x50);
                return e.imm(v, 1);
            }
            Opd::Mem(Spec::None | Spec::D, v, None) => {
                e.set_bank_op(b)?;
                e.b(0x52);
                return e.imm(v, 2);
            }
            _ => {}
        }
        if is_ea(b, W::B) {
            return e.ea_ins(0x72, 0x80, b, W::B);
        }
    }
    if is_a(b) {
        match &a.opd {
            Opd::R(i) if a.bank.is_none() => {
                e.b(0x90 + i);
                return Ok(());
            }
            Opd::Reg(r) if a.bank.is_none() => {
                if let Some(x) = brg(*r) {
                    if *r != Reg::PCB {
                        e.b(0x6F);
                        e.b(0x10 + x);
                        return Ok(());
                    }
                }
            }
            Opd::AtRLDisp(n, d, _) => {
                e.set_bank_op(a)?;
                e.b(0x6F);
                e.b(0x30 + 2 * n);
                return e.d8(d);
            }
            Opd::Mem(Spec::S, v, None) => {
                e.set_bank_op(a)?;
                e.b(0x41);
                return e.dir(v);
            }
            Opd::Mem(Spec::I, v, None) => {
                e.set_bank_op(a)?;
                e.b(0x51);
                return e.imm(v, 1);
            }
            Opd::Mem(Spec::None | Spec::D, v, None) => {
                e.set_bank_op(a)?;
                e.b(0x53);
                return e.imm(v, 2);
            }
            _ => {}
        }
        if is_ea(a, W::B) {
            return e.ea_ins(0x72, 0xA0, a, W::B);
        }
    }
    if a.opd == Opd::AtAL && is_reg(b, Reg::AH) || a.opd == Opd::AtA && is_reg(b, Reg::T) {
        e.set_bank_op(a)?;
        e.b(0x6F);
        e.b(0x15);
        return Ok(());
    }
    if let Opd::Imm(v) = &b.opd {
        match &a.opd {
            Opd::R(i) if a.bank.is_none() => {
                e.b(0xA0 + i);
                return e.imm(v, 1);
            }
            Opd::Reg(Reg::RP) => {
                e.b(0x0A);
                return e.imm(v, 1);
            }
            Opd::Reg(Reg::ILM) => {
                e.b(0x1A);
                return e.imm(v, 1);
            }
            Opd::Mem(Spec::S, x, None) => {
                e.set_bank_op(a)?;
                e.b(0x44);
                e.dir(x)?;
                return e.imm(v, 1);
            }
            Opd::Mem(Spec::I, x, None) => {
                e.set_bank_op(a)?;
                e.b(0x54);
                e.imm(x, 1)?;
                return e.imm(v, 1);
            }
            _ => {}
        }
        if is_ea(a, W::B) {
            let c = e.ea(a, W::B)?;
            e.b(0x71);
            e.b(0xC0 | c.code);
            e.ea_ext(&c, 1)?;
            return e.imm(v, 1);
        }
    }
    // MOV Ri, ea / MOV ea, Ri
    if let Opd::R(i) = a.opd {
        if a.bank.is_none() && is_ea(b, W::B) {
            return e.ea_ins(0x7A, i << 5, b, W::B);
        }
    }
    if let Opd::R(i) = b.opd {
        if b.bank.is_none() && is_ea(a, W::B) {
            return e.ea_ins(0x7C, i << 5, a, W::B);
        }
    }
    bad("E4535A: Illegal addressing mode")
}

fn movx(e: &mut E, a: &Operand, b: &Operand) -> R<()> {
    if !is_a(a) {
        return bad("E4535A: Illegal addressing mode");
    }
    match &b.opd {
        Opd::Imm(v) if b.bank.is_none() => {
            e.b(0x43);
            return e.imm(v, 1);
        }
        Opd::R(i) if b.bank.is_none() => {
            e.b(0xB0 + i);
            return Ok(());
        }
        Opd::AtA => {
            e.set_bank_op(b)?;
            e.b(0x6F);
            e.b(0x16);
            return Ok(());
        }
        Opd::AtRLDisp(n, d, _) => {
            e.set_bank_op(b)?;
            e.b(0x6F);
            e.b(0x20 + 2 * n);
            return e.d8(d);
        }
        Opd::Mem(Spec::S, v, None) => {
            e.set_bank_op(b)?;
            e.b(0x45);
            return e.dir(v);
        }
        Opd::Mem(Spec::I, v, None) => {
            e.set_bank_op(b)?;
            e.b(0x55);
            return e.imm(v, 1);
        }
        Opd::Mem(Spec::None | Spec::D, v, None) => {
            e.set_bank_op(b)?;
            e.b(0x57);
            return e.imm(v, 2);
        }
        Opd::AtRW(n) if *n >= 4 => {
            e.set_bank_op(b)?;
            e.b(0xC0 + n);
            e.b(0);
            return Ok(());
        }
        Opd::AtRWDisp(n, d) => {
            let ev = e.cx.eval(d)?;
            if let Some(v) = ev.known() {
                if (-128..=127).contains(&v) {
                    e.set_bank_op(b)?;
                    e.b(0xC0 + n);
                    e.b(v as u8);
                    return Ok(());
                }
            }
        }
        _ => {}
    }
    if is_ea(b, W::B) {
        return e.ea_ins(0x72, 0xC0, b, W::B);
    }
    bad("E4535A: Illegal addressing mode")
}

fn movw(e: &mut E, a: &Operand, b: &Operand) -> R<()> {
    if is_a(a) {
        match &b.opd {
            Opd::Imm(v) if b.bank.is_none() => {
                e.b(0x4A);
                return e.imm(v, 2);
            }
            Opd::RW(i) if b.bank.is_none() => {
                e.b(0x88 + i);
                return Ok(());
            }
            Opd::Reg(Reg::SP) => {
                e.b(0x46);
                return Ok(());
            }
            Opd::AtA => {
                e.set_bank_op(b)?;
                e.b(0x6F);
                e.b(0x0D);
                return Ok(());
            }
            Opd::AtRLDisp(n, d, _) => {
                e.set_bank_op(b)?;
                e.b(0x6F);
                e.b(0x48 + 2 * n);
                return e.d8(d);
            }
            Opd::Mem(Spec::S, v, None) => {
                e.set_bank_op(b)?;
                e.b(0x48);
                return e.dir(v);
            }
            Opd::Mem(Spec::I, v, None) => {
                e.set_bank_op(b)?;
                e.b(0x58);
                return e.imm(v, 1);
            }
            Opd::Mem(Spec::None | Spec::D, v, None) => {
                e.set_bank_op(b)?;
                e.b(0x5A);
                return e.imm(v, 2);
            }
            Opd::AtRW(n) if *n >= 4 => {
                e.set_bank_op(b)?;
                e.b(0xB8 + n);
                e.b(0);
                return Ok(());
            }
            Opd::AtRWDisp(n, d) => {
                let ev = e.cx.eval(d)?;
                if let Some(v) = ev.known() {
                    if (-128..=127).contains(&v) {
                        e.set_bank_op(b)?;
                        e.b(0xB8 + n);
                        e.b(v as u8);
                        return Ok(());
                    }
                }
            }
            _ => {}
        }
        if is_ea(b, W::W) {
            return e.ea_ins(0x73, 0x80, b, W::W);
        }
    }
    if is_a(b) {
        match &a.opd {
            Opd::RW(i) if a.bank.is_none() => {
                e.b(0x98 + i);
                return Ok(());
            }
            Opd::Reg(Reg::SP) => {
                e.b(0x47);
                return Ok(());
            }
            Opd::AtRLDisp(n, d, _) => {
                e.set_bank_op(a)?;
                e.b(0x6F);
                e.b(0x38 + 2 * n);
                return e.d8(d);
            }
            Opd::Mem(Spec::S, v, None) => {
                e.set_bank_op(a)?;
                e.b(0x49);
                return e.dir(v);
            }
            Opd::Mem(Spec::I, v, None) => {
                e.set_bank_op(a)?;
                e.b(0x59);
                return e.imm(v, 1);
            }
            Opd::Mem(Spec::None | Spec::D, v, None) => {
                e.set_bank_op(a)?;
                e.b(0x5B);
                return e.imm(v, 2);
            }
            Opd::AtRW(n) if *n >= 4 => {
                e.set_bank_op(a)?;
                e.b(0xC8 + n);
                e.b(0);
                return Ok(());
            }
            Opd::AtRWDisp(n, d) => {
                let ev = e.cx.eval(d)?;
                if let Some(v) = ev.known() {
                    if (-128..=127).contains(&v) {
                        e.set_bank_op(a)?;
                        e.b(0xC8 + n);
                        e.b(v as u8);
                        return Ok(());
                    }
                }
            }
            _ => {}
        }
        if is_ea(a, W::W) {
            return e.ea_ins(0x73, 0xA0, a, W::W);
        }
    }
    if a.opd == Opd::AtAL && is_reg(b, Reg::AH) || a.opd == Opd::AtA && is_reg(b, Reg::T) {
        e.set_bank_op(a)?;
        e.b(0x6F);
        e.b(0x1D);
        return Ok(());
    }
    if let Opd::Imm(v) = &b.opd {
        match &a.opd {
            Opd::RW(i) if a.bank.is_none() => {
                e.b(0xA8 + i);
                return e.imm(v, 2);
            }
            Opd::Mem(Spec::I, x, None) => {
                e.set_bank_op(a)?;
                e.b(0x56);
                e.imm(x, 1)?;
                return e.imm(v, 2);
            }
            _ => {}
        }
        if is_ea(a, W::W) {
            let c = e.ea(a, W::W)?;
            e.b(0x73);
            e.b(0xC0 | c.code);
            e.ea_ext(&c, 2)?;
            return e.imm(v, 2);
        }
    }
    if let Opd::RW(i) = a.opd {
        if a.bank.is_none() && is_ea(b, W::W) {
            return e.ea_ins(0x7B, i << 5, b, W::W);
        }
    }
    if let Opd::RW(i) = b.opd {
        if b.bank.is_none() && is_ea(a, W::W) {
            return e.ea_ins(0x7D, i << 5, a, W::W);
        }
    }
    bad("E4535A: Illegal addressing mode")
}

fn movl(e: &mut E, a: &Operand, b: &Operand) -> R<()> {
    if is_a(a) {
        if let Some(v) = imm(b) {
            e.b(0x4B);
            return e.imm(v, 4);
        }
        if is_ea(b, W::L) {
            return e.ea_ins(0x71, 0x80, b, W::L);
        }
    }
    if is_a(b) && is_ea(a, W::L) {
        return e.ea_ins(0x71, 0xA0, a, W::L);
    }
    bad("E4535A: Illegal addressing mode")
}

#[allow(dead_code)]
fn unused(c: &EaCode) -> usize {
    c.ext_len()
}
