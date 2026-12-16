//! An integer operation whose right operand converts floats to integers
//! (FTOI, DTOI, ...) and whose left is worked out with no helper: the
//! conversions first, each into the next register (RW0, RW1), then the
//! operation as usual, the conversions read from their registers
//! (NOFCONVHOIST).  Learnt from the original's output (FLOAT-NOTES.md,
//! "Conversions on the right worked out first"; fuzz seed 967 at -K SPEED,
//! which held the left in RW4/RW5 across the helpers: an internal error).
//!
//! A child module of `codegen`, as float.rs is.

use super::*;
use std::cell::RefCell;

thread_local! {
    /// Conversions are held in registers (one hoisting at a time).
    static ON: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

fn conv(x: &Expr) -> bool {
    matches!(&x.kind, ExprKind::Cast(y, _) if y.ty.is_float() && x.ty.is_integer())
}

/// `e` made only of integer operations, casts, conversions and plain
/// operands (no call, no assignment, no ?:): its conversions, in order.
fn shape<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) -> bool {
    if conv(e) {
        out.push(e);
        return true;
    }
    if e.ty.is_float() {
        return false;
    }
    match &e.kind {
        ExprKind::Bin(op, a, b) => matches!(op, BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Add | BinOp::Sub) && shape(a, out) && shape(b, out),
        ExprKind::Cast(x, _) => shape(x, out),
        ExprKind::Var(_) | ExprKind::Const(_) => true,
        ExprKind::Deref(_) | ExprKind::Member(..) => !has_call(e) && { let mut h = false; crate::ast::walk_expr(e, &mut |y| h |= crate::opt::fhelp_node(y)); !h },
        _ => false,
    }
}

/// `e` with each of the conversions `cs` replaced by a stand-in for the
/// register holding it (RW0 for the first, RW1 for the next).
fn subst(e: &Expr, cs: &[&Expr]) -> Expr {
    if let Some(i) = cs.iter().position(|c| std::ptr::eq(*c, e)) {
        let v = crate::opt::atemp(&e.ty);
        if let ExprKind::Var(r) = &v.kind {
            let mut r = r.borrow_mut();
            r.name = ".fh".into();
            r.offset = i as i32;
        }
        return Expr { line: e.line, ..v };
    }
    let kind = match &e.kind {
        ExprKind::Bin(op, a, b) => ExprKind::Bin(*op, Box::new(subst(a, cs)), Box::new(subst(b, cs))),
        ExprKind::Cast(x, i) => ExprKind::Cast(Box::new(subst(x, cs)), *i),
        k => k.clone(),
    };
    Expr { kind, ty: e.ty.clone(), line: e.line }
}

/// The register holding `e`, a conversion worked out first.
pub(super) fn held(e: &Expr) -> Option<u8> {
    if !ON.with(|o| o.get()) {
        return None;
    }
    let mut x = e;
    loop {
        match &x.kind {
            ExprKind::Var(v) if &*v.borrow().name == ".fh" => return Some(v.borrow().offset as u8),
            ExprKind::Cast(y, true) if y.ty.size(&Model::default()) == x.ty.size(&Model::default()) => x = y,
            _ => return None,
        }
    }
}

/// The operand reading a held conversion's register.
pub(super) fn held_mem(e: &Expr) -> Option<Mem> {
    held(e).map(|r| Mem::Sym(format!("RW{}", r), 0, Space::Near))
}

impl<'a> Gen<'a> {
    /// `a op b`, b's conversions first (NOFCONVHOIST).  True if done.  Not
    /// with register variables, which the registers taken here would clash
    /// with (there the left is kept in RW7 across the helpers: NOFHRW7).
    pub(super) fn conv_hoist(&mut self, op: BinOp, a: &Expr, b: &Expr, ty: &Ty, whole: &Expr) -> bool {
        if std::env::var("NOFCONVHOIST").is_ok() || self.rt != 0 || self.m.far_data || !self.reg_vars.is_empty() || ON.with(|o| o.get()) {
            return false;
        }
        let sz = ty.size(&self.m);
        if !(sz == 2 || sz == 4) || !ty.is_integer() || !matches!(op, BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Add | BinOp::Sub) || sz == 4 && op == BinOp::Sub {
            return false;
        }
        let fh = |x: &Expr| { let mut h = false; crate::ast::walk_expr(x, &mut |y| h |= crate::opt::fhelp_node(y)); h };
        if fh(a) || has_call(a) || has_call(b) || self.is_simple(a) || !fh(b) {
            return false;
        }
        let mut cs = Vec::new();
        if !shape(b, &mut cs) || cs.is_empty() || cs.len() > 2 {
            return false;
        }
        // (a word whose right is the conversion itself: the right first
        // gives the same code (NOFHRIGHT))
        if sz == 2 && cs.len() == 1 && std::ptr::eq(strip_casts(b), cs[0]) {
            return false;
        }
        for (i, c) in cs.iter().enumerate() {
            self.rt = i;
            self.ev(c);
            self.use_reg(i);
            self.emit("MOVW", &format!("RW{}, A", i));
        }
        // (then the operation as if b held no helper: the left first, kept
        // in the next register, RW1 past one, RW4 past two)
        let b2 = subst(b, &cs);
        let w2 = Expr { kind: ExprKind::Bin(op, Box::new(a.clone()), Box::new(b2.clone())), ty: whole.ty.clone(), line: whole.line };
        self.rt = if cs.len() == 2 { 4 } else { cs.len() };
        ON.with(|o| o.set(true));
        if sz == 4 {
            // (a long: the left kept in RL2, the right made, the operation
            // on RL2)
            self.ev(a);
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.rt = cs.len();
            self.ev(&b2);
            let ins = match op { BinOp::And => "ANDL", BinOp::Or => "ORL", BinOp::Xor => "XORL", _ => "ADDL" };
            self.emit(ins, "A, RL2");
        } else {
            self.binop_rest(op, a, &b2, ty, &w2);
        }
        ON.with(|o| o.set(false));
        self.rt = 0;
        true
    }
}
