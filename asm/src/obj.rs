//! Our object format: a line-based text file (documented in asm/README.md).
//!
//! ```text
//! F2OBJ 1
//! MODULE name
//! SOURCE file.asm
//! LIBRARY lib905m.lib
//! SECTION index name kind ALIGN=n|LOCATE=0xADDR SIZE=0xN
//! DATA section offset hexbytes      (records, in the order emitted)
//! FIX section offset kind line rpn...
//! SYM name G|L ABS value
//! SYM name G|L REL section offset
//! EXTERN name
//! END
//! ```

use crate::value::{FixKind, RExpr};

#[derive(Clone, Debug, Default)]
pub struct Object {
    pub module: String,
    pub source: String,
    pub sections: Vec<ObjSection>,
    pub symbols: Vec<ObjSym>,
    pub externs: Vec<String>,
    pub libraries: Vec<String>,
    /// initialised data as (section, offset, bytes), in emission order;
    /// each record is at most 255 bytes (see NOTES.md)
    pub records: Vec<(usize, u32, Vec<u8>)>,
}

#[derive(Clone, Debug)]
pub struct ObjSection {
    pub name: String,
    pub kind: String,
    pub align: u32,
    pub locate: Option<u32>,
    pub size: u32,
    pub fixes: Vec<ObjFix>,
}

#[derive(Clone, Debug)]
pub struct ObjFix {
    pub off: u32,
    pub kind: FixKind,
    pub e: RExpr,
    /// source line, for messages
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SymDef {
    Abs(i64),
    Rel(usize, i64),
}

#[derive(Clone, Debug)]
pub struct ObjSym {
    pub name: String,
    pub global: bool,
    pub def: SymDef,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("odd hex".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "bad hex".to_string()))
        .collect()
}

fn num(s: &str) -> Result<i64, String> {
    let r = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("-0x")) {
        i64::from_str_radix(h, 16).map(|v| if s.starts_with('-') { -v } else { v })
    } else {
        s.parse::<i64>()
    };
    r.map_err(|_| format!("bad number {s}"))
}

impl Object {
    pub fn write(&self) -> String {
        let mut o = String::new();
        o += "F2OBJ 1\n";
        o += &format!("MODULE {}\n", self.module);
        o += &format!("SOURCE {}\n", self.source);
        for l in &self.libraries {
            o += &format!("LIBRARY {l}\n");
        }
        for (i, s) in self.sections.iter().enumerate() {
            let place = match s.locate {
                Some(a) => format!("LOCATE=0x{a:X}"),
                None => format!("ALIGN={}", s.align),
            };
            o += &format!("SECTION {i} {} {} {place} SIZE=0x{:X}\n", s.name, s.kind, s.size);
        }
        for (i, off, b) in &self.records {
            o += &format!("DATA {i} 0x{off:X} {}\n", hex(b));
        }
        for (i, s) in self.sections.iter().enumerate() {
            for f in &s.fixes {
                let mut r = Vec::new();
                f.e.rpn(&mut r);
                o += &format!("FIX {i} 0x{:X} {} {} {}\n", f.off, f.kind.name(), f.line, r.join(" "));
            }
        }
        for s in &self.symbols {
            let g = if s.global { "G" } else { "L" };
            match s.def {
                SymDef::Abs(v) => o += &format!("SYM {} {g} ABS {v}\n", s.name),
                SymDef::Rel(sec, off) => o += &format!("SYM {} {g} REL {sec} {off}\n", s.name),
            }
        }
        for e in &self.externs {
            o += &format!("EXTERN {e}\n");
        }
        o += "END\n";
        o
    }

    pub fn read(text: &str) -> Result<Object, String> {
        let mut o = Object::default();
        let mut lines = text.lines();
        if lines.next().map(|l| l.trim()) != Some("F2OBJ 1") {
            return Err("not an F2OBJ object file".into());
        }
        for l in lines {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.is_empty() {
                continue;
            }
            match f[0] {
                "MODULE" => o.module = f.get(1).unwrap_or(&"").to_string(),
                "SOURCE" => o.source = l[7.min(l.len())..].to_string(),
                "LIBRARY" => o.libraries.push(f.get(1).unwrap_or(&"").to_string()),
                "SECTION" => {
                    if f.len() < 6 {
                        return Err(format!("bad line: {l}"));
                    }
                    let (align, locate) = if let Some(a) = f[4].strip_prefix("LOCATE=") {
                        (1, Some(num(a)? as u32))
                    } else {
                        (num(f[4].strip_prefix("ALIGN=").ok_or("bad section")?)? as u32, None)
                    };
                    let size = num(f[5].strip_prefix("SIZE=").ok_or("bad section")?)? as u32;
                    o.sections.push(ObjSection {
                        name: f[2].to_string(),
                        kind: f[3].to_string(),
                        align,
                        locate,
                        size,
                        fixes: Vec::new(),
                    });
                }
                "DATA" => {
                    let i = num(f[1])? as usize;
                    let off = num(f[2])? as u32;
                    let b = unhex(f.get(3).unwrap_or(&""))?;
                    if i >= o.sections.len() {
                        return Err("bad section index".into());
                    }
                    o.records.push((i, off, b));
                }
                "FIX" => {
                    let i = num(f[1])? as usize;
                    let off = num(f[2])? as u32;
                    let kind = FixKind::parse(f[3]).ok_or("bad fix kind")?;
                    let line = num(f[4])? as u32;
                    let e = RExpr::from_rpn(&f[5..])?;
                    o.sections.get_mut(i).ok_or("bad section index")?.fixes.push(ObjFix { off, kind, e, line });
                }
                "SYM" => {
                    let global = f[2] == "G";
                    let def = match f[3] {
                        "ABS" => SymDef::Abs(num(f[4])?),
                        _ => SymDef::Rel(num(f[4])? as usize, num(f[5])?),
                    };
                    o.symbols.push(ObjSym { name: f[1].to_string(), global, def });
                }
                "EXTERN" => o.externs.push(f[1].to_string()),
                "END" => break,
                _ => return Err(format!("bad line: {l}")),
            }
        }
        Ok(o)
    }
}
