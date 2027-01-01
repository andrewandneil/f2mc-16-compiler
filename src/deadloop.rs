//! -O 4, not -K SIZE: a `for` with an empty body whose counter, a local,
//! is read nowhere else is dropped whole, with no line marker of its own
//! and no symbol for the counter (NODEADLOOP). Learnt from the original's
//! output (ext Slugebn.c clok; gold u36 c.c c1-c5, d.c d2, d5, d7-d9,
//! d12): constant or parameter bounds, counting up or down, any step,
//! a byte, word or long counter. -K SIZE keeps the loop. Only a loop
//! that ends is dropped: a constant bound the counter reaches, or a bound
//! no wider than the counter, of its signedness, approached by a step of
//! one with `<` or `>`.

use crate::ast::*;
use std::collections::HashMap;

/// Left where a loop was dropped: the line markers with no code next to
/// it go too (codegen's `strip_dead_lines`; NODEADLN; gold u36 m.c).
pub const DEAD_MARK: u32 = u32::MAX - 152;

thread_local! {
    /// The fors (their for line, init line) right after a dropped loop:
    /// unrolled whole, no line for their init (funroll; gold u36 m.c m1,
    /// j.c j2; not k.c k5).
    static NEXT_FOR: std::cell::RefCell<Vec<(u32, u32)>> = const { std::cell::RefCell::new(vec![]) };
    /// The counters dropped: no symbol (kept alive, so never confused
    /// with a later variable at the same address).
    static GONE: std::cell::RefCell<Vec<VarRef>> = const { std::cell::RefCell::new(vec![]) };
}

/// A for right after a dropped loop (funroll: no init line).
pub fn after_dead(lfor: u32, linit: u32) -> bool {
    NEXT_FOR.with(|m| m.borrow().contains(&(lfor, linit)))
}

/// A counter dropped with its loop: its declaration gives no symbol.
pub fn gone(v: &VarRef) -> bool {
    GONE.with(|m| m.borrow().iter().any(|x| std::rc::Rc::ptr_eq(x, v)))
}

fn strip(e: &Expr) -> &Expr {
    let mut e = e;
    while let ExprKind::Cast(x, _) = &e.kind {
        e = x;
    }
    e
}

fn key(v: &VarRef) -> *const std::cell::RefCell<Var> {
    std::rc::Rc::as_ptr(v)
}

fn counter(e: &Expr) -> Option<&VarRef> {
    match &strip(e).kind {
        ExprKind::Var(v) => Some(v),
        _ => None,
    }
}

/// No side effect, nothing volatile, no call.
fn quiet(e: &Expr) -> bool {
    let mut ok = e.ty.q & Q_VOLATILE == 0;
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Comma(..) | ExprKind::Builtin(..) => ok = false,
        ExprKind::Var(v) if v.borrow().ty.q & Q_VOLATILE != 0 => ok = false,
        _ => ok &= x.ty.q & Q_VOLATILE == 0,
    });
    ok
}

fn empty(s: &Stmt) -> bool {
    match s {
        Stmt::Empty(_) => true,
        Stmt::Block(v, ..) => v.iter().all(empty),
        _ => false,
    }
}

/// The step: +k or -k on the counter.
fn step_of(e: &Expr, v: &VarRef) -> Option<i64> {
    let is_v = |x: &Expr| counter(x).map_or(false, |w| std::rc::Rc::ptr_eq(w, v));
    match &e.kind {
        ExprKind::IncDec(inc, _, x) if is_v(x) => Some(if *inc { 1 } else { -1 }),
        ExprKind::Assign(Some(op @ (BinOp::Add | BinOp::Sub)), x, k) if is_v(x) => {
            let ExprKind::Const(k) = strip(k).kind else { return None };
            Some(if *op == BinOp::Add { k } else { -k })
        }
        _ => None,
    }
}

fn konst(e: &Expr) -> Option<i64> {
    match strip(e).kind {
        ExprKind::Const(k) => Some(k),
        _ => None,
    }
}

/// The counter's value wrapped to its type.
fn wrap(x: i64, t: &Ty) -> i64 {
    let bits = t.size(&Default::default()) * 8;
    if bits >= 64 {
        return x;
    }
    let m = x & ((1i64 << bits) - 1);
    if t.is_signed() && m >> (bits - 1) & 1 == 1 { m - (1i64 << bits) } else { m }
}

/// The loop ends (simulated for constant bounds).
fn ends(v: &VarRef, init: &Expr, op: BinOp, bound: &Expr, step: i64) -> bool {
    let t = v.borrow().ty.clone();
    if step == 0 {
        return false;
    }
    if let (Some(i0), Some(b)) = (konst(init), konst(bound)) {
        let holds = |i: i64| match op {
            BinOp::Lt => i < b,
            BinOp::Le => i <= b,
            BinOp::Gt => i > b,
            BinOp::Ge => i >= b,
            BinOp::Ne => i != b,
            _ => true,
        };
        let mut i = wrap(i0, &t);
        for _ in 0..200_000 {
            if !holds(i) {
                return true;
            }
            i = wrap(i + step, &t);
        }
        return false;
    }
    // (a bound in a variable: no wider than the counter, of its signedness,
    // a step of one towards it)
    let bt = &strip(bound).ty;
    let m = Default::default();
    bt.is_integer() && t.is_integer() && bt.size(&m) <= t.size(&m) && bt.is_signed() == t.is_signed() && t.size(&m) >= 2
        && (op == BinOp::Lt && step == 1 || op == BinOp::Gt && step == -1)
}

fn count_refs(s: &Stmt, n: &mut HashMap<*const std::cell::RefCell<Var>, usize>) {
    crate::opt::each_expr(s, &mut |e| walk_expr(e, &mut |x| {
        if let ExprKind::Var(v) = &x.kind {
            *n.entry(key(v)).or_default() += 1;
        }
    }));
}

/// The loop's counter, when the loop can go.
fn dead_for(s: &Stmt) -> Option<VarRef> {
    let Stmt::For(Some(init), Some(test), Some(step), body, ..) = s else { return None };
    if !empty(body) {
        return None;
    }
    let ExprKind::Assign(None, l, i0) = &init.kind else { return None };
    let v = counter(l)?;
    {
        let b = v.borrow();
        if b.global || b.param || b.addr_taken || b.name.starts_with('.') || b.ty.q & Q_VOLATILE != 0 || !b.ty.is_integer()
            || !matches!(b.storage, Storage::Auto | Storage::Register | Storage::None) {
            return None;
        }
    }
    let ExprKind::Bin(op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Ne), x, bound) = &strip(test).kind else { return None };
    if !counter(x).map_or(false, |w| std::rc::Rc::ptr_eq(w, v)) || !quiet(i0) || !quiet(bound) {
        return None;
    }
    let mut reads_v = false;
    walk_expr(bound, &mut |y| reads_v |= matches!(&y.kind, ExprKind::Var(w) if std::rc::Rc::ptr_eq(w, v)));
    if reads_v {
        return None;
    }
    let k = step_of(step, v)?;
    ends(v, i0, *op, bound, k).then(|| v.clone())
}

/// True when a loop directly in `s` was dropped.
fn drop_loops(s: &mut Stmt, total: &HashMap<*const std::cell::RefCell<Var>, usize>) -> bool {
    match s {
        Stmt::Block(v, ..) => {
            let mut any = false;
            // (the while form: `i = c; while (i < n) i++;` (NODEADWHL; gold
            // u36 j.c j6, d.c d6))
            if std::env::var("NODEADWHL").is_err() {
                for k in 0..v.len().saturating_sub(1) {
                    let (Stmt::Expr(init), Stmt::While(test, body, lw, ..)) = (&v[k], &v[k + 1]) else { continue };
                    let step = match &**body {
                        Stmt::Expr(e) => e.clone(),
                        Stmt::Block(b, ..) if b.len() == 1 => match &b[0] { Stmt::Expr(e) => e.clone(), _ => continue },
                        _ => continue,
                    };
                    let f = Stmt::For(Some(init.clone()), Some(test.clone()), Some(step), Box::new(Stmt::Empty(0)), *lw, *lw, *lw);
                    if let Some(c) = dead_for(&f) {
                        let mut own = HashMap::new();
                        count_refs(&f, &mut own);
                        if own.get(&key(&c)) == total.get(&key(&c)) {
                            GONE.with(|m| m.borrow_mut().push(c));
                            v[k] = Stmt::Block(vec![], 0, 0);
                            v[k + 1] = if std::env::var("NODEADLN").is_err() { Stmt::Empty(DEAD_MARK) } else { Stmt::Block(vec![], 0, 0) };
                            any = true;
                        }
                    }
                }
            }
            let mut prev = false;
            for k in 0..v.len() {
                if prev && std::env::var("NODEADNEXT").is_err() {
                    if let Stmt::For(Some(i), _, _, _, lf, ..) = &v[k] {
                        NEXT_FOR.with(|m| m.borrow_mut().push((*lf, i.line)));
                    }
                }
                // (or the counter set again after it, in this block, before
                // any read, and read nowhere before it (NODEADSET; gold u36
                // j.c j7, j8, d.c d11))
                let reset = std::env::var("NODEADSET").is_err() && dead_for(&v[k]).map_or(false, |c| {
                    let mut own = HashMap::new();
                    count_refs(&v[k], &mut own);
                    let mut rest = HashMap::new();
                    v[k + 1..].iter().for_each(|x| count_refs(x, &mut rest));
                    let n = |m: &HashMap<_, usize>| m.get(&key(&c)).copied().unwrap_or(0);
                    n(&own) + n(&rest) == total.get(&key(&c)).copied().unwrap_or(0) && v[k + 1..].iter().find(|x| { let mut m = HashMap::new(); count_refs(x, &mut m); n(&m) > 0 }).map_or(false, |x| {
                        matches!(x, Stmt::Expr(Expr { kind: ExprKind::Assign(None, l, r), .. }) if counter(l).map_or(false, |w| std::rc::Rc::ptr_eq(w, &c)) && { let mut q = false; walk_expr(r, &mut |y| q |= matches!(&y.kind, ExprKind::Var(w) if std::rc::Rc::ptr_eq(w, &c))); !q })
                    })
                });
                let x = &mut v[k];
                let d = if reset {
                    GONE.with(|m| m.borrow_mut().push(dead_for(x).unwrap()));
                    *x = if std::env::var("NODEADLN").is_err() { Stmt::Empty(DEAD_MARK) } else { Stmt::Block(vec![], 0, 0) };
                    true
                } else {
                    drop_loops(x, total)
                };
                prev = d || prev && matches!(v[k], Stmt::Decl(..));
                any |= d;
            }
            // (a loop dropped: no symbol for any local declared in its
            // block (NODEADSYMS; gold u36 j.c j2, j4, j5, k.c k2-k5))
            if any && std::env::var("NODEADSYMS").is_err() {
                for x in v.iter() {
                    if let Stmt::Decl(d, _) = x {
                        if !d.borrow().global && d.borrow().storage != Storage::Static {
                            GONE.with(|m| m.borrow_mut().push(d.clone()));
                        }
                    }
                }
            }
            false
        }
        Stmt::If(_, a, b, _) => {
            drop_loops(a, total);
            if let Some(b) = b {
                drop_loops(b, total);
            }
            false
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => {
            drop_loops(b, total);
            false
        }
        Stmt::For(..) => {
            if let Some(v) = dead_for(s) {
                let mut own = HashMap::new();
                count_refs(s, &mut own);
                if own.get(&key(&v)) == total.get(&key(&v)) {
                    GONE.with(|m| m.borrow_mut().push(v.clone()));
                    *s = if std::env::var("NODEADLN").is_err() { Stmt::Empty(DEAD_MARK) } else { Stmt::Block(vec![], 0, 0) };
                    return true;
                }
            }
            if let Stmt::For(_, _, _, b, ..) = s {
                drop_loops(b, total);
            }
            false
        }
        _ => false,
    }
}

/// `body` as run would leave it, nothing it notes kept (codegen's
/// late_fbody, NODLNOLATE).
pub fn trial(body: &Stmt) -> Stmt {
    let gone = GONE.with(|m| m.borrow().clone());
    let next = NEXT_FOR.with(|m| m.borrow().clone());
    let mut c = body.clone();
    run(&mut c);
    GONE.with(|m| *m.borrow_mut() = gone);
    NEXT_FOR.with(|m| *m.borrow_mut() = next);
    c
}

pub fn run(body: &mut Stmt) {
    NEXT_FOR.with(|m| m.borrow_mut().clear());
    if std::env::var("NODEADLOOP").is_ok() {
        return;
    }
    let mut total = HashMap::new();
    count_refs(body, &mut total);
    drop_loops(body, &total);
}

/// The line markers with no code before a dropped loop's mark removed
/// (back to the previous instruction, label or branch); the mark too.
pub fn strip_dead_lines(body: &mut Vec<crate::codegen::Line>) {
    use crate::codegen::Line;
    let is_mark = |l: &Line| matches!(l, Line::Dbg(d) if d == "\u{0}dl");
    if !body.iter().any(is_mark) {
        return;
    }
    let mut gone = vec![false; body.len()];
    for i in 0..body.len() {
        if !is_mark(&body[i]) {
            continue;
        }
        gone[i] = true;
        let mut k = i;
        while k > 0 {
            k -= 1;
            match &body[k] {
                Line::Dbg(d) if d.contains("._LINE") => gone[k] = true,
                Line::Dbg(_) => {}
                _ => break,
            }
        }
    }
    let mut k = 0;
    body.retain(|_| { k += 1; !gone[k - 1] });
}

/// A new run of the file: the loops dropped in the run before forgotten
/// (NOGENCLR).
pub(crate) fn run_reset() {
    NEXT_FOR.with(|m| m.borrow_mut().clear());
    GONE.with(|m| m.borrow_mut().clear());
}
