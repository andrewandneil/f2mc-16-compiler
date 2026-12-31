//! Floating point (`float` and `double`): the rules learnt from the
//! original compiler's output.  See FLOAT-NOTES.md for how each was found.
//!
//! A child module of `codegen`, so that it can extend `Gen` with the float
//! code generation while the hooks in codegen.rs stay small.
//!
//! A `double` never lives in A: it is computed on the stack.  Its value is
//! pushed high long first, so that the stack holds it in memory order; the
//! `...L` helpers take their operands there and leave their result there
//! (FADDL: two doubles in, one out; DTOI: one in, the int in A; ITOD: the
//! int in A, the double pushed).  A function returning a double is given,
//! in A, the address of eight bytes where it stores its result (the
//! highest eight bytes of the caller's argument block).

use super::*;
use std::cell::RefCell;

/// A float helper that takes its right operand in RL2.
pub(crate) fn reads_rl2(h: &str) -> bool {
    matches!(h, "FADD" | "FSUB" | "FMUL" | "FDIV" | "FCMP")
}

/// A double (or long double: the same eight bytes).
pub(super) fn dbl(t: &Ty) -> bool {
    t.is_float() && t.size(&Model::default()) == 8
}

/// A single-precision float.
pub(super) fn sgl(t: &Ty) -> bool {
    t.is_float() && t.size(&Model::default()) == 4
}

/// Evaluating `e` calls something: a function or a helper (a conversion
/// between float and double included).
pub(super) fn heavy(e: &Expr) -> bool {
    // (a converted leaf the statement copied first: read from its slot
    // (NOFRTREEHS))
    if citem(e) && held_conv(e) {
        return false;
    }
    if calls_helper(e) || fcopy(e) || fneg(e).is_some() {
        return true;
    }
    let mut h = false;
    crate::ast::walk_expr(e, &mut |x| {
        if let ExprKind::Cast(a, _) = &x.kind {
            h |= x.ty.is_float() && a.ty.is_float() && dbl(&x.ty) != dbl(&a.ty);
        }
    });
    h
}

/// `-x`, x a double in memory at a known place: read before a helper
/// call on the other operand, copied to a temporary with its sign byte
/// flipped (NODNEGSNAP; gold probe l30_negd v1-v9).
pub(super) fn negl(e: &Expr) -> Option<&Expr> {
    let e = strip_dcasts(e);
    match &e.kind {
        ExprKind::Un(UnOp::Neg, x) if !fard() && dbl(&e.ty) && dconst_bits(e).is_none() && std::env::var("NODNEGSNAP").is_err() => {
            let x = strip_dcasts(x);
            (dbl(&x.ty) && is_lvalue(x) && matches!(x.kind, ExprKind::Var(..) | ExprKind::Member(..) | ExprKind::Deref(..))).then_some(x)
        }
        _ => None,
    }
}

/// A double operation whose left operand is copied to a temporary by a
/// block copy (MOVSI, counting in RW0) before the right one is worked out
/// (NOSNAPCOPY; gold probe l31_xcmp, fuzz seed 697).
pub(crate) fn snap_copy(e: &Expr) -> bool {
    if std::env::var("NOSNAPCOPY").is_ok() || fard() {
        return false;
    }
    match &e.kind {
        ExprKind::Bin(op, a, b) if (is_cmp_op(*op) || matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)) && dbl(&strip_dcasts(a).ty) && dbl(&a.ty) => {
            let a = strip_dcasts(a);
            heavy(b) && (snap(a) && !matches!(a.kind, ExprKind::Var(..)) || negl(a).map_or(false, |x| !matches!(x.kind, ExprKind::Var(..))))
        }
        _ => false,
    }
}

/// -O 4 (and -K SIZE/SPEED): `A op h`, op `-` or `/`, A an operation of
/// the same family and h a conversion: h worked out first, into a slot
/// (NODHOIST; probes l32_rf h5, h6, h11, l35 n9, n11).
pub(super) fn hoist_b(op: BinOp, a: &Expr, b: &Expr) -> bool {
    let fam = |o: BinOp| matches!(o, BinOp::Mul | BinOp::Div);
    matches!(op, BinOp::Sub | BinOp::Div)
        && crate::opt::OPT_LEVEL.with(|l| l.get()) >= 4
        && !fard()
        && std::env::var("NODHOIST").is_err()
        && matches!(&strip_dcasts(a).kind, ExprKind::Bin(o, x, y) if matches!(o, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) && fam(*o) == fam(op) && crate::freassoc::plain(x) && crate::freassoc::plain(y))
        && matches!(&b.kind, ExprKind::Cast(x, _) if !dbl(&x.ty) && crate::freassoc::plain(x))
}

pub(crate) fn dcopy_rw0(level: u32, skip: bool, rt: usize) -> bool {
    level == 0 && skip && (2..=4).contains(&rt) && DCOPY.with(|c| c.get()) && std::env::var("NOSNAPCOPY").is_err()
}

fn is_cmp_op(op: BinOp) -> bool {
    matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne)
}

/// A double lvalue reached through a pointer or an index: read before a helper call on the other
/// operand, it is first copied to a temporary (NODSNAP; gold probe
/// d15_lspill).
pub(super) fn snap(e: &Expr) -> bool {
    if fcopy(e) || negl(e).is_some() {
        return true;
    }
    if std::env::var("NODSNAP").is_ok() {
        return false;
    }
    // (the statement's copy of it already taken (NODCSE))
    let se = strip_dcasts(e);
    if DCSE.with(|d| d.borrow().iter().any(|(x, _)| crate::codegen::same_lvalue(x, se)))
        || DCSE_PLAN.with(|d| d.borrow().iter().any(|(x, t, _)| *t != usize::MAX && crate::codegen::same_lvalue(x, se)))
    {
        return false;
    }
    if HELD4.with(|h| h.get()) {
        return false;
    }
    fn mem(e: &Expr) -> bool {
        match &e.kind {
            // (a named object is read in place: only a member, an element
            // or an object through a pointer (d06_order f1, f12))
            ExprKind::Member(..) => true,
            ExprKind::Deref(_) => true,
            _ => false,
        }
    }
    let e = strip_dcasts(e);
    dbl(&e.ty) && is_lvalue(e) && mem(e)
}

/// snap(a) for the left of a `/` or `-` with a worked-out right: only for
/// a value stored to a double; returned, converted or tested, the right
/// operand first and the left read in place (NOSNAPCTX; gold probe l59
/// c1-c8 at -O 0, l61 b1, fuzz seed 973 f0).
fn snap_nc(a: &Expr) -> bool {
    snap(a) && (SNAPOK.with(|c| c.get()) || fcopy(a) || negl(a).is_some() || std::env::var("NOSNAPCTX").is_ok())
}

/// snap(a) for the left of a commutative operation with a worked-out
/// right: as snap_nc, and for a leaf a reordered chain put first (gold
/// probe l59 c5, l50 h1).
fn snap_c(a: &Expr) -> bool {
    snap(a) && (SNAPOK.with(|c| c.get()) || fcopy(a) || negl(a).is_some() || crate::freassoc::hoisted(strip_dcasts(a)) || std::env::var("NOSNAPCTX").is_ok())
}

/// The bits of a constant double.  (Both -0.0 and a denormal become +0:
/// the original's constants never hold either.)
pub(super) fn dconst_bits(e: &Expr) -> Option<u64> {
    // (a float -(x - x) converted: not a constant; the float's zero made
    // and negated at run time, then FTOD: -0.0 (NOFNEGZCV; probe l63 n1-n6
    // at -O 1 and -K SPEED; fuzz seed 973 f0 at -K SPEED, wrong value
    // before: +0.0, so 41.0 / -(a - a) was +inf))
    if std::env::var("NOFNEGZCV").is_err() && matches!(&e.kind, ExprKind::Cast(x, _) if sgl(&x.ty) && matches!(x.kind, ExprKind::Un(UnOp::Neg, _)) && dconst_value(x) == Some(0.0)) {
        return None;
    }
    let v = dconst_value(e)?;
    let b = v.to_bits();
    if v == 0.0 || (b >> 52) & 0x7ff == 0 {
        return Some(0);
    }
    Some(b)
}

/// A float constant's truth (NOFKTEST).
pub(super) fn const_truth(e: &Expr) -> Option<bool> {
    dconst_value(e).map(|v| v != 0.0)
}

fn dconst_value(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::FConst(v) => Some(*v),
        ExprKind::Const(k) => Some(if e.ty.is_signed() || !e.ty.is_integer() { *k as f64 } else { *k as u64 as f64 }),
        ExprKind::Cast(x, _) => {
            let v = dconst_value(x)?;
            Some(if sgl(&e.ty) { v as f32 as f64 } else { v })
        }
        ExprKind::Un(UnOp::Neg, x) => dconst_value(x).map(|v| -v),
        ExprKind::Un(UnOp::Plus, x) => dconst_value(x),
        _ => None,
    }
}

fn strip_dcasts(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Cast(x, _) if dbl(&e.ty) && dbl(&x.ty) => strip_dcasts(x),
        _ => e,
    }
}

pub(super) fn is_lvalue(e: &Expr) -> bool {
    matches!(strip_dcasts(e).kind, ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_))
}

/// A call whose arguments or result involve a double (or a float passed
/// where no prototype gives its type).
fn d_call_kind(e: &Expr) -> bool {
    let ExprKind::Call(f, args) = &e.kind else { return false };
    let ft = f.ty.func().cloned();
    dbl(&e.ty)
        || args.iter().enumerate().any(|(i, a)| dbl(&a.ty) || sgl(&a.ty) && promoted(ft.as_deref(), i))
        // (float arguments held while a later one calls)
        || std::env::var("NOFPRE").is_err() && { let n = pre_count(args); n > 0 && args[..n].iter().any(|a| sgl(&a.ty) && heavy(a)) }
}

/// Argument `i` of a call through `ft` has no prototyped type: a float is
/// passed as a double.
fn promoted(ft: Option<&crate::ast::FuncTy>, i: usize) -> bool {
    match ft {
        Some(f) => !f.proto || i >= f.params.len(),
        None => true,
    }
}

fn dcast(a: &Expr) -> Expr {
    Expr { kind: ExprKind::Cast(Box::new(a.clone()), true), ty: Ty::base(crate::ast::Base::Double), line: a.line }
}

// ---------------------------------------------------------------- temporaries
//
// A computed double kept for later goes to an eight-byte frame temporary:
// the lowest one free, freed when it is read back.  A discarded double
// result keeps its temporary to the end of the function.  The temporaries
// are laid out after the word-aligned locals.

#[derive(Default)]
struct DtState {
    slots: Vec<VarRef>,
    busy: Vec<bool>,
    // planning: the most in use at once
    plan: bool,
    max: usize,
    // planning: the slots at the frame's top
    front: Vec<usize>,
    // -O 0: front slots of a left operand spilled past a ?:, never taken
    // for anything else (kept for the code generation too) (NODCONDFH)
    hold: Vec<usize>,
    // far data: the slots used so far
    top: usize,
    // planning: the slots some code takes (alloc_slot, not alloc_hidden)
    used: Vec<bool>,
}

/// Far data, and a double read from anything but a named variable: copied
/// into a slot first, then from there (NOFARDTMP; gold probe l01_cp: `x =
/// *px`, `x = s.d`, `x = xa[i]` go through an eight-byte temporary,
/// `x = y` and `s.d = x` do not; struct copies never do).
/// Far data: a double object other than a named variable, read only by
/// copying it (MEMCPYFF) into a slot: it calls something, so it is
/// heavy, and it is always snapped (NOFARDOP; gold probes l05_ctx,
/// l06_ord, l07_bin).
pub(super) fn fcopy(e: &Expr) -> bool {
    let e = strip_dcasts(e);
    fard() && dbl(&e.ty) && matches!(e.kind, ExprKind::Member(..) | ExprKind::Deref(_))
}

/// Far data: MEMCPYFF for a double copy is declared once for each kind
/// of copy used: from one named object or slot to another (an argument's
/// copy too), from anything else to one, from one to anything else, the
/// seven bytes of a negation; struct copies are one more kind (NOMCKIND;
/// gold probes mc m1-m15, n1-n10, q1-q12).
pub(super) fn memcpy_kind(h: &str) -> Option<String> {
    if h != "MEMCPYFF" || std::env::var("NOMCKIND").is_ok() {
        return None;
    }
    DKIND.with(|c| c.get()).map(|k| format!("MEMCPYFF#{}", k))
}

/// A slot done with: free at once, or (far data) at the statement's end
/// (gold probes l07_bin b3, l05_ctx c17: an argument's or a commutative
/// left operand's slot is not taken again in the statement).
fn pend_free(t: usize) {
    if fard() {
        FAR_PEND.with(|p| p.borrow_mut().push(t));
    } else {
        free_slot(t);
    }
}

fn flush_pend() {
    for t in FAR_PEND.with(|p| std::mem::take(&mut *p.borrow_mut())) {
        free_slot(t);
    }
}

/// The arguments held before any is pushed (pre_count); far data: every
/// double object too, copied to its slot (gold probe l05_ctx c1, c17; a
/// computed last one is pushed at once: d07_args f2).
fn held_count(args: &[Expr]) -> usize {
    let n = pre_count(args);
    if fard() {
        if let Some(k) = args.iter().rposition(|a| dbl(&a.ty) && is_lvalue(a)) {
            return n.max(k + 1);
        }
    }
    n
}

/// Argument `i`, not a double, is worked out at its push: it needs no
/// helper itself and no later argument calls a function (a helper for a
/// later one, or a double's copy, is done before any push, and holds
/// nothing up) (NOARGTURN; gold probes ag, ah: held before, the values ran
/// out of registers and one was lost).
thread_local! {
    /// Functions whose calls keep every held argument in the frame: those
    /// the registers did not do for, generated again (NOHOLDRETRY).
    pub(crate) static HOLD_FNS: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
    /// The function being generated is one of them.
    pub(crate) static HOLD_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn hold_all() -> bool {
    HOLD_ALL.with(|c| c.get())
}

fn in_turn(args: &[Expr], i: usize) -> bool {
    !dbl(&args[i].ty) && !heavy(&args[i]) && !args[i + 1..].iter().any(crate::codegen::has_call) && std::env::var("NOARGTURN").is_err()
}

pub(super) fn set_dkind(k: Option<u8>) {
    DKIND.with(|c| c.set(k));
}

/// The kind of a double copy from `r` to `l` (memcpy_kind).
fn copy_kind(l: &Expr, r: &Expr) -> u8 {
    let plain = |e: &Expr| matches!(strip_dcasts(e).kind, ExprKind::Var(_));
    match (plain(r), plain(l)) {
        (true, true) => 1,
        (false, _) => 2,
        (true, false) => 3,
    }
}

/// Far data: a double negated (not a constant), made by the byte copy into
/// a slot of its own (gold probe d07_args f8: `g1(-x)`).  Its operand.
pub(super) fn fneg(e: &Expr) -> Option<&Expr> {
    let e = strip_dcasts(e);
    match &e.kind {
        ExprKind::Un(UnOp::Neg, a) if fard() && dbl(&e.ty) && dconst_bits(e).is_none() && std::env::var("NOFARNEG").is_err() => Some(strip_dcasts(a)),
        _ => None,
    }
}

/// A double being copied by MEMCPYFF (far data).
pub(super) fn in_far_dcopy() -> bool {
    fard() && DCOPY.with(|c| c.get()) && std::env::var("NOFDCNOSAVE").is_err()
}

/// The function's data is far, the far double rules on (NOFARDOP).
pub(super) fn fard() -> bool {
    FARD.with(|c| c.get()) && std::env::var("NOFARDOP").is_err()
}

fn far_dtmp(r: &Expr) -> bool {
    FARD.with(|c| c.get()) && std::env::var("NOFARDTMP").is_err() && !matches!(strip_dcasts(r).kind, ExprKind::Var(_))
}

/// As far_dtmp, for `l = r`: -O 1, a named variable copied into at once
/// (gold probe l23_o1cp).
fn far_dtmp_to(l: &Expr, r: &Expr) -> bool {
    far_dtmp(r) && !(crate::opt::OPT_LEVEL.with(|v| v.get()) >= 1 && matches!(strip_dcasts(l).kind, ExprKind::Var(_)) && std::env::var("NOFARO1CP").is_err())
}

thread_local! {
    /// far data: slots kept to the statement's end
    static FAR_PEND: RefCell<Vec<usize>> = const { RefCell::new(vec![]) };
    /// the kind of the double copy being made (memcpy_kind)
    static DKIND: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    /// the function's data is far (-model COMPACT, LARGE)
    static FARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// a float or long argument held in a register for a call being made:
    /// no member snapshot by MOVSI, which counts in RW0 (NOSNAPHELD; gold
    /// probe o21_held h4)
    static HELD4: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Working out the value of an assignment to a double (snap).
    static SNAPOK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// -O 0: the next front slot goes before the others (NODCONDFF)
    static FRONT_FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// -O 0: a pointer word at the frame's top planned (NOPINW)
    static PLAN_PINW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// -O 0: with it a float's old value in a long word below it
    static PLAN_PINWF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// -O 0: the pinned address kept in that word: its offset, and where
    /// RW0 was last loaded from it (NOPINW)
    static PINW: std::cell::Cell<Option<(i32, usize)>> = const { std::cell::Cell::new(None) };
    /// x * 0.0 nested: the inner zero's slots kept until the whole product
    /// is done (NOZNEST)
    static ZHOLD: RefCell<Option<Vec<usize>>> = const { RefCell::new(None) };
    /// a double ?:'s arms copied with a value held in RW0 (NODCQSAVE)
    pub(super) static DCQSAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// -O 1: floats converted to double for a call's held arguments, the
    /// slots holding them, while the call's arguments are worked out
    static CONV_AVAIL: RefCell<Vec<(Expr, Mem)>> = const { RefCell::new(vec![]) };
    static FRONT_NEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// doubles read more than once in the statement: their copies
    static DCSE: RefCell<Vec<(Expr, Mem)>> = const { RefCell::new(vec![]) };
    /// their slots and the reads still to come (the slot free after the
    /// last: NODCSEFREE)
    static DCSE_LEFT: RefCell<Vec<(usize, usize)>> = const { RefCell::new(vec![]) };
    /// the planner's
    static DCSE_PLAN: RefCell<Vec<(Expr, usize, usize)>> = const { RefCell::new(vec![]) };
}

/// -O 1 and up: the doubles in memory (members, elements, through
/// pointers) an expression or return statement reads more than once, the
/// statement free of calls and stores but its own (NODCSE; gold probe
/// o14_dcse).
fn dcse_items(s: &Stmt) -> Vec<Expr> {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 || std::env::var("NODCSE").is_ok() {
        return vec![];
    }
    let e = match s {
        Stmt::Expr(e) => e,
        Stmt::Return(Some(e), _) => e,
        _ => return vec![],
    };
    // (an op='s object read too)
    let r = match &e.kind {
        ExprKind::Assign(None, _, r) => &**r,
        _ => e,
    };
    let lhs: Option<&Expr> = None;
    let mut bad = false;
    if let ExprKind::Assign(Some(_), l, r2) = &e.kind {
        crate::ast::walk_expr(l, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)));
        crate::ast::walk_expr(r2, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)));
    }
    if !matches!(&e.kind, ExprKind::Assign(Some(_), ..)) {
        // (a call at the root: its arguments copied as one statement,
        // before it is made (NODCSECALL; probe l66h h8 at -O 1))
        match &r.kind {
            ExprKind::Call(_, args) if std::env::var("NODCSECALL").is_err() => args.iter().for_each(|a| crate::ast::walk_expr(a, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)))),
            _ => crate::ast::walk_expr(r, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))),
        }
    }
    if bad {
        return vec![];
    }
    let r = match &e.kind {
        ExprKind::Assign(Some(_), l, r2) => {
            let mut n = vec![];
            crate::ast::walk_expr(l, &mut |y| if dbl(&y.ty) && matches!(y.kind, ExprKind::Member(..) | ExprKind::Deref(_)) { n.push(y.clone()) });
            let mut items = dcse_pick(n.into_iter().chain({
                let mut m = vec![];
                crate::ast::walk_expr(r2, &mut |y| if dbl(&y.ty) && matches!(y.kind, ExprKind::Member(..) | ExprKind::Deref(_)) && y.ty.q & crate::ast::Q_VOLATILE == 0 { m.push(y.clone()) });
                m
            }).collect());
            // (a compound's reordered right side: its worked-out leaves too
            // (freassoc cmpd_mul; probe l75h))
            if std::env::var("NOFRCMPDH").is_err() {
                for g in crate::freassoc::hgroups(e.line).into_iter().chain(crate::freassoc::hgroups(r2.line)) {
                    let found = |x: &Expr| { let mut f = false; crate::ast::walk_expr(r2, &mut |y| f |= dsame(x, y)); f };
                    if g.iter().all(|x| found(x)) {
                        for x in g {
                            if !items.iter().any(|y| dsame(&x, y)) {
                                items.push(x);
                            }
                        }
                    }
                }
            }
            return items;
        }
        _ => r,
    };
    let mut seen: Vec<(Expr, usize)> = vec![];
    crate::ast::walk_expr(r, &mut |y| {
        if dbl(&y.ty) && matches!(y.kind, ExprKind::Member(..) | ExprKind::Deref(_)) && y.ty.q & crate::ast::Q_VOLATILE == 0 {
            match seen.iter_mut().find(|(x, _)| crate::codegen::same_lvalue(x, y)) {
                Some(p) => p.1 += 1,
                None => seen.push((y.clone(), 1)),
            }
        }
    });
    let _ = lhs;
    let mut items: Vec<Expr> = seen.iter().filter(|(_, n)| *n >= 2).map(|(x, _)| x.clone()).collect();
    // (-O 4: a reordered chain's worked-out leaves, copied first in source
    // order (freassoc, NOFRTREEHS; probe l54))
    for g in crate::freassoc::hgroups(e.line) {
        let found = |x: &Expr| { let mut f = false; crate::ast::walk_expr(r, &mut |y| f |= dsame(x, y)); f };
        if g.iter().all(|x| found(x)) {
            for x in g {
                if !items.iter().any(|y| dsame(&x, y)) {
                    items.push(x);
                }
            }
        }
    }
    items
}

thread_local! {
    /// Statement copies made at their first read, not at the start, with
    /// their reads (code generation; planning).
    static DLAZY: RefCell<Vec<(Expr, usize)>> = const { RefCell::new(vec![]) };
    static PLAZY: RefCell<Vec<(Expr, usize)>> = const { RefCell::new(vec![]) };
    /// their slots, once made
    static DLAZY_TS: RefCell<Vec<usize>> = const { RefCell::new(vec![]) };
    static PLAZY_TS: RefCell<Vec<usize>> = const { RefCell::new(vec![]) };
}

fn has_item(e: &Expr, x: &Expr) -> bool {
    let mut f = false;
    crate::ast::walk_expr(e, &mut |y| f |= dbl(&y.ty) && dsame(x, y));
    f
}

/// A statement copy of an object whose first read comes after a left
/// operand worked out: made there, that operand spilled first
/// (NODCSELAZY; probes wc7 c1, c4-c8, c10, c12 at -O 1: `((d * c) -
/// gd[1]) - (gd[1] + d)` is d * c to -8, gd[1] to -16; first read before
/// any: at the start, c2, c3, c11).
fn dcse_lazy(s: &Stmt, x: &Expr) -> bool {
    if std::env::var("NODCSELAZY").is_ok() || citem(x) {
        return false;
    }
    fn lz(e: &Expr, x: &Expr) -> bool {
        match &e.kind {
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div), a, b) if dbl(&e.ty) => {
                if has_item(a, x) {
                    // (a right operand of `-` or `/` worked out first: made
                    // after it (probe wc6 h1, h2, h11))
                    if bfirst(*op, a, b) && !has_item(b, x) {
                        return true;
                    }
                    return lz(a, x);
                }
                if !has_item(b, x) {
                    return false;
                }
                if heavy(a) && !hoist_b(*op, a, b) {
                    return true;
                }
                lz(b, x)
            }
            ExprKind::Un(_, y) | ExprKind::Cast(y, _) => lz(y, x),
            ExprKind::Assign(None, _, r) => lz(r, x),
            // (arguments made left to right (probe l66h h8); one worked
            // out before the first read: not known, at the start)
            // (after an argument worked out, made in turn when it is held:
            // l69f f7)
            ExprKind::Call(_, args) => match args.iter().position(|a| has_item(a, x)) {
                Some(i) if !args[..i].iter().any(|a| dbl(&a.ty) && heavy(a)) => lz(&args[i], x),
                Some(_) => std::env::var("NODCSELAZYARG").is_err(),
                _ => false,
            },
            _ => false,
        }
    }
    // (a reordered chain's worked-out leaf: at the start (probe wc6 h3,
    // h7 at -K SPEED))
    match s {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => !crate::freassoc::hgroups(e.line).iter().flatten().any(|y| dsame(y, x)) && lz(e, x),
        _ => false,
    }
}

/// The lazy copies to make before a held argument: read in it, not in the
/// ones before, one of which is worked out.
fn lazy_take_arg(list: &'static std::thread::LocalKey<RefCell<Vec<(Expr, usize)>>>, before: &[Expr], a: &Expr) -> Vec<(Expr, usize)> {
    lazy_take_args(list, before, std::slice::from_ref(a))
}

fn lazy_take_args(list: &'static std::thread::LocalKey<RefCell<Vec<(Expr, usize)>>>, before: &[Expr], these: &[Expr]) -> Vec<(Expr, usize)> {
    if !before.iter().any(|y| dbl(&y.ty) && heavy(y)) {
        return vec![];
    }
    list.with(|l| {
        let mut l = l.borrow_mut();
        let mut out = vec![];
        let mut i = 0;
        while i < l.len() {
            if these.iter().any(|a| has_item(a, &l[i].0)) && !before.iter().any(|y| has_item(y, &l[i].0)) {
                out.push(l.remove(i));
            } else {
                i += 1;
            }
        }
        out
    })
}

/// A held argument the statement copied: pushed from the copy in its turn
/// (NODCSEARG; probe l69f f3, f5, f10).
fn dcse_arg(a: &Expr) -> bool {
    std::env::var("NODCSEARG").is_err() && dbl(&a.ty) && is_lvalue(a) && held_any(a)
}

/// `a op b`, op `-` or `/`: b worked out before a.
fn bfirst(op: BinOp, a: &Expr, b: &Expr) -> bool {
    matches!(op, BinOp::Sub | BinOp::Div) && heavy(b) && (!heavy(a) || hoist_b(op, a, b)) && std::env::var("NODCSELAZYB").is_err()
}

/// The lazy copies to make at `a op b` with b worked out first: read in
/// a, not in b.
fn lazy_take_b(list: &'static std::thread::LocalKey<RefCell<Vec<(Expr, usize)>>>, op: BinOp, a: &Expr, b: &Expr) -> Vec<(Expr, usize)> {
    if !bfirst(op, a, b) {
        return vec![];
    }
    list.with(|l| {
        let mut l = l.borrow_mut();
        let mut out = vec![];
        let mut i = 0;
        while i < l.len() {
            if has_item(a, &l[i].0) && !has_item(b, &l[i].0) {
                out.push(l.remove(i));
            } else {
                i += 1;
            }
        }
        out
    })
}

/// The lazy copies to make at `a op b`: read in b, not in a, a worked out
/// first.
fn lazy_take(list: &'static std::thread::LocalKey<RefCell<Vec<(Expr, usize)>>>, op: BinOp, a: &Expr, b: &Expr) -> Vec<(Expr, usize)> {
    if !heavy(a) || hoist_b(op, a, b) {
        return vec![];
    }
    list.with(|l| {
        let mut l = l.borrow_mut();
        let mut out = vec![];
        let mut i = 0;
        while i < l.len() {
            if has_item(b, &l[i].0) && !has_item(a, &l[i].0) {
                out.push(l.remove(i));
            } else {
                i += 1;
            }
        }
        out
    })
}

/// Anything the statement copied first, still in its slot.
fn held_any(e: &Expr) -> bool {
    DCSE.with(|d| d.borrow().iter().any(|(x, _)| dsame(x, e)))
        || DCSE_PLAN.with(|d| d.borrow().iter().any(|p| p.1 != usize::MAX && dsame(&p.0, e)))
}

/// A conversion the statement copied first, still in its slot.
fn held_conv(e: &Expr) -> bool {
    DCSE.with(|d| d.borrow().iter().any(|(x, _)| citem(x) && dsame(x, e)))
        || DCSE_PLAN.with(|d| d.borrow().iter().any(|p| p.1 != usize::MAX && citem(&p.0) && dsame(&p.0, e)))
}

/// The same statement copy: the same lvalue, or the same conversion of
/// the same lvalue to a double (a reordered chain's worked-out leaf).
fn dsame(x: &Expr, e: &Expr) -> bool {
    if crate::codegen::same_lvalue(x, e) {
        return true;
    }
    match (&x.kind, &e.kind) {
        (ExprKind::Cast(a, _), ExprKind::Cast(b, _)) => dbl(&x.ty) && dbl(&e.ty) && !dbl(&a.ty) && a.ty.size(&Model::default()) == b.ty.size(&Model::default()) && a.ty.is_float() == b.ty.is_float() && a.ty.is_signed() == b.ty.is_signed() && (crate::codegen::same_lvalue(a, b) || std::env::var("NOFRTREEHF").is_err() && matches!(a.kind, ExprKind::Bin(..)) && eq_expr(a, b)),
        (ExprKind::Bin(..), ExprKind::Bin(..)) => dbl(&x.ty) && dbl(&e.ty) && eq_expr(x, e),
        _ => false,
    }
}

/// A statement copy that is a value worked out (a conversion, or an
/// operation of another family a reordered chain takes as a leaf), not an
/// object read.
fn citem(x: &Expr) -> bool {
    matches!(x.kind, ExprKind::Cast(..) | ExprKind::Bin(..))
}

/// The same expression, structurally (operations, conversions, objects,
/// constants).
fn eq_expr(x: &Expr, e: &Expr) -> bool {
    if x.ty.size(&Model::default()) != e.ty.size(&Model::default()) || x.ty.is_float() != e.ty.is_float() || x.ty.is_signed() != e.ty.is_signed() {
        return false;
    }
    match (&x.kind, &e.kind) {
        (ExprKind::Bin(o1, a1, b1), ExprKind::Bin(o2, a2, b2)) => o1 == o2 && (eq_expr(a1, a2) && eq_expr(b1, b2) || matches!(o1, BinOp::Add | BinOp::Mul) && eq_expr(a1, b2) && eq_expr(b1, a2)),
        (ExprKind::Un(o1, a1), ExprKind::Un(o2, a2)) => o1 == o2 && eq_expr(a1, a2),
        (ExprKind::Cast(a1, _), ExprKind::Cast(a2, _)) => eq_expr(a1, a2),
        (ExprKind::FConst(v1), ExprKind::FConst(v2)) => v1.to_bits() == v2.to_bits(),
        (ExprKind::Const(k1), ExprKind::Const(k2)) => k1 == k2,
        (ExprKind::Var(..) | ExprKind::Member(..) | ExprKind::Deref(_), _) => crate::codegen::same_lvalue(x, e),
        _ => false,
    }
}

fn dcse_pick(v: Vec<Expr>) -> Vec<Expr> {
    let mut seen: Vec<(Expr, usize)> = vec![];
    for y in v {
        match seen.iter_mut().find(|(x, _)| crate::codegen::same_lvalue(x, &y)) {
            Some(p) => p.1 += 1,
            None => seen.push((y, 1)),
        }
    }
    seen.into_iter().filter(|(_, n)| *n >= 2).map(|(x, _)| x).collect()
}

/// How many times `s` reads `x`.
fn dcse_reads(s: &Stmt, x: &Expr) -> usize {
    let e = match s {
        Stmt::Expr(e) => e,
        Stmt::Return(Some(e), _) => e,
        _ => return 0,
    };
    let mut n = 0;
    if let ExprKind::Assign(Some(_), l, _) = &e.kind {
        crate::ast::walk_expr(l, &mut |y| if dbl(&y.ty) && matches!(y.kind, ExprKind::Member(..) | ExprKind::Deref(_)) && crate::codegen::same_lvalue(x, y) { n += 1 });
    }
    let r = match &e.kind {
        ExprKind::Assign(_, _, r) => &**r,
        _ => e,
    };
    crate::ast::walk_expr(r, &mut |y| if dbl(&y.ty) && (matches!(y.kind, ExprKind::Member(..) | ExprKind::Deref(_)) && crate::codegen::same_lvalue(x, y) || citem(x) && dsame(x, y)) { n += 1 });
    n
}

thread_local! {
    static DT: RefCell<DtState> = RefCell::new(DtState::default());
    /// a double being copied: through DTB on both sides
    static DCOPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A block copy of a double: through DTB wherever it is.
pub(super) fn dtb_copy() -> bool {
    DCOPY.with(|c| c.get())
}

fn alloc_slot() -> usize {
    DT.with(|d| {
        let mut d = d.borrow_mut();
        // (a held front slot: only for its own value (NODCONDFH))
        let mine = FRONT_FIRST.with(|c| c.get());
        let free = |k: usize| d.busy.get(k).map_or(true, |b| !b);
        // (planned: a held slot is one no other value had before, so the
        // code generation, which knows them all from the start, skips
        // the same ones (fuzz seed 46 at -O 0))
        let fresh = d.busy.len();
        // (far data: the highest free slot of those used, else a new one
        // (NOFARDOP; gold probe l07_bin b4))
        // (near data too: the highest free slot of those used so far, a
        // new one only when none is free (NOSLOTHI; gold probes o26_s203
        // r1, o28_orq q1: `d = (b * c) + (double)gi` three times takes
        // the first slot, then a second one twice))
        let high = (fard() || std::env::var("NOSLOTHI").is_err()).then(|| (0..d.top).rev().find(|&k| free(k) && !d.hold.contains(&k)).unwrap_or(d.top));
        let i = mine.then(|| d.hold.iter().copied().find(|&k| free(k))).flatten()
            .or_else(|| (mine && d.plan).then_some(fresh))
            .or(high)
            .unwrap_or_else(|| (0..).find(|&k| free(k) && !d.hold.contains(&k)).unwrap());
        while d.busy.len() <= i {
            d.busy.push(false);
        }
        if std::env::var("DBGSLOT").is_ok() {
            eprintln!("alloc {} plan={} busy={:?} hold={:?} top={} mine={}", i, d.plan, d.busy, d.hold, d.top, mine);
            if std::env::var("DBGSLOTBT").is_ok() {
                eprintln!("{}", std::backtrace::Backtrace::force_capture());
            }
        }
        d.busy[i] = true;
        d.top = d.top.max(i + 1);
        if d.plan {
            while d.used.len() <= i {
                d.used.push(false);
            }
            d.used[i] = true;
            d.max = d.max.max(i + 1);
            if FRONT_NEXT.with(|c| c.replace(false)) && !d.front.contains(&i) {
                if FRONT_FIRST.with(|c| c.replace(false)) {
                    d.front.insert(0, i);
                    if std::env::var("NODCONDFH").is_err() {
                        d.hold.push(i);
                    }
                } else {
                    d.front.push(i);
                }
            }
        }
        i
    })
}

/// A converted left operand with a negated double variable on the right:
/// two slots taken and given back, none of them used, so that the next
/// statement's first slot is the higher (NOFNEGHID; gold probes wc2 k2,
/// k3, k7, k12 and h3-h5 at -K SIZE: `gff = gff * -b;` then a statement
/// with two slots takes -16 first; k1: the frame does not grow).
fn neg_hidden(a: &Expr, b: &Expr, lh: bool) {
    if std::env::var("NOFNEGHID").is_ok() {
        return;
    }
    let conv = matches!(&strip_dcasts(a).kind, ExprKind::Cast(x, _) if !dbl(&x.ty)) || matches!(&a.kind, ExprKind::Cast(x, _) if !dbl(&x.ty));
    let negv = matches!(&strip_dcasts(b).kind, ExprKind::Un(UnOp::Neg, x) if is_lvalue(x) && dbl(&strip_dcasts(x).ty));
    if conv && negv || lh {
        hidden2();
    }
}

/// The right operand a conversion the statement copied first, still in
/// its slot, the left one worked out: a slot of its own taken and given
/// back beside it (NOHELDHID; probe l74e e1, e2: `gs.f = (b * b) /
/// (double)k; gl = -(double)gl;` at -O 4, the second statement's slot
/// -16; fuzz seed 1028 f2).
fn held_hidden(a: &Expr, b: &Expr) -> Option<usize> {
    if std::env::var("NOHELDHID").is_ok() || !(citem(b) && held_conv(b)) || !nonvar(a) {
        return None;
    }
    alloc_hidden()
}

fn hidden2() {
    let h: Vec<usize> = (0..2).filter_map(|_| alloc_hidden()).collect();
    for t in h {
        free_slot(t);
    }
}

/// Not a plain variable or a constant: an element, a member, `*p`, a
/// conversion or a value worked out.
fn nonvar(a: &Expr) -> bool {
    // (one the statement copied first is read from its slot as a
    // variable (probe wc6 h1 at -O 1))
    let a = strip_dcasts(a);
    !matches!(a.kind, ExprKind::Var(_)) && dconst_bits(a).is_none() && !held_any(a)
}

/// An operation whose right operand is a double element, member or `*p`
/// read in place, its left one not a plain variable: two slots taken and
/// given back, as for a negated variable above, so that the result's own
/// slot, when it is spilled, is the higher (NOLVHID; probes wc6 j1-j10,
/// j13, k3 at -O 0, -O 1, -K SPEED: `((d * c) - gd[1]) - (a * b)` spills
/// the left to -16; `((d * c) - a)` to -8, k8).
fn lv_hidden(a: &Expr, b: &Expr) -> bool {
    if std::env::var("NOLVHID").is_ok() {
        return false;
    }
    let x = strip_dcasts(b);
    nonvar(a) && is_lvalue(x) && !matches!(x.kind, ExprKind::Var(_)) && dbl(&x.ty) && !held_any(x)
}

/// The same for a right operand hoisted into a slot (probes wc6 h1, h3,
/// h9: `(gd[1] - (d * c)) - (gd[1] + d)`; a plain variable on the left:
/// none, k13, h7).
fn hoist_hidden(nv: bool) {
    if std::env::var("NOLVHID").is_err() && nv {
        hidden2();
    }
}

/// The right operand's value of an operation whose left one is in a slot:
/// given a slot of its own, though it stays on the stack (the highest
/// free one, else a new one; the frame holds only the slots some code
/// uses) (NOSLOTHID; gold probes o26_s203 r1, o28_orq q1: after
/// `d = (b * c) + (double)gi`, the next such statement's left operand
/// goes to a second slot, the one this took).
fn alloc_hidden() -> Option<usize> {
    if fard() || std::env::var("NOSLOTHI").is_ok() || std::env::var("NOSLOTHID").is_ok() {
        return None;
    }
    DT.with(|d| {
        let mut d = d.borrow_mut();
        let free = |k: usize| d.busy.get(k).map_or(true, |b| !b);
        let i = (0..d.top).rev().find(|&k| free(k) && !d.hold.contains(&k)).unwrap_or(d.top);
        while d.busy.len() <= i {
            d.busy.push(false);
        }
        d.busy[i] = true;
        d.top = d.top.max(i + 1);
        Some(i)
    })
}

fn free_slot(i: usize) {
    if std::env::var("DBGSLOT").is_ok() {
        eprintln!("free {}", i);
    }
    DT.with(|d| d.borrow_mut().busy[i] = false);
}

/// A zero product's slot freed, or held while an outer one is made.
fn zfree(i: usize) {
    if !ZHOLD.with(|h| h.borrow_mut().as_mut().map(|v| v.push(i)).is_some()) {
        free_slot(i);
    }
}

/// Runs f with the slots it frees by zfree held, then frees them.
fn zhold<R>(f: impl FnOnce() -> R) -> R {
    let prev = ZHOLD.with(|h| h.borrow_mut().replace(vec![]));
    let r = f();
    let got = ZHOLD.with(|h| std::mem::replace(&mut *h.borrow_mut(), prev));
    for t in got.unwrap_or_default() {
        zfree(t);
    }
    r
}

fn new_dtemp(line: u32, k: usize) -> VarRef {
    std::rc::Rc::new(std::cell::RefCell::new(Var {
        name: ".dt".into(),
        ty: Ty::base(crate::ast::Base::Double),
        storage: Storage::Auto,
        global: false,
        defined: true,
        has_init: false,
        offset: 0,
        param: false,
        id: u32::MAX - 20000 - k as u32,
        used: true,
        label: None,
        line,
        file: 0,
        init: None,
        addr_taken: false,
        ord: 0,
        referenced: true,
        implicit: false,
        implicit_read: 0,
    }))
}

/// The double temporaries `body` needs, planned before the frame is laid
/// out (as frame variables of type double, given offsets by the layout).
pub(super) fn plan_dtemps(body: &Stmt) -> Vec<VarRef> {
    plan_dtemps_f(body, false).0
}

/// The double temporaries, and which of them go at the frame's top.
pub(super) fn plan_dtemps_f(body: &Stmt, far: bool) -> (Vec<VarRef>, Vec<usize>) {
    FARD.with(|c| c.set(far));
    DT.with(|d| *d.borrow_mut() = DtState { plan: true, ..Default::default() });
    PLAN_PINW.with(|c| c.set(false));
    PLAN_PINWF.with(|c| c.set(false));
    let mut p = Planner;
    p.stmt(body);
    // (made as at -O 0 from a body already optimized: some to spare)
    let n = DT.with(|d| d.borrow().max) + if super::PLAIN_ON.with(|c| c.get()) { 8 } else { 0 };
    let front = DT.with(|d| d.borrow().front.clone());
    let hold = DT.with(|d| d.borrow().hold.clone());
    let slots: Vec<VarRef> = (0..n).map(|k| new_dtemp(0, k)).collect();
    // (a slot only taken hidden: left out of the frame, the others closing
    // up (NODTCOMPACT; gold probe wc2 h7: one slot after two hidden ones
    // at -8, LINK #8))
    if std::env::var("NODTCOMPACT").is_err() {
        let used = DT.with(|d| d.borrow().used.clone());
        for (k, v) in slots.iter().enumerate() {
            if !used.get(k).copied().unwrap_or(false) {
                v.borrow_mut().used = false;
            }
        }
    }
    DT.with(|d| *d.borrow_mut() = DtState { slots: slots.clone(), busy: vec![false; n], plan: false, max: 0, front: vec![], hold, top: 0, used: vec![] });
    (slots, front)
}

// ---------------------------------------------------------------- planning
//
// Mirrors the code generation below: which values go to temporaries.

struct Planner;

impl Planner {
    fn stmt(&mut self, s: &Stmt) {
        let mut items = dcse_items(s);
        let lazy: Vec<(Expr, usize)> = items.iter().filter(|x| dcse_lazy(s, x)).map(|x| (x.clone(), dcse_reads(s, x))).collect();
        items.retain(|x| !dcse_lazy(s, x));
        PLAZY.with(|l| *l.borrow_mut() = lazy);
        let cse: Vec<usize> = items.iter().map(|x| {
            // (a worked-out one: made into it, as the code does; an
            // operation before its slot is taken)
            if matches!(x.kind, ExprKind::Bin(..)) && std::env::var("NOFOPSLOT").is_err() {
                self.push(x);
                return alloc_slot();
            }
            let t = alloc_slot();
            if citem(x) {
                self.push(x);
            }
            t
        }).collect();
        DCSE_PLAN.with(|d| *d.borrow_mut() = items.iter().zip(&cse).map(|(x, t)| (x.clone(), *t, dcse_reads(s, x))).collect());
        self.stmt0(s);
        flush_pend();
        PLAZY.with(|l| l.borrow_mut().clear());
        let mut cse = cse;
        cse.extend(PLAZY_TS.with(|l| std::mem::take(&mut *l.borrow_mut())));
        let left: Vec<usize> = DCSE_PLAN.with(|d| d.borrow_mut().drain(..).map(|x| x.1).collect());
        for t in cse {
            if left.contains(&t) {
                free_slot(t);
            }
        }
    }

    fn zplan(&mut self, x: &Expr) {
        if zcomp(x) {
            let sx = strip_dcasts(x);
            if dbl(&sx.ty) {
                self.push(sx);
                let t = alloc_slot();
                zfree(t);
            } else {
                self.scan(sx);
            }
        } else if zmul_mem(x) {
            let t = alloc_slot();
            zfree(t);
        }
    }

    /// A read of a double in memory: a statement's copy's last, its slot
    /// free.
    fn lv_read(&mut self, e: &Expr) {
        if std::env::var("NODCSEFREE").is_ok() {
            return;
        }
        DCSE_PLAN.with(|d| {
            let mut d = d.borrow_mut();
            if let Some(p) = d.iter_mut().find(|p| p.1 != usize::MAX && dsame(&p.0, e)) {
                p.2 = p.2.saturating_sub(1);
                if p.2 == 0 {
                    free_slot(p.1);
                    p.1 = usize::MAX;
                }
            }
        });
    }

    fn stmt0(&mut self, s: &Stmt) {
        match s {
            Stmt::Expr(e) => self.effect(e),
            Stmt::Block(v, ..) => v.iter().for_each(|x| self.stmt(x)),
            // (a constant test, as the code generation has it (NOLITIF):
            // the live arm only; the dead arm's temporaries planned before
            // raised the slots the live code then chose, and one was given
            // no place (NODTLIT; probe l74q w2; fuzz seed 1175 f4 at -O 4,
            // which hung: wrong code))
            Stmt::If(c, a, b, line) if std::env::var("NODTLIT").is_err() && std::env::var("NOLITIF").is_err() && std::env::var("LITDEADF").is_err()
                && crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && matches!(c.kind, ExprKind::Const(_)) && *line != crate::opt::NOLINE
                && !crate::opt::KC_FOLDED.with(|m| m.borrow().contains(line)) =>
            {
                let ExprKind::Const(v) = c.kind else { unreachable!() };
                if v != 0 {
                    self.stmt(a);
                } else if let Some(b) = b {
                    self.stmt(b);
                }
            }
            Stmt::If(c, a, b, _) => {
                self.scan(c);
                self.stmt(a);
                if let Some(b) = b {
                    self.stmt(b);
                }
            }
            Stmt::While(c, b, ..) => {
                self.scan(c);
                self.stmt(b);
            }
            Stmt::DoWhile(b, c, ..) => {
                self.stmt(b);
                self.scan(c);
            }
            Stmt::For(i, c, st, b, ..) => {
                if let Some(i) = i {
                    self.effect(i);
                }
                if let Some(c) = c {
                    self.scan(c);
                }
                self.stmt(b);
                // (a loop the code unrolls: a second copy, whose slots are
                // those every later copy takes (NOPUNR; gold probe l77d h1:
                // the first copy's snapshot at -8, the others' at -16, the
                // right operand's hidden slot of the first))
                if std::env::var("NOPUNR").is_err() && crate::codegen::unr_of(i.as_ref()).map_or(false, |(_, p)| p.k as i64 + p.rem >= 2) {
                    self.stmt(b);
                }
                if let Some(st) = st {
                    self.effect(st);
                }
            }
            Stmt::Switch(c, b, _) => {
                self.scan(c);
                self.stmt(b);
            }
            Stmt::Return(Some(e), _) => {
                if dbl(&e.ty) && fard() {
                    // (far data, as d_return)
                    let se = strip_dcasts(e);
                    if fcopy(se) {
                        let t = alloc_slot();
                        free_slot(t);
                    } else if dconst_bits(se).is_none() && !is_lvalue(se) && !matches!(se.kind, ExprKind::Cond(..)) {
                        self.push(se);
                    } else if matches!(se.kind, ExprKind::Cond(..)) {
                        self.push(se);
                    }
                } else if dbl(&e.ty) {
                    let se = strip_dcasts(e);
                    // (-x, x worked out: into a slot, its sign flipped into
                    // the result as d_return does (NODRETNEG; gold probe
                    // o30_plan t1, fuzz seed 264))
                    if let (ExprKind::Un(UnOp::Neg, x), true, true) = (&se.kind, std::env::var("NODRETNEG").is_err(), dconst_bits(se).is_none()) {
                        let x = strip_dcasts(x);
                        if !is_lvalue(x) && dconst_bits(x).is_none() {
                            self.push(x);
                            if !(matches!(x.kind, ExprKind::Cond(..)) && std::env::var("NODRETNEGQ").is_err()) {
                                let t = alloc_slot();
                                free_slot(t);
                            }
                        }
                    } else if dconst_bits(e).is_none() && !is_lvalue(e) {
                        self.push(e);
                    }
                } else {
                    self.scan(e);
                }
            }
            _ => {}
        }
    }

    fn effect(&mut self, e: &Expr) {
        // (-O 0, a double ?: stored through a pointer: its word (NODCONDPIN))
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if crate::opt::OPT_LEVEL.with(|l| l.get()) == 0 && (dcond_pin_case(l, r) || fcond_pin_case(l, r)) {
                PLAN_PINW.with(|c| c.set(true));
            }
        }
        if let ExprKind::Assign(Some(op), l, r) = &e.kind {
            if pinw_case(l, r) {
                PLAN_PINW.with(|c| c.set(true));
                if pinw_float(l, r) {
                    PLAN_PINWF.with(|c| c.set(true));
                }
            }
            if let Some(t) = mixed_compound(*op, l, r) {
                self.scan(l);
                // (the left operand's copy: a temporary at the frame's top,
                // above the ?: ones (NODTFRONT; gold probe d18_order))
                FRONT_NEXT.with(|c| c.set(std::env::var("NODTFRONT").is_err()));
                self.scan(&t);
                FRONT_NEXT.with(|c| c.set(false));
                return;
            }
        }
        match &e.kind {
            ExprKind::Assign(op, l, r) if dbl(&l.ty) => self.assign(*op, l, r),
            ExprKind::IncDec(_, pre, x) if dbl(&x.ty) => {
                if fard() && !(crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && matches!(strip_dcasts(x).kind, ExprKind::Var(_))) {
                    if !*pre {
                        let t = alloc_slot();
                        free_slot(t);
                    }
                    let t = alloc_slot();
                    free_slot(t);
                }
            }
            ExprKind::Call(..) if dbl(&e.ty) => {
                self.call(e);
                alloc_slot();
            }
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.effect(b);
            }
            _ => self.scan(e),
        }
    }

    fn assign(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr) {
        let was = SNAPOK.with(|c| c.replace(true));
        self.assign0(op, l, r);
        SNAPOK.with(|c| c.set(was));
    }

    fn assign0(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr) {
        let e = Expr { kind: ExprKind::Assign(op, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.unqual(), line: r.line };
        // (the right operand's x * 0.0 alone only for a plain store: l op=
        // r works r out as an operand (NOZPLANOP; gold probe o30_plan t3,
        // fuzz seed 320))
        let zr = if op.is_none() || std::env::var("NOZPLANOP").is_ok() { Some(strip_dcasts(r)) } else { None };
        if let Some(x) = zmul(&e).or_else(|| zr.and_then(zmul)) {
            match znest(&e).or_else(|| zr.and_then(znest)) {
                Some(z) => zhold(|| {
                    self.push(z);
                    self.zplan(x);
                }),
                None => self.zplan(x),
            }
            return;
        }
        if let Some(op) = op {
            let b = Expr { kind: ExprKind::Bin(op, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.clone(), line: r.line };
            self.push(&b);
            if fard() && !(crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && matches!(strip_dcasts(l).kind, ExprKind::Var(_))) {
                let t = alloc_slot();
                free_slot(t);
            }
            return;
        }
        let r = strip_dcasts(r);
        if is_lvalue(r) && far_dtmp_to(l, r) {
            let t = alloc_slot();
            free_slot(t);
            return;
        }
        if dconst_bits(r).is_some() || is_lvalue(r) {
            return;
        }
        match &r.kind {
            ExprKind::Un(UnOp::Neg, a) if fard() && std::env::var("NOFARNEG").is_err() => {
                let a = strip_dcasts(a);
                let ts = if is_lvalue(a) && !fcopy(a) {
                    None
                } else {
                    if !is_lvalue(a) {
                        self.push(a);
                    }
                    Some(alloc_slot())
                };
                if !(crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && matches!(strip_dcasts(l).kind, ExprKind::Var(_))) {
                    let td = alloc_slot();
                    free_slot(td);
                }
                if let Some(t) = ts {
                    free_slot(t);
                }
            }
            ExprKind::Un(UnOp::Neg, a) => {
                if !is_lvalue(a) {
                    self.push(a);
                    let t = alloc_slot();
                    free_slot(t);
                } else if ptr_obj(a) {
                    let t = alloc_slot();
                    free_slot(t);
                }
            }
            ExprKind::Cond(c, a, b) => {
                self.scan(c);
                self.assign(None, l, a);
                self.assign(None, l, b);
            }
            ExprKind::Assign(None, l2, r2) => self.assign(None, l2, r2),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.assign(None, l, b);
            }
            ExprKind::IncDec(_, false, x) => {
                let t = alloc_slot();
                if fard() && !(crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && matches!(strip_dcasts(x).kind, ExprKind::Var(_))) {
                    let t2 = alloc_slot();
                    free_slot(t2);
                }
                free_slot(t);
            }
            // (-O 1: a ?:'s arm popped straight into its temporary, as
            // into a named variable (NOFARCONDO1; gold probe o12_cframe c1))
            _ if fard() && !(crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && (matches!(strip_dcasts(l).kind, ExprKind::Var(_)) || matches!(l.kind, ExprKind::Cond(..)) && std::env::var("NOFARCONDO1").is_err())) => {
                self.push(r);
                let t = alloc_slot();
                free_slot(t);
            }
            _ => self.push(r),
        }
    }

    /// Double roots inside a non-double expression.
    fn scan(&mut self, e: &Expr) {
        if let ExprKind::Assign(Some(op), l, r) = &e.kind {
            if let Some(t) = mixed_compound(*op, l, r) {
                if dbl(&l.ty) {
                    self.push(&t);
                } else {
                    self.scan(&t);
                }
                return;
            }
        }
        if dbl(&e.ty) {
            self.push(e);
            return;
        }
        match &e.kind {
            ExprKind::Bin(op, a, b) if is_cmp(*op) && (dbl(&a.ty) || dbl(&b.ty)) => self.cmp(a, b),
            ExprKind::Assign(op, l, r) if dbl(&l.ty) => self.assign(*op, l, r),
            ExprKind::Call(..) if d_call_kind(e) => self.call(e),
            ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
                self.scan(a);
                self.scan(b);
            }
            ExprKind::Un(_, a) | ExprKind::IncDec(_, _, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) => self.scan(a),
            ExprKind::Cond(a, b, c) => {
                self.scan(a);
                self.scan(b);
                self.scan(c);
            }
            ExprKind::Call(_, args) | ExprKind::Builtin(_, args) => args.iter().for_each(|x| self.scan(x)),
            _ => {}
        }
    }

    fn cmp(&mut self, a: &Expr, b: &Expr) {
        if dconst_bits(b) == Some(0) {
            self.push(a);
            return;
        }
        if !heavy(b) {
            self.push(a);
            self.push(b);
            return;
        }
        let ta = (heavy(a) || snap(a)).then(|| {
            self.push(a);
            alloc_slot()
        });
        self.push(b);
        let tb = alloc_slot();
        if let Some(t) = ta {
            free_slot(t);
        }
        free_slot(tb);
    }

    fn push(&mut self, e: &Expr) {
        if citem(e) && DCSE_PLAN.with(|d| d.borrow().iter().any(|p| p.1 != usize::MAX && citem(&p.0) && dsame(&p.0, e))) {
            self.lv_read(e);
            return;
        }
        let e = strip_dcasts(e);
        if dconst_bits(e).is_some() {
            return;
        }
        if let Some(x) = zmul(e) {
            match znest(e) {
                Some(z) => zhold(|| {
                    self.push(z);
                    self.zplan(x);
                }),
                None => self.zplan(x),
            }
            return;
        }
        match &e.kind {
            ExprKind::Member(..) | ExprKind::Deref(_) if fcopy(e) => {
                let t = alloc_slot();
                free_slot(t);
            }
            ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_) => self.lv_read(e),
            ExprKind::Un(UnOp::Neg, _) if fneg(e).is_some() => {
                let t = self.plan_fneg(fneg(e).unwrap());
                free_slot(t);
            }
            ExprKind::Un(UnOp::Neg, a) if dcondop(a) => self.push(a),
            ExprKind::Un(UnOp::Neg, a) if !is_lvalue(strip_dcasts(a)) && dconst_bits(a).is_none() => {
                self.push(a);
                let t = alloc_slot();
                free_slot(t);
            }
            ExprKind::Un(UnOp::Neg | UnOp::Plus, a) => self.push(a),
            ExprKind::Cast(x, _) => self.scan(x),
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div), a, b) => {
                let comm = matches!(op, BinOp::Add | BinOp::Mul);
                // (a ?: on the right first, the left in a slot if it is
                // computed (NODCONDF), as d_bin)
                let qf = std::env::var("NODCONDF").is_err() && dcondop(b) && (!comm || std::env::var("NODCONDRC").is_err());
                let lzb = lazy_take_b(&PLAZY, *op, a, b);
                let lzy = lazy_take(&PLAZY, *op, a, b);
                if !lzb.is_empty() {
                    self.push(b);
                    let tb = alloc_slot();
                    for (x, n) in lzb {
                        let t = alloc_slot();
                        DCSE_PLAN.with(|d| d.borrow_mut().push((x, t, n)));
                        PLAZY_TS.with(|l| l.borrow_mut().push(t));
                    }
                    self.push(a);
                    free_slot(tb);
                } else if !lzy.is_empty() {
                    // (as d_bin: the left spilled, the copies made)
                    self.push(a);
                    let ta = alloc_slot();
                    for (x, n) in lzy {
                        let t = alloc_slot();
                        DCSE_PLAN.with(|d| d.borrow_mut().push((x, t, n)));
                        PLAZY_TS.with(|l| l.borrow_mut().push(t));
                    }
                    if !heavy(b) {
                        free_slot(ta);
                        self.push(b);
                    } else if comm {
                        self.push(b);
                        free_slot(ta);
                    } else {
                        self.push(b);
                        let tb = alloc_slot();
                        free_slot(ta);
                        free_slot(tb);
                    }
                // (as the code: a ?: on the right with an arm worked out
                // too (NOPQFH; fuzz seed 1250 f1, refused before))
                } else if qf && dcond2(a) && (!(crate::opt::OPT_LEVEL.with(|l| l.get()) == 0 && !heavy(b) && std::env::var("NODCONDFF").is_err()) || std::env::var("NODCONDBOTH0").is_err()) {
                    self.push(a);
                    self.push(b);
                } else if qf && (!heavy(b) || std::env::var("NOPQFH").is_err()) {
                    let ta = (heavy(a) || snap(a)).then(|| {
                        self.push(a);
                        // (-O 0: at the frame's top, above the ?:'s
                        // (gold probe o43_dq g1))
                        let o0 = crate::opt::OPT_LEVEL.with(|l| l.get()) == 0 && std::env::var("NODCONDFF").is_err();
                        FRONT_NEXT.with(|c| c.set(o0));
                        FRONT_FIRST.with(|c| c.set(o0));
                        let t = alloc_slot();
                        FRONT_NEXT.with(|c| c.set(false));
                        FRONT_FIRST.with(|c| c.set(false));
                        t
                    });
                    self.push(b);
                    if let Some(t) = ta {
                        free_slot(t);
                    }
                } else if !heavy(b) {
                    // (decided before the pushes: a copy's last read gives
                    // it back (probe o14_dcse e7))
                    let lh = lv_hidden(a, b);
                    self.push(a);
                    let hh = held_hidden(a, b);
                    self.push(b);
                    if let Some(t) = hh {
                        free_slot(t);
                    }
                    neg_hidden(a, b, lh);
                } else if comm && !fcopy(b) && condl_first(a, b) {
                    self.push(a);
                    self.push(b);
                } else if comm && !fcopy(b) {
                    let lh = lv_hidden(b, a);
                    let ta = (heavy(a) || snap_c(a)).then(|| {
                        self.push(a);
                        alloc_slot()
                    });
                    self.push(b);
                    let h = ta.and_then(|_| alloc_hidden());
                    if let Some(t) = ta {
                        pend_free(t);
                    }
                    if let Some(t) = h {
                        free_slot(t);
                    }
                    if ta.is_none() && lh {
                        hidden2();
                    }
                } else if hoist_b(*op, a, b) {
                    let nv = nonvar(a);
                    self.push(b);
                    let tb = alloc_slot();
                    self.push(a);
                    free_slot(tb);
                    hoist_hidden(nv);
                } else if condop(a) {
                    self.push(a);
                    self.push(b);
                    let tb = alloc_slot();
                    free_slot(tb);
                } else {
                    let nv = nonvar(a);
                    let ta = (heavy(a) || snap_nc(a)).then(|| {
                        self.push(a);
                        alloc_slot()
                    });
                    self.push(b);
                    let tb = (!dcondop(b)).then(alloc_slot);
                    if let Some(t) = ta {
                        free_slot(t);
                    }
                    if let Some(t) = tb {
                        free_slot(t);
                    }
                    if ta.is_none() && tb.is_some() {
                        hoist_hidden(nv);
                    }
                }
            }
            ExprKind::Call(..) => self.call(e),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.push(b);
            }
            ExprKind::Cond(c, a, b) => {
                // (a ?: value: each arm stored to the ?:'s own frame
                // temporary, planned with the other ?: ones)
                self.scan(c);
                self.assign(None, e, a);
                self.assign(None, e, b);
            }
            _ => self.scan_children(e),
        }
    }

    /// As d_spill of a far negation: its slot, taken.
    fn plan_fneg(&mut self, a: &Expr) -> usize {
        let ts = if is_lvalue(a) && !fcopy(a) {
            None
        } else if fcopy(a) {
            Some(alloc_slot())
        } else {
            self.push(a);
            Some(alloc_slot())
        };
        let td = alloc_slot();
        if let Some(t) = ts {
            free_slot(t);
        }
        td
    }

    fn scan_children(&mut self, e: &Expr) {
        let mut v: Vec<&Expr> = vec![];
        match &e.kind {
            ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => v.extend([&**a, &**b]),
            ExprKind::Un(_, a) | ExprKind::IncDec(_, _, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) => v.push(a),
            ExprKind::Cond(a, b, c) => v.extend([&**a, &**b, &**c]),
            ExprKind::Call(_, args) => v.extend(args.iter()),
            _ => {}
        }
        for x in v {
            self.scan(x);
        }
    }

    fn call(&mut self, e: &Expr) {
        let ExprKind::Call(f, args) = &e.kind else { return };
        let ft = f.ty.func().cloned();
        let args: Vec<Expr> = args.iter().enumerate().map(|(i, a)| if sgl(&a.ty) && promoted(ft.as_deref(), i) { dcast(a) } else { a.clone() }).collect();
        let saved = held_count(&args);
        let mut held = vec![];
        let mut dargs = vec![];
        let h0 = HELD4.with(|h| h.get());
        // (as d_call: past two pairs of registers, the frame)
        let mut words = 0;
        for (ai, a) in args[..saved].iter().enumerate() {
            for (x, n) in lazy_take_arg(&PLAZY, &args[..ai], a) {
                let t = alloc_slot();
                DCSE_PLAN.with(|d| d.borrow_mut().push((x, t, n)));
                PLAZY_TS.with(|l| l.borrow_mut().push(t));
            }
            if const_of(a).is_some() || dconst_bits(a).is_some() || loc_arg(a) {
            } else if dcse_arg(a) {
                dargs.push(a.clone());
            } else if dbl(&a.ty) {
                if !is_lvalue(a) {
                    self.push(a);
                }
                held.push(alloc_slot());
            } else {
                self.scan(a);
                if held4(a) {
                    HELD4.with(|h| h.set(true));
                }
                if std::env::var("NOHELDSAFE").is_err() && !in_turn(&args, ai) && !matches!(strip_dcasts(a).kind, ExprKind::Var(_)) && !a.ty.is_struct() {
                    words += if a.ty.size(&crate::codegen::Model::default()) == 4 || a.ty.is_ptr() && fard() { 2 + (words & 1) } else { 1 };
                    if words > 4 || hold_all() {
                        held.push(alloc_slot());
                    }
                }
            }
        }
        // (lazy copies read in the arguments pushed at once: made now, after
        // the held ones (l69f f7))
        for (x, n) in lazy_take_args(&PLAZY, &args[..saved], &args[saved..]) {
            let t = alloc_slot();
            DCSE_PLAN.with(|d| d.borrow_mut().push((x, t, n)));
            PLAZY_TS.with(|l| l.borrow_mut().push(t));
        }
        for a in args[saved..].iter().rev() {
            if dbl(&a.ty) {
                self.push(a);
            } else {
                self.scan(a);
            }
        }
        HELD4.with(|h| h.set(h0));
        for a in dargs.iter().rev() {
            self.lv_read(a);
        }
        // (and for what its arguments use beside the plan)
        if hold_all() {
            for _ in 0..3 {
                held.push(alloc_slot());
            }
        }
        for t in held {
            pend_free(t);
        }
    }
}

/// A call's argument held in a register pair while the others are worked
/// out (as the planner can tell): a float or long, not a constant or an
/// object (NOSNAPHELD).
fn held4(a: &Expr) -> bool {
    std::env::var("NOSNAPHELD").is_err() && !dbl(&a.ty) && !is_lvalue(a) && const_of(a).is_none() && dconst_bits(a).is_none()
        && (a.ty.is_float() || a.ty.is_integer()) && a.ty.size(&crate::codegen::Model::default()) == 4
}

/// A double object other than a named variable (NONEGPTR).
fn ptr_obj(a: &Expr) -> bool {
    if std::env::var("NONEGPTR").is_ok() {
        return false;
    }
    // (a member of a named object too (gold probe o32_negp n4))
    !matches!(strip_dcasts(a).kind, ExprKind::Var(_))
}

/// A float object converted to double: the object (NOCONVCSE).
fn conv_key(e: &Expr) -> Option<&Expr> {
    if std::env::var("NOCONVCSE").is_ok() {
        return None;
    }
    match &e.kind {
        ExprKind::Cast(x, _) if dbl(&e.ty) && sgl(&x.ty) && is_lvalue(x) && x.ty.q & crate::ast::Q_VOLATILE == 0
            && !{ let mut f = false; crate::ast::walk_expr(x, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); f } => Some(&**x),
        _ => None,
    }
}

/// HELD4 put back as it was when a call is done.
struct HeldReset(bool);
impl Drop for HeldReset {
    fn drop(&mut self) {
        HELD4.with(|h| h.set(self.0));
    }
}

/// A double ?:, under casts (NODCONDOP).
fn dcondop(e: &Expr) -> bool {
    std::env::var("NODCONDOP").is_err() && matches!(strip_dcasts(e).kind, ExprKind::Cond(..))
}

/// A double ?: as the left operand when the right is one too (NODCONDBOTH).
fn dcond2(a: &Expr) -> bool {
    std::env::var("NODCONDBOTH").is_err() && dcondop(a) && dbl(&strip_dcasts(a).ty)
}

/// `-(?:)`, a double: the ?: (NODCONDOP).
fn negcond(e: &Expr) -> Option<&Expr> {
    match &strip_dcasts(e).kind {
        ExprKind::Un(UnOp::Neg, x) if dcondop(x) => Some(strip_dcasts(x)),
        _ => None,
    }
}

/// The arguments evaluated before any is pushed: those up to the last one
/// that calls something (the last argument itself is pushed at once).
fn pre_count(args: &[Expr]) -> usize {
    let n = args.len();
    match args.iter().rposition(heavy) {
        Some(c) if c + 1 == n => c,
        Some(c) => c + 1,
        None => 0,
    }
}

// ---------------------------------------------------------------- code

enum Held {
    Arg(Expr),
    Temp(usize),
    RegL(usize),
    Reg(usize),
    // in a double's slot: no register left
    SlotL(usize),
    SlotW(usize),
}

impl<'a> Gen<'a> {

    /// `a && b`, `a || b` as a value: a frame temporary set to 0, then
    /// to 1 when true.
    pub(super) fn bool_logic(&mut self, whole: &Expr) {
        // a frame temporary set to 0, then to 1 when true
        let f = self.f.as_mut().unwrap();
        let k = f.temp_next.min(f.temp_sizes.len().saturating_sub(1));
        let off: u32 = f.temp_sizes.get(k..).map(|x| x.iter().sum()).unwrap_or(3);
        let t = Mem::Frame(-(off.max(2) as i32));
        f.temp_next += 1;
        self.emit("MOVN", "A, #0");
        self.emit("MOVW", &format!("{}, A", t.fmt()));
        let ltrue = self.new_label();
        let lfalse = self.new_label();
        self.cond_other = Some(ltrue.clone());
        self.cond(whole, false, &lfalse);
        self.cond_other = None;
        self.label(&ltrue);
        self.emit("MOVN", "A, #1");
        self.emit("MOVW", &format!("{}, A", t.fmt()));
        self.label(&lfalse);
        self.emit("MOVW", &format!("A, {}", t.fmt()));
    }
    fn d_slot_off(&self, i: usize) -> i32 {
        DT.with(|d| d.borrow().slots.get(i).map(|v| v.borrow().offset))
            .unwrap_or(0)
    }

    fn d_alloc(&mut self) -> usize {
        let i = alloc_slot();
        if DT.with(|d| i >= d.borrow().slots.len()) {
            self.emit("???", "double temporary not planned");
        } else if self.d_slot_off(i) == 0 && std::env::var("NODSLOT0").is_err() {
            // (a slot planned but given no place: it would be @RW3+0, the
            // saved frame link (fuzz seed 1175))
            self.emit("???", "double temporary given no frame place");
        }
        i
    }

    fn d_tmem(&self, i: usize) -> Mem {
        Mem::Frame(self.d_slot_off(i))
    }

    /// The high long of a double at `m`.
    fn hi(m: &Mem) -> String {
        format!("{}+4", m.fmt())
    }

    /// A long constant pushed (zero: one word pushed twice).
    fn push_long_const(&mut self, k: u32) {
        if k == 0 {
            self.emit("MOVN", "A, #0");
            self.emit("PUSHW", "A");
            self.emit("PUSHW", "A");
        } else {
            self.load_const(k as i32 as i64, 4, true);
            self.emit("PUSHW", "AH");
            self.emit("PUSHW", "A");
        }
    }

    fn d_push_const(&mut self, bits: u64) {
        self.push_long_const((bits >> 32) as u32);
        self.push_long_const(bits as u32);
    }

    /// A double in memory pushed (negated: its sign flipped on the way).
    /// Where the last instructions, debug lines aside, pop the stack top
    /// into `m`: the index of the first.
    fn just_popped(&self, m: &Mem) -> Option<usize> {
        if self.level() < 1 || !matches!(m, Mem::Frame(_) | Mem::Sym(_, 0, Space::Near)) || std::env::var("NOKEEPD").is_ok() {
            return None;
        }
        let want = [
            ("POPW", "A".to_string()),
            ("POPW", "AH".to_string()),
            ("MOVL", format!("{}, A", m.fmt())),
            ("POPW", "A".to_string()),
            ("POPW", "AH".to_string()),
            ("MOVL", format!("{}, A", Self::hi(m))),
        ];
        let mut k = want.len();
        let mut i = self.out.len();
        while k > 0 {
            i = i.checked_sub(1)?;
            match &self.out[i] {
                Line::Dbg(_) => continue,
                Line::Ins(o, a) if *o == want[k - 1].0 && *a == want[k - 1].1 => k -= 1,
                _ => return None,
            }
        }
        Some(i)
    }

    /// -O 1: a double just popped into `m` and pushed again is instead
    /// copied from the stack into `m` and left there.  True if done.
    fn d_keep(&mut self, m: &Mem) -> bool {
        // (not with an argument held in RW0's pair: pushed again (NOSNAPHELD;
        // gold probe o21_held h4))
        if HELD4.with(|h| h.get()) {
            return false;
        }
        // (nor with RW0 holding a store's address, the pointer loaded
        // first: pushed again (NOSNAPRW0; probe l74g2 g1 at -O 1 and -O 3,
        // fuzz seed 1152 f4, which we refused with an internal error))
        if (self.rt > 0 || self.taken_mask & 1 != 0) && !self.rw0_skip && std::env::var("NOSNAPRW0").is_err() {
            return false;
        }
        let Some(i) = self.just_popped(m) else { return false };
        let tail: Vec<Line> = self.out.split_off(i).into_iter().filter(|x| matches!(x, Line::Dbg(_))).collect();
        let (addr, bank) = match m {
            Mem::Frame(_) => (("MOVEA", format!("A, {}", m.fmt())), "SPB"),
            _ => (("MOVW", format!("A, #{}", m.fmt())), "DTB"),
        };
        self.use_reg(0);
        self.use_reg(4);
        self.emit("MOVW", "RW4, RW0");
        self.emit(addr.0, &addr.1);
        self.emit("MOVW", "A, SP");
        self.emit("MOVW", "RW0, #8");
        self.emit("MOVSI", &format!("{}, SPB", bank));
        self.emit("MOVW", "RW0, RW4");
        self.out.extend(tail);
        true
    }

    fn d_push_mem(&mut self, m: &Mem, neg: bool) {
        if !neg && self.d_keep(m) {
            return;
        }
        self.emit("MOVL", &format!("A, {}", Self::hi(m)));
        if neg {
            self.emit0("SWAPW");
            self.emit("XORW", "A, #32768");
            self.emit("PUSHW", "A");
            self.emit("PUSHW", "AH");
        } else {
            self.emit("PUSHW", "AH");
            self.emit("PUSHW", "A");
        }
        self.emit("MOVL", &format!("A, {}", m.fmt()));
        self.emit("PUSHW", "AH");
        self.emit("PUSHW", "A");
    }

    /// The double on the stack top popped into memory.
    fn d_pop_mem(&mut self, m: &Mem) {
        self.emit("POPW", "A");
        self.emit("POPW", "AH");
        self.emit("MOVL", &format!("{}, A", m.fmt()));
        self.emit("POPW", "A");
        self.emit("POPW", "AH");
        self.emit("MOVL", &format!("{}, A", Self::hi(m)));
    }

    /// A double read: from the statement's copy of it if there is one
    /// (NODCSE).
    fn d_read_mem(&mut self, e: &Expr) -> Mem {
        let e = strip_dcasts(e);
        if let Some(m) = DCSE.with(|d| d.borrow().iter().find(|(x, _)| crate::codegen::same_lvalue(x, e)).map(|x| x.1.clone())) {
            self.dcse_used(e);
            return m;
        }
        self.d_mem(e)
    }

    /// A double lvalue as a memory operand (a pointer loaded into a
    /// register if need be).
    fn d_mem(&mut self, e: &Expr) -> Mem {
        let e = strip_dcasts(e);
        if let Some(m) = self.mem_operand(e) {
            return m;
        }
        if let Some(m) = self.ix_pinned(e) {
            return m;
        }
        if let Some(m) = self.reg_address(e) {
            // (optimized: a member's displacement added to the symbol just
            // added (NODFOLD; gold probe d05_mem))
            if let Mem::Reg(r, d) = m {
                let n = self.out.len();
                if d > 0 && self.level() >= 1 && std::env::var("NODFOLD").is_err() && n >= 2
                    && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOVW" && *a == format!("RW{}, A", r))
                    && matches!(&self.out[n - 2], Line::Ins(o, a) if o == "ADDW" && a.starts_with("A, #_") && !a[4..].contains(['+', '-']))
                {
                    if let Line::Ins(_, a) = &mut self.out[n - 2] {
                        *a = format!("{}+{}", a, d);
                    }
                    return Mem::Reg(r, 0);
                }
            }
            return m;
        }
        self.emit("???", "double operand");
        Mem::AtA
    }

    /// A double constant stored to memory: the low long first.
    fn d_store_const(&mut self, m: &Mem, bits: u64) {
        self.load_const(bits as u32 as i32 as i64, 4, true);
        self.emit("MOVL", &format!("{}, A", m.fmt()));
        self.load_const((bits >> 32) as u32 as i32 as i64, 4, true);
        self.emit("MOVL", &format!("{}, A", Self::hi(m)));
    }

    /// The value of the double expression `e` pushed on the stack.
    pub(super) fn d_push(&mut self, e: &Expr) {
        if PIN_EXACT.with(|c| c.get()) == 1 {
            PIN_EXACT.with(|c| c.set(2));
            self.d_push(e);
            PIN_EXACT.with(|c| c.set(1));
            return;
        }
        self.d_push_n(e, false)
    }

    fn d_push_n(&mut self, e: &Expr, neg: bool) {
        // (a reordered chain's converted leaf copied first: from its slot
        // (NOFRTREEHS))
        if citem(e) {
            if let Some(m) = DCSE.with(|d| d.borrow().iter().find(|(x, _)| citem(x) && dsame(x, e)).map(|x| x.1.clone())) {
                self.dcse_used(e);
                self.d_push_mem(&m, neg);
                return;
            }
        }
        // (a float converted again that a held argument holds converted:
        // pushed from its slot (NOCONVCSE; gold probe o21_held h4))
        if let Some(x) = conv_key(e) {
            if let Some(m) = CONV_AVAIL.with(|c| c.borrow().iter().find(|(y, _)| crate::codegen::same_lvalue(x, y)).map(|p| p.1.clone())) {
                self.d_push_mem(&m, neg);
                return;
            }
        }
        if self.d_zcopy(strip_dcasts(e)) {
            self.d_push_const(if neg && std::env::var("NODNEGZ").is_err() { 1 << 63 } else { 0 });
            return;
        }
        let e = strip_dcasts(e);
        if let Some(b) = dconst_bits(e) {
            // (-(0.0) left by x - x's late fold: -0.0 (NOZNEGPUSH; gold
            // probe o24_nz z1))
            let b = if b == 0 && matches!(e.kind, ExprKind::Un(UnOp::Neg, _)) && dconst_value(e).map_or(false, |v| v.is_sign_negative()) && std::env::var("NOZNEGPUSH").is_err() { 1 << 63 } else { b };
            // (zero too: b - 0.0 pushes -0.0 (gold probe o03_alg a9))
            let b = if neg && (b != 0 || std::env::var("NODNEGZ").is_err()) { b ^ (1 << 63) } else { b };
            self.d_push_const(b);
            return;
        }
        match &e.kind {
            ExprKind::Member(..) | ExprKind::Deref(_) if fcopy(e) => {
                let t = self.d_snap(e);
                self.d_push_temp(t, neg);
                return;
            }
            ExprKind::Un(UnOp::Neg, _) if fneg(e).is_some() => {
                let t = self.d_spill(e);
                self.d_push_temp(t, neg);
                return;
            }
            ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_) => {
                let m = self.d_read_mem(e);
                self.d_push_mem(&m, neg);
                return;
            }
            ExprKind::Un(UnOp::Neg, a) if is_lvalue(a) => {
                let m = self.d_read_mem(a);
                self.d_push_mem(&m, !neg);
                return;
            }
            ExprKind::Un(UnOp::Plus, a) => {
                self.d_push_n(a, neg);
                return;
            }
            // (a computed value negated: kept in a temporary, pushed from
            // it with its sign flipped (gold probe d16_neg))
            // (-(?:): pushed from the ?:'s temporary, its sign flipped
            // (NODCONDOP; gold probe o11_ice q5))
            ExprKind::Un(UnOp::Neg, a) if dcondop(a) => {
                let m = self.d_cond_temp(strip_dcasts(a));
                self.d_push_mem(&m, !neg);
                return;
            }
            ExprKind::Un(UnOp::Neg, a) => {
                let t = self.d_spill(a);
                self.d_push_temp(t, !neg);
                return;
            }
            _ => {}
        }
        if let ExprKind::Cond(..) = &e.kind {
            // (a ?: value: stored to a temporary, pushed from it; gold probe
            // i09_condq)
            let m = self.d_cond_temp(e);
            self.d_push_mem(&m, neg);
            return;
        }
        if neg {
            self.emit("???", "double negated");
            return;
        }
        match &e.kind {
            ExprKind::Cast(x, _) => {
                // to double: from a float or an integer, by a helper
                self.ev(x);
                let xs = x.ty.size(&self.m);
                let h = if x.ty.is_float() {
                    "FTOD"
                } else {
                    match (xs, x.ty.is_signed() || xs == 1) {
                        (4, true) => "LTOD",
                        (4, false) => "ULTOD",
                        (_, true) => "ITOD",
                        (_, false) => "UITOD",
                    }
                };
                self.call_helper(h);
            }
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div), a, b) => self.d_bin(*op, a, b),
            ExprKind::Call(..) => self.d_call(e),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.d_push(b);
            }
            // (`(v = E)` as a value, v a double variable: E pushed, stored,
            // pushed back from v (NODASSIGNV; gold probe l78j j7, the
            // original's own shared values too))
            ExprKind::Assign(None, l, r) if matches!(&l.kind, ExprKind::Var(_)) && l.ty.q & Q_VOLATILE == 0 && self.level() >= 1 && std::env::var("NODASSIGNV").is_err() => {
                // (-O 0 not done: there through a statement temporary,
                // copied to v, pushed from the temporary (gold u15 v1))
                self.d_push(r);
                let m = self.d_mem(l);
                self.d_pop_mem(&m);
                // (pushed again, not copied from the stack as a statement's
                // store read next is)
                let m = self.d_read_mem(l);
                self.emit("MOVL", &format!("A, {}", Self::hi(&m)));
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
                self.emit("MOVL", &format!("A, {}", m.fmt()));
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
            }
            _ => self.emit("???", "double value"),
        }
    }

    /// `e` computed and kept in a temporary.
    fn d_spill(&mut self, e: &Expr) -> usize {
        if fcopy(e) {
            return self.d_snap(e);
        }
        if let Some(a) = fneg(e) {
            let ts = if is_lvalue(a) && !fcopy(a) { None } else { Some(self.d_spill(a)) };
            let src = match ts {
                Some(t) => crate::codegen::faraddr::FarPlace::Frame(self.d_slot_off(t)),
                None => self.far_place(a),
            };
            let td = self.d_alloc();
            self.far_neg_copy(&crate::codegen::faraddr::FarPlace::Frame(self.d_slot_off(td)), &src);
            if let Some(t) = ts {
                free_slot(t);
            }
            return td;
        }
        // (-(?:): the ?: into its temporary, copied to the slot with its
        // sign flipped (NODCONDOP; gold probe o11_ice q4))
        if let Some(x) = negcond(e) {
            let mx = self.d_cond_temp(x);
            let t = self.d_alloc();
            let v = new_dtemp(0, 9999);
            v.borrow_mut().offset = self.d_slot_off(t);
            let tv = Expr { kind: ExprKind::Var(v), ty: x.ty.clone(), line: x.line };
            self.d_neg_copy(&tv, mx);
            return t;
        }
        // (-x, x worked out: x into the slot, its sign flipped there
        // (NODSPILLNEG; probe l66h h12 at -O 0))
        if let ExprKind::Un(UnOp::Neg, x) = &e.kind {
            let x = strip_dcasts(x);
            // (RW0 holding a pinned address: through RW1, as the original
            // does (probe l76w w1 at -O 1; at -O 0 the pin's word reloads
            // RW0, so RW0 is free); RW0 before was wrong code
            // (fuzz seed 1294 f2 at -O 1: `*pd = (-(double)gu * a) /
            // (?:)`, the pointer overwritten))
            if std::env::var("NODSPILLNEG").is_err() && heavy(x) && !is_lvalue(x) && dconst_bits(x).is_none() && dbl(&x.ty) && !dcondop(x) {
                let t = self.d_spill(x);
                let m = self.d_tmem(t);
                let r = if PIN.with(|p| p.borrow().is_some()) && PINW.with(|c| c.get()).is_none() { 1 } else { 0 };
                self.use_reg(r);
                self.d_addr_to(r, &m);
                self.emit("MOV", "A, #128");
                self.emit("XOR", &format!("@RW{}+7, A", r));
                return t;
            }
        }
        self.d_push(e);
        let t = self.d_alloc();
        let m = self.d_tmem(t);
        self.d_pop_mem(&m);
        t
    }

    fn d_push_temp(&mut self, t: usize, neg: bool) {
        let m = self.d_tmem(t);
        free_slot(t);
        self.d_push_mem(&m, neg);
    }

    /// a op b: both pushed, the helper called.  An operand that calls
    /// something is computed first: the right one of a commutative
    /// operation straight onto the stack (the left one after it), others
    /// into temporaries.
    /// A ?: value stored to its frame temporary.
    fn d_cond_temp(&mut self, e: &Expr) -> Mem {
        let off = self.cond_temp_off();
        let v = new_dtemp(0, 9999);
        v.borrow_mut().offset = off;
        let tv = Expr { kind: ExprKind::Var(v), ty: e.ty.clone(), line: e.line };
        let al = if self.level() >= 1 && std::env::var("NODCQJOIN").is_err() { self.arm_line() } else { None };
        // (-O 1, a value held in RW0: saved about each arm's copy, which
        // counts in RW0 (NODCQSAVE; gold probe o25_ci c2, fuzz seed 244))
        let save = self.level() >= 1 && self.rt > 0 && !self.rw0_skip && std::env::var("NODCQSAVE").is_err();
        let sk0 = self.rw0_skip;
        if save {
            self.rw0_skip = true;
            DCQSAVE.with(|c| c.set(true));
        }
        self.d_assign(None, &tv, e, false);
        self.rw0_skip = sk0;
        DCQSAVE.with(|c| c.set(false));

        // (optimized: the line again at the join)
        if let Some(n) = al {
            self.line(n);
        }
        Mem::Frame(off)
    }

    fn d_bin(&mut self, op: BinOp, a: &Expr, b: &Expr) {
        let neg = op == BinOp::Sub;
        let comm = matches!(op, BinOp::Add | BinOp::Mul);
        // (-O 1: a right operand just stored, still on the stack, first)
        let kept = |g: &mut Self, x: &Expr| g.mem_operand(strip_dcasts(x)).map_or(false, |m| g.just_popped(&m).is_some());
        // (a negated computed right operand: into its temporary first,
        // then the operands in order (gold probe d16_neg f2))
        if let ExprKind::Un(UnOp::Neg, x) = &strip_dcasts(b).kind {
            // (`-(?:)`: the ?: into its temporary first, then a, then the
            // temporary with its sign flipped (NODNEGCQ; gold r45 m6 g, i, j
            // at -O 0 and -O 1; we refused it before, `double temporary
            // not planned`, fuzz seed 1872 at -O 1; the original fails on
            // `x - (-(?:))` itself: create_rn_inf)
            let cq = dcondop(x) && std::env::var("NODNEGCQ").is_err();
            if !is_lvalue(strip_dcasts(x)) && dconst_bits(x).is_none() && !heavy(a) && std::env::var("NODNEGPRE").is_err() {
                let t = if cq { None } else { Some(self.d_spill(x)) };
                let mq = cq.then(|| self.d_cond_temp(strip_dcasts(x)));
                self.d_push(a);
                match (t, mq) {
                    (Some(t), _) => self.d_push_temp(t, !neg),
                    (None, Some(m)) => self.d_push_mem(&m, !neg),
                    _ => unreachable!(),
                }
                let h = match op {
                    BinOp::Add => "FADDL",
                    BinOp::Sub => "FSUBL",
                    BinOp::Mul => "FMULL",
                    _ => "FDIVL",
                };
                self.helper(h);
                let c = self.call_op();
                self.emit(c, if h == "FSUBL" { "FADDL" } else { h });
                return;
            }
        }
        // (a ?: on the right: made first, whatever it calls (NODCONDF;
        // gold probe o43_dq))
        let qf = std::env::var("NODCONDF").is_err() && dcondop(b) && (!comm || std::env::var("NODCONDRC").is_err());
        let lzb = lazy_take_b(&DLAZY, op, a, b);
        let lzy = lazy_take(&DLAZY, op, a, b);
        if !lzb.is_empty() {
            // (b worked out first, then the copies read in a)
            let tb = self.d_spill(b);
            for (x, n) in lzb {
                let t = self.dcse_copy(x, n);
                DLAZY_TS.with(|l| l.borrow_mut().push(t));
            }
            self.d_push(a);
            self.d_push_temp(tb, neg);
        } else if !lzy.is_empty() {
            // (statement copies first read in b: a spilled, the copies
            // made, then as for a left operand in a slot (dcse_lazy))
            let ta = self.d_spill(a);
            for (x, n) in lzy {
                let t = self.dcse_copy(x, n);
                DLAZY_TS.with(|l| l.borrow_mut().push(t));
            }
            if !heavy(b) {
                self.d_push_temp(ta, false);
                self.d_push_n(b, neg);
            } else if comm {
                self.d_push(b);
                self.d_push_temp(ta, false);
            } else {
                let tb = self.d_spill(b);
                self.d_push_temp(ta, false);
                self.d_push_temp(tb, neg);
            }
        } else if comm && !heavy(a) && !heavy(b) && kept(self, b) && !kept(self, a) {
            self.d_push(b);
            self.d_push(a);
        } else if !heavy(b) && !qf {
            let lh = lv_hidden(a, b);
            self.d_push(a);
            let hh = held_hidden(a, b);
            self.d_push_n(b, neg);
            if let Some(t) = hh {
                free_slot(t);
            }
            neg_hidden(a, b, lh);
        } else if dcondop(b) && (!comm || std::env::var("NODCONDRC").is_err()) {
            // (a ?: on the right: pushed from its own temporary, negated
            // for a subtraction (NODCONDOP; gold probe o11_ice q6))
            // (-O 0, the planner's held front slot (NODCONDFF))
            let o0 = qf && !heavy(b) && self.level() == 0 && std::env::var("NODCONDFF").is_err();
            // (a ?: on the left too: each into its own temporary, the left
            // first, pushed from them, no copy (NODCONDBOTH; probe l76q
            // q1-q6; fuzz seed 1250 f1))
            if dcond2(a) && (!o0 || std::env::var("NODCONDBOTH0").is_err()) {
                let ma = self.d_cond_temp(strip_dcasts(a));
                let mb = self.d_cond_temp(strip_dcasts(b));
                self.d_push_mem(&ma, false);
                self.d_push_mem(&mb, neg);
            } else {
            let ta = if o0 && heavy(a) && negcond(a).is_none() {
                self.d_push(a);
                FRONT_FIRST.with(|c| c.set(true));
                let t = self.d_alloc();
                FRONT_FIRST.with(|c| c.set(false));
                let m = self.d_tmem(t);
                self.d_pop_mem(&m);
                Some(t)
            } else {
                FRONT_FIRST.with(|c| c.set(o0));
                let t = heavy(a).then(|| self.d_spill(a)).or_else(|| snap(a).then(|| self.d_snap(a)));
                FRONT_FIRST.with(|c| c.set(false));
                t
            };
            let mb = self.d_cond_temp(strip_dcasts(b));
            match ta {
                Some(t) => self.d_push_temp(t, false),
                None => self.d_push(a),
            }
            self.d_push_mem(&mb, neg);
            }
        } else if comm && !fcopy(b) && heavy(a) && matches!(strip_dcasts(b).kind, ExprKind::Cond(..)) && std::env::var("NODCONDR").is_err() {
            // (a ?: on the right: into its temporary, then the operands in
            // order (gold probe d17_seed4 h4))
            let ta = self.d_spill(a);
            let mb = self.d_cond_temp(strip_dcasts(b));
            self.d_push_temp(ta, false);
            self.d_push_mem(&mb, neg);
        } else if comm && !fcopy(b) && condl_first(a, b) {
            // (a ?: on the left, the right worked out: the ?: into its
            // temporary first, then the right pushed, the temporary after)
            let ma = self.d_cond_temp(strip_dcasts(a));
            self.d_push(b);
            self.d_push_mem(&ma, false);
        } else if comm && !fcopy(b) {
            let lh = lv_hidden(b, a);
            let ta = heavy(a).then(|| self.d_spill(a)).or_else(|| snap_c(a).then(|| self.d_snap(a)));
            self.d_push(b);
            let h = ta.and_then(|_| alloc_hidden());
            if let Some(t) = h {
                free_slot(t);
            }
            // (the left one read in place after the right one worked out:
            // as lv_hidden, the operands swapped (probe wc6 j9, j10))
            if ta.is_none() && lh {
                hidden2();
            }
            match ta {
                // (far data: the slot kept to the statement's end (gold
                // probe l07_bin b3))
                Some(t) if fard() => {
                    let m = self.d_tmem(t);
                    self.d_push_mem(&m, false);
                    pend_free(t);
                }
                Some(t) => self.d_push_temp(t, false),
                None => self.d_push(a),
            }
        } else if hoist_b(op, a, b) {
            let nv = nonvar(a);
            let tb = self.d_spill(b);
            self.d_push(a);
            self.d_push_temp(tb, neg);
            hoist_hidden(nv);
        } else if condop(a) {
            // (a ?: on the left: its temporary kept as its copy (gold
            // probe d17_seed4 h5))
            let ma = self.d_cond_temp(strip_dcasts(a));
            let tb = self.d_spill(b);
            self.d_push_mem(&ma, false);
            self.d_push_temp(tb, neg);
        } else if std::env::var("NOFZRIGHT").is_err() && !heavy(a) && !snap_nc(a) && zmul(strip_dcasts(b)).is_some() {
            // (a zero product on the right: its operands worked out, then
            // the left pushed and 0.0 after it, not copied to a slot first
            // (NOFZRIGHT; probe l65 q35))
            self.d_zcopy(strip_dcasts(b));
            self.d_push(a);
            self.d_push_const(if neg && std::env::var("NODNEGZ").is_err() { 1 << 63 } else { 0 });
        } else {
            let nv = nonvar(a);
            let ta = heavy(a).then(|| self.d_spill(a)).or_else(|| snap_nc(a).then(|| self.d_snap(a)));
            let tb = self.d_spill(b);
            let none = ta.is_none();
            match ta {
                Some(t) => self.d_push_temp(t, false),
                None => self.d_push(a),
            }
            self.d_push_temp(tb, neg);
            if none {
                hoist_hidden(nv);
            }
        }
        let h = match op {
            BinOp::Add => "FADDL",
            BinOp::Sub => "FSUBL",
            BinOp::Mul => "FMULL",
            _ => "FDIVL",
        };
        self.helper(h);
        let c = self.call_op();
        self.emit(c, if h == "FSUBL" { "FADDL" } else { h });
    }

    /// FTESTL: the double compared with zero.
    pub(super) fn d_test(&mut self, e: &Expr) {
        self.d_push(e);
        self.call_helper("FTESTL");
    }

    /// FCMPL: a and b pushed in order (one that calls something kept in a
    /// temporary first, as for a subtraction).
    pub(super) fn d_compare_ops(&mut self, a: &Expr, b: &Expr) {
        if dconst_bits(b) == Some(0) && dbl(&a.ty) {
            self.d_test(a);
            return;
        }
        if !heavy(b) {
            self.d_push(a);
            self.d_push(b);
        } else {
            let ta = heavy(a).then(|| self.d_spill(a)).or_else(|| snap(a).then(|| self.d_snap(a)));
            let tb = self.d_spill(b);
            match ta {
                Some(t) => self.d_push_temp(t, false),
                None => self.d_push(a),
            }
            self.d_push_temp(tb, false);
        }
        self.call_helper("FCMPL");
    }

    /// `l = -src`, src in memory: copied with its sign byte flipped
    /// (the top byte first, then the other seven moved).
    fn d_neg_copy(&mut self, l: &Expr, src: Mem) {
        let lm = self.d_mem(l);
        self.d_neg_copy_m(lm, src);
    }

    fn d_neg_copy_m(&mut self, lm: Mem, src: Mem) {
        // (optimized: the addresses in RW1 and RW4, RW0 kept over the copy)
        let o1 = self.level() >= 1;
        // (`x = -x`: the sign byte flipped in place, through RW0, optimized
        // RW4; no copy, which optimized went from an unset register when
        // RW1 held a variable (NODNEGSELF; mrc-rtl
        // double-negate-param-copy))
        if lm == src && std::env::var("NODNEGSELF").is_err() {
            let r = if o1 { 4 } else { 0 };
            self.use_reg(r);
            self.d_addr_to(r, &lm);
            self.emit("MOV", "A, #128");
            self.emit("XOR", &format!("@RW{}+7, A", r));
            return;
        }
        // (a compound's element index held in RW1 (ix_pin): RW4 and RW5,
        // -O 0 RW0 and RW4
        // (NODNEGIX1; wrong code before: fuzz seed 1790 f3 at -K SIZE,
        // `gd[(k + 2) & 3] += -b - a`, the index lost to the copy))
        let held = IXPIN.with(|p| matches!(&*p.borrow(), Some((_, 1, _)))) && std::env::var("NODNEGIX1").is_err();
        let (rd, rs) = if held && o1 { (4, 5) } else if held { (0, 4) } else if o1 { (1, 4) } else { (0, 1) };
        self.use_reg(0);
        self.use_reg(rd);
        self.use_reg(rs);
        self.d_addr_to(rd, &lm);
        self.d_addr_to(rs, &src);
        self.emit("MOV", &format!("A, @RW{}+7", rs));
        self.emit("MOV", "A, #128");
        self.emit("XORW", "A");
        self.emit("MOV", &format!("@RW{}+7, A", rd));
        if o1 {
            self.emit("MOVW", "A, RW0");
            self.emit("PUSHW", "A");
        }
        self.emit("MOVW", &format!("A, RW{}", rd));
        self.emit("MOVW", &format!("A, RW{}", rs));
        self.emit("MOVW", "RW0, #7");
        self.emit("MOVSI", "DTB, DTB");
        if o1 {
            self.emit("POPW", "A");
            self.emit("MOVW", "RW0, A");
        }
    }

    fn d_addr_to(&mut self, r: usize, m: &Mem) {
        match m {
            Mem::Sym(s, o, _) => self.emit("MOVW", &format!("RW{}, #{}", r, fmt_sym_off(s, *o as i64))),
            // (the address already in the register (gold probe d17_seed4 h1))
            Mem::Reg(x, 0) if *x as usize == r => {}
            Mem::Frame(_) | Mem::Reg(..) => self.emit("MOVEA", &format!("RW{}, {}", r, m.fmt())),
            _ => self.emit("???", "double address"),
        }
    }

    /// A double copied from memory to memory (a block of eight bytes).
    fn d_copy(&mut self, l: &Expr, r: &Expr) {
        DCOPY.with(|c| c.set(true));
        let (l, r) = (strip_dcasts(l).clone(), strip_dcasts(r).clone());
        DKIND.with(|c| c.set(Some(copy_kind(&l, &r))));
        self.struct_copy(&l, &r);
        DKIND.with(|c| c.set(None));
        DCOPY.with(|c| c.set(false));
    }

    /// `l = r` (or `l op= r`) on doubles.
    pub(super) fn d_assign(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr, want: bool) {
        let was = SNAPOK.with(|c| c.replace(true));
        let pin = op.is_none() && self.pin_dcond(l, r);
        // (each arm's copy saving the pinned RW0 about its MOVSI)
        let (sk0, q0) = (self.rw0_skip, DCQSAVE.with(|c| c.get()));
        let pin_rw0 = pin && self.level() >= 1;
        if pin_rw0 {
            self.rw0_skip = true;
            DCQSAVE.with(|c| c.set(true));
        }
        self.d_assign0(op, l, r, want);
        if pin_rw0 {
            self.rw0_skip = sk0;
            DCQSAVE.with(|c| c.set(q0));
        }
        self.unpin_rt(pin);
        SNAPOK.with(|c| c.set(was));
    }

    /// One arm of `l = c ? a : b`. -O 0, through the pointer word: an arm
    /// that is a double ?: itself made in a temporary, then copied to l
    /// (NODARMQ; gold r46 n1, n3, n4 at -O 0; fuzz seed 1872 f5).
    fn d_arm(&mut self, l: &Expr, a: &Expr) {
        // (-O 1 to -O 3, the pointer pinned in RW0: the same (NODARMQ1;
        // probe l78l n1, n3, n4 at -O 1))
        let pinned = self.level() == 0 && pinw_word().is_some() || self.level() >= 1 && PIN.with(|p| p.borrow().is_some()) && std::env::var("NODARMQ1").is_err();
        if pinned && dcondop(a) && dbl(&strip_dcasts(a).ty) && std::env::var("NODARMQ").is_err() {
            // (the ?:'s own temporary: the frame's, as d_cond_temp)
            let v = new_dtemp(0, 9999);
            v.borrow_mut().offset = self.cond_temp_off();
            let tv = Expr { kind: ExprKind::Var(v), ty: l.ty.unqual(), line: l.line };
            self.d_assign(None, &tv, strip_dcasts(a), false);
            // (optimized: the line again at the join, as d_cond_temp)
            if self.level() >= 1 && std::env::var("NODARML").is_err() {
                if let Some(n) = self.arm_line() {
                    self.line(n);
                }
            }
            self.d_copy(l, &tv);
            return;
        }
        self.d_assign(None, l, a, false);
    }

    fn d_assign0(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr, want: bool) {
        if want {
            self.emit("???", "double assignment's value");
        }
        if op == Some(BinOp::Mul) {
            let e = Expr { kind: ExprKind::Assign(op, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.unqual(), line: r.line };
            if self.d_zcopy(&e) {
                // (far data: the zero through the far pointer (gold probe
                // o03_alg b4 -model LARGE -O 1))
                if self.far_dconst_store(l, 0) {
                    return;
                }
                let m = self.d_mem(l);
                self.d_store_const(&m, 0);
                return;
            }
        }
        if let Some(op) = op {
            let ixp = self.ix_pin(l, r);
            let pin = !ixp && self.pin_lvalue(l, r, false);
            let b = Expr { kind: ExprKind::Bin(op, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.unqual(), line: r.line };
            if self.fard_store(l) {
                let pre = self.far_dst_index(l);
                self.d_push(&b);
                self.far_store_top(l, pre);
            } else {
                self.d_push(&b);
                let m = match self.ix_unpin() {
                    Some((x, sym)) => {
                        self.use_reg(0);
                        self.emit("MOVEA", &format!("RW0, @RW{}+{}", x, sym));
                        Mem::Reg(0, 0)
                    }
                    None => self.d_mem(l),
                };
                self.d_pop_mem(&m);
            }
            self.unpin_rt(pin);
            return;
        }
        let r = strip_dcasts(r);
        if self.d_zcopy(r) {
            if self.far_dconst_store(l, 0) {
                return;
            }
            let m = self.d_mem(l);
            self.d_store_const(&m, 0);
            return;
        }
        if let Some(bits) = dconst_bits(r) {
            if self.far_dconst_store(l, bits) {
                return;
            }
            let m = self.d_mem(l);
            self.d_store_const(&m, bits);
            return;
        }
        if is_lvalue(r) {
            // (far data: from anything but a named variable, through a
            // slot (NOFARDTMP; gold probe l01_cp))
            if far_dtmp_to(l, r) {
                // (-O 1: the element's address made in its place (gold
                // probe l23_o1cp f4))
                let pre = if self.level() >= 1 && std::env::var("NOFARO1CP").is_err() { None } else { self.far_dst_index(l) };
                let t = self.d_alloc();
                self.d_copy_temp_from(t, r);
                if let Some(p) = pre {
                    let m = self.d_tmem(t);
                    self.far_copy_to_index(&m, &p, 8);
                    free_slot(t);
                    return;
                }
                let v = DT.with(|d| d.borrow().slots.get(t).cloned());
                if let Some(v) = v {
                    let tv = Expr { kind: ExprKind::Var(v), ty: l.ty.unqual(), line: l.line };
                    self.d_copy(l, &tv);
                }
                free_slot(t);
                return;
            }
            self.d_copy(l, r);
            return;
        }
        match &r.kind {
            ExprKind::Un(UnOp::Neg, a) if fard() && std::env::var("NOFARNEG").is_err() => {
                // (far data: into a slot of its own by the byte copy, copied
                // from there (-O 1: a named variable at once))
                let a = strip_dcasts(a);
                let ts = if is_lvalue(a) && !fcopy(a) { None } else { Some(self.d_spill(a)) };
                let src = match ts {
                    Some(t) => crate::codegen::faraddr::FarPlace::Frame(self.d_slot_off(t)),
                    None => self.far_place(a),
                };
                if self.fard_store(l) {
                    let pre = self.far_dst_index(l);
                    let td = self.d_alloc();
                    self.far_neg_copy(&crate::codegen::faraddr::FarPlace::Frame(self.d_slot_off(td)), &src);
                    if let Some(t) = ts {
                        free_slot(t);
                    }
                    let m = self.d_tmem(td);
                    match pre {
                        Some(p) => self.far_copy_to_index(&m, &p, 8),
                        None => {
                            let v = DT.with(|d| d.borrow().slots.get(td).cloned());
                            if let Some(v) = v {
                                let tv = Expr { kind: ExprKind::Var(v), ty: l.ty.unqual(), line: l.line };
                                self.d_copy(l, &tv);
                            }
                        }
                    }
                    free_slot(td);
                } else {
                    let dst = self.far_place(l);
                    self.far_neg_copy(&dst, &src);
                    if let Some(t) = ts {
                        free_slot(t);
                    }
                }
            }
            ExprKind::Un(UnOp::Neg, a) => {
                if is_lvalue(a) && ptr_obj(a) {
                    // (an object through a pointer: copied to a slot first,
                    // its address register free for the destination's
                    // (NONEGPTR; gold probe o32_negp, fuzz seed 92 at -O 0))
                    let t = self.d_alloc();
                    self.d_copy_temp_from(t, a);
                    let m = self.d_tmem(t);
                    free_slot(t);
                    self.d_neg_copy(l, m);
                } else if is_lvalue(a) {
                    let src = self.d_mem(a);
                    self.d_neg_copy(l, src);
                } else {
                    let t = self.d_spill(a);
                    let m = self.d_tmem(t);
                    free_slot(t);
                    self.d_neg_copy(l, m);
                }
            }
            ExprKind::Cond(c, a, b) => {
                let else_l = self.new_label();
                let end = self.new_label();
                // (a third label number taken, not used; an || test's own
                // label is that number (NODQORL; gold probe o28_orq))
                if !(matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LOr, ..)) && std::env::var("NODQORL").is_err()) {
                    self.new_label();
                }
                // (optimized: the statement's line at each arm (NODARML))
                let arm_line = if std::env::var("NODARML").is_err() { self.arm_line() } else { None };
                // (the test is no store to a double: an operand left of a
                // worked-out right read in place, not copied first, as the
                // planner has it (NOSNAPQT; probe l74q y1; fuzz seed 1175
                // f4 at -O 4, which put the copy at @RW3+0, over the saved
                // frame link: the program hung (wrong code); elsewhere we
                // refused it as an unplanned temporary))
                let was = SNAPOK.with(|k| std::env::var("NOSNAPQT").is_err() && k.replace(false));
                self.cond_fresh(c, false, &else_l);
                if was {
                    SNAPOK.with(|k| k.set(true));
                }
                if let Some(n) = arm_line {
                    self.line(n);
                }
                self.d_arm(l, a);
                self.br("BRA", &end);
                self.label(&else_l);
                if let Some(n) = arm_line {
                    self.line(n);
                }
                self.d_arm(l, b);
                self.label(&end);
            }
            ExprKind::Assign(None, l2, r2) => {
                self.d_assign(None, l2, r2, false);
                match dconst_bits(strip_dcasts(r2)) {
                    Some(bits) => {
                        let m = self.d_mem(l);
                        self.d_store_const(&m, bits);
                    }
                    None => self.d_copy(l, l2),
                }
            }
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.d_assign(None, l, b, false);
            }
            ExprKind::IncDec(inc, false, x) => {
                // l = x++: x's old value kept in a temporary
                let t = self.d_alloc();
                self.d_copy_temp_from(t, x);
                // (optimized: the sum made from x itself (NODPOSTX; gold
                // probe d04_expr))
                let m = if self.level() >= 1 && std::env::var("NODPOSTX").is_err() && matches!(strip_dcasts(x).kind, ExprKind::Var(_)) { self.d_mem(x) } else { self.d_tmem(t) };
                self.d_push_mem(&m, false);
                self.d_push_const(if *inc { 1f64 } else { -1f64 }.to_bits());
                self.call_helper("FADDL");
                // (far data: by way of a slot of its own (gold probe
                // d04_expr f18))
                if self.fard_store(x) {
                    self.far_store_top(x, None);
                } else {
                    let xm = self.d_mem(x);
                    self.d_pop_mem(&xm);
                }
                let v = DT.with(|d| d.borrow().slots.get(t).cloned());
                if let Some(v) = v {
                    let tv = Expr { kind: ExprKind::Var(v), ty: l.ty.clone(), line: l.line };
                    self.d_copy(l, &tv);
                }
                free_slot(t);
            }
            // (a call's double stored through a pointer variable in
            // memory: the pointer into RW0 first, below -O 4 and -K SIZE
            // (NODCALLST; gold probe s09_pcall g5))
            ExprKind::Call(..) | ExprKind::Cast(..) if self.rt == 0 && self.level() < 4
                && matches!(&r.kind, ExprKind::Call(..) | ExprKind::Cast(..)) && matches!(&strip_casts(r).kind, ExprKind::Call(..)) && !crate::opt::KSIZE_ON.with(|k| k.get()) && std::env::var("NODCALLST").is_err()
                && PIN.with(|p| p.borrow().is_none())
                && matches!(&l.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
                && matches!(ptr_disp(l), Some((p, _)) if matches!(p.kind, ExprKind::Var(_)) && !p.ty.is_far_ptr(&self.m) && !matches!(self.mem_operand(p), Some(Mem::Rv(_)) | None))
                && (matches!(l.kind, ExprKind::Deref(_)) || std::env::var("NODCALLSTM").is_err()) =>
            {
                let (p, d) = ptr_disp(l).unwrap();
                let pm = self.mem_operand(p).unwrap();
                // (RW1 when an argument is a double copied to its
                // temporary by MOVSI, which counts in RW0 (gold probe
                // s11_mcall))
                let reg = if self.level() == 0 && call_copies(strip_casts(r)) { 1 } else { 0 };
                self.use_reg(reg);
                self.emit("MOVW", &format!("RW{}, {}", reg, pm.fmt()));
                self.rt = reg + 1;
                let was = self.rw0_skip;
                self.rw0_skip |= reg == 1;
                self.d_push(r);
                self.rw0_skip = was;
                self.rt = 0;
                self.d_pop_mem(&Mem::Reg(reg as u8, d));
            }
            // (far data: popped into a slot, copied from there; -O 1, a
            // named variable at once (NOFARDOP; gold probe l05_ctx c3-c6))
            _ if self.fard_store(l) => {
                let pre = self.far_dst_index(l).or_else(|| self.far_dst_ptr(l, r));
                // (RL0 holding the index or pointer: the value's registers
                // past it (NOFARPRERT; was a held argument put in RL0 over
                // the pointer: wrong code, gold probe s11_mcall g1 -model
                // LARGE))
                let (rt, tm) = (self.rt, self.taken_mask);
                if pre.is_some() && std::env::var("NOFARPRERT").is_err() {
                    self.rt = self.rt.max(2);
                    self.taken_mask |= 0x03;
                }
                self.d_push(r);
                (self.rt, self.taken_mask) = (rt, tm);
                self.far_store_top(l, pre);
            }
            _ => {
                self.d_push(r);
                let m = self.d_mem(l);
                self.d_pop_mem(&m);
            }
        }
    }

    /// Far data: a double constant stored through a far pointer: the
    /// pointer in RL0, the bank from RW1, the low long first (NOFARDK;
    /// gold probe l15_fdk).
    fn far_dconst_store(&mut self, l: &Expr, bits: u64) -> bool {
        if !fard() || std::env::var("NOFARDK").is_ok() || self.mem_operand(strip_dcasts(l)).is_some() {
            return false;
        }
        let Some((pb, d)) = crate::codegen::ptr_disp(strip_dcasts(l)) else { return false };
        if !pb.ty.is_far_ptr(&self.m) {
            return false;
        }
        let pb = pb.clone();
        self.ev(&pb);
        for k in [0, 1] {
            self.use_reg(k);
        }
        self.emit("MOVL", "RL0, A");
        self.emit("MOVW", "A, RW1");
        self.emit("MOV", "ADB, A");
        let at = if d == 0 { "ADB:@RW0".to_string() } else { format!("ADB:@RW0+{}", d) };
        self.load_const(bits as u32 as i32 as i64, 4, true);
        self.emit("MOVL", &format!("{}, A", at));
        self.load_const((bits >> 32) as u32 as i32 as i64, 4, true);
        self.emit("MOVL", &format!("{}+4, A", at));
        true
    }

    /// A named double's place for the far byte copy.
    fn far_place(&mut self, e: &Expr) -> crate::codegen::faraddr::FarPlace {
        use crate::codegen::faraddr::FarPlace;
        match self.mem_operand(strip_dcasts(e)) {
            Some(Mem::Frame(o)) => FarPlace::Frame(o),
            Some(m) => {
                let f = m.fmt();
                FarPlace::Sym(f.trim_start_matches("ADB:").to_string())
            }
            None => {
                self.emit("???", "far double place");
                FarPlace::Frame(0)
            }
        }
    }

    /// Far data: a value stored by way of a slot (-O 1: not to a named
    /// variable) (NOFARDOP).
    fn fard_store(&self, l: &Expr) -> bool {
        fard() && !(self.level() >= 1 && matches!(strip_dcasts(l).kind, ExprKind::Var(_)))
    }

    /// The double on the stack popped into a slot, copied from there to
    /// `l` (gold probe l05_ctx c3-c6).
    fn far_store_top(&mut self, l: &Expr, pre: Option<(String, i32, u32)>) {
        let t = self.d_alloc();
        let m = self.d_tmem(t);
        self.d_pop_mem(&m);
        if let Some(p) = pre {
            self.far_copy_to_index(&m, &p, 8);
        } else {
            let v = DT.with(|d| d.borrow().slots.get(t).cloned());
            if let Some(v) = v {
                let tv = Expr { kind: ExprKind::Var(v), ty: l.ty.unqual(), line: l.line };
                self.d_copy(l, &tv);
            }
        }
        free_slot(t);
    }

    /// A volatile object read for nothing: a word into a register (RW0;
    /// RW4 when optimized), a long or a float through A into RL0.  True if
    /// done.
    fn vol_discard(&mut self, e: &Expr) -> bool {
        if e.ty.q & crate::ast::Q_VOLATILE == 0 || e.ty.q & crate::ast::Q_IO != 0 || std::env::var("NOVOLRD").is_ok() {
            return false;
        }
        if !matches!(e.kind, ExprKind::Var(_) | ExprKind::Member(_, _, _, None) | ExprKind::Deref(_)) || !e.ty.is_scalar() {
            return false;
        }
        let sz = e.ty.size(&self.m);
        match sz {
            2 => {
                if let Some(m) = self.mem_operand(e) {
                    if matches!(m, Mem::Sym(_, _, Space::Near) | Mem::Frame(_)) {
                        // (RW4 in an optimized leaf function, else RW0)
                        let r = if self.level() >= 1 && self.fn_leaf && self.rt == 0 && !self.reg_vars.values().any(|r| *r == 4 || *r == 5) { 4 } else { 0 };
                        self.use_reg(r);
                        self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                        // (a value never read: nothing pending)
                        self.pend &= !0x30;
                        return true;
                    }
                    return false;
                }
                let n = self.out.len();
                match self.reg_address(e) {
                    Some(m @ Mem::Reg(0, _)) => {
                        self.emit("MOVW", &format!("RW0, {}", m.fmt()));
                        true
                    }
                    _ => {
                        self.out.truncate(n);
                        false
                    }
                }
            }
            4 if !e.ty.is_ptr() => {
                self.ev(e);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                true
            }
            _ => false,
        }
    }

    /// A statement's expression involving a double.  True if done.
    pub(super) fn d_effect(&mut self, e: &Expr) -> bool {
        if self.vol_discard(e) {
            return true;
        }
        match &e.kind {
            ExprKind::Assign(op, l, r) if dbl(&l.ty) => {
                self.d_assign(*op, l, r, false);
                true
            }
            ExprKind::IncDec(inc, pre, x) if dbl(&x.ty) => {
                let one = Expr { kind: ExprKind::FConst(1.0), ty: x.ty.unqual(), line: x.line };
                // (far data, x++: x copied to a slot first, the sum made
                // from there (gold probe d04_expr f11))
                if !*pre && self.fard_store(x) {
                    let p = self.far_dst_index(x);
                    let t = self.d_snap(x);
                    self.d_push_temp(t, false);
                    self.d_push_n(&one, !*inc);
                    self.call_helper("FADDL");
                    self.far_store_top(x, p);
                    return true;
                }
                self.d_assign(Some(if *inc { BinOp::Add } else { BinOp::Sub }), x, &one, false);
                true
            }
            ExprKind::Call(..) if dbl(&e.ty) => {
                // a discarded result: kept in a temporary of its own
                self.d_call(e);
                let t = self.d_alloc();
                let m = self.d_tmem(t);
                self.d_pop_mem(&m);
                true
            }
            _ => false,
        }
    }

    /// A call whose arguments or result are doubles.  True if done.
    pub(super) fn d_call_hook(&mut self, e: &Expr) -> bool {
        if !d_call_kind(e) {
            return false;
        }
        self.d_call(e);
        true
    }

    /// A call involving doubles: the arguments pushed right to left, a
    /// double result left on the stack.
    fn d_call(&mut self, e: &Expr) {
        let ExprKind::Call(f, args) = &e.kind else { return };
        let ft = f.ty.func().cloned();
        let args: Vec<Expr> = args.iter().enumerate().map(|(i, a)| if sgl(&a.ty) && promoted(ft.as_deref(), i) { dcast(a) } else { a.clone() }).collect();
        let saved = held_count(&args);
        let rt0 = self.rt;
        let fm0 = self.free_mask;
        let mut guard: Option<usize> = None;
        let mut held = vec![];
        // the registers holding arguments, and where each was set
        let mut taken = 0u8;
        let mut marks: Vec<(u8, usize)> = vec![];
        let safe = std::env::var("NOHELDSAFE").is_err();
        let h0 = HELD4.with(|h| h.get());
        let _h4 = HeldReset(h0);
        let ca0 = CONV_AVAIL.with(|c| c.borrow().len());
        for (ai, a) in args[..saved].iter().enumerate() {
            for (x, n) in lazy_take_arg(&DLAZY, &args[..ai], a) {
                let t = self.dcse_copy(x, n);
                DLAZY_TS.with(|l| l.borrow_mut().push(t));
            }
            let sz = a.ty.size(&self.m);
            if dcse_arg(a) {
                held.push(Held::Arg(a.clone()));
                continue;
            }
            if const_of(a).is_some() || dconst_bits(a).is_some()
                || in_turn(&args, ai)
                || (!dbl(&a.ty) && self.held_kaddr(a))
                || (!dbl(&a.ty) && is_lvalue(a) && std::env::var("NOHELDLV").is_err() && self.mem_operand(a).is_some())
                // (a float object reached through a pointer or an index:
                // loaded at its push, its address worked out then
                // (NOHELDFLV; gold probe o27_parg, fuzz seed 203, where
                // RL2 held it across FTOD))
                || (sgl(&a.ty) && is_lvalue(a) && a.ty.q & crate::ast::Q_VOLATILE == 0 && std::env::var("NOHELDFLV").is_err()
                    && !{ let mut f = false; crate::ast::walk_expr(a, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); f })
            {
                // (a constant, or a variable: pushed in its turn (gold
                // probe s09_pcall g7))
                held.push(Held::Arg(a.clone()));
            } else if loc_arg(a) {
                // (-O 1: a double local, which nothing else changes: pushed
                // in its turn (gold probe s11_mcall))
                held.push(Held::Arg(a.clone()));
            } else if dbl(&a.ty) {
                if is_lvalue(a) {
                    let t = self.d_alloc();
                    self.d_copy_temp_from(t, a);
                    held.push(Held::Temp(t));
                } else {
                    let t = self.d_spill(a);
                    if let (Some(x), true) = (conv_key(a), self.level() >= 1) {
                        let m = self.d_tmem(t);
                        CONV_AVAIL.with(|c| c.borrow_mut().push((x.clone(), m)));
                    }
                    held.push(Held::Temp(t));
                }
            } else if hold_all() {
                self.ev(a);
                let t = self.d_alloc();
                let m = self.d_tmem(t);
                if sz == 4 {
                    self.emit("MOVL", &format!("{}, A", m.fmt()));
                    held.push(Held::SlotL(t));
                } else {
                    self.emit("MOVW", &format!("{}, A", m.fmt()));
                    held.push(Held::SlotW(t));
                }
            } else if sz == 4 {
                self.ev(a);
                if held4(a) {
                    HELD4.with(|h| h.set(true));
                }
                // (a pair: from an even register, not RW2/RW3 (an
                // address held in RW0: RL2; gold probe s08_mixed g9))
                let mut r = self.rt + (self.rt & 1);
                if (2..4).contains(&r) {
                    r = 4;
                }
                // (a helper still to come: RL3, past RW4/RW5 (NOHELDRL3;
                // fuzz seed 23))
                // (RL0 too when a double still to come is copied by MOVSI,
                // which counts in RW0 (fuzz seed 42))
                // (a later x * 0.0 copying x, RW0 counting: RL2 (NOHELDZC;
                // gold probe o13_negs w2, fuzz seed 117))
                // (far data: copies by MEMCPYFF, not counting in RW0: RL0
                // (gold probe o13_negs w2 -model LARGE))
                let zarg = |x: &Expr| std::env::var("NOHELDZC").is_err() && !fard() && {
                    let y = match &x.kind { ExprKind::Cast(y, _) => strip_dcasts(y), _ => strip_dcasts(x) };
                    zmul(y).map_or(false, zmul_mem)
                };
                if r == 0 && args[ai + 1..].iter().any(|x| zarg(x)) {
                    r = 4;
                }
                // (the last argument too, pushed at once but calling a
                // helper all the same (NOHELDLAST; gold probe o21_held, fuzz
                // seeds 169, 185, 189, 192))
                let upto = if std::env::var("NOHELDLAST").is_err() { args.len() } else { saved };
                if (r == 4 && (args[ai + 1..saved].iter().any(|x| !zarg(x) && heavy(x) || dbl(&x.ty) && is_lvalue(x) && !loc_arg(x)) || args[saved.max(ai + 1)..upto].iter().any(|x| !zarg(x) && heavy(x)))
                    || r == 0 && !fard() && args[ai + 1..saved].iter().any(|x| dbl(&x.ty) && is_lvalue(x) && !loc_arg(x) && dconst_bits(x).is_none()))
                    && std::env::var("NOHELDRL3").is_err()
                {
                    r = 6;
                    // (RW4/RW5 passed over: free)
                    self.free_mask |= 0x30;
                }
                if safe && (r >= 8 || taken & (3 << r) != 0) {
                    // (that pair holds an argument already: another, else
                    // the frame (NOHELDSAFE; gold probe w w1, w2))
                    self.free_mask = fm0;
                    match self.held_pair(taken, rt0) {
                        Some(x) => r = x,
                        None => {
                            let t = self.d_alloc();
                            let m = self.d_tmem(t);
                            self.emit("MOVL", &format!("{}, A", m.fmt()));
                            held.push(Held::SlotL(t));
                            self.rt = self.held_rt(taken, rt0);
                            continue;
                        }
                    }
                }
                self.rt = r;
                self.use_reg(r);
                self.use_reg(r + 1);
                self.emit("MOVL", &format!("RL{}, A", r / 2));
                held.push(Held::RegL(r));
                taken |= 3 << r;
                marks.push((3 << r, self.out.len()));
                self.bump(2);
                // (past RW7, RW1 holding the pointer and RW0 free once its
                // copies are done: RW0 again (NORW0AGAIN; gold probe
                // s11_mcall g1), RW1 checked not written)
                // (not with a later double still to copy by MOVSI, which
                // saves RW0 about it and keeps RL3 (NORW0CPY; fuzz seed
                // 814))
                let cpy = std::env::var("NORW0CPY").is_err() && self.level() >= 1 && args[ai + 1..saved].iter().any(|x| dbl(&x.ty) && is_lvalue(x) && !loc_arg(x) && dconst_bits(x).is_none());
                if self.rt >= 8 && self.rw0_skip && rt0 == 2 && !cpy && std::env::var("NORW0AGAIN").is_err() {
                    self.rt = 0;
                    guard = Some(self.out.len());
                    RW1_KEPT.with(|c| c.set(true));
                } else if self.rt >= 8 && rt0 == 0 && std::env::var("NORW0AGAIN").is_err() {
                    // (nothing below: RW0 again (gold probe s13_dargs))
                    self.rt = 0;
                } else if self.rt >= 8 && rt0 == 2 && fard() && std::env::var("NOFARPRERT").is_err() {
                    // (far data, RL0 holding a store's pointer, RL3 this
                    // argument: RW4 next (gold probe s11_mcall g1 -model
                    // LARGE))
                    self.rt = 4;
                } else if self.rt >= 8 && rt0 == 1 && std::env::var("NORW0AGAIN").is_err() {
                    // (RW0 holding the pointer: RW1 next (gold probe
                    // s11_mcall g1 at -O 1))
                    self.rt = 1;
                }
                if safe && (self.rt >= 8 || taken & (1 << self.rt) != 0) {
                    self.rt = self.held_rt(taken, rt0);
                }
            } else {
                self.ev(a);
                // (nor RW4, RW5 over a call or a helper, nor RW0 over a
                // double copied by MOVSI, which counts in it (gold probe
                // fl s11t13, s12t8))
                let bad = |r: usize| r >= 8 || taken & (1 << r) != 0 || (4..6).contains(&r) && args[ai + 1..].iter().any(|x| heavy(x) || crate::codegen::has_call(x))
                    || r == 0 && !fard() && args[ai + 1..saved].iter().any(|x| dbl(&x.ty) && is_lvalue(x) && !loc_arg(x) && dconst_bits(x).is_none());
                if safe && bad(self.rt) {
                    match [0usize, 1, 7, 6].into_iter().find(|&x| x >= rt0.min(6) && !bad(x) && !self.reg_vars.values().any(|v| *v as usize == x)) {
                        Some(x) => self.rt = x,
                        None => {
                            let t = self.d_alloc();
                            let m = self.d_tmem(t);
                            self.emit("MOVW", &format!("{}, A", m.fmt()));
                            held.push(Held::SlotW(t));
                            self.rt = self.held_rt(taken, rt0);
                            continue;
                        }
                    }
                }
                let r = self.to_reg();
                held.push(Held::Reg(r));
                taken |= 1 << r;
                marks.push((1 << r, self.out.len()));
                self.bump(1);
                if safe && (self.rt >= 8 || taken & (1 << self.rt) != 0) {
                    self.rt = self.held_rt(taken, rt0);
                }
            }
        }
        let bytes: u32 = args.iter().map(|a| (a.ty.size(&self.m) + 1) & !1).map(|s| s.max(2)).sum();
        let ret_d = dbl(&e.ty);
        if ret_d && bytes < 8 {
            self.emit("ADDSP", &format!("#-{}", 8 - bytes));
        }
        for (x, n) in lazy_take_args(&DLAZY, &args[..saved], &args[saved..]) {
            let t = self.dcse_copy(x, n);
            DLAZY_TS.with(|l| l.borrow_mut().push(t));
        }
        for a in args[saved..].iter().rev() {
            self.d_push_arg(a);
        }
        CONV_AVAIL.with(|c| c.borrow_mut().truncate(ca0));
        for h in held.into_iter().rev() {
            match h {
                Held::Arg(a) => self.d_push_arg(&a),
                Held::Temp(t) if fard() => {
                    let m = self.d_tmem(t);
                    self.d_push_mem(&m, false);
                    pend_free(t);
                }
                Held::Temp(t) => self.d_push_temp(t, false),
                Held::SlotL(t) => {
                    let m = self.d_tmem(t);
                    self.emit("MOVL", &format!("A, {}", m.fmt()));
                    self.emit("PUSHW", "AH");
                    self.emit("PUSHW", "A");
                    pend_free(t);
                }
                Held::SlotW(t) => {
                    let m = self.d_tmem(t);
                    self.emit("MOVW", &format!("A, {}", m.fmt()));
                    self.emit("PUSHW", "A");
                    pend_free(t);
                }
                Held::RegL(r) => {
                    if safe {
                        self.held_check(&mut marks);
                    }
                    self.emit("MOVL", &format!("A, RL{}", r / 2));
                    self.emit("PUSHW", "AH");
                    self.emit("PUSHW", "A");
                }
                Held::Reg(r) => {
                    if safe {
                        self.held_check(&mut marks);
                    }
                    self.emit("MOVW", &format!("A, RW{}", r));
                    self.emit("PUSHW", "A");
                }
            }
        }
        if let Some(g) = guard {
            RW1_KEPT.with(|c| c.set(false));
            let bad = self.out[g..].iter().any(|l| matches!(l, Line::Ins(o, a) if o != "PUSHW" && o != "POPW" && (a.starts_with("RW1,") || a.starts_with("RL0,") || a.starts_with("@RW1"))));
            if bad {
                self.emit("???", "RW1 written while it holds a pointer");
            }
        }
        self.rt = rt0;
        self.free_mask = fm0;
        let total = if ret_d { bytes.max(8) } else { bytes };
        if ret_d {
            // the result's address: the top eight bytes of the arguments
            self.emit("MOVW", "A, SP");
            let off = total - 8;
            if off > 0 {
                if off <= 15 {
                    self.emit("MOVN", &format!("A, #{}", off));
                    self.emit("ADDW", "A");
                } else {
                    self.emit("ADDW", &format!("A, #{}", off));
                }
            }
        }
        let c = self.user_call_op();
        match &f.kind {
            ExprKind::Addr(x) if matches!(x.kind, ExprKind::Var(_)) => {
                if let ExprKind::Var(v) = &x.kind {
                    let n = format!("_{}", v.borrow().name);
                    self.emit(c, &n);
                }
            }
            _ => self.emit("???", "indirect call with doubles"),
        }
        if ret_d {
            if total > 8 {
                self.emit("ADDSP", &format!("#{}", total - 8));
            }
        } else if bytes == 2 && e.ty.size(&self.m) < 4 {
            self.emit("POPW", "AH");
        } else if bytes > 0 {
            self.emit("ADDSP", &format!("#{}", bytes));
        }
    }

    /// A register pair for a held argument, none of `taken`: RL0 or RL3
    /// (RL2 is the helpers' and calls').
    fn held_pair(&self, taken: u8, rt0: usize) -> Option<usize> {
        [0usize, 6].into_iter().find(|&r| r >= rt0.min(6) && taken & (3 << r) == 0 && !self.reg_vars.values().any(|v| *v as usize == r || *v as usize == r + 1))
    }

    /// The first scratch register past those holding arguments.
    fn held_rt(&self, taken: u8, rt0: usize) -> usize {
        let free = |r: usize| taken & (3 << r) == 0 && !self.reg_vars.values().any(|v| *v as usize == r || *v as usize == r + 1);
        [4usize, 0, 6].into_iter().find(|&r| free(r) && (r != 0 || rt0 == 0)).unwrap_or(8)
    }

    /// The last argument held in registers about to be pushed: nothing has
    /// written them since.
    fn held_check(&mut self, marks: &mut Vec<(u8, usize)>) {
        let Some((m, at)) = marks.pop() else { return };
        let regs = |t: &str| -> u8 {
            let t = t.trim();
            match t.strip_prefix("RW").and_then(|x| x.parse::<u32>().ok()) {
                Some(n) if n < 8 => 1 << n,
                _ => match t.strip_prefix("RL").and_then(|x| x.parse::<u32>().ok()) {
                    Some(n) if n < 4 => 3 << (2 * n),
                    _ => match t.strip_prefix('R').and_then(|x| x.parse::<u32>().ok()) {
                        Some(n) if n < 8 => 1 << (4 + n / 2),
                        _ => 0,
                    },
                },
            }
        };
        let bad = self.out.get(at..).map_or(false, |v| v.iter().any(|l| match l {
            Line::Ins(o, a) => match o.as_str() {
                "CALL" | "CALLP" => m & 0x30 != 0 && !matches!(a.as_str(), "DIVW" | "MODW"),
                "PUSHW" | "CMP" | "CMPW" | "CMPL" | "CBNE" | "CWBNE" => false,
                _ => regs(a.split(',').next().unwrap_or("")) & m != 0,
            },
            _ => false,
        }));
        if bad {
            self.emit("???", "a held argument overwritten");
        }
    }

    /// A constant address (a string's, a static object's): nothing to hold.
    fn held_kaddr(&mut self, a: &Expr) -> bool {
        let s = crate::codegen::strip_casts(a);
        std::env::var("NOHELDKADDR").is_err()
            && (matches!(&s.kind, ExprKind::Str(_)) || matches!(&s.kind, ExprKind::Addr(x) if matches!(x.kind, ExprKind::Str(_))) || self.sym_address(s).is_some())
    }

    /// An argument pushed.
    fn d_push_arg(&mut self, a: &Expr) {
        let sz = a.ty.size(&self.m);
        if dbl(&a.ty) {
            self.d_push(a);
        } else if sz == 4 && !a.ty.is_ptr() && (const_of(a) == Some(0) || float_value(a) == Some(0.0)) {
            self.push_long_const(0);
        } else if sz == 4 {
            self.ev(a);
            self.emit("PUSHW", "AH");
            self.emit("PUSHW", "A");
        } else {
            self.ev(a);
            self.emit("PUSHW", "A");
        }
    }

    /// An lvalue copied to a new temporary.
    fn d_snap(&mut self, a: &Expr) -> usize {
        let t = self.d_alloc();
        if let Some(x) = negl(a) {
            if let (ExprKind::Var(..), Some(src)) = (&x.kind, self.mem_operand(x)) {
                let m = self.d_tmem(t);
                self.d_neg_copy_m(m, src);
            } else {
                // (a member or `*p`: copied, then the sign flipped in
                // place (gold probe l30_negd v6, v7))
                self.d_copy_temp_from(t, x);
                let m = self.d_tmem(t);
                // (RW0 pinned: through RW1, as above)
                let r = if PIN.with(|p| p.borrow().is_some()) && PINW.with(|c| c.get()).is_none() { 1 } else { 0 };
                self.use_reg(r);
                self.d_addr_to(r, &m);
                self.emit("MOV", "A, #128");
                self.emit("XOR", &format!("@RW{}+7, A", r));
            }
            return t;
        }
        self.d_copy_temp_from(t, strip_dcasts(a));
        t
    }

    /// x * 0.0 with x a double in memory: x copied to a temporary, for
    /// nothing (zmul).
    fn d_zcopy(&mut self, e: &Expr) -> bool {
        let Some(x) = zmul(e) else { return false };
        match znest(e) {
            Some(z) => zhold(|| {
                self.d_zcopy(z);
                self.d_zcopy_x(x);
            }),
            None => self.d_zcopy_x(x),
        }
        true
    }

    fn d_zcopy_x(&mut self, x: &Expr) {
        if zcomp(x) {
            if dbl(&strip_dcasts(x).ty) {
                let t = self.d_spill(strip_dcasts(x));
                zfree(t);
            } else {
                self.ev(x);
            }
        } else if zmul_mem(x) {
            let t = self.d_alloc();
            // (optimized: RW0 saved about the copy (gold probe o13_negs))
            let was = self.rw0_skip;
            self.rw0_skip |= self.level() >= 1;
            self.d_copy_temp_from(t, strip_dcasts(x));
            self.rw0_skip = was;
            zfree(t);
        }
    }

    fn d_copy_temp_from(&mut self, t: usize, a: &Expr) {
        let v = DT.with(|d| d.borrow().slots.get(t).cloned());
        match v {
            Some(v) => {
                let l = Expr { kind: ExprKind::Var(v), ty: a.ty.clone(), line: a.line };
                self.d_copy(&l, a);
            }
            None => self.emit("???", "double temporary not planned"),
        }
    }

    /// `return e` from a function returning a double: stored where the
    /// address kept on the stack top points.
    pub(super) fn d_return(&mut self, e: &Expr) {
        let e = strip_dcasts(e);
        let z = self.d_zcopy(e);
        // (far data: the result's address read and written through SPB
        // (NOFARDOP; gold probe d03_ret))
        let sp = if fard() { "SPB:" } else { "" };
        if let Some(bits) = dconst_bits(e).or(z.then_some(0)) {
            self.emit("MOVW", "A, SP");
            self.emit("MOVW", &format!("A, {}@A", sp));
            self.use_reg(0);
            self.emit("MOVW", "RW0, A");
            if fard() {
                self.load_const(bits as u32 as i32 as i64, 4, true);
                self.emit("MOVL", "SPB:@RW0, A");
                self.load_const((bits >> 32) as u32 as i32 as i64, 4, true);
                self.emit("MOVL", "SPB:@RW0+4, A");
                return;
            }
            self.d_store_const(&Mem::Reg(0, 0), bits);
            return;
        }
        // (a ?:: copied from its temporary (NODRETQ; gold probe o32_negp
        // n1))
        let qm = if matches!(e.kind, ExprKind::Cond(..)) && std::env::var("NODRETQ").is_err() { Some(self.d_cond_temp(e)) } else { None };
        // (far data: an object through a pointer copied to a slot first
        // (gold probe l05_ctx c12))
        // (a negation: by the byte copy into its slot (gold probe o20_ret
        // r2))
        let fm = if fcopy(e) || fneg(e).is_some() {
            let t = self.d_spill(e);
            free_slot(t);
            Some(self.d_tmem(t))
        } else {
            None
        };
        if is_lvalue(e) || qm.is_some() || fm.is_some() {
            if let Some(m) = qm.or(fm).or_else(|| self.mem_operand(e)) {
                self.emit("MOVW", "A, SP");
                self.emit("MOVW", &format!("A, {}@A", sp));
                self.emit("MOVW", "RW4, A");
                self.emit("MOVL", &format!("A, {}", Self::hi(&m)));
                self.emit("MOVL", &format!("{}@RW4+4, A", sp));
                self.emit("MOVL", &format!("A, {}", m.fmt()));
                self.emit("MOVL", &format!("{}@RW4, A", sp));
                return;
            }
        }
        // (a negated value: its sign byte flipped into the result, the
        // other seven bytes copied (NODRETNEG; gold probe d16_neg f7-f9))
        if let (ExprKind::Un(UnOp::Neg, a), true, false) = (&e.kind, std::env::var("NODRETNEG").is_err(), fard()) {
            let a = strip_dcasts(a);
            let src = if is_lvalue(a) {
                self.mem_operand(a)
            } else if matches!(a.kind, ExprKind::Cond(..)) && std::env::var("NODRETNEGQ").is_err() {
                // (a ?:: its temporary the source (NODRETNEGQ; gold probe
                // o30_plan t1, t2))
                Some(self.d_cond_temp(a))
            } else if dconst_bits(a).is_none() {
                let t = self.d_spill(a);
                let m = self.d_tmem(t);
                free_slot(t);
                Some(m)
            } else {
                None
            };
            if let Some(src) = src {
                self.emit("MOVW", "A, SP");
                self.emit("MOVW", "A, @A");
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVW", "RW0, A");
                self.d_addr_to(1, &src);
                self.emit("MOV", "A, @RW1+7");
                self.emit("MOV", "A, #128");
                self.emit("XORW", "A");
                self.emit("MOV", "@RW0+7, A");
                self.emit("MOVW", "A, SP");
                self.emit("MOVW", "A, @A");
                self.emit("MOVW", "A, RW1");
                self.emit("MOVW", "RW0, #7");
                self.emit("MOVSI", "SPB, DTB");
                return;
            }
        }
        self.d_push(e);
        self.emit("MOVW", "A, SP");
        self.emit("MOVN", "A, #8");
        self.emit("ADDW", "A");
        self.emit("MOVW", &format!("A, {}@A", sp));
        self.emit("MOVW", "RW4, A");
        if fard() {
            for k in ["", "+4"] {
                self.emit("POPW", "A");
                self.emit("POPW", "AH");
                self.emit("MOVL", &format!("SPB:@RW4{}, A", k));
            }
            return;
        }
        self.d_pop_mem(&Mem::Reg(4, 0));
    }

    /// A double converted to a float or an integer (in A).  True if done.
    pub(super) fn d_from(&mut self, e: &Expr) -> bool {
        let ExprKind::Cast(x, _) = &e.kind else { return false };
        if !dbl(&x.ty) || dbl(&e.ty) {
            return false;
        }
        // (x * 0.0 converted: x copied as for its push, then the converted
        // zero (NOZMULCV; gold probe o11_ice q1))
        if zmul(x).is_some() && std::env::var("NOZMULCV").is_err() {
            self.d_zcopy(x);
            let k = if e.ty.is_float() { ExprKind::FConst(0.0) } else { ExprKind::Const(0) };
            self.ev(&Expr { kind: k, ty: e.ty.clone(), line: e.line });
            return true;
        }
        self.d_push(x);
        let es = e.ty.size(&self.m);
        let h = if e.ty.is_float() {
            "DTOF"
        } else {
            match (es, e.ty.is_signed() || es == 1) {
                (4, true) => "DTOL",
                (4, false) => "DTOUL",
                (_, true) => "DTOI",
                (_, false) => "DTOUI",
            }
        };
        self.call_helper(h);
        // (to a byte: extended as a byte's value (NOFTOBX; gold probe
        // c05_rnar))
        if es == 1 && !e.ty.is_float() && std::env::var("NOFTOBX").is_err() {
            self.emit0(if e.ty.is_signed() { "EXT" } else { "ZEXT" });
        }
        true
    }
}

impl<'a> Gen<'a> {
    /// A statement's doubles read more than once: each copied to a
    /// temporary first, read from there (NODCSE).
    pub(super) fn dcse_begin(&mut self, s: &Stmt) -> Vec<usize> {
        let items = dcse_items(s);
        let mut ts = vec![];
        // (the statement's line first)
        let ln = match s {
            Stmt::Expr(e) => Some(e.line),
            Stmt::Return(Some(_), l) => Some(*l),
            _ => None,
        };
        if let (Some(n), false) = (ln, items.is_empty()) {
            self.line(n);
            PA_LINE.with(|p| p.set(Some(n)));
        }
        let lazy: Vec<(Expr, usize)> = items.iter().filter(|x| dcse_lazy(s, x)).map(|x| (x.clone(), dcse_reads(s, x))).collect();
        DLAZY.with(|l| *l.borrow_mut() = lazy);
        for x in items.into_iter().filter(|x| !dcse_lazy(s, x)) {
            let n = dcse_reads(s, &x);
            ts.push(self.dcse_copy(x, n));
        }
        ts
    }

    /// A statement copy made: its slot.
    fn dcse_copy(&mut self, x: Expr, n: usize) -> usize {
        {
            // (an operation: made first, its slot taken after the ones it
            // takes (NOFOPSLOT; probe t8))
            let late = matches!(x.kind, ExprKind::Bin(..)) && std::env::var("NOFOPSLOT").is_err();
            let was = self.rw0_skip;
            self.rw0_skip = true;
            if late {
                self.d_push(&x);
            }
            let t = self.d_alloc();
            let m = self.d_tmem(t);
            if late {
                self.d_pop_mem(&m);
            } else if citem(&x) {
                // (a converted leaf: converted, popped into its slot)
                self.d_push(&x);
                self.d_pop_mem(&m);
            } else {
                self.d_copy_temp_from(t, &x);
            }
            self.rw0_skip = was;
            DCSE_LEFT.with(|d| d.borrow_mut().push((t, n)));
            DCSE.with(|d| d.borrow_mut().push((x, m)));
            t
        }
    }

    fn dcse_used(&mut self, e: &Expr) {
        if std::env::var("NODCSEFREE").is_ok() {
            return;
        }
        let k = DCSE.with(|d| d.borrow().iter().position(|(x, _)| dsame(x, e)));
        let Some(k) = k else { return };
        let fin = DCSE_LEFT.with(|d| {
            let mut d = d.borrow_mut();
            let p = &mut d[k];
            p.1 = p.1.saturating_sub(1);
            (p.1 == 0 && p.0 != usize::MAX).then_some(p.0)
        });
        if let Some(t) = fin {
            free_slot(t);
            // (any read after: from the object itself, the slot being free)
            DCSE_LEFT.with(|d| d.borrow_mut().remove(k));
            DCSE.with(|d| d.borrow_mut().remove(k));
        }
    }

    pub(super) fn dcse_end(&mut self, ts: Vec<usize>) {
        flush_pend();
        DLAZY.with(|l| l.borrow_mut().clear());
        let mut ts = ts;
        ts.extend(DLAZY_TS.with(|l| std::mem::take(&mut *l.borrow_mut())));
        if ts.is_empty() {
            return;
        }
        DCSE.with(|d| d.borrow_mut().clear());
        let left: Vec<usize> = DCSE_LEFT.with(|d| d.borrow_mut().drain(..).map(|x| x.0).collect());
        for t in ts {
            if left.contains(&t) {
                free_slot(t);
            }
        }
    }

    /// The code taking `e`'s address into A, taken out of the output, and
    /// its count of instructions.
    pub(super) fn addr_lines(&mut self, e: &Expr) -> (Vec<Line>, usize) {
        let n = self.out.len();
        self.address_of(e);
        let mut v: Vec<Line> = self.out.split_off(n);
        // (a symbol plus a constant made by MOVN and ADDW: one MOVW A, #s+n,
        // as the original; three, the MOVN pushed out what AH held for a
        // copy (NOADDRK1; wrong code before: fuzz seed 112 at -O 1))
        if std::env::var("NOADDRK1").is_err() {
            let ins: Vec<(String, String)> = v.iter().filter_map(|l| if let Line::Ins(o, a) = l { Some((o.clone(), a.clone())) } else { None }).collect();
            if ins.len() == 3 && ins[0].0 == "MOVW" && ins[0].1.starts_with("A, #_") && !ins[0].1.contains('+') && ins[1].0 == "MOVN" && ins[1].1.starts_with("A, #") && ins[2].0 == "ADDW" && ins[2].1 == "A" {
                if let Ok(d) = ins[1].1[4..].parse::<i64>() {
                    let s = &ins[0].1[4..];
                    v = vec![Line::Ins("MOVW".into(), if d == 0 { format!("A, #{}", s) } else { format!("A, #{}+{}", s, d) })];
                }
            }
        }
        let k = v.iter().filter(|l| matches!(l, Line::Ins(..))).count();
        // (a constant address, made of immediates only: as one)
        let konst = v.iter().all(|l| match l {
            Line::Ins(_, a) => a.is_empty() || a == "A" || a.starts_with("A, #"),
            _ => true,
        });
        (v, if konst { k.min(1) } else { k })
    }
}

// ---------------------------------------------------------------- folding

/// Constant folding of a float expression whose operands are constants
/// (the original folds them all at compile time: a float's arithmetic in
/// single precision, a double's in double).
/// A float constant on the left of `+`, `*` or a comparison with a
/// non-constant: moved to the right (the comparison mirrored).
fn kswap(e: &Expr) -> Option<Expr> {
    let ExprKind::Bin(op, a, b) = &e.kind else { return None };
    if !(a.ty.is_float() && b.ty.is_float()) || std::env::var("NOKSWAP").is_ok() {
        return None;
    }
    let k = |x: &Expr| matches!(x.kind, ExprKind::FConst(_));
    if !k(a) || k(b) {
        return None;
    }
    use BinOp::*;
    let op2 = match op {
        Add | Mul | Eq | Ne => *op,
        Lt => Gt,
        Gt => Lt,
        Le => Ge,
        Ge => Le,
        _ => return None,
    };
    if let (Add | Mul, ExprKind::FConst(v)) = (op, &a.kind) {
        crate::freassoc::note_swap(e.line, v.to_bits(), *op);
    }
    Some(Expr { kind: ExprKind::Bin(op2, b.clone(), a.clone()), ty: e.ty.clone(), line: e.line })
}

/// A float constant on the left of `+` or `*` moved to the right (as kswap).
pub(crate) fn kswap_pub(e: &Expr) -> Option<Expr> {
    kswap(e)
}

pub(crate) fn fold_float(e: &Expr) -> Option<Expr> {
    let fval = |x: &Expr| -> Option<f64> {
        match &x.kind {
            ExprKind::FConst(v) => Some(*v),
            ExprKind::Const(k) if x.ty.is_integer() => Some(if x.ty.is_signed() { *k as f64 } else { *k as u64 as f64 }),
            _ => None,
        }
    };
    let round = |v: f64, t: &Ty| if sgl(t) { v as f32 as f64 } else { v };
    // (a float's zero keeps its sign, a double's is +0.0 (NOFNEGZK; gold
    // probe o18_negk k6))
    let mk = |v: f64| Some(Expr { kind: ExprKind::FConst(if v == 0.0 && sgl(&e.ty) && std::env::var("NOFNEGZK").is_err() { v } else { dnorm(v) }), ty: e.ty.clone(), line: e.line });
    match &e.kind {
        ExprKind::Cast(x, _) if e.ty.is_float() => {
            if !matches!(x.kind, ExprKind::FConst(_)) && !x.ty.is_float() && !x.ty.is_integer() {
                return None;
            }
            fval(x).and_then(|v| mk(round(v, &e.ty)))
        }
        ExprKind::Cast(x, _) if e.ty.is_integer() && matches!(x.kind, ExprKind::FConst(_)) => {
            let v = fval(x)?;
            // (through a 64-bit integer whatever the type, wrapped to its
            // width; past 64 bits, 0 (NOFCVTW; gold probe k01_cvt:
            // (unsigned long)-65.0f is FFFFFFBF, 1e10 wraps, 1e30f is 0))
            let k = if std::env::var("NOFCVTW").is_ok() {
                if e.ty.is_signed() || e.ty.size(&Model::default()) < 4 { v as i64 } else { v as u64 as i64 }
            } else if v.is_nan() || v.abs() >= 9.223372036854775808e18 {
                0
            } else {
                v.trunc() as i64
            };
            Some(Expr { kind: ExprKind::Const(crate::parse::wrap(k, &e.ty)), ty: e.ty.clone(), line: e.line })
        }
        // (a float ?: under a constant condition: its arm (NOFCONDK; gold
        // probe d17_seed4 h5))
        ExprKind::Cond(c, a, b) if e.ty.is_float() && std::env::var("NOFCONDK").is_err() => match &c.kind {
            ExprKind::Const(k) => Some(if *k != 0 { (**a).clone() } else { (**b).clone() }),
            ExprKind::FConst(v) => Some(if *v != 0.0 { (**a).clone() } else { (**b).clone() }),
            _ => None,
        },
        // (a float constant under && or ||: the int constant 0 or 1, as
        // the original never tests it (NOFKTEST; gold probe o31_lork, fuzz
        // seed 320))
        ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b)
            if std::env::var("NOFKTEST").is_err() && [a, b].iter().any(|x| x.ty.is_float() && matches!(x.kind, ExprKind::FConst(_))) =>
        {
            let k = |x: &Expr| -> Expr {
                match (&x.kind, x.ty.is_float()) {
                    (ExprKind::FConst(v), true) => Expr { kind: ExprKind::Const((*v != 0.0) as i64), ty: Ty::int(), line: x.line },
                    _ => x.clone(),
                }
            };
            let (ka, kb) = (k(a), k(b));
            Some(Expr { kind: ExprKind::Bin(*op, Box::new(ka), Box::new(kb)), ty: e.ty.clone(), line: e.line })
        }
        // (!k, k a float constant: an int constant (NOFLNOTK; gold probe
        // o18_negk, fuzz seed 191))
        ExprKind::Un(UnOp::LNot, x) if matches!(x.kind, ExprKind::FConst(_)) && std::env::var("NOFLNOTK").is_err() => {
            let v = fval(x)?;
            Some(Expr { kind: ExprKind::Const((v == 0.0) as i64), ty: e.ty.clone(), line: e.line })
        }
        ExprKind::Un(UnOp::Neg, x) if e.ty.is_float() => fval(x).and_then(|v| mk(-v)),
        ExprKind::Un(UnOp::Plus, x) if e.ty.is_float() => fval(x).and_then(mk),
        ExprKind::Bin(..) if kswap(e).is_some() => kswap(e),
        ExprKind::Bin(op, a, b) if a.ty.is_float() && b.ty.is_float() => {
            let (x, y) = (fval(a)?, fval(b)?);
            let (fx, fy) = (x as f32, y as f32);
            let single = sgl(&a.ty);
            use BinOp::*;
            let arith = |r64: f64, r32: f32| if single { r32 as f64 } else { r64 };
            let int = |c: bool| Some(Expr { kind: ExprKind::Const(c as i64), ty: e.ty.clone(), line: e.line });
            match op {
                Add => mk(arith(x + y, fx + fy)),
                Sub => mk(arith(x - y, fx - fy)),
                Mul => mk(arith(x * y, fx * fy)),
                Div if y != 0.0 => mk(arith(x / y, fx / fy)),
                Lt => int(x < y),
                Gt => int(x > y),
                Le => int(x <= y),
                Ge => int(x >= y),
                Eq => int(x == y),
                Ne => int(x != y),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A constant as the original keeps it: never -0.0, and a double too small
/// to be normal is zero.
pub(super) fn dnorm(v: f64) -> f64 {
    if v == 0.0 || (v.to_bits() >> 52) & 0x7ff == 0 {
        0.0
    } else {
        v
    }
}

impl<'a> Gen<'a> {
    /// -O 1 and up: a block copy with a computed address (destination or
    /// source): each computed address into a register of its own (RW1,
    /// then RW4), RW0 saved, both addresses loaded, the copy.  True if done.
    pub(super) fn copy_o1(&mut self, l: &Expr, r: &Expr) -> bool {
        if self.level() == 0 || std::env::var("NOCPO1").is_ok() || self.pre_dst.is_some() {
            return false;
        }
        if self.obj_far(l) || self.obj_far(r) || self.ctemp(r).is_some() {
            return false;
        }
        let cl = self.const_object_parts(l).is_some();
        let cr = self.const_object_parts(r).is_some();
        let so_l = !cl && self.sym_offset(l).map_or(false, |(_, o, _)| o.ty.size(&self.m) == 2);
        let so_r = !cr && self.sym_offset(r).map_or(false, |(_, o, _)| o.ty.size(&self.m) == 2);
        // (a double's copy: a row element's address computed as any other
        // (NODCPSO; gold probe d01_move))
        if (so_l || so_r) && !(DCOPY.with(|c| c.get()) && std::env::var("NODCPSO").is_err()) {
            return false;
        }
        let n = self.out.len();
        let rt0 = self.rt;
        let ll = self.addr_lines(l);
        // (a compound's element whose index is held (ix_pin): its address
        // by MOVEA from the index register, into the next register (probe
        // l76x x2-x4))
        let rix = ix_held(r);
        let rl = if rix.is_some() { (vec![], 2) } else { self.addr_lines(r) };
        if ll.1 <= 1 && rl.1 <= 1 {
            self.out.truncate(n);
            self.rt = rt0;
            return false;
        }
        // (RW1 held: RW4 (gold probe l31_xcmp z12))
        let mut regs = if rt0 >= 2 && std::env::var("NOCPORW4").is_err() { [4usize, 5] } else { [1usize, 4] }.into_iter();
        let mut kl = None;
        let mut kr = None;
        if ll.1 > 1 {
            self.out.extend(ll.0.clone());
            let k = regs.next().unwrap();
            self.use_reg(k);
            self.emit("MOVW", &format!("RW{}, A", k));
            kl = Some(k);
        }
        if let Some((x, sym)) = &rix {
            let k = regs.find(|k| *k != *x as usize).unwrap();
            self.use_reg(k);
            self.emit("MOVEA", &format!("RW{}, @RW{}+{}", k, x, sym));
            kr = Some(k);
        } else if rl.1 > 1 {
            self.out.extend(rl.0.clone());
            let k = regs.next().unwrap();
            self.use_reg(k);
            self.emit("MOVW", &format!("RW{}, A", k));
            kr = Some(k);
        }
        self.emit("MOVW", "A, RW0");
        self.emit("PUSHW", "A");
        match kl {
            Some(k) => self.emit("MOVW", &format!("A, RW{}", k)),
            None => self.out.extend(ll.0),
        }
        match kr {
            Some(k) => self.emit("MOVW", &format!("A, RW{}", k)),
            None => self.out.extend(rl.0),
        }
        let sz = l.ty.size(&self.m);
        self.use_reg(0);
        self.rw0_count();
        self.emit("MOVW", &format!("RW0, #{}", sz));
        let union = matches!(&l.ty.kind, crate::ast::TyKind::Tag(t) if t.borrow().kind == crate::ast::TagKind::Union);
        let d = if self.in_frame(l) && !is_param(l) && !union && !dtb_copy() { "SPB" } else { "DTB" };
        let sr = if self.in_frame(r) && !is_param(r) && !union && !dtb_copy() { "SPB" } else { "DTB" };
        self.emit("MOVSI", &format!("{}, {}", d, sr));
        self.emit("POPW", "A");
        self.emit("MOVW", "RW0, A");
        self.rt = rt0;
        true
    }
}

// ---------------------------------------------------------------- copies
//
// -O 1: a double local set from a variable or a constant and read only in
// the plain statements that follow, before the source can change, is
// replaced by its source in those reads and its stores go.

type VK = *const std::cell::RefCell<crate::ast::Var>;

fn is_var(e: &Expr, k: VK) -> bool {
    matches!(&strip_dcasts(e).kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) == k)
}

/// Reads and other uses of `k` in `e` (the left side of a plain store to
/// `k` not counted); None if `k` is changed some other way.
fn reads_of(e: &Expr, k: VK) -> Option<usize> {
    let mut n = 0usize;
    let mut bad = false;
    crate::ast::walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Var(v) if std::rc::Rc::as_ptr(v) == k => n += 1,
        ExprKind::Assign(Some(_), l, _) | ExprKind::IncDec(_, _, l) if is_var(l, k) => bad = true,
        ExprKind::Addr(l) if is_var(l, k) => bad = true,
        _ => {}
    });
    let lhs = match &e.kind {
        ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) == k) => 1,
        _ => 0,
    };
    (!bad).then(|| n - lhs)
}

/// `s` changed (or possibly changed) by `e`.
fn kills(e: &Expr, s: &Expr) -> bool {
    let ExprKind::Var(sv) = &strip_dcasts(s).kind else { return false };
    let sk = std::rc::Rc::as_ptr(sv);
    let global = { let b = sv.borrow(); b.global || matches!(b.storage, crate::ast::Storage::Extern | crate::ast::Storage::Static) || b.addr_taken };
    let mut k = false;
    crate::ast::walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
            k |= is_var(l, sk) || global && !matches!(strip_dcasts(l).kind, ExprKind::Var(_));
        }
        ExprKind::Call(..) => k |= global,
        _ => {}
    });
    k
}

/// The source of a copy into `k` made by statement `s`.
fn copy_def(s: &Stmt, k: VK) -> Option<Option<Expr>> {
    match s {
        Stmt::Expr(e) => match &e.kind {
            ExprKind::Assign(None, l, r) if matches!(&l.kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) == k) => {
                let ok = dconst_bits(r).is_some() || matches!(&strip_dcasts(r).kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) != k && same_fl(&v.borrow().ty, &l.ty) && v.borrow().ty.q & crate::ast::Q_VOLATILE == 0);
                Some(ok.then(|| (**r).clone()))
            }
            _ => None,
        },
        Stmt::Decl(v, _) if std::rc::Rc::as_ptr(v) == k => match &v.borrow().init {
            Some(crate::ast::Init::Expr(r)) => {
                let ok = dconst_bits(r).is_some() || matches!(&strip_dcasts(r).kind, ExprKind::Var(w) if std::rc::Rc::as_ptr(w) != k && same_fl(&w.borrow().ty, &v.borrow().ty) && w.borrow().ty.q & crate::ast::Q_VOLATILE == 0);
                Some(ok.then(|| r.clone()))
            }
            _ => Some(None).filter(|_| false),
        },
        _ => None,
    }
}

/// A copy's source of the copy's own kind: both doubles, or (NOSCOPY
/// unset) both floats.
fn same_fl(a: &crate::ast::Ty, b: &crate::ast::Ty) -> bool {
    dbl(a) && dbl(b) || sgl(a) && sgl(b) && a.is_float() && b.is_float() && std::env::var("NOSCOPY").is_err()
}

/// The plan for `k` in one statement list: (def index, end, source).
fn plan_list(v: &[Stmt], k: VK) -> Option<Vec<(usize, usize, Expr)>> {
    let mut out = vec![];
    let mut i = 0;
    while i < v.len() {
        match copy_def(&v[i], k) {
            Some(Some(src)) => {
                let mut j = i + 1;
                while j < v.len() {
                    if copy_def(&v[j], k).is_some() {
                        break;
                    }
                    match &v[j] {
                        Stmt::Expr(e) if !kills(e, &src) => j += 1,
                        Stmt::Empty(_) => j += 1,
                        // (another local's declaration that neither reads
                        // k nor changes the source, and a return, which
                        // ends the list (NOCOPYDR; probe l74x x1-x6))
                        Stmt::Decl(w, _) if std::rc::Rc::as_ptr(w) != k && std::env::var("NOCOPYDR").is_err() && match &w.borrow().init {
                            None => true,
                            Some(crate::ast::Init::Expr(e)) => reads_of(e, k) == Some(0) && !kills(e, &src),
                            _ => false,
                        } => j += 1,
                        Stmt::Return(Some(e), _) if !kills(e, &src) && std::env::var("NOCOPYDR").is_err() => {
                            j += 1;
                            break;
                        }
                        _ => break,
                    }
                }
                out.push((i, j, src));
                i = j;
            }
            Some(None) => return None,
            None => i += 1,
        }
    }
    Some(out)
}

fn stmt_reads(s: &Stmt, k: VK) -> Option<usize> {
    let mut tot = Some(0usize);
    collect_top(s, &mut |e| {
        tot = match (tot, reads_of(e, k)) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        }
    });
    tot
}

/// As stmt_reads, an arm under a constant test that never takes it left
/// out.
pub(super) fn stmt_reads_live(s: &Stmt, k: VK) -> Option<usize> {
    if std::env::var("NOFDEADARM").is_ok() {
        return stmt_reads(s, k);
    }
    fn kv(c: &Expr) -> Option<bool> {
        match &c.kind {
            ExprKind::Const(v) => Some(*v != 0),
            ExprKind::FConst(v) => Some(*v != 0.0),
            _ => None,
        }
    }
    match s {
        Stmt::Block(v, ..) => v.iter().try_fold(0usize, |a, x| Some(a + stmt_reads_live(x, k)?)),
        Stmt::If(c, a, b, _) => {
            let t = kv(c);
            let mut n = reads_of(c, k)?;
            if t != Some(false) {
                n += stmt_reads_live(a, k)?;
            }
            if let (Some(b), true) = (b, t != Some(true)) {
                n += stmt_reads_live(b, k)?;
            }
            Some(n)
        }
        _ => stmt_reads(s, k),
    }
}

/// Each top-level expression of a statement (Decl initializers too).
fn collect_top(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => f(e),
        Stmt::Decl(v, _) => {
            if let Some(crate::ast::Init::Expr(e)) = &v.borrow().init {
                f(e);
            }
        }
        Stmt::Block(v, ..) => v.iter().for_each(|x| collect_top(x, f)),
        Stmt::If(c, a, b, _) => {
            f(c);
            collect_top(a, f);
            if let Some(b) = b {
                collect_top(b, f);
            }
        }
        Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => {
            f(c);
            collect_top(b, f);
        }
        Stmt::For(i, c, st, b, ..) => {
            for x in [i, c, st].into_iter().flatten() {
                f(x);
            }
            collect_top(b, f);
        }
        Stmt::Switch(c, b, _) => {
            f(c);
            collect_top(b, f);
        }
        _ => {}
    }
}

/// Applies the copies in every statement list; the locals gone.
/// -O 1: a float or double local never read: its stores of values free of
/// side effects dropped, its initialiser too, the local gone (NODEADFL;
/// gold probe o34_znest z4-z7, fuzz seed 37).
fn dead_flocals(body: &mut Stmt, locals: &[VarRef]) -> Vec<VK> {
    let mut gone = vec![];
    if std::env::var("NODEADFL").is_ok() {
        return gone;
    }
    let pure = |x: &Expr| x.ty.q & crate::ast::Q_VOLATILE == 0 && !{ let mut f = false; crate::ast::walk_expr(x, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) || y.ty.q & crate::ast::Q_VOLATILE != 0); f };
    for l in locals {
        let ok = { let b = l.borrow(); b.ty.is_float() && !b.addr_taken && !b.param && b.ty.q & crate::ast::Q_VOLATILE == 0 && b.storage == crate::ast::Storage::Auto && !b.name.starts_with('.') };
        if !ok {
            continue;
        }
        let k = std::rc::Rc::as_ptr(l);
        // (reads under a test known false not counted: the arm is never
        // made (probe l74n n6, n7; fuzz seed 1032 f2; NOFDEADARM))
        if stmt_reads_live(body, k) != Some(0) {
            continue;
        }
        // (every store a statement of its own, its value pure)
        let mut stores = 0usize;
        collect_top(body, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, t, _) | ExprKind::IncDec(_, _, t) = &x.kind { if is_var(t, k) { stores += 1; } }));
        let mut plain = 0usize;
        fn each(s: &Stmt, f: &mut dyn FnMut(&Stmt)) {
            f(s);
            match s {
                Stmt::Block(v, ..) => v.iter().for_each(|x| each(x, f)),
                Stmt::If(_, a, b, _) => { each(a, f); if let Some(b) = b { each(b, f); } }
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => each(b, f),
                _ => {}
            }
        }
        each(body, &mut |s| if let Stmt::Expr(e) = s { if let ExprKind::Assign(None, t, r) = &e.kind { if is_var(t, k) && pure(r) { plain += 1; } } });
        let init_ok = match &l.borrow().init { None => true, Some(crate::ast::Init::Expr(e)) => pure(e), _ => false };
        if plain != stores || !init_ok {
            continue;
        }
        // (each statement's line kept, as the original (the mark: a line
        // with no code))
        const MARK: u32 = 0x4000_0000;
        fn clear(s: &mut Stmt, k: VK) {
            match s {
                Stmt::Expr(e) if matches!(&e.kind, ExprKind::Assign(None, t, _) if is_var(t, k)) => {
                    *s = Stmt::Empty(e.line | MARK);
                }
                Stmt::Block(v, ..) => {
                    let mut i = 0;
                    while i < v.len() {
                        if let Stmt::Decl(var, line) = &v[i] {
                            if std::rc::Rc::as_ptr(var) == k && var.borrow().init.is_some() {
                                let line = *line;
                                var.borrow_mut().init = None;
                                v.insert(i + 1, Stmt::Empty(line | MARK));
                                i += 2;
                                continue;
                            }
                        }
                        clear(&mut v[i], k);
                        i += 1;
                    }
                }
                Stmt::If(_, a, b, _) => { clear(a, k); if let Some(b) = b { clear(b, k); } }
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => clear(b, k),
                _ => {}
            }
        }
        clear(body, k);
        gone.push(k);
    }
    gone
}

/// One node of a walk replacing reads of k by src (a copy or a constant):
/// true when replaced (its inside not walked again).
pub(super) fn subst_read(x: &mut Expr, k: VK, src: &Expr) -> bool {
    if let Some(y) = matches!(&x.kind, ExprKind::Bin(_, a, _) if is_var(a, k) && dconst_bits(src).is_some()).then(|| {
        let ExprKind::Bin(op, a, b) = &x.kind else { unreachable!() };
        let mut a = (**a).clone();
        a.kind = ExprKind::FConst(dconst_value(src).unwrap_or(0.0));
        kswap(&Expr { kind: ExprKind::Bin(*op, Box::new(a), b.clone()), ty: x.ty.clone(), line: x.line })
    }).flatten() {
        *x = y;
        crate::opt::walk_mut(x, &mut |z| {
            if matches!(&z.kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) == k) {
                *z = src.clone();
                return true;
            }
            false
        });
        return true;
    }
    if matches!(&x.kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) == k) {
        let ty = x.ty.clone();
        *x = src.clone();
        if !dbl(&x.ty) {
            *x = Expr { kind: ExprKind::Cast(Box::new(x.clone()), true), ty, line: x.line };
        }
        return true;
    }
    false
}

thread_local! {
    static CALL_ONLY: RefCell<Vec<VK>> = const { RefCell::new(vec![]) };
}

/// A local whose store of a call's own value (not converted, no
/// arithmetic) was made the call alone (fprop's NOFDSECALL): named in
/// `-g` as in RW0 still, as a float local kept (gold probe l71v v4, v6,
/// l70z z4); with a conversion or arithmetic it is `A, 0` (l74z2).
pub(crate) fn note_call_only(k: VK) {
    CALL_ONLY.with(|c| c.borrow_mut().push(k));
}

pub(crate) fn call_only_local(k: VK) -> bool {
    CALL_ONLY.with(|c| c.borrow().contains(&k))
}

pub(crate) fn dcopy_prop(body: &mut Stmt, locals: &[VarRef]) -> Vec<VK> {
    CALL_ONLY.with(|c| c.borrow_mut().clear());
    let mut gone = vec![];
    if std::env::var("NODCOPY").is_ok() {
        return gone;
    }
    // (constants carried first; a local left unread then dropped; then
    // dead stores; then unread locals again, below -O 3 not one whose
    // reads were carried (probe l70z z3: its constant store kept at -O 1
    // and -O 2, dropped from -O 3 and -K SIZE up))
    let touched = super::fprop::run(body, locals);
    super::fprop::vanish(body, locals);

    // (a local whose reads were all carried: gone; an `if` it leaves with
    // no code dropped as by a dead store, the local read as written
    // (probe l72g at -O 3))
    if !touched.is_empty() {
        let tl: Vec<VarRef> = locals.iter().filter(|l| touched.contains(&std::rc::Rc::as_ptr(l))).cloned().collect();
        gone.extend(dead_flocals(body, &tl));
        if !has_labels_any(body) {
            super::fprop::drop_dead_ifs(body, true);
        }
    }
    ddead_stores(body);
    let lab = has_labels_any(body);
    super::fprop::dse(body, locals, true);
    if !lab {
        super::fprop::drop_dead_ifs(body, false);
    }
    super::fprop::dse(body, locals, false);
    if !lab {
        super::fprop::drop_dead_ifs(body, true);
    }
    let lv = crate::opt::OPT_LEVEL.with(|l| l.get());
    let rest: Vec<VarRef> = locals.iter().filter(|l| lv >= 3 || !touched.contains(&std::rc::Rc::as_ptr(l))).cloned().collect();
    gone.extend(dead_flocals(body, &rest));
    if !has_labels_any(body) {
        super::fprop::drop_dead_ifs(body, false);
    }
    // (below -O 3 such a local keeps its place and its constant store,
    // though nothing reads it now (z3 at -O 1))
    PINNED.with(|p| *p.borrow_mut() = if lv < 3 && std::env::var("NOFPIN").is_err() { touched.clone() } else { vec![] });
    for l in locals {
        let ok = { let b = l.borrow(); (dbl(&b.ty) || b.ty.is_float() && sgl(&b.ty) && std::env::var("NOSCOPY").is_err()) && !b.addr_taken && b.ty.q & crate::ast::Q_VOLATILE == 0 && b.storage != crate::ast::Storage::Static && !b.name.starts_with('.') };
        if !ok {
            continue;
        }
        let k = std::rc::Rc::as_ptr(l);
        if kept_local(k) || VANISHED.with(|m| m.borrow().contains(&k)) {
            continue;
        }
        let Some(total) = stmt_reads(body, k) else { continue };
        // the plans of every list, and the reads they cover
        let mut covered = 0usize;
        let mut fail = false;
        let mut defs = 0usize;
        visit_lists(body, &mut |v| {
            match plan_list(v, k) {
                Some(p) => {
                    for (i, j, _) in &p {
                        defs += 1;
                        for s in &v[i + 1..*j] {
                            covered += stmt_reads(s, k).unwrap_or(usize::MAX / 4);
                        }
                    }
                }
                None => fail = true,
            }
        });
        // (every store to k a planned copy)
        let mut stores = 0usize;
        collect_top(body, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, _) = &x.kind { if is_var(l, k) { stores += 1; } }));
        let decl_init = l.borrow().init.is_some() as usize;
        if fail || defs == 0 || covered != total || stores + decl_init != defs {
            if std::env::var("NOPARTCOPY").is_err() {
                partial_copies(body, k);
            }
            continue;
        }
        visit_lists_mut(body, &mut |v| {
            let Some(p) = plan_list(v, k) else { return };
            for (i, j, src) in p.iter().rev() {
                for s in &mut v[i + 1..*j] {
                    crate::opt::stmt_exprs_mut(s, &mut |e| {
                        let mut hit = false;
                        crate::opt::walk_mut(e, &mut |x| {
                            let r = subst_read(x, k, src);
                            hit |= r;
                            r
                        });
                        if hit {
                            super::fprop::refold(e);
                        }
                    });
                }
                // (the store's line stays)
                let mark: u32 = 0x4000_0000;
                if let Stmt::Decl(var, line) = &v[*i] {
                    let line = *line;
                    var.borrow_mut().init = None;
                    v.insert(i + 1, Stmt::Empty(line | mark));
                } else {
                    let line = match &v[*i] { Stmt::Expr(e) => e.line, _ => 0 };
                    v[*i] = Stmt::Empty(line | mark);
                }
            }
        });
        gone.push(k);
    }
    gone
}

/// Whether `e` changes `k` in any way.
fn writes_k(e: &Expr, k: VK) -> bool {
    let mut w = false;
    crate::ast::walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) if is_var(l, k) => w = true,
        _ => {}
    });
    w
}

/// A local's copies carried where its other stores keep it (-O 1 and
/// up): each copy's reads up to the next change of it or of its source
/// read from the source; the copy's store dropped when the statement that
/// ends its reach stores the local again without reading it, or a return
/// ends it, kept otherwise (`float x0 = a; gf = x0; x0 = ff();` stores
/// `a` to gf directly, `x0 = ff()` stays; a store in an `if` after keeps
/// the copy's store too) (NOPARTCOPY; probe l74p p1-p5; fuzz seed 1101 f2).
fn partial_copies(body: &mut Stmt, k: VK) {
    visit_lists_mut(body, &mut |v| {
        let mut i = 0;
        while i < v.len() {
            let src = match copy_def(&v[i], k) {
                Some(Some(src)) => src,
                _ => {
                    i += 1;
                    continue;
                }
            };
            let mut j = i + 1;
            let mut drop = false;
            while j < v.len() {
                match &v[j] {
                    Stmt::Expr(e) if !writes_k(e, k) && !kills(e, &src) => j += 1,
                    Stmt::Expr(e) => {
                        // (stored again, not read by the store: the copy dead)
                        if let ExprKind::Assign(None, l, r) = &e.kind {
                            drop = matches!(&l.kind, ExprKind::Var(w) if std::rc::Rc::as_ptr(w) == k) && reads_of(r, k) == Some(0) && !kills(r, &src) && !writes_k(r, k);
                        }
                        break;
                    }
                    Stmt::Empty(_) => j += 1,
                    Stmt::Decl(w, _) if std::rc::Rc::as_ptr(w) != k && match &w.borrow().init {
                        None => true,
                        Some(crate::ast::Init::Expr(e)) => reads_of(e, k) == Some(0) && !kills(e, &src),
                        _ => false,
                    } => j += 1,
                    Stmt::Return(Some(e), _) if !kills(e, &src) && !writes_k(e, k) => {
                        j += 1;
                        drop = true;
                        break;
                    }
                    _ => break,
                }
            }
            // (the statement that stores k again does not read it: left be)
            let end = if drop && matches!(v.get(j - 1), Some(Stmt::Return(..))) { j } else { j.min(v.len()) };
            let mut any = false;
            for s in &mut v[i + 1..end] {
                crate::opt::stmt_exprs_mut(s, &mut |e| {
                    let mut hit = false;
                    crate::opt::walk_mut(e, &mut |x| {
                        let r = subst_read(x, k, &src);
                        hit |= r;
                        r
                    });
                    if hit {
                        super::fprop::refold(e);
                    }
                    any |= hit;
                });
            }
            if drop && any {
                let mark: u32 = 0x4000_0000;
                if let Stmt::Decl(var, line) = &v[i] {
                    let line = *line;
                    var.borrow_mut().init = None;
                    v.insert(i + 1, Stmt::Empty(line | mark));
                    i += 1;
                    j += 1;
                } else {
                    let line = match &v[i] { Stmt::Expr(e) => e.line, _ => 0 };
                    v[i] = Stmt::Empty(line | mark);
                }
            }
            i = j.max(i + 1);
        }
    });
}

fn visit_lists(s: &Stmt, f: &mut dyn FnMut(&[Stmt])) {
    match s {
        Stmt::Block(v, ..) => {
            f(v);
            v.iter().for_each(|x| visit_lists(x, f));
        }
        Stmt::If(_, a, b, _) => {
            visit_lists(a, f);
            if let Some(b) = b {
                visit_lists(b, f);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => visit_lists(b, f),
        _ => {}
    }
}

fn visit_lists_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Vec<Stmt>)) {
    match s {
        Stmt::Block(v, ..) => {
            f(v);
            v.iter_mut().for_each(|x| visit_lists_mut(x, f));
        }
        Stmt::If(_, a, b, _) => {
            visit_lists_mut(a, f);
            if let Some(b) = b {
                visit_lists_mut(b, f);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => visit_lists_mut(b, f),
        _ => {}
    }
}

/// Optimized, a function making no call: a scratch RW0 (no variable's,
/// not a block copy's count, not in a form only RW0..RW3 have) moved to
/// RW4 when neither RW4 nor RW5 is otherwise used (NOLEAFR4).
pub(super) fn leaf_r4(body: &mut [Line], used: &mut [bool; 8]) {
    let args = |l: &Line| -> Option<String> {
        match l {
            Line::Ins(_, a) | Line::Br(_, a, _) => Some(a.clone()),
            _ => None,
        }
    };
    let mut any0 = false;
    for l in body.iter() {
        match l {
            Line::Dbg(d) if d.contains("._SYMBOL") && d.contains(", R, \"RW0\"") => return,
            Line::Raw(_) => return,
            Line::Ins(o, _) if o.starts_with("CALL") || o.starts_with("INT") || o.starts_with("MOVS") || o.starts_with("SC") || o.starts_with("FILS") || o == "RETI" => return,
            _ => {}
        }
        let Some(a) = args(l) else { continue };
        let toks: Vec<&str> = a.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect();
        if toks.iter().any(|t| matches!(*t, "RW4" | "RW5" | "RL2" | "R0" | "R1" | "R2" | "R3" | "RL0" | "VW0")) {
            return;
        }
        if toks.contains(&"RW0") {
            any0 = true;
            // (forms only RW0..RW3 have: @RW0, @RW0+ and @RW0+RW7)
            let mut s = a.as_str();
            while let Some(i) = s.find("@RW0") {
                let rest = &s[i + 4..];
                // (a symbol or a displacement past a byte: RW4 has no such
                // form (NOLEAFR4SYM; was `@RW4+_ti`, out of range: build
                // failure, narrowgen n161))
                let ok = rest.starts_with('+') && if std::env::var("NOLEAFR4SYM").is_err() {
                    let d: String = rest[1..].chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
                    d.parse::<i32>().map_or(false, |v| (-128..=127).contains(&v)) && !rest[1 + d.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                } else {
                    rest[1..].starts_with(|c: char| c.is_ascii_digit() || c == '_' || c == '-')
                };
                if !ok {
                    return;
                }
                s = rest;
            }
        }
    }
    if !any0 || !used[0] || used[4] || used[5] {
        return;
    }
    for l in body.iter_mut() {
        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
            let mut out = String::new();
            let mut cur = String::new();
            for c in a.chars().chain(std::iter::once('\0')) {
                if c.is_ascii_alphanumeric() || c == '_' {
                    cur.push(c);
                } else {
                    out.push_str(if cur == "RW0" { "RW4" } else { &cur });
                    cur.clear();
                    if c != '\0' {
                        out.push(c);
                    }
                }
            }
            *a = out;
        }
    }
    used[0] = false;
    used[4] = true;
    // (its scratch RW1 as well in RW5, by the same tests (NOLEAFR5; gold
    // probe cm m1, m6, m9))
    if std::env::var("NOLEAFR5").is_ok() || !used[1] {
        return;
    }
    let mut any1 = false;
    for l in body.iter() {
        if matches!(l, Line::Dbg(d) if d.contains("._SYMBOL") && d.contains(", R, \"RW1\"")) {
            return;
        }
        let Some(a) = args(l) else { continue };
        let toks: Vec<&str> = a.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect();
        if toks.iter().any(|t| matches!(*t, "RW5" | "R2" | "R3" | "VW1")) {
            return;
        }
        if toks.contains(&"RW1") {
            any1 = true;
            let mut s = a.as_str();
            while let Some(i) = s.find("@RW1") {
                let rest = &s[i + 4..];
                // (a symbol or a displacement past a byte: RW4 has no such
                // form (NOLEAFR4SYM; was `@RW4+_ti`, out of range: build
                // failure, narrowgen n161))
                let ok = rest.starts_with('+') && if std::env::var("NOLEAFR4SYM").is_err() {
                    let d: String = rest[1..].chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
                    d.parse::<i32>().map_or(false, |v| (-128..=127).contains(&v)) && !rest[1 + d.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                } else {
                    rest[1..].starts_with(|c: char| c.is_ascii_digit() || c == '_' || c == '-')
                };
                if !ok {
                    return;
                }
                s = rest;
            }
        }
    }
    if !any1 {
        return;
    }
    for l in body.iter_mut() {
        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
            let mut out = String::new();
            let mut cur = String::new();
            for c in a.chars().chain(std::iter::once('\0')) {
                if c.is_ascii_alphanumeric() || c == '_' {
                    cur.push(c);
                } else {
                    out.push_str(if cur == "RW1" { "RW5" } else { &cur });
                    cur.clear();
                    if c != '\0' {
                        out.push(c);
                    }
                }
            }
            *a = out;
        }
    }
    used[1] = false;
    used[5] = true;
}

/// Optimized: a double computed and stored to an object at a fixed
/// address (a member of a global, or reached through a local or
/// parameter pointer), the object read by the next statement: the value
/// kept in a frame temporary (`.df`), copied to the object, and read from
/// the temporary (NODSTFWD; gold probes d05_mem, d14_fwd).
pub(crate) fn dstore_fwd(body: &mut Stmt) {
    if std::env::var("NODSTFWD").is_ok() {
        return;
    }
    // (an address the store cannot change: no memory read for it)
    fn fixed(e: &Expr, addr: bool) -> bool {
        match &e.kind {
            ExprKind::Var(v) => {
                let b = v.borrow();
                b.ty.q & crate::ast::Q_VOLATILE == 0 && (addr || !b.addr_taken && !b.global && !matches!(b.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern))
            }
            ExprKind::Const(_) => true,
            ExprKind::Member(x, ..) => fixed(x, true),
            ExprKind::Addr(x) => fixed(x, true),
            ExprKind::Deref(x) => fixed(x, false),
            ExprKind::Cast(x, _) => fixed(x, addr),
            ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl, a, b) => fixed(a, addr) && fixed(b, addr),
            _ => false,
        }
    }
    // (the same object read as the double stored: `u.w` at u's offset 0
    // is not `u.d` (NODSTFWDTY; mrc-rtl union-copy-store-to-source))
    let tyck = std::env::var("NODSTFWDTY").is_err();
    let same = move |x: &Expr, l: &Expr| crate::codegen::same_lvalue(x, l) && (!tyck || dbl(&x.ty) && x.ty.size(&Default::default()) == l.ty.size(&Default::default()));
    let reads = move |e: &Expr, l: &Expr| -> usize {
        let mut n = 0;
        crate::ast::walk_expr(e, &mut |x| if same(x, l) { n += 1 });
        n
    };
    // (the variable an lvalue lies in; None: reached through a pointer)
    fn root(e: &Expr) -> Option<*const std::cell::RefCell<crate::ast::Var>> {
        match &e.kind {
            ExprKind::Var(v) => Some(std::rc::Rc::as_ptr(v)),
            ExprKind::Member(x, ..) | ExprKind::Cast(x, _) | ExprKind::Addr(x) => root(x),
            ExprKind::Deref(x) => match &x.kind {
                ExprKind::Addr(y) => root(y),
                ExprKind::Cast(y, _) => root(&Expr { kind: ExprKind::Deref(y.clone()), ty: e.ty.clone(), line: 0 }),
                ExprKind::Bin(BinOp::Add | BinOp::Sub, a, b) => {
                    let p = if a.ty.is_ptr() || a.ty.is_array() { a } else { b };
                    match &p.kind {
                        ExprKind::Addr(y) => root(y),
                        ExprKind::Var(v) if v.borrow().ty.is_array() => Some(std::rc::Rc::as_ptr(v)),
                        ExprKind::Member(..) => root(p),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }
    // (the next statement storing into the object stored to: not
    // forwarded, its store would go to the source (NODSTFWDST; mrc-rtl
    // union-copy-store-to-source))
    let stores_into = |e: &Expr, l: &Expr| -> bool {
        if std::env::var("NODSTFWDST").is_ok() {
            return false;
        }
        let lr = root(l);
        let mut hit = false;
        crate::ast::walk_expr(e, &mut |x| {
            let t = match &x.kind {
                ExprKind::Assign(_, t, _) | ExprKind::IncDec(_, _, t) => t,
                _ => return,
            };
            match (lr, root(t)) {
                (Some(a), Some(b)) => hit |= a == b,
                (None, Some(b)) => hit |= unsafe { (*b).borrow().addr_taken || (*b).borrow().global },
                (Some(a), None) => hit |= unsafe { (*a).borrow().addr_taken || (*a).borrow().global },
                (None, None) => hit = true,
            }
        });
        hit
    };
    // (the statement read in: the first of a block, or of an `if` on a
    // constant other than 0 (NODSTFWDIN; gold u17 y1-y3))
    fn first_expr(s: &Stmt) -> Option<&Expr> {
        match s {
            Stmt::Expr(e) => Some(e),
            Stmt::Block(v, ..) if std::env::var("NODSTFWDIN").is_err() => v.iter().find(|x| !matches!(x, Stmt::Empty(_))).and_then(first_expr),
            Stmt::If(c, a, None, _) if std::env::var("NODSTFWDIN").is_err() && (matches!(&c.kind, ExprKind::Const(k) if *k != 0) || matches!(&c.kind, ExprKind::FConst(k) if *k != 0.0)) => first_expr(a),
            _ => None,
        }
    }
    fn first_expr_mut(s: &mut Stmt) -> Option<&mut Expr> {
        match s {
            Stmt::Expr(e) => Some(e),
            Stmt::Block(v, ..) => v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_))).and_then(first_expr_mut),
            Stmt::If(_, a, None, _) => first_expr_mut(a),
            _ => None,
        }
    }
    let calls = |e: &Expr| { let mut f = false; crate::ast::walk_expr(e, &mut |y| f |= matches!(y.kind, ExprKind::Call(..)) || y.ty.q & crate::ast::Q_VOLATILE != 0); f };
    visit_lists_mut(body, &mut |v| {
        let mut i = 0;
        while i + 1 < v.len() {
            let ok1 = match &v[i] {
                Stmt::Expr(e1) => match &e1.kind {
                    ExprKind::Assign(None, l, r) => {
                        let r = strip_dcasts(r);
                        dbl(&l.ty) && !matches!(l.kind, ExprKind::Var(_)) && l.ty.q & crate::ast::Q_VOLATILE == 0
                            && (!is_lvalue(r) || matches!(r.kind, ExprKind::Var(_)) && fixed(r, true) && r.ty.q & crate::ast::Q_VOLATILE == 0 && std::env::var("NODSTFWDV").is_err()) && dconst_bits(r).is_none() && fixed(l, true)
                    }
                    _ => false,
                },
                _ => false,
            };
            // (the statement reading it: the next, or past statements that
            // neither read it nor store where it could be, nor call (NODSTFWDGAP;
            // gold u17 y4))
            let mut tj = None;
            if ok1 {
                let Stmt::Expr(e1) = &v[i] else { unreachable!() };
                let ExprKind::Assign(None, l, _) = &e1.kind else { unreachable!() };
                let mut j = i + 1;
                while j < v.len() {
                    let Some(e2) = first_expr(&v[j]) else { break };
                    if reads(e2, l) > 0 {
                        if !stores_into(e2, l) && !matches!(&e2.kind, ExprKind::Assign(_, l2, _) if crate::codegen::same_lvalue(l2, l)) {
                            tj = Some(j);
                        }
                        break;
                    }
                    if std::env::var("NODSTFWDGAP").is_ok() || !matches!(v[j], Stmt::Expr(_)) || calls(e2) || stores_into(e2, l) {
                        break;
                    }
                    j += 1;
                }
            }
            if let Some(j) = tj {
                let Stmt::Expr(e1) = v[i].clone() else { unreachable!() };
                let ExprKind::Assign(None, l, r) = e1.kind else { unreachable!() };
                let line = e1.line;
                // (a variable's value stored: the variable read instead)
                if let ExprKind::Var(_) = strip_dcasts(&r).kind {
                    let src = strip_dcasts(&r).clone();
                    if let Some(e2) = first_expr_mut(&mut v[j]) {
                        crate::opt::walk_mut(e2, &mut |x| {
                            if same(x, &l) {
                                *x = Expr { line: x.line, ..src.clone() };
                                true
                            } else {
                                false
                            }
                        });
                    }
                    i += 1;
                    continue;
                }
                let mut t = crate::opt::atemp(&l.ty.unqual());
                if let ExprKind::Var(x) = &t.kind {
                    x.borrow_mut().name = ".df".into();
                }
                t.line = line;
                let set = Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), r), ty: l.ty.unqual(), line });
                let store = Stmt::Expr(Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(t.clone())), ty: l.ty.unqual(), line: 0 });
                v[i] = Stmt::Block(vec![set, store], line, 0);
                if let Some(e2) = first_expr_mut(&mut v[j]) {
                    // (the temporary the left operand of a sum or product)
                    if std::env::var("NODSTFWDSW").is_err() {
                        crate::opt::walk_mut(e2, &mut |x| {
                            if let ExprKind::Bin(BinOp::Add | BinOp::Mul, a, b) = &mut x.kind {
                                if same(strip_dcasts(b), &l) && !same(strip_dcasts(a), &l) {
                                    std::mem::swap(a, b);
                                }
                            }
                            false
                        });
                    }
                    crate::opt::walk_mut(e2, &mut |x| {
                        if same(x, &l) {
                            *x = Expr { line: x.line, ..t.clone() };
                            true
                        } else {
                            false
                        }
                    });
                }
            }
            i += 1;
        }
    });
}

/// Optimized, a function without loops or jumps: a store to a double
/// local or parameter with no side effects, read by no later statement,
/// dropped, its line kept (NODDEAD; gold probe d12_copy).
fn ddead_stores(body: &mut Stmt) {
    if std::env::var("NODDEAD").is_ok() {
        return;
    }
    fn flat(s: &Stmt) -> bool {
        match s {
            Stmt::Block(v, ..) => v.iter().all(flat),
            Stmt::If(_, a, b, _) => flat(a) && b.as_deref().map_or(true, flat),
            Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) | Stmt::Goto(..) | Stmt::Label(..) | Stmt::Asm(..) => false,
            _ => true,
        }
    }
    if !flat(body) {
        return;
    }
    let Stmt::Block(v, ..) = body else { return };
    let mark: u32 = 0x4000_0000;
    for i in 0..v.len() {
        let k = match &v[i] {
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign(None, l, r) => match &l.kind {
                    ExprKind::Var(x) => {
                        let b = x.borrow();
                        let ok = dbl(&b.ty) && !b.addr_taken && !b.global && !matches!(b.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern) && b.ty.q & crate::ast::Q_VOLATILE == 0 && !b.name.starts_with('.');
                        let mut pure = true;
                        crate::ast::walk_expr(r, &mut |y| pure &= !matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) && !matches!(&y.kind, ExprKind::Var(z) if z.borrow().ty.q & crate::ast::Q_VOLATILE != 0));
                        if ok && pure { Some(std::rc::Rc::as_ptr(x)) } else { None }
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        let Some(k) = k else { continue };
        if v[i + 1..].iter().all(|s| stmt_reads(s, k) == Some(0)) {
            let line = match &v[i] { Stmt::Expr(e) => e.line, _ => 0 };
            v[i] = Stmt::Empty(line | mark);
        }
    }
}

thread_local! {
    /// the tests of the loops being put out, innermost last
    static LOOP_TESTS: RefCell<Vec<Option<*const Expr>>> = RefCell::new(vec![]);
}

/// A loop's test kept while the loop is put out.
pub(super) struct LoopTest(bool);

impl LoopTest {
    pub(super) fn enter(s: &Stmt) -> LoopTest {
        let c = match s {
            Stmt::While(c, ..) => Some(Some(c as *const Expr)),
            Stmt::For(_, c, ..) => Some(c.as_ref().map(|c| c as *const Expr)),
            Stmt::DoWhile(_, c, ..) => Some(Some(c as *const Expr)),
            _ => None,
        };
        match c {
            Some(c) => {
                LOOP_TESTS.with(|t| t.borrow_mut().push(c));
                LoopTest(true)
            }
            None => LoopTest(false),
        }
    }

    /// Whether the innermost loop's test leaves RW0's variable in A: the
    /// variable compared with something not a constant.
    pub(super) fn reads_rw0(rv: &HashMap<*const std::cell::RefCell<crate::ast::Var>, u8>) -> bool {
        let Some(Some(c)) = LOOP_TESTS.with(|t| t.borrow().last().copied()) else { return false };
        let c: &Expr = unsafe { &*c };
        match &strip_casts(c).kind {
            ExprKind::Bin(op, a, b) if is_cmp(*op) => {
                matches!(&strip_casts(a).kind, ExprKind::Var(v) if rv.get(&std::rc::Rc::as_ptr(v)) == Some(&0)) && !matches!(strip_casts(b).kind, ExprKind::Const(_))
            }
            _ => false,
        }
    }
}

impl Drop for LoopTest {
    fn drop(&mut self) {
        if self.0 {
            LOOP_TESTS.with(|t| {
                t.borrow_mut().pop();
            });
        }
    }
}

/// Optimized: the original takes the value of `a || a` or `a && a` (one
/// object, read twice) as 1, whatever a holds (NOLVSAME; gold probe
/// i08_oror: `i = j || j;` stores 1).  Done for an assignment's value;
/// a test of the same form is made rightly.
pub(crate) fn lv_same(body: &mut Stmt) {
    if std::env::var("NOLVSAME").is_ok() {
        return;
    }
    crate::opt::stmt_exprs_mut(body, &mut |e| crate::opt::walk_mut(e, &mut |x| {
        if let ExprKind::Assign(None, _, r) = &mut x.kind {
            let hit = matches!(&strip_casts(r).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b)
                if crate::codegen::same_lvalue(strip_casts(a), strip_casts(b)) && strip_casts(a).ty.q & crate::ast::Q_VOLATILE == 0 && !strip_casts(a).ty.is_float());
            if hit {
                let ty = r.ty.clone();
                let line = r.line;
                **r = Expr { kind: ExprKind::Const(1), ty, line };
            }
        }
        false
    }));
}

/// `a || a` or `a && a`: one object tested twice.
pub(super) fn same_logic(e: &Expr) -> bool {
    std::env::var("NOLVSAME").is_err() && matches!(&strip_casts(e).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b)
        if crate::codegen::same_lvalue(strip_casts(a), strip_casts(b)) && strip_casts(a).ty.q & crate::ast::Q_VOLATILE == 0 && !strip_casts(a).ty.is_float())
}

/// The test of `a || a` (`a && a`) put out from n as the original makes
/// it: the second test alone, the first and its label gone.
pub(super) fn same_logic_cond(out: &mut Vec<Line>, n: usize) {
    let code: Vec<usize> = (n..out.len()).filter(|&i| !matches!(out[i], Line::Dbg(_))).collect();
    let Some(&last) = code.last() else { return };
    let brs: Vec<usize> = code.iter().copied().filter(|&i| matches!(out[i], Line::Br(..))).collect();
    if brs.len() != 2 {
        return;
    }
    let Line::Br(_, _, lt) = out[brs[0]].clone() else { return };
    // (its label placed here, or later by the statement)
    let here = matches!(&out[last], Line::Label(t) if *t == lt);
    if !here && (last != brs[1] || code.iter().any(|&i| matches!(&out[i], Line::Label(t) if *t == lt))) {
        return;
    }
    let first: Vec<Line> = out[n..brs[0]].iter().filter(|x| !matches!(x, Line::Dbg(_))).cloned().collect();
    let second: Vec<Line> = out[brs[0] + 1..brs[1]].iter().filter(|x| !matches!(x, Line::Dbg(_))).cloned().collect();
    if first != second {
        return;
    }
    if here {
        out.remove(last);
    } else {
        DROP_LABELS.with(|d| d.borrow_mut().push(lt));
    }
    out.drain(n..=brs[0]);
}

thread_local! {
    /// labels whose only branch was dropped, removed at the function's end
    static DROP_LABELS: RefCell<Vec<String>> = RefCell::new(vec![]);
}

/// The labels same_logic_cond dropped the branches to, removed.
pub(super) fn drop_labels(body: &mut Vec<Line>) {
    let mut d = DROP_LABELS.with(|d| std::mem::take(&mut *d.borrow_mut()));
    // (one another branch still jumps to: kept (NODROPUSED; memgen m13:
    // `if (a && a) return x;`))
    if std::env::var("NODROPUSED").is_err() {
        d.retain(|t| !body.iter().any(|l| matches!(l, Line::Br(_, _, x) if x == t) || matches!(l, Line::Ins(o, a) if o == ".DATA.H" && a == t)));
    }
    if !d.is_empty() {
        body.retain(|l| !matches!(l, Line::Label(t) if d.contains(t)));
    }
}

/// Optimized: a word register loaded into A again where A still holds it:
/// just tested by that load and a branch, or after a label only that branch
/// reaches, the code before the label jumping away (NORLWTEST; gold probe
/// t09_hleaf f7: a register saved around a block copy).
pub fn a_holds_rw(body: &mut Vec<Line>) {
    if std::env::var("NORLWTEST").is_ok() {
        return;
    }
    let cond = |l: &Line| matches!(l, Line::Br(o, p, _) if o != "BRA" && o != "BRA16" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW"));
    let mut i = 0;
    while i < body.len() {
        let Line::Ins(op, a) = &body[i] else { i += 1; continue };
        if !(op == "MOVW" && a.starts_with("A, RW") && a.len() == 6) {
            i += 1;
            continue;
        }
        // (only a register saved around a block copy)
        let save = matches!(body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, p)) if o == "PUSHW" && p == "A")
            && body[i + 1..].iter().take(8).any(|x| matches!(x, Line::Ins(o, _) if o == "MOVSI"));
        if !save {
            i += 1;
            continue;
        }
        let a = a.clone();
        let loaded = |b: &[Line], k: usize| b[..k].iter().rev().find(|x| !matches!(x, Line::Dbg(_))).map_or(false, |x| matches!(x, Line::Ins(o, p) if o == "MOVW" && *p == a));
        let prev = body[..i].iter().enumerate().rev().find(|(_, x)| !matches!(x, Line::Dbg(_)));
        let held = match prev {
            Some((k, l)) if cond(l) => loaded(body, k),
            Some((k, Line::Label(lab))) => {
                let jumps_away = body[..k].iter().rev().find(|x| !matches!(x, Line::Dbg(_))).map_or(false, |x| matches!(x, Line::Br(o, _, _) if o == "BRA" || o == "BRA16"));
                let refs: Vec<usize> = body.iter().enumerate().filter(|(_, x)| matches!(x, Line::Br(_, _, t) if t == lab)).map(|(j, _)| j).collect();
                jumps_away && refs.len() == 1 && cond(&body[refs[0]]) && loaded(body, refs[0])
            }
            _ => false,
        };
        if held {
            body.remove(i);
        } else {
            i += 1;
        }
    }
}

/// `l op= r` with a float or double operand where the operation's type is
/// not `l`'s: `l = (T)((C)l op (C)r)`, C the usual arithmetic type.
pub(super) fn mixed_compound(op: BinOp, l: &Expr, r: &Expr) -> Option<Expr> {
    if std::env::var("NOMIXOPEQ").is_ok() || !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) {
        return None;
    }
    if !(l.ty.is_float() || r.ty.is_float()) || l.ty.is_ptr() {
        return None;
    }
    let c = if dbl(&l.ty) || dbl(&r.ty) {
        Ty::base(crate::ast::Base::Double)
    } else {
        Ty::base(crate::ast::Base::Float)
    };
    let same = |t: &Ty| t.is_float() && dbl(t) == dbl(&c);
    if same(&l.ty) {
        return None;
    }
    let cast = |e: &Expr, t: &Ty| if same(&e.ty) { e.clone() } else { Expr { kind: ExprKind::Cast(Box::new(e.clone()), false), ty: t.clone(), line: e.line } };
    let b = Expr { kind: ExprKind::Bin(op, Box::new(cast(l, &c)), Box::new(cast(r, &c))), ty: c.clone(), line: r.line };
    Some(Expr { kind: ExprKind::Cast(Box::new(b), false), ty: l.ty.unqual(), line: l.line })
}

thread_local! {
    /// -O 0: an lvalue whose address is held in a register for the
    /// statement (a compound assignment through a pointer).
    static PIN: RefCell<Option<(Expr, Mem)>> = RefCell::new(None);
}

/// -O 0, `*p op= r` mixed (a float through a plain pointer, r a double
/// holding a ?: of doubles, whose copies count in RW0): the pointer kept
/// in a word at the frame's top, RW0 loaded from it for the read and
/// again for the store (NOPINW; gold probe o42_pfq, fuzz seed 116).
pub(super) fn pinw_case(l: &Expr, r: &Expr) -> bool {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) != 0 || std::env::var("NOPINW").is_ok() {
        return false;
    }
    if !l.ty.is_float() {
        return false;
    }
    let sl = strip_casts(l);
    if !matches!(sl.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) {
        return false;
    }
    let Some((pb, _)) = super::ptr_disp(sl) else { return false };
    if !matches!(strip_casts(pb).kind, ExprKind::Var(_)) {
        return false;
    }
    let mut q = false;
    crate::ast::walk_expr(r, &mut |x| q |= matches!(x.kind, ExprKind::Cond(..)) && dbl(&x.ty));
    q
}

impl<'a> Gen<'a> {
    /// The pinned address in RW0 again from its word, when RW0 was
    /// written since it was loaded (NOPINW).
    pub(super) fn pinw_reload(&mut self) {
        let Some((off, at)) = PINW.with(|c| c.get()) else { return };
        let w = Mem::Frame(off);
        // (a label since: reached by a path the load is not on, as the
        // second arm of a ?: (NOPINWLBL; fuzz seed 1872 f5 at -O 0, wrong
        // code: `ps->d = c ? (-a) : -232.175;` stored the constant
        // through an RW0 loaded only in the first arm; the original loads
        // it in each arm, r46 n2))
        let lbl = std::env::var("NOPINWLBL").is_err();
        let clob = at == usize::MAX || self.out[at.min(self.out.len())..].iter().any(|l| matches!(l, Line::Ins(o, a) if a.starts_with("RW0,") || a.starts_with("RL0,") || o.starts_with("MOVS") || o.starts_with("CALL")) || lbl && matches!(l, Line::Label(..)));
        if clob {
            self.emit("MOVW", &format!("RW0, {}", w.fmt()));
            PINW.with(|c| c.set(Some((off, self.out.len()))));
        }
    }
}

/// The pointer word of the pin in force (NOPINW).
pub(super) fn pinw_word() -> Option<Mem> {
    PINW.with(|c| c.get()).map(|(off, _)| Mem::Frame(off))
}

/// The last planning's pointer word (NOPINW).
pub(super) fn pinw_planned() -> bool {
    PLAN_PINW.with(|c| c.get())
}

/// The pointer word's case on a float (single, not mixed): its old value
/// read first, kept in a long word (NOPINW; gold probe o44_pfq2 w1-w3).
pub(super) fn pinw_float(l: &Expr, r: &Expr) -> bool {
    !dbl(&l.ty) && !dbl(&r.ty) && pinw_case(l, r)
}

/// The last planning's float old-value word.
pub(super) fn pinwf_planned() -> bool {
    PLAN_PINWF.with(|c| c.get())
}

/// The register-held address of `e`, when it is the pinned lvalue.
pub(super) fn pinned(e: &Expr) -> Option<Mem> {
    // (a ?:'s store pin: for the store only, not a read of the same
    // lvalue in an arm's value (NODCPINX; probe l74g g3: `MOVW RW1, _ps`
    // for it))
    if PIN_EXACT.with(|c| c.get()) == 2 {
        return None;
    }
    PIN.with(|p| match &*p.borrow() {
        Some((l, m)) if same_lvalue(l, strip_casts(e)) => Some(m.clone()),
        _ => None,
    })
}

pub(super) fn unpin(pin: bool) {
    if pin {
        PIN_EXACT.with(|c| c.set(0));
        PIN.with(|p| *p.borrow_mut() = None);
        PINW.with(|c| c.set(None));
    }
}

thread_local! {
    /// The register count before a pin (restored when it goes).
    static PIN_RT: std::cell::Cell<usize> = std::cell::Cell::new(0);
    static PIN_SKIP: std::cell::Cell<bool> = std::cell::Cell::new(false);
    static PIN_AT: std::cell::Cell<usize> = std::cell::Cell::new(0);
    /// A store-only pin: 1 in force, 2 suspended while a value is pushed
    /// (NODCPINX).
    static PIN_EXACT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl<'a> Gen<'a> {
    /// The pin gone, the registers as before it.
    pub(super) fn unpin_rt(&mut self, pin: bool) {
        if pin {
            unpin(true);
            if std::env::var("NOPINRT").is_err() {
                self.rt = PIN_RT.with(|c| c.get());
                if RW1_KEPT.with(|k| k.get()) {
                    let g = PIN_AT.with(|c| c.get());
                    let bad = self.out[g.min(self.out.len())..].iter().any(|l| matches!(l, Line::Ins(o, a) if o != "PUSHW" && o != "POPW" && (a.starts_with("RW1,") || a.starts_with("RL0,"))));
                    if bad {
                        self.emit("???", "RW1 written while it holds a pointer");
                    }
                }
                RW1_KEPT.with(|k| k.set(PIN_SKIP.with(|c| c.get())));
            }
        }
    }
}

impl<'a> Gen<'a> {
    /// -O 0, `l op= r` with `l` reached through a pointer in memory (a
    /// float or a double): the pointer loaded once into RW0, RW1 when a
    /// block copy takes RW0, and used for the read and the store
    /// (NOPINOPEQ; gold probes s08_mixed g5, g6, d15_lspill h10).
    pub(super) fn pin_lvalue(&mut self, l: &Expr, r: &Expr, mixed: bool) -> bool {
        if self.level() >= 1 || std::env::var("NOPINOPEQ").is_ok() || PIN.with(|p| p.borrow().is_some()) {
            return false;
        }
        let sl = strip_casts(l);
        if !matches!(sl.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) || self.mem_operand(sl).is_some() {
            return false;
        }
        let Some((pb, d)) = ptr_disp(sl) else { return false };
        if pb.ty.is_far_ptr(&self.m) {
            return false;
        }
        let Some(pm) = self.mem_operand(strip_casts(pb)) else { return false };
        let _ = mixed;
        if pinw_case(l, r) && pinw_planned() {
            if pb.ty.size(&self.m) != 2 {
                return false;
            }
            let w = Mem::Frame(-2);
            self.emit("MOVW", &format!("A, {}", pm.fmt()));
            self.emit("MOVW", &format!("{}, A", w.fmt()));
            self.use_reg(0);
            // (a double: RW0 loaded when first used; its old value copied
            // from the word's address)
            let at = if dbl(&l.ty) {
                usize::MAX
            } else {
                self.emit("MOVW", &format!("RW0, {}", w.fmt()));
                self.out.len()
            };
            PIN.with(|p| *p.borrow_mut() = Some((sl.clone(), Mem::Reg(0, d))));
            PINW.with(|c| c.set(Some((-2, at))));
            PIN_RT.with(|c| c.set(self.rt));
            PIN_SKIP.with(|c| c.set(RW1_KEPT.with(|k| k.get())));
            PIN_AT.with(|c| c.set(self.out.len()));
            return true;
        }
        let reg = if !mixed && snap(sl) && heavy(r) { 1 } else { 0 };
        self.use_reg(reg);
        self.emit("MOVW", &format!("RW{}, {}", reg, pm.fmt()));
        PIN.with(|p| *p.borrow_mut() = Some((sl.clone(), Mem::Reg(reg as u8, d))));
        // (the pinned register kept from other uses (NOPINRT; fuzz seed
        // 23: ps->f *= b * pf[1], pf read through RW1))
        PIN_RT.with(|c| c.set(self.rt));
        // (RW1 pinned: RW0 stays free, to count the copy that snaps the
        // operand (gold probe d15_lspill))
        if std::env::var("NOPINRT").is_err() && reg == 0 {
            self.rt = self.rt.max(1);
        }
        // (RW1 pinned: the values from RL2 on, RW0 left to count copies
        // (NOPINRT; fuzz seed 31, wrong code before))
        // (RW1 pinned: words still from RW0, longs past RL0, and RW1
        // checked not written while pinned (NOPINRT; fuzz seed 31, wrong
        // code before))
        PIN_SKIP.with(|c| c.set(RW1_KEPT.with(|k| k.get())));
        PIN_AT.with(|c| c.set(self.out.len()));
        if std::env::var("NOPINRT").is_err() && reg == 1 {
            RW1_KEPT.with(|k| k.set(true));
        }
        true
    }
}

thread_local! {
    /// The operands of the arguments' conversions of the calls being made.
    static ARGS: RefCell<Vec<*const Expr>> = RefCell::new(Vec::new());
}

/// A call's arguments noted (each one's converted operand) while it is
/// made.
pub(super) struct ArgNote(usize);

impl ArgNote {
    pub(super) fn new(e: &Expr) -> ArgNote {
        let n = ARGS.with(|v| v.borrow().len());
        if std::env::var("NOARGHIX").is_err() {
            if let ExprKind::Call(_, args) = &e.kind {
                ARGS.with(|v| {
                    let mut v = v.borrow_mut();
                    for a in args {
                        if let ExprKind::Cast(x, _) = &a.kind {
                            v.push(&**x as *const Expr);
                        }
                    }
                });
            }
        }
        ArgNote(n)
    }
}

impl Drop for ArgNote {
    fn drop(&mut self) {
        ARGS.with(|v| v.borrow_mut().truncate(self.0));
    }
}

/// `x` the operand of a conversion that is a call's argument.
pub(super) fn is_arg(x: &Expr) -> bool {
    ARGS.with(|v| v.borrow().contains(&(x as *const Expr)))
}

/// Optimized: a word or byte integer converted to a float or a double and
/// back to an integer no wider: the integer itself, converted (exact)
/// (NOFRTRIP; gold probe c06_fhr f1, f2 at -O 1).
thread_local! {
    static DEAD_DECL: RefCell<Vec<*const RefCell<crate::ast::Var>>> = const { RefCell::new(vec![]) };
}

thread_local! {
    static PINNED: RefCell<Vec<VK>> = const { RefCell::new(vec![]) };
}

/// A local kept with its stores though unread (dcopy_prop, below -O 3).
pub(super) fn kept_local(k: VK) -> bool {
    PINNED.with(|p| p.borrow().contains(&k))
}

/// A loop's body that is empty and not a dropped store (fprop's mark,
/// whose line comes with the body itself): its line word.
pub(super) fn unmarked_empty(body: &Stmt) -> Option<u32> {
    match body {
        Stmt::Empty(l) if *l == u32::MAX || *l & 0x4000_0000 == 0 || *l >= 0xC000_0000 => Some(*l),
        _ => None,
    }
}

/// An `if` dropped (fprop): the labels it would have taken, two or three.
pub(super) const IF_GONE2: u32 = u32::MAX - 40;
pub(super) const IF_GONE3: u32 = u32::MAX - 41;
/// An else arm left with no code by dead stores: its label.
pub(super) const ELSE_GONE: u32 = u32::MAX - 43;

/// As IF_GONE2, IF_GONE3, for an `if` emptied by dead stores.
pub const IF_DROP2: u32 = u32::MAX - 44;
pub const IF_DROP3: u32 = u32::MAX - 45;

pub(super) fn if_gone_labels(l: u32) -> u32 {
    match l {
        ELSE_GONE => 1,
        IF_DROP2 => 2,
        IF_DROP3 => 3,
        IF_GONE2 => 2,
        IF_GONE3 => 3,
        _ => 0,
    }
}

thread_local! {
    static VANISHED: RefCell<Vec<VK>> = const { RefCell::new(vec![]) };
}

/// A local gone with its declaration: no symbol, no line (fprop::vanish).
pub(super) fn set_vanished(v: Vec<VK>) {
    VANISHED.with(|m| *m.borrow_mut() = v);
}

pub(super) fn vanished(v: &VarRef) -> bool {
    VANISHED.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v)))
}

/// A declaration's initializer marked dropped (fprop).
pub(super) fn mark_dead_decl(v: &VarRef) {
    DEAD_DECL.with(|m| m.borrow_mut().push(std::rc::Rc::as_ptr(v)));
}

/// A declaration's initializer dropped (drop_dead_fconst).
pub(super) fn dead_decl(v: &VarRef) -> bool {
    DEAD_DECL.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v)))
}

/// -O 1 and up: a float or double local set to a constant, the next
/// statement in the block setting it again without reading it: the first
/// set dropped (NOFDEADK; gold probe o05_negz n3).
fn drop_dead_fconst(s: &mut Stmt) {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 || std::env::var("NOFDEADK").is_ok() {
        return;
    }
    fn reads(e: &Expr, v: &VarRef) -> bool {
        let mut f = false;
        crate::ast::walk_expr(e, &mut |y| f |= matches!(&y.kind, ExprKind::Var(w) if std::rc::Rc::ptr_eq(w, v)));
        f
    }
    fn target(s: &Stmt) -> Option<(VarRef, Expr)> {
        if let Stmt::Decl(v, _) = s {
            let b = v.borrow();
            let ok = b.ty.is_float() && b.storage == Storage::Auto && b.ty.q & crate::ast::Q_VOLATILE == 0;
            let k = match &b.init {
                Some(crate::ast::Init::Expr(e)) if dconst_bits(e).is_some() => Some(e.clone()),
                _ => None,
            };
            drop(b);
            return k.filter(|_| ok).map(|e| (v.clone(), e));
        }
        let Stmt::Expr(e) = s else { return None };
        let ExprKind::Assign(None, l, r) = &e.kind else { return None };
        let ExprKind::Var(v) = &l.kind else { return None };
        let b = v.borrow();
        (l.ty.is_float() && !b.global && !b.param && b.storage == Storage::Auto && b.ty.q & crate::ast::Q_VOLATILE == 0).then(|| (v.clone(), (**r).clone()))
    }
    match s {
        Stmt::Block(v, ..) => {
            let mut i = 0;
            while i + 1 < v.len() {
                let dead = match (target(&v[i]), target(&v[i + 1])) {
                    (Some((x, r1)), Some((y, r2))) => !matches!(v[i + 1], Stmt::Decl(..)) && std::rc::Rc::ptr_eq(&x, &y) && (dconst_bits(&r1).is_some() || matches!(r1.kind, ExprKind::Const(_))) && !reads(&r2, &x),
                    _ => false,
                };
                if dead {
                    if let Stmt::Decl(d, _) = &v[i] {
                        // (its symbol and line kept)
                        DEAD_DECL.with(|m| m.borrow_mut().push(std::rc::Rc::as_ptr(d)));
                        i += 1;
                        continue;
                    }
                    v.remove(i);
                } else {
                    i += 1;
                }
            }
            v.iter_mut().for_each(drop_dead_fconst);
        }
        Stmt::If(_, a, b, _) => {
            drop_dead_fconst(a);
            if let Some(b) = b {
                drop_dead_fconst(b);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => drop_dead_fconst(b),
        _ => {}
    }
}

pub(crate) fn fold_round_trips(body: &mut Stmt) {
    drop_dead_fconst(body);
    if std::env::var("NOFRTRIP").is_ok() {
        return;
    }
    fn fold(e: &mut Expr) {
        // (a negated x * 0.0, x read for nothing: +0.0, before the product
        // itself is folded (NOZMULNG; probe l74m n4))
        // (negated again: left whole, the zero negated at run time, -0.0
        // (probe l74m n6))
        if let ExprKind::Un(crate::ast::UnOp::Neg, y) = &e.kind {
            if matches!(y.kind, ExprKind::Un(crate::ast::UnOp::Neg, _)) && zmul(y).is_some() && std::env::var("NOZMULNG").is_err() {
                return;
            }
        }
        if matches!(e.kind, ExprKind::Un(crate::ast::UnOp::Neg, _)) {
            if let Some(x) = zmul(e) {
                if !zmul_mem(x) && !zcomp(x) && znest(e).is_none() {
                    *e = zero_of(e);
                    return;
                }
            }
        }
        match &mut e.kind {
            ExprKind::Bin(op, a, b) if e.ty.is_float() && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) && std::env::var("NOXMXFOLD").is_err() => {
                let k0 = (dconst_value(a).is_some(), dconst_value(b).is_some());
                fold(a);
                fold(b);
                // (an operand made 0.0 by x - x: the operation folded as
                // a written constant one, the original's double 0.0 /
                // -119.0 as +0.0 (probe l74z t1, y6; fuzz seed 1056 f0))
                let k1 = (dconst_value(a).is_some(), dconst_value(b).is_some());
                if k1.0 && k1.1 && k0 != k1 {
                    if let Some(k) = fold_float(e) {
                        *e = k;
                        return;
                    }
                }
            }
            ExprKind::Assign(None, a, b) => {
                fold(a);
                fold(b);
                // (a float stored, the negation of a +0.0 the folding made
                // (x - x, x * 0.0): +0.0, as doubles are (NOFNEGZST; probe
                // l78h m1, m4, m6, n1, nd; fuzz seed 1681 f1 at -O 1; inside
                // an operation the negation is kept, nc))
                if crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOFNEGZST").is_err() && b.ty.is_float() && b.ty.size(&crate::codegen::Model::default()) == 4 {
                    if let ExprKind::Un(crate::ast::UnOp::Neg, y) = &b.kind {
                        // (or x * 0.0 with x worked out, made 0.0 when it
                        // is made: x converted, then +0.0 stored (nb))
                        if dconst_bits(y) == Some(0) || std::env::var("NOFNEGZST2").is_err() && zmul(y).is_some() && znest(y).is_none() {
                            let y = (**y).clone();
                            **b = y;
                        }
                    }
                }
            }
            ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
                fold(a);
                fold(b);
            }
            ExprKind::Cast(x, _) | ExprKind::Un(_, x) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::IncDec(_, _, x) | ExprKind::Member(x, ..) => fold(x),
            ExprKind::Call(f, args) => {
                fold(f);
                args.iter_mut().for_each(fold);
            }
            ExprKind::Cond(c, a, b) => {
                fold(c);
                fold(a);
                fold(b);
            }
            _ => {}
        }
        let m = crate::codegen::Model::default();
        // (-O 1 and up: x * 0.0, x read for nothing, is 0.0; a double in
        // memory kept for its copy (zmul_mem) (NOZMUL; gold probe o03_alg))
        // (x - x, x the same object, read for nothing: 0.0 (NOXMX; gold
        // probe o16_xmx; the library's x + -x is -0.0))
        if let ExprKind::Bin(BinOp::Sub, a, b) = &e.kind {
            if e.ty.is_float() && crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOXMX").is_err()
                && is_lvalue(a) && crate::codegen::same_lvalue(a, b) && a.ty.q & crate::ast::Q_VOLATILE == 0
                && !{ let mut f = false; crate::ast::walk_expr(a, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); f }
            {
                *e = zero_of(e);
                return;
            }
        }
        // (-O 1: && or || decided by a constant, the other operand free of
        // side effects: the constant (NOFKDECIDE; gold probe o31_lork k1,
        // k2, k4, k9)
        if let ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b) = &e.kind {
            let decides = |x: &Expr| match &x.kind {
                ExprKind::Const(c) => (*c != 0) == (*op == BinOp::LOr),
                ExprKind::FConst(v) if x.ty.is_float() => (*v != 0.0) == (*op == BinOp::LOr),
                _ => false,
            };
            let pure = |x: &Expr| x.ty.q & crate::ast::Q_VOLATILE == 0 && !{ let mut f = false; crate::ast::walk_expr(x, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) || y.ty.q & crate::ast::Q_VOLATILE != 0); f };
            if crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOFKDECIDE").is_err() && (decides(a) && pure(b) || decides(b) && pure(a)) {
                *e = Expr { kind: ExprKind::Const((*op == BinOp::LOr) as i64), ty: e.ty.clone(), line: e.line };
                return;
            }
        }
        if let Some(x) = zmul(e) {
            if !zmul_mem(x) && !zcomp(x) && znest(e).is_none() {
                let z = zero_of(e);
                *e = match &e.kind {
                    ExprKind::Assign(Some(_), l, _) => Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(z)), ty: e.ty.clone(), line: e.line },
                    _ => z,
                };
                return;
            }
        }
        // (-O 1 and up: a conversion to a float type of a conversion to
        // another that was exact (an integer of a word or less, a long to
        // a double, a float to a double): converted once (`(float)(double)
        // gl` is LTOF, `(double)(float)gi` ITOD, `(float)(double)fa` fa)
        // (NOFCVT2; gold probe l50 k1-k4, fuzz seed 826))
        if let ExprKind::Cast(x, _) = &e.kind {
            if let ExprKind::Cast(i, _) = &x.kind {
                let exact = |i: &Expr, to: &crate::ast::Ty| if i.ty.is_float() { dbl(to) && sgl(&i.ty) } else { i.ty.is_integer() && (i.ty.size(&m) <= 2 || i.ty.size(&m) == 4 && dbl(to)) };
                if e.ty.is_float() && x.ty.is_float() && exact(i, &x.ty) && crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOFCVT2").is_err() {
                    let i = (**i).clone();
                    let ty = e.ty.clone();
                    *e = if i.ty.is_float() && sgl(&i.ty) == sgl(&ty) {
                        let mut i = i;
                        i.ty = ty;
                        i
                    } else {
                        Expr { kind: ExprKind::Cast(Box::new(i), false), ty, line: e.line }
                    };
                    return;
                }
            }
        }
        if let ExprKind::Cast(x, _) = &e.kind {
            if let ExprKind::Cast(i, _) = &x.kind {
                // (a long too, signed, or from an unsigned word (NOFRTRIPL;
                // gold probe o34_znest z5))
                let wide = e.ty.size(&m) == 4 && i.ty.size(&m) <= 2 && (e.ty.is_signed() || !i.ty.is_signed()) && std::env::var("NOFRTRIPL").is_err();
                // (narrower too, a word to a byte: exact all the same
                // (NOFRTRIPN; probe l74r r1, r2, r5, r6; fuzz seed 1056 f2:
                // `gc = (float)k`))
                let narrow = e.ty.size(&m) == 1 && i.ty.size(&m) == 2 && std::env::var("NOFRTRIPN").is_err();
                // (and whatever the signedness: `(unsigned)(float)gi` is
                // gi, `(unsigned long)(float)gi` gi extended with its sign
                // (NOFRTRIPS; probe l74t t1-t4, t6, t8; fuzz seed 1177 f4))
                let anysign = std::env::var("NOFRTRIPS").is_err() && i.ty.size(&m) <= 2 && (e.ty.size(&m) <= 2 || e.ty.size(&m) == 4);
                let wide = wide || anysign && e.ty.size(&m) == 4;
                if e.ty.is_integer() && x.ty.is_float() && i.ty.is_integer() && (e.ty.size(&m) <= 2 || wide) && i.ty.size(&m) <= 2 && (narrow || anysign || i.ty.size(&m) < e.ty.size(&m) || i.ty.size(&m) == e.ty.size(&m) && i.ty.is_signed() == e.ty.is_signed()) {
                    let i = (**i).clone();
                    let ty = e.ty.clone();
                    *e = if i.ty.size(&m) == ty.size(&m) && i.ty.is_signed() == ty.is_signed() {
                        let mut i = i;
                        i.ty = ty;
                        i
                    } else {
                        Expr { kind: ExprKind::Cast(Box::new(i), false), ty, line: e.line }
                    };
                }
            }
        }
    }
    crate::opt::stmt_exprs_mut(body, &mut fold);
}

/// A call that copies a double variable argument to a temporary before
/// its pushes (a block copy).
pub(crate) fn call_copies(e: &Expr) -> bool {
    let ExprKind::Call(f, args) = &e.kind else { return false };
    let ft = f.ty.func().cloned();
    let args: Vec<Expr> = args.iter().enumerate().map(|(i, a)| if sgl(&a.ty) && promoted(ft.as_deref(), i) { dcast(a) } else { a.clone() }).collect();
    let n = pre_count(&args);
    args[..n].iter().any(|a| dbl(&a.ty) && is_lvalue(a) && dconst_bits(a).is_none() && !loc_arg(a))
}

/// -O 1: a double local argument, which nothing else changes: pushed in
/// its turn, not copied (NODLOCARG; gold probe s11_mcall).
fn loc_arg(a: &Expr) -> bool {
    dbl(&a.ty) && crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NODLOCARG").is_err()
        && matches!(&a.kind, ExprKind::Var(v) if { let v = v.borrow(); !v.global && !v.addr_taken && v.ty.q & crate::ast::Q_VOLATILE == 0 && !matches!(v.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern) })
}

thread_local! {
    /// RW1 holds a pointer while RW0 is used again.
    static RW1_KEPT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// RW1 holds a pointer while RW0 is used again: RL0 not to be taken.
pub(super) fn rw1_kept() -> bool {
    RW1_KEPT.with(|c| c.get())
}

/// The pin's register loaded: checked from here on.
pub(super) fn pin_mark(n: usize) {
    PIN_AT.with(|c| c.set(n));
}

/// A ?: value as a non-commutative operation's left operand: kept in its
/// own temporary (NODCONDL).
/// `c ? x : y` op b, op `+` or `*`, b worked out (a conversion, an
/// operation): the ?: made into its temporary before b (NODCONDLF; probe
/// l74j j1-j3, j7; fuzz seed 1025 f5: `(gu ? b : pd[2]) + (double)k`).
fn condl_first(a: &Expr, b: &Expr) -> bool {
    std::env::var("NODCONDLF").is_err() && condop(a) && heavy(b) && !condop(b)
}

fn condop(a: &Expr) -> bool {
    matches!(strip_dcasts(a).kind, ExprKind::Cond(..)) && dbl(&strip_dcasts(a).ty) && std::env::var("NODCONDL").is_err()
}

/// -O 1 and up: x * 0.0 (or 0.0 * x, or x *= 0.0) on floats, x free of
/// effects: x (NOZMUL; gold probe o03_alg).
pub(super) fn zmul(e: &Expr) -> Option<&Expr> {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 || std::env::var("NOZMUL").is_ok() || !e.ty.is_float() {
        return None;
    }
    // (+0.0 only: -(x - x) is -(0.0) there, multiplied at run time
    // (NOZMULNEG; gold probe o24_nz, fuzz seed 234))
    let zero = |x: &Expr| dconst_bits(x) == Some(0) && dconst_value(x).map_or(false, |v| std::env::var("NOZMULNEG").is_ok() || v.is_sign_positive())
        // (or itself y * 0.0: (y * 0.0) * x is 0.0, y and x worked out
        // (NOZNEST; fuzz seed 37 at -O 1))
        || std::env::var("NOZNEST").is_err() && zmul(strip_dcasts(x)).is_some();
    let x = match &e.kind {
        // ((double)(int)(x * 0.0): as x * 0.0 (NOZMULII; gold probe
        // o14_dcse e9))
        ExprKind::Cast(i, _) if i.ty.is_integer() && std::env::var("NOZMULII").is_err() => {
            return match &i.kind {
                ExprKind::Cast(y, _) if y.ty.is_float() => zmul(y),
                _ => None,
            };
        }
        // (negated: +0.0 all the same, `-((double)k * 0.0)` is k worked
        // out and +0.0, though k may be negative; not a negation of that
        // (NOZMULNG; probe l74m n2, n4, n6; fuzz seed 1153 f4 at -O 1,
        // whose run printed -0.0 against the original's +0.0))
        ExprKind::Un(crate::ast::UnOp::Neg, y) if matches!(strip_dcasts(y).kind, ExprKind::Bin(BinOp::Mul, ..)) && y.ty.is_float() && std::env::var("NOZMULNG").is_err() => return zmul(y),
        ExprKind::Bin(BinOp::Mul, a, b) if zero(b) => &**a,
        ExprKind::Bin(BinOp::Mul, a, b) if zero(a) => &**b,
        ExprKind::Assign(Some(BinOp::Mul), l, b) if zero(b) => &**l,
        _ => return None,
    };
    let sx = strip_dcasts(x);
    let pure = dconst_bits(sx).is_some() || matches!(&sx.kind, ExprKind::Var(v) if v.borrow().ty.q & crate::ast::Q_VOLATILE == 0)
        || is_lvalue(sx) && !{ let mut f = false; crate::ast::walk_expr(sx, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); f } && sx.ty.q & crate::ast::Q_VOLATILE == 0;
    (pure || mul_pure(sx)).then_some(x).or_else(|| zcomp(x).then_some(x))
}

/// -O 0, `x op (int)(c ? d1 : d2)` on words, x computed and the ?: on
/// doubles: the ?: (its copies count in RW0), x spilled to the slot after
/// its temporary (NOFQSPILL).
pub(crate) fn cond_spill_left_f<'a>(op: BinOp, a: &Expr, b: &'a Expr) -> Option<&'a Expr> {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) != 0 || std::env::var("NOFQSPILL").is_ok() {
        return None;
    }
    if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
        return None;
    }
    let m = crate::ast::Model::default();
    if a.ty.is_float() || b.ty.is_float() || a.ty.size(&m) != 2 || b.ty.size(&m) != 2 {
        return None;
    }
    let mut c = b;
    while let ExprKind::Cast(x, _) = &c.kind {
        c = x;
    }
    if !matches!(c.kind, ExprKind::Cond(..)) || !dbl(&c.ty) {
        return None;
    }
    let sa = strip_casts(a);
    if matches!(sa.kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Member(_, _, _, None) | ExprKind::Cond(..)) {
        return None;
    }
    Some(c)
}

/// A float operation `x op y` (or `x op= y`), x a float object at a fixed
/// address other than a named variable (an array element, a member) and
/// y arithmetic over one ?:: x copied into a frame temporary of its own
/// before y is worked out (after the ?:'s temporary at -O 0, before it
/// optimized) (NOFQCOPY; gold probes d18_order h1, h2, h4, d17_seed4 h2,
/// s08_mixed g8; `x += ...` with x a named variable is read in place).
/// The ?:.
pub(crate) fn fq_left_copy<'a>(a: &Expr, b: &'a Expr) -> Option<&'a Expr> {
    if std::env::var("NOFQCOPY").is_ok() || crate::codegen::FAR_DATA.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let m = crate::ast::Model::default();
    let sa = strip_casts(a);
    if !sa.ty.is_float() || sa.ty.size(&m) != 4 || !a.ty.is_float() || a.ty.size(&m) != 4 || !b.ty.is_float() || b.ty.size(&m) != 4 {
        return None;
    }
    let fixed = match &sa.kind {
        ExprKind::Member(x, _, _, None) => matches!(strip_casts(x).kind, ExprKind::Var(_)),
        ExprKind::Deref(p) => {
            let (base, _) = crate::codegen::split_disp(p);
            matches!(&strip_casts(base).kind, ExprKind::Var(v) if v.borrow().ty.is_array())
                || matches!(&strip_casts(base).kind, ExprKind::Addr(x) if matches!(x.kind, ExprKind::Var(_)))
        }
        _ => false,
    };
    if !fixed {
        return None;
    }
    fn one<'b>(e: &'b Expr, c: &mut Option<&'b Expr>) -> bool {
        match &e.kind {
            ExprKind::Cond(x, _, _) if c.is_none() && !crate::codegen::has_call(x) => { *c = Some(e); true }
            ExprKind::Cast(x, _) | ExprKind::Un(UnOp::Neg, x) => one(x, c),
            ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, x, y) => one(x, c) && one(y, c),
            ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::FConst(_) => true,
            ExprKind::Deref(_) | ExprKind::Member(..) => true,
            _ => false,
        }
    }
    let mut c = None;
    if one(b, &mut c) { c } else { None }
}

/// Optimized, `*p op= y` / `p->m op= y` on a float, p a near pointer
/// variable, y as for fq_left_copy: p into RW0 for the store, again into
/// RW1 for the read, the value copied to a frame temporary before the
/// ?:'s, the store through RW0 (NOFQPTR; gold probes o44_pfq2 w1-w3, wc
/// k5, k8 at -O 1). The ?: and p's displacement.
pub(crate) fn fq_ptr_copy<'a>(l: &'a Expr, r: &'a Expr) -> Option<(&'a Expr, &'a Expr, i32)> {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 || std::env::var("NOFQPTR").is_ok() || crate::codegen::FAR_DATA.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let m = crate::ast::Model::default();
    let sl = strip_casts(l);
    if !sl.ty.is_float() || sl.ty.size(&m) != 4 || !r.ty.is_float() || r.ty.size(&m) != 4 || sl.ty.q & crate::ast::Q_VOLATILE != 0 {
        return None;
    }
    if !matches!(sl.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) {
        return None;
    }
    let (pb, d) = super::ptr_disp(sl)?;
    if !matches!(strip_casts(pb).kind, ExprKind::Var(_)) || !pb.ty.is_ptr() || !(0..=127).contains(&d) {
        return None;
    }
    // (y as fq_left_copy's, read through a fixed place standing in for l)
    let c = fq_rhs_cond(r)?;
    Some((c, pb, d))
}

/// y arithmetic over one ?: (its condition free of calls): the ?:.
fn fq_rhs_cond(b: &Expr) -> Option<&Expr> {
    fn one<'b>(e: &'b Expr, c: &mut Option<&'b Expr>) -> bool {
        match &e.kind {
            ExprKind::Cond(x, _, _) if c.is_none() && !crate::codegen::has_call(x) => { *c = Some(e); true }
            ExprKind::Cast(x, _) | ExprKind::Un(UnOp::Neg, x) => one(x, c),
            ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, x, y) => one(x, c) && one(y, c),
            ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::FConst(_) => true,
            ExprKind::Deref(_) | ExprKind::Member(..) => true,
            _ => false,
        }
    }
    let mut c = None;
    if one(b, &mut c) { c } else { None }
}

/// The zero operand of x * 0.0 when it is itself y * 0.0 (NOZNEST).
pub(super) fn znest(e: &Expr) -> Option<&Expr> {
    zmul(e)?;
    let (a, b) = match &e.kind {
        ExprKind::Bin(BinOp::Mul, a, b) | ExprKind::Assign(Some(BinOp::Mul), a, b) => (&**a, &**b),
        _ => return None,
    };
    [b, a].into_iter().map(strip_dcasts).find(|z| dconst_bits(z).is_none() && zmul(z).is_some())
}

/// A product of plain operands (variables, constants, objects read with no
/// side effects, under casts): x * 0.0 is 0.0 with nothing worked out, as
/// the original reassociates the product (NOZMULP; gold probe o30_plan t3,
/// t5; a sum is worked out (o16_xmx x6)).
fn mul_pure(x: &Expr) -> bool {
    if std::env::var("NOZMULP").is_ok() {
        return false;
    }
    fn all(mut x: &Expr) -> &Expr {
        while let ExprKind::Cast(y, _) = &x.kind {
            x = y;
        }
        x
    }
    fn plain(x: &Expr) -> bool {
        let x = all(x);
        x.ty.q & crate::ast::Q_VOLATILE == 0 && match &x.kind {
            ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::FConst(_) => true,
            ExprKind::Bin(BinOp::Mul, a, b) => plain(a) && plain(b),
            _ => is_lvalue(x) && !{ let mut f = false; crate::ast::walk_expr(x, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..))); f },
        }
    }
    matches!(all(x).kind, ExprKind::Bin(BinOp::Mul, ..)) && dbl(&all(x).ty) && plain(x)
}

/// x * 0.0's x worked out, free of calls, stores and volatile reads: still
/// worked out, its value dropped (NOZCOMP; gold probe o16_xmx).
pub(crate) fn zcomp(x: &Expr) -> bool {
    let sx = strip_dcasts(x);
    if mul_pure(sx) {
        return false;
    }
    if std::env::var("NOZCOMP").is_ok() || is_lvalue(sx) || dconst_bits(sx).is_some() || matches!(sx.kind, ExprKind::Var(_) | ExprKind::Const(_)) {
        return false;
    }
    let mut f = false;
    // (a ?: in x too (NOZCOMPQ; fuzz seed 440 at -O 4: `*pd = ((k ? gf[k
    // & 3] : a) - 25.65) * (double)!674.995f` stores +0.0, x worked out
    // into a slot))
    let q = std::env::var("NOZCOMPQ").is_ok();
    crate::ast::walk_expr(sx, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) || q && matches!(y.kind, ExprKind::Cond(..)) || y.ty.q & crate::ast::Q_VOLATILE != 0);
    !f && (sx.ty.is_float() || sx.ty.is_integer())
}

pub(crate) fn dbl_ty(t: &Ty) -> bool {
    dbl(t)
}

/// A double in memory (not a local or a parameter) under zmul: copied to a
/// frame temporary all the same; not a plain global either, `0.0 * d`
/// (NOZMEMGV; probe l77l z1, z2, z4, z6, z8; an element is, z3, z5, z7).
pub(super) fn zmul_mem(x: &Expr) -> bool {
    let sx = strip_dcasts(x);
    dbl(&sx.ty) && is_lvalue(sx) && !matches!(&sx.kind, ExprKind::Var(v) if { let v = v.borrow(); std::env::var("NOZMEMGV").is_err() || !v.global && !matches!(v.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern) })
}

fn zero_of(e: &Expr) -> Expr {
    let ty = match &e.kind {
        ExprKind::Assign(_, l, _) => l.ty.unqual(),
        _ => e.ty.clone(),
    };
    Expr { kind: ExprKind::FConst(0.0), ty, line: e.line }
}

impl<'a> Gen<'a> {
    /// -O 4: a chain on floats with an integer converted on the right (a
    /// reordered chain's worked-out leaf, applied last): the conversion
    /// first, kept in RL0, the chain then made with its temporary in RL3
    /// (NOFCVTFIRST; probe l58 v1-v12, v25-v36, fuzz seed 879 f1).
    pub(super) fn fcvt_first(&mut self, a: &Expr, b: &Expr, neg_b: bool, commutes: bool) -> bool {
        let sa = strip_casts(a);
        let conv = matches!(&b.kind, ExprKind::Cast(x, _) if !x.ty.is_float() && !calls_helper(x) && self.mem_operand(strip_casts(x)).is_some());
        if self.level() < 4 || self.rt != 0 || std::env::var("NOFCVTFIRST").is_ok() || !conv || !crate::freassoc::fleaf(b) || dbl(&b.ty) || b.ty.size(&self.m) != 4
            || !matches!(sa.kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, ..)) || !calls_helper(sa) || rw1_kept()
        {
            return false;
        }
        self.ev(b);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        self.rt = 2;
        self.ev(a);
        self.rt = 0;
        if commutes && !neg_b {
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", "A, RL0");
        } else {
            self.use_reg(6);
            self.use_reg(7);
            self.emit("MOVL", "RL3, A");
            self.emit("MOVL", "A, RL0");
            if neg_b {
                self.float_negate();
            }
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", "A, RL3");
        }
        true
    }
}

impl<'a> Gen<'a> {
    /// Optimized, a variable in RW0 or RW1: a float left operand that calls
    /// a helper, with a right one that calls one too, kept in a frame
    /// temporary, not RL0 (NOFHOLDFR; fuzz seed 941 f0 at -K SPEED: wrong
    /// code before, RL0 held over the variable k in RW0, then k read).
    pub(super) fn fhold_frame(&mut self, a: &Expr, b: &Expr, neg_b: bool) -> bool {
        let e = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(a.clone()), Box::new(b.clone())), ty: a.ty.clone(), line: a.line };
        if !fhold_test(&e, a, b) {
            return false;
        }
        let m = Mem::Frame(self.cond_temp_off());
        self.ev(a);
        self.emit("MOVL", &format!("{}, A", m.fmt()));
        let was = FHOLD_IN_B.with(|c| c.replace(true));
        self.ev(b);
        FHOLD_IN_B.with(|c| c.set(was));
        if neg_b {
            self.float_negate();
        }
        self.use_reg(4);
        self.use_reg(5);
        self.emit("MOVL", "RL2, A");
        self.emit("MOVL", &format!("A, {}", m.fmt()));
        true
    }
}

thread_local! {
    /// The function has a variable in RW0 or RW1 (set before planning).
    pub(crate) static FHOLD_RW01: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Making the right operand of one kept so.
    static FHOLD_IN_B: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Planning: expressions within the right operand of one kept so.
    static FHOLD: RefCell<std::collections::HashSet<*const Expr>> = RefCell::new(Default::default());
}

/// A new function: whether it has a variable in RW0 or RW1.
pub(crate) fn fhold_reset(rw01: bool) {
    FHOLD_RW01.with(|c| c.set(rw01));
    FHOLD.with(|f| f.borrow_mut().clear());
}

/// Planning (cond_temps): `a op b` on floats, both calling helpers, a
/// variable in RW0 or RW1: a frame temporary for a (fhold_frame).
pub(crate) fn fhold_plan(e: &Expr, a: &Expr, b: &Expr) -> bool {
    // (not within the right operand of one: that one made while the left is
    // kept, as without a variable (RL3))
    if FHOLD.with(|f| f.borrow().contains(&(e as *const Expr))) {
        return false;
    }
    let ok = fhold_ok(e, a, b);
    if ok {
        crate::ast::walk_expr(b, &mut |y| { FHOLD.with(|f| f.borrow_mut().insert(y as *const Expr)); });
    }
    ok
}

fn fhold_ok(e: &Expr, a: &Expr, b: &Expr) -> bool {
    let m = Model::default();
    let ok = crate::opt::OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOFHOLDFR").is_err() && FHOLD_RW01.with(|c| c.get())
        && !fard() && !crate::codegen::FAR_DATA.load(std::sync::atomic::Ordering::Relaxed)
        && e.ty.is_float() && e.ty.size(&m) == 4 && calls_helper(a) && calls_helper(b)
        && !matches!(strip_casts(a).kind, ExprKind::Cond(..)) && fq_left_copy(a, b).is_none()
        // (the right one holding a value of its own in RL3: else the left
        // kept in RL3 (gold probe o10_hold h2, h3))
        && { let mut n = false; crate::ast::walk_expr(b, &mut |y| n |= matches!(&y.kind, ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, x, z) if y.ty.is_float() && y.ty.size(&m) == 4 && calls_helper(x) && calls_helper(z))); n };
    ok
}

fn fhold_test(e: &Expr, a: &Expr, b: &Expr) -> bool {
    !FHOLD_IN_B.with(|c| c.get()) && fhold_ok(e, a, b)
}

fn has_labels_any(s: &Stmt) -> bool {
    match s {
        Stmt::Label(..) | Stmt::Goto(..) => true,
        Stmt::Block(v, ..) => v.iter().any(has_labels_any),
        Stmt::If(_, a, b, _) => has_labels_any(a) || b.as_deref().map_or(false, has_labels_any),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => has_labels_any(b),
        _ => false,
    }
}

/// A written cast of a float or double to its own type: none at all, as
/// the original reads it (`(float)ps->f + a` loads ps first, as `ps->f + a`
/// does, at every level; probe l74b b2; fuzz seed 1028 f2; NOFIDCAST).
pub(crate) fn id_cast(ty: &crate::ast::Ty, e: &Expr, m: &crate::ast::Model) -> bool {
    std::env::var("NOFIDCAST").is_err() && ty.is_float() && e.ty.is_float() && ty.size(m) == e.ty.size(m)
}

/// Optimized: a float ?: of floats stored through an address, as a long
/// one: each arm's value left in A, no temporary (NOCONDLAF; probe l74h
/// h1 at -O 1: `ps->f = gi ? b : gf[1]`; fuzz seed 1028 f4).
thread_local! {
    /// A float ?: left in A had the line again at its join: the closing
    /// line is not repeated after the store (NOCONDLAFL).
    pub(super) static FJOIN: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

pub(super) fn condla_float(l: &Expr, r: &Expr) -> bool {
    std::env::var("NOCONDLAF").is_err() && !dbl(&l.ty) && l.ty.is_float() && !dbl(&r.ty) && r.ty.is_float()
        && matches!(&strip_casts(r).kind, ExprKind::Cond(_, a, b) if strip_casts(r).ty.is_float() && !dbl(&strip_casts(r).ty) && !dbl(&a.ty) && !dbl(&b.ty))
}

/// Optimized: a double ?: stored through a plain near pointer variable:
/// the pointer read into RW0 once, before the test, each arm storing
/// through it (NODCONDPIN; probe l74g g1-g8, l74h h4, h5 at -O 1: `MOVW
/// RW0, _ps` first, no ?: temporary).
pub(super) fn dcond_pin_case(l: &Expr, r: &Expr) -> bool {
    if fard() || std::env::var("NODCONDPIN").is_ok() || crate::opt::OPT_LEVEL.with(|l| l.get()) == 0 && std::env::var("NODCONDPIN0").is_ok() {
        return false;
    }
    // (or a value with a double ?: anywhere in it (NODCONDPINA; probe l76p
    // p3-p6 at -O 0 and -O 1))
    let inner = std::env::var("NODCONDPINA").is_err() && {
        let mut q = false;
        crate::ast::walk_expr(r, &mut |x| q |= matches!(x.kind, ExprKind::Cond(..)) && dbl(&x.ty));
        q
    };
    if !dbl(&l.ty) || !l.ty.is_float() || !(matches!(strip_dcasts(r).kind, ExprKind::Cond(..)) || inner) {
        return false;
    }
    let sl = strip_casts(l);
    if !matches!(sl.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) {
        return false;
    }
    let Some((pb, _)) = ptr_disp(sl) else { return false };
    matches!(&strip_casts(pb).kind, ExprKind::Var(v) if v.borrow().ty.is_ptr() && !v.borrow().ty.is_array()) && !pb.ty.is_far_ptr(&crate::ast::Model::default())
}

impl<'a> Gen<'a> {
    /// The pin of dcond_pin_case: RW0 loaded, kept from other uses.
    pub(super) fn pin_dcond(&mut self, l: &Expr, r: &Expr) -> bool {
        // (-O 1 to -O 3; at -O 4 and the -K levels the pointer is read in
        // each arm (probe l74g g1))
        let lv = self.level();
        if !(0..=3).contains(&lv) || crate::opt::KSIZE_ON.with(|k| k.get()) || self.cfg.kopts.iter().any(|k| k == "SPEED") {
            return false;
        }
        // (-O 0: the pointer kept in its word at the frame's top, RW0
        // loaded from it for each store (probe l74g g1 at -O 0: `LINK #2`))
        if lv == 0 {
            if !dcond_pin_case(l, r) || PIN.with(|p| p.borrow().is_some()) || !pinw_planned() {
                return false;
            }
            let sl = strip_casts(l);
            let Some((pb, d)) = ptr_disp(sl) else { return false };
            if pb.ty.size(&self.m) != 2 {
                return false;
            }
            let Some(pm) = self.mem_operand(strip_casts(pb)) else { return false };
            let w = Mem::Frame(-2);
            self.emit("MOVW", &format!("A, {}", pm.fmt()));
            self.emit("MOVW", &format!("{}, A", w.fmt()));
            self.use_reg(0);
            PIN.with(|p| *p.borrow_mut() = Some((sl.clone(), Mem::Reg(0, d))));
            PINW.with(|c| c.set(Some((-2, usize::MAX))));
            if std::env::var("NODCPINX").is_err() {
                PIN_EXACT.with(|c| c.set(1));
            }
            PIN_RT.with(|c| c.set(self.rt));
            PIN_SKIP.with(|c| c.set(RW1_KEPT.with(|k| k.get())));
            PIN_AT.with(|c| c.set(self.out.len()));
            return true;
        }
        if !dcond_pin_case(l, r) || PIN.with(|p| p.borrow().is_some()) {
            return false;
        }
        let sl = strip_casts(l);
        let Some((pb, d)) = ptr_disp(sl) else { return false };
        let Some(pm) = self.mem_operand(strip_casts(pb)) else { return false };
        if matches!(pm, Mem::Reg(..)) {
            return false;
        }
        self.use_reg(0);
        self.emit("MOVW", &format!("RW0, {}", pm.fmt()));
        PIN.with(|p| *p.borrow_mut() = Some((sl.clone(), Mem::Reg(0, d))));
        if std::env::var("NODCPINX").is_err() {
            PIN_EXACT.with(|c| c.set(1));
        }
        PIN_RT.with(|c| c.set(self.rt));
        PIN_SKIP.with(|c| c.set(RW1_KEPT.with(|k| k.get())));
        PIN_AT.with(|c| c.set(self.out.len()));
        self.rt = self.rt.max(1);
        true
    }
}

/// -O 0, a float ?: of floats stored through a plain near pointer
/// variable: the pointer kept in a word at the frame's top, each arm
/// stored as `*p = v` is, RW0 loaded from the word (NOFCONDPIN; probe
/// l74i i1-i4, l74h h1 at -O 0: `LINK #2`, no ?: temporary).
pub(super) fn fcond_pin_case(l: &Expr, r: &Expr) -> bool {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) != 0 || fard() || std::env::var("NOFCONDPIN").is_ok() {
        return false;
    }
    if dbl(&l.ty) || !l.ty.is_float() || l.ty.q & crate::ast::Q_VOLATILE != 0 {
        return false;
    }
    let sr = strip_casts(r);
    if !matches!(&sr.kind, ExprKind::Cond(_, a, b) if sr.ty.is_float() && !dbl(&sr.ty) && !dbl(&a.ty) && !dbl(&b.ty)) || r.ty.size(&crate::ast::Model::default()) != 4 || !r.ty.is_float() {
        return false;
    }
    let sl = strip_casts(l);
    if !matches!(sl.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) {
        return false;
    }
    let Some((pb, _)) = ptr_disp(sl) else { return false };
    matches!(&strip_casts(pb).kind, ExprKind::Var(v) if v.borrow().ty.is_ptr() && !v.borrow().ty.is_array()) && !pb.ty.is_far_ptr(&crate::ast::Model::default())
}

impl<'a> Gen<'a> {
    /// The store of fcond_pin_case: the pointer copied to its word, each
    /// arm stored through the word as through a pointer local. True if
    /// done.
    pub(super) fn fcond_store(&mut self, l: &Expr, r: &Expr) -> bool {
        if !fcond_pin_case(l, r) || PIN.with(|p| p.borrow().is_some()) || !pinw_planned() {
            return false;
        }
        let ExprKind::Cond(c, a, b) = &strip_casts(r).kind else { return false };
        let sl = strip_casts(l);
        let Some((pb, _)) = ptr_disp(sl) else { return false };
        if pb.ty.size(&self.m) != 2 {
            return false;
        }
        let ExprKind::Var(pv) = &strip_casts(pb).kind else { return false };
        let Some(pm) = self.mem_operand(strip_casts(pb)) else { return false };
        let w = new_dtemp(0, 9998);
        {
            let mut wb = w.borrow_mut();
            wb.ty = pv.borrow().ty.clone();
            wb.offset = -2;
        }
        fn swap(e: &Expr, pv: &VarRef, w: &VarRef) -> Expr {
            let mut x = e.clone();
            fn go(x: &mut Expr, pv: &VarRef, w: &VarRef) {
                match &mut x.kind {
                    ExprKind::Var(v) if std::rc::Rc::ptr_eq(v, pv) => *v = w.clone(),
                    ExprKind::Deref(y) | ExprKind::Cast(y, _) | ExprKind::Member(y, ..) => go(y, pv, w),
                    ExprKind::Bin(_, y, z) => {
                        go(y, pv, w);
                        go(z, pv, w);
                    }
                    _ => {}
                }
            }
            go(&mut x, pv, w);
            x
        }
        let tl = swap(l, pv, &w);
        self.emit("MOVW", &format!("A, {}", pm.fmt()));
        self.emit("MOVW", &format!("{}, A", Mem::Frame(-2).fmt()));
        let else_l = self.new_label();
        let end = self.new_label();
        if !(matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LOr, ..)) && std::env::var("NODQORL").is_err()) {
            self.new_label();
        }
        self.cond(c, false, &else_l);
        for (k, x) in [a, b].into_iter().enumerate() {
            let st = Expr { kind: ExprKind::Assign(None, Box::new(tl.clone()), x.clone()), ty: l.ty.unqual(), line: r.line };
            self.effect(&st);
            if k == 0 {
                self.br("BRA", &end);
                self.label(&else_l);
            }
        }
        self.label(&end);
        true
    }
}

impl<'a> Gen<'a> {
    /// -O 1 to -O 3: a float ?: of floats stored through a pointer, an arm
    /// calling a helper: the address first all the same, the pointer kept
    /// in RW0 over the arms (NOFCONDADDR; probe l74i i3: `MOVW RW0, _pf`
    /// before the test, `ps` read through RW1).
    pub(super) fn fcond_addr_first(&self, l: &Expr, r: &Expr) -> bool {
        let lv = self.level();
        (1..=3).contains(&lv) && !crate::opt::KSIZE_ON.with(|k| k.get()) && !self.cfg.kopts.iter().any(|k| k == "SPEED")
            && std::env::var("NOFCONDADDR").is_err() && condla_float(l, r)
    }
}

/// An unsigned byte made from a float or a double: widened to a long as
/// an int is, EXTW after its ZEXT (NOFUCHL; probe l74r r7, r9, r10 at all
/// levels: `DTOI; ZEXT; EXTW`; fuzz seed 1064 f1).
pub(crate) fn uch_of_float(x: &Expr) -> bool {
    if std::env::var("NOFUCHL").is_ok() || x.ty.is_float() || x.ty.size(&crate::ast::Model::default()) != 1 || x.ty.is_signed() {
        return false;
    }
    let mut y: &Expr = x;
    while let ExprKind::Cast(z, _) = &y.kind {
        if z.ty.is_float() {
            return true;
        }
        y = z;
    }
    false
}

impl<'a> Gen<'a> {
    /// -O 4 and the -K levels: a float made by a call (the call's value,
    /// or converted from it) stored through a pointer: the value first,
    /// then the pointer, as for a helper's value (NOFCALLVAL; probe l74c
    /// c1, c2, c5; fuzz seed 1065 f3: `ps->f = f2(...)`).
    pub(super) fn fcall_val_first(&self, ty: &crate::ast::Ty) -> bool {
        ty.is_float() && !dbl(ty) && std::env::var("NOFCALLVAL").is_err()
            && (self.level() >= 4 || crate::opt::KSIZE_ON.with(|k| k.get()) || self.cfg.kopts.iter().any(|k| k == "SPEED"))
    }
}

/// -O 1 and up: a word just stored, then converted to a float or a double
/// by a helper: read again from memory before the call, not taken from A
/// (NORLCONV; probe l74e2 e4-e8, e10-e13, fuzz seed 1043 f0: `gu = ...; return
/// (6.92 < (float)gu);` is `MOVW _gu, A; MOVW A, _gu; CALLP UITOD`).
pub(crate) fn reload_for_conv(rest: &[Line]) -> bool {
    std::env::var("NORLCONV").is_err()
        && matches!(rest.iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, a)) if o == "CALLP" && matches!(a.as_str(), "ITOD" | "UITOD" | "ITOF" | "UITOF" | "LTOD" | "ULTOD" | "LTOF" | "ULTOF"))
}

/// A float or double global stored and overwritten before anything could
/// read it: the first store gone, as an integer's (opt's global_dse)
/// (NOGDSEFG; probe l74d d5).
pub(crate) fn gdse_float(_t: &Ty) -> bool {
    std::env::var("NOGDSEFG").is_err()
}

/// The own value of such a store: only conversions and loads, no float
/// arithmetic (`d = (b * c) + (double)gi;` stored three times keeps every
/// store, gold probe l26_slots p6, q1, t3).
pub(crate) fn gdse_own_rhs(r: &Expr) -> bool {
    let mut ar = false;
    crate::ast::walk_expr(r, &mut |y| ar |= matches!(y.kind, ExprKind::Bin(..) | ExprKind::Un(..) | ExprKind::Cond(..) | ExprKind::Call(..)) && y.ty.is_float());
    !ar
}

/// In global_dse, the store that writes the global again does not count
/// as a read for its own float value (NOGDSEFOWN; probe l74d d2-d5).
pub(crate) fn gdse_own() -> bool {
    std::env::var("NOGDSEFOWN").is_err()
}

/// In global_dse, an element of a global array read at its symbol plus an
/// index: it reads that array only, not every global as a read through a
/// pointer does (NOGDSEARR; probe l74d d2-d4, l74e3 e1, e2: `gc = 5; gc =
/// gia[3];` drops the first store in the original, `*pi` keeps it (e3)).
pub(crate) fn garr_elem(x: &Expr) -> bool {
    if std::env::var("NOGDSEARR").is_ok() {
        return false;
    }
    fn base(x: &Expr) -> bool {
        let x = crate::codegen::strip_casts(x);
        match &x.kind {
            ExprKind::Bin(BinOp::Add | BinOp::Sub, a, b) => base(a) || matches!(x.kind, ExprKind::Bin(BinOp::Add, ..)) && base(b) && !a.ty.is_ptr(),
            ExprKind::Addr(v) => matches!(&v.kind, ExprKind::Var(g) if { let g = g.borrow(); g.ty.is_array() && (g.global || matches!(g.storage, crate::ast::Storage::Extern | crate::ast::Storage::Static)) }),
            ExprKind::Var(g) => { let g = g.borrow(); g.ty.is_array() && (g.global || matches!(g.storage, crate::ast::Storage::Extern | crate::ast::Storage::Static)) }
            _ => false,
        }
    }
    base(x)
}

/// -O 1 and up: a float just stored (to a frame slot or a symbol), then
/// converted by a helper (FTOI, FTOUI, FTOL, FTOUL, FTOD): read again
/// first, as for a word (NORLFCONV; probe l74r2 q1-q4, q7; fuzz seed 1107
/// f0: `float x0 = 1.0f + gi; gi = (int)x0;` is `MOVL @RW3+-4, A; MOVL A,
/// @RW3+-4; CALLP FTOI`).
pub(crate) fn reload_for_fconv(rest: &[Line]) -> bool {
    std::env::var("NORLFCONV").is_err()
        && matches!(rest.iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, a)) if o == "CALLP" && matches!(a.as_str(), "FTOI" | "FTOUI" | "FTOL" | "FTOUL" | "FTOD"))
}

/// -O 1 and up, after an integer global's constant is carried in (opt
/// gconst_prop): a float stored that is x * (that constant 0 converted),
/// negated or not, x free of side effects: +0.0, x not read (NOFZLATE;
/// probe l78h p1-p4; fuzz seed 1681 f1 at -O 1, `guc = 0.00033;
/// gf[2] = -((float)gdd * (float)guc);` stores +0.0). A zero written as
/// 0.0f keeps a worked-out x (`-((float)gdx * 0.0f)` converts gdx: nb),
/// the fold before (fold_round_trips) is for that.
pub(crate) fn zero_late(body: &mut Stmt) {
    if std::env::var("NOFZLATE").is_ok() || crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 {
        return;
    }
    fn izero(e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Cast(x, _) if matches!(x.kind, ExprKind::Const(0)) && x.ty.is_integer())
    }
    fn pure(e: &Expr) -> bool {
        e.ty.q & crate::ast::Q_VOLATILE == 0 && !{ let mut f = false; crate::ast::walk_expr(e, &mut |y| f |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) || y.ty.q & crate::ast::Q_VOLATILE != 0); f }
    }
    crate::opt::stmt_exprs_mut(body, &mut |e| {
        if let ExprKind::Assign(None, _, r) = &mut e.kind {
            if !(r.ty.is_float() && r.ty.size(&crate::codegen::Model::default()) == 4) {
                return;
            }
            let y = match &r.kind {
                ExprKind::Un(crate::ast::UnOp::Neg, y) => &**y,
                _ => &**r,
            };
            if let ExprKind::Bin(BinOp::Mul, a, b) = &y.kind {
                if (izero(a) && pure(b) || izero(b) && pure(a)) && y.ty.size(&crate::codegen::Model::default()) == 4 {
                    **r = Expr { kind: ExprKind::FConst(0.0), ty: r.ty.clone(), line: r.line };
                }
            }
        }
    });
}

/// -O 1 and up: a float or double global set to a constant, read later in
/// the same block: read as the constant, as an integer one is (the
/// integer pass, gconst_prop, takes no floats) (NOFGCP; probe l74m c1-c6;
/// fuzz seed 1129 f0: `gdd = 2.49; ... gd[0] * gdd` pushes the
/// constant's words). Learnt from the original's output on these probes.
pub(crate) fn gconst_float(s: &mut Stmt) {
    if std::env::var("NOFGCP").is_ok() || crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 {
        return;
    }
    gcf(s);
}

fn gcf(s: &mut Stmt) {
    fn is_fg(v: &VarRef) -> bool {
        let b = v.borrow();
        b.ty.is_float() && (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO) == 0
    }
    fn kval(e: &Expr) -> Option<f64> {
        match &e.kind {
            ExprKind::FConst(v) => Some(*v),
            ExprKind::Const(k) => Some(*k as f64),
            ExprKind::Un(UnOp::Neg, a) if e.ty.is_float() => kval(a).map(|v| -v),
            ExprKind::Cast(x, _) if e.ty.is_float() => {
                let v = if x.ty.is_float() { kval(x)? } else if let ExprKind::Const(k) = x.kind { if x.ty.is_signed() { k as f64 } else { return None } } else { return None };
                Some(if e.ty.size(&Model::default()) == 4 { v as f32 as f64 } else { v })
            }
            _ => None,
        }
    }
    fn root(e: &Expr) -> Option<&VarRef> {
        match &strip_casts(e).kind {
            ExprKind::Var(v) => Some(v),
            ExprKind::Member(x, ..) => root(x),
            _ => None,
        }
    }
    fn replace(e: &mut Expr, known: &[(VarRef, f64)]) {
        crate::opt::walk_mut(e, &mut |x| match &mut x.kind {
            ExprKind::Assign(_, l, r) => {
                if !matches!(strip_casts(l).kind, ExprKind::Var(_)) {
                    replace(l, known);
                }
                replace(r, known);
                true
            }
            ExprKind::IncDec(..) | ExprKind::Addr(_) => true,
            ExprKind::Var(v) => {
                if let Some((_, k)) = known.iter().find(|(g, _)| Rc::ptr_eq(g, v)) {
                    let k = if x.ty.size(&Model::default()) == 4 { *k as f32 as f64 } else { *k };
                    x.kind = ExprKind::FConst(k);
                }
                true
            }
            _ => false,
        });
    }
    // (a conversion of the constant put in: folded (probe l74m c9:
    // `(int)gdd` is `MOVN A, #2`))
    // (and arithmetic on it: `gdd * 2.0` is 5.0 (l74m c10))
    fn refold(e: &mut Expr) {
        fn k(x: &Expr) -> bool {
            matches!(x.kind, ExprKind::FConst(_) | ExprKind::Const(_))
        }
        match &mut e.kind {
            ExprKind::Cast(y, _) | ExprKind::Un(_, y) => refold(y),
            ExprKind::Bin(_, a, b) => {
                refold(a);
                refold(b);
            }
            ExprKind::Assign(_, l, r) => {
                refold(l);
                refold(r);
            }
            ExprKind::Call(f, args) => {
                refold(f);
                args.iter_mut().for_each(refold);
            }
            ExprKind::Cond(c, a, b) => {
                refold(c);
                refold(a);
                refold(b);
            }
            ExprKind::Deref(y) | ExprKind::Member(y, ..) => refold(y),
            _ => {}
        }
        let all_k = match &e.kind {
            ExprKind::Cast(y, _) => matches!(y.kind, ExprKind::FConst(_)),
            ExprKind::Un(UnOp::Neg, y) => matches!(y.kind, ExprKind::FConst(_)),
            // (not a comparison: `gdd > 1.0` still FCMPL (l74m c11))
            ExprKind::Bin(op, a, b) => !matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne | BinOp::LAnd | BinOp::LOr) && k(a) && k(b) && (a.ty.is_float() || b.ty.is_float()),
            _ => false,
        };
        if all_k {
            if let Some(n) = fold_float(e) {
                *e = n;
            }
        }
    }
    let has_call = |e: &Expr| {
        let mut c = false;
        crate::ast::walk_expr(e, &mut |y| c |= matches!(y.kind, ExprKind::Call(..)) || matches!(&y.kind, ExprKind::Builtin(n, _) if n.contains("asm")));
        c
    };
    match s {
        Stmt::Block(v, ..) => {
            let mut known: Vec<(VarRef, f64)> = vec![];
            for x in v.iter_mut() {
                match x {
                    Stmt::Expr(e) | Stmt::Return(Some(e), _) => {
                        let call = has_call(e);
                        if !known.is_empty() && !call {
                            replace(e, &known);
                            refold(e);
                        }
                        if call {
                            known.clear();
                        }
                        let mut all = false;
                        let mut gone: Vec<VarRef> = vec![];
                        crate::ast::walk_expr(e, &mut |y| match &y.kind {
                            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => match root(l) {
                                Some(r) => gone.push(r.clone()),
                                None => all = true,
                            },
                            _ => {}
                        });
                        if all {
                            known.clear();
                        }
                        known.retain(|(g, _)| !gone.iter().any(|x| Rc::ptr_eq(x, g)));
                        if let ExprKind::Assign(None, l, r) = &e.kind {
                            if let (ExprKind::Var(g), Some(k)) = (&l.kind, kval(r)) {
                                if is_fg(g) {
                                    known.push((g.clone(), k));
                                }
                            }
                        }
                    }
                    Stmt::Empty(_) => {}
                    Stmt::Decl(..) => {
                        let mut call = false;
                        crate::opt::each_expr(x, &mut |e| call |= has_call(e));
                        if call {
                            known.clear();
                        }
                    }
                    other => {
                        // (an if with no call, no store through a pointer
                        // and no label: its test read as the constant, and
                        // what it leaves unwritten still known after it
                        // (probe l74m c8))
                        let mut keep: Option<Vec<VarRef>> = None;
                        if let Stmt::If(c, ..) = other {
                            let mut bad = has_call(c);
                            let mut gone: Vec<VarRef> = vec![];
                            crate::opt::each_expr(other, &mut |e| {
                                bad |= has_call(e);
                                crate::ast::walk_expr(e, &mut |y| match &y.kind {
                                    ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => match root(l) {
                                        Some(r) => gone.push(r.clone()),
                                        None => bad = true,
                                    },
                                    _ => {}
                                });
                            });
                            fn labels(s: &Stmt) -> bool {
                                match s {
                                    Stmt::Label(..) | Stmt::Goto(..) | Stmt::Case(..) | Stmt::Default(..) => true,
                                    Stmt::Block(v, ..) => v.iter().any(labels),
                                    Stmt::If(_, a, b, _) => labels(a) || b.as_deref().map_or(false, labels),
                                    Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) => true,
                                    _ => false,
                                }
                            }
                            if !bad && !labels(other) {
                                if let Stmt::If(c, ..) = other {
                                    if !known.is_empty() {
                                        replace(c, &known);
                                        refold(c);
                                    }
                                }
                                keep = Some(gone);
                            }
                        }
                        match keep {
                            Some(gone) => known.retain(|(g, _)| !gone.iter().any(|x| Rc::ptr_eq(x, g))),
                            None => known.clear(),
                        }
                        gcf(other);
                    }
                }
            }
        }
        Stmt::If(_, a, b, _) => {
            gcf(a);
            if let Some(b) = b {
                gcf(b);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => gcf(b),
        _ => {}
    }
}

thread_local! {
    /// A compound's double element whose scaled index is held: the
    /// element, the index register and the array's symbol (NODIXPIN).
    static IXPIN: RefCell<Option<(Expr, u8, String)>> = const { RefCell::new(None) };
    static IXPIN_SAVE: std::cell::Cell<(usize, bool)> = const { std::cell::Cell::new((0, false)) };
}

impl<'a> Gen<'a> {
    /// `a[i] op= r`, a a double array named by a symbol, i worked out: the
    /// scaled index made once into RW0 (RW1 when r is copied first by
    /// MOVSI, which takes RW0), the element's address formed from it for
    /// the read and again, into RW0, for the store, as the original does
    /// at every level (NODIXPIN; probe l76x x1-x4, x6; fuzz seed 1237 f1).
    fn ix_pin(&mut self, l: &Expr, r: &Expr) -> bool {
        // (not with register variables: the index's register renamed past
        // RW3, where the original makes the address through A)
        if std::env::var("NODIXPIN").is_ok() || fard() || !dbl(&l.ty) || !self.reg_vars.is_empty() || PIN.with(|p| p.borrow().is_some()) || IXPIN.with(|p| p.borrow().is_some()) {
            return false;
        }
        let sl = strip_casts(l);
        let ExprKind::Deref(p) = &sl.kind else { return false };
        let ExprKind::Bin(BinOp::Add, base, m) = &p.kind else { return false };
        let ExprKind::Bin(BinOp::Mul, i, k) = &m.kind else { return false };
        if const_of(i).is_some() || const_of(k) != Some(8) || p.ty.q & Q_FAR != 0 || base.ty.q & Q_FAR != 0 {
            return false;
        }
        let Some(sym) = self.sym_address(base) else { return false };
        let x: usize = if snap(sl) && heavy(r) { 1 } else { 0 };
        self.ev(m);
        self.use_reg(x);
        self.emit("MOVW", &format!("RW{}, A", x));
        IXPIN.with(|p| *p.borrow_mut() = Some((sl.clone(), x as u8, sym)));
        IXPIN_SAVE.with(|c| c.set((self.rt, RW1_KEPT.with(|k| k.get()))));
        if x == 0 {
            self.rt = self.rt.max(1);
        } else {
            RW1_KEPT.with(|k| k.set(true));
        }
        true
    }

    /// The element of a compound whose index is held (ix_pin): its address
    /// formed from the index register, into the next register (RW0 at -O 0
    /// when RW1 holds the index).
    pub(super) fn ix_pinned(&mut self, e: &Expr) -> Option<Mem> {
        let (pe, x, sym) = IXPIN.with(|p| p.borrow().clone())?;
        if !crate::codegen::same_lvalue(strip_dcasts(e), &pe) {
            return None;
        }
        let x = x as usize;
        let y = if self.level() == 0 && x != 0 && self.rt == 0 { 0 } else if self.rt <= x + 1 { next_reg(x) } else { self.rt };
        self.use_reg(y);
        self.emit("MOVEA", &format!("RW{}, @RW{}+{}", y, x, sym));
        Some(Mem::Reg(y as u8, 0))
    }

    /// The held index given up: its register and the array's symbol.
    /// (See also ix_held.)
    fn ix_unpin(&mut self) -> Option<(u8, String)> {
        let v = IXPIN.with(|p| p.borrow_mut().take())?;
        let (rt, k) = IXPIN_SAVE.with(|c| c.get());
        self.rt = rt;
        RW1_KEPT.with(|c| c.set(k));
        Some((v.1, v.2))
    }
}

/// `e` the element whose index is held (ix_pin): the index register and
/// the array's symbol.
pub(super) fn ix_held(e: &Expr) -> Option<(u8, String)> {
    let (pe, x, sym) = IXPIN.with(|p| p.borrow().clone())?;
    crate::codegen::same_lvalue(strip_dcasts(e), &pe).then_some((x, sym))
}

impl<'a> Gen<'a> {
    /// `a[i] op= r` on an element of a float array named by a symbol, the
    /// index worked out: as the original at every level, the scaled index
    /// made first into RW0, the element's address formed from it into RW1
    /// for the read (before a plain right, after one calling a helper,
    /// which is held in RL2 across it) and into RW0 again for the store
    /// (NOFIXPIN; probe l76y).
    pub(super) fn f_ix_compound(&mut self, bop: BinOp, l: &Expr, r: &Expr, want: bool) -> bool {
        if std::env::var("NOFIXPIN").is_ok() || fard() || self.rt != 0 || !self.reg_vars.is_empty() || PIN.with(|p| p.borrow().is_some()) || IXPIN.with(|p| p.borrow().is_some()) {
            return false;
        }
        // (a member of a row too, at -O 1 and up: its offset added to the
        // index (l76z z6))
        let mut sl = strip_casts(l);
        let mut off = 0i64;
        while let ExprKind::Member(b, _, o, None) = &sl.kind {
            off += *o as i64;
            sl = b;
        }
        let mem = !std::ptr::eq(sl, strip_casts(l));
        if mem && std::env::var("NOFIXMEM").is_ok() {
            return false;
        }
        // (-O 0, a member: the array's address in RW0, the index in RW1,
        // their sum made for each address, into RW7 for the read, RW0 for
        // the store (l76z q1-q4))
        let o0m = mem && self.level() == 0;
        let ExprKind::Deref(p) = &sl.kind else { return false };
        let ExprKind::Bin(BinOp::Add, base, m) = &p.kind else { return false };
        let ExprKind::Bin(BinOp::Mul, i, k) = &m.kind else { return false };
        let want_k = if std::ptr::eq(sl, strip_casts(l)) { 4 } else { sl.ty.size(&self.m) as i64 };
        if const_of(i).is_some() || const_of(k) != Some(want_k) || p.ty.q & Q_FAR != 0 || base.ty.q & Q_FAR != 0 || l.ty.q & Q_VOLATILE != 0 {
            return false;
        }
        let Some(sym) = self.sym_address(base) else { return false };
        let heavy = calls_helper(r);
        if o0m {
            self.use_reg(0);
            self.emit("MOVW", &format!("RW0, #{}", sym));
            self.rt = 1;
            self.ev(m);
            self.use_reg(1);
            self.emit("MOVW", "RW1, A");
        } else if off != 0 {
            let line = m.line;
            let ix = Expr { kind: ExprKind::Bin(BinOp::Add, m.clone(), Box::new(Expr { kind: ExprKind::Const(off), ty: m.ty.clone(), line })), ty: m.ty.clone(), line };
            self.ev(&ix);
        } else {
            self.ev(m);
        }
        if !o0m {
            self.use_reg(0);
            self.emit("MOVW", "RW0, A");
        }
        let movea = |g: &mut Self| {
            if o0m {
                g.use_reg(7);
                g.emit("MOVW", "A, RW0");
                g.emit("ADDW", "A, RW1");
                g.emit("MOVW", "RW7, A");
            } else {
                g.use_reg(1);
                g.emit("MOVEA", &format!("RW1, @RW0+{}", sym));
            }
        };
        let rd = if o0m { Mem::Reg(7, off as i32) } else { Mem::Reg(1, 0) };
        let st = if o0m { Mem::Reg(0, off as i32) } else { Mem::Reg(0, 0) };
        if heavy {
            self.rt = if o0m { 4 } else { 1 };
            self.ev(r);
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            movea(self);
            self.emit("MOVL", "A, RL2");
        } else {
            movea(self);
            self.rt = 4;
            self.ev(r);
        }
        self.rt = 4;
        if bop == BinOp::Sub {
            self.float_negate();
        }
        self.use_reg(4);
        self.use_reg(5);
        self.emit("MOVL", "RL2, A");
        self.emit("MOVL", &format!("A, {}", rd.fmt()));
        let h = match bop {
            BinOp::Add => "FADD",
            BinOp::Sub => "FSUB",
            BinOp::Mul => "FMUL",
            _ => "FDIV",
        };
        self.helper(h);
        let c = self.call_op();
        self.emit(c, if h == "FSUB" { "FADD" } else { h });
        self.emit("MOVL", "RL2, A");
        self.rt = 0;
        if o0m {
            self.emit("MOVW", "A, RW0");
            self.emit("ADDW", "A, RW1");
            self.emit("MOVW", "RW0, A");
        } else {
            self.emit("MOVEA", &format!("RW0, @RW0+{}", sym));
        }
        self.emit("MOVL", "A, RL2");
        self.emit("MOVL", &format!("{}, A", st.fmt()));
        if want {
            self.emit("MOVL", "A, RL2");
        }
        self.rt = 0;
        true
    }
}

/// A new run of the file: the marks of the run before dropped (NOGENCLR).
pub(crate) fn run_reset() {
    DEAD_DECL.with(|m| m.borrow_mut().clear());
    VANISHED.with(|m| m.borrow_mut().clear());
}
