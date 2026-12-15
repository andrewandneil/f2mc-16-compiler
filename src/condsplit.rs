//! -O 4 and -K: `*q = c ? x : y;` made `if (c) *q = x; else *q = y;`
//! (NOCONDSPLIT). Learnt from the original's output (gold u33 a.c, b.c):
//! at -O 4 it leaves a pointer parameter used once in its frame slot and
//! stores after the join with `MOVW A, p; MOVW @AL, AH`, the test and
//! both arms marked with the statement's line and the store with the next
//! one, exactly as for the if-else; `p[1] = ..` loads the address in each
//! arm. At -O 3 it puts p in a register first.
//! Only a word integer (a byte keeps the conditional, its value in RW4),
//! the address made from a local's or parameter's pointer, nothing with a
//! side effect or volatile.

use crate::ast::*;

/// Put before and after the if made: its three labels numbered as the
/// conditional's, its unused one last, not first (codegen's Empty arm;
/// NOCONDSPLITL; gold u33 a.c a1, a2).
pub const SPLIT_MARK: u32 = u32::MAX - 150;
pub const SPLIT_END: u32 = u32::MAX - 151;

fn quiet(e: &Expr) -> bool {
    let mut ok = e.ty.q & Q_VOLATILE == 0;
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Comma(..) | ExprKind::Cond(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) => ok = false,
        ExprKind::Var(v) if v.borrow().ty.q & Q_VOLATILE != 0 => ok = false,
        _ => ok &= x.ty.q & Q_VOLATILE == 0,
    });
    ok
}

fn strip(e: &Expr) -> &Expr {
    let mut e = e;
    while let ExprKind::Cast(x, _) = &e.kind {
        e = x;
    }
    e
}

/// The address a local's or parameter's pointer: `*p`, `*(p + k)`.
fn local_target(l: &Expr) -> bool {
    // (a member through the pointer too, not a bitfield (NOCONDSPLITM; gold
    // u35 t.c t1, t4))
    let l = match &strip(l).kind {
        ExprKind::Member(y, _, _, None) if std::env::var("NOCONDSPLITM").is_err() && matches!(y.kind, ExprKind::Deref(_)) => &**y,
        _ => l,
    };
    let ExprKind::Deref(a) = &strip(l).kind else { return false };
    let mut a = strip(a);
    if let ExprKind::Bin(BinOp::Add | BinOp::Sub, x, k) = &a.kind {
        if !matches!(strip(k).kind, ExprKind::Const(_)) {
            return false;
        }
        a = strip(x);
    }
    // (or a global pointer, not volatile (NOCONDSPLITG; gold u35 t.c t1-t6))
    // (near data, a near pointer only (NOCSNEAR; bug case member-cond-shift-crash,
    // compact: kept a conditional))
    matches!(&a.kind, ExprKind::Var(v) if { let b = v.borrow(); !b.name.starts_with('.') && (std::env::var("NOCSNEAR").is_ok() || !crate::codegen::FAR_DATA.load(std::sync::atomic::Ordering::Relaxed) && !b.ty.is_far_ptr(&Default::default())) && (!b.global && !b.addr_taken && matches!(b.storage, Storage::Auto | Storage::Register | Storage::None)
        || b.global && b.ty.is_ptr() && !b.ty.is_array() && b.ty.q & Q_VOLATILE == 0 && std::env::var("NOCONDSPLITG").is_err()) })
}

fn split(s: &mut Stmt) {
    match s {
        Stmt::Block(v, ..) => v.iter_mut().for_each(split),
        Stmt::If(_, a, b, _) => {
            split(a);
            if let Some(b) = b {
                split(b);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => split(b),
        Stmt::Expr(e) => {
            let ExprKind::Assign(None, l, r) = &e.kind else { return };
            let ExprKind::Cond(c, x, y) = &strip(r).kind else { return };
            let ty = &l.ty;
            // (a byte: not; its value put in a temporary first, RW4, the
            // conditional kept (gold l78s s7))
            // (a float too (NOCONDSPLITF; gold probe f04_condst a5))
            let fl = ty.is_float() && ty.size(&Default::default()) == 4 && std::env::var("NOCONDSPLITF").is_err();
            // (the conditional as wide as the store (NOCSNEAR))
            let cw = std::env::var("NOCSNEAR").is_ok() || strip(r).ty.size(&Default::default()) == ty.size(&Default::default());
            if !(ty.is_integer() && ty.size(&Default::default()) == 2 || fl) || !cw || !local_target(l) || ![&**l, &**c, &**x, &**y].iter().all(|z| quiet(z)) {
                return;
            }
            let line = e.line;
            let arm = |v: &Expr| {
                let mut v = v.clone();
                let m = Default::default();
                if v.ty.size(&m) != ty.size(&m) || v.ty.is_signed() != ty.is_signed() || v.ty.is_integer() != ty.is_integer() || v.ty.is_float() != ty.is_float() {
                    v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: ty.clone(), line };
                }
                Stmt::Expr(Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(v)), ty: ty.clone(), line })
            };
            let st = Stmt::If((**c).clone(), Box::new(arm(x)), Some(Box::new(arm(y))), line);
            *s = if std::env::var("NOCONDSPLITL").is_err() { Stmt::Block(vec![Stmt::Empty(SPLIT_MARK), st, Stmt::Empty(SPLIT_END)], line, 0) } else { st };
        }
        _ => {}
    }
}

pub fn run(body: &mut Stmt) {
    if std::env::var("NOCONDSPLIT").is_err() {
        split(body);
    }
}
