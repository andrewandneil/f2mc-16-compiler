//! -O 4, float chains: a common factor taken out of a sum of two
//! products (run before the chains are reordered, freassoc::run).
//!
//! `x * y ± z * x` is `(y ± z) * x` when both products are of two plain
//! variables of the sum's type (double or float) sharing exactly one: the others in source order, the
//! shared one last. Not with a constant (u29 f9), a third factor (f11)
//! or an object copied to a slot (f10); at -O 3 not at all. Learnt from
//! the original's output (gold u29 f1-f12, l65 q12; NOFFACTOR).

use crate::ast::*;

fn var(e: &Expr) -> Option<&VarRef> {
    let sz = e.ty.size(&Model::default());
    let mut e = e;
    while let ExprKind::Cast(x, _) = &e.kind {
        if x.ty.size(&Model::default()) != sz || !x.ty.is_float() {
            return None;
        }
        e = x;
    }
    match &e.kind {
        ExprKind::Var(v) if v.borrow().ty.is_float() && v.borrow().ty.size(&Model::default()) == sz && v.borrow().ty.q & Q_VOLATILE == 0 => Some(v),
        _ => None,
    }
}

/// The two factors of a product of two plain double variables.
fn pair(e: &Expr) -> Option<(&Expr, &Expr)> {
    match &e.kind {
        ExprKind::Bin(BinOp::Mul, p, q) if var(p).is_some() && var(q).is_some() => Some((p, q)),
        _ => None,
    }
}

fn same(a: &Expr, b: &Expr) -> bool {
    match (var(a), var(b)) {
        (Some(x), Some(y)) => std::rc::Rc::ptr_eq(x, y),
        _ => false,
    }
}

/// `(y op z) * x`, if `l op r` is `x * y op z * x` in some order.
fn take(op: BinOp, l: &Expr, r: &Expr, like: &Expr) -> Option<Expr> {
    let (a, b) = pair(l)?;
    let (c, d) = pair(r)?;
    if same(a, b) || same(c, d) {
        return None;
    }
    let (common, y, z) = if same(a, c) && !same(b, d) {
        (a, b, d)
    } else if same(a, d) && !same(b, c) {
        (a, b, c)
    } else if same(b, c) && !same(a, d) {
        (b, a, d)
    } else if same(b, d) && !same(a, c) {
        (b, a, c)
    } else {
        return None;
    };
    let ty = like.ty.clone();
    let inner = Expr { kind: ExprKind::Bin(op, Box::new(y.clone()), Box::new(z.clone())), ty: ty.clone(), line: like.line };
    Some(Expr { kind: ExprKind::Bin(BinOp::Mul, Box::new(inner), Box::new(common.clone())), ty, line: like.line })
}

/// Every sum or difference of two such products in e, innermost first.
pub fn factor(e: &mut Expr) {
    if std::env::var("NOFFACTOR").is_ok() {
        return;
    }
    fn go(e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Bin(_, a, b) | ExprKind::Assign(Some(_), a, b) | ExprKind::Assign(None, a, b) | ExprKind::Comma(a, b) => {
                go(a);
                go(b);
            }
            ExprKind::Un(_, a) | ExprKind::Cast(a, _) => go(a),
            ExprKind::Cond(c, a, b) => {
                go(c);
                go(a);
                go(b);
            }
            ExprKind::Call(f, args) => {
                go(f);
                args.iter_mut().for_each(go);
            }
            _ => {}
        }
        let r = match &e.kind {
            // (float too: u29 h4)
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub), a, b) if e.ty.is_float() && (e.ty.size(&Model::default()) == 8 || std::env::var("NOFFACTOR4").is_err()) => take(*op, a, b, e),
            _ => None,
        };
        if let Some(n) = r {
            *e = n;
        }
    }
    go(e);
}
