//! -O 1 and up: a float or double value worked out from locals,
//! parameters and constants alone, the same in two or more statements of
//! a block with none of its variables written between, worked out once
//! into a temporary of its own before the first (NOFCSE).  Learnt from the
//! original's output (FLOAT-NOTES.md, "Float values shared over
//! statements"; probe l78e): `gd[0] = -b; return -b;` sets a frame double
//! to -b and stores and returns it; `gf[0] = -b; gf[1] = -b;` converts
//! once, the float held in RL0; `b * 2.0` twice is one FMULL.  Not one
//! reading a global (`-gx` twice is worked out twice).  Wrong code before
//! (fuzz seed 1579 f5 at -O 4): `gf[k & 3] = -b; return -b;` returned
//! -b copied from the parameter straight into the result, which the
//! caller places over the arguments, two bytes above b: the copy ran
//! over its own source.  The original, sharing -b, never does.

use crate::ast::*;

/// A variable this may read: a local or parameter, not volatile, its
/// address not taken.
fn plain_var(v: &VarRef) -> bool {
    let b = v.borrow();
    !b.global && matches!(b.storage, Storage::Auto | Storage::Register) && !b.addr_taken && b.ty.q & Q_VOLATILE == 0
}

/// Made only of plain variables, constants, conversions, negation and
/// the four operations, with at least one operation or conversion; its
/// variables.
fn shape(e: &Expr, vars: &mut Vec<VarRef>) -> bool {
    match &e.kind {
        ExprKind::Var(v) => {
            if !plain_var(v) {
                return false;
            }
            vars.push(v.clone());
            true
        }
        ExprKind::Const(_) | ExprKind::FConst(_) => true,
        ExprKind::Cast(x, _) => shape(x, vars),
        ExprKind::Un(UnOp::Neg, x) => shape(x, vars),
        ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, a, b) => shape(a, vars) && shape(b, vars),
        _ => false,
    }
}

fn worked(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Un(UnOp::Neg, _) | ExprKind::Bin(..) => true,
        ExprKind::Cast(x, _) => x.ty.is_float() != e.ty.is_float() || x.ty.size(&Model::default()) != e.ty.size(&Model::default()) || worked(x),
        _ => false,
    }
}

fn size(e: &Expr) -> usize {
    let mut n = 0;
    walk_expr(e, &mut |_| n += 1);
    n
}

/// The candidates in an expression: (key, size).
fn cands(e: &Expr, out: &mut Vec<(String, usize)>) {
    walk_expr(e, &mut |x| {
        // (doubles only: a float one the original holds in RL0, which
        // our allocator gives no float temporary yet (c3, c6): open)
        if x.ty.is_float() && x.ty.size(&Model::default()) == 8 && worked(x) {
            let mut vs = vec![];
            if shape(x, &mut vs) && !vs.is_empty() {
                out.push((crate::opt::sx(x), size(x)));
            }
        }
    });
}

fn stmt_expr(s: &Stmt) -> Option<&Expr> {
    match s {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => Some(e),
        _ => None,
    }
}

fn stmt_expr_mut(s: &mut Stmt) -> Option<&mut Expr> {
    match s {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => Some(e),
        _ => None,
    }
}

fn writes_any(e: &Expr, vs: &[VarRef]) -> bool {
    let mut w = false;
    walk_expr(e, &mut |y| match &y.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
            let mut l = &**l;
            while let ExprKind::Cast(x, _) = &l.kind {
                l = x;
            }
            if let ExprKind::Var(v) = &l.kind {
                if vs.iter().any(|x| std::rc::Rc::ptr_eq(x, v)) {
                    w = true;
                }
            }
        }
        _ => {}
    });
    w
}

/// Replaces each `key` in e by t; how many.
fn replace(e: &mut Expr, key: &str, t: &Expr) -> usize {
    if e.ty.is_float() && crate::opt::sx(e) == key {
        let line = e.line;
        *e = t.clone();
        e.line = line;
        return 1;
    }
    let mut n = 0;
    match &mut e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            n += replace(a, key, t);
            n += replace(b, key, t);
        }
        ExprKind::Cond(a, b, c) => {
            n += replace(a, key, t);
            n += replace(b, key, t);
            n += replace(c, key, t);
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => n += replace(x, key, t),
        ExprKind::Call(g, args) => {
            n += replace(g, key, t);
            for a in args {
                n += replace(a, key, t);
            }
        }
        ExprKind::Builtin(_, args) => {
            for a in args {
                n += replace(a, key, t);
            }
        }
        _ => {}
    }
    n
}

fn find<'e>(e: &'e Expr, key: &str) -> Option<&'e Expr> {
    let mut hit = None;
    walk_expr(e, &mut |x| {
        if hit.is_none() && x.ty.is_float() && crate::opt::sx(x) == key {
            hit = Some(x as *const Expr);
        }
    });
    hit.map(|p| unsafe { &*p })
}

/// One sharing made in the block, if one can be.
fn once(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) -> bool {
    // (runs of expression statements and returns)
    let mut i = 0;
    while i < v.len() {
        if stmt_expr(&v[i]).is_none() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < v.len() && stmt_expr(&v[j]).is_some() {
            j += 1;
        }
        // (each candidate: the statements it is in)
        let mut cs: Vec<(String, usize)> = vec![];
        for s in &v[i..j] {
            cands(stmt_expr(s).unwrap(), &mut cs);
        }
        cs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        cs.dedup();
        for (key, _) in &cs {
            // (the first statement holding it, then those after while
            // none writes its variables)
            let Some(first) = (i..j).find(|&k| find(stmt_expr(&v[k]).unwrap(), key).is_some()) else { continue };
            let x = find(stmt_expr(&v[first]).unwrap(), key).unwrap().clone();
            let mut vs = vec![];
            shape(&x, &mut vs);
            let mut last = first;
            let mut uses = 1;
            if writes_any(stmt_expr(&v[first]).unwrap(), &vs) {
                continue;
            }
            for k in first + 1..j {
                let e = stmt_expr(&v[k]).unwrap();
                if find(e, key).is_some() {
                    uses += 1;
                    last = k;
                }
                if writes_any(e, &vs) {
                    break;
                }
            }
            if uses < 2 {
                continue;
            }
            let mut t = crate::opt::atemp(&x.ty);
            if let ExprKind::Var(tv) = &t.kind {
                tv.borrow_mut().name = ".fc".into();
                out.push(tv.clone());
            }
            t.line = x.line;
            for k in first..=last {
                replace(stmt_expr_mut(&mut v[k]).unwrap(), key, &t);
            }
            let line = stmt_expr(&v[first]).unwrap().line;
            let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(x.clone())), ty: x.ty.clone(), line };
            v.insert(first, Stmt::Expr(set));
            if std::env::var("DBGFCSE").is_ok() {
                eprintln!("FCSE made {} uses {} stmts {}..={}", key, uses, first, last);
            }
            return true;
        }
        i = j;
    }
    false
}

fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
    if std::env::var("DBGFCSE").is_ok() {
        if let Stmt::Block(v, ..) = s {
            eprintln!("FCSE block {:?}", v.iter().map(|x| match x { Stmt::Expr(_) => "E", Stmt::Return(..) => "R", Stmt::Empty(_) => "_", Stmt::Block(..) => "B", _ => "?" }).collect::<Vec<_>>());
        }
    }
    match s {
        Stmt::Block(v, ..) => {
            v.iter_mut().for_each(|x| go(x, out));
            while once(v, out) {}
        }
        Stmt::If(_, a, b, _) => {
            go(a, out);
            if let Some(b) = b {
                go(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(.., b, _, _, _) => go(b, out),
        _ => {}
    }
}

/// The temporaries made, for the function's locals.
pub fn cse_float(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOFCSE").is_ok() {
        return out;
    }
    if std::env::var("DBGFCSE").is_ok() {
        eprintln!("FCSE in");
        crate::ast::walk_stmt(body, &mut |e| if e.ty.is_float() { let mut vs = vec![]; eprintln!("FCSE e {} worked={} shape={}", crate::opt::sx(e), worked(e), shape(e, &mut vs)); });
    }
    go(body, &mut out);
    out
}
