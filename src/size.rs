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
            if rest.starts_with('_') || rest.starts_with("LI_") || rest.starts_with("LS_") || rest.starts_with("bnksym") {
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
                let v: i64 = args[i + 1..j].parse().unwrap_or(0);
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
            // +offset
            if j < b.len() && b[j] == b'+' {
                let mut k = j + 1;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                if k > j + 1 {
                    j = k;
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

/// Size in bytes, if known.
pub fn size(op: &str, args: &str) -> Option<u32> {
    table().get(&shape(op, args)).copied().or_else(|| {
        // (a bank prefix: one byte before the instruction)
        if args.contains("DTB:@") {
            size(op, &args.replace("DTB:@", "@")).map(|n| n + 1)
        } else {
            None
        }
    })
}
