//! -O 4 and -K SIZE/SPEED: chains of float or double `*` `/` (or `+` `-`)
//! reordered as the original reorders them (NOFREASSOC).
//!
//! Worked out from the original's output on probes (wc ra, rb, rc, rd; fuzz
//! seeds 446-458 and 506-526 at -O 4 and -K SPEED, where the order changed
//! the last bit of results):
//! - `(A op1 B) op2 C`, B and C not part of the chain: `pair(A, C, op2) op1
//!   B`, where `pair` of a plain A is `C op2 A` for `*` and `+`, `A op2 C`
//!   for `/` and `-`; of a chain `P opA y`: `(C opA y) op2 P` for `*` `+`,
//!   `(y op2 C) opA P` for `/` `-` when opA is `*` or `+`. P's terms are
//!   then applied in order. So `(x * y) / z` is `(x / z) * y`, `((a * b) *
//!   c) * d` is `((d * b) * a) * c`.
//! - `x op1 (y op2 z)`, all plain: `(y op1 x) op2 z` for `*` `+`, `(x op1
//!   y) op2' z` for `/` `-` (op2' the inverse of op2).
//! - `(a op b) op (c op d)` on `*` (or `+`) alone, all plain: `((b op a) op
//!   c) op d`.
//! - A commutative pair, one side worked out by a call and not the other:
//!   the worked-out one on the right first (`((double)k * b) / 3.0` as
//!   `(b / 3.0) * (double)k`).
//! Other shapes are left alone.
use crate::ast::{BinOp, Expr, ExprKind, Stmt};

fn fam(op: BinOp) -> Option<bool> {
    match op {
        BinOp::Mul | BinOp::Div => Some(true),
        BinOp::Add | BinOp::Sub => Some(false),
        _ => None,
    }
}

/// The sign of a term under `a`, as the second operand of `b`.
fn compose(a: BinOp, b: BinOp) -> BinOp {
    let neg = comm(a) != comm(b);
    match (a, neg) {
        (BinOp::Mul | BinOp::Div, false) => BinOp::Mul,
        (BinOp::Mul | BinOp::Div, true) => BinOp::Div,
        (_, false) => BinOp::Add,
        (_, true) => BinOp::Sub,
    }
}

fn comm(op: BinOp) -> bool {
    matches!(op, BinOp::Mul | BinOp::Add)
}

fn inv(op: BinOp) -> BinOp {
    match op {
        BinOp::Mul => BinOp::Div,
        BinOp::Div => BinOp::Mul,
        BinOp::Add => BinOp::Sub,
        _ => BinOp::Add,
    }
}

/// A node of the chain: a float operation of the family, of type `ty`.
fn link<'a>(e: &'a Expr, f: bool, ty: &Expr) -> Option<(BinOp, &'a Expr, &'a Expr)> {
    let e = peel(e);
    match &e.kind {
        ExprKind::Bin(op, a, b) if fam(*op) == Some(f) && same_ty(e, ty) => Some((*op, a, b)),
        _ => None,
    }
}

/// A cast to the type it already has (`(double)(b * g)`) is no barrier.
fn peel(mut e: &Expr) -> &Expr {
    while let ExprKind::Cast(x, _) = &e.kind {
        if !same_ty(x, e) {
            break;
        }
        e = x;
    }
    e
}

/// `acc op h`, h the chain's last term. A worked-out double h of a
/// commutative op goes on the left, so that it is worked out first into a
/// slot, as the original does (probes l35 n7, l32_rf h3).
fn last(op: BinOp, acc: Expr, h: &Expr, top: &Expr) -> Expr {
    if comm(op) && heavy(h) && top.ty.size(&crate::ast::Model::default()) == 8 && std::env::var("NOFHOIST").is_err() {
        HOISTED.with(|g| g.borrow_mut().push((top.line, h.clone())));
        bin(op, h.clone(), acc, top)
    } else {
        bin(op, acc, h.clone(), top)
    }
}

fn kval(e: &Expr) -> Option<f64> {
    match peel_any(e).kind {
        ExprKind::FConst(v) => Some(v),
        ExprKind::Const(i) => Some(i as f64),
        _ => None,
    }
}

fn peel_any(mut e: &Expr) -> &Expr {
    while let ExprKind::Cast(x, _) = &e.kind {
        e = x;
    }
    e
}

/// Two constants the reordering made the operands of one operation:
/// folded, as the original folds them (`((x * 3.0) * y) * 5.0` is
/// `(x * 15.0) * y`; NOFRFOLD; probe l38 c4, c5, l37 u1, u3, u6).
fn fold(e: &mut Expr) {
    if let ExprKind::Bin(op, a, b) = &mut e.kind {
        fold(a);
        fold(b);
        if let (Some(x), Some(y)) = (kval(a), kval(b)) {
            let single = e.ty.size(&crate::ast::Model::default()) == 4;
            let v = match op {
                BinOp::Mul => x * y,
                BinOp::Div => x / y,
                BinOp::Add => x + y,
                _ => x - y,
            };
            let v = if single {
                let (x, y) = (x as f32, y as f32);
                (match op {
                    BinOp::Mul => x * y,
                    BinOp::Div => x / y,
                    BinOp::Add => x + y,
                    _ => x - y,
                }) as f64
            } else {
                v
            };
            if v.is_finite() {
                e.kind = ExprKind::FConst(v);
            }
        }
    }
}

fn konst(e: &Expr) -> bool {
    let mut x = e;
    while let ExprKind::Cast(y, _) = &x.kind {
        x = y;
    }
    matches!(x.kind, ExprKind::FConst(_) | ExprKind::Const(_))
}

fn same_ty(a: &Expr, b: &Expr) -> bool {
    let m = crate::ast::Model::default();
    a.ty.is_float() && b.ty.is_float() && a.ty.size(&m) == b.ty.size(&m)
}

fn bin(op: BinOp, a: Expr, b: Expr, like: &Expr) -> Expr {
    Expr { kind: ExprKind::Bin(op, Box::new(a), Box::new(b)), ty: like.ty.clone(), line: like.line }
}

/// Not a plain variable or a constant: an array element, `*p`, a member,
/// a conversion, a call (the original works these out first and applies
/// them last; probes rf, rh).
/// A variable set in the function from a value worked out (`c = 3.0 *
/// a;`, `c = f();`) is worked out too: the original keeps a chain that
/// reads it twice as written (`c - (c - a)`, Dekker's split; wrong code
/// before, made `(c - c) + a`), and applies it last when it reads it once
/// (`a - (c - a)` is `(a + a) - c`) (NOFRCOMP; mrc-rtl
/// double-reassoc-local-O4, gold b4/pv).
fn heavy(e: &Expr) -> bool {
    base_heavy(e) || matches!(&peel(e).kind, ExprKind::Var(v) if COMPUTED.with(|c| c.borrow().contains(&std::rc::Rc::as_ptr(v))))
}

fn base_heavy(e: &Expr) -> bool {
    !matches!(peel(e).kind, ExprKind::Var(..) | ExprKind::FConst(_) | ExprKind::Const(_))
}

/// A variable or a constant (a leaf the chain reads in place).
pub(crate) fn plain(e: &Expr) -> bool {
    !base_heavy(e)
}

type VPtr = *const std::cell::RefCell<crate::ast::Var>;

thread_local! {
    /// the function's variables set from a worked-out value (heavy)
    static COMPUTED: std::cell::RefCell<std::collections::HashSet<VPtr>> = std::cell::RefCell::new(Default::default());
}

/// `x - x`, x the same plain variable or constant: 0.0, as the original
/// folds it (`c - (c - a)` of parameters is `a + 0.0`; an infinite or NaN
/// x gives a, not NaN: ORIGINAL-BUGS; NOFRSELF0; gold b4/pv g, k, q1, p4,
/// p6).
fn self_zero(e: &mut Expr) {
    if let ExprKind::Bin(_, a, b) = &mut e.kind {
        self_zero(a);
        self_zero(b);
    }
    let z = match &e.kind {
        ExprKind::Bin(BinOp::Sub, a, b) => {
            let (a, b) = (peel(a), peel(b));
            match (&a.kind, &b.kind) {
                (ExprKind::Var(x), ExprKind::Var(y)) => std::rc::Rc::ptr_eq(x, y) && x.borrow().ty.q & crate::ast::Q_VOLATILE == 0 && !heavy(a),
                _ => false,
            }
        }
        _ => false,
    };
    if z {
        e.kind = ExprKind::FConst(0.0);
    }
}

fn zero(e: &Expr) -> bool {
    matches!(peel(e).kind, ExprKind::FConst(v) if v == 0.0) || matches!(peel(e).kind, ExprKind::Const(0))
}

/// Any leaf of the chain at e worked out by a conversion or a call.
fn hv(e: &Expr, f: bool, top: &Expr) -> bool {
    match link(e, f, top) {
        Some((_, a, b)) => hv(a, f, top) || hv(b, f, top),
        None => heavy(e),
    }
}

/// `x op P`, P's chain applied term by term: `(x op P1) opP P2`.
fn append(x: Expr, op: BinOp, p: &Expr, f: bool, top: &Expr) -> Expr {
    match link(p, f, top) {
        Some((opp, p1, p2)) => {
            let inner = append(x, op, p1, f, top);
            // x op (p1 opp p2) = (x op p1) opp' p2: op commutative here
            bin(opp, inner, p2.clone(), top)
        }
        None => bin(op, x, p.clone(), top),
    }
}

fn pair(a: &Expr, c: &Expr, op2: BinOp, f: bool, top: &Expr) -> Option<Expr> {
    match link(a, f, top) {
        // (a constant kept on the right)
        None => Some(if comm(op2) && !konst(c) { bin(op2, c.clone(), a.clone(), top) } else { bin(op2, a.clone(), c.clone(), top) }),
        Some((opa, p, y)) => {
            if link(y, f, top).is_some() {
                return None;
            }
            if comm(op2) {
                Some(append(bin(opa, c.clone(), y.clone(), top), op2, p, f, top))
            } else if comm(opa) {
                Some(append(bin(op2, y.clone(), c.clone(), top), opa, p, f, top))
            } else {
                None
            }
        }
    }
}

/// A chain of one commutative op over plain variables and constants only,
/// of any shape: the original's order (NOFRTREE; probes l42-l46, all 195
/// shapes and namings of three to six variables; l41 g5 with constants).
/// With `h` of a leaf the leaf, of a pair of leaves the two in order, of a
/// leaf and a chain `rev(h(chain)) ++ [leaf]`, and otherwise `rev(h(r)) ++
/// rev(h(l))`, the terms are `rev(h(e))`, the first two of them then put
/// latest-declared first. A constant among the first two: left to the
/// rules below (not probed; NOFRTREEK keeps constants out altogether).
fn tree(e: &Expr, op: BinOp, f: bool) -> Option<Expr> {
    // (each leaf with its sign: false when it divides or is subtracted)
    fn h<'a>(e: &'a Expr, op: BinOp, f: bool, s: bool, top: &Expr, out: &mut Vec<(&'a Expr, bool)>) -> bool {
        match link(e, f, top) {
            Some((o, a, b)) => {
                if o != op && (!mixed(f) || fam(o) != fam(op)) {
                    return false;
                }
                let sb = if comm(o) { s } else { !s };
                let la = link(a, f, top).is_none();
                let lb = link(b, f, top).is_none();
                if la && lb {
                    if !leaf(a) || !leaf(b) {
                        return false;
                    }
                    out.push((a, s));
                    out.push((b, sb));
                    return true;
                }
                // (a leaf last; otherwise the right side first)
                let (p, q) = if lb { ((a, s), (b, sb)) } else { ((b, sb), (a, s)) };
                for (x, sx) in [p, q] {
                    let mut y = vec![];
                    if !h(x, op, f, sx, top, &mut y) {
                        return false;
                    }
                    out.extend(y.into_iter().rev());
                }
                true
            }
            None => {
                out.push((e, s));
                leaf(e)
            }
        }
    }
    // (`*` with `/`, `+` with `-` (NOFRTREEDIV, NOFRTREESUB; probes l51,
    // l52: all 41 shapes of three and four terms each))
    fn mixed(f: bool) -> bool {
        std::env::var(if f { "NOFRTREEDIV" } else { "NOFRTREESUB" }).is_err()
    }
    fn var(e: &Expr) -> bool {
        // (not a variable set from a worked-out value, which the original
        // treats as worked out (NOFRCOMP))
        matches!(peel(e).kind, ExprKind::Var(..)) && !heavy(e) || std::env::var("NOFRTREEK").is_err() && kval(e).is_some()
    }
    // (a worked-out leaf too: made first, applied after the plain ones
    // (NOFRTREEH; probe l54))
    fn leaf(e: &Expr) -> bool {
        var(e) || std::env::var("NOFRTREEH").is_err() && dbl_leaf(e)
    }
    fn dbl_leaf(e: &Expr) -> bool {
        heavy(e) && kval(e).is_none() && match &peel(e).kind {
            ExprKind::Deref(..) | ExprKind::Member(..) | ExprKind::Var(..) => true,
            // (a float or integer lvalue converted (NOFRTREEHC))
            _ => std::env::var("NOFRTREEHC").is_err() && matches!(&e.kind, ExprKind::Cast(x, _) if !(x.ty.is_float() && x.ty.size(&crate::ast::Model::default()) == 8) && matches!(x.kind, ExprKind::Deref(..) | ExprKind::Member(..) | ExprKind::Var(..)))
                // (an operation of the other family, double, of plain
                // objects (NOFRTREEHB; probe l60 a2, fuzz seed 958))
                || std::env::var("NOFRTREEHB").is_err() && e.ty.size(&crate::ast::Model::default()) == 8 && matches!(&peel(e).kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, x, y) if arith(x) && arith(y))
                // (a ?: of doubles, made first into its slot (NOFRTREEHQ;
                // probe r33a f, g; fuzz seed 1694 f3 at -K SPEED))
                || std::env::var("NOFRTREEHQ").is_err() && e.ty.size(&crate::ast::Model::default()) == 8 && matches!(&peel(e).kind, ExprKind::Cond(..))
                // (a float operation of plain objects converted to double
                // (NOFRTREEHF; probe l78f w1-w3, fuzz seed 1582 f4))
                || std::env::var("NOFRTREEHF").is_err() && e.ty.size(&crate::ast::Model::default()) == 8 && matches!(&e.kind, ExprKind::Cast(x, _) if x.ty.is_float() && x.ty.size(&crate::ast::Model::default()) == 4 && matches!(&x.kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, p, q) if arith(p) && arith(q))),
        }
    }
    fn simple(e: &Expr) -> bool {
        let x = peel(e);
        matches!(x.kind, ExprKind::Var(..) | ExprKind::FConst(_) | ExprKind::Const(_) | ExprKind::Member(..) | ExprKind::Deref(..))
            || matches!(&x.kind, ExprKind::Cast(y, _) if matches!(peel(y).kind, ExprKind::Var(..) | ExprKind::Member(..) | ExprKind::Deref(..)))
            // (converted twice: `(double)(float)gul` (NOFRSIMPLE2; fuzz seed
            // 1847 f2 at -O 4, a different last bit))
            || std::env::var("NOFRSIMPLE2").is_err() && matches!(&x.kind, ExprKind::Cast(..)) && {
                let mut y = x;
                while let ExprKind::Cast(z, _) = &y.kind {
                    y = peel(z);
                }
                matches!(y.kind, ExprKind::Var(..) | ExprKind::Member(..) | ExprKind::Deref(..))
            }
    }
    // (plain objects, or operations of them at any depth (probe t8);
    // NOFROPDEEP: one level)
    fn arith(e: &Expr) -> bool {
        simple(e) || std::env::var("NOFROPDEEP").is_err() && matches!(&peel(e).kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, x, y) if arith(x) && arith(y))
    }
    fn key(e: &Expr) -> u32 {
        match &peel(e).kind {
            ExprKind::Var(v) => v.borrow().id,
            _ => 0,
        }
    }
    let k = |x: &(&Expr, bool)| kval(x.0).is_some();
    let mut v = vec![];
    if !(comm(op) || mixed(f)) || !h(e, op, f, true, e, &mut v) || v.len() < 3 {
        return None;
    }
    v.reverse();
    // (worked-out leaves: the plain terms ordered alone, then the
    // worked-out ones applied last, in reverse order, each on the left so
    // that it is made first into a slot (probe l54: with two plain leaves
    // or more; fewer: left to the other rules))
    let hv: Vec<(&Expr, bool)> = v.iter().filter(|x| !var(x.0)).cloned().collect();
    if !hv.is_empty() {
        // (with `/` and `-` too, and on floats, one worked-out leaf (NOFRTREEHX;
        // probe l58, fuzz seed 879 f1 at -O 4))
        let dbl8 = e.ty.size(&crate::ast::Model::default()) == 8;
        if std::env::var("NOFRTREEHX").is_ok() && (!comm(op) || v.iter().any(|x| !x.1) || !dbl8) {
            return None;
        }
        // (two or more with `/` or `-`: not under a compound assignment
        // (probe s14_pend h5; wc3 a1, a6: elsewhere as for `*` alone))
        let nh = v.iter().filter(|x| !var(x.0)).count();
        if std::env::var("NOFROPLEAF").is_err() {
            // (leaves worked out only by operations, fewer than three plain
            // ones: left as written; three or more: reordered (probe l64
            // m1-m6, m13, m23-m26, m31, m43, m46; m57-m59))
            let ops = v.iter().filter(|x| !var(x.0)).all(|x| matches!(peel(x.0).kind, ExprKind::Bin(..)));
            // (a copy of an element read twice in the expression counts as
            // neither: `(d - gd[1] / d) - (gd[1] + c)` left as written
            // (NOFROPDUP; probe l65 q11))
            // (read again inside an operation leaf, not only as another
            // term of the chain: q24 is reordered)
            let isdup = |x: &Expr| std::env::var("NOFROPDUP").is_err() && e.ty.size(&crate::ast::Model::default()) == 8 && matches!(peel(x).kind, ExprKind::Deref(..) | ExprKind::Member(..)) && {
                let s = crate::opt::sx(peel(x));
                let mut c = 0;
                for o in v.iter().filter(|o| matches!(peel(o.0).kind, ExprKind::Bin(..))) {
                    crate::ast::walk_expr(o.0, &mut |y| if matches!(y.kind, ExprKind::Deref(..) | ExprKind::Member(..)) && crate::opt::sx(y) == s { c += 1; });
                }
                c >= 1
            };
            let ops2 = v.iter().filter(|x| !var(x.0) && !isdup(x.0)).all(|x| matches!(peel(x.0).kind, ExprKind::Bin(..)));
            let nd = v.iter().filter(|x| !var(x.0) && isdup(x.0)).count();
            if nh >= 1 && ops && v.len() - nh < 3 || nd >= 1 && nh > nd && ops2 && v.len() - nh < 3 {
                return None;
            }
        } else if nh == 1 && v.len() < 4 && comm(op) && v.iter().all(|x| x.1) && v.iter().any(|x| !var(x.0) && matches!(peel(x.0).kind, ExprKind::Bin(..))) {
            return None;
        }
        let signed = !comm(op) || v.iter().any(|x| !x.1);
        if nh > 1 && (!dbl8 || signed && (CMPD.with(|c| c.get()) || std::env::var("NOFRTREEHS2").is_ok())) {
            return None;
        }
        v.retain(|x| var(x.0));
        if v.len() < 2 {
            // (a worked-out leaf times a chain: just swapped, the chain
            // first (probe l54 t10, t11))
            if let Some((o, a, b)) = link(e, f, e) {
                // (a copy only: a conversion is made first into a slot
                // (probe l32_re e7))
                if comm(o) && link(a, f, e).is_none() && dbl_leaf(a) && !matches!(a.kind, ExprKind::Cast(..)) && link(b, f, e).is_some() {
                    // (an operation, double: copied first into its slot
                    // (NOFROPSWAPH; probe l65 q43))
                    if std::env::var("NOFROPSWAPH").is_err() && matches!(peel(a).kind, ExprKind::Bin(..)) && e.ty.size(&crate::ast::Model::default()) == 8 {
                        HGROUPS.with(|g| g.borrow_mut().push((e.line, vec![a.clone()])));
                    }
                    return Some(bin(o, b.clone(), a.clone(), e));
                }
            }
            return None;
        }
    }
    // (all constants: folded elsewhere; a constant among the first two:
    // folded with the other if that is one too, then moved right (fold,
    // reswap), as the original does (probe l50 m1, m2, l38))
    if v.iter().all(k) || std::env::var("FRTREEK0").is_ok() && (k(&v[0]) || k(&v[1])) {
        return None;
    }
    let (pos, neg) = if f { (BinOp::Mul, BinOp::Div) } else { (BinOp::Add, BinOp::Sub) };
    let apply = |x: Expr, y: &(&Expr, bool)| bin(if y.1 { pos } else { neg }, x, y.0.clone(), e);
    // (led by terms that divide: those multiplied together, the first
    // that multiplies divided by them; one alone: just the two swapped)
    let n = v.iter().take_while(|x| !x.1).count();
    if n == v.len() {
        // (all the plain ones divide, one worked-out leaf multiplies,
        // double: the leaf copied first into a slot, divided by the
        // divisors' product, its first pair latest-declared first
        // (NOFRDIVALL; probe l65 q48))
        if std::env::var("NOFRDIVALL").is_err() && f && n >= 2 && hv.len() == 1 && hv[0].1 && e.ty.size(&crate::ast::Model::default()) == 8 && !v.iter().any(k) {
            let mut d: Vec<(&Expr, bool)> = v.iter().map(|x| (x.0, true)).collect();
            if key(d[1].0) > key(d[0].0) {
                d.swap(0, 1);
            }
            let mut den = apply(d[0].0.clone(), &d[1]);
            for y in &d[2..] {
                den = apply(den, y);
            }
            let mut y = hv[0].0.clone();
            kswap_pairs(&mut y);
            HGROUPS.with(|g| g.borrow_mut().push((e.line, vec![y])));
            return Some(bin(neg, hv[0].0.clone(), den, e));
        }
        // (the same with constants among the divisors and worked-out
        // divisors too: all the worked-out leaves made first into slots in
        // source order; the plain divisors' product (a constant moved
        // right later) times those inside the right of a `/`, the
        // dividend divided by it, then divided by those that divide on
        // the chain's left spine (NOFRDIVALL2; probe l78f w1-wc, fuzz seed
        // 1582 f4 at -O 4))
        if std::env::var("NOFRDIVALL2").is_err() && f && n >= 2 && hv.len() >= 2 - usize::from(v.iter().any(k)) && hv.iter().filter(|x| x.1).count() == 1 && e.ty.size(&crate::ast::Model::default()) == 8 && !CMPD.with(|c| c.get()) {
            let mut spine = vec![];
            let mut cur = e;
            while let Some((_, a, b)) = link(cur, f, e) {
                if link(b, f, e).is_none() {
                    spine.push(b as *const Expr);
                }
                cur = a;
            }
            let mut d: Vec<(&Expr, bool)> = v.iter().map(|x| (x.0, true)).collect();
            if !k(&d[0]) && !k(&d[1]) && key(d[1].0) > key(d[0].0) {
                d.swap(0, 1);
            }
            let mut den = apply(d[0].0.clone(), &d[1]);
            for y in &d[2..] {
                den = apply(den, y);
            }
            // (the divisors on the spine in source order, a product
            // group (the right of a `/` a chain) as itself: a worked-out
            // one followed by a group, or after a plain one and not
            // last, is multiplied in too (NOFRDIVSEQ; gold u26 q2-q9, p1:
            // `gc / (double)gs.i / (b * gx)` is `gc / ((b * gx) *
            // gs.i)`, `gc / b / gs.i / gx` is `gc / ((b * gx) * gs.i)`;
            // fuzz seed 1939 f0 at -O 4, a different last bit))
            let mut seq: Vec<&Expr> = vec![];
            let mut cur2 = e;
            while let Some((_, a, b)) = link(cur2, f, e) {
                seq.push(b);
                cur2 = a;
            }
            seq.reverse();
            let hvp = |x: &Expr| hv.iter().any(|h| std::ptr::eq(h.0, x));
            let grp = |x: &Expr| link(x, f, e).is_some();
            let dseq = std::env::var("NOFRDIVSEQ").is_err();
            let mult_in = |y: &Expr| {
                let Some(i) = seq.iter().position(|q| std::ptr::eq(*q, y)) else { return false };
                let next_grp = seq.get(i + 1).map_or(false, |q| grp(q));
                let prev_plain = i > 0 && !grp(seq[i - 1]) && !hvp(seq[i - 1]);
                next_grp || prev_plain && i + 1 < seq.len()
            };
            let direct = |y: &(&Expr, bool)| spine.iter().any(|p| std::ptr::eq(*p, y.0)) && !(dseq && mult_in(y.0));
            for y in hv.iter().rev().filter(|y| !y.1 && !direct(y)) {
                den = apply(den, &(y.0, true));
            }
            let num = hv.iter().find(|y| y.1).unwrap();
            let mut x = bin(neg, num.0.clone(), den, e);
            for y in hv.iter().rev().filter(|y| !y.1 && direct(y)) {
                x = apply(x, y);
            }
            fn src<'a>(x: &'a Expr, f: bool, top: &Expr, out: &mut Vec<&'a Expr>) {
                match link(x, f, top) {
                    Some((_, a, b)) => {
                        src(a, f, top, out);
                        src(b, f, top, out);
                    }
                    None => out.push(x),
                }
            }
            let mut all = vec![];
            src(e, f, e, &mut all);
            let mut items: Vec<Expr> = all.iter().filter(|y| hv.iter().any(|h| std::ptr::eq(h.0, **y))).map(|y| (*y).clone()).collect();
            items.iter_mut().for_each(kswap_pairs);
            HGROUPS.with(|g| g.borrow_mut().push((e.line, items)));
            return Some(x);
        }
        return None;
    }
    let (mut x, rest) = if n == 0 {
        if !k(&v[0]) && !k(&v[1]) && v[1].1 && key(v[1].0) > key(v[0].0) {
            v.swap(0, 1);
        }
        (apply(v[0].0.clone(), &v[1]), 2)
    } else if n == 1 {
        (bin(neg, v[1].0.clone(), v[0].0.clone(), e), 2)
    } else {
        let mut d: Vec<(&Expr, bool)> = v[..n].iter().map(|x| (x.0, true)).collect();
        if !k(&d[0]) && !k(&d[1]) && key(d[1].0) > key(d[0].0) {
            d.swap(0, 1);
        }
        let mut den = apply(d[0].0.clone(), &d[1]);
        for y in &d[2..] {
            den = apply(den, y);
        }
        (bin(neg, v[n].0.clone(), den, e), n + 1)
    };
    for y in &v[rest..] {
        x = apply(x, y);
    }
    // (two or more: copied to slots first in source order, at the
    // statement's start (float.rs dcse_items), then read there on the
    // right (NOFRTREEHS))
    if hv.len() >= 2 && std::env::var("NOFRTREEHS").is_err() {
        // (the order the original makes them: of a leaf and a chain, the
        // chain's first; else left to right (probe l54 t17, t27, t47, t60;
        // fuzz seed 905 f5 at -K SIZE))
        fn order<'a>(x: &'a Expr, f: bool, top: &Expr, out: &mut Vec<&'a Expr>) {
            match link(x, f, top) {
                Some((_, a, b)) => {
                    let la = link(a, f, top).is_none();
                    let lb = link(b, f, top).is_none();
                    let cv = |x: &Expr| matches!(x.kind, ExprKind::Cast(..) | ExprKind::Bin(..));
                    // (a conversion on the left first, whether its partner
                    // is a chain or a copy (probe l55))
                    // (not an operation after a copy through a pointer:
                    // the copy first (NOFRORDOPC; probe l65 q75))
                    let opc = std::env::var("NOFRORDOPC").is_err() && matches!(peel(b).kind, ExprKind::Bin(..)) && matches!(peel(a).kind, ExprKind::Deref(..));
                    if la && (!lb && !cv(a) || lb && cv(b) && !cv(a) && !opc) {
                        order(b, f, top, out);
                        order(a, f, top, out);
                    } else {
                        order(a, f, top, out);
                        order(b, f, top, out);
                    }
                }
                None => out.push(x),
            }
        }
        let mut all = vec![];
        order(e, f, e, &mut all);
        let idx: Vec<usize> = all.iter().filter_map(|y| hv.iter().position(|h| std::ptr::eq(h.0, *y))).collect();
        let mut src: Vec<Expr> = idx.iter().map(|&i| hv[i].0.clone()).collect();
        // (`*`, `/`: an operation reading an object in memory made first,
        // the rest after, each in that order (NOFRDIVMEM; gold u30 t6,
        // v1-v6: `a / ((b * ((d - b) * (p[1] - c))) * c)` makes p[1] - c,
        // then d - b; l65 q3))
        if f && std::env::var("NOFRDIVMEM").is_err() {
            let mem = |y: &Expr| matches!(peel(y).kind, ExprKind::Bin(..)) && {
                let mut m = false;
                crate::ast::walk_expr(y, &mut |z| m |= matches!(z.kind, ExprKind::Deref(..) | ExprKind::Member(..)));
                m
            };
            // (among the operations only: a conversion keeps its place,
            // l65 q53)
            let opl = |y: &Expr| matches!(peel(y).kind, ExprKind::Bin(..));
            let at: Vec<usize> = (0..src.len()).filter(|&i| opl(&src[i])).collect();
            let (a, b): (Vec<Expr>, Vec<Expr>) = at.iter().map(|&i| src[i].clone()).partition(|y| mem(y));
            for (k, y) in at.iter().zip(a.into_iter().chain(b)) {
                src[*k] = y;
            }
        }
        // (in an operation copied, a commutative pair of plain variables
        // made latest-declared first (probe l64 m60, t4, t7, t8))
        fn kswap(y: &mut Expr) {
            if let ExprKind::Bin(o, a, b) = &mut y.kind {
                kswap(a);
                kswap(b);
                if comm(*o) && matches!(peel(a).kind, ExprKind::Var(..)) && matches!(peel(b).kind, ExprKind::Var(..)) && key(b) > key(a) {
                    std::mem::swap(a, b);
                }
            }
        }
        if std::env::var("NOFROPKEY").is_err() {
            src.iter_mut().filter(|y| matches!(y.kind, ExprKind::Bin(..))).for_each(kswap);
        }
        // (with `/` or `-`: applied in the reverse of the order made (probe
        // l60 a2, a6))
        let signed = !comm(op) || hv.iter().any(|x| !x.1) || v.iter().any(|x| !x.1);
        if signed && idx.len() == hv.len() && std::env::var("NOFRTREEHR").is_err() {
            // (`-`, all of them subtracted: in the order made (probe l64
            // m45, m60; added: reversed, l37_fold u4))
            let isop = |i: &usize| matches!(peel(hv[*i].0).kind, ExprKind::Bin(..));
            // (a local set from a worked-out value: not copied, applied
            // last (NOFRVARLEAF; fuzz seed 1467 f5 `32.67 / x0`))
            let isvar = |i: &usize| std::env::var("NOFRVARLEAF").is_err() && matches!(peel(hv[*i].0).kind, ExprKind::Var(..));
            if std::env::var("NOFRVARLEAF").is_err() {
                src.retain(|y| !matches!(peel(y).kind, ExprKind::Var(..)));
            }
            let nonop: Vec<usize> = idx.iter().copied().filter(|i| !isop(i) && !isvar(i)).collect();
            // (a constant among the plain terms, `/` or `*`: in the order
            // made (NOFRTREEHRK; probe l77m h1, h13; fuzz seed 1467 f5 at
            // -O 4, a different last bit))
            // (all of them multiplying: l37_fold u9, one dividing, reversed)
            let kin = std::env::var("NOFRTREEHRK").is_err() && f && v.iter().any(k) && (0..hv.len()).filter(|i| !isvar(i)).all(|i| hv[i].1);
            let mut it: Vec<usize> = if (f || hv.iter().any(|x| x.1) || std::env::var("NOFRTREEHRA").is_ok()) && !kin { nonop.into_iter().rev().collect() } else { nonop };
            // (operations after the others, in the order made (probe l60
            // a2, l64 m60, t8))
            if std::env::var("NOFROPLAST").is_err() {
                // (two or more operations, all added: the latest made first,
                // as the plain terms (NOFROPREV; gold u28 s1, s2, s8, s9:
                // `((gd[1] * a) + a - fa) + ((c * b) - a)` adds c * b
                // before gd[1] * a; l65 q42))
                let ops: Vec<usize> = idx.iter().copied().filter(isop).collect();
                if std::env::var("NOFROPREV").is_err() && ops.len() >= 2 && (std::env::var("NOFROPREVF").is_err() || ops.iter().all(|i| hv[*i].1) && !f) {
                    it.extend(ops.into_iter().rev());
                } else {
                    it.extend(ops);
                }
                it.extend(idx.iter().copied().filter(isvar));
            } else {
                it = if f || hv.iter().any(|x| x.1) { idx.iter().rev().copied().collect() } else { idx.clone() };
            }
            for i in it {
                x = apply(x, &hv[i]);
            }
            HGROUPS.with(|g| g.borrow_mut().push((e.line, src)));
            return Some(x);
        }
        // (operations with conversions or copies: the others first, made
        // and applied, then the operations, each in their own order
        // (NOFROPLAST2; gold u23 t1, t3, u24 v1-v8; fuzz seed 1847 f2 at
        // -O 4, a different last bit))
        let opl = |y: &Expr| matches!(peel(y).kind, ExprKind::Bin(..));
        if std::env::var("NOFROPLAST2").is_err() && hv.iter().any(|y| opl(y.0)) && hv.iter().any(|y| !opl(y.0)) {
            let (a, b): (Vec<Expr>, Vec<Expr>) = src.into_iter().partition(|y| !opl(y));
            src = a.into_iter().chain(b).collect();
            HGROUPS.with(|g| g.borrow_mut().push((e.line, src)));
            for y in hv.iter().rev().filter(|y| !opl(y.0)).chain(hv.iter().rev().filter(|y| opl(y.0))) {
                x = apply(x, y);
            }
            return Some(x);
        }
        HGROUPS.with(|g| g.borrow_mut().push((e.line, src)));
        for y in hv.iter().rev() {
            x = apply(x, y);
        }
        return Some(x);
    }
    // (a double one that divides or is subtracted: copied first into a
    // slot, as for two (NOFRTREEH1; probe l58 v37-v60))
    if e.ty.size(&crate::ast::Model::default()) == 8 && hv.len() == 1 && !hv[0].1 && std::env::var("NOFRTREEH1").is_err() && !(std::env::var("NOFRVARLEAF").is_err() && matches!(peel(hv[0].0).kind, ExprKind::Var(..))) {
        // (its commutative pairs of plain variables latest-declared first,
        // as for two (NOFROPKEY1; probe l65 q14))
        let mut y = hv[0].0.clone();
        if std::env::var("NOFROPKEY1").is_err() {
            kswap_pairs(&mut y);
        }
        HGROUPS.with(|g| g.borrow_mut().push((e.line, vec![y])));
    }
    // (a float one: recorded, to be made first (codegen fcvt_first))
    if e.ty.size(&crate::ast::Model::default()) == 4 && hv.len() == 1 {
        FLEAVES.with(|g| g.borrow_mut().push((e.line, hv[0].0.clone())));
    }
    for y in hv.iter().rev() {
        x = if y.1 { last(pos, x, y.0, e) } else { apply(x, y) };
    }
    Some(x)
}

thread_local! {
    /// Reordered chains' worked-out leaves, in source order, by line.
    static HGROUPS: std::cell::RefCell<Vec<(u32, Vec<Expr>)>> = const { std::cell::RefCell::new(vec![]) };
}

thread_local! {
    /// Walking the right of a compound assignment.
    static CMPD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The compound's op, while its right side is reordered.
    static CMPD_OP: std::cell::Cell<Option<BinOp>> = const { std::cell::Cell::new(None) };
    /// Reordered float chains' worked-out leaves, by line.
    static FLEAVES: std::cell::RefCell<Vec<(u32, Expr)>> = const { std::cell::RefCell::new(vec![]) };
}

thread_local! {
    /// Worked-out leaves put first by last(), by line.
    static HOISTED: std::cell::RefCell<Vec<(u32, Expr)>> = const { std::cell::RefCell::new(vec![]) };
}

/// `a` a leaf a reordered chain put first to be made first (float.rs
/// snap_c).
pub(crate) fn hoisted(a: &Expr) -> bool {
    HOISTED.with(|g| g.borrow().iter().any(|(l, x)| *l == a.line && crate::codegen::same_lvalue(peel(x), peel(a))))
}

/// `b` a reordered float chain's worked-out leaf.
pub(crate) fn fleaf(b: &Expr) -> bool {
    let same = |x: &Expr| match (&x.kind, &b.kind) {
        (ExprKind::Cast(p, _), ExprKind::Cast(q, _)) => x.ty.size(&crate::ast::Model::default()) == b.ty.size(&crate::ast::Model::default()) && p.ty.is_signed() == q.ty.is_signed() && p.ty.size(&crate::ast::Model::default()) == q.ty.size(&crate::ast::Model::default()) && crate::codegen::same_lvalue(peel(p), peel(q)),
        _ => false,
    };
    FLEAVES.with(|g| g.borrow().iter().any(|(l, x)| *l == b.line && same(x)))
}

/// The worked-out leaves of chains on `line` to be copied first.
pub(crate) fn hgroups(line: u32) -> Vec<Vec<Expr>> {
    HGROUPS.with(|g| g.borrow().iter().filter(|x| x.0 == line).map(|x| x.1.clone()).collect())
}

/// Any leaf of the chain at e an operation of the other family.
fn opleaf(e: &Expr, f: bool, top: &Expr) -> bool {
    match link(e, f, top) {
        Some((_, a, b)) => opleaf(a, f, top) || opleaf(b, f, top),
        None => !std::ptr::eq(e, top) && matches!(peel(e).kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, ..)),
    }
}

/// The right side of a compound `x *= L * R` on a double, R a quotient of
/// two plain leaves, L a plain leaf or a product or quotient of two: R
/// first, then L's second term with its op, then `*` L's first (`x *=
/// (b / gx) * (a / 3.0)` is `((a / 3.0) / gx) * b`; `x *= b * (a / 3.0)`
/// is `(a / 3.0) * b`), where a plain store gives `((b / gx) * a) / 3.0`
/// (NOFRCMPD; probe l75b b1, b3-b5, b10; fuzz seed 1237 f1, where the
/// order changed the last bit of a result). Learnt from the original's
/// output on these probes.
fn cmpd_mul(e: &Expr) -> Option<Expr> {
    if CMPD_OP.with(|c| c.get()) != Some(BinOp::Mul) || std::env::var("NOFRCMPD").is_ok() || e.ty.size(&crate::ast::Model::default()) != 8 {
        return None;
    }
    let ExprKind::Bin(top @ (BinOp::Mul | BinOp::Div), l, r) = &peel(e).kind else { return None };
    let leaf = |x: &Expr| link(x, true, e).is_none() && !heavy(x) && plain(peel(x));
    // (`L / (r1 / r2)`: `L * (r2 / r1)` (b21))
    if *top == BinOp::Div {
        let (BinOp::Div, r1, r2) = link(r, true, e)? else { return None };
        if !leaf(r1) || !leaf(r2) {
            return None;
        }
        let rr = bin(BinOp::Div, r2.clone(), r1.clone(), e);
        return match link(l, true, e) {
            Some((opl, l1, l2)) if leaf(l1) && leaf(l2) => Some(bin(BinOp::Mul, bin(opl, rr, l2.clone(), e), l1.clone(), e)),
            _ => None,
        };
    }
    // (worked-out leaves (a conversion, a call, an element): taken out
    // and applied last, L's before R's, each with its sign; R's numerator
    // taken out, its divisor waits: `l2 / r2` by a product, `l1 / (r2 *
    // l2)` by a quotient (probe l75h h1-h10; fuzz seed 1237 f1))
    let leafish = |x: &Expr| link(x, true, e).is_none() && (heavy(x) || plain(peel(x)));
    let hv = |x: &Expr| heavy(x) && std::env::var("NOFRCMPDH").is_err();
    // (R a single leaf, L a pair: as written (l75b b2, l75h h8))
    if link(r, true, e).is_none() {
        return match link(l, true, e) {
            Some((_, l1, l2)) if leafish(r) && !heavy(r) && !konst(r) && leafish(l1) && leafish(l2) => Some(e.clone()),
            _ => None,
        };
    }
    let (opr, r1, r2) = link(r, true, e)?;
    let (l1, lp) = match link(l, true, e) {
        None => (&**l, None),
        Some((o, a, b)) => (a, Some((o, b))),
    };
    if !leafish(r1) || !leafish(r2) || !leafish(l1) || lp.map_or(false, |(_, b)| !leafish(b)) || std::env::var("NOFRCMPDH").is_ok() && [r1, r2, l1].iter().any(|x| heavy(x)) {
        return None;
    }
    let mut start: Option<Expr> = None;
    let mut pend: Option<Expr> = None;
    let mut tail_l: Vec<(BinOp, Expr)> = vec![];
    let mut tail_r: Vec<(BinOp, Expr)> = vec![];
    fn apply(start: &mut Option<Expr>, pend: &mut Option<Expr>, op: BinOp, x: &Expr, e: &Expr) -> Option<()> {
        match (start.take(), pend.take()) {
            (Some(s), None) => *start = Some(bin(op, s, x.clone(), e)),
            (None, Some(d)) => {
                if op == BinOp::Mul {
                    *start = Some(bin(BinOp::Div, x.clone(), d, e));
                } else {
                    *pend = Some(bin(BinOp::Mul, d, x.clone(), e));
                }
            }
            (None, None) if op == BinOp::Mul => *start = Some(x.clone()),
            (None, None) => *pend = Some(x.clone()),
            (Some(_), Some(_)) => return None,
        }
        Some(())
    }
    if hv(r1) {
        tail_r.push((BinOp::Mul, r1.clone()));
    } else {
        apply(&mut start, &mut pend, BinOp::Mul, r1, e)?;
    }
    if hv(r2) {
        tail_r.push((opr, r2.clone()));
    } else {
        apply(&mut start, &mut pend, opr, r2, e)?;
    }
    if let Some((opl, l2)) = lp {
        if hv(l2) {
            tail_l.push((opl, l2.clone()));
        } else {
            apply(&mut start, &mut pend, opl, l2, e)?;
        }
    }
    if hv(l1) {
        tail_l.push((BinOp::Mul, l1.clone()));
    } else {
        apply(&mut start, &mut pend, BinOp::Mul, l1, e)?;
    }
    if pend.is_some() {
        return None;
    }
    let mut acc = start?;
    // (the worked-out ones made first, in source order)
    let mut src: Vec<Expr> = vec![];
    for x in [Some(l1), lp.map(|p| p.1), Some(r1), Some(r2)].into_iter().flatten() {
        if hv(x) {
            src.push(x.clone());
        }
    }
    if !src.is_empty() {
        HGROUPS.with(|g| g.borrow_mut().push((e.line, src)));
    }
    for (op, x) in tail_l.into_iter().chain(tail_r) {
        acc = bin(op, acc, x, e);
    }
    Some(acc)
}

/// The chain rooted at e, reordered (None: left alone).
/// In a leaf copied first into its slot: each commutative pair of plain
/// variables made latest-declared first (NOFROPKEY1).
fn kswap_pairs(y: &mut Expr) {
    fn key(e: &Expr) -> u32 {
        match &peel(e).kind {
            ExprKind::Var(v) => v.borrow().id,
            _ => 0,
        }
    }
    if let ExprKind::Bin(o, a, b) = &mut y.kind {
        kswap_pairs(a);
        kswap_pairs(b);
        if comm(*o) && matches!(peel(a).kind, ExprKind::Var(..)) && matches!(peel(b).kind, ExprKind::Var(..)) && key(b) > key(a) {
            std::mem::swap(a, b);
        }
    }
}

fn reorder(e: &Expr) -> Option<Expr> {
    let x = reorder0(e);
    if std::env::var("DBGFR").is_ok() { eprintln!("FR {} => {}", crate::opt::sx(e), x.as_ref().map_or("-".to_string(), |y| crate::opt::sx(y))); }
    x
}
fn reorder0(e: &Expr) -> Option<Expr> {
    let ExprKind::Bin(op2, l, r) = &peel(e).kind else { return None };
    let f = fam(*op2)?;
    if !e.ty.is_float() {
        return None;
    }
    // (`x * 0.0`: folded elsewhere)
    let mut z = false;
    crate::ast::walk_expr(e, &mut |y| z |= zero(y) && y.ty.is_float());
    if z {
        return None;
    }
    if let Some(x) = cmpd_mul(e) {
        return Some(x);
    }
    if std::env::var("NOFRTREE").is_err() {
        if let Some(x) = tree(e, *op2, f) {
            return Some(x);
        }
    }
    // (a leaf that is an operation of the other family, the chain not one
    // `tree` takes: left as written (NOFROPLEAF; probe l64 m2-m6, m13,
    // m23-m26))
    if std::env::var("NOFROPLEAF").is_err() && opleaf(e, f, e) {
        return None;
    }
    let ll = link(l, f, e);
    let rl = link(r, f, e);
    match (ll, rl) {
        // (an operand worked out by a conversion: left where it is when it
        // is the outer one or both inner ones are; probes rf h1-h14, re)
        // (the outer operand worked out, the inner pair plain and
        // commutative: swapped (probe l32_rf h5, h6, h11))
        (Some((op1, a, b)), None) if heavy(r) && comm(op1) && link(a, f, e).is_none() && link(b, f, e).is_none() && !heavy(a) && !heavy(b) && !konst(a) && !konst(b) && e.ty.size(&crate::ast::Model::default()) == 8 => {
            Some(bin(*op2, bin(op1, b.clone(), a.clone(), e), (**r).clone(), e))
        }
        (Some((op1, a, b)), None) if link(b, f, e).is_none() && !heavy(r) && !(heavy(a) && heavy(b)) && !(heavy(a) && !comm(op1) && link(a, f, e).is_none()) => {
            // (a commutative pair: the worked-out side on the right)
            let (a, b) = if comm(op1) && link(a, f, e).is_none() && heavy(a) && !heavy(b) { (b, a) } else { (a, b) };
            let p = pair(a, r, *op2, f, e)?;
            // (B on the left of a commutative op1: `K * (b / 3.0)`)
            Some(if comm(op1) { bin(op1, b.clone(), p, e) } else { bin(op1, p, b.clone(), e) })
        }
        // (`x op2 (H op1 z)`, H worked out, op1 `/` or `-`: `(x op z) op2
        // H`, op the composed sign of z (probes l35 n7, n12, l36 k1-k3))
        (None, Some((op1, y, z))) if link(y, f, e).is_none() && link(z, f, e).is_none() && !heavy(l) && heavy(y) && !heavy(z) && !comm(op1) => {
            let oz = compose(*op2, op1);
            let inner = if comm(oz) { bin(oz, z.clone(), (**l).clone(), e) } else { bin(oz, (**l).clone(), z.clone(), e) };
            Some(last(*op2, inner, y, e))
        }
        // (`x op1 (y op2 (z op3 w))`, all plain: x, then the terms last
        // first, each with its composed sign (probes l35 n1-n5, l36 k6,
        // k7); deeper: left alone (l36 k5))
        (None, Some((op1, y, r2))) if link(y, f, e).is_none() && !heavy(l) && !heavy(y) && link(r2, f, e).map_or(false, |(_, z, w)| link(z, f, e).is_none() && link(w, f, e).is_none() && !heavy(z) && !heavy(w)) => {
            let (op3, z, w) = link(r2, f, e).unwrap();
            let oy = *op2;
            let oz = compose(*op2, op1);
            let ow = compose(oz, op3);
            let first = if comm(ow) { bin(ow, w.clone(), (**l).clone(), e) } else { bin(ow, (**l).clone(), w.clone(), e) };
            Some(bin(oy, bin(oz, first, z.clone(), e), y.clone(), e))
        }
        // (`x op1 ((y op2 z) op3 w)`, op2 commutative, all plain: x, z, y,
        // w, each with its composed sign (probe l35 n6))
        (None, Some((op3, r2, w))) if !heavy(l) && link(w, f, e).is_none() && !heavy(w) && link(r2, f, e).map_or(false, |(o, y, z)| comm(o) && link(y, f, e).is_none() && link(z, f, e).is_none() && !heavy(y) && !heavy(z)) => {
            let (op2x, y, z) = link(r2, f, e).unwrap();
            let oz = compose(*op2, op2x);
            let first = if comm(oz) { bin(oz, z.clone(), (**l).clone(), e) } else { bin(oz, (**l).clone(), z.clone(), e) };
            Some(bin(compose(*op2, op3), bin(*op2, first, y.clone(), e), w.clone(), e))
        }
        (None, Some((op1, y, z))) if link(y, f, e).is_none() && link(z, f, e).is_none() && !heavy(l) && !(heavy(y) && heavy(z)) && !(heavy(y) && !comm(op1)) => {
            // (the worked-out one last)
            let (y, z) = if heavy(y) { (z, y) } else { (y, z) };
            let p = if comm(*op2) { bin(*op2, y.clone(), (**l).clone(), e) } else { bin(*op2, (**l).clone(), y.clone(), e) };
            let o = if comm(*op2) { op1 } else { inv(op1) };
            Some(last(o, p, z, e))
        }
        (Some((op1, a, b)), Some((op3, c, d))) if comm(*op2) && op1 == *op2 && op3 == *op2 && [a, b, c, d].iter().all(|x| link(x, f, e).is_none()) => {
            // (plain leaves first, the first two swapped; then the others,
            // last first: probes rd m5, rh s3; one plain leaf: left alone)
            let lv = [a, b, c, d];
            let p: Vec<&Expr> = lv.iter().copied().filter(|x| !heavy(x)).collect();
            let h: Vec<&Expr> = lv.iter().rev().copied().filter(|x| heavy(x)).collect();
            if p.len() < 2 {
                return None;
            }
            let mut x = bin(*op2, p[1].clone(), p[0].clone(), e);
            for y in p[2..].iter().chain(h.iter()) {
                x = last(*op2, x, y, e);
            }
            Some(x)
        }
        _ => None,
    }
}

/// The first operation of a reordered chain, two plain variables under a
/// commutative op: the latest declared first, as `tree` orders them.
fn firstkey(e: &mut Expr) {
    let ty = e.clone();
    let Some(f) = (match &peel(e).kind { ExprKind::Bin(op, ..) => fam(*op), _ => None }) else { return };
    let mut n = e;
    loop {
        let ExprKind::Bin(op, a, b) = &mut n.kind else { return };
        let la = link(a, f, &ty).is_some();
        let lb = link(b, f, &ty).is_some();
        if la {
            n = a;
            continue;
        }
        if lb {
            n = b;
            continue;
        }
        if !comm(*op) {
            return;
        }
        let id = |x: &Expr| match &peel(x).kind {
            ExprKind::Var(v) => Some(v.borrow().id),
            _ => None,
        };
        if let (Some(i), Some(j)) = (id(a), id(b)) {
            if j > i {
                std::mem::swap(a, b);
            }
        }
        return;
    }
}

thread_local! {
    /// Chains left as written: right of a shared value's read in a root
    /// kept for it (NOFRFCRIGHT).
    static FCHOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn walk(e: &mut Expr, in_chain: bool) {
    let root = !in_chain && matches!(&peel(e).kind, ExprKind::Bin(op, ..) if fam(*op).is_some()) && e.ty.is_float() && !FCHOLD.with(|c| c.get());
    // (a root left as written, one operand negated: the other a chain of
    // its own (NOFRNEGSPLIT; gold u21 s1, s8, u22 d1, d8; fuzz seed 1907
    // f4 at -K SIZE, a different last bit): `((a * b) * 11.2) * (-a)` is
    // `((11.2 * a) * b) * (-a)`)
    let mut kept = false;
    if root {
        let mut bad = false;
        crate::ast::walk_expr(e, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) || y.ty.q & crate::ast::Q_VOLATILE != 0);
        // (a value shared over statements in it (fcse): left as written
        // (NOFRFCKEEP; fuzz seed 1740 f3 at -O 4, `(double)a` read again
        // in the return: `P * (G / (a' * 820.109))` made in source order))
        crate::ast::walk_expr(e, &mut |y| bad |= std::env::var("NOFRFCKEEP").is_err() && matches!(&y.kind, ExprKind::Var(v) if &*v.borrow().name == ".fc"));
        if !bad {
            let mut src = e.clone();
            if std::env::var("NOFRUNSWAP").is_err() {
                let f = matches!(&peel(&src).kind, ExprKind::Bin(op, ..) if fam(*op) == Some(true));
                let top = src.clone();
                unswap(&mut src, f, &top);
            }
            let ro = reorder(&src);
            kept = ro.is_none();
            if let Some(mut n) = ro {
                if std::env::var("NOFRKEY").is_err() {
                    firstkey(&mut n);
                }
                if std::env::var("NOFRSELF0").is_err() {
                    self_zero(&mut n);
                }
                if std::env::var("NOFRFOLD").is_err() {
                    fold(&mut n);
                }
                reswap(&mut n);
                *e = n;
            }
        }
    }
    let f = match &e.kind {
        ExprKind::Bin(op, ..) if e.ty.is_float() => fam(*op),
        _ => None,
    };
    let ty = e.clone();
    match &mut e.kind {
        ExprKind::Bin(_, a, b) => {
            let ia = f.map_or(false, |f| link(a, f, &ty).is_some());
            let ib = f.map_or(false, |f| link(b, f, &ty).is_some());
            let neg = |x: &Expr| matches!(&peel(x).kind, ExprKind::Un(crate::ast::UnOp::Neg, _));
            let split = kept && std::env::var("NOFRNEGSPLIT").is_err();
            let ia = ia && !(split && neg(b));
            let ib = ib && !(split && neg(a));
            walk(a, ia);
            // (a root kept for a shared value read in its left: its right
            // left as written too (NOFRFCRIGHT; gold u26 w1, w4, w6, p4:
            // `*pd = a; gd[2] = (double)a - ((gc / gs.i) / (1e-10 * b))`
            // divides as written; with the read on the right, w3, p1, the
            // left is reordered; fuzz seed 1939 f0 at -O 4))
            let fca = root && std::env::var("NOFRFCRIGHT").is_err() && {
                let mut q = false;
                crate::ast::walk_expr(a, &mut |y| q |= matches!(&y.kind, ExprKind::Var(v) if &*v.borrow().name == ".fc"));
                q
            };
            // (a kept root's left a worked-out conversion, its right a
            // chain whose leaves are copied first: the left copied before
            // them (NOFRKEPTL; gold u26 p2, p3))
            let kl = kept && !ib && std::env::var("NOFRKEPTL").is_err() && ty.ty.size(&crate::ast::Model::default()) == 8
                && (matches!(&a.kind, ExprKind::Cast(x, _) if x.ty.size(&crate::ast::Model::default()) != 8 || !x.ty.is_float())
                    // (or a worked-out operation (NOFRKEPTLOP; gold u26 w2))
                    || std::env::var("NOFRKEPTLOP").is_err() && matches!(&peel(a).kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, ..)))
                && matches!(&peel(b).kind, ExprKind::Bin(..));
            let n0 = HGROUPS.with(|g| g.borrow().len());
            let was = FCHOLD.with(|c| c.replace(c.get() || fca));
            walk(b, ib);
            FCHOLD.with(|c| c.set(was));
            if kl && HGROUPS.with(|g| g.borrow()[n0..].iter().any(|x| x.0 == ty.line)) {
                HGROUPS.with(|g| g.borrow_mut().insert(n0, (ty.line, vec![(**a).clone()])));
            }
        }
        ExprKind::Assign(Some(op), a, b) => {
            walk(a, false);
            let was = CMPD.with(|c| c.replace(true));
            let wop = CMPD_OP.with(|c| c.replace(Some(*op)));
            walk(b, false);
            CMPD.with(|c| c.set(was));
            CMPD_OP.with(|c| c.set(wop));
        }
        // (`x = x * P` or `x = P * x`, x plain: as `x *= P` when P is a
        // product the compound rule takes (probe l75b b8, b19))
        ExprKind::Assign(None, a, b) if std::env::var("NOFRCMPDX").is_err() && a.ty.is_float() && plain(peel(a)) && matches!(&b.kind, ExprKind::Bin(BinOp::Mul, x, y)
            if (crate::codegen::same_lvalue(peel(x), peel(a)) && !crate::codegen::same_lvalue(peel(y), peel(a)) || crate::codegen::same_lvalue(peel(y), peel(a)) && !crate::codegen::same_lvalue(peel(x), peel(a)))) => {
            let ExprKind::Bin(_, x, y) = &b.kind else { unreachable!() };
            let p = if crate::codegen::same_lvalue(peel(x), peel(a)) { y } else { x };
            let was = CMPD_OP.with(|c| c.replace(Some(BinOp::Mul)));
            let np = cmpd_mul(p);
            CMPD_OP.with(|c| c.set(was));
            match np {
                Some(np) => {
                    let xv = (**a).clone();
                    let ty = b.ty.clone();
                    let line = b.line;
                    **b = Expr { kind: ExprKind::Bin(BinOp::Mul, Box::new(np), Box::new(xv)), ty, line };
                }
                None => {
                    walk(a, false);
                    walk(b, false);
                }
            }
        }
        ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            walk(a, false);
            walk(b, false);
        }
        ExprKind::Cond(a, b, c) => {
            walk(a, false);
            walk(b, false);
            walk(c, false);
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => walk(x, false),
        ExprKind::Call(g, args) => {
            walk(g, false);
            args.iter_mut().for_each(|a| walk(a, false));
        }
        _ => {}
    }
}

thread_local! {
    /// The constants folding moved from the left of `+` or `*` to the
    /// right: (line, bits, op). The original reorders chains in source
    /// order (probe l39 d1-d4).
    static SWAPS: std::cell::RefCell<Vec<(u32, u64, BinOp)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn note_swap(line: u32, bits: u64, op: BinOp) {
    SWAPS.with(|s| s.borrow_mut().push((line, bits, op)));
}

/// The chain at e with its constants back where the source had them.
fn unswap(e: &mut Expr, f: bool, top: &Expr) {
    if link(e, f, top).is_none() {
        return;
    }
    let line = e.line;
    let e = if let ExprKind::Cast(..) = e.kind { return } else { e };
    if let ExprKind::Bin(op, a, b) = &mut e.kind {
        unswap(a, f, top);
        unswap(b, f, top);
        if let (ExprKind::FConst(v), false) = (&peel(b).kind, konst(a)) {
            let k = (line, v.to_bits(), *op);
            if SWAPS.with(|s| s.borrow().contains(&k)) {
                std::mem::swap(a, b);
            }
        }
    }
}

/// Constants moved right again, as folding leaves them for the code.
fn reswap(e: &mut Expr) {
    if let ExprKind::Bin(_, a, b) = &mut e.kind {
        reswap(a);
        reswap(b);
    }
    if let Some(n) = crate::codegen::kswap_pub(e) {
        *e = n;
    }
}

pub fn run(body: &mut Stmt) {
    if std::env::var("NOFREASSOC").is_ok() {
        return;
    }
    COMPUTED.with(|c| c.borrow_mut().clear());
    if std::env::var("NOFRCOMP").is_err() {
        let mut set = std::collections::HashSet::new();
        crate::opt::each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(op, l, r) = &x.kind {
                if let ExprKind::Var(v) = &peel(l).kind {
                    let b = v.borrow();
                    if !b.global && !matches!(b.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern) && b.ty.is_float() && (op.is_some() || base_heavy(r)) {
                        set.insert(std::rc::Rc::as_ptr(v));
                    }
                }
            }
        }));
        COMPUTED.with(|c| *c.borrow_mut() = set);
    }
    crate::opt::stmt_exprs_mut(body, &mut |e| {
        crate::ffactor::factor(e);
        walk(e, false)
    });
}

/// A new run of the file: the groups of the run before dropped (NOGENCLR).
pub(crate) fn run_reset() {
    HGROUPS.with(|m| m.borrow_mut().clear());
    FLEAVES.with(|m| m.borrow_mut().clear());
    HOISTED.with(|m| m.borrow_mut().clear());
    SWAPS.with(|m| m.borrow_mut().clear());
}
