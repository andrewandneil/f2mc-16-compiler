//! Optimized: the volatile words an expression reads are all read first, in
//! the order written, each into a register of its own, the first left in A
//! where the expression starts from it; then the rest is worked out from them
//! (`(v + 1) & m == w`: `MOVW A, v; MOVW RW4, w; MOVN A, #1; ADDW A; ANDW A,
//! m; CMPW A, RW4`) (NOVOLORDER; gold probes vo1, vo2).
use super::*;
use std::cell::RefCell;

thread_local! {
    /// What stands for each value read, and its register.
    static HELD: RefCell<Vec<(VarRef, usize)>> = const { RefCell::new(vec![]) };
}

/// The register holding a value read beforehand.
pub(super) fn held(e: &Expr) -> Option<Mem> {
    let ExprKind::Var(v) = &e.kind else { return None };
    HELD.with(|h| h.borrow().iter().find(|(w, _)| Rc::ptr_eq(v, w)).map(|(_, r)| Mem::Sym(format!("RW{}", r), 0, Space::Near)))
}

fn stand(e: &Expr) -> (VarRef, Expr) {
    let ty = e.ty.unqual();
    let v: VarRef = Rc::new(RefCell::new(Var { name: ".vo".into(), ty: ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: 0, used: true, label: None, line: 0, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
    let x = Expr { line: e.line, kind: ExprKind::Var(v.clone()), ty };
    (v, x)
}

fn volatile_read(e: &Expr) -> bool {
    e.ty.q & (Q_VOLATILE | Q_IO) != 0 && matches!(e.kind, ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_))
}

impl<'a> Gen<'a> {
    /// The volatile words `e` reads, in order; None for an expression not
    /// made of word operations alone.
    fn vo_leaves<'e>(&mut self, e: &'e Expr, out: &mut Vec<&'e Expr>) -> Option<()> {
        if volatile_read(e) {
            self.vol_word(e)?;
            out.push(e);
            return Some(());
        }
        match &e.kind {
            ExprKind::Const(_) => Some(()),
            ExprKind::Cast(x, _) if e.ty.is_integer() && x.ty.is_integer() && e.ty.size(&self.m) == 2 && (x.ty.size(&self.m) == 2 || x.ty.size(&self.m) == 1 && !volatile_read(x)) => self.vo_leaves(x, out),
            ExprKind::Un(UnOp::Neg | UnOp::Not, x) if e.ty.size(&self.m) == 2 && e.ty.is_integer() => self.vo_leaves(x, out),
            ExprKind::Bin(op, a, b) if e.ty.size(&self.m) == 2 && e.ty.is_integer() && a.ty.is_integer() && b.ty.is_integer() => {
                match op {
                    BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Mul => {}
                    BinOp::Shl | BinOp::Shr if const_of(b).is_some() => {}
                    _ => return None,
                }
                self.vo_leaves(a, out)?;
                self.vo_leaves(b, out)
            }
            // (anything else read: no volatile in it, nor a call)
            ExprKind::Var(_) | ExprKind::Member(_, _, _, None) | ExprKind::Deref(_) if e.ty.is_integer() && e.ty.size(&self.m) <= 2 => {
                let mut bad = false;
                crate::ast::walk_expr(e, &mut |y| bad |= volatile_read(y) || matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Cond(..)));
                if bad { None } else { Some(()) }
            }
            _ => None,
        }
    }

    /// The expression starts from its first volatile word: nothing made
    /// before it on the way down its left operands.
    fn vo_first(e: &Expr, leaf: &Expr) -> bool {
        if std::ptr::eq(e, leaf) {
            return true;
        }
        match &e.kind {
            ExprKind::Cast(x, _) | ExprKind::Un(_, x) => Self::vo_first(x, leaf),
            ExprKind::Bin(op, a, _) => *op != BinOp::Mul && Self::vo_first(a, leaf),
            _ => false,
        }
    }

    /// Reads the volatile words of `e` (at least two) and gives what is left
    /// to work out.
    fn vo_read(&mut self, e: &Expr, in_a: bool) -> Option<(Expr, usize)> {
        if self.level() == 0 || self.m.far_data || self.f16 || std::env::var("NOVOLORDER").is_ok() {
            return None;
        }
        let mut ls: Vec<&Expr> = vec![];
        let parts: Vec<&Expr> = match &e.kind { ExprKind::Bin(op, a, b) if is_cmp(*op) => vec![a, b], _ => vec![e] };
        for p in parts {
            self.vo_leaves(p, &mut ls)?;
        }
        if ls.len() < 2 || ls.len() > 4 || self.rt + ls.len() > 6 {
            return None;
        }
        let start = match &e.kind { ExprKind::Bin(op, a, _) if is_cmp(*op) => &**a, _ => e };
        let first = in_a && Self::vo_first(start, ls[0]);
        let mut subs: Vec<(*const Expr, Expr)> = vec![];
        for (i, l) in ls.iter().enumerate() {
            if i == 0 && first {
                self.ev(l);
                subs.push((*l as *const Expr, crate::opt::atemp(&l.ty.unqual())));
                continue;
            }
            let (m, pm) = self.vol_word(l)?;
            let r = self.rt;
            self.use_reg(r);
            if let Some(pm) = pm {
                self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
            }
            self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
            let (v, x) = stand(l);
            HELD.with(|h| h.borrow_mut().push((v, r)));
            subs.push((*l as *const Expr, x));
            self.bump(1);
        }
        fn put(e: &Expr, subs: &[(*const Expr, Expr)]) -> Expr {
            if let Some((_, x)) = subs.iter().find(|(p, _)| std::ptr::eq(*p, e)) {
                return x.clone();
            }
            let kind = match &e.kind {
                ExprKind::Cast(x, i) => ExprKind::Cast(Box::new(put(x, subs)), *i),
                ExprKind::Un(o, x) => ExprKind::Un(*o, Box::new(put(x, subs))),
                ExprKind::Bin(o, a, b) => ExprKind::Bin(*o, Box::new(put(a, subs)), Box::new(put(b, subs))),
                _ => return e.clone(),
            };
            Expr { kind, ty: e.ty.clone(), line: e.line }
        }
        Some((put(e, &subs), ls.len()))
    }

    /// `e`, reading several volatile words, worked out by `f`; false if it
    /// is not such a one.
    pub(super) fn vol_order(&mut self, e: &Expr, f: &mut dyn FnMut(&mut Self, &Expr)) -> bool {
        // (the first in A, unless what follows loads A again before using it)
        for in_a in [true, false] {
            let (rt, tm, n0, lab, pend) = (self.rt, self.taken_mask, self.out.len(), self.label_n, self.pend);
            let used = self.f.as_ref().map(|f| f.used);
            let nh = HELD.with(|h| h.borrow().len());
            let r = self.vo_read(e, in_a);
            let mut ok = r.is_some();
            if let Some((x, _)) = &r {
                let n1 = self.out.len();
                f(self, x);
                let ins: Vec<(&str, &str)> = self.out[n1..].iter().filter_map(|l| if let Line::Ins(o, a) = l { Some((o.as_str(), a.as_str())) } else { None }).take(2).collect();
                if in_a {
                    let load = |o: &str, a: &str| matches!(o, "MOV" | "MOVW" | "MOVN" | "MOVX" | "MOVL" | "MOVEA") && a.starts_with("A, ");
                    if let Some((o, a)) = ins.first() {
                        ok = !load(o, a) || matches!(ins.get(1), Some((o2, "A")) if matches!(*o2, "ADDW" | "ANDW" | "ORW" | "XORW" | "CMPW")) || !matches!(self.out[n0..n1].iter().find(|l| matches!(l, Line::Ins(..))), Some(Line::Ins(_, a)) if a.starts_with("A, "));
                    }
                }
            }
            HELD.with(|h| h.borrow_mut().truncate(nh));
            self.rt = rt;
            if ok {
                return true;
            }
            self.taken_mask = tm;
            self.out.truncate(n0);
            self.label_n = lab;
            self.pend = pend;
            if let (Some(f), Some(u)) = (self.f.as_mut(), used) { f.used = u; }
            if r.is_none() {
                return false;
            }
        }
        false
    }
}
