//! The debug lines of an `if` or `switch` that does nothing (NOEMPTYHEAD;
//! gold u84 ve.c w1-wb, vm.c m1-m6, vw.c n1-n2, vk.c k1-k5, corpus
//! tuner.c tuner_pi_search_check, ext nsc_api.c NSCExecute).
//!
//! From -O 1, with -g, the original takes out the debug lines given since
//! the last instruction, through the empty `if`'s own line (a `switch`:
//! up to it, the lines of its breaks kept): the symbols of locals declared
//! there and the lines of initializers that left no code too. At the
//! function's start, or just after a branch, they are dropped; after an
//! instruction, they are moved to the end of the block, before the next
//! label or after the next branch, or before the function's closing line;
//! just after a label they stay.

use crate::codegen::Line;

const MARK: &str = "\u{0}ehmv";
thread_local! {
    static START: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// After these lines (index and text): a store gone later in the
    /// original than the empty statement, an instruction still when that
    /// went (gold u84 vk.c k1, k4 at -O 4). Kept aside: a mark among the
    /// lines would change the code.
    static BARS: std::cell::RefCell<Vec<(usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn bar_after(out: &[Line], q: usize) -> bool {
    let Line::Dbg(d) = &out[q] else { return false };
    BARS.with(|b| b.borrow().iter().any(|(i, t)| *i == q && t == d))
}

pub fn on(level: u32, dbg: bool, inf: bool) -> bool {
    level >= 1 && dbg && !inf && std::env::var("NOEMPTYHEAD").is_err()
}

/// A function's body starts at `at` in the output.
pub fn start(at: usize) {
    START.with(|s| s.set(at));
    BARS.with(|b| b.borrow_mut().clear());
}

/// A switch of empty arms, gone but for its first break's line
/// (opt::empty_switch).
pub fn empty_switch(s: &crate::ast::Stmt) -> bool {
    use crate::ast::Stmt;
    matches!(s, Stmt::Block(w, ..) if matches!(w.first(), Some(Stmt::Label(n, _)) if n.starts_with("\u{0}swskip")))
}

/// No code in these lines.
pub fn no_code(out: &[Line]) -> bool {
    out.iter().all(|l| matches!(l, Line::Dbg(_)))
}

/// An empty statement given from `at`: the debug lines since the last
/// instruction, up to `to`, dropped or set aside for the block's end.
pub fn after_empty(out: &mut Vec<Line>, at: usize, to: usize) {
    let s0 = START.with(|s| s.get());
    // (a label nothing jumps to yet, as an arm's own: passed over)
    let used = |out: &[Line], l: &str| {
        out[s0..].iter().any(|x| match x {
            Line::Br(_, _, t) => t == l,
            Line::Ins(_, a) | Line::Raw(a) => a.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == l),
            _ => false,
        })
    };
    let mut p = at;
    while p > s0 && (matches!(&out[p - 1], Line::Dbg(_)) && !bar_after(out, p - 1) || matches!(&out[p - 1], Line::Label(l) if !used(out, l))) {
        p -= 1;
    }
    // (after a label jumped to: left as they are (gold ext lifegrd.c
    // proceedNMTerror))
    if p > s0 && matches!(out[p - 1], Line::Label(_)) {
        return;
    }
    let mv = p > s0 && (matches!(out[p - 1], Line::Ins(..) | Line::Raw(_)) || bar_after(out, p - 1));
    let rest: Vec<Line> = out.drain(p..).collect();
    let mut moved = String::from(MARK);
    for (i, l) in rest.into_iter().enumerate() {
        match &l {
            Line::Dbg(d) if d.starts_with("._") && p + i < to => {
                if mv {
                    moved.push('\u{1}');
                    moved.push_str(d);
                }
            }
            _ => out.push(l),
        }
    }
    if moved.len() > MARK.len() {
        out.insert(p, Line::Dbg(moved));
    }
}

/// A statement that left no code: a store to a local the original drops
/// late (not one local_const handled).
pub fn late_store(s: &crate::ast::Stmt) -> bool {
    use crate::ast::{ExprKind, Stmt};
    let local = |w: &crate::ast::VarRef| {
        let b = w.borrow();
        !b.global && b.storage != crate::ast::Storage::Static && b.storage != crate::ast::Storage::Extern
    };
    std::env::var("NOEHBAR").is_err()
        && match s {
            Stmt::Expr(e) => matches!(&e.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(w) if local(w) && !crate::opt::lc_done(w)))
                // (one reduced to its constant value, not by local_const)
                || matches!(e.kind, ExprKind::Const(_)) && !crate::opt::lc_line(e.line),
            Stmt::Decl(w, _) => w.borrow().init.is_some() && local(w) && !crate::opt::lc_done(w),
            _ => false,
        }
}

/// Such a store given: a barrier after the last line.
pub fn bar(out: &[Line]) {
    if let Some(Line::Dbg(d)) = out.last() {
        BARS.with(|b| b.borrow_mut().push((out.len() - 1, d.clone())));
    }
}

/// The lines set aside: put at the block's end, before the next label or
/// after the next branch, or at the body's end.
pub fn place(body: &mut Vec<Line>) {
    let mut i = 0;
    while i < body.len() {
        let Line::Dbg(d) = &body[i] else {
            i += 1;
            continue;
        };
        let Some(rest) = d.strip_prefix(MARK) else {
            i += 1;
            continue;
        };
        let lines: Vec<Line> = rest.split('\u{1}').filter(|x| !x.is_empty()).map(|x| Line::Dbg(x.to_string())).collect();
        body.remove(i);
        // (the block's end: before a label, or after a branch (gold u84
        // vk.c k4))
        let j = body[i..].iter().position(|l| matches!(l, Line::Label(_) | Line::Br(..))).map_or(body.len(), |k| i + k + matches!(body[i + k], Line::Br(..)) as usize);
        let n = lines.len();
        body.splice(j..j, lines);
        // (lines put before a later marker's: scanned on from here)
        if j == i {
            i += n;
        }
    }
}
