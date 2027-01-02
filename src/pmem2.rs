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

thread_local! {
    /// if_exit made a temporary in this function
    pub static PMIF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn cse_pmem2(body: &mut Stmt) -> Vec<VarRef> {
    PMIF.with(|c| c.set(false));
    let mut out = vec![];
    if std::env::var("NOPMEM2").is_ok() {
        return out;
    }
    let whole = body.clone();
    // (not beside a long local: its registers placed otherwise (gold u62
    // l3.c); at -O 1 in a leaf the member now kept in RW4 there too
    // (NOPMLONG; ext fifo.c fifo_pull_uint32_nocheck, gold probe pa58
    // ag58_a a2))
    let mut long = false;
    crate::opt::each_expr(&whole, &mut |e| walk_expr(e, &mut |x| long |= matches!(&x.kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && b.ty.size(&Default::default()) == 4 })));
    let mut call = false;
    crate::opt::each_expr(&whole, &mut |e| walk_expr(e, &mut |x| call |= matches!(x.kind, ExprKind::Call(..))));
    if long && !(std::env::var("NOPMLONG").is_err() && !call) {
        return out;
    }
    let Stmt::Block(v, ..) = body else { return out };
    if_exit(v, &whole, &mut out);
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
            // (a first read not always made, in an arm of a ?: or after && or
            // ||: none set there for the others (NOPMSURE; memgen m13:
            // `c ? p->v : p->v`))
            if std::env::var("NOPMSURE").is_err() {
                let mut sure = true;
                crate::opt::each_expr(&v[first], &mut |e| sure &= crate::opt::sure_first(e, &|y| key(y).as_ref() == Some(&k), None) != Some(false));
                if !sure {
                    continue;
                }
            }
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

/// key, or for if_exit a global struct's word member, or a global
/// pointer's (NOPMIFG; gold u87 gd.c d6, d7).
fn gkey(x: &Expr) -> Option<(VKey, String)> {
    if let Some(k) = key(x) {
        return Some(k);
    }
    if std::env::var("NOPMIFG").is_ok() {
        return None;
    }
    let ExprKind::Member(b, _, _, None) = &x.kind else { return None };
    if x.ty.size(&Default::default()) != 2 || !x.ty.is_integer() || x.ty.q & (Q_VOLATILE | Q_IO) != 0 {
        return None;
    }
    let v = match &b.kind {
        ExprKind::Var(v) => v,
        ExprKind::Deref(p) => match &p.kind {
            ExprKind::Var(v) if v.borrow().ty.is_ptr() && !v.borrow().ty.is_far_ptr(&Default::default()) => v,
            _ => return None,
        },
        _ => return None,
    };
    let vb = v.borrow();
    if !vb.global || vb.ty.q & (Q_VOLATILE | Q_IO) != 0 {
        return None;
    }
    Some((vkey(v), sx(x)))
}

/// An arm that never falls through: a return, or a block ending in one.
fn exits(s: &Stmt) -> bool {
    match s {
        Stmt::Return(..) => true,
        Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, exits),
        _ => false,
    }
}

/// From -O 1, `if (test) return ...;` with no else, the test reading `p->m`
/// where it always reads (no && || ?: in it) and calling and storing
/// nothing, then a run of plain statements (and a tail) reading it again:
/// the member set into a temporary in the test, the later reads made from
/// it (NOPMEMIF; gold u87 gc.c c1, c3, gd.c d2, d3, d5; ext fifo.c
/// fifo_push_uint8: `fifo_desc->mask` kept in RW2 over the inlined
/// fifo_is_full).
fn if_exit(v: &mut Vec<Stmt>, whole: &Stmt, out: &mut Vec<VarRef>) {
    if std::env::var("NOPMEMIF").is_ok() {
        return;
    }
    // (above -O 1, an inlined function's value too (NOPMIFINL; gold probe
    // gl153 p1, p2 at -O 3, -O 4, -K SIZE; ext fifo.c fifo_push_*))
    let inl = crate::opt::OPT_LEVEL.with(|l| l.get()) >= 2 && std::env::var("NOPMIFINL").is_err();
    let calm = |e: &Expr| { let mut ok = true; walk_expr(e, &mut |x| ok &= !matches!(&x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Cond(..)) && !matches!(&x.kind, ExprKind::Builtin(n, _) if !(inl && n == "__inl"))); ok };
    let mut i = 0;
    while i < v.len() {
        // (with an else: the else arm's statements (NOPMIFE; gold u87 gd.c
        // d5))
        let ok = matches!(&v[i], Stmt::If(c, a, b, _) if calm(c) && exits(a) && (b.is_none() || std::env::var("NOPMIFE").is_err()));
        if !ok {
            i += 1;
            continue;
        }
        if let Stmt::If(c, _, Some(b), _) = &mut v[i] {
            let mut run: Vec<Stmt> = match &**b { Stmt::Block(vb, ..) => vb.clone(), s => vec![s.clone()] };
            apply_exit(c, &mut run, whole, out);
            match &mut **b {
                Stmt::Block(vb, ..) => *vb = run,
                s => *s = run.pop().unwrap(),
            }
            i += 1;
            continue;
        }
        let (head, rest) = v.split_at_mut(i + 1);
        let Stmt::If(c, ..) = &mut head[i] else { unreachable!() };
        let n = apply_exit(c, rest, whole, out);
        i += 1 + n;
    }
}

/// An assignment to `k` or a step of it somewhere in `e`.
fn expr_sets(e: &Expr, k: &(VKey, String)) -> bool {
    let mut h = false;
    walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { h |= gkey(strip(l)).as_ref() == Some(k) });
    h
}

fn sets_key(s: &Stmt, k: &(VKey, String)) -> bool {
    let mut h = false;
    crate::opt::each_expr(s, &mut |e| h |= expr_sets(e, k));
    h
}

/// if_exit's work for one test and the run after it; the run's length.
fn apply_exit(c: &mut Expr, run: &mut [Stmt], whole: &Stmt, out: &mut Vec<VarRef>) -> usize {
    let mut end = 0;
    while end < run.len() && quiet(&run[end]) {
        end += 1;
    }
    // (the tail a store reading it in its address too, all before the
    // store (gold u87 ff.c g2))
    let calm = |e: &Expr| { let mut ok = true; walk_expr(e, &mut |x| ok &= !matches!(x.kind, ExprKind::Call(..) | ExprKind::Builtin(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); ok };
    let tail = |s: &Stmt| tail_ok(s) || std::env::var("NOPMIFT").is_err() && matches!(s, Stmt::Expr(e) if matches!(&e.kind, ExprKind::Assign(None, l, r) if calm(l) && calm(r)));
    let last = if end < run.len() && tail(&run[end]) { end + 1 } else { end };
    let mut keys: Vec<((VKey, String), Expr)> = vec![];
    walk_expr(c, &mut |x| if let Some(k) = gkey(x) { if !keys.iter().any(|y| y.0 == k) { keys.push((k, x.clone())); } });
    for (k, m) in keys {
        if writes_param(whole, k.0) {
            continue;
        }
        let has = |s: &Stmt| { let mut h = false; crate::opt::each_expr(s, &mut |e| walk_expr(e, &mut |x| h |= gkey(x).as_ref() == Some(&k))); h };
        // (read again before it is stored to, or by that store)
        let read = if std::env::var("NOPMIFST").is_ok() {
            run[..last].iter().any(has)
        } else {
            let n = run[..last].iter().position(|s| sets_key(s, &k)).unwrap_or(last);
            run[..n].iter().any(has) || run[..last].get(n).is_some_and(|s| matches!(s, Stmt::Expr(e) if matches!(&e.kind, ExprKind::Assign(None, l, r) if gkey(l).as_ref() == Some(&k) && !expr_sets(r, &k) && {
                let mut h = false;
                walk_expr(r, &mut |x| h |= gkey(x).as_ref() == Some(&k));
                h
            })))
        };
        if !read {
            continue;
        }
        let mut tv = atemp(&m.ty.unqual());
        if let ExprKind::Var(x) = &tv.kind {
            x.borrow_mut().name = ".pm".into();
        }
        tv.line = m.line;
        let mut done = false;
        let mut f = |e: &mut Expr| walk_mut(e, &mut |x| {
            if gkey(x).as_ref() == Some(&k) {
                let l = x.line;
                let ty = x.ty.unqual();
                *x = if done { tv.clone() } else { done = true; Expr { kind: ExprKind::Assign(None, Box::new(tv.clone()), Box::new(x.clone())), ty, line: l } };
                x.line = l;
                return true;
            }
            false
        });
        f(c);
        for s in run[..last].iter_mut() {
            // (the member itself stored to: what is stored made from the kept
            // value, the store to memory, and the last to use it (NOPMIFST;
            // wrong code before: `if (s.v == 5) return 0; s.v = 1;` set the
            // temporary alone; memgen m308, gold probe x3b))
            if std::env::var("NOPMIFST").is_err() && sets_key(s, &k) {
                if let Stmt::Expr(e) = s {
                    if let ExprKind::Assign(None, l, r) = &mut e.kind {
                        if gkey(l).as_ref() == Some(&k) && !expr_sets(r, &k) {
                            f(r);
                        }
                    }
                }
                break;
            }
            stmt_exprs_mut(s, &mut f);
        }
        if let ExprKind::Var(x) = &tv.kind {
            out.push(x.clone());
        }
        PMIF.with(|c| c.set(true));
    }
    last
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

/// A far address anywhere about `e` (its type, or a far array inside).
fn far_any(e: &Expr, m: &Model) -> bool {
    let mut f = e.ty.is_far_ptr(m);
    walk_expr(e, &mut |x| f |= x.ty.is_far_ptr(m) || x.ty.q & Q_FAR != 0 || matches!(&x.kind, ExprKind::Var(v) if v.borrow().ty.q & Q_FAR != 0 || v.borrow().ty.is_far_ptr(m)));
    f
}

/// From -O 1, an element at a constant past an index, `base[x + c]`, read
/// as `(&base[x])[c]`: the scaled constant taken out of the index
/// (`(base + x * k) + c * k`), placed later in the symbol, a displacement or
/// an add of its own, as the original (NOIXPLUS; gold u69 mk.c k1-k6, mu.c
/// u1-u4, mx.c m1).
pub fn index_plus(body: &mut Stmt, md: &Model) {
    if md.far_data || std::env::var("NOIXPLUS").is_ok() {
        return;
    }
    // (an index `(x + c) * k` used twice or more: left whole, the
    // original keeps it, `i * 2 + 14`, for both (NOIXPLUS2; corpus lcd.c
    // lcd_send_seg_a))
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    crate::opt::each_expr(body, &mut |e| walk_expr(e, &mut |x| {
        if let ExprKind::Bin(BinOp::Mul, ix, k) = &x.kind {
            if matches!(strip(k).kind, ExprKind::Const(_)) && matches!(&strip(ix).kind, ExprKind::Bin(BinOp::Add, _, c) if matches!(strip(c).kind, ExprKind::Const(_))) {
                *seen.entry(sx(x)).or_default() += 1;
            }
        }
    }));
    let twice: std::collections::HashSet<String> = if std::env::var("NOIXPLUS2").is_err() { seen.into_iter().filter(|(_, n)| *n >= 2).map(|(k, _)| k).collect() } else { Default::default() };
    // (-O 1 up, in a loop's body: a pointer's constant kept a
    // displacement, `(p + x * k) + c` (NOPXLOOP; gold probes pa16 ag16_r,
    // ag16_s s2, s3, s5-s8, pa15 ag15_r r3))
    let lexp = if std::env::var("NOPXLOOP").is_err() { loop_exprs(body) } else { Default::default() };
    stmt_exprs_mut(body, &mut |e| {
        let inl = lexp.contains(&(e as *const Expr as usize));
        walk_mut(e, &mut |x| {
            if std::env::var("NOFRIXASSOC").is_err() && !inl {
                fr_struct_assoc(x);
            }
            // (only an element read or written: an address as a value,
            // `&tab[i + 1]`, matched already, and the store beside it
            // shares the row (NOIXPLUSA; corpus af.c rds_decoder_init))
            if std::env::var("NOIXPLUSA").is_err() {
                if let ExprKind::Deref(p) = &mut x.kind {
                    ix_plus(p, md, &twice, inl);
                } else if inl && std::env::var("NOIXLBADDR").is_err() {
                    // (in a loop, an address as a value likewise (NOIXLBADDR;
                    // gold probes pa74 ag74_z3 r1, r2, r4-r7))
                    ix_byte_loop(x, md, false);
                }
            } else {
                ix_plus(x, md, &twice, inl);
            }
            false
        })
    });
}

/// (an array member of a struct in the frame, a local or a parameter,
/// indexed: `(&s + x) + c` made `&s + (x + c)`, the member's offset added
/// to the index, as the original (NOFRIXASSOC; gold probes pa98 ag98_q
/// t1, t2, t4-t8, ag98_q2 u2-u7; a global's or through a pointer
/// unchanged, t3, u8; not in a loop, ag98_q5 v1))
fn fr_struct_assoc(x: &mut Expr) {
    let ExprKind::Bin(BinOp::Add, a, c) = &mut x.kind else { return };
    if !x.ty.is_ptr() || !matches!(strip(c).kind, ExprKind::Const(_)) {
        return;
    }
    let ExprKind::Bin(BinOp::Add, base, m) = &strip(a).kind else { return };
    let fr = matches!(&strip(base).kind, ExprKind::Addr(y) if matches!(&strip(y).kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) && !b.ty.is_array() && !b.ty.is_integer() && !b.ty.is_ptr() && !b.ty.is_float() }));
    if !fr || !base.ty.is_ptr() || !m.ty.is_integer() || m.ty.size(&Default::default()) != 2 || matches!(strip(m).kind, ExprKind::Const(_)) {
        return;
    }
    let (mty, line) = (m.ty.clone(), m.line);
    let ix2 = Expr { kind: ExprKind::Bin(BinOp::Add, m.clone(), c.clone()), ty: mty, line };
    let b = base.clone();
    x.kind = ExprKind::Bin(BinOp::Add, b, Box::new(ix2));
}

/// (outside a loop, a frame array as a pointer in a variable: the
/// constant added to the scaled index, then the array's address
/// (NOFRIXPL; gold probe ag25_h h6, h11, ag25_q q4, q5))
fn frame_arr(base: &Expr) -> bool {
    std::env::var("NOFRIXPL").is_err() && match &strip(base).kind {
        ExprKind::Addr(y) => matches!(&strip(y).kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) && b.ty.is_array() }),
        ExprKind::Var(v) => { let b = v.borrow(); !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) && b.ty.is_array() }
        _ => false,
    }
}

fn ix_plus(x: &mut Expr, md: &Model, twice: &std::collections::HashSet<String>, inl: bool) {
    let fx = far_any(x, md);
    // (`&p[x] + c` with p a pointer in a variable likewise:
    // `p + (x * k + c)` (NOIXPLUSP; gold u69 mj.c j6))
    // (not in a loop's body (NOPXLOOP))
    if std::env::var("NOIXPLUSP").is_err() && !inl {
        if let ExprKind::Bin(BinOp::Add, a, c) = &mut x.kind {
            if let (ExprKind::Bin(BinOp::Add, base, m), ExprKind::Const(_)) = (&mut a.kind, &strip(c).kind) {
                let sym = matches!(&strip(base).kind, ExprKind::Addr(_)) || matches!(&strip(base).kind, ExprKind::Var(v) if v.borrow().ty.is_array());
                let sym = sym && !frame_arr(base);
                if base.ty.is_ptr() && base.ty.q & Q_FAR == 0 && x.ty.q & Q_FAR == 0 && !fx && !sym && matches!(&m.kind, ExprKind::Bin(BinOp::Mul, _, k) if matches!(strip(k).kind, ExprKind::Const(_))) {
                    let (mty, line) = (m.ty.clone(), m.line);
                    let ix2 = Expr { kind: ExprKind::Bin(BinOp::Add, m.clone(), c.clone()), ty: mty, line };
                    let b = base.clone();
                    x.kind = ExprKind::Bin(BinOp::Add, b, Box::new(ix2));
                    return;
                }
            }
        }
    }
    let ExprKind::Bin(BinOp::Add, base, m) = &x.kind else { return };
    if !base.ty.is_ptr() || base.ty.q & Q_FAR != 0 || x.ty.q & Q_FAR != 0 || fx {
        return;
    }
    if twice.contains(&sx(m)) {
        return;
    }
    // (in a loop, a byte pointer in a variable: its index's constant kept a
    // displacement too, `(p + x) + c`, as `p[x - c]`'s, `(p + x) + -c`
    // (NOIXLBYTE; gold probes pa74 ag74_z3 r1, r2, r4-r7, ag74_z4 s3-s5,
    // s7, ag74_z6 u3, u4, u6-u9; not outside one, ag74_z5; ext global.c
    // write_MHX_com_R))
    if inl && ix_byte_loop(x, md, false) {
        return;
    }
    let ExprKind::Bin(BinOp::Add, base, m) = &mut x.kind else { return };
    let ExprKind::Bin(BinOp::Mul, ix, k) = &mut m.kind else { return };
    let ExprKind::Const(kk) = strip(k).kind else { return };
    let ExprKind::Bin(BinOp::Add, xi, c) = &strip(ix).kind else { return };
    let ExprKind::Const(cc) = strip(c).kind else { return };
    if matches!(strip(xi).kind, ExprKind::Const(_)) || !xi.ty.is_integer() || xi.ty.size(&Default::default()) > 2 {
        return;
    }
    let (mty, line) = (m.ty.clone(), m.line);
    let xi = (**xi).clone();
    // the index without its constant, scaled
    let k2 = (**k).clone();
    **m = Expr { kind: ExprKind::Bin(BinOp::Mul, Box::new(xi), Box::new(k2)), ty: mty.clone(), line };
    let off = Expr { kind: ExprKind::Const(cc * kk), ty: mty.clone(), line };
    // (a pointer in a variable: the constant added to the scaled index,
    // then the pointer (NOIXPLUSP; gold u69 mk.c k6, mj.c j6))
    let sym = matches!(&strip(base).kind, ExprKind::Addr(_)) || matches!(&strip(base).kind, ExprKind::Var(v) if v.borrow().ty.is_array());
    let sym = sym && !frame_arr(base);
    if !sym && std::env::var("NOIXPLUSP").is_err() && !inl {
        let ix2 = Expr { kind: ExprKind::Bin(BinOp::Add, m.clone(), Box::new(off)), ty: mty, line };
        **m = ix2;
        return;
    }
    let inner = Expr { kind: ExprKind::Bin(BinOp::Add, base.clone(), m.clone()), ty: x.ty.clone(), line: x.line };
    x.kind = ExprKind::Bin(BinOp::Add, Box::new(inner), Box::new(off));
}

/// A constant's value, under its casts.
fn const_v(c: &Expr) -> i64 {
    match strip(c).kind { ExprKind::Const(v) => v, _ => 0 }
}

/// (NOIXLBYTE) `p + (x + c)`, p a byte pointer in a variable, made
/// `(p + x) + c`. True if done.
fn ix_byte_loop(x: &mut Expr, md: &Model, bare: bool) -> bool {
    if std::env::var("NOIXLBYTE").is_err() {
        if x.ty.q & Q_FAR != 0 || far_any(x, md) {
            return false;
        }
        let ExprKind::Bin(BinOp::Add, base, m) = &mut x.kind else { return false };
        if !base.ty.is_ptr() || base.ty.q & Q_FAR != 0 || !base.ty.pointee().is_some_and(|t| t.size(md) == 1) {
            return false;
        }
        let sym = matches!(&strip(base).kind, ExprKind::Addr(_)) || matches!(&strip(base).kind, ExprKind::Var(v) if v.borrow().ty.is_array());
        let split = match &m.kind {
            ExprKind::Bin(BinOp::Add, a, c) if matches!(strip(c).kind, ExprKind::Const(_)) && !matches!(strip(a).kind, ExprKind::Const(_)) => Some(((**a).clone(), const_v(c), false)),
            ExprKind::Bin(BinOp::Add, c, a) if matches!(strip(c).kind, ExprKind::Const(_)) && !matches!(strip(a).kind, ExprKind::Const(_)) => Some(((**a).clone(), const_v(c), false)),
            ExprKind::Bin(BinOp::Sub, a, c) if matches!(strip(c).kind, ExprKind::Const(_)) && !matches!(strip(a).kind, ExprKind::Const(_)) => Some(((**a).clone(), const_v(c), true)),
            _ => None,
        };
        // (after local_const: a constant as written only, not a byte
        // local's widened (gold probe pa74 ag74_w w1, w2))
        let bare_ok = !bare || matches!(&m.kind, ExprKind::Bin(_, a, c) if matches!(c.kind, ExprKind::Const(_)) || matches!(a.kind, ExprKind::Const(_)));
        // (-O 3 up, not -K SIZE: not a plain variable's, whose unrolled
        // copies' constants fold into one (gold probe pa74 ag74_z7 rn4-rn6))
        let late = crate::opt::OPT_LEVEL.with(|l| l.get()) >= 3 && !crate::opt::KSIZE_ON.with(|c| c.get());
        if let Some((xi, cc, neg)) = split.filter(|(xi, _, _)| bare_ok && !(late && matches!(strip(xi).kind, ExprKind::Var(_))) && !sym && xi.ty.is_integer() && !xi.ty.is_ptr() && xi.ty.size(md) <= 2 && m.ty.size(md) == 2 && !frame_arr(base)) {
            let (mty, line) = (m.ty.clone(), m.line);
            let cc = if neg { -cc } else { cc };
            // (the value as the index's word)
            let cc = if mty.is_signed() { cc as i16 as i64 } else { cc & 0xffff };
            let xi = if xi.ty.size(md) == mty.size(md) { xi } else { Expr { kind: ExprKind::Cast(Box::new(xi), true), ty: mty.clone(), line } };
            let off = Expr { kind: ExprKind::Const(cc), ty: mty.clone(), line };
            let inner = Expr { kind: ExprKind::Bin(BinOp::Add, base.clone(), Box::new(xi)), ty: x.ty.clone(), line: x.line };
            x.kind = ExprKind::Bin(BinOp::Add, Box::new(inner), Box::new(off));
            return true;
        }
    }
    false
}

/// (NOIXLBLC) After local_const: the constants it put in a byte pointer's
/// index in a loop kept displacements (ix_byte_loop), as a constant
/// written there (gold probes pa74 ag74_z3 r5-r7, ag74_w w3).
pub fn index_byte_loop(body: &mut Stmt) {
    let md = crate::ast::cur_model();
    if md.far_data || std::env::var("NOIXPLUS").is_ok() || std::env::var("NOPXLOOP").is_ok() {
        return;
    }
    let lexp = loop_exprs(body);
    stmt_exprs_mut(body, &mut |e| {
        if !lexp.contains(&(e as *const Expr as usize)) {
            return;
        }
        walk_mut(e, &mut |x| {
            if matches!(x.kind, ExprKind::Bin(BinOp::Add, ..)) {
                ix_byte_loop(x, &md, true);
            }
            false
        })
    });
}

/// The expressions in a loop's body, test or step (NOPXLOOP).
fn loop_exprs(body: &Stmt) -> std::collections::HashSet<usize> {
    let mut lexp: std::collections::HashSet<usize> = Default::default();
    fn walk(s: &Stmt, inl: bool, out: &mut std::collections::HashSet<usize>) {
        let mut add = |e: &Expr, out: &mut std::collections::HashSet<usize>| if inl { out.insert(e as *const Expr as usize); };
        match s {
            Stmt::Expr(e) => add(e, out),
            Stmt::Return(Some(e), _) => add(e, out),
            Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, inl, out)),
            Stmt::If(c, a, b, _) => {
                add(c, out);
                walk(a, inl, out);
                if let Some(b) = b {
                    walk(b, inl, out);
                }
            }
            Stmt::Switch(c, b, _) => {
                add(c, out);
                walk(b, inl, out);
            }
            // (a loop's test and step as well (NOIXLCOND; gold probes
            // pa74 ag74_z6 u1, u2, u9))
            Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => {
                if std::env::var("NOIXLCOND").is_err() {
                    out.insert(c as *const Expr as usize);
                }
                walk(b, true, out)
            }
            Stmt::For(_, c, st, b, ..) => {
                if std::env::var("NOIXLCOND").is_err() {
                    for e in [c, st].into_iter().flatten() {
                        out.insert(e as *const Expr as usize);
                    }
                }
                walk(b, true, out)
            }
            _ => {}
        }
    }
    walk(body, false, &mut lexp);
    lexp
}
