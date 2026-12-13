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
pub(super) fn reads_rl2(h: &str) -> bool {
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
    if calls_helper(e) {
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

/// The bits of a constant double.  (Both -0.0 and a denormal become +0:
/// the original's constants never hold either.)
pub(super) fn dconst_bits(e: &Expr) -> Option<u64> {
    let v = dconst_value(e)?;
    let b = v.to_bits();
    if v == 0.0 || (b >> 52) & 0x7ff == 0 {
        return Some(0);
    }
    Some(b)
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

fn is_lvalue(e: &Expr) -> bool {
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
        let i = d.busy.iter().position(|b| !b).unwrap_or(d.busy.len());
        if i == d.busy.len() {
            d.busy.push(false);
        }
        d.busy[i] = true;
        if d.plan {
            d.max = d.max.max(i + 1);
        }
        i
    })
}

fn free_slot(i: usize) {
    DT.with(|d| d.borrow_mut().busy[i] = false);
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
    DT.with(|d| *d.borrow_mut() = DtState { plan: true, ..Default::default() });
    let mut p = Planner;
    p.stmt(body);
    let n = DT.with(|d| d.borrow().max);
    let slots: Vec<VarRef> = (0..n).map(|k| new_dtemp(0, k)).collect();
    DT.with(|d| *d.borrow_mut() = DtState { slots: slots.clone(), busy: vec![false; n], plan: false, max: 0 });
    slots
}

// ---------------------------------------------------------------- planning
//
// Mirrors the code generation below: which values go to temporaries.

struct Planner;

impl Planner {
    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Expr(e) => self.effect(e),
            Stmt::Block(v, ..) => v.iter().for_each(|x| self.stmt(x)),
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
                if let Some(st) = st {
                    self.effect(st);
                }
            }
            Stmt::Switch(c, b, _) => {
                self.scan(c);
                self.stmt(b);
            }
            Stmt::Return(Some(e), _) => {
                if dbl(&e.ty) {
                    if dconst_bits(e).is_none() && !is_lvalue(e) {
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
        match &e.kind {
            ExprKind::Assign(op, l, r) if dbl(&l.ty) => self.assign(*op, l, r),
            ExprKind::IncDec(_, _, x) if dbl(&x.ty) => {}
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
        if let Some(op) = op {
            let b = Expr { kind: ExprKind::Bin(op, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.clone(), line: r.line };
            self.push(&b);
            return;
        }
        let r = strip_dcasts(r);
        if dconst_bits(r).is_some() || is_lvalue(r) {
            return;
        }
        match &r.kind {
            ExprKind::Un(UnOp::Neg, a) => {
                if !is_lvalue(a) {
                    self.push(a);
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
            ExprKind::IncDec(_, false, _) => {
                let t = alloc_slot();
                free_slot(t);
            }
            _ => self.push(r),
        }
    }

    /// Double roots inside a non-double expression.
    fn scan(&mut self, e: &Expr) {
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
        let ta = heavy(a).then(|| {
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
        let e = strip_dcasts(e);
        if dconst_bits(e).is_some() {
            return;
        }
        match &e.kind {
            ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_) => {}
            ExprKind::Un(UnOp::Neg | UnOp::Plus, a) => self.push(a),
            ExprKind::Cast(x, _) => self.scan(x),
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div), a, b) => {
                let comm = matches!(op, BinOp::Add | BinOp::Mul);
                if !heavy(b) {
                    self.push(a);
                    self.push(b);
                } else if comm {
                    let ta = heavy(a).then(|| {
                        self.push(a);
                        alloc_slot()
                    });
                    self.push(b);
                    if let Some(t) = ta {
                        free_slot(t);
                    }
                } else {
                    let ta = heavy(a).then(|| {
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
            }
            ExprKind::Call(..) => self.call(e),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.push(b);
            }
            _ => self.scan_children(e),
        }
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
        let saved = pre_count(&args);
        let mut held = vec![];
        for a in &args[..saved] {
            if const_of(a).is_some() || dconst_bits(a).is_some() {
            } else if dbl(&a.ty) {
                if !is_lvalue(a) {
                    self.push(a);
                }
                held.push(alloc_slot());
            } else {
                self.scan(a);
            }
        }
        for a in args[saved..].iter().rev() {
            if dbl(&a.ty) {
                self.push(a);
            } else {
                self.scan(a);
            }
        }
        for t in held {
            free_slot(t);
        }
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
}

impl<'a> Gen<'a> {
    fn d_slot_off(&self, i: usize) -> i32 {
        DT.with(|d| d.borrow().slots.get(i).map(|v| v.borrow().offset))
            .unwrap_or(0)
    }

    fn d_alloc(&mut self) -> usize {
        let i = alloc_slot();
        if DT.with(|d| i >= d.borrow().slots.len()) {
            self.emit("???", "double temporary not planned");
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

    /// A double lvalue as a memory operand (a pointer loaded into a
    /// register if need be).
    fn d_mem(&mut self, e: &Expr) -> Mem {
        let e = strip_dcasts(e);
        if let Some(m) = self.mem_operand(e) {
            return m;
        }
        if let Some(m) = self.reg_address(e) {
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
        self.d_push_n(e, false)
    }

    fn d_push_n(&mut self, e: &Expr, neg: bool) {
        let e = strip_dcasts(e);
        if let Some(b) = dconst_bits(e) {
            let b = if neg && b != 0 { b ^ (1 << 63) } else { b };
            self.d_push_const(b);
            return;
        }
        match &e.kind {
            ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_) => {
                let m = self.d_mem(e);
                self.d_push_mem(&m, neg);
                return;
            }
            ExprKind::Un(UnOp::Neg, a) if is_lvalue(a) => {
                let m = self.d_mem(a);
                self.d_push_mem(&m, !neg);
                return;
            }
            ExprKind::Un(UnOp::Plus, a) => {
                self.d_push_n(a, neg);
                return;
            }
            _ => {}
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
            _ => self.emit("???", "double value"),
        }
    }

    /// `e` computed and kept in a temporary.
    fn d_spill(&mut self, e: &Expr) -> usize {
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
    fn d_bin(&mut self, op: BinOp, a: &Expr, b: &Expr) {
        let neg = op == BinOp::Sub;
        let comm = matches!(op, BinOp::Add | BinOp::Mul);
        // (-O 1: a right operand just stored, still on the stack, first)
        let kept = |g: &mut Self, x: &Expr| g.mem_operand(strip_dcasts(x)).map_or(false, |m| g.just_popped(&m).is_some());
        if comm && !heavy(a) && !heavy(b) && kept(self, b) && !kept(self, a) {
            self.d_push(b);
            self.d_push(a);
        } else if !heavy(b) {
            self.d_push(a);
            self.d_push_n(b, neg);
        } else if comm {
            let ta = heavy(a).then(|| self.d_spill(a));
            self.d_push(b);
            match ta {
                Some(t) => self.d_push_temp(t, false),
                None => self.d_push(a),
            }
        } else {
            let ta = heavy(a).then(|| self.d_spill(a));
            let tb = self.d_spill(b);
            match ta {
                Some(t) => self.d_push_temp(t, false),
                None => self.d_push(a),
            }
            self.d_push_temp(tb, neg);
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
            let ta = heavy(a).then(|| self.d_spill(a));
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
        // (optimized: the addresses in RW1 and RW4, RW0 kept over the copy)
        let o1 = self.level() >= 1;
        let (rd, rs) = if o1 { (1, 4) } else { (0, 1) };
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
            Mem::Frame(_) | Mem::Reg(..) => self.emit("MOVEA", &format!("RW{}, {}", r, m.fmt())),
            _ => self.emit("???", "double address"),
        }
    }

    /// A double copied from memory to memory (a block of eight bytes).
    fn d_copy(&mut self, l: &Expr, r: &Expr) {
        DCOPY.with(|c| c.set(true));
        let (l, r) = (strip_dcasts(l).clone(), strip_dcasts(r).clone());
        self.struct_copy(&l, &r);
        DCOPY.with(|c| c.set(false));
    }

    /// `l = r` (or `l op= r`) on doubles.
    pub(super) fn d_assign(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr, want: bool) {
        if want {
            self.emit("???", "double assignment's value");
        }
        if let Some(op) = op {
            let b = Expr { kind: ExprKind::Bin(op, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.unqual(), line: r.line };
            self.d_push(&b);
            let m = self.d_mem(l);
            self.d_pop_mem(&m);
            return;
        }
        let r = strip_dcasts(r);
        if let Some(bits) = dconst_bits(r) {
            let m = self.d_mem(l);
            self.d_store_const(&m, bits);
            return;
        }
        if is_lvalue(r) {
            self.d_copy(l, r);
            return;
        }
        match &r.kind {
            ExprKind::Un(UnOp::Neg, a) => {
                if is_lvalue(a) {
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
                // (a third label number taken, not used)
                self.new_label();
                self.cond(c, false, &else_l);
                self.d_assign(None, l, a, false);
                self.br("BRA", &end);
                self.label(&else_l);
                self.d_assign(None, l, b, false);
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
                let m = self.d_tmem(t);
                self.d_push_mem(&m, false);
                self.d_push_const(if *inc { 1f64 } else { -1f64 }.to_bits());
                self.call_helper("FADDL");
                let xm = self.d_mem(x);
                self.d_pop_mem(&xm);
                let v = DT.with(|d| d.borrow().slots.get(t).cloned());
                if let Some(v) = v {
                    let tv = Expr { kind: ExprKind::Var(v), ty: l.ty.clone(), line: l.line };
                    self.d_copy(l, &tv);
                }
                free_slot(t);
            }
            _ => {
                self.d_push(r);
                let m = self.d_mem(l);
                self.d_pop_mem(&m);
            }
        }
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
            ExprKind::IncDec(inc, _, x) if dbl(&x.ty) => {
                let one = Expr { kind: ExprKind::FConst(1.0), ty: x.ty.unqual(), line: x.line };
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
        let saved = pre_count(&args);
        let rt0 = self.rt;
        let mut held = vec![];
        for a in &args[..saved] {
            let sz = a.ty.size(&self.m);
            if const_of(a).is_some() || dconst_bits(a).is_some() {
                // (a constant: pushed in its turn)
                held.push(Held::Arg(a.clone()));
            } else if dbl(&a.ty) {
                if is_lvalue(a) {
                    let t = self.d_alloc();
                    self.d_copy_temp_from(t, a);
                    held.push(Held::Temp(t));
                } else {
                    held.push(Held::Temp(self.d_spill(a)));
                }
            } else if sz == 4 {
                self.ev(a);
                let r = self.rt;
                self.use_reg(r);
                self.use_reg(r + 1);
                self.emit("MOVL", &format!("RL{}, A", r / 2));
                held.push(Held::RegL(r));
                self.bump(2);
            } else {
                self.ev(a);
                let r = self.to_reg();
                held.push(Held::Reg(r));
                self.bump(1);
            }
        }
        let bytes: u32 = args.iter().map(|a| (a.ty.size(&self.m) + 1) & !1).map(|s| s.max(2)).sum();
        let ret_d = dbl(&e.ty);
        if ret_d && bytes < 8 {
            self.emit("ADDSP", &format!("#-{}", 8 - bytes));
        }
        for a in args[saved..].iter().rev() {
            self.d_push_arg(a);
        }
        for h in held.into_iter().rev() {
            match h {
                Held::Arg(a) => self.d_push_arg(&a),
                Held::Temp(t) => self.d_push_temp(t, false),
                Held::RegL(r) => {
                    self.emit("MOVL", &format!("A, RL{}", r / 2));
                    self.emit("PUSHW", "AH");
                    self.emit("PUSHW", "A");
                }
                Held::Reg(r) => {
                    self.emit("MOVW", &format!("A, RW{}", r));
                    self.emit("PUSHW", "A");
                }
            }
        }
        self.rt = rt0;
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
        if let Some(bits) = dconst_bits(e) {
            self.emit("MOVW", "A, SP");
            self.emit("MOVW", "A, @A");
            self.use_reg(0);
            self.emit("MOVW", "RW0, A");
            self.d_store_const(&Mem::Reg(0, 0), bits);
            return;
        }
        if is_lvalue(e) {
            if let Some(m) = self.mem_operand(e) {
                self.emit("MOVW", "A, SP");
                self.emit("MOVW", "A, @A");
                self.emit("MOVW", "RW4, A");
                self.emit("MOVL", &format!("A, {}", Self::hi(&m)));
                self.emit("MOVL", "@RW4+4, A");
                self.emit("MOVL", &format!("A, {}", m.fmt()));
                self.emit("MOVL", "@RW4, A");
                return;
            }
        }
        self.d_push(e);
        self.emit("MOVW", "A, SP");
        self.emit("MOVN", "A, #8");
        self.emit("ADDW", "A");
        self.emit("MOVW", "A, @A");
        self.emit("MOVW", "RW4, A");
        self.d_pop_mem(&Mem::Reg(4, 0));
    }

    /// A double converted to a float or an integer (in A).  True if done.
    pub(super) fn d_from(&mut self, e: &Expr) -> bool {
        let ExprKind::Cast(x, _) = &e.kind else { return false };
        if !dbl(&x.ty) || dbl(&e.ty) {
            return false;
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
        true
    }
}

impl<'a> Gen<'a> {
    /// The code taking `e`'s address into A, taken out of the output, and
    /// its count of instructions.
    pub(super) fn addr_lines(&mut self, e: &Expr) -> (Vec<Line>, usize) {
        let n = self.out.len();
        self.address_of(e);
        let v: Vec<Line> = self.out.split_off(n);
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
    Some(Expr { kind: ExprKind::Bin(op2, b.clone(), a.clone()), ty: e.ty.clone(), line: e.line })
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
    let mk = |v: f64| Some(Expr { kind: ExprKind::FConst(dnorm(v)), ty: e.ty.clone(), line: e.line });
    match &e.kind {
        ExprKind::Cast(x, _) if e.ty.is_float() => {
            if !matches!(x.kind, ExprKind::FConst(_)) && !x.ty.is_float() && !x.ty.is_integer() {
                return None;
            }
            fval(x).and_then(|v| mk(round(v, &e.ty)))
        }
        ExprKind::Cast(x, _) if e.ty.is_integer() && matches!(x.kind, ExprKind::FConst(_)) => {
            let v = fval(x)?;
            let k = if e.ty.is_signed() || e.ty.size(&Model::default()) < 4 { v as i64 } else { v as u64 as i64 };
            Some(Expr { kind: ExprKind::Const(crate::parse::wrap(k, &e.ty)), ty: e.ty.clone(), line: e.line })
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
        if so_l || so_r {
            return false;
        }
        let n = self.out.len();
        let rt0 = self.rt;
        let ll = self.addr_lines(l);
        let rl = self.addr_lines(r);
        if ll.1 <= 1 && rl.1 <= 1 {
            self.out.truncate(n);
            self.rt = rt0;
            return false;
        }
        let mut regs = [1usize, 4].into_iter();
        let mut kl = None;
        let mut kr = None;
        if ll.1 > 1 {
            self.out.extend(ll.0.clone());
            let k = regs.next().unwrap();
            self.use_reg(k);
            self.emit("MOVW", &format!("RW{}, A", k));
            kl = Some(k);
        }
        if rl.1 > 1 {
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
                let ok = dconst_bits(r).is_some() || matches!(&strip_dcasts(r).kind, ExprKind::Var(v) if std::rc::Rc::as_ptr(v) != k && dbl(&v.borrow().ty) && v.borrow().ty.q & crate::ast::Q_VOLATILE == 0);
                Some(ok.then(|| (**r).clone()))
            }
            _ => None,
        },
        Stmt::Decl(v, _) if std::rc::Rc::as_ptr(v) == k => match &v.borrow().init {
            Some(crate::ast::Init::Expr(r)) => {
                let ok = dconst_bits(r).is_some() || matches!(&strip_dcasts(r).kind, ExprKind::Var(w) if std::rc::Rc::as_ptr(w) != k && dbl(&w.borrow().ty) && w.borrow().ty.q & crate::ast::Q_VOLATILE == 0);
                Some(ok.then(|| r.clone()))
            }
            _ => Some(None).filter(|_| false),
        },
        _ => None,
    }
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
pub(crate) fn dcopy_prop(body: &mut Stmt, locals: &[VarRef]) -> Vec<VK> {
    let mut gone = vec![];
    if std::env::var("NODCOPY").is_ok() {
        return gone;
    }
    for l in locals {
        let ok = { let b = l.borrow(); dbl(&b.ty) && !b.addr_taken && b.ty.q & crate::ast::Q_VOLATILE == 0 && b.storage != crate::ast::Storage::Static && !b.name.starts_with('.') };
        if !ok {
            continue;
        }
        let k = std::rc::Rc::as_ptr(l);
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
            continue;
        }
        visit_lists_mut(body, &mut |v| {
            let Some(p) = plan_list(v, k) else { return };
            for (i, j, src) in p.iter().rev() {
                for s in &mut v[i + 1..*j] {
                    crate::opt::stmt_exprs_mut(s, &mut |e| crate::opt::walk_mut(e, &mut |x| {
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
                    }));
                }
                // (the store's line stays)
                let mark = crate::parse::EMPTY_MARK;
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
