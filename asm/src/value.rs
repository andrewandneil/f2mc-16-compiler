//! Values of expressions after assembly: absolute numbers, or relocatable
//! expressions that the linker finishes.

use crate::expr::{BinOp, NameOp, UnOp};

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Abs(i64),
    Rel(RExpr),
}

/// A relocatable expression. Leaves are module-local labels (section
/// index and offset), external symbols, section starts and constants.
#[derive(Clone, Debug, PartialEq)]
pub enum RExpr {
    Const(i64),
    Label(usize, i64),
    Ext(String),
    /// start address of a section of this module (a section name used as a term)
    Sec(usize),
    /// start address of a section named in another module
    SecName(String),
    /// SIZEOF section
    Size(String),
    Un(UnOp, Box<RExpr>),
    Bin(BinOp, Box<RExpr>, Box<RExpr>),
    Name(NameOp, Box<RExpr>),
}

impl RExpr {
    pub fn add_const(self, k: i64) -> RExpr {
        if k == 0 {
            return self;
        }
        match self {
            RExpr::Const(v) => RExpr::Const(v + k),
            RExpr::Label(s, o) => RExpr::Label(s, o + k),
            RExpr::Bin(BinOp::Add, a, b) if matches!(*b, RExpr::Const(_)) => {
                let RExpr::Const(c) = *b else { unreachable!() };
                if c + k == 0 {
                    *a
                } else {
                    RExpr::Bin(BinOp::Add, a, Box::new(RExpr::Const(c + k)))
                }
            }
            other => RExpr::Bin(BinOp::Add, Box::new(other), Box::new(RExpr::Const(k))),
        }
    }

    /// Reverse Polish form, for the object file.
    pub fn rpn(&self, out: &mut Vec<String>) {
        match self {
            RExpr::Const(v) => out.push(format!("#{v}")),
            RExpr::Label(s, o) => out.push(format!("L{s}:{o}")),
            RExpr::Ext(n) => out.push(format!("X{n}")),
            RExpr::Sec(s) => out.push(format!("S{s}")),
            RExpr::SecName(n) => out.push(format!("N{n}")),
            RExpr::Size(n) => out.push(format!("Z{n}")),
            RExpr::Un(op, a) => {
                a.rpn(out);
                out.push(
                    match op {
                        UnOp::Neg => "neg",
                        UnOp::Plus => "pos",
                        UnOp::Not => "~",
                        UnOp::LNot => "!",
                    }
                    .into(),
                );
            }
            RExpr::Bin(op, a, b) => {
                a.rpn(out);
                b.rpn(out);
                out.push(op.name().into());
            }
            RExpr::Name(op, a) => {
                a.rpn(out);
                out.push(
                    match op {
                        NameOp::Bnksym => "bnksym",
                        NameOp::Bnksec => "bnksec",
                        NameOp::Sizeof => "sizeof",
                        NameOp::Page => "page",
                        NameOp::Bitadr => "bitadr",
                        NameOp::Bitpos => "bitpos",
                    }
                    .into(),
                );
            }
        }
    }

    pub fn from_rpn(toks: &[&str]) -> Result<RExpr, String> {
        let mut st: Vec<RExpr> = Vec::new();
        for t in toks {
            let pop = |st: &mut Vec<RExpr>| st.pop().ok_or_else(|| "bad expression".to_string());
            let e = if let Some(v) = t.strip_prefix('#') {
                RExpr::Const(v.parse().map_err(|_| format!("bad constant {t}"))?)
            } else if let Some(v) = t.strip_prefix('L') {
                let (s, o) = v.split_once(':').ok_or("bad label")?;
                RExpr::Label(s.parse().map_err(|_| "bad label")?, o.parse().map_err(|_| "bad label")?)
            } else if let Some(v) = t.strip_prefix('X') {
                RExpr::Ext(v.to_string())
            } else if let Some(v) = t.strip_prefix('S') {
                RExpr::Sec(v.parse().map_err(|_| "bad section")?)
            } else if let Some(v) = t.strip_prefix('N') {
                RExpr::SecName(v.to_string())
            } else if let Some(v) = t.strip_prefix('Z') {
                RExpr::Size(v.to_string())
            } else {
                let un = match *t {
                    "neg" => Some(UnOp::Neg),
                    "pos" => Some(UnOp::Plus),
                    "~" => Some(UnOp::Not),
                    "!" => Some(UnOp::LNot),
                    _ => None,
                };
                let nm = match *t {
                    "bnksym" => Some(NameOp::Bnksym),
                    "bnksec" => Some(NameOp::Bnksec),
                    "sizeof" => Some(NameOp::Sizeof),
                    "page" => Some(NameOp::Page),
                    "bitadr" => Some(NameOp::Bitadr),
                    "bitpos" => Some(NameOp::Bitpos),
                    _ => None,
                };
                if let Some(op) = un {
                    let a = pop(&mut st)?;
                    RExpr::Un(op, Box::new(a))
                } else if let Some(op) = nm {
                    let a = pop(&mut st)?;
                    RExpr::Name(op, Box::new(a))
                } else if let Some(op) = BinOp::from_name(t) {
                    let b = pop(&mut st)?;
                    let a = pop(&mut st)?;
                    RExpr::Bin(op, Box::new(a), Box::new(b))
                } else {
                    return Err(format!("bad token {t}"));
                }
            };
            st.push(e);
        }
        if st.len() != 1 {
            return Err("bad expression".into());
        }
        Ok(st.pop().unwrap())
    }
}

/// How a relocated field is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixKind {
    /// 8-bit value (immediate, I/O or short-direct address, bank)
    U8,
    /// 8-bit signed displacement
    S8,
    U16,
    U24,
    U32,
    /// 8-bit branch displacement, relative to the given offset in the
    /// section (the end of the instruction)
    Pc8(i64),
    /// 16-bit @PC+disp displacement, relative to the given offset
    Pc16(i64),
    /// bit address: the field covers the opcode byte (whose low three
    /// bits get the bit number) and an address of 1 or 2 bytes after it
    Bit(u8),
    /// low four bits of the opcode byte
    U4,
    /// short-direct address: low byte, unchecked
    Dir8,
    /// JMP/CALL addr16: must be in the bank of the instruction
    J16,
    /// bit address with a short-direct byte address
    BitDir,
}

impl FixKind {
    pub fn size(self) -> usize {
        match self {
            FixKind::U8 | FixKind::S8 | FixKind::Pc8(_) | FixKind::U4 | FixKind::Dir8 => 1,
            FixKind::J16 => 2,
            FixKind::BitDir => 2,
            FixKind::U16 | FixKind::Pc16(_) => 2,
            FixKind::Bit(n) => 1 + n as usize,
            FixKind::U24 => 3,
            FixKind::U32 => 4,
        }
    }
    pub fn name(self) -> String {
        match self {
            FixKind::U8 => "u8".into(),
            FixKind::S8 => "s8".into(),
            FixKind::U16 => "u16".into(),
            FixKind::U24 => "u24".into(),
            FixKind::U32 => "u32".into(),
            FixKind::Pc8(e) => format!("pc8@{e}"),
            FixKind::Pc16(e) => format!("pc16@{e}"),
            FixKind::Bit(n) => format!("bit{n}"),
            FixKind::U4 => "u4".into(),
            FixKind::Dir8 => "dir8".into(),
            FixKind::J16 => "j16".into(),
            FixKind::BitDir => "bitdir".into(),
        }
    }
    pub fn parse(s: &str) -> Option<FixKind> {
        Some(match s {
            "u8" => FixKind::U8,
            "s8" => FixKind::S8,
            "u16" => FixKind::U16,
            "u24" => FixKind::U24,
            "u32" => FixKind::U32,
            "bit1" => FixKind::Bit(1),
            "bit2" => FixKind::Bit(2),
            "u4" => FixKind::U4,
            "dir8" => FixKind::Dir8,
            "j16" => FixKind::J16,
            "bitdir" => FixKind::BitDir,
            _ => {
                if let Some(v) = s.strip_prefix("pc16@") {
                    FixKind::Pc16(v.parse().ok()?)
                } else {
                    FixKind::Pc8(s.strip_prefix("pc8@")?.parse().ok()?)
                }
            }
        })
    }
}
