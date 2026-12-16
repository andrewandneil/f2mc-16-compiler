//! A do loop whose body ends in a store to a local that its test alone
//! reads, as the first thing it evaluates: the value is left in A for the
//! test and the local gets no register (NODWFWDA). Learnt from the
//! original's output (ext i2c_Func.c ACK_Poll at -O 1 and up; gold u81
//! ap.c a1-a5: a byte or word local, a call's value, `== 1` or `!= 0`,
//! where a call's value is tested with `NEGW A`).

use crate::ast::*;
use crate::opt::{vkey, VKey};
use std::collections::{HashMap, HashSet};

/// The local kept in A, if the loop qualifies.
pub fn test_in_a(body: &Stmt, c: &Expr, cands: &HashSet<VKey>, n: &HashMap<VKey, usize>) -> Option<VKey> {
    let Stmt::Block(v, ..) = body else { return None };
    let last = v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_)))?;
    let Stmt::Expr(e) = last else { return None };
    let ExprKind::Assign(None, l, _) = &e.kind else { return None };
    let ExprKind::Var(x) = &l.kind else { return None };
    let key = vkey(x);
    if !cands.contains(&key) || n.get(&key).copied() != Some(1) || x.borrow().ty.size(&Default::default()) > 2 || !x.borrow().ty.is_integer() {
        return None;
    }
    // (a continue would reach the test without the store)
    fn cont(s: &Stmt) -> bool {
        match s {
            Stmt::Continue(_) => true,
            Stmt::Block(v, ..) => v.iter().any(cont),
            Stmt::If(_, a, b, _) => cont(a) || b.as_deref().map_or(false, cont),
            Stmt::Switch(_, b, _) => cont(b),
            _ => false,
        }
    }
    if v.iter().any(cont) {
        return None;
    }
    let t = Stmt::Expr(c.clone());
    let u = crate::opt::stmt_first_leaf(&t)?;
    if matches!(&u.kind, ExprKind::Var(y) if vkey(y) == key) {
        Some(key)
    } else {
        None
    }
}
