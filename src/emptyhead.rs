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
const LIT: char = '\u{2}';
const SW: char = '\u{3}';
thread_local! {
    static START: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// After these lines (index and text): a store gone later in the
    /// original than the empty statement, an instruction still when that
    /// went (gold u84 vk.c k1, k4 at -O 4). Kept aside: a mark among the
    /// lines would change the code.
    static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// No return statement in the function (NOEHNORET).
    static NORET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static JOIN: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    static BARS: std::cell::RefCell<Vec<(usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn bar_after(out: &[Line], q: usize) -> bool {
    let Line::Dbg(d) = &out[q] else { return false };
    BARS.with(|b| b.borrow().iter().any(|(i, t)| *i == q && t == d))
}

pub fn on(level: u32, dbg: bool, inf: bool) -> bool {
    level >= 1 && dbg && !inf && std::env::var("NOEMPTYHEAD").is_err()
}

/// Reached from the code above as well as by jumps: the label last given.
fn fallen_into(out: &[Line], s0: usize) -> Option<&String> {
    let mut it = out[s0.min(out.len())..].iter().rev().filter(|l| !matches!(l, Line::Dbg(_)));
    let Some(Line::Label(n)) = it.next() else { return None };
    if !out[s0..].iter().any(|l| matches!(l, Line::Br(_, _, t) if t == n)) {
        return None;
    }
    let before = it.find(|l| !matches!(l, Line::Label(_)));
    (before.is_some() && !matches!(before, Some(Line::Br(o, ..)) if o.starts_with("BRA"))).then_some(n)
}

/// The function's exit label first asked for by an arm left out.
pub fn exit_asked() {
    ASKED.with(|a| a.set(true));
}

/// The end label `to` of a known false `if`, the last thing given a label
/// fallen into: that label takes its number once the body is done.
pub fn join(out: &[Line], to: &str) {
    // (a label only jumped to, after a branch: so too (NOLITJBRA; gold
    // probes pa41 ag41_c4 1-5, ag41_c3 2: an else's or a case's))
    let s0 = START.with(|s| s.get());
    let n = fallen_into(out, s0).or_else(|| {
        if std::env::var("NOLITJBRA").is_ok() { return None; }
        let mut it = out[s0.min(out.len())..].iter().rev().filter(|l| !matches!(l, Line::Dbg(_)));
        let Some(Line::Label(n)) = it.next() else { return None };
        if !out[s0..].iter().any(|l| matches!(l, Line::Br(_, _, t) if t == n)) {
            return None;
        }
        matches!(it.find(|l| !matches!(l, Line::Label(_))), Some(Line::Br(o, ..)) if o.starts_with("BRA")).then_some(n)
    });
    if let Some(n) = n {
        JOIN.with(|j| j.borrow_mut().push((n.clone(), to.to_string())));
    }
}

/// The function has no return statement at all.
pub fn set_noret(v: bool) {
    NORET.with(|a| a.set(v));
}

/// (a bit-field's or an I/O object's empty if is set aside so too when
/// the function has a return, or in -O 3's late pass (NOEHNORET; gold
/// probes pa83 ag83_y2 y5-y7, ag83_y3 z3; ext Slugebn.c tem))
pub fn noret() -> bool {
    NORET.with(|a| a.get())
}

/// A function's body starts at `at` in the output.
pub fn start(at: usize) {
    START.with(|s| s.set(at));
    BARS.with(|b| b.borrow_mut().clear());
    JOIN.with(|b| b.borrow_mut().clear());
    ASKED.with(|a| a.set(false));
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
/// `lit`: an `if` on a constant, known false (NOEHLIT; gold probes m02eh to
/// m05eh at -O 1): just after a label fallen into, its line dropped; at a
/// loop's top, moved as after an instruction; a second one straight after
/// the first dropped; and see `place`.
pub fn after_empty(out: &mut Vec<Line>, at: usize, to: usize, lit: bool) {
    let mut s0 = START.with(|s| s.get()).min(out.len());
    // (register parameters' copies ahead of the body's first line: the
    // function's start all the same (NOEHPAR; ext GetPak_Uart))
    if std::env::var("NOEHPAR").is_err() {
        if let Some(k) = out[s0..].iter().position(|l| matches!(l, Line::Dbg(d) if d.trim_start_matches(|c: char| c < ' ').starts_with("._"))) {
            if out[s0..s0 + k].iter().all(|l| matches!(l, Line::Ins(o, _) if o.starts_with("MOV")) || matches!(l, Line::Dbg(_))) {
                s0 += k;
            }
        }
    }
    // (a label nothing jumps to yet, as an arm's own: passed over)
    let used = |out: &[Line], l: &str| {
        out[s0..].iter().any(|x| match x {
            Line::Br(_, _, t) => t == l,
            Line::Ins(_, a) | Line::Raw(a) => a.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == l),
            _ => false,
        })
    };
    let mut p = at;
    while p > s0 && (matches!(&out[p - 1], Line::Dbg(_)) && !bar_after(out, p - 1) || !lit && matches!(&out[p - 1], Line::Label(l) if !used(out, l))) {
        p -= 1;
    }
    // (after a label jumped to: left as they are (gold ext lifegrd.c
    // proceedNMTerror))
    let mut top = false;
    if p > s0 && matches!(out[p - 1], Line::Label(_)) {
        if !lit {
            return;
        }
        let before = out[s0..p].iter().rev().find(|l| !matches!(l, Line::Label(_) | Line::Dbg(_)));
        // (a loop's top: not jumped to yet, its entry jump put in later)
        // (but a join jumped to already after a jump away, an else that
        // returned: as a label fallen into, dropped (NOEHJTOP; gold probes
        // pa108 ag108_t t1, t7, pa103 ag103_d d9))
        let joined = std::env::var("NOEHJTOP").is_err() && matches!(&out[p - 1], Line::Label(l) if used(out, l));
        top = !joined && matches!(before, Some(Line::Br(o, ..)) if o.starts_with("BRA")) || !matches!(before, Some(Line::Br(..))) && matches!(&out[p - 1], Line::Label(l) if !used(out, l));
    }
    let again = lit && out[p..].iter().any(|l| matches!(l, Line::Dbg(d) if d.starts_with(MARK)));
    let mv = !again && p > s0 && (top || matches!(out[p - 1], Line::Ins(..) | Line::Raw(_)) || bar_after(out, p - 1));
    let rest: Vec<Line> = out.drain(p..).collect();
    let mut moved = String::from(MARK);
    if lit {
        moved.push(LIT);
    }
    let empty = moved.len();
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
    if moved.len() > empty {
        out.insert(p, Line::Dbg(moved));
    }
}

/// Lines set aside for the block's end, as after an instruction.
pub fn moved(lines: &[String]) -> Line {
    let mut m = String::from(MARK);
    for d in lines {
        m.push('\u{1}');
        m.push_str(d);
    }
    Line::Dbg(m)
}

/// A hollow switch's own line and its first arm's, just after code: set
/// aside as an empty `if`'s, kept in place when nothing follows to put
/// them after (NOESWLN).
pub fn moved_sw(lines: &[String]) -> Line {
    let mut m = format!("{MARK}{SW}");
    for d in lines {
        m.push('\u{1}');
        m.push_str(d);
    }
    Line::Dbg(m)
}

/// A mark made by moved_sw.
pub fn is_sw_mark(l: &Line) -> bool {
    matches!(l, Line::Dbg(d) if d.strip_prefix(MARK).is_some_and(|r| r.starts_with(SW)))
}

/// A constant `if`'s line, given at `at` after its live arm: set aside.
pub fn set_aside(out: &mut Vec<Line>, at: usize) {
    let mut m = format!("{MARK}{LIT}");
    for l in out.drain(at..) {
        if let Line::Dbg(d) = l {
            m.push('\u{1}');
            m.push_str(&d);
        }
    }
    out.push(Line::Dbg(m));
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
/// after the next branch, or at the body's end. After a jump with a label
/// next (a loop's entry): dropped, nothing gets there (NOEHBRA). A known
/// false `if`'s with no label or branch after it: left where they are
/// unless the function has an `exit` label (a return before its end, or in
/// the arm left out).
pub fn place(body: &mut Vec<Line>, exit: &str) {
    // (an exit label only a left out arm asked for: the body's last label
    // takes its number (NOEHEXIT; gold probe m05eh q6))
    if ASKED.with(|a| a.get()) && !exit.is_empty() && std::env::var("NOEHEXIT").is_err() && !body.iter().any(|l| matches!(l, Line::Label(n) | Line::Br(_, _, n) if n == exit)) {
        if let Some(Line::Label(n)) = body.iter().rev().find(|l| !matches!(l, Line::Dbg(_))) {
            let n = n.clone();
            JOIN.with(|j| j.borrow_mut().push((n, exit.to_string())));
        }
    }
    let exit = !exit.is_empty();
    for (from, to) in JOIN.with(|j| std::mem::take(&mut *j.borrow_mut())) {
        // (only an ordinary one, still there)
        if !from.starts_with("L_") || !body.iter().any(|l| matches!(l, Line::Label(n) if *n == from)) {
            continue;
        }
        for l in body.iter_mut() {
            match l {
                Line::Label(n) | Line::Br(_, _, n) if *n == from => *n = to.clone(),
                Line::Ins(_, a) | Line::Raw(a) if a.contains(&from) => *a = crate::codegen::replace_label(a, &from, &to),
                _ => {}
            }
        }
    }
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
        let (lit, rest) = match rest.strip_prefix(LIT) {
            Some(r) => (true, r),
            None => (false, rest),
        };
        let (sw, rest) = match rest.strip_prefix(SW) {
            Some(r) => (true, r),
            None => (false, rest),
        };
        let mut lines: Vec<Line> = rest.split('\u{1}').filter(|x| !x.is_empty()).map(|x| Line::Dbg(x.to_string())).collect();
        body.remove(i);
        if sw {
            // (an arm's last, its jump to the join next: its own line before
            // that jump, its first arm's after, the break's gone (gold probe
            // pa34 ag34_w w2, w4, ag34_sl l2))
            let k = body[i..].iter().position(|l| !matches!(l, Line::Dbg(_)));
            if let Some(k) = k.filter(|&k| matches!(&body[i + k], Line::Br(o, a, _) if (o == "BRA" || o == "BRA16") && a.is_empty())) {
                if lines.len() == 2 && k == 1 && !body[i..i + k].iter().any(|l| matches!(l, Line::Dbg(d) if d.starts_with(MARK))) {
                    let cl = lines.pop().unwrap();
                    let sl = lines.pop().unwrap();
                    body[i] = sl;
                    body.insert(i + 2, cl);
                    i += 3;
                    continue;
                }
            }
            // (else after the next branch, or before the next label; with
            // neither, left in place (gold probe pa34 ag34_sm p1-p4, ag34_sw
            // q1-q7))
            let next = body[i..].iter().position(|l| matches!(l, Line::Label(_) | Line::Br(..)));
            let j = match next {
                None => i,
                Some(k) => i + k + matches!(body[i + k], Line::Br(..)) as usize,
            };
            let n = lines.len();
            body.splice(j..j, lines);
            if j == i {
                i += n;
            }
            continue;
        }
        // (the block's end: before a label, or after a branch (gold u84
        // vk.c k4))
        // (a known false if's, a switch's compares next: past them, the
        // case lines after its jump to the end too, up to the first
        // case's label (NOEHSWCMP; ext main_demo.c main at -O 3 up))
        let swcmp = lit && std::env::var("NOEHSWCMP").is_err() && matches!(body.get(i..).and_then(|r| r.iter().position(|l| matches!(l, Line::Label(_) | Line::Br(..))).map(|k| &r[..=k])), Some(r) if matches!(r.last(), Some(Line::Br(o, ..)) if o == "BEQ") && r.iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CMP"))));
        let next = if swcmp {
            // (the first label, or the first jump but a BEQ)
            let k = body[i..].iter().position(|l| match l {
                Line::Label(_) => true,
                Line::Br(o, ..) => o != "BEQ",
                _ => false,
            });
            match k {
                Some(k) if matches!(&body[i + k], Line::Br(o, ..) if o.starts_with("BRA")) => {
                    Some(body[i + k + 1..].iter().position(|l| !matches!(l, Line::Dbg(_))).map_or(body.len() - i, |m| k + 1 + m))
                }
                Some(k) if matches!(&body[i + k], Line::Br(..)) => Some(k + 1),
                k => k,
            }
        } else { None };
        let next = if swcmp { next } else { body[i..].iter().position(|l| matches!(l, Line::Label(_) | Line::Br(..))) };
        // (a function with no return at all, nothing after them but code
        // to its end or a loop's entry jump: left where they are
        // (NOEHNORET; gold probes pa83 ag83_y3 z6, z7, ag83_y4 n5; with a
        // `return;` they move, n4))
        let noret = !lit && NORET.with(|a| a.get()) && std::env::var("NOEHNORET").is_err();
        // (not a known false if's: a loop's top next, a label jumped to
        // only from below: left where they are (NOEHLOOP; gold probes pa83
        // ag83_y5 x1, x2, ag83_y y1, ag83_y4 n5 at -O 1))
        // (not in -O 3's late pass: moved before it there, ag83_y5 x1,
        // ext Slugebn.c tem)
        let lp_top = !lit && std::env::var("NOEHLOOP").is_err() && !crate::opt::IN_LATE.with(|l| l.get()) && next.is_some_and(|k| matches!(&body[i + k], Line::Label(n) if {
            let refs: Vec<usize> = body.iter().enumerate().filter(|(_, l)| matches!(l, Line::Br(_, _, t) if t == n)).map(|(q, _)| q).collect();
            !refs.is_empty() && refs.iter().all(|&q| q > i + k)
        }));
        let j = match next {
            None if lit && !exit => i,
            None if noret => i,
            Some(_) if lp_top => i,
            None => body.len(),
            Some(k) => i + k + (!swcmp && matches!(body[i + k], Line::Br(..))) as usize,
        };
        // (in -O 3's late pass, a loop's top label next: ahead of the loop's
        // own line given before it (NOEHLTOP; gold probe pa83 ag83_y6 t1;
        // ext Slugebn.c tem))
        let j = if !lit && !swcmp && std::env::var("NOEHLTOP").is_err() && crate::opt::IN_LATE.with(|l| l.get()) && j > i && j < body.len() && matches!(&body[j], Line::Label(n) if {
            let refs: Vec<usize> = body.iter().enumerate().filter(|(_, l)| matches!(l, Line::Br(_, _, t) if t == n)).map(|(q, _)| q).collect();
            !refs.is_empty() && refs.iter().all(|&q| q > j)
        }) {
            let mut q = j;
            while q > i && matches!(&body[q - 1], Line::Dbg(d) if d.starts_with("._LINE")) { q -= 1; }
            q
        } else { j };
        if j > 0 && matches!(&body[j - 1], Line::Br(o, ..) if o.starts_with("BRA"))
            && matches!(body[j..].iter().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Label(_)))
            && std::env::var("NOEHBRA").is_err()
        {
            // (a loop's entry jump, its body's label jumped to from below
            // only: so too (NOEHLOOP))
            let lab = body[j..].iter().position(|l| !matches!(l, Line::Dbg(_))).map(|m| j + m);
            let body_top = lab.is_some_and(|m| matches!(&body[m], Line::Label(n) if {
                let refs: Vec<usize> = body.iter().enumerate().filter(|(_, l)| matches!(l, Line::Br(_, _, t) if t == n)).map(|(q, _)| q).collect();
                !refs.is_empty() && refs.iter().all(|&q| q > m)
            }));
            if !lit && body_top && (noret || std::env::var("NOEHLOOP").is_err()) {
                let n = lines.len();
                body.splice(i..i, lines);
                i += n;
            }
            continue;
        }
        let n = lines.len();
        body.splice(j..j, lines);
        // (lines put before a later marker's: scanned on from here)
        if j == i {
            i += n;
        }
    }
}

/// A true constant `if` with no else whose arm gave code from `at`: just
/// after a label jumped to (fallen into, or after a jump away), that label
/// takes the number `to` once the body is done; just after a branch,
/// nothing to rename. Either way its line is dropped (NOLITLIVEJ).
pub fn live_join(out: &[Line], at: usize, to: &str) -> bool {
    let s0 = START.with(|s| s.get()).min(out.len());
    let mut p = at.min(out.len());
    while p > s0 && matches!(&out[p - 1], Line::Dbg(_)) {
        p -= 1;
    }
    if p <= s0 {
        return false;
    }
    match &out[p - 1] {
        Line::Br(..) => true,
        Line::Label(n) => {
            if !out[s0..p].iter().any(|l| matches!(l, Line::Br(_, _, t) if t == n)) {
                return false;
            }
            JOIN.with(|j| j.borrow_mut().push((n.clone(), to.to_string())));
            true
        }
        _ => false,
    }
}
