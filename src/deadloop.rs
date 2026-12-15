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

thread_local! {
    /// The counters dropped: no symbol (kept alive, so never confused
    /// with a later variable at the same address).
    static GONE: std::cell::RefCell<Vec<VarRef>> = const { std::cell::RefCell::new(vec![]) };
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

fn drop_loops(s: &mut Stmt, total: &HashMap<*const std::cell::RefCell<Var>, usize>) {
    match s {
        Stmt::Block(v, ..) => v.iter_mut().for_each(|x| drop_loops(x, total)),
        Stmt::If(_, a, b, _) => {
            drop_loops(a, total);
            if let Some(b) = b {
                drop_loops(b, total);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => drop_loops(b, total),
        Stmt::For(..) => {
            if let Some(v) = dead_for(s) {
                let mut own = HashMap::new();
                count_refs(s, &mut own);
                if own.get(&key(&v)) == total.get(&key(&v)) {
                    GONE.with(|m| m.borrow_mut().push(v.clone()));
                    *s = Stmt::Block(vec![], 0, 0);
                    return;
                }
            }
            if let Stmt::For(_, _, _, b, ..) = s {
                drop_loops(b, total);
            }
        }
        _ => {}
    }
}

pub fn run(body: &mut Stmt) {
    if std::env::var("NODEADLOOP").is_ok() {
        return;
    }
    let mut total = HashMap::new();
    count_refs(body, &mut total);
    drop_loops(body, &total);
}
