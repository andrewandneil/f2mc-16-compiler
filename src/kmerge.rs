//! -O 4 (and -K SIZE, -K SPEED): adjacent statements adding constants to
//! the same plain variable made one (NOKMERGE).  Learnt from the
//! original's output (FLOAT-NOTES.md, "Constant steps merged"; probe
//! l78c): `g += 1; g += 2;` is `MOVN A, #3; ADDW _g, A`, `g += 1; g -= 3;`
//! `MOVN A, #2; SUBW _g, A`, `g |= 1; g |= 2;` `MOVN A, #3; ORW _g, A`,
//! for words and longs; not with a statement between, a variable
//! operand, or an array element.  A loop unrolled whole (funroll) gives
//! the same: `for (i = 0; i < 4; i++) g += i;` is `g += 6`.

use crate::ast::*;
use std::rc::Rc;

fn konst(e: &Expr) -> Option<i64> {
    let mut e = e;
    while let ExprKind::Cast(x, _) = &e.kind {
        e = x;
    }
    match e.kind {
        ExprKind::Const(v) => Some(v),
        _ => None,
    }
}

/// `v op= k`, v a plain, not volatile, integer variable.
fn step(s: &Stmt) -> Option<(VarRef, BinOp, i64)> {
    let Stmt::Expr(e) = s else { return None };
    let ExprKind::Assign(Some(op), x, k) = &e.kind else { return None };
    let ExprKind::Var(v) = &x.kind else { return None };
    {
        let b = v.borrow();
        if b.ty.q & Q_VOLATILE != 0 || !b.ty.is_integer() || b.ty.size(&Model::default()) < 2 {
            return None;
        }
    }
    if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Or) {
        return None;
    }
    Some((v.clone(), *op, konst(k)?))
}

/// The two made one, if they can be.
fn merge(a: &Stmt, b: &Stmt) -> Option<Stmt> {
    let (va, oa, ka) = step(a)?;
    let (vb, ob, kb) = step(b)?;
    if !Rc::ptr_eq(&va, &vb) {
        return None;
    }
    let (op, k) = match (oa, ob) {
        (BinOp::Or, BinOp::Or) => (BinOp::Or, ka | kb),
        (BinOp::Add | BinOp::Sub, BinOp::Add | BinOp::Sub) => {
            let t = if oa == BinOp::Add { ka } else { -ka } + if ob == BinOp::Add { kb } else { -kb };
            if t < 0 { (BinOp::Sub, -t) } else { (BinOp::Add, t) }
        }
        _ => return None,
    };
    let Stmt::Expr(e) = a else { return None };
    let ExprKind::Assign(_, x, kx) = &e.kind else { return None };
    let kt = Expr { kind: ExprKind::Const(k), ty: kx.ty.clone(), line: kx.line };
    Some(Stmt::Expr(Expr { kind: ExprKind::Assign(Some(op), x.clone(), Box::new(kt)), ty: e.ty.clone(), line: e.line }))
}

pub fn merge_steps(s: &mut Stmt) {
    if std::env::var("NOKMERGE").is_ok() {
        return;
    }
    go(s);
}

fn go(s: &mut Stmt) {
    match s {
        Stmt::Block(b, ..) => {
            b.iter_mut().for_each(go);
            // (a loop unrolled whole: its copies in a block of their own,
            // spliced in first)
            let mut flat: Vec<Stmt> = vec![];
            for x in b.drain(..) {
                flat.push(x);
            }
            // (over bare line marks between: the merged statement in the
            // last one's place, the others leaving their lines (probe
            // l78d f5 with -g))
            let mark = |s: &Stmt| matches!(s, Stmt::Empty(l) if *l != u32::MAX && *l & 0x4000_0000 != 0);
            let mut out: Vec<Stmt> = vec![];
            let mut prev: Option<usize> = None;
            for x in flat {
                if mark(&x) {
                    out.push(x);
                    continue;
                }
                if let Some(m) = prev.and_then(|p| merge(&out[p], &x)) {
                    let p = prev.unwrap();
                    let Stmt::Expr(e) = &out[p] else { unreachable!() };
                    out[p] = Stmt::Empty(e.line | 0x4000_0000);
                    out.push(m);
                } else {
                    out.push(x);
                }
                prev = Some(out.len() - 1);
            }
            *b = out;
        }
        Stmt::If(_, a, b, _) => {
            go(a);
            if let Some(b) = b {
                go(b);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(.., b, _, _, _) => go(b),
        _ => {}
    }
}
