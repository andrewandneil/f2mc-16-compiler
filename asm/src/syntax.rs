//! Source lines and operands.
//!
//! Statement format (manual 7.1): an optional symbol, which starts in the
//! first column or ends with a colon; an operation; operands separated by
//! commas; comments after `;` or `//`, or between `/*` and `*/`; a
//! backslash at the end of a line continues it.

use crate::expr::{Expr, parse_expr};

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub label: Option<String>,
    pub op: Option<String>,
    pub operands: Vec<String>,
    /// the operand field as written, for directives that need it whole
    pub rest: String,
}

/// Removes comments. `in_block` carries an open `/* */` comment from one
/// line to the next.
pub fn strip_comments(s: &str, in_block: &mut bool) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if *in_block {
            if c == b'*' && b.get(i + 1) == Some(&b'/') {
                *in_block = false;
                out.push(' ');
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            out.push(c as char);
            if c == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1] as char);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => {
                quote = Some(c);
                out.push('"');
            }
            b'\'' => {
                // a quote right after H/B/Q/D/O starts a prefixed constant,
                // not a character constant
                let prev = if i > 0 { b[i - 1] } else { b' ' };
                let prev2 = if i > 1 { b[i - 2] } else { b' ' };
                let prefixed = matches!(prev.to_ascii_uppercase(), b'H' | b'B' | b'Q' | b'D' | b'O' | b'F')
                    && !(prev2 as char).is_ascii_alphanumeric()
                    && prev2 != b'_';
                if !prefixed {
                    quote = Some(c);
                }
                out.push('\'');
            }
            b';' => break,
            b'/' if b.get(i + 1) == Some(&b'/') => break,
            b'/' if b.get(i + 1) == Some(&b'*') => {
                *in_block = true;
                i += 2;
                continue;
            }
            _ => out.push(c as char),
        }
        i += 1;
    }
    out
}

/// Splits at top-level commas (outside parentheses, strings and
/// character constants).
pub fn split_operands(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    let mut cur = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            cur.push(c as char);
            if c == b'\\' && i + 1 < b.len() {
                cur.push(b[i + 1] as char);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => {
                quote = Some(c);
                cur.push('"');
            }
            b'\'' => {
                let prev = if i > 0 { b[i - 1] } else { b' ' };
                let prev2 = if i > 1 { b[i - 2] } else { b' ' };
                let prefixed = matches!(prev.to_ascii_uppercase(), b'H' | b'B' | b'Q' | b'D' | b'O' | b'F')
                    && !(prev2 as char).is_ascii_alphanumeric()
                    && prev2 != b'_';
                if !prefixed {
                    quote = Some(c);
                }
                cur.push('\'');
            }
            b'(' => {
                depth += 1;
                cur.push('(');
            }
            b')' => {
                depth -= 1;
                cur.push(')');
            }
            b',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c as char),
        }
        i += 1;
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Parses one logical line (comments already removed).
pub fn parse_line(s: &str) -> Line {
    let mut line = Line::default();
    let mut rest: &str = s;
    // symbol in column 1, with or without a colon
    if rest.starts_with(|c: char| is_name_start(c)) {
        let end = rest.find(|c: char| !is_name_char(c)).unwrap_or(rest.len());
        line.label = Some(rest[..end].to_string());
        rest = &rest[end..];
        if let Some(r) = rest.strip_prefix(':') {
            rest = r;
        }
    } else {
        // `name:` after leading blanks
        let t = rest.trim_start();
        if t.starts_with(|c: char| is_name_start(c)) {
            let end = t.find(|c: char| !is_name_char(c)).unwrap_or(t.len());
            if t[end..].starts_with(':') && !t[end + 1..].starts_with(':') {
                line.label = Some(t[..end].to_string());
                rest = &t[end + 1..];
            }
        }
    }
    let t = rest.trim_start();
    if t.is_empty() {
        return line;
    }
    let end = t.find([' ', '\t']).unwrap_or(t.len());
    line.op = Some(t[..end].to_string());
    let ops = t[end..].trim();
    line.rest = ops.to_string();
    if !ops.is_empty() {
        line.operands = split_operands(ops);
    }
    line
}

// --- operands ---------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bank {
    Pcb,
    Dtb,
    Adb,
    Spb,
}

impl Bank {
    pub fn prefix(self) -> u8 {
        match self {
            Bank::Pcb => 0x04,
            Bank::Dtb => 0x05,
            Bank::Adb => 0x06,
            Bank::Spb => 0x07,
        }
    }
    pub fn index(self) -> u8 {
        match self {
            Bank::Pcb => 0,
            Bank::Dtb => 1,
            Bank::Adb => 2,
            Bank::Spb => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reg {
    A,
    AH,
    AL,
    SP,
    PS,
    CCR,
    RP,
    ILM,
    T,
    PCB,
    DTB,
    ADB,
    SSB,
    USB,
    DPR,
    SPB,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spec {
    None,
    I,
    S,
    D,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Opd {
    Reg(Reg),
    R(u8),
    RW(u8),
    RL(u8),
    /// @A
    AtA,
    /// @AL
    AtAL,
    /// @RWi
    AtRW(u8),
    /// @RWi+
    AtRWInc(u8),
    /// @RWi+disp
    AtRWDisp(u8, Expr),
    /// @RLi+disp (disp 0 for plain @RLi)
    AtRLDisp(u8, Expr, bool),
    /// @RW0+RW7 (0) or @RW1+RW7 (1)
    AtRWIdx(u8),
    /// @PC+disp
    AtPC(Expr),
    Imm(Expr),
    /// an address: plain, I:, S: or D:, with an optional bit position
    Mem(Spec, Expr, Option<Expr>),
    RegList(u8),
    /// `@@...`, `@RLi` and the like in JMP/CALL: one more level of `@`
    Indirect(Box<Opd>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Operand {
    pub bank: Option<Bank>,
    pub opd: Opd,
}

fn reg_num(s: &str, prefix: &str, max: u8) -> Option<u8> {
    let u = s.to_ascii_uppercase();
    let r = u.strip_prefix(prefix)?;
    if r.len() != 1 {
        return None;
    }
    let n = r.parse::<u8>().ok()?;
    (n <= max).then_some(n)
}

pub fn parse_reg(s: &str) -> Option<Opd> {
    let u = s.trim().to_ascii_uppercase();
    let r = match u.as_str() {
        "A" => Reg::A,
        "AH" => Reg::AH,
        "AL" => Reg::AL,
        "SP" => Reg::SP,
        "PS" => Reg::PS,
        "CCR" => Reg::CCR,
        "RP" => Reg::RP,
        "ILM" => Reg::ILM,
        "PCB" => Reg::PCB,
        "DTB" => Reg::DTB,
        "ADB" => Reg::ADB,
        "SSB" => Reg::SSB,
        "USB" => Reg::USB,
        "DPR" => Reg::DPR,
        "SPB" => Reg::SPB,
        _ => {
            if let Some(n) = reg_num(&u, "RW", 7) {
                return Some(Opd::RW(n));
            }
            if let Some(n) = reg_num(&u, "RL", 3) {
                return Some(Opd::RL(n));
            }
            if let Some(n) = reg_num(&u, "R", 7) {
                return Some(Opd::R(n));
            }
            return None;
        }
    };
    Some(Opd::Reg(r))
}

fn parse_reglist(inner: &str) -> Option<u8> {
    let mut mask = 0u8;
    for part in inner.split(',') {
        let p = part.trim();
        if p.is_empty() {
            return None;
        }
        if let Some((a, b)) = p.split_once('-') {
            let a = reg_num(a.trim(), "RW", 7)?;
            let b = reg_num(b.trim(), "RW", 7)?;
            if a > b {
                return None;
            }
            for r in a..=b {
                mask |= 1 << r;
            }
        } else {
            mask |= 1 << reg_num(p, "RW", 7)?;
        }
    }
    Some(mask)
}

/// Splits `s` at its top-level colons (outside parentheses and quotes).
fn split_colons(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'\'' => {
                let prev = if i > 0 { b[i - 1] } else { b' ' };
                if !matches!(prev.to_ascii_uppercase(), b'H' | b'B' | b'Q' | b'D' | b'O') {
                    quote = Some(c);
                }
            }
            b'(' => depth += 1,
            b')' => depth -= 1,
            b':' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&s[start..]);
    out
}

fn parse_at(s: &str) -> Result<Opd, String> {
    // s is after the '@'
    let t = s.trim();
    if t.starts_with('@') {
        return Ok(Opd::Indirect(Box::new(parse_at(&t[1..])?)));
    }
    let u = t.to_ascii_uppercase();
    if u == "A" {
        return Ok(Opd::AtA);
    }
    if u == "AL" {
        return Ok(Opd::AtAL);
    }
    // register name, then optional +/- part
    let end = t.find(|c: char| !is_name_char(c)).unwrap_or(t.len());
    let (rname, tail) = (&t[..end], t[end..].trim());
    let reg = parse_reg(rname);
    match reg {
        Some(Opd::RW(n)) => {
            if tail.is_empty() {
                return Ok(Opd::AtRW(n));
            }
            if tail == "+" {
                return Ok(Opd::AtRWInc(n));
            }
            if let Some(r) = tail.strip_prefix('+') {
                let r = r.trim();
                if r.eq_ignore_ascii_case("RW7") && n <= 1 {
                    return Ok(Opd::AtRWIdx(n));
                }
                return Ok(Opd::AtRWDisp(n, parse_expr(r)?));
            }
            if tail.starts_with('-') {
                return Ok(Opd::AtRWDisp(n, parse_expr(tail)?));
            }
            Err(format!("bad operand @{t}"))
        }
        Some(Opd::RL(n)) => {
            if tail.is_empty() {
                return Ok(Opd::AtRLDisp(n, Expr::Num(0), false));
            }
            if let Some(r) = tail.strip_prefix('+') {
                return Ok(Opd::AtRLDisp(n, parse_expr(r.trim())?, true));
            }
            if tail.starts_with('-') {
                return Ok(Opd::AtRLDisp(n, parse_expr(tail)?, true));
            }
            Err(format!("bad operand @{t}"))
        }
        _ => {
            if !rname.eq_ignore_ascii_case("PC") {
                // @addr: memory indirect through an address (JMP, CALL)
                let inner = parse_opd(t)?;
                return Ok(Opd::Indirect(Box::new(inner)));
            }
            if rname.eq_ignore_ascii_case("PC") {
                if let Some(r) = tail.strip_prefix('+') {
                    return Ok(Opd::AtPC(parse_expr(r.trim())?));
                }
                if tail.starts_with('-') {
                    return Ok(Opd::AtPC(parse_expr(tail)?));
                }
            }
            Err(format!("bad operand @{t}"))
        }
    }
}

pub fn parse_operand(s: &str) -> Result<Operand, String> {
    let mut t = s.trim();
    let mut bank = None;
    // bank prefix
    if let Some(i) = t.find(':') {
        let p = t[..i].trim().to_ascii_uppercase();
        let b = match p.as_str() {
            "PCB" => Some(Bank::Pcb),
            "DTB" => Some(Bank::Dtb),
            "ADB" => Some(Bank::Adb),
            "SPB" => Some(Bank::Spb),
            _ => None,
        };
        if b.is_some() {
            bank = b;
            t = t[i + 1..].trim();
        }
    }
    let opd = parse_opd(t)?;
    Ok(Operand { bank, opd })
}

fn parse_opd(t: &str) -> Result<Opd, String> {
    if t.is_empty() {
        return Err("missing operand".into());
    }
    if let Some(r) = t.strip_prefix('#') {
        return Ok(Opd::Imm(parse_expr(r)?));
    }
    if let Some(r) = t.strip_prefix('@') {
        return parse_at(r);
    }
    if let Some(r) = parse_reg(t) {
        return Ok(r);
    }
    if t.starts_with('(') && t.ends_with(')') {
        if let Some(m) = parse_reglist(&t[1..t.len() - 1]) {
            return Ok(Opd::RegList(m));
        }
    }
    let parts = split_colons(t);
    let (spec, rest): (Spec, &[&str]) = if parts.len() > 1 {
        match parts[0].trim().to_ascii_uppercase().as_str() {
            "I" => (Spec::I, &parts[1..]),
            "S" => (Spec::S, &parts[1..]),
            "D" => (Spec::D, &parts[1..]),
            _ => (Spec::None, &parts[..]),
        }
    } else {
        (Spec::None, &parts[..])
    };
    match rest.len() {
        1 => Ok(Opd::Mem(spec, parse_expr(rest[0])?, None)),
        2 => Ok(Opd::Mem(spec, parse_expr(rest[0])?, Some(parse_expr(rest[1])?))),
        _ => Err(format!("bad operand {t}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines() {
        let l = parse_line("_f:\tMOVW\tA, @RW3+-2");
        assert_eq!(l.label.as_deref(), Some("_f"));
        assert_eq!(l.op.as_deref(), Some("MOVW"));
        assert_eq!(l.operands, vec!["A", "@RW3+-2"]);
        let l = parse_line("_x .EQU 4");
        assert_eq!(l.label.as_deref(), Some("_x"));
        assert_eq!(l.op.as_deref(), Some(".EQU"));
        let l = parse_line("\tPUSHW (RW0,RW1)");
        assert_eq!(l.operands, vec!["(RW0,RW1)"]);
    }
    #[test]
    fn operands() {
        let o = parse_operand("ADB:@RW0+4").unwrap();
        assert_eq!(o.bank, Some(Bank::Adb));
        assert!(matches!(o.opd, Opd::AtRWDisp(0, _)));
        let o = parse_operand("S:_x:3").unwrap();
        assert!(matches!(o.opd, Opd::Mem(Spec::S, _, Some(_))));
        let o = parse_operand("(RW0,RW1,RW4)").unwrap();
        assert_eq!(o.opd, Opd::RegList(0x13));
    }
}
