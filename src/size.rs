//! Instruction sizes, for choosing short or long branches the way the
//! original does. The table (sizes.tsv) was measured from FASM907S
//! listings of the original's output; `shape` classifies operands the
//! same way tools/size_shapes.py does.

use std::collections::HashMap;
use std::sync::OnceLock;

fn table() -> &'static HashMap<String, u32> {
    static T: OnceLock<HashMap<String, u32>> = OnceLock::new();
    T.get_or_init(|| {
        include_str!("sizes.tsv")
            .lines()
            .filter_map(|l| {
                let (k, v) = l.rsplit_once('\t')?;
                Some((k.to_string(), v.parse().ok()?))
            })
            .collect()
    })
}

fn cls(v: i64) -> &'static str {
    if (0..=15).contains(&v) {
        "n4"
    } else if (-128..=255).contains(&v) {
        "n8"
    } else if (-32768..=65535).contains(&v) {
        "n16"
    } else {
        "n32"
    }
}

fn dcls(v: i64) -> &'static str {
    if (-128..=127).contains(&v) { "d8" } else { "d16" }
}

/// Operand classification matching tools/size_shapes.py.
pub fn shape(op: &str, args: &str) -> String {
    let b = args.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        // immediates
        if c == '#' {
            let rest = &args[i + 1..];
            if rest.starts_with('_') || rest.starts_with("LI_") || rest.starts_with("LS_") || rest.starts_with("L_") || rest.starts_with("bnksym") {
                out.push_str("#SYM");
                i += 1;
                while i < b.len() && (b[i] as char != ',') {
                    i += 1;
                }
                continue;
            }
            let mut j = i + 1;
            if j < b.len() && b[j] == b'-' {
                j += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let v: i64 = args[i + 1..j].parse().unwrap_or(0);
            out.push('#');
            out.push_str(cls(v));
            i = j;
            continue;
        }
        // @RWn+disp / @RLn+disp
        if args[i..].starts_with("@RW") || args[i..].starts_with("@RL") {
            let n = &args[i..i + 4];
            out.push_str(n);
            i += 4;
            if i < b.len() && b[i] == b'+' {
                let mut j = i + 1;
                if j < b.len() && b[j] == b'-' {
                    j += 1;
                }
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                let mut v: i64 = args[i + 1..j].parse().unwrap_or(0);
                // (a double's high long: +d+4, the sum)
                while j + 1 < b.len() && b[j] == b'+' && (b[j + 1].is_ascii_digit() || b[j + 1] == b'-') {
                    let mut k = j + 1;
                    if b[k] == b'-' {
                        k += 1;
                    }
                    while k < b.len() && b[k].is_ascii_digit() {
                        k += 1;
                    }
                    v += args[j + 1..k].parse::<i64>().unwrap_or(0);
                    j = k;
                }
                out.push('+');
                out.push_str(dcls(v));
                i = j;
            }
            continue;
        }
        // labels and symbols
        let starts_word = i == 0 || !((b[i - 1] as char).is_ascii_alphanumeric() || b[i - 1] == b'_');
        if starts_word && (args[i..].starts_with("L_") || args[i..].starts_with("LI_") || args[i..].starts_with("LS_") || c == '_') {
            let is_lbl = args[i..].starts_with("L_");
            let mut j = i;
            while j < b.len() && ((b[j] as char).is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            // +offset (more than one: a double's high long)
            while j < b.len() && b[j] == b'+' {
                let mut k = j + 1;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                if k > j + 1 {
                    j = k;
                } else {
                    break;
                }
            }
            out.push_str(if is_lbl { "LBL" } else { "SYM" });
            i = j;
            // bit number
            if i + 1 < b.len() && b[i] == b':' && b[i + 1].is_ascii_digit() {
                out.push_str(":B");
                i += 2;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    format!("{} {}", op, out)
}

/// A shape not measured: a sibling's size (another register of the same
/// kind, a wider immediate class, a symbol's displacement).
fn sibling(sh: &str) -> Option<u32> {
    let t = table();
    if let Some(&n) = t.get(sh) {
        return Some(n);
    }
    if std::env::var("NOSIZESIB").is_ok() {
        return None;
    }
    if sh.contains("+d8SYM") {
        if let Some(n) = sibling(&sh.replace("+d8SYM", "+SYM")) {
            return Some(n);
        }
        // (a symbol's displacement is 16 bits: the +d16 form, or the +d8
        // one a byte longer, a two-byte short form's general form four
        // (NOSZSYMD16; measured: MOVEA A, @RW0+_tb four bytes, taken for
        // two))
        if std::env::var("NOSZSYMD16").is_err() {
            if let Some(n) = sibling(&sh.replace("+d8SYM", "+d16")) {
                return Some(n);
            }
            if let Some(n) = sibling(&sh.replace("+d8SYM", "+d8")) {
                return Some(if n == 2 { 4 } else { n + 1 });
            }
        }
    }
    // (a library routine: as a symbol)
    if let Some(r) = sh.strip_prefix("CALLP ") {
        if r.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && !r.is_empty() {
            return t.get("CALLP SYM").copied();
        }
    }
    // (registers renumbered: RWn / RLn)
    let b = sh.as_bytes();
    for i in 0..b.len().saturating_sub(2) {
        if b[i] == b'R' && (b[i + 1] == b'W' || b[i + 1] == b'L') && b[i + 2].is_ascii_digit() {
            let max = if b[i + 1] == b'W' { b'7' } else { b'3' };
            for d in [b'0', b'1', b'4', b'2', b'3', b'5', b'6', b'7'] {
                if d > max || d == b[i + 2] {
                    continue;
                }
                let mut v = b.to_vec();
                v[i + 2] = d;
                let alt = String::from_utf8(v).unwrap();
                if let Some(&n) = t.get(&alt) {
                    return Some(n);
                }
                // (and a second register renumbered)
                let ab = alt.as_bytes();
                for j in i + 3..ab.len().saturating_sub(2) {
                    if ab[j] == b'R' && (ab[j + 1] == b'W' || ab[j + 1] == b'L') && ab[j + 2].is_ascii_digit() {
                        let max2 = if ab[j + 1] == b'W' { b'7' } else { b'3' };
                        for d2 in [b'0', b'1', b'4', b'2', b'3', b'5', b'6', b'7'] {
                            if d2 > max2 {
                                continue;
                            }
                            let mut w = ab.to_vec();
                            w[j + 2] = d2;
                            if let Some(&n) = t.get(&String::from_utf8(w).unwrap()) {
                                return Some(n);
                            }
                        }
                        break;
                    }
                }
            }
            break;
        }
    }
    // (a second register alone renumbered)
    let first = (0..b.len().saturating_sub(2)).find(|&i| b[i] == b'R' && (b[i + 1] == b'W' || b[i + 1] == b'L') && b[i + 2].is_ascii_digit());
    if let Some(f) = first {
        for j in f + 3..b.len().saturating_sub(2) {
            if b[j] == b'R' && (b[j + 1] == b'W' || b[j + 1] == b'L') && b[j + 2].is_ascii_digit() {
                let max = if b[j + 1] == b'W' { b'7' } else { b'3' };
                for d in [b'0', b'1', b'4', b'2', b'3', b'5', b'6', b'7'] {
                    if d > max {
                        continue;
                    }
                    let mut v = b.to_vec();
                    v[j + 2] = d;
                    if let Some(&n) = t.get(&String::from_utf8(v).unwrap()) {
                        return Some(n);
                    }
                }
                break;
            }
        }
    }
    // (a small immediate: as a byte's, then a word's)
    if sh.contains("#n4") && !sh.starts_with("MOVN") {
        if let Some(n) = sibling(&sh.replacen("#n4", "#n8", 1)) {
            return Some(n);
        }
        if let Some(n) = sibling(&sh.replacen("#n4", "#n16", 1)) {
            return Some(n);
        }
    }
    if sh.contains("#n8") {
        if let Some(n) = sibling(&sh.replacen("#n8", "#n16", 1)) {
            return Some(n);
        }
    }
    // (a 16-bit displacement not measured: the 8-bit form's, one byte
    // more; a two-byte short form (MOVW A, @RWn+d8) has none, its general
    // form four bytes (a frame deeper than 128 bytes; NOSIZED16))
    if sh.contains("+d16") && std::env::var("NOSIZED16").is_err() {
        if let Some(n) = sibling(&sh.replacen("+d16", "+d8", 1)) {
            return Some(if n == 2 { 4 } else { n + 1 });
        }
    }
    None
}

/// Size in bytes, if known.
pub fn size(op: &str, args: &str) -> Option<u32> {
    sibling(&shape(op, args)).or_else(|| {
        // (a bank prefix: one byte before the instruction)
        // (@RW4-7 with no displacement as +0, as the assembler encodes them
        // (NODTBRW47; `MOV DTB:@RW6, A` taken for three bytes, a short
        // branch over it out of range, arrgen a7631 medium -O 1))
        let rw47 = |a: &str| -> Option<u32> {
            let b = a.as_bytes();
            let k = (0..b.len().saturating_sub(3)).find(|&k| &a[k..k + 3] == "@RW" && (b'4'..=b'7').contains(&b[k + 3]) && b.get(k + 4).map_or(true, |c| *c != b'+'))?;
            size(op, &format!("{}+0{}", &a[..k + 4], &a[k + 4..]))
        };
        let plain_or_47 = |a: &str| -> Option<u32> {
            if std::env::var("NODTBRW47").is_err() { if let Some(n) = rw47(a) { return Some(n); } }
            size(op, a)
        };
        if args.contains("DTB:@") {
            plain_or_47(&args.replace("DTB:@", "@")).map(|n| n + 1)
        } else if args.contains("ADB:@") && std::env::var("NOADBSZ").is_err() {
            // (and ADB: _doscan/fgetc far x++ branches out of range)
            plain_or_47(&args.replace("ADB:@", "@")).map(|n| n + 1)
        } else if let Some(p) = ["SPB:@", "PCB:@"].into_iter().find(|p| args.contains(p)).filter(|_| std::env::var("NOSPBSZ").is_err()) {
            // (and SPB:, PCB: (far data stores through RW4 at -O 1 and up
            // sized 2, a short branch out of range: mrc-rtl
            // far-bra-range-O1); @RW4-7 with no displacement as +0, as
            // the assembler encodes them)
            let a = args.replace(p, "@");
            size(op, &a).or_else(|| {
                let b = a.as_bytes();
                let k = (0..b.len().saturating_sub(3)).find(|&k| &a[k..k + 3] == "@RW" && (b'4'..=b'7').contains(&b[k + 3]) && b.get(k + 4).map_or(true, |c| *c != b'+'))?;
                size(op, &format!("{}+0{}", &a[..k + 4], &a[k + 4..]))
            }).map(|n| n + 1)
        } else if let Some(p) = ["ADB:_", "DTB:_", "SPB:_", "PCB:_"].into_iter().find(|p| args.contains(p)).filter(|_| std::env::var("NOBNKDSZ").is_err()) {
            // (a bank prefix before a symbol's address: one byte more than
            // the plain form (NOBNKDSZ; `ADD A, ADB:_g` taken for two))
            size(op, &args.replacen(&p[..4], "", 1)).map(|n| n + 1)
        } else {
            None
        }
    }).or_else(|| {
        // (A and a memory operand: one form for the whole family, some of it
        // not measured (NOSZFAM; memgen m12, m16: `ORW A, _g` taken for two
        // bytes, a short branch over it out of range))
        let rep: &[&str] = match op {
            "ADDW" | "SUBW" | "ANDW" | "ORW" | "XORW" | "CMPW" => &["CMPW", "ADDW", "SUBW", "ANDW", "ORW"],
            "ADDL" | "SUBL" | "ANDL" | "ORL" | "XORL" | "CMPL" => &["CMPL", "ADDL", "SUBL", "ANDL", "ORL"],
            _ => return None,
        };
        if std::env::var("NOSZFAM").is_ok() || !args.starts_with("A, ") || args.starts_with("A, #") { return None; }
        rep.iter().filter(|r| **r != op).find_map(|r| sibling(&shape(r, args)).or_else(|| ["DTB:@", "ADB:@", "SPB:@", "PCB:@"].iter().find(|b| args.contains(**b)).and_then(|b| sibling(&shape(r, &args.replace(*b, "@"))).map(|n| n + 1))))
    }).or_else(|| {
        // (so too an operation to memory or a register from A, `ADD
        // @RW3+-7, A`, not measured: the family's form (NOSZFAMST; taken
        // for two bytes, a short branch over it out of range at -O 0;
        // volgen seed 9142))
        let rep: &[&str] = match op {
            "ADD" | "SUB" | "AND" | "OR" | "XOR" => &["SUB", "ADD", "AND", "OR", "XOR"],
            "ADDW" | "SUBW" | "ANDW" | "ORW" | "XORW" => &["SUBW", "ADDW", "ANDW", "ORW", "XORW"],
            _ => return None,
        };
        if std::env::var("NOSZFAMST").is_ok() || !args.ends_with(", A") || args.starts_with("A, ") { return None; }
        rep.iter().filter(|r| **r != op).find_map(|r| sibling(&shape(r, args)))
    }).or_else(|| {
        // (a one-operand operation on memory, `NOT ADB:LI_1`, not measured:
        // NEG's form, the same encoding (NOSZUN; taken for two bytes, a
        // short branch over it out of range: pa43 rt ag43_rt.c, LARGE and
        // COMPACT -O 0 to -O 4))
        let r = match op { "NOT" => "NEG", "NOTW" => "NEGW", "NEG" => "NOT", "NEGW" => "NOTW", _ => return None };
        if std::env::var("NOSZUN").is_ok() { return None; }
        let sh = shape(r, args);
        sibling(&sh).or_else(|| ["ADB:", "DTB:", "SPB:", "PCB:"].iter().find(|b| args.contains(**b)).and_then(|b| sibling(&shape(r, &args.replacen(*b, "", 1))).map(|n| n + 1)))
    })
}
