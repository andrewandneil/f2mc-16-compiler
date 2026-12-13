//! Expressions: tokenising, parsing and evaluation.
//!
//! The syntax follows the assembler manual (chapter 7): C-like operators,
//! integer constants with B'/Q'/D'/H' prefixes, 0x/0b/0 prefixes or
//! B/Q/D/H suffixes, character constants, `$` and the name operators
//! SIZEOF, BNKSYM, BNKSEC, PAGE, BITADR and BITPOS.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(i64),
    Sym(String),
    /// `$`, the location counter
    Loc,
    Un(UnOp, Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    /// name operators take a name, not an expression
    Name(NameOp, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Plus,
    Not,
    LNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameOp {
    Sizeof,
    Bnksym,
    Bnksec,
    Page,
    Bitadr,
    Bitpos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Mul,
    Div,
    Mod,
    Add,
    Sub,
    Shl,
    Shr,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Xor,
    Or,
    LAnd,
    LOr,
    /// `a:b`, the byte holding bit b counted from byte a: (a*8 + b) >> 3
    Colon,
}

impl BinOp {
    pub fn apply(self, a: i64, b: i64) -> Option<i64> {
        use BinOp::*;
        Some(match self {
            Mul => a.wrapping_mul(b),
            Div => {
                if b == 0 {
                    return None;
                }
                a.wrapping_div(b)
            }
            Mod => {
                if b == 0 {
                    return None;
                }
                a.wrapping_rem(b)
            }
            Add => a.wrapping_add(b),
            Sub => a.wrapping_sub(b),
            Shl => ((a as u32).wrapping_shl(b as u32)) as i32 as i64,
            Shr => ((a as u32).wrapping_shr(b as u32)) as i64,
            Lt => (a < b) as i64,
            Le => (a <= b) as i64,
            Gt => (a > b) as i64,
            Ge => (a >= b) as i64,
            Eq => (a == b) as i64,
            Ne => (a != b) as i64,
            And => a & b,
            Xor => a ^ b,
            Or => a | b,
            LAnd => (a != 0 && b != 0) as i64,
            LOr => (a != 0 || b != 0) as i64,
            Colon => (a.wrapping_mul(8).wrapping_add(b)) >> 3,
        })
    }
    pub fn name(self) -> &'static str {
        use BinOp::*;
        match self {
            Mul => "*",
            Div => "/",
            Mod => "%",
            Add => "+",
            Sub => "-",
            Shl => "<<",
            Shr => ">>",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            Eq => "==",
            Ne => "!=",
            And => "&",
            Xor => "^",
            Or => "|",
            LAnd => "&&",
            LOr => "||",
            Colon => ":",
        }
    }
    pub fn from_name(s: &str) -> Option<BinOp> {
        use BinOp::*;
        Some(match s {
            "*" => Mul,
            "/" => Div,
            "%" => Mod,
            "+" => Add,
            "-" => Sub,
            "<<" => Shl,
            ">>" => Shr,
            "<" => Lt,
            "<=" => Le,
            ">" => Gt,
            ">=" => Ge,
            "==" => Eq,
            "!=" => Ne,
            "&" => And,
            "^" => Xor,
            "|" => Or,
            "&&" => LAnd,
            "||" => LOr,
            ":" => Colon,
            _ => return None,
        })
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Sym(s) => write!(f, "{s}"),
            Expr::Loc => write!(f, "$"),
            Expr::Un(op, e) => {
                let o = match op {
                    UnOp::Neg => "-",
                    UnOp::Plus => "+",
                    UnOp::Not => "~",
                    UnOp::LNot => "!",
                };
                write!(f, "{o}({e})")
            }
            Expr::Bin(op, a, b) => write!(f, "({a}{}{b})", op.name()),
            Expr::Name(op, n) => write!(f, "{:?} {n}", op),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(i64),
    Ident(String),
    Op(&'static str),
    LParen,
    RParen,
    Dollar,
}

pub fn parse_number(s: &str) -> Option<i64> {
    let t = s.trim_end_matches(['u', 'U', 'l', 'L']);
    let t = if t.is_empty() { s } else { t };
    let lower = t.to_ascii_lowercase();
    let (digits, radix) = if let Some(r) = lower.strip_prefix("0x") {
        (r.to_string(), 16)
    } else if let Some(r) = lower.strip_prefix("0b") {
        (r.to_string(), 2)
    } else if lower.len() > 1 && lower.starts_with(|c: char| c.is_ascii_digit()) {
        let last = lower.chars().last().unwrap();
        let body = &lower[..lower.len() - 1];
        match last {
            'h' => (body.to_string(), 16),
            'b' if body.chars().all(|c| c == '0' || c == '1') => (body.to_string(), 2),
            'q' | 'o' => (body.to_string(), 8),
            'd' => (body.to_string(), 10),
            _ => {
                if lower.starts_with('0') {
                    (lower[1..].to_string(), 8)
                } else {
                    (lower.clone(), 10)
                }
            }
        }
    } else {
        (lower.clone(), 10)
    };
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(&digits, radix).ok().map(|v| v as i64)
}

/// Decodes one character of a string or character constant at `s[i..]`.
/// Returns the byte and the next index.
pub fn char_escape(s: &[u8], i: usize) -> Option<(u8, usize)> {
    let c = *s.get(i)?;
    if c != b'\\' {
        return Some((c, i + 1));
    }
    let d = *s.get(i + 1)?;
    let simple = match d {
        b'n' => Some(10),
        b't' => Some(9),
        b'v' => Some(11),
        b'b' => Some(8),
        b'r' => Some(13),
        b'f' => Some(12),
        b'a' => Some(7),
        b'\\' => Some(b'\\'),
        b'\'' => Some(b'\''),
        b'"' => Some(b'"'),
        b'?' => Some(b'?'),
        _ => None,
    };
    if let Some(v) = simple {
        return Some((v, i + 2));
    }
    if (b'0'..=b'7').contains(&d) {
        let mut v: u32 = 0;
        let mut j = i + 1;
        while j < s.len() && j < i + 4 && (b'0'..=b'7').contains(&s[j]) {
            v = v * 8 + (s[j] - b'0') as u32;
            j += 1;
        }
        return Some((v as u8, j));
    }
    if d == b'x' {
        let mut v: u32 = 0;
        let mut j = i + 2;
        while j < s.len() && j < i + 4 && (s[j] as char).is_ascii_hexdigit() {
            v = v * 16 + (s[j] as char).to_digit(16).unwrap();
            j += 1;
        }
        return Some((v as u8, j));
    }
    Some((d, i + 2))
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b'\t' {
            i += 1;
            continue;
        }
        // prefixed constants: H'1F, B'101, Q'17, D'10, F'..
        if i + 1 < b.len()
            && b[i + 1] == b'\''
            && matches!(c.to_ascii_uppercase(), b'H' | b'B' | b'Q' | b'D' | b'O')
            && (i == 0 || !(b[i - 1] as char).is_ascii_alphanumeric() && b[i - 1] != b'_')
        {
            let radix = match c.to_ascii_uppercase() {
                b'H' => 16,
                b'B' => 2,
                b'Q' | b'O' => 8,
                _ => 10,
            };
            let mut j = i + 2;
            while j < b.len() && (b[j] as char).is_ascii_alphanumeric() {
                j += 1;
            }
            let digits = &s[i + 2..j];
            let digits = digits.trim_end_matches(['u', 'U', 'l', 'L']);
            let v = u64::from_str_radix(digits, radix)
                .map_err(|_| format!("bad constant {}", &s[i..j]))?;
            out.push(Tok::Num(v as i64));
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < b.len() && ((b[j] as char).is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let v = parse_number(&s[i..j]).ok_or_else(|| format!("bad constant {}", &s[i..j]))?;
            out.push(Tok::Num(v));
            i = j;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let mut j = i;
            while j < b.len() && ((b[j] as char).is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            out.push(Tok::Ident(s[i..j].to_string()));
            i = j;
            continue;
        }
        if c == b'\'' {
            let mut j = i + 1;
            let mut v: i64 = 0;
            while j < b.len() && b[j] != b'\'' {
                let (ch, nj) = char_escape(b, j).ok_or("bad character constant")?;
                v = (v << 8) | ch as i64;
                j = nj;
            }
            if j >= b.len() {
                return Err("unterminated character constant".into());
            }
            out.push(Tok::Num(v));
            i = j + 1;
            continue;
        }
        if c == b'$' {
            out.push(Tok::Dollar);
            i += 1;
            continue;
        }
        if c == b'(' {
            out.push(Tok::LParen);
            i += 1;
            continue;
        }
        if c == b')' {
            out.push(Tok::RParen);
            i += 1;
            continue;
        }
        let two = if i + 1 < b.len() { &s[i..i + 2] } else { "" };
        let op2 = ["<<", ">>", "<=", ">=", "==", "!=", "&&", "||"]
            .iter()
            .find(|&&o| o == two);
        if let Some(o) = op2 {
            out.push(Tok::Op(o));
            i += 2;
            continue;
        }
        let op1 = ["+", "-", "*", "/", "%", "<", ">", "&", "|", "^", "~", "!", ":"]
            .iter()
            .find(|&&o| o.as_bytes()[0] == c);
        if let Some(o) = op1 {
            out.push(Tok::Op(o));
            i += 1;
            continue;
        }
        return Err(format!("unexpected character '{}'", c as char));
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

const LEVELS: &[&[&str]] = &[
    &["||"],
    &["&&"],
    &["|"],
    &["^"],
    &["&"],
    &["==", "!="],
    &["<", "<=", ">", ">="],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
    // binds tighter than any other binary operator (probe p5 colon)
    &[":"],
];

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn bin(&mut self, lvl: usize) -> Result<Expr, String> {
        if lvl == LEVELS.len() {
            return self.unary();
        }
        let mut l = self.bin(lvl + 1)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(o)) if LEVELS[lvl].contains(o) => *o,
                _ => break,
            };
            self.i += 1;
            let r = self.bin(lvl + 1)?;
            l = Expr::Bin(BinOp::from_name(op).unwrap(), Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Tok::Op("-")) => {
                self.i += 1;
                Ok(Expr::Un(UnOp::Neg, Box::new(self.unary()?)))
            }
            Some(Tok::Op("+")) => {
                self.i += 1;
                Ok(Expr::Un(UnOp::Plus, Box::new(self.unary()?)))
            }
            Some(Tok::Op("~")) => {
                self.i += 1;
                Ok(Expr::Un(UnOp::Not, Box::new(self.unary()?)))
            }
            Some(Tok::Op("!")) => {
                self.i += 1;
                Ok(Expr::Un(UnOp::LNot, Box::new(self.unary()?)))
            }
            Some(Tok::Ident(id)) => {
                let nop = match id.to_ascii_uppercase().as_str() {
                    "SIZEOF" => Some(NameOp::Sizeof),
                    "BNKSYM" => Some(NameOp::Bnksym),
                    "BNKSEC" => Some(NameOp::Bnksec),
                    "PAGE" => Some(NameOp::Page),
                    "BITADR" => Some(NameOp::Bitadr),
                    "BITPOS" => Some(NameOp::Bitpos),
                    _ => None,
                };
                if let Some(op) = nop {
                    self.i += 1;
                    let paren = matches!(self.peek(), Some(Tok::LParen));
                    if paren {
                        self.i += 1;
                    }
                    let name = match self.peek().cloned() {
                        Some(Tok::Ident(n)) => n,
                        _ => return Err(format!("{id}: name expected")),
                    };
                    self.i += 1;
                    if paren {
                        if self.peek() != Some(&Tok::RParen) {
                            return Err("')' expected".into());
                        }
                        self.i += 1;
                    }
                    return Ok(Expr::Name(op, name));
                }
                self.primary()
            }
            _ => self.primary(),
        }
    }
    fn primary(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Ident(s)) => {
                self.i += 1;
                Ok(Expr::Sym(s))
            }
            Some(Tok::Dollar) => {
                self.i += 1;
                Ok(Expr::Loc)
            }
            Some(Tok::LParen) => {
                self.i += 1;
                let e = self.bin(0)?;
                if self.peek() != Some(&Tok::RParen) {
                    return Err("')' expected".into());
                }
                self.i += 1;
                Ok(e)
            }
            other => Err(format!("term expected, found {:?}", other)),
        }
    }
}

pub fn parse_expr(s: &str) -> Result<Expr, String> {
    let t = tokenize(s)?;
    if t.is_empty() {
        return Err("empty expression".into());
    }
    let mut p = P { t, i: 0 };
    let e = p.bin(0)?;
    if p.i != p.t.len() {
        return Err(format!("unexpected {:?} in expression", p.t[p.i]));
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers() {
        assert_eq!(parse_number("0x1F"), Some(31));
        assert_eq!(parse_number("1FH"), Some(31));
        assert_eq!(parse_number("017"), Some(15));
        assert_eq!(parse_number("101B"), Some(5));
        assert_eq!(parse_number("10"), Some(10));
        assert_eq!(parse_expr("H'FFFC00").unwrap(), Expr::Num(0xFFFC00));
        assert_eq!(parse_expr("'AB'").unwrap(), Expr::Num(0x4142));
    }
    #[test]
    fn precedence() {
        let e = parse_expr("1+2*3").unwrap();
        assert_eq!(format!("{e}"), "(1+(2*3))");
        let e = parse_expr("bnksym _x").unwrap();
        assert_eq!(e, Expr::Name(NameOp::Bnksym, "_x".into()));
    }
}
