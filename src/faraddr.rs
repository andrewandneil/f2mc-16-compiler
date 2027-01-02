//! Far data (-model COMPACT, LARGE): the address of a member, as the
//! original makes it.  A child module of `codegen`.
//!
//! Master made `&s.m` as `MOVL A, #_s; MOVN A, #off; ADDW A`: MOVN moves
//! A's low word into its high one, so the pointer's bank was the symbol's
//! offset (wrong code; programming manual, MOVN).  The original adds the
//! whole constant displacement to the 32-bit pointer.  (run: probes
//! l01_cp, l02_madr)

use super::*;

impl<'a> Gen<'a> {
    /// `&x` for a member `x` reached through far data: the symbol with the
    /// offset (`MOVL A, #_s+10`), or the displacement added to a pointer
    /// in memory (`MOVN A, #10; ZEXTW; ADDL A, ADB:_ps`), or added to a
    /// computed pointer (`ADDL A, #10`).  True if done.
    pub(super) fn far_member_addr(&mut self, x: &Expr) -> bool {
        if !self.m.far_data || std::env::var("NOFARMADDR").is_ok() {
            return false;
        }
        // (a fixed object: the symbol with the offset)
        let mut r = x;
        while let ExprKind::Member(b, ..) | ExprKind::Deref(b) | ExprKind::Addr(b) | ExprKind::Cast(b, _) | ExprKind::Bin(BinOp::Add, b, _) = &r.kind {
            r = b;
        }
        let near = matches!(&r.kind, ExprKind::Var(v) if space_of(&v.borrow().ty) == Space::Near);
        if !near {
            if let Some((n, o)) = self.far_object_parts(x) {
                self.emit("MOVL", &format!("A, #{}", fmt_sym_off(&n, o as i64)));
                return true;
            }
        }
        let mut off = 0i64;
        let mut e = x;
        while let ExprKind::Member(b, _, o, None) = &e.kind {
            off += *o as i64;
            e = b;
        }
        match &e.kind {
            ExprKind::Deref(p) if p.ty.is_far_ptr(&self.m) => {
                if let Some((n, o)) = self.const_address_parts(p) {
                    self.emit("MOVL", &format!("A, #{}", fmt_sym_off(&n, o + off)));
                    return true;
                }
                // (a constant added to the pointer: in the displacement)
                let mut q: &Expr = p;
                while let ExprKind::Bin(BinOp::Add, a, k) = &q.kind {
                    match const_of(k) {
                        Some(c) if a.ty.is_ptr() => {
                            off += c;
                            q = a;
                        }
                        _ => break,
                    }
                }
                let q = strip_casts(q);
                if !q.ty.is_far_ptr(&self.m) && q.ty.is_ptr() {
                    return false;
                }
                if let Some(m) = self.mem_operand(q) {
                    if off == 0 {
                        self.emit("MOVL", &format!("A, {}", m.fmt()));
                    } else {
                        self.load_const(off, 2, false);
                        self.emit0("ZEXTW");
                        self.emit("ADDL", &format!("A, {}", m.fmt()));
                    }
                    return true;
                }
                self.ev(q);
                // (the pointer read from memory last: the displacement
                // first, the pointer added from there (gold probe l02_madr
                // v2: `&pa[i]->t`))
                if off != 0 && std::env::var("NOFARMADDRL").is_err() {
                    if let Some(Line::Ins(o, a)) = self.out.last() {
                        if o == "MOVL" && a.starts_with("A, ") && (a[3..].starts_with("ADB:") || a[3..].starts_with('@')) {
                            let m = a[3..].to_string();
                            self.out.pop();
                            self.load_const(off, 2, false);
                            self.emit0("ZEXTW");
                            self.emit("ADDL", &format!("A, {}", m));
                            return true;
                        }
                    }
                }
                if off != 0 {
                    self.emit("ADDL", &format!("A, #{}", off));
                }
                true
            }
            _ => false,
        }
    }
}

impl<'a> Gen<'a> {
    /// A double copied into an element at a computed index by way of a
    /// slot: the index, widened, worked out first into RL0 (gold probe
    /// l04_fix j3, j4: `xa[i] = xa[j]`, `xa[i] = *px`).  The symbol, the
    /// displacement and the shift scaling it.
    pub(super) fn far_dst_index(&mut self, l: &Expr) -> Option<(String, i32, u32)> {
        self.far_dst_index_h(l, false)
    }

    /// The same, `hlp`: an index taking a helper too.
    pub(super) fn far_dst_index_h(&mut self, l: &Expr, hlp: bool) -> Option<(String, i32, u32)> {
        if std::env::var("NOFARDIX").is_ok() {
            return None;
        }
        let (sym, idx, d) = far_indexed(strip_casts(l), &self.m)?;
        let (a, sh) = match &idx.kind {
            ExprKind::Bin(BinOp::Mul, a, k) => match const_of(k) {
                Some(c) if c > 1 && c & (c - 1) == 0 => (a, c.trailing_zeros()),
                _ => return None,
            },
            ExprKind::Bin(BinOp::Shl, a, k) => (a, const_of(k)? as u32),
            _ => return None,
        };
        // (an index taking a helper too: made first all the same, CALLP
        // MODW before the value's helpers (NOFDIXHLP; gold probe pa93
        // ag93_f f1, f2, f5))
        if calls_helper(a) && (!hlp || has_call(a)) {
            return None;
        }
        let a = (**a).clone();
        self.ev(&a);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        Some((sym, d, sh))
    }

    /// `p[i] = f(...)`, a long or float through a far pointer variable at
    /// a computed index: the pointer in RL0, the scaled index in RL3, then
    /// the call, its value in RL2, the address summed into RW0 and ADB
    /// (NOFARPIXC; gold probe s09_pcall g6).
    pub(super) fn far_ptr_ix_call(&mut self, l: &Expr, r: &Expr, ty: &crate::ast::Ty) -> bool {
        if std::env::var("NOFARPIXC").is_ok() || ty.size(&self.m) != 4 || ty.is_struct() || !has_call(r) {
            return false;
        }
        let ExprKind::Deref(e) = &strip_casts(l).kind else { return false };
        let ExprKind::Bin(BinOp::Add, p, ix) = &e.kind else { return false };
        if !p.ty.is_far_ptr(&self.m) || self.mem_operand(p).is_none() || has_call(ix) || calls_helper(ix) || const_of(ix).is_some() {
            return false;
        }
        // (only a plain call, its arguments reading nothing through a
        // pointer: RL0 and RL3 are held over it)
        let ExprKind::Call(_, args) = &strip_casts(r).kind else { return false };
        let mut deep = false;
        for a in args.iter() {
            crate::ast::walk_expr(a, &mut |x| deep |= matches!(x.kind, ExprKind::Deref(_) | ExprKind::Call(..) | ExprKind::Member(..)));
        }
        if deep || args.iter().any(calls_helper) {
            return false;
        }
        let (p, ix) = ((**p).clone(), (**ix).clone());
        for k in [0, 1, 4, 5, 6, 7] {
            self.use_reg(k);
        }
        self.ev(&p);
        self.emit("MOVL", "RL0, A");
        self.ev(&ix);
        self.emit("MOVL", "RL3, A");
        let tm = self.taken_mask;
        self.taken_mask |= 0xC3;
        self.ev(r);
        self.taken_mask = tm;
        self.emit("MOVL", "RL2, A");
        self.emit("MOVL", "A, RL0");
        self.emit("ADDL", "A, RL3");
        self.emit("MOVW", "RW0, A");
        self.emit0("SWAPW");
        self.emit("MOV", "ADB, A");
        self.emit("MOVL", "A, RL2");
        self.store_mem(&Mem::Adb(0, 0), ty);
        true
    }

    /// A far address `q + i` (q a far pointer variable) made with q's bank
    /// set before the index, A free there (the bank pass would otherwise
    /// keep the index in RL0 over the bank load); any other address as it
    /// comes. True when the first form was used (gold probe l24_flcall).
    pub(super) fn far_ptr_addr(&mut self, p: &Expr) -> bool {
        let pq = match &strip_casts(p).kind {
            ExprKind::Bin(BinOp::Add, q, ix) if matches!(strip_casts(q).kind, ExprKind::Var(_)) && !has_call(ix) && !calls_helper(ix) => {
                match self.mem_operand(strip_casts(q)) {
                    Some(Mem::Sym(sy, 0, Space::Far)) => Some((sy, (**ix).clone())),
                    _ => None,
                }
            }
            _ => None,
        };
        match pq {
            Some((sy, ix)) => {
                self.out.push(Line::Raw(BANK_HERE.into()));
                self.ev(&ix);
                self.emit("ADDL", &format!("A, ADB:{}", sy));
                true
            }
            None => {
                self.ev(p);
                false
            }
        }
    }

    /// A double stored through a far pointer from a call: the pointer set
    /// aside in RL0 before the call (NOFARDPTR; gold probe l16_fdcall).
    pub(super) fn far_dst_ptr(&mut self, l: &Expr, r: &Expr) -> Option<(String, i32, u32)> {
        if std::env::var("NOFARDPTR").is_ok() || !has_call(r) || self.mem_operand(strip_casts(l)).is_some() {
            return None;
        }
        let (pb, d) = ptr_disp(strip_casts(l))?;
        if !pb.ty.is_far_ptr(&self.m) || has_call(pb) || calls_helper(pb) {
            return None;
        }
        let pb = pb.clone();
        self.ev(&pb);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        Some((String::new(), d, 0))
    }

    /// The slot at `t` copied to the element `far_dst_index` set up.
    pub(super) fn far_copy_to_index(&mut self, t: &Mem, (sym, d, sh): &(String, i32, u32), sz: u32) {
        self.load_const(sz as i64, 2, false);
        self.emit("PUSHW", "A");
        self.emit("MOV", "A, USB");
        self.emit("MOVEA", &format!("A, {}", t.fmt()));
        self.emit("PUSHW", "AH");
        self.emit("PUSHW", "A");
        if sym.is_empty() {
            // (a pointer set aside in RL0: its displacement added)
            if *d == 0 {
                self.emit("MOVL", "A, RL0");
            } else {
                self.load_const(*d as i64, 2, false);
                self.emit0("ZEXTW");
                self.emit("ADDL", "A, RL0");
            }
        } else {
            self.emit("MOVL", "A, RL0");
            self.emit("MOV", &format!("R0, #{}", sh));
            self.emit("LSLL", "A, R0");
            self.emit("ADDL", &format!("A, #{}", fmt_sym_off(sym, *d as i64)));
        }
        self.emit("PUSHW", "AH");
        self.emit("PUSHW", "A");
        float::set_dkind(Some(3));
        self.helper("MEMCPYFF");
        float::set_dkind(None);
        self.emit("CALLP", "MEMCPYFF");
        self.emit("ADDSP", "#10");
    }
}

/// A far double's place for a byte copy: a symbol, or the frame.
pub(super) enum FarPlace {
    Sym(String),
    Frame(i32),
}

impl<'a> Gen<'a> {
    fn far_place_addr(&mut self, p: &FarPlace, d: i64) {
        match p {
            FarPlace::Sym(s) if d == 0 => self.emit("MOVL", &format!("A, #{}", s)),
            FarPlace::Sym(s) => {
                self.load_const(d, 2, false);
                self.emit0("ZEXTW");
                self.emit("ADDL", &format!("A, #{}", s));
            }
            FarPlace::Frame(o) => {
                self.emit("MOV", "A, USB");
                self.emit("MOVEA", &format!("A, @RW3+{}", o));
                if d != 0 {
                    self.emit("ADDL", &format!("A, #{}", d));
                }
            }
        }
    }

    /// Far data: `dst = -src`, the sign byte flipped through RL0 and RL2,
    /// the other seven bytes copied by MEMCPYFF (gold probes l05_ctx c19,
    /// c23, l07_bin b11, b12).
    pub(super) fn far_neg_copy(&mut self, dst: &FarPlace, src: &FarPlace) {
        self.use_reg(0);
        self.use_reg(1);
        self.use_reg(4);
        self.use_reg(5);
        self.far_place_addr(dst, 7);
        self.emit("MOVL", "RL0, A");
        self.far_place_addr(src, 7);
        self.emit("MOVL", "RL2, A");
        self.emit("MOV", "A, @RL2");
        self.emit("XORW", "A, #128");
        self.emit("MOV", "@RL0, A");
        self.load_const(7, 2, false);
        self.emit("PUSHW", "A");
        self.far_place_addr(src, 0);
        self.emit("PUSHW", "AH");
        self.emit("PUSHW", "A");
        self.far_place_addr(dst, 0);
        self.emit("PUSHW", "AH");
        self.emit("PUSHW", "A");
        float::set_dkind(Some(4));
        self.helper("MEMCPYFF");
        float::set_dkind(None);
        self.emit("CALLP", "MEMCPYFF");
        self.emit("ADDSP", "#10");
    }
}

impl<'a> Gen<'a> {
    /// A far variable or a read through a far pointer in `e`.
    pub(super) fn reads_far(&self, e: &Expr) -> bool {
        let mut h = false;
        crate::ast::walk_expr(e, &mut |x| {
            h |= match &x.kind {
                ExprKind::Var(_) => self.obj_far(x) && !self.in_frame(x),
                ExprKind::Deref(p) => p.ty.is_far_ptr(&self.m),
                _ => false,
            }
        });
        h
    }

    /// -O 0, far data: `x op= y` on a float through a far pointer.  The
    /// pointer in RL0, the bank set again from RW1 before x is read and
    /// before the store; y made first when a helper makes it, x read first
    /// (into RL3) when y reads far data (NOFARFOP; gold probe l12_fcomp).
    pub(super) fn far_fop_assign(&mut self, bop: BinOp, l: &Expr, r: &Expr) -> bool {
        if self.level() != 0 || !self.m.far_data || self.f16 || self.rt != 0 || std::env::var("NOFARFOP").is_ok() {
            return false;
        }
        if self.mem_operand(l).is_some() || !ptr_disp(l).map_or(false, |(pb, _)| pb.ty.is_far_ptr(&self.m)) || has_call(r) {
            return false;
        }
        let n0 = self.out.len();
        let m = self.address_operand(l);
        let n = self.out.len();
        let d = match m {
            Mem::Adb(0, d)
                if n >= n0 + 3
                    && matches!(&self.out[n - 3], Line::Ins(o, a) if o == "MOVW" && a == "RW0, A")
                    && matches!(&self.out[n - 2], Line::Ins(o, _) if o == "SWAPW")
                    && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOV" && a == "ADB, A") =>
            {
                d
            }
            _ => {
                self.out.truncate(n0);
                return false;
            }
        };
        self.out.truncate(n - 3);
        for k in [0, 1, 4, 5] {
            self.use_reg(k);
        }
        self.emit("MOVL", "RL0, A");
        let x = Mem::Adb(0, d).fmt();
        let tm = self.taken_mask;
        self.taken_mask |= 0x03;
        let bank = |g: &mut Self| {
            g.emit("MOVW", "A, RW1");
            g.emit("MOV", "ADB, A");
        };
        let y = |g: &mut Self| {
            g.rt = 4;
            g.ev(r);
            if bop == BinOp::Sub {
                g.float_negate();
            }
            g.rt = 0;
        };
        if calls_helper(r) {
            y(self);
            self.emit("MOVL", "RL2, A");
            bank(self);
            self.emit("MOVL", "A, RL2");
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", &format!("A, {}", x));
        } else if self.reads_far(r) {
            bank(self);
            self.emit("MOVL", &format!("A, {}", x));
            self.use_reg(6);
            self.use_reg(7);
            self.emit("MOVL", "RL3, A");
            self.taken_mask |= 0xc0;
            y(self);
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", "A, RL3");
        } else {
            bank(self);
            y(self);
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", &format!("A, {}", x));
        }
        self.taken_mask = tm;
        let h = match bop {
            BinOp::Add | BinOp::Sub => "FADD",
            BinOp::Mul => "FMUL",
            _ => "FDIV",
        };
        self.helper(if bop == BinOp::Sub { "FSUB" } else { h });
        let c = self.call_op();
        self.emit(c, h);
        self.emit("MOVL", "RL2, A");
        bank(self);
        self.emit("MOVL", "A, RL2");
        self.emit("MOVL", &format!("{}, A", x));
        true
    }
}

impl<'a> Gen<'a> {
    /// A float read through a far pointer (its bank set from the pointer).
    fn far_fderef(&mut self, e: &Expr) -> bool {
        let e = strip_casts(e);
        e.ty.size(&self.m) == 4
            && matches!(e.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
            && self.mem_operand(e).is_none()
            && ptr_disp(e).map_or(false, |(pb, _)| pb.ty.is_far_ptr(&self.m))
            && !calls_helper(e)
            && !has_call(e)
    }

    /// Far data: a float operator with an operand read through a far
    /// pointer.  In order: the left into RL0, the right into RL2, the left
    /// back into A; a commutative one whose left only is so read: it into
    /// RL2, the right into A.  (Wrong code before: the bank for the other
    /// operand was set between the read and `MOVL RL2, A`.)  NOFARFORD;
    /// gold probe l13_fbin.
    pub(super) fn far_fopnds(&mut self, a: &Expr, b: &Expr, neg_b: bool, commutes: bool) -> bool {
        if !self.m.far_data || self.f16 || std::env::var("NOFARFORD").is_ok() {
            return false;
        }
        let (fa, fb) = (self.far_fderef(a), self.far_fderef(b));
        // (the right side made by a helper: first, kept in RL0, the left's
        // pointer then in RW7 (gold probe s08_mixed g7))
        // (RL0 taken: in RL2 (gold probe s08_mixed g7))
        if fa && !fb && calls_helper(b) && !has_call(b) && self.rt <= 4 {
            let rt = self.rt;
            let h = if rt == 0 { 0 } else { 4 };
            self.ev(b);
            self.use_reg(h);
            self.use_reg(h + 1);
            self.emit("MOVL", &format!("RL{}, A", h / 2));
            let tm = self.taken_mask;
            self.taken_mask |= 3 << h;
            self.rt = 7;
            let m = self.address_operand(strip_casts(a));
            self.rt = rt;
            self.taken_mask = tm;
            self.emit("MOVL", &format!("A, RL{}", h / 2));
            if neg_b {
                self.float_negate();
            }
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.load_mem(&m, &strip_casts(a).ty);
            return true;
        }
        if !(fa || fb) || calls_helper(a) || calls_helper(b) || has_call(a) || has_call(b) {
            return false;
        }
        let simple = |g: &mut Self, e: &Expr| g.mem_operand(strip_casts(e)).is_some() || float_const(e);
        if commutes && fa && !fb && !neg_b && simple(self, b) {
            self.ev(a);
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.ev(b);
            return true;
        }
        // (a constant on the left: the right made first, the constant
        // loaded after it (NOFARFKL; gold probe s11_mcall g1))
        if fconst_val(a).is_some() && std::env::var("NOFARFKL").is_err() {
            let rt = self.rt;
            self.rt = 4;
            self.ev(b);
            if neg_b {
                self.float_negate();
            }
            self.rt = rt;
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.ev(a);
            return true;
        }
        // (RL0 taken: RL3 (gold probe s06_floc f5))
        let rt = self.rt;
        if rt != 0 && (rt > 4 || self.taken_mask & 0xc0 != 0) {
            return false;
        }
        let h = if rt == 0 { 0 } else { 6 };
        self.ev(a);
        self.use_reg(h);
        self.use_reg(h + 1);
        self.emit("MOVL", &format!("RL{}, A", h / 2));
        let tm = self.taken_mask;
        self.taken_mask |= 3 << h;
        self.rt = 4;
        self.ev(b);
        if neg_b {
            self.float_negate();
        }
        self.rt = rt;
        self.taken_mask = tm;
        self.use_reg(4);
        self.use_reg(5);
        self.emit("MOVL", "RL2, A");
        self.emit("MOVL", &format!("A, RL{}", h / 2));
        true
    }
}

impl<'a> Gen<'a> {
    /// Far data: a helper's right operand read first, both simple: the
    /// bank loaded for it named by the left operand (NOBNKHINT; gold
    /// probes s01_arith f1, l09_pst f7, l10_psth f4, l21_fixh f1).
    pub(super) fn bank_hint_left(&mut self, left: &Expr, right: &Expr) {
        if !self.m.far_data || self.f16 || std::env::var("NOBNKHINT").is_ok() || calls_helper(right) || has_call(right) {
            return;
        }
        if self.mem_operand(strip_casts(right)).is_none() {
            return;
        }
        if let Some(Mem::Sym(n, _, _)) = self.mem_operand(strip_casts(left)) {
            self.out.push(Line::Dbg(format!("\u{0}bnkn {}", n)));
        }
    }
}
