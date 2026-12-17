//! -O 3: the constant a loop's variable starts at, set past the loop's
//! copied entry test when the loop, not entered, leaves it unread (NOGSINK;
//! gold probes y1a, y1d): `for (n = 0; gi; n++)` tests gi first; with n
//! returned after the loop the set stays ahead of the test. codegen marks
//! the place past the test; the flow of the finished body decides.

use crate::codegen::Line;
use std::collections::HashMap;

const MARK: &str = "\u{0}gsink ";

/// The mark for word register n.
pub fn mark(n: u32) -> Line {
    Line::Dbg(format!("{}{}", MARK, n))
}

/// Whether the operand text names virtual word n, alone or in its pair.
fn names(a: &str, n: u32) -> bool {
    let (w, l) = (format!("VW{}", n), format!("VL{}", n & !1));
    [w, l].iter().any(|t| a.match_indices(t.as_str()).any(|(i, _)| !a[i + t.len()..].starts_with(|c: char| c.is_ascii_digit())))
}

fn code(b: &[Line], to: usize) -> Option<usize> {
    b[..to].iter().rposition(|l| !matches!(l, Line::Dbg(_)))
}

/// The set of VWn to a constant nearest before `to`: its first and last line.
fn const_set(b: &[Line], to: usize, n: u32) -> Option<(usize, usize)> {
    let i = b[..to].iter().rposition(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if names(a, n)))?;
    let Line::Ins(o, a) = &b[i] else { return None };
    let src = a.strip_prefix(&format!("VW{}, ", n)).filter(|_| o == "MOVW")?;
    if src.starts_with('#') {
        return Some((i, i));
    }
    if src != "A" {
        return None;
    }
    let j = code(b, i)?;
    matches!(&b[j], Line::Ins(o, a) if matches!(o.as_str(), "MOVN" | "MOV" | "MOVW" | "MOVX") && a.starts_with("A, #")).then_some((j, i))
}

/// Nothing after the set reads what it left in A or AH.
fn a_free(b: &[Line]) -> bool {
    let mut loads = 0;
    for l in b {
        match l {
            Line::Dbg(_) => {}
            Line::Ins(o, a) if o.starts_with("MOV") && a.starts_with("A, ") && a != "A, @A" => loads += 1,
            Line::Ins(o, _) if o.starts_with("CALL") => return true,
            Line::Br(o, ..) if o == "BBS" || o == "BBC" => return true,
            // (a test of the one value loaded: AH not looked at)
            Line::Br(..) | Line::Label(_) => return loads >= 1,
            Line::Ins(o, a) if a == "A" && matches!(o.as_str(), "CMPW" | "CMP" | "ADDW" | "ADD" | "SUBW" | "SUB" | "ANDW" | "AND" | "ORW" | "OR" | "XORW" | "XOR" | "MULUW" | "MULU") => return loads >= 2,
            _ => {}
        }
        if loads >= 2 {
            return true;
        }
    }
    loads >= 1
}

/// Whether VWn is read from `from` on before it is set.
fn live(b: &[Line], labels: &HashMap<&str, usize>, from: usize, n: u32) -> bool {
    let mut seen = vec![false; b.len()];
    let mut todo = vec![from];
    while let Some(i) = todo.pop() {
        if i >= b.len() || std::mem::replace(&mut seen[i], true) {
            continue;
        }
        match &b[i] {
            Line::Ins(o, a) => {
                if names(a, n) {
                    let d = format!("VW{}, ", n);
                    if o.starts_with("MOV") && a.starts_with(&d) && !names(&a[d.len()..], n) {
                        continue;
                    }
                    return true;
                }
                if o.starts_with("RET") {
                    continue;
                }
                // (a switch's jump: anywhere)
                if o.starts_with("JMP") {
                    return true;
                }
            }
            Line::Br(o, a, t) => {
                if names(a, n) {
                    return true;
                }
                match labels.get(t.as_str()) {
                    Some(&k) => todo.push(k),
                    None => return true,
                }
                if matches!(o.as_str(), "BRA" | "JMP" | "JMPP") {
                    continue;
                }
            }
            _ => {}
        }
        todo.push(i + 1);
    }
    false
}

/// Moves the marked sets and takes the marks out.
pub fn run(b: &mut Vec<Line>) {
    let mut from = 0;
    while let Some(m) = (from..b.len()).find(|&i| matches!(&b[i], Line::Dbg(d) if d.starts_with(MARK))) {
        let Line::Dbg(d) = b.remove(m) else { unreachable!() };
        from = m;
        let Ok(n) = d[MARK.len()..].parse::<u32>() else { continue };
        let Some((s, e)) = const_set(b, m, n) else { continue };
        if !a_free(&b[e + 1..m]) {
            continue;
        }
        // (not past a test of more than one line: one between its operands
        // (gold probe y1e a1, a4))
        let first = (e + 1..m).find(|&i| !matches!(b[i], Line::Dbg(_))).unwrap_or(m);
        let last = code(b, m).unwrap_or(first);
        if (first..last).any(|i| crate::opt::is_line(&b[i])) {
            continue;
        }
        let labels: HashMap<&str, usize> = b.iter().enumerate().filter_map(|(i, l)| if let Line::Label(t) = l { Some((t.as_str(), i)) } else { None }).collect();
        // (a label inside reached only from inside; every way out leaves the
        // value unread)
        let inside = |k: usize| k > e && k < m;
        let ok = b.iter().enumerate().all(|(i, l)| match l {
            Line::Br(_, _, t) => match labels.get(t.as_str()) {
                Some(&k) if inside(i) => inside(k) || !live(b, &labels, k, n),
                Some(&k) => !inside(k),
                None => !inside(i),
            },
            Line::Ins(o, _) if inside(i) => !o.starts_with("RET") && !o.starts_with("JMP"),
            _ => true,
        });
        if !ok {
            continue;
        }
        let mut set = vec![b.remove(e)];
        if s != e {
            set.insert(0, b.remove(s));
        }
        let at = m - set.len();
        b.splice(at..at, set);
    }
}
