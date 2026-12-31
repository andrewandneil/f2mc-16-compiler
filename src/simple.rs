//! The last resort for a function the registers do not do for (NOSIMPLE):
//! made again as at -O 0 with its expressions taken apart into statements
//! of one operation each, every value in a temporary of its own in the
//! frame.  Nothing is then held in a register across anything else.  The
//! original refuses some of these too, or has other code: nothing to match,
//! only to be right.

use crate::ast::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

thread_local! {
    /// Functions to make this way.
    pub static FNS: RefCell<HashSet<String>> = Default::default();
    pub static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A declaration's initializer taken apart: what is left of it.
    static INITS: RefCell<HashMap<usize, Expr>> = Default::default();
}

pub fn wanted(name: &str) -> bool {
    // (SIMPLE_ALL: every function, to check this module)
    !ON.with(|c| c.get()) && (std::env::var_os("SIMPLE_ALL").is_some() || FNS.with(|f| f.borrow().contains(name)))
}

/// The initializer left for a declaration taken apart.
pub fn init_of(v: &VarRef) -> Option<Expr> {
    if !ON.with(|c| c.get()) {
        return None;
    }
    INITS.with(|m| m.borrow().get(&(Rc::as_ptr(v) as usize)).cloned())
}

struct S<'a> {
    m: &'a Model,
    temps: Vec<VarRef>,
    /// the pool: each temporary's kind, and whether in use
    pool: Vec<(String, VarRef, bool)>,
}

fn mk(kind: ExprKind, ty: &Ty, line: u32) -> Expr {
    Expr { kind, ty: ty.clone(), line }
}

fn set(t: Expr, x: Expr) -> Stmt {
    let (ty, line) = (t.ty.clone(), x.line);
    Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(t), Box::new(x)), ty, line })
}

/// An address known when linking (or of a local of the frame).
fn fixed(x: &Expr) -> bool {
    match &x.kind {
        ExprKind::Var(_) | ExprKind::Str(_) => true,
        ExprKind::Member(b, _, _, None) => fixed(b),
        _ => false,
    }
}

/// A case, default or label of the body's own (entered from outside).
fn entered(s: &Stmt, in_switch: bool) -> bool {
    match s {
        Stmt::Case(..) | Stmt::Default(_) => !in_switch,
        Stmt::Label(..) => true,
        Stmt::Block(v, ..) => v.iter().any(|x| entered(x, in_switch)),
        Stmt::If(_, a, b, _) => entered(a, in_switch) || b.as_ref().map_or(false, |b| entered(b, in_switch)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => entered(b, in_switch),
        Stmt::Switch(_, b, _) => entered(b, true),
        _ => false,
    }
}

fn block(mut v: Vec<Stmt>, line: u32) -> Stmt {
    if v.len() == 1 { v.pop().unwrap() } else { Stmt::Block(v, line, line) }
}

impl<'a> S<'a> {
    fn temp(&mut self, ty: &Ty, line: u32) -> Expr {
        let ty = if let TyKind::Array(t, _) = &ty.kind { Ty::ptr((**t).clone()) } else { ty.unqual() };
        let key = match ty.as_base() {
            Some(b) => format!("{:?}", b),
            None => format!("ptr{}", ty.size(self.m)),
        };
        let v = match self.pool.iter_mut().find(|p| !p.2 && p.0 == key) {
            Some(p) => {
                p.2 = true;
                p.1.clone()
            }
            None => {
                let v = Var { name: ".st".into(), ty: ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: 0, used: true, label: None, line: 0, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 };
                let v = Rc::new(RefCell::new(v));
                self.temps.push(v.clone());
                self.pool.push((key, v.clone(), true));
                v
            }
        };
        mk(ExprKind::Var(v), &ty, line)
    }

    /// The value in a constant, a local or a temporary.
    fn leaf(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Expr {
        match &e.kind {
            ExprKind::Const(_) | ExprKind::FConst(_) | ExprKind::Str(_) | ExprKind::SizeofVal(_) => return e.clone(),
            ExprKind::Var(v) => {
                let b = v.borrow();
                if e.ty.is_array() || e.ty.is_struct() || e.ty.func().is_some() {
                    return e.clone();
                }
                if !b.global && matches!(b.storage, Storage::Auto | Storage::Register | Storage::None) && (b.ty.q | e.ty.q) & Q_VOLATILE == 0 {
                    return e.clone();
                }
            }
            ExprKind::Addr(x) if fixed(x) => return e.clone(),
            ExprKind::Cast(x, i) => {
                let y = self.leaf(x, out);
                if matches!(y.kind, ExprKind::Const(_)) || e.ty.is_void() || matches!(&y.kind, ExprKind::Addr(_) | ExprKind::Str(_)) && !e.ty.is_float() {
                    return mk(ExprKind::Cast(Box::new(y), *i), &e.ty, e.line);
                }
                let t = self.temp(&e.ty, e.line);
                out.push(set(t.clone(), mk(ExprKind::Cast(Box::new(y), *i), &e.ty, e.line)));
                return t;
            }
            _ => {}
        }
        if e.ty.is_struct() || e.ty.is_void() || e.ty.is_array() || e.ty.func().is_some() {
            return self.val(e, out);
        }
        let x = self.val(e, out);
        let t = self.temp(&e.ty, e.line);
        out.push(set(t.clone(), x));
        t
    }

    /// An object, its address in a temporary.
    fn lv(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Expr {
        if fixed(e) {
            return e.clone();
        }
        match &e.kind {
            ExprKind::Deref(p) => mk(ExprKind::Deref(Box::new(self.leaf(p, out))), &e.ty, e.line),
            ExprKind::Member(b, n, o, bf) => mk(ExprKind::Member(Box::new(self.lv(b, out)), n.clone(), *o, *bf), &e.ty, e.line),
            ExprKind::Cast(x, i) => mk(ExprKind::Cast(Box::new(self.lv(x, out)), *i), &e.ty, e.line),
            _ => self.val(e, out),
        }
    }

    /// The value as one operation on leaves.
    fn val(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Expr {
        let k = match &e.kind {
            ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b) => {
                let t = self.temp(&e.ty, e.line);
                let and = *op == BinOp::LAnd;
                let c = |k: i64| mk(ExprKind::Const(k), &t.ty, e.line);
                out.push(set(t.clone(), c(!and as i64)));
                let a2 = self.val(a, out);
                let mut i1 = vec![];
                let b2 = self.val(b, &mut i1);
                // (the first decides, or the second does)
                let last = Stmt::If(b2, Box::new(if and { set(t.clone(), c(1)) } else { Stmt::Empty(0) }), if and { None } else { Some(Box::new(set(t.clone(), c(0)))) }, e.line);
                i1.push(last);
                let i1 = Box::new(block(i1, e.line));
                out.push(if and { Stmt::If(a2, i1, None, e.line) } else { Stmt::If(a2, Box::new(Stmt::Empty(0)), Some(i1), e.line) });
                return t;
            }
            ExprKind::Cond(c, a, b) => {
                let c2 = self.val(c, out);
                let (mut va, mut vb) = (vec![], vec![]);
                if e.ty.is_void() {
                    self.effect(a, &mut va);
                    self.effect(b, &mut vb);
                    out.push(Stmt::If(c2, Box::new(Stmt::Block(va, e.line, e.line)), Some(Box::new(Stmt::Block(vb, e.line, e.line))), e.line));
                    return mk(ExprKind::Const(0), &Ty::int(), e.line);
                }
                if e.ty.is_struct() {
                    return mk(ExprKind::Cond(Box::new(c2), a.clone(), b.clone()), &e.ty, e.line);
                }
                let t = self.temp(&e.ty, e.line);
                // (an arm of another type, the null pointer's int 0 into a
                // far pointer: converted to the ?:'s type (NOSIMCONV; wrong
                // code before, csh15 COMPACT/LARGE: `MOVN A, #0` stored as a
                // long, its high word what A held))
                let conv = |x: Expr, m: &Model| if std::env::var("NOSIMCONV").is_err() && !x.ty.is_struct() && (x.ty.size(m) != e.ty.size(m) || x.ty.is_ptr() != e.ty.is_ptr() || x.ty.is_float() != e.ty.is_float()) { mk(ExprKind::Cast(Box::new(x), false), &e.ty.unqual(), e.line) } else { x };
                let a2 = self.val(a, &mut va);
                va.push(set(t.clone(), conv(a2, self.m)));
                let b2 = self.val(b, &mut vb);
                vb.push(set(t.clone(), conv(b2, self.m)));
                out.push(Stmt::If(c2, Box::new(Stmt::Block(va, e.line, e.line)), Some(Box::new(Stmt::Block(vb, e.line, e.line))), e.line));
                return t;
            }
            ExprKind::Comma(a, b) => {
                self.effect(a, out);
                return self.val(b, out);
            }
            ExprKind::Bin(op, a, b) => {
                let a = self.leaf(a, out);
                let b = self.leaf(b, out);
                ExprKind::Bin(*op, Box::new(a), Box::new(b))
            }
            ExprKind::Un(op, x) => ExprKind::Un(*op, Box::new(self.leaf(x, out))),
            ExprKind::Assign(op, l, r) => {
                let r2 = if l.ty.is_struct() { self.lv(r, out) } else { self.leaf(r, out) };
                let l2 = self.lv(l, out);
                // (a word divided by a long: the long's division, its parts
                // apart)
                if let (Some(o @ (BinOp::Div | BinOp::Mod)), true) = (op, l.ty.is_integer() && l.ty.size(self.m) <= 2 && r.ty.is_integer() && r.ty.size(self.m) == 4) {
                    let lt = r.ty.unqual();
                    let i = mk(ExprKind::Cast(Box::new(l2.clone()), false), &Ty::int(), l.line);
                    let x = if l.ty.size(self.m) == 1 { i } else { l2.clone() };
                    let w = mk(ExprKind::Cast(Box::new(x), false), &lt, l.line);
                    let w = self.leaf(&w, out);
                    let q = mk(ExprKind::Bin(*o, Box::new(w), Box::new(r2)), &lt, l.line);
                    let q = self.leaf(&q, out);
                    let q = mk(ExprKind::Cast(Box::new(q), false), &l.ty.unqual(), l.line);
                    ExprKind::Assign(None, Box::new(l2), Box::new(q))
                } else {
                    ExprKind::Assign(*op, Box::new(l2), Box::new(r2))
                }
            }
            ExprKind::IncDec(i, p, l) => ExprKind::IncDec(*i, *p, Box::new(self.lv(l, out))),
            ExprKind::Call(g, args) => {
                // (right to left, as the original's)
                // (but those up to the last that calls left to right, then
                // the rest, as the original makes them (NOSIMORD; gold
                // probe pa57 ag57_ord, ag57_d w5: `qd(gx, gy, gx, gy, f4(), ..)`
                // read gx first))
                let lastc = if std::env::var("NOSIMORD").is_err() { args.iter().rposition(|a| { let mut c = false; walk_expr(a, &mut |x| c |= matches!(x.kind, ExprKind::Call(..))); c }) } else { None };
                let mut v: Vec<Option<Expr>> = vec![None; args.len()];
                let mut order: Vec<usize> = (0..args.len()).rev().collect();
                if let Some(c) = lastc {
                    order = (0..=c).chain((c + 1..args.len()).rev()).collect();
                }
                for i in order {
                    let a = &args[i];
                    v[i] = Some(if a.ty.is_struct() { self.lv(a, out) } else { self.leaf(a, out) });
                }
                let v: Vec<Expr> = v.into_iter().map(|x| x.unwrap()).collect();
                let mut s: &Expr = g;
                while let ExprKind::Cast(x, _) | ExprKind::Addr(x) = &s.kind {
                    s = x;
                }
                let g2 = if matches!(s.kind, ExprKind::Var(_)) && s.ty.func().is_some() { (**g).clone() } else if g.ty.func().is_some() { self.lv(g, out) } else { self.leaf(g, out) };
                ExprKind::Call(Box::new(g2), v)
            }
            ExprKind::Cast(x, i) => {
                let y = if x.ty.is_struct() || x.ty.is_void() { self.val(x, out) } else { self.leaf(x, out) };
                ExprKind::Cast(Box::new(y), *i)
            }
            ExprKind::Deref(_) | ExprKind::Member(..) => return self.lv(e, out),
            ExprKind::Addr(x) if fixed(x) => return e.clone(),
            ExprKind::Addr(x) => ExprKind::Addr(Box::new(self.lv(x, out))),
            _ => return e.clone(),
        };
        mk(k, &e.ty, e.line)
    }

    /// For its effect alone.
    fn effect(&mut self, e: &Expr, out: &mut Vec<Stmt>) {
        match &e.kind {
            ExprKind::Comma(a, b) => {
                self.effect(a, out);
                self.effect(b, out);
            }
            ExprKind::Cast(x, _) if e.ty.is_void() => self.effect(x, out),
            _ => {
                let mut x = self.val(e, out);
                x.line = e.line;
                out.push(Stmt::Expr(x));
            }
        }
    }

    /// The temporaries taken since given back.
    fn free(&mut self, was: &[bool]) {
        for (i, p) in self.pool.iter_mut().enumerate() {
            p.2 = was.get(i).copied().unwrap_or(false);
        }
    }

    fn busy(&self) -> Vec<bool> {
        self.pool.iter().map(|p| p.2).collect()
    }

    /// `if (!c) break;` with what c needs before it.
    fn leave(&mut self, c: &Expr, out: &mut Vec<Stmt>, line: u32) {
        let c2 = self.val(c, out);
        out.push(Stmt::If(c2, Box::new(Stmt::Empty(0)), Some(Box::new(Stmt::Break(line))), line));
    }

    fn stmt(&mut self, s: &Stmt) -> Stmt {
        let was = self.busy();
        let r = self.stmt_in(s);
        self.free(&was);
        r
    }

    fn stmt_in(&mut self, s: &Stmt) -> Stmt {
        let one = mk(ExprKind::Const(1), &Ty::int(), 0);
        let mut v = vec![];
        match s {
            Stmt::Expr(e) => {
                self.effect(e, &mut v);
                block(v, e.line)
            }
            Stmt::Block(b, x, y) => Stmt::Block(b.iter().map(|s| self.stmt(s)).collect(), *x, *y),
            Stmt::If(c, a, b, l) => {
                let c2 = self.val(c, &mut v);
                let a = self.stmt(a);
                let b = b.as_ref().map(|b| Box::new(self.stmt(b)));
                v.push(Stmt::If(c2, Box::new(a), b, *l));
                block(v, *l)
            }
            Stmt::Switch(e, b, l) => {
                let e2 = self.val(e, &mut v);
                let b = self.stmt(b);
                v.push(Stmt::Switch(e2, Box::new(b), *l));
                block(v, *l)
            }
            Stmt::Return(Some(e), l) => {
                let x = if e.ty.is_struct() { self.lv(e, &mut v) } else { self.val(e, &mut v) };
                v.push(Stmt::Return(Some(x), *l));
                block(v, *l)
            }
            Stmt::Decl(d, l) => {
                let init = d.borrow().init.clone();
                let auto = d.borrow().storage != Storage::Static;
                if let (true, Some(Init::Expr(e))) = (auto, init) {
                    let x = if e.ty.is_struct() { self.lv(&e, &mut v) } else { self.val(&e, &mut v) };
                    INITS.with(|m| m.borrow_mut().insert(Rc::as_ptr(d) as usize, x));
                }
                v.push(Stmt::Decl(d.clone(), *l));
                // (not a block of its own: the declaration's scope)
                block(v, *l)
            }
            Stmt::While(c, b, l, l2, l3) => {
                let c2 = self.val(c, &mut v);
                let b2 = self.stmt(b);
                if v.is_empty() {
                    return Stmt::While(c2, Box::new(b2), *l, *l2, *l3);
                }
                v.push(Stmt::If(c2, Box::new(Stmt::Empty(0)), Some(Box::new(Stmt::Break(*l))), *l));
                v.push(b2);
                Stmt::While(one, Box::new(Stmt::Block(v, *l, *l)), *l, *l2, *l3)
            }
            Stmt::DoWhile(b, c, l, l2) => {
                let mut pre = vec![];
                let c2 = self.val(c, &mut pre);
                if pre.is_empty() || entered(b, false) {
                    let b2 = self.stmt(b);
                    return Stmt::DoWhile(Box::new(b2), if pre.is_empty() { c2 } else { c.clone() }, *l, *l2);
                }
                let first = self.temp(&Ty::int(), *l);
                let set_f = |k: i64| set(first.clone(), mk(ExprKind::Const(k), &Ty::int(), *l));
                let mut again = vec![];
                self.leave(c, &mut again, *l2);
                let b2 = self.stmt(b);
                let body = vec![Stmt::If(first.clone(), Box::new(Stmt::Empty(0)), Some(Box::new(Stmt::Block(again, *l2, *l2))), *l2), set_f(0), b2];
                Stmt::Block(vec![set_f(1), Stmt::While(one, Box::new(Stmt::Block(body, *l, *l)), *l, *l, *l2)], *l, *l)
            }
            Stmt::For(i, c, st, b, l, l2, l3) => {
                let mut pre = vec![];
                if let Some(i) = i {
                    let was = self.busy();
                    self.effect(i, &mut pre);
                    self.free(&was);
                }
                let mut pc = vec![];
                let c2 = c.as_ref().map(|c| self.val(c, &mut pc));
                let mut ps = vec![];
                if let Some(s) = st {
                    self.effect(s, &mut ps);
                }
                let simple_step = ps.len() <= 1;
                if pc.is_empty() && simple_step || entered(b, false) {
                    let b2 = self.stmt(b);
                    let step = match ps.pop() {
                        Some(Stmt::Expr(x)) if simple_step => Some(x),
                        _ => st.clone(),
                    };
                    let (c3, b3) = (if pc.is_empty() { c2 } else { c.clone() }, Box::new(b2));
                    pre.push(Stmt::For(None, c3, step, b3, *l, *l2, *l3));
                    return block(pre, *l);
                }
                let first = self.temp(&Ty::int(), *l);
                let set_f = |k: i64| set(first.clone(), mk(ExprKind::Const(k), &Ty::int(), *l));
                let b2 = self.stmt(b);
                let mut body = vec![Stmt::If(first.clone(), Box::new(Stmt::Empty(0)), Some(Box::new(Stmt::Block(ps, *l, *l))), *l), set_f(0)];
                body.extend(pc);
                if let Some(c2) = c2 {
                    body.push(Stmt::If(c2, Box::new(Stmt::Empty(0)), Some(Box::new(Stmt::Break(*l))), *l));
                }
                body.push(b2);
                pre.push(set_f(1));
                pre.push(Stmt::While(one, Box::new(Stmt::Block(body, *l, *l)), *l, *l2, *l3));
                Stmt::Block(pre, *l, *l)
            }
            _ => s.clone(),
        }
    }
}

/// The function taken apart.
pub fn split(f: &Func, m: &Model) -> Func {
    let mut s = S { m, temps: vec![], pool: vec![] };
    let body = s.stmt(&f.body);
    let mut locals = f.locals.clone();
    locals.extend(s.temps);
    Func { var: f.var.clone(), params: f.params.clone(), locals, body, line: f.line, open_line: f.open_line, close_line: f.close_line, file: f.file }
}

/// A new run of the file (NOGENCLR).
pub(crate) fn run_reset() {
    INITS.with(|m| m.borrow_mut().clear());
}
