//! Optimized: a word member of a pointer parameter (`p->m`, p never
//! written) read twice or more in a run of plain statements that store
//! nothing but locals and call nothing: the member read once, into a
//! temporary set before the first statement reading it, the reads made
//! from it (NOPMEM2). Learnt from the original's output (gold u62 mc.c m1,
//! m3, m5; ext fifo.c fifo_pull_*: `fifo_desc->mask` kept in RW4).

use crate::ast::*;
use crate::opt::{atemp, stmt_exprs_mut, sx, vkey, walk_mut, VKey};

fn strip(e: &Expr) -> &Expr {
    let mut e = e;
    while let ExprKind::Cast(x, _) = &e.kind {
        e = x;
    }
    e
}

/// The key of `p->m`: p a parameter pointer, m a plain word integer.
fn key(x: &Expr) -> Option<(VKey, String)> {
    let ExprKind::Member(b, _, _, None) = &x.kind else { return None };
    if x.ty.size(&Default::default()) != 2 || !x.ty.is_integer() || x.ty.q & (Q_VOLATILE | Q_IO) != 0 {
        return None;
    }
    let ExprKind::Deref(p) = &b.kind else { return None };
    let ExprKind::Var(v) = &p.kind else { return None };
    let vb = v.borrow();
    if !vb.param || vb.addr_taken || !vb.ty.is_ptr() || vb.ty.is_far_ptr(&Default::default()) {
        return None;
    }
    Some((vkey(v), sx(x)))
}

/// Nothing stored but a plain local, nothing called, no volatile read.
fn quiet(s: &Stmt) -> bool {
    let Stmt::Expr(e) = s else { return false };
    let mut ok = true;
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Call(..) | ExprKind::Builtin(..) => ok = false,
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
            ok &= matches!(&l.kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && !b.param && !b.addr_taken && matches!(b.storage, Storage::Auto | Storage::None | Storage::Register) });
        }
        _ => {}
    });
    ok
}

fn writes_param(body: &Stmt, k: VKey) -> bool {
    let mut w = false;
    crate::opt::each_expr(body, &mut |e| walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
        w |= matches!(&l.kind, ExprKind::Var(v) if vkey(v) == k);
    }));
    w
}

/// The statement after a run: a store or a return whose reads all come
/// before anything is stored, calling nothing.
fn tail_ok(s: &Stmt) -> bool {
    let calm = |e: &Expr| { let mut ok = true; walk_expr(e, &mut |x| ok &= !matches!(x.kind, ExprKind::Call(..) | ExprKind::Builtin(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); ok };
    match s {
        Stmt::Expr(e) => matches!(&e.kind, ExprKind::Assign(None, l, r) if calm(r) && calm(l) && { let mut h = false; walk_expr(l, &mut |x| h |= key(x).is_some()); !h }),
        Stmt::Return(Some(e), _) => calm(e),
        _ => false,
    }
}

pub fn cse_pmem2(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOPMEM2").is_ok() {
        return out;
    }
    let whole = body.clone();
    // (not beside a long local: its registers placed otherwise (gold u62
    // l3.c, ext fifo.c fifo_pull_uint32_nocheck: open))
    let mut long = false;
    crate::opt::each_expr(&whole, &mut |e| walk_expr(e, &mut |x| long |= matches!(&x.kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && b.ty.size(&Default::default()) == 4 })));
    if long {
        return out;
    }
    let Stmt::Block(v, ..) = body else { return out };
    let mut i = 0;
    'outer: while i < v.len() {
        if !quiet(&v[i]) {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < v.len() && quiet(&v[end]) {
            end += 1;
        }
        let last = if end < v.len() && tail_ok(&v[end]) { end + 1 } else { end };
        let mut keys: Vec<((VKey, String), Expr, usize)> = vec![];
        for s in &v[i..last] {
            crate::opt::each_expr(s, &mut |e| walk_expr(e, &mut |x| if let Some(k) = key(x) {
                match keys.iter_mut().find(|y| y.0 == k) {
                    Some(y) => y.2 += 1,
                    None => keys.push((k, x.clone(), 1)),
                }
            }));
        }
        for (k, m, n) in keys {
            if n < 2 || writes_param(&whole, k.0) {
                continue;
            }
            let has = |s: &Stmt| { let mut h = false; crate::opt::each_expr(s, &mut |e| walk_expr(e, &mut |x| h |= key(x).as_ref() == Some(&k))); h };
            let Some(first) = (i..last).find(|&j| has(&v[j])) else { continue };
            let mut tv = atemp(&m.ty.unqual());
            if let ExprKind::Var(x) = &tv.kind {
                x.borrow_mut().name = ".pm".into();
            }
            tv.line = m.line;
            let line = match &v[first] { Stmt::Expr(e) => e.line, Stmt::Return(_, l) => *l, _ => m.line };
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tv.clone()), Box::new(m.clone())), ty: m.ty.unqual(), line };
            // (set in place at the first read: NOPMEM2S puts it before the
            // statement instead)
            // (the first read the right operand of an operation: set before,
            // straight into its register (gold u62 mc.c m5))
            let right = { let mut r = false; crate::opt::each_expr(&v[first], &mut |e| walk_expr(e, &mut |x| if let ExprKind::Bin(_, _, b) = &x.kind { r |= key(strip(b)).as_ref() == Some(&k); })); r };
            let inplace = std::env::var("NOPMEM2S").is_err() && !right;
            let mut done = !inplace;
            let mut f = |e: &mut Expr| walk_mut(e, &mut |x| {
                if key(x).as_ref() == Some(&k) {
                    let l = x.line;
                    *x = if done { tv.clone() } else { done = true; set.clone() };
                    x.line = l;
                    return true;
                }
                false
            });
            for j in first..last {
                stmt_exprs_mut(&mut v[j], &mut f);
            }
            if !inplace {
                v.insert(first, Stmt::Expr(set));
            }
            if let ExprKind::Var(x) = &tv.kind {
                out.push(x.clone());
            }
            continue 'outer;
        }
        i = last.max(i + 1);
    }
    out
}

/// Whether every read of `k` in `e` is a row scaling, `k * c` or `k << c`
/// with c constant, and there is one (NOPXROW).
pub fn scaled_only(e: &Expr, k: VKey) -> bool {
    let (mut all, mut sc) = (0, 0);
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Var(v) if vkey(v) == k => all += 1,
        ExprKind::Bin(BinOp::Mul | BinOp::Shl, a, b) if matches!(&strip(a).kind, ExprKind::Var(v) if vkey(v) == k) && matches!(&strip(b).kind, ExprKind::Const(_)) => sc += 1,
        _ => {}
    });
    sc > 0 && sc == all
}
