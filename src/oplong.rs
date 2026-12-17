//! A byte or word op= a long: `x = (T)((long)x op y)`, x's address made
//! once. The operation is the long's: a division of the words, or the low
//! words' operation done with the long just loaded over the old value, gave
//! wrong values (NONARROWL; gold probes w5a, w5b, memgen m176).

use super::*;
use std::cell::RefCell;

thread_local! {
    /// What stands for x while its address is in a register.
    static HOLD: RefCell<Option<VarRef>> = const { RefCell::new(None) };
}

/// The long operation, x read as `x`.
fn long_op(bop: BinOp, x: &Expr, r: &Expr, m: &Model, level: u32) -> Expr {
    let cast = |e: Expr, t: &Ty| Expr { line: e.line, kind: ExprKind::Cast(Box::new(e), false), ty: t.clone() };
    let x = x.clone();
    let x = if x.ty.size(m) == 1 && level == 0 { cast(x, &Ty::int()) } else { x };
    let x = cast(x, &r.ty.unqual());
    Expr { line: r.line, kind: ExprKind::Bin(bop, Box::new(x), Box::new(r.clone())), ty: r.ty.unqual() }
}

/// `l op= r`: a byte or word op= a long.
pub(super) fn narrow_long_in(bop: BinOp, l: &Expr, r: &Expr, m: &Model) -> bool {
    matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Mul | BinOp::Div | BinOp::Mod)
        && matches!(l.ty.size(m), 1 | 2)
        && l.ty.is_integer()
        && !l.ty.is_ptr()
        && !matches!(l.kind, ExprKind::Member(_, _, _, Some(_)))
        && r.ty.size(m) == 4
        && r.ty.is_integer()
        // (far data: the low words' operation right but for these)
        && (!m.far_data || matches!(bop, BinOp::Div | BinOp::Mod) && std::env::var("NONARROWLF").is_err())
        && std::env::var("NONARROWL").is_err()
}

/// l as the operation's left operand.
pub(super) fn widened(l: &Expr, r: &Expr) -> Expr {
    Expr { line: l.line, kind: ExprKind::Cast(Box::new(l.clone()), false), ty: r.ty.unqual() }
}

impl<'a> Gen<'a> {
    pub(super) fn narrow_long(&self, bop: BinOp, l: &Expr, r: &Expr) -> bool {
        narrow_long_in(bop, l, r, &self.m)
    }

    /// Widens A from x's type.
    fn widen_from(&mut self, ty: &Ty) {
        let s = ty.is_signed() || ty.size(&self.m) == 1 && self.level() == 0;
        self.emit0(if s { "EXTW" } else { "ZEXTW" });
    }

    /// `l op= r`, such operands. Not done (false): its value wanted and l at
    /// a computed address: made, then read again.
    pub(super) fn assign_narrow_long(&mut self, bop: BinOp, l: &Expr, r: &Expr, want: bool) -> bool {
        let back = |t: Expr| Expr { line: l.line, kind: ExprKind::Cast(Box::new(t), false), ty: l.ty.unqual() };
        if self.mem_operand(l).is_some() {
            let t = back(long_op(bop, l, r, &self.m, self.level()));
            self.assign(None, l, &t, want);
            return true;
        }
        if want {
            return false;
        }
        if self.m.far_data {
            self.emit("???", "a word divided by a long through a far address");
            return true;
        }
        if self.elem_shared_rmw(bop, l, r) || self.indexed_rmw(bop, l, r) {
            return true;
        }
        if self.rt != 0 || HOLD.with(|h| h.borrow().is_some()) {
            self.emit("???", "a word op= a long inside another");
            return true;
        }
        let m = self.rmw_address(l);
        let Mem::Reg(n, _) = m else {
            self.emit("???", "a word op= a long through this address");
            return true;
        };
        self.hold_long(bop, l, r, &m, next_reg(n as usize));
        self.store_mem(&m, &l.ty);
        true
    }

    /// The long operation in A, x at `m`, its register kept; other values
    /// from register `rt` on.
    pub(super) fn hold_long(&mut self, bop: BinOp, l: &Expr, r: &Expr, m: &Mem, rt: usize) {
        let v: VarRef = Rc::new(RefCell::new(Var { name: ".xl".into(), ty: l.ty.unqual(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: 0, used: true, label: None, line: 0, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
        let x = Expr { line: l.line, kind: ExprKind::Var(v.clone()), ty: l.ty.unqual() };
        let t = long_op(bop, &x, r, &self.m, self.level());
        let (srt, tm) = (self.rt, self.taken_mask);
        if let Mem::Reg(n, _) = m {
            self.taken_mask |= 1 << *n;
        }
        self.rt = rt;
        let held = HOLD_AT.with(|h| h.replace(Some(m.clone())));
        let was = HOLD.with(|h| h.replace(Some(v)));
        let at = self.out.len();
        self.ev(&t);
        HOLD.with(|h| *h.borrow_mut() = was);
        HOLD_AT.with(|h| *h.borrow_mut() = held);
        self.rt = srt;
        self.taken_mask = tm;
        if let Mem::Reg(n, _) = m {
            self.kept_since(at, &[*n as usize]);
        }
    }

    /// Refused when one of `regs` was written since `at`.
    fn kept_since(&mut self, at: usize, regs: &[usize]) {
        let bad = self.out[at..].iter().any(|l| match l {
            Line::Ins(o, a) if !matches!(o.as_str(), "PUSHW" | "CMPW" | "CMPL") => regs.iter().any(|n| {
                let d = a.split(", ").next().unwrap_or("");
                let mut names = vec![format!("RW{}", n), format!("RL{}", n / 2)];
                if *n >= 4 {
                    names.push(format!("R{}", 2 * (n - 4)));
                    names.push(format!("R{}", 2 * (n - 4) + 1));
                }
                names.iter().any(|x| x == d) || o.starts_with("CALL") && (*n == 4 || *n == 5)
            }),
            _ => false,
        });
        if bad {
            self.emit("???", "the address of a word op= a long written over");
        }
    }

    /// An indexed element in A, its index in register `reg` (and the base in
    /// the next ones), its address kept in `r1`: the long operation and the
    /// store.
    pub(super) fn ix_long(&mut self, bop: BinOp, l: &Expr, r: &Expr, base: &IxBase, reg: usize, ir: usize, r1: Option<usize>) {
        let ty = l.ty.clone();
        self.widen_from(&ty);
        let sr = strip_casts(r);
        let long = sr.ty.size(&self.m) == 4;
        let rm = self.mem_operand(sr).filter(|_| long);
        let k = const_of(r);
        let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
        let Some(r1) = r1 else {
            // (a helper, or a call in the operand: the address again after)
            let at = self.out.len();
            let tm = self.taken_mask;
            for n in [6, 7] {
                self.use_reg(n);
            }
            self.emit("MOVL", "RL3, A");
            self.taken_mask |= 0xc0 | 1 << reg | 1 << ir;
            self.rt = 4;
            let n0 = self.out.len();
            self.ev(r);
            self.rt = reg;
            self.taken_mask = tm;
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            let helper = matches!(bop, BinOp::Mul | BinOp::Div | BinOp::Mod);
            if helper {
                self.emit("MOVL", "A, RL3");
                let u = if r.ty.is_signed() { "" } else { "U" };
                let h = match bop { BinOp::Mul => "MULL".to_string(), BinOp::Div => format!("DIV{}L", u), _ => format!("MOD{}L", u) };
                self.helper(&h);
                let c = self.call_op();
                self.emit(c, &h);
                self.emit("MOVL", "RL2, A");
            }
            let mut keep = vec![6, 7, reg];
            if matches!(base, IxBase::Ptr(_)) {
                keep.push(ir);
            }
            self.kept_since(n0.max(at), &keep);
            self.ix_recompute(base, reg);
            if helper {
                self.emit("MOVW", "A, RW4");
            } else {
                self.emit("MOVL", "A, RL3");
                self.emit(&ins, "A, RL2");
            }
            self.store_mem(&Mem::Reg(reg as u8, 0), &ty);
            return;
        };
        let at = self.out.len();
        match (k, rm) {
            (Some(k), _) if matches!(bop, BinOp::Add | BinOp::Sub) => self.emit(&ins, &format!("A, #{}", k as i32)),
            (Some(k), _) => self.long_bit_const(bop, k as u32),
            (_, Some(m)) => self.emit(&ins, &format!("A, {}", m.fmt())),
            _ => {
                let tm = self.taken_mask;
                let srt = self.rt;
                self.taken_mask |= 1 << r1;
                let free = long && matches!(sr.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) && ptr_disp(sr).map_or(false, |(pb, _)| self.mem_operand(pb).is_some());
                if free {
                    // (a long through a pointer: the index's register)
                    self.rt = if r1 == reg { next_reg(r1) } else { reg };
                    let n = self.out.len();
                    let m2 = self.reg_address(sr);
                    let _ = n;
                    match m2 {
                        Some(m2) => self.emit(&ins, &format!("A, {}", m2.fmt())),
                        None => self.emit("???", "a word op= a long: the long's address"),
                    }
                } else {
                    let s = if r1 >= 4 { if reg < 2 && ir < 2 && r1 != reg && r1 != ir { 0 } else { 3 } } else { 2 };
                    self.use_reg(2 * s);
                    self.use_reg(2 * s + 1);
                    self.emit("MOVL", &format!("RL{}, A", s));
                    self.taken_mask |= 3 << (2 * s);
                    self.rt = if s == 0 { 4 } else { next_reg(r1.max(ir)) };
                    let n0 = self.out.len();
                    self.ev(r);
                    self.kept_since(n0, &[2 * s, 2 * s + 1]);
                    if bop == BinOp::Sub {
                        let t = 3;
                        if s == 3 {
                            self.emit("???", "a word -= a long: no register");
                        }
                        self.use_reg(6);
                        self.use_reg(7);
                        self.emit("MOVL", &format!("RL{}, A", t));
                        self.emit("MOVL", &format!("A, RL{}", s));
                        self.emit(&ins, &format!("A, RL{}", t));
                    } else {
                        self.emit(&ins, &format!("A, RL{}", s));
                    }
                }
                self.taken_mask = tm;
                self.rt = srt;
            }
        }
        self.kept_since(at, &[r1]);
        self.store_mem(&Mem::Reg(r1 as u8, 0), &ty);
    }
}

thread_local! {
    static HOLD_AT: RefCell<Option<Mem>> = const { RefCell::new(None) };
}

/// Where x is, for what stands for it.
pub(super) fn held(e: &Expr) -> Option<Mem> {
    let ExprKind::Var(v) = &e.kind else { return None };
    HOLD.with(|h| h.borrow().as_ref().map_or(false, |w| Rc::ptr_eq(v, w))).then(|| HOLD_AT.with(|h| h.borrow().clone())).flatten()
}
