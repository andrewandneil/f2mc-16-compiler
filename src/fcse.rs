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

/// The value's key: its operations, conversions (to what), variables (by
/// identity) and constants (by value). (opt::sx leaves out a float
/// constant's value: `b * 3.0` and `b * 5.0` were one key, wrong code.)
fn fkey(e: &Expr) -> String {
    let m = Model::default();
    let t = |e: &Expr| format!("{}{}{}", if e.ty.is_float() { 'f' } else { 'i' }, e.ty.size(&m), if e.ty.is_signed() { 's' } else { 'u' });
    match &e.kind {
        ExprKind::Var(v) => format!("v{:p}{}", std::rc::Rc::as_ptr(v), t(e)),
        ExprKind::FConst(x) => format!("k{:x}{}", x.to_bits(), t(e)),
        ExprKind::Const(x) => format!("c{}{}", x, t(e)),
        ExprKind::Cast(x, _) => format!("({}>{})", fkey(x), t(e)),
        ExprKind::Un(UnOp::Neg, x) => format!("(-{}{})", fkey(x), t(e)),
        ExprKind::Bin(o, a, b) => format!("({:?} {} {}{})", o, fkey(a), fkey(b), t(e)),
        _ => format!("?{:p}", e as *const Expr),
    }
}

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
                out.push((fkey(x), size(x)));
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
    if e.ty.is_float() && fkey(e) == key {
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

/// `key` read where e is always worked out whole (not in a `?:`'s arm or
/// the right of `&&` or `||`).
fn always(e: &Expr, key: &str) -> bool {
    if e.ty.is_float() && fkey(e) == key {
        return true;
    }
    match &e.kind {
        ExprKind::Cond(c, ..) => always(c, key),
        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) => always(a, key),
        _ => {
            let mut hit = false;
            walk_children(e, &mut |x| hit |= always(x, key));
            hit
        }
    }
}

fn find<'e>(e: &'e Expr, key: &str) -> Option<&'e Expr> {
    let mut hit = None;
    walk_expr(e, &mut |x| {
        if hit.is_none() && x.ty.is_float() && fkey(x) == key {
            hit = Some(x as *const Expr);
        }
    });
    hit.map(|p| unsafe { &*p })
}

/// `V = E`, E the value whole, V a double variable (a global, or a local
/// whose address is not taken), not volatile.
fn stored_in(s: &Stmt, key: &str) -> Option<VarRef> {
    let Stmt::Expr(e) = s else { return None };
    let ExprKind::Assign(None, l, r) = &e.kind else { return None };
    let ExprKind::Var(v) = &l.kind else { return None };
    {
        let b = v.borrow();
        if b.addr_taken || b.ty.q & Q_VOLATILE != 0 || !b.ty.is_float() || b.ty.size(&Model::default()) != 8 {
            return None;
        }
    }
    (fkey(r) == key).then(|| v.clone())
}

/// Nothing in e that could change `var` before its value is read (in the
/// last statement, only what comes before the read: taken as all of it).
fn keeps(e: &Expr, var: &VarRef, _last: bool) -> bool {
    let mut ok = true;
    walk_expr(e, &mut |y| match &y.kind {
        ExprKind::Call(..) => ok = false,
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
            if !named(l, var) {
                ok = false;
            }
        }
        _ => {}
    });
    ok
}

/// A store to a named object other than var (not through a pointer).
fn named(l: &Expr, var: &VarRef) -> bool {
    let mut l = l;
    loop {
        match &l.kind {
            ExprKind::Var(v) => return !std::rc::Rc::ptr_eq(v, var),
            ExprKind::Member(x, ..) | ExprKind::Cast(x, _) => l = x,
            ExprKind::Deref(x) => match &x.kind {
                ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) if a.ty.is_ptr() => match &a.kind {
                    ExprKind::Addr(y) => l = y,
                    ExprKind::Var(v) if v.borrow().ty.is_array() => return !std::rc::Rc::ptr_eq(v, var),
                    ExprKind::Cast(y, _) if matches!(&y.kind, ExprKind::Var(v) if v.borrow().ty.is_array()) => l = y,
                    _ => return false,
                },
                ExprKind::Addr(y) => l = y,
                _ => return false,
            },
            _ => return false,
        }
    }
}

/// One sharing made in the block, if one can be.
/// A statement of expressions only, passed over (not shared into): a
/// block of them, or an `if` on a constant other than 0 (NOFCPASS; fuzz
/// seed 1740 f3 at -O 4: `(double)a` shared over `if (5.55) { gu = gs.d;
/// }`, a plain term of the chain then).
fn flat(s: &Stmt) -> Option<Vec<&Expr>> {
    if std::env::var("NOFCPASS").is_ok() {
        return None;
    }
    match s {
        Stmt::Expr(e) => Some(vec![e]),
        Stmt::Empty(_) => Some(vec![]),
        Stmt::Block(v, ..) => {
            let mut out = vec![];
            for x in v {
                out.extend(flat(x)?);
            }
            Some(out)
        }
        Stmt::If(c, a, None, _) if matches!(&c.kind, ExprKind::Const(k) if *k != 0) || matches!(&c.kind, ExprKind::FConst(k) if *k != 0.0) => {
            let mut out = vec![c];
            out.extend(flat(a)?);
            Some(out)
        }
        _ => None,
    }
}

/// Its expressions, if one the run takes.
fn run_item(s: &Stmt) -> Option<Vec<&Expr>> {
    match stmt_expr(s) {
        Some(e) => Some(vec![e]),
        None => flat(s),
    }
}

fn once(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) -> bool {
    // (runs of expression statements and returns, and statements of
    // expressions passed over)
    let mut i = 0;
    while i < v.len() {
        if stmt_expr(&v[i]).is_none() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < v.len() && run_item(&v[j]).is_some() {
            j += 1;
        }
        // (each candidate: the statements it is in)
        let mut cs: Vec<(String, usize)> = vec![];
        for s in &v[i..j] {
            if let Some(e) = stmt_expr(s) {
                cands(e, &mut cs);
            }
        }
        cs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        cs.dedup();
        for (key, _) in &cs {
            // (the first statement holding it, then those after while
            // none writes its variables)
            // (from the first statement that always reads it: one read only
            // in a `?:`'s arm or the right of `&&`, `||` is left as it is
            // (NOFCFIRSTA; probe l78k k7, learnt from the original's
            // output: `x2 = k ? b : a;` converts a in its arm, the later
            // statements share theirs))
            let fa = std::env::var("NOFCFIRSTA").is_err();
            let Some(first) = (i..j).find(|&k| stmt_expr(&v[k]).map_or(false, |e| if fa { always(e, key) } else { find(e, key).is_some() })) else { continue };
            let x = find(stmt_expr(&v[first]).unwrap(), key).unwrap().clone();
            let mut vs = vec![];
            shape(&x, &mut vs);
            let mut last = first;
            let mut uses = 1;
            if writes_any(stmt_expr(&v[first]).unwrap(), &vs) {
                continue;
            }
            for k in first + 1..j {
                let Some(e) = stmt_expr(&v[k]) else {
                    // (passed over: none of its variables written there)
                    if run_item(&v[k]).unwrap().iter().any(|e| writes_any(e, &vs)) {
                        break;
                    }
                    continue;
                };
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
            // (the first statement storing the value whole in a double
            // variable, not read through a pointer, nothing between that
            // could change it: the later ones read the variable (NOFCVAR;
            // probe l78g e1, e2, e4, e7, e8; a call between, e3, or an
            // element or member, e5, e6: a temporary))
            if std::env::var("NOFCVAR").is_err() {
                if let Some(var) = stored_in(&v[first], key) {
                    if (first + 1..=last).all(|k| run_item(&v[k]).unwrap().iter().all(|e| keeps(e, &var, k == last))) {
                        let mut t = Expr { kind: ExprKind::Var(var.clone()), ty: x.ty.clone(), line: x.line };
                        t.ty.q &= !Q_VOLATILE;
                        for k in first + 1..=last {
                            if let Some(e) = stmt_expr_mut(&mut v[k]) {
                                replace(e, key, &t);
                            }
                        }
                        return true;
                    }
                }
            }
            let mut t = crate::opt::atemp(&x.ty);
            if let ExprKind::Var(tv) = &t.kind {
                tv.borrow_mut().name = ".fc".into();
                out.push(tv.clone());
            }
            t.line = x.line;
            // (the variable stored again before anything else could read it
            // (no call, no store through a pointer): the first store dropped,
            // the variable's reads up to there the temporary's (NOFCDEAD;
            // probe l78g e9, `gd = b * b; gd = gd + 1.0;`))
            let mut dead = None;
            if std::env::var("NOFCDEAD").is_err() {
                if let Some(var) = stored_in(&v[first], key) {
                    let is_v = |l: &Expr| matches!(&l.kind, ExprKind::Var(w) if std::rc::Rc::ptr_eq(w, &var));
                    if let Some(k0) = (first + 1..j).find(|&k| matches!(stmt_expr(&v[k]).map(|e| &e.kind), Some(ExprKind::Assign(o, l, _)) if is_v(l) && matches!(o, None | Some(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)))) {
                        // (no statement passed over between: its reads of
                        // the variable would not be the temporary's)
                        let ok = (first + 1..k0).all(|k| stmt_expr(&v[k]).map_or(false, |e| keeps(e, &var, false))) && matches!(&stmt_expr(&v[k0]).unwrap().kind, ExprKind::Assign(_, _, r) if keeps(r, &var, false)) && matches!(v[k0], Stmt::Expr(_));
                        if ok {
                            dead = Some((var.clone(), k0));
                        }
                    }
                }
            }
            let mut n_first = 0;
            for k in first..=last {
                if let Some(e) = stmt_expr_mut(&mut v[k]) {
                    let n = replace(e, key, &t);
                    if k == first {
                        n_first = n;
                    }
                }
            }
            if let Some((ref var, k0)) = dead {
                let vk = Expr { kind: ExprKind::Var(var.clone()), ty: x.ty.clone(), line: x.line };
                let vkey = fkey(&vk);
                for k in first + 1..=k0 {
                    let e = stmt_expr_mut(&mut v[k]).unwrap();
                    if k == k0 {
                        if let ExprKind::Assign(o, _, r) = &mut e.kind {
                            replace(r, &vkey, &t);
                            // (`V op= R`: `V = t op R`)
                            if let Some(op) = o.take() {
                                let rr = std::mem::replace(&mut **r, t.clone());
                                **r = Expr { kind: ExprKind::Bin(op, Box::new(t.clone()), Box::new(rr)), ty: x.ty.clone(), line: x.line };
                            }
                        }
                    } else {
                        replace(e, &vkey, &t);
                    }
                }
            }
            let line = stmt_expr(&v[first]).unwrap().line;
            let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(x.clone())), ty: x.ty.clone(), line };
            if dead.is_some() {
                if std::env::var("DBGFCSE").is_ok() {
                    eprintln!("FCSE dead {} uses {} stmts {}..={}", key, uses, first, last);
                }
                // (the store gone: the statement is the temporary's)
                v[first] = Stmt::Expr(set);
                return true;
            }
            // (set where it is first read, its value stored and pushed
            // back (NOFCINPLACE; gold probe l78j j3, j4: `t = E` before the
            // statement kept E on the stack, the original stores it in
            // place); before the statement when read twice there)
            // (not when that read may not be made: in a `?:`'s arm or the
            // right of `&&` or `||` (NOFCINCOND; wrong code before: fuzz
            // seed 1851 f4 at -O 4, `float x2 = k ? b : a;` set the
            // temporary in its second arm only, the later reads of
            // `(double)a` reading it unset))
            if n_first == 1 && std::env::var("NOFCINPLACE").is_err() && (std::env::var("NOFCINCOND").is_ok() || always(stmt_expr(&v[first]).unwrap(), &fkey(&t))) {
                let tk = fkey(&t);
                replace(stmt_expr_mut(&mut v[first]).unwrap(), &tk, &set);
            } else {
                v.insert(first, Stmt::Expr(set));
            }
            if std::env::var("DBGFCSE").is_ok() {
                eprintln!("FCSE made {} uses {} stmts {}..={}", key, uses, first, last);
            }
            return true;
        }
        i = j;
    }
    false
}

const MARK_B: u32 = u32::MAX - 0x46;
const MARK_E: u32 = u32::MAX - 0x45;

fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
    if std::env::var("DBGFCSE").is_ok() {
        if let Stmt::Block(v, ..) = s {
            eprintln!("FCSE block {:?}", v.iter().map(|x| match x { Stmt::Expr(_) => "E", Stmt::Return(..) => "R", Stmt::Empty(_) => "_", Stmt::Block(..) => "B", _ => "?" }).collect::<Vec<_>>());
        }
    }
    match s {
        Stmt::Block(v, ..) => {
            // (a block of expressions alone, an unrolled loop's: shared
            // into and across, as one list, the block put back after
            // (NOFCSPLICE; fuzz seed 1932 f4 at -O 3: `-b` read in the
            // unrolled loop and returned after a call; the original makes
            // it once, our direct `return -b` copied over its own source))
            let sp = std::env::var("NOFCSPLICE").is_err();
            let mut lines = vec![];
            if sp {
                let mut w = Vec::with_capacity(v.len());
                for x in std::mem::take(v) {
                    match x {
                        Stmt::Block(b, l1, l2) if !b.is_empty() && b.iter().all(|y| matches!(y, Stmt::Expr(_) | Stmt::Empty(_))) => {
                            lines.push((l1, l2));
                            w.push(Stmt::Empty(MARK_B));
                            w.extend(b);
                            w.push(Stmt::Empty(MARK_E));
                        }
                        x => w.push(x),
                    }
                }
                *v = w;
            }
            v.iter_mut().for_each(|x| go(x, out));
            while once(v, out) {}
            if sp && !lines.is_empty() {
                let mut w = Vec::with_capacity(v.len());
                let mut cur: Option<Vec<Stmt>> = None;
                let mut li = lines.into_iter();
                for x in std::mem::take(v) {
                    match x {
                        Stmt::Empty(MARK_B) => cur = Some(vec![]),
                        Stmt::Empty(MARK_E) => {
                            let (l1, l2) = li.next().unwrap();
                            w.push(Stmt::Block(cur.take().unwrap(), l1, l2));
                        }
                        x => match &mut cur {
                            Some(c) => c.push(x),
                            None => w.push(x),
                        },
                    }
                }
                *v = w;
            }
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

thread_local! {
    /// The temporaries made in the function being compiled.
    static TEMPS: std::cell::RefCell<Vec<VarRef>> = const { std::cell::RefCell::new(vec![]) };
}

/// Run in optimize, before -O 4 reorders chains (the original shares the
/// value first: probe l78g ea, `a / (b * b) / a` after `gd = b * b` is
/// `(a / a) / gd`).
pub fn early(body: &mut Stmt) {
    let a = assigned_in(body);
    EMBED.with(|x| *x.borrow_mut() = a);
    let t = if crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 { cse_float(body) } else { vec![] };
    TEMPS.with(|x| *x.borrow_mut() = t);
}

thread_local! {
    /// The float and double locals assigned within an expression.
    static EMBED: std::cell::RefCell<std::collections::HashSet<*const std::cell::RefCell<Var>>> = std::cell::RefCell::new(Default::default());
}

/// A float or double local assigned within an expression, its value used:
/// named in the frame at 0 (NOFEMBSYM; gold u18 z1-z5, probe l78j j7).
pub fn embedded(v: *const std::cell::RefCell<Var>) -> bool {
    std::env::var("NOFEMBSYM").is_err() && EMBED.with(|x| x.borrow().contains(&v))
}

fn assigned_in(body: &Stmt) -> std::collections::HashSet<*const std::cell::RefCell<Var>> {
    // (the expressions whose value is not used: statements, a for's first
    // and third, a comma's left)
    fn roots(s: &Stmt, d: &mut std::collections::HashSet<*const Expr>) {
        match s {
            Stmt::Expr(e) => {
                d.insert(e as *const Expr);
            }
            Stmt::Block(v, ..) => v.iter().for_each(|x| roots(x, d)),
            Stmt::If(_, a, b, _) => {
                roots(a, d);
                if let Some(b) = b {
                    roots(b, d);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => roots(b, d),
            Stmt::For(i, _, st, b, ..) => {
                for e in [i, st].into_iter().flatten() {
                    d.insert(e as *const Expr);
                }
                roots(b, d);
            }
            _ => {}
        }
    }
    let mut d = std::collections::HashSet::new();
    roots(body, &mut d);
    walk_stmt(body, &mut |e| {
        if let ExprKind::Comma(a, _) = &e.kind {
            d.insert(&**a as *const Expr);
        }
    });
    let mut out = std::collections::HashSet::new();
    walk_stmt(body, &mut |e| {
        if let ExprKind::Assign(_, l, _) = &e.kind {
            if let ExprKind::Var(v) = &l.kind {
                if !d.contains(&(e as *const Expr)) && v.borrow().ty.is_float() {
                    out.insert(std::rc::Rc::as_ptr(v));
                }
            }
        }
    });
    out
}

/// The temporaries early made, for the function's locals.
/// (the latest made first, nearest the frame link: two shared values
/// `-b` and a product of it, `-b` at @RW3-16 (NOFCTREV; fuzz seed 1932
/// f4 at -O 3))
pub fn temps() -> Vec<VarRef> {
    let mut v = TEMPS.with(|x| x.borrow().clone());
    if std::env::var("NOFCTREV").is_err() {
        v.reverse();
    }
    v
}

/// The temporaries made, for the function's locals.
fn cse_float(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOFCSE").is_ok() {
        return out;
    }
    if std::env::var("DBGFCSE").is_ok() {
        eprintln!("FCSE in");
        crate::ast::walk_stmt(body, &mut |e| if e.ty.is_float() { let mut vs = vec![]; eprintln!("FCSE e {} worked={} shape={}", fkey(e), worked(e), shape(e, &mut vs)); });
    }
    go(body, &mut out);
    out
}
