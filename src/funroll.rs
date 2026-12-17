//! -O 3 and up (not -K SIZE): a counted `for` loop run a constant 1 to 5
//! times is unrolled whole, the counter put in each copy as a constant,
//! its final value set after (NOFULLUNR).  Learnt from the original's
//! output (FLOAT-NOTES.md, "Loops unrolled whole"; probes l78a, l78b):
//! `for (i = 0; i < 3; i++) g += i;` is `INCW _g; MOVN A, #2; ADDW _g, A`
//! at -O 3; a counter int, unsigned or long, counting up or down by any
//! constant step, `<`, `<=`, `>` or `>=`; calls, ifs and locals in the
//! body.  Not unrolled: a char counter, a body with a break, or one with
//! a loop inside it (the inner loop is unrolled).

use crate::ast::*;
use std::rc::Rc;

/// Label numbering of the copies (codegen's Empty arm; NOFULLUNRLBL):
/// the original numbers the loop's 2 labels, the first copy, 3 more, the
/// rest of the function, then each later copy (1 label first, 2 for the
/// ones after), as it numbers a partly unrolled loop's copies (gold u31
/// b2-z3, l78b v02: `if`s in the copies at 40, 47, 52, 57, 62, the
/// function's own labels ending at 33).
pub const UNR_SKIP2: u32 = u32::MAX - 144;
pub const UNR_SKIP3: u32 = u32::MAX - 145;
pub const UNR_LATE1: u32 = u32::MAX - 146;
pub const UNR_LATE2: u32 = u32::MAX - 147;
pub const UNR_LATE_END: u32 = u32::MAX - 148;

/// A loop's body holding a loop unrolled whole: the loop itself is not
/// unrolled (NOUNRNEST; gold probe m07un a1-a6).
pub fn holds_unrolled(s: &Stmt) -> bool {
    match s {
        Stmt::Empty(l) => *l == UNR_SKIP2,
        Stmt::Block(v, ..) => v.iter().any(holds_unrolled),
        Stmt::If(_, a, b, _) => holds_unrolled(a) || b.as_ref().map_or(false, |b| holds_unrolled(b)),
        Stmt::While(_, b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => holds_unrolled(b),
        _ => false,
    }
}

/// A body whose last statement is a loop unrolled whole.
pub fn ends_unrolled(s: &Stmt) -> bool {
    match s {
        Stmt::Block(v, ..) => v.iter().any(|x| matches!(x, Stmt::Empty(l) if *l == UNR_SKIP2)) || v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, ends_unrolled),
        _ => false,
    }
}

thread_local! {
    /// The for loops made from whiles: their (while, step, last) lines.
    static WHILE_FORS: std::cell::RefCell<Vec<(u32, u32, u32)>> = const { std::cell::RefCell::new(vec![]) };
}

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

fn the_var(e: &Expr) -> Option<&VarRef> {
    let mut e = e;
    while let ExprKind::Cast(x, _) = &e.kind {
        e = x;
    }
    match &e.kind {
        ExprKind::Var(v) => Some(v),
        _ => None,
    }
}

fn is_v(e: &Expr, v: &VarRef) -> bool {
    the_var(e).map_or(false, |w| Rc::ptr_eq(w, v))
}

/// The counter's step: +k or -k.
fn step_of(e: &Expr, v: &VarRef) -> Option<i64> {
    match &e.kind {
        ExprKind::IncDec(inc, _, x) if is_v(x, v) => Some(if *inc { 1 } else { -1 }),
        ExprKind::Assign(Some(BinOp::Add), x, k) if is_v(x, v) => konst(k),
        ExprKind::Assign(Some(BinOp::Sub), x, k) if is_v(x, v) => konst(k).map(|k| -k),
        ExprKind::Cast(x, _) => step_of(x, v),
        _ => None,
    }
}

/// The values the counter takes, if the loop runs 1 to 5 times.
fn trips(a: i64, op: BinOp, k: i64, s: i64) -> Option<Vec<i64>> {
    if s == 0 {
        return None;
    }
    let test = |x: i64| match op {
        BinOp::Lt => x < k,
        BinOp::Le => x <= k,
        BinOp::Gt => x > k,
        BinOp::Ge => x >= k,
        _ => false,
    };
    let mut out = vec![];
    let mut x = a;
    while test(x) {
        out.push(x);
        if out.len() > 5 {
            return None;
        }
        x += s;
    }
    if out.is_empty() {
        return None;
    }
    Some(out)
}

/// Something in the body the copies cannot hold: a break or continue of
/// this loop, a loop, a goto or label, a case, the counter written or its
/// address taken.
fn blocked(s: &Stmt, v: &VarRef) -> bool {
    let mut bad = false;
    fn go(s: &Stmt, v: &VarRef, bad: &mut bool) {
        match s {
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Goto(..) | Stmt::Label(..) | Stmt::Case(..) | Stmt::Default(_) | Stmt::Asm(..) => *bad = true,
            Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) => *bad = true,
            Stmt::Block(b, ..) => b.iter().for_each(|x| go(x, v, bad)),
            Stmt::If(_, a, b, _) => {
                go(a, v, bad);
                if let Some(b) = b {
                    go(b, v, bad);
                }
            }
            Stmt::Decl(d, _) if Rc::ptr_eq(d, v) => *bad = true,
            _ => {}
        }
    }
    go(s, v, &mut bad);
    walk_stmt(s, &mut |e| match &e.kind {
        ExprKind::Assign(_, x, _) | ExprKind::IncDec(_, _, x) if is_v(x, v) => bad = true,
        ExprKind::Addr(x) if is_v(x, v) => bad = true,
        _ => {}
    });
    bad
}

fn subst_e(e: &mut Expr, v: &VarRef, k: i64) {
    if let ExprKind::Var(w) = &e.kind {
        if Rc::ptr_eq(w, v) {
            e.kind = ExprKind::Const(k);
        }
        return;
    }
    match &mut e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            subst_e(a, v, k);
            subst_e(b, v, k);
        }
        ExprKind::Cond(a, b, c) => {
            subst_e(a, v, k);
            subst_e(b, v, k);
            subst_e(c, v, k);
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => subst_e(x, v, k),
        ExprKind::Call(g, args) => {
            subst_e(g, v, k);
            args.iter_mut().for_each(|a| subst_e(a, v, k));
        }
        ExprKind::Builtin(_, args) => args.iter_mut().for_each(|a| subst_e(a, v, k)),
        _ => {}
    }
    // (the constant folded in)
    if matches!(e.kind, ExprKind::Bin(..) | ExprKind::Un(..) | ExprKind::Cast(..)) {
        let x = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: e.ty.clone(), line: e.line });
        *e = crate::parse::fold_expr(x);
    }
}

fn subst_s(s: &mut Stmt, v: &VarRef, k: i64) {
    match s {
        Stmt::Expr(e) => subst_e(e, v, k),
        Stmt::Block(b, ..) => b.iter_mut().for_each(|x| subst_s(x, v, k)),
        Stmt::If(c, a, b, _) => {
            subst_e(c, v, k);
            subst_s(a, v, k);
            if let Some(b) = b {
                subst_s(b, v, k);
            }
        }
        Stmt::Return(Some(e), _) => subst_e(e, v, k),
        Stmt::Decl(d, _) => {
            let mut init = d.borrow_mut().init.take();
            if let Some(Init::Expr(e)) = init.as_mut() {
                subst_e(e, v, k);
            }
            d.borrow_mut().init = init;
        }
        _ => {}
    }
}

/// The counter's reads outside the loop.
fn reads_outside(whole: &Stmt, lp: *const Stmt, v: &VarRef) -> bool {
    let mut n = 0;
    fn go(s: &Stmt, lp: *const Stmt, v: &VarRef, n: &mut usize) {
        if std::ptr::eq(s, lp) {
            return;
        }
        let mut one = |e: &Expr| walk_expr(e, &mut |x| if is_v(x, v) { *n += 1 });
        match s {
            Stmt::Expr(e) | Stmt::Return(Some(e), _) | Stmt::Switch(e, ..) => one(e),
            _ => {}
        }
        match s {
            Stmt::Block(b, ..) => b.iter().for_each(|x| go(x, lp, v, n)),
            Stmt::If(c, a, b, _) => {
                one(c);
                go(a, lp, v, n);
                if let Some(b) = b {
                    go(b, lp, v, n);
                }
            }
            Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => {
                one(c);
                go(b, lp, v, n);
            }
            Stmt::For(i, c, st, b, ..) => {
                for e in [i, c, st].into_iter().flatten() {
                    one(e);
                }
                go(b, lp, v, n);
            }
            Stmt::Switch(_, b, _) => go(b, lp, v, n),
            Stmt::Decl(d, _) => {
                if let Some(Init::Expr(e)) = &d.borrow().init {
                    one(e);
                }
            }
            _ => {}
        }
    }
    go(whole, lp, v, &mut n);
    n > 0
}

/// A body whose continues are all `if (c) continue;` among its own
/// statements: `if (!c) { the rest }` (NOFULLUNRCONT; probe l78b v12, as
/// the original's code: `MOVW A, _ga; BNE L; INCW @RW0; L:`).
fn no_cont(body: &Stmt) -> Option<Stmt> {
    if std::env::var("NOFULLUNRCONT").is_ok() {
        return None;
    }
    let Stmt::Block(v, l1, l2) = body else { return None };
    let is_cont = |s: &Stmt| matches!(s, Stmt::Continue(_)) || matches!(s, Stmt::Block(w, ..) if w.len() == 1 && matches!(w[0], Stmt::Continue(_)));
    let mut out: Vec<Stmt> = vec![];
    for x in v.iter().rev() {
        match x {
            Stmt::If(c, a, None, line) if is_cont(a) => {
                let rest = std::mem::take(&mut out);
                let rest: Vec<Stmt> = rest.into_iter().rev().collect();
                let nc = Expr { kind: ExprKind::Un(UnOp::LNot, Box::new(c.clone())), ty: Ty::int(), line: c.line };
                out.push(Stmt::If(nc, Box::new(Stmt::Block(rest, *l1, *l2)), None, *line));
            }
            x => out.push(x.clone()),
        }
    }
    out.reverse();
    Some(Stmt::Block(out, *l1, *l2))
}

/// `v = a; while (v op k) { ...; v++; }`: the same as a for
/// (NOFULLUNRWH; probe l78b v18).
fn while_as_for(init: &Stmt, w: &Stmt) -> Option<Stmt> {
    if std::env::var("NOFULLUNRWH").is_ok() {
        return None;
    }
    let (Stmt::Expr(i), Stmt::While(c, body, lw, _, llast)) = (init, w) else { return None };
    let Stmt::Block(v, l1, l2) = &**body else { return None };
    let (Some(Stmt::Expr(st)), rest) = (v.last(), &v[..v.len().saturating_sub(1)]) else { return None };
    let ExprKind::Assign(None, x, _) = &i.kind else { return None };
    let var = the_var(x)?;
    step_of(st, var)?;
    let b = Stmt::Block(rest.to_vec(), *l1, *l2);
    WHILE_FORS.with(|w| w.borrow_mut().push((*lw, st.line, *llast)));
    Some(Stmt::For(Some(i.clone()), Some(c.clone()), Some(st.clone()), Box::new(b), *lw, st.line, *llast))
}

fn plan(s: &Stmt) -> Option<(VarRef, Vec<i64>, i64)> {
    let Stmt::For(Some(init), Some(c), Some(st), body, ..) = s else { return None };
    let nb;
    let body = if blocked_cont(body) {
        nb = no_cont(body)?;
        &nb
    } else {
        &**body
    };
    let ExprKind::Assign(None, x, a) = &init.kind else { return None };
    let v = the_var(x)?.clone();
    {
        let b = v.borrow();
        if b.global || b.addr_taken || !matches!(b.storage, Storage::Auto | Storage::Register) || !b.ty.is_integer() || b.ty.q & Q_VOLATILE != 0 {
            return None;
        }
        let sz = b.ty.size(&Model::default());
        if sz != 2 && sz != 4 {
            return None;
        }
    }
    let a = konst(a)?;
    let mut c = c;
    while let ExprKind::Cast(y, _) = &c.kind {
        c = y;
    }
    let ExprKind::Bin(op, l, r) = &c.kind else { return None };
    if !is_v(l, &v) {
        return None;
    }
    let k = konst(r)?;
    let s = step_of(st, &v)?;
    let t = trips(a, *op, k, s)?;
    if blocked(body, &v) {
        return None;
    }
    let fin = t.last().unwrap() + s;
    Some((v, t, fin))
}

/// Unrolls the loops it can in `body`, the whole function's.
pub fn full_unroll(body: &mut Stmt) {
    if std::env::var("NOFULLUNR").is_ok() {
        return;
    }
    WHILE_FORS.with(|w| w.borrow_mut().clear());
    whiles(body);
    let whole = body.clone();
    go(body, &whole, false);
}

/// The while forms that would be unrolled made fors.
fn whiles(s: &mut Stmt) {
    match s {
        Stmt::Block(b, ..) => {
            b.iter_mut().for_each(whiles);
            let mut k = 0;
            while k + 1 < b.len() {
                if let Some(f) = while_as_for(&b[k], &b[k + 1]) {
                    if plan(&f).is_some() {
                        b.remove(k);
                        b[k] = f;
                    }
                }
                k += 1;
            }
        }
        Stmt::If(_, a, b, _) => {
            whiles(a);
            if let Some(b) = b {
                whiles(b);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(.., b, _, _, _) => whiles(b),
        _ => {}
    }
}

fn go(s: &mut Stmt, whole: &Stmt, inl: bool) {
    // (inner loops first: one holding a loop is not unrolled, but its
    // inner loop is; judged before the inner one is unrolled)
    let outer = plan(s).is_some();
    match s {
        Stmt::Block(b, ..) => b.iter_mut().for_each(|x| go(x, whole, inl)),
        Stmt::If(_, a, b, _) => {
            go(a, whole, inl);
            if let Some(b) = b {
                go(b, whole, inl);
            }
        }
        Stmt::Switch(_, b, _) => go(b, whole, inl),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) => go(b, whole, true),
        Stmt::For(.., b, _, _, _) => go(b, whole, true),
        _ => {}
    }
    if !outer {
        return;
    }
    let Some((v, t, fin)) = plan(s) else { return };
    let Stmt::For(Some(init), _, _, body0, lfor, lstep, llast) = &*s else { return };
    let nb;
    let body = if blocked_cont(body0) {
        let Some(b) = no_cont(body0) else { return };
        nb = Box::new(b);
        &nb
    } else {
        body0
    };
    let line = *lfor;
    let (lstep, llast, linit) = (*lstep, *llast, init.line);
    // (a line marker alone)
    let mark = |l: u32| Stmt::Empty(l | 0x4000_0000);
    let ity = init.ty.clone();
    // (the loop's place in the whole function, found by its for line and
    // the counter)
    let mut lp: *const Stmt = std::ptr::null();
    fn find(x: &Stmt, line: u32, v: &VarRef, out: &mut *const Stmt) {
        match x {
            Stmt::For(Some(i), .., b, l, _, _) => {
                if *l == line && matches!(&i.kind, ExprKind::Assign(None, y, _) if is_v(y, v)) {
                    *out = x as *const Stmt;
                }
                find(b, line, v, out);
            }
            Stmt::Block(b, ..) => b.iter().for_each(|y| find(y, line, v, out)),
            Stmt::If(_, a, b, _) => {
                find(a, line, v, out);
                if let Some(b) = b {
                    find(b, line, v, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => find(b, line, v, out),
            _ => {}
        }
    }
    find(whole, line, &v, &mut lp);
    if lp.is_null() {
        return;
    }
    let after = reads_outside(whole, lp, &v);
    // (the lines, as the original marks them: the init's; each copy's
    // own, then the body's last; then the body's last and the step's
    // once for each time round (probe l78d m1, m2 with -g))
    // (in another loop at -O 3 too (NOINLNMARK; gold probe m07un); the
    // marks keep cse_block from sharing `i * 2` over the copies, which the
    // original does at -O 3 but not at -O 4: probe l78b v03, open)
    let ln = std::env::var("NOFULLUNRLN").is_err() && (!inl || std::env::var("NOINLNMARK").is_err() || crate::opt::OPT_LEVEL.with(|l| l.get()) >= 4);
    // (an empty body: the init's line alone (NOFULLUNREMP; gold u36 c.c c3,
    // c4 at -O 3))
    fn bare(s: &Stmt) -> bool {
        match s {
            Stmt::Empty(_) => true,
            Stmt::Block(v, ..) => v.iter().all(bare),
            _ => false,
        }
    }
    let emp = std::env::var("NOFULLUNREMP").is_err() && bare(body);
    // (made from a while: its own line, then each copy's step line, and
    // the body's last once for each time round (NOFULLUNRWHL; gold u32
    // n.c b))
    let wh = std::env::var("NOFULLUNRWHL").is_err() && WHILE_FORS.with(|w| w.borrow().contains(&(line, lstep, llast)));
    let mut out = vec![];
    if ln {
        if !crate::deadloop::after_dead(line, linit) {
            out.push(mark(linit));
        }
        if wh {
            out.push(mark(line));
        }
    }
    let lbl = std::env::var("NOFULLUNRLBL").is_err();
    for (i, k) in t.iter().enumerate() {
        if lbl {
            out.push(Stmt::Empty(match i {
                0 => UNR_SKIP2,
                1 => UNR_LATE1,
                _ => UNR_LATE2,
            }));
        }
        // (an empty body: no copies, their labels only (NOFULLUNREMPB))
        if emp && std::env::var("NOFULLUNREMPB").is_err() {
            if lbl {
                out.push(Stmt::Empty(if i == 0 { UNR_SKIP3 } else { UNR_LATE_END }));
            }
            continue;
        }
        let mut b = (**body).clone();
        subst_s(&mut b, &v, *k);
        drop_nops(&mut b);
        // (a block's statements in the list themselves, for kmerge; not
        // in another loop, whose shape the later passes weigh (probe
        // l78b v03 at -O 3: its counter in RW5))
        match b {
            Stmt::Block(v, ..) if !inl => out.extend(v),
            b => out.push(b),
        }
        if ln && !emp {
            out.push(mark(if wh { lstep } else { llast }));
        }
        if lbl {
            out.push(Stmt::Empty(if i == 0 { UNR_SKIP3 } else { UNR_LATE_END }));
        }
    }
    // (and one more after the last, at the function's end: seen in the
    // next function's late numbers, one more for each loop (gold u31 p1,
    // q2-q22))
    // (an empty body run once: not (NOFULLUNREMPT; gold u36 e1.c-e5.c))
    if lbl && !(emp && t.len() == 1 && std::env::var("NOFULLUNREMPT").is_err()) {
        out.push(Stmt::Empty(UNR_LATE1));
        out.push(Stmt::Empty(UNR_LATE_END));
    }
    // (the counter's final value: set before the lines, with no line of
    // its own (NOFULLUNRFIN; gold u32 p.c a: `MOVN A, #3; MOVW RW4, A`
    // between the last copy's line and the step lines))
    let fin_first = std::env::var("NOFULLUNRFIN").is_err();
    let fin_st = |l: u32| {
        let vt = v.borrow().ty.clone();
        let lv = Expr { kind: ExprKind::Var(v.clone()), ty: vt.clone(), line: l };
        let kv = Expr { kind: ExprKind::Const(fin), ty: vt.clone(), line: l };
        Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(lv), Box::new(kv)), ty: ity.clone(), line: l })
    };
    if after && fin_first {
        out.push(fin_st(0));
    }
    if ln && !emp {
        for _ in &t {
            out.push(mark(llast));
            if !wh {
                out.push(mark(lstep));
            }
        }
    }
    if after && !fin_first {
        out.push(fin_st(line));
    }
    *s = Stmt::Block(out, line, line);
}

/// `x += 0` and the like a copy is left with: gone (a plain variable,
/// element or member, not volatile; probes l78a a3, e3: `g += 0` is no
/// code at -O 3).
fn drop_nops(s: &mut Stmt) {
    fn nop(e: &Expr) -> bool {
        let ExprKind::Assign(Some(op), x, k) = &e.kind else { return false };
        if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr) || konst(k) != Some(0) {
            return false;
        }
        let mut pure = x.ty.q & Q_VOLATILE == 0;
        walk_expr(x, &mut |y| match &y.kind {
            ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) => pure = false,
            ExprKind::Var(v) if v.borrow().ty.q & Q_VOLATILE != 0 => pure = false,
            ExprKind::Deref(p) if p.ty.pointee().map_or(true, |t| t.q & Q_VOLATILE != 0) => pure = false,
            _ => {}
        });
        pure
    }
    match s {
        Stmt::Block(b, ..) => b.iter_mut().for_each(drop_nops),
        Stmt::If(_, a, b, _) => {
            drop_nops(a);
            if let Some(b) = b {
                drop_nops(b);
            }
        }
        // (its line kept)
        Stmt::Expr(e) if nop(e) => *s = Stmt::Empty(e.line | 0x4000_0000),
        _ => {}
    }
}

/// A continue among the body's statements (not inside a loop or switch,
/// which the body may not hold anyway).
fn blocked_cont(s: &Stmt) -> bool {
    match s {
        Stmt::Continue(_) => true,
        Stmt::Block(b, ..) => b.iter().any(blocked_cont),
        Stmt::If(_, a, b, _) => blocked_cont(a) || b.as_ref().map_or(false, |b| blocked_cont(b)),
        _ => false,
    }
}
