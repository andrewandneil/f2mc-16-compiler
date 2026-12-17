//! A loop body entered only from the test's branch, the test's value
//! still in A: the body's first reload of it from the register the test
//! stored it in dropped (NOLOOPA; gold probe u51 ct.c c6, `while (gs.n)
//! gs.n--;` at -O 1).

use crate::codegen::Line;

fn is_br(l: &Line) -> Option<(&str, &str)> {
    if let Line::Br(o, _, t) = l { Some((o.as_str(), t.as_str())) } else { None }
}

/// Drops `MOVW A, RWn` at the head of a label that falls in from nothing
/// (an unconditional jump before it) and is reached only by conditional
/// branches each right after `MOVW RWn, A`, when the next instruction
/// loads A afresh (AH then the same either way).
pub fn drop_head_reload(body: Vec<Line>) -> Vec<Line> {
    if std::env::var("NOLOOPA").is_ok() {
        return body;
    }
    let code = |i: usize| !matches!(body[i], Line::Dbg(_));
    let prev = |i: usize| (0..i).rev().find(|&j| code(j));
    let next = |i: usize| (i + 1..body.len()).find(|&j| code(j));
    let mut drop = vec![];
    for (i, l) in body.iter().enumerate() {
        let Line::Label(name) = l else { continue };
        // nothing falls in
        if !matches!(prev(i).map(|j| &body[j]), Some(Line::Br(o, _, _)) if o == "BRA") {
            continue;
        }
        let Some(h) = next(i) else { continue };
        let Line::Ins(o, a) = &body[h] else { continue };
        if o != "MOVW" || !(a.starts_with("A, RW") || a.starts_with("A, VW")) || a[5..].parse::<u8>().is_err() {
            continue;
        }
        let r = &a[3..];
        // the next a fresh load into A
        let fresh = matches!(next(h).map(|j| &body[j]), Some(Line::Ins(o2, a2)) if matches!(o2.as_str(), "MOV" | "MOVW" | "MOVN" | "MOVX") && a2.starts_with("A, ") && !a2[3..].contains('A'));
        if !fresh {
            continue;
        }
        let froms: Vec<usize> = body.iter().enumerate().filter(|(_, x)| matches!(is_br(x), Some((_, t)) if t == name)).map(|(j, _)| j).collect();
        let ok = !froms.is_empty() && froms.iter().all(|&j| {
            // (a plain Bcc: not CWBNE and the like (lib gets))
            matches!(is_br(&body[j]), Some((o, _)) if o.starts_with('B') && o != "BRA" && !o.starts_with("BB"))
                && matches!(prev(j).map(|k| &body[k]), Some(Line::Ins(o, a)) if o == "MOVW" && a == &format!("{}, A", r))
        });
        if ok {
            drop.push(h);
        }
    }
    body.into_iter().enumerate().filter(|(i, _)| !drop.contains(i)).map(|(_, l)| l).collect()
}

thread_local! {
    /// A kept test value read through the next register (NOCTD0R) in the
    /// function being made: its RW0 stays (the leaf RW0-to-RW4 move off).
    pub static CTD0_HIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The model's data pointers are far (compact, large): set per function.
    pub static FAR_DATA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The kept test values of a step and an else store (NOCSEIFTE): given
    /// registers before a parameter's copy (NOCTTEORD).
    pub static CT_TE: std::cell::RefCell<Vec<*const std::cell::RefCell<crate::ast::Var>>> = const { std::cell::RefCell::new(Vec::new()) };
}
