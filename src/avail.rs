//! -O 1 and up: a word or long read through memory (a member or element of
//! a global, or anything through a pointer), read again where the first
//! read is sure to have come before with no store or call between, kept in
//! a temporary from the first read (NOAVAIL).  Learnt from the original's
//! output (FLOAT-NOTES.md, "A word read again"; gold probes m21a-m21c):
//! `if (p->v) b(p->v);` sets RW0 from the test.  Over ifs, `&&`, `||`,
//! `?:`, switches and into loops' bodies from their tests; not a byte, a
//! bit field or a global by its own name, and not a value first read
//! within a loop after that loop.

use crate::ast::*;
use crate::opt::{atemp, strip_casts, vkey, VKey};
use std::collections::BTreeMap;

struct Occ {
    at: *mut Expr,
    /// the named object read, not through a pointer
    root: Option<VKey>,
    uses: Vec<*mut Expr>,
    vars: Vec<VKey>,
    /// the expression it was read in
    region: usize,
    /// read again in that expression: set before it
    hoist: bool,
}

type State = Option<BTreeMap<String, usize>>;

#[derive(Default)]
struct Av {
    occs: Vec<Occ>,
    regions: Vec<*mut Expr>,
    /// states at the breaks out of the loops and switches around
    brk: Vec<Vec<State>>,
    /// the switches' states at their heads
    sw: Vec<State>,
    dflt: Vec<bool>,
}

fn size(t: &Ty) -> u32 {
    t.size(&Model::default())
}

fn key(e: &Expr) -> String {
    let t = |e: &Expr| format!("{}{}", size(&e.ty), if e.ty.is_signed() { 's' } else { 'u' });
    match &e.kind {
        ExprKind::Var(v) => format!("v{:p}", std::rc::Rc::as_ptr(v)),
        ExprKind::Const(x) => format!("c{}", x),
        ExprKind::Cast(x, _) => format!("({}>{})", key(x), t(e)),
        ExprKind::Un(o, x) => format!("({:?} {})", o, key(x)),
        ExprKind::Bin(o, a, b) => format!("({:?} {} {}{})", o, key(a), key(b), t(e)),
        ExprKind::Deref(x) => format!("*{}:{}", key(x), size(&e.ty)),
        ExprKind::Addr(x) => format!("&{}", key(x)),
        ExprKind::Member(x, _, off, _) => format!("{}.{}:{}", key(x), off, size(&e.ty)),
        _ => format!("?{:p}", e as *const Expr),
    }
}

fn vol(t: &Ty) -> bool {
    t.q & (Q_VOLATILE | Q_IO | Q_FAR) != 0
}

/// An address worked out without effects or volatile reads.
fn pure(e: &Expr) -> bool {
    let mut ok = true;
    walk_expr(e, &mut |x| {
        ok &= !vol(&x.ty)
            && match &x.kind {
                ExprKind::Var(v) => !vol(&v.borrow().ty),
                ExprKind::Const(_) | ExprKind::Cast(..) | ExprKind::Addr(_) | ExprKind::Member(..) => true,
                ExprKind::Deref(p) => p.ty.pointee().map_or(true, |t| !vol(t)),
                ExprKind::Un(o, _) => !matches!(o, UnOp::LNot),
                ExprKind::Bin(o, ..) => matches!(o, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl | BinOp::Shr | BinOp::And | BinOp::Or | BinOp::Xor),
                _ => false,
            }
    });
    ok
}

/// The object under a member or element is in memory, not the frame.
fn in_memory(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Member(b, ..) => in_memory(b),
        ExprKind::Var(v) => { let b = v.borrow(); b.global || matches!(b.storage, Storage::Extern | Storage::Static) }
        ExprKind::Deref(p) => {
            let mut frame = false;
            let mut p = strip_casts(p);
            loop {
                match &p.kind {
                    ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) => p = strip_casts(a),
                    ExprKind::Addr(x) => { frame = !in_memory(x); break; }
                    _ => break,
                }
            }
            !frame
        }
        _ => false,
    }
}

thread_local! {
    /// What each temporary stands for.
    static KEPT: std::cell::RefCell<std::collections::HashMap<VKey, Expr>> = std::cell::RefCell::new(Default::default());
    static HOISTED: std::cell::RefCell<std::collections::HashSet<VKey>> = std::cell::RefCell::new(Default::default());
    /// A pointer may point to something volatile: no read through one shared.
    static PTR_VOL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A temporary set where its value was first read (not one set ahead of a
/// statement reading it twice).
pub fn kept_var(v: &VarRef) -> bool {
    KEPT.with(|m| m.borrow().contains_key(&vkey(v))) && !HOISTED.with(|m| m.borrow().contains(&vkey(v)))
}

/// A value kept by `cse_avail` is in it.
pub fn kept_in(e: &Expr) -> bool {
    KEPT.with(|m| {
        let m = m.borrow();
        let mut hit = false;
        if !m.is_empty() {
            walk_expr(e, &mut |x| hit |= matches!(&x.kind, ExprKind::Var(v) if m.contains_key(&vkey(v))));
        }
        hit
    })
}

/// The expression as it was before.
pub fn restored(e: &Expr) -> Expr {
    fn go(x: &mut Expr, m: &std::collections::HashMap<VKey, Expr>) {
        let kept = |e: &Expr| if let ExprKind::Var(v) = &e.kind { m.get(&vkey(v)).cloned() } else { None };
        let r = match &x.kind {
            ExprKind::Var(_) => kept(x),
            ExprKind::Assign(None, l, _) => kept(l),
            ExprKind::Comma(a, b) if matches!(&a.kind, ExprKind::Assign(None, l, _) if kept(l).is_some()) => Some((**b).clone()),
            _ => None,
        };
        if let Some(mut r) = r {
            go(&mut r, m);
            *x = r;
            return;
        }
        match &mut x.kind {
            ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => { go(a, m); go(b, m); }
            ExprKind::Un(_, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) | ExprKind::IncDec(_, _, a) => go(a, m),
            ExprKind::Cond(a, b, c) => { go(a, m); go(b, m); go(c, m); }
            ExprKind::Call(f, v) => { go(f, m); v.iter_mut().for_each(|a| go(a, m)); }
            _ => {}
        }
    }
    let mut x = e.clone();
    KEPT.with(|m| go(&mut x, &m.borrow()));
    x
}

/// An object with something volatile in it.
fn vol_in(t: &Ty, d: usize) -> bool {
    t.q & (Q_VOLATILE | Q_IO) != 0 || d < 8 && match &t.kind {
        TyKind::Array(x, _) => vol_in(x, d),
        TyKind::Tag(g) => g.borrow().members.iter().any(|m| vol_in(&m.ty, d + 1)),
        _ => false,
    }
}

/// A file declaring a volatile object other than a static one, where a
/// function names an object that is not (or a string): any pointer may point
/// to it, so what is read through one is read again (NOPTRVOL; gold probes:
/// the same with the volatile object last, unused, a member's or an
/// element's; not for a volatile object alone).
pub fn file_vol(unit: &crate::parse::Unit) {
    let vol = unit.globals.iter().any(|g| { let b = g.borrow(); !b.ty.is_func() && b.storage != Storage::Static && b.storage != Storage::Typedef && vol_in(&b.ty, 0) });
    let mut named = false;
    for it in &unit.items {
        if let TopItem::Func(f) = it {
            crate::opt::each_expr(&f.body, &mut |e| walk_expr(e, &mut |x| named |= match &x.kind {
                ExprKind::Str(_) => true,
                ExprKind::Var(v) => { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && !b.ty.is_func() && !vol_in(&b.ty, 0) }
                _ => false,
            }));
        }
    }
    PTR_VOL.with(|c| c.set(vol && named && std::env::var("NOPTRVOL").is_err()));
}

/// Read by a pointer's value, not from an object named.
pub fn by_pointer(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Member(b, ..) => by_pointer(b),
        ExprKind::Var(_) => false,
        ExprKind::Deref(p) => {
            let mut p = strip_casts(p);
            loop {
                match &p.kind {
                    ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) => p = strip_casts(a),
                    ExprKind::Addr(x) => return by_pointer(x),
                    _ => return true,
                }
            }
        }
        _ => true,
    }
}

/// (PTR_VOL: what is read through a pointer may be a volatile object's)
pub fn ptr_vol() -> bool {
    PTR_VOL.with(|c| c.get())
}

fn cand(x: &Expr) -> bool {
    if PTR_VOL.with(|c| c.get()) && by_pointer(x) { return false; }
    match &x.kind {
        ExprKind::Member(_, _, _, None) | ExprKind::Deref(_) => {}
        _ => return false,
    }
    let word = x.ty.is_integer() && matches!(size(&x.ty), 2 | 4) || x.ty.is_ptr() && size(&x.ty) == 2 && !x.ty.pointee().map_or(false, |t| t.is_func());
    word && !x.ty.is_array() && pure(x) && in_memory(x)
}

/// Calls and stores in an expression.
fn effects(e: &Expr) -> usize {
    let mut n = 0;
    walk_expr(e, &mut |x| n += matches!(x.kind, ExprKind::Call(..) | ExprKind::Builtin(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) as usize);
    n
}

/// What a statement's stores and calls change: everything in memory, or
/// local variables alone.
#[derive(Default)]
struct Kill {
    all: bool,
    vars: Vec<VKey>,
    /// named global objects stored to, not through a pointer (NOAVOBJ)
    objs: Vec<VKey>,
}

/// The named object `e` is part of, read not through a pointer: a global
/// or static by its name, its member or its element.
fn obj_root(e: &Expr) -> Option<VKey> {
    match &e.kind {
        ExprKind::Member(b, ..) => obj_root(b),
        ExprKind::Var(v) => {
            let b = v.borrow();
            (b.global || matches!(b.storage, Storage::Extern | Storage::Static)).then(|| vkey(v))
        }
        ExprKind::Deref(p) => {
            let mut p = strip_casts(p);
            loop {
                match &p.kind {
                    ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) => p = strip_casts(a),
                    ExprKind::Addr(x) => return obj_root(x),
                    ExprKind::Var(v) if v.borrow().ty.is_array() => return obj_root(p),
                    _ => return None,
                }
            }
        }
        _ => None,
    }
}

/// A local no pointer reaches.
fn own_local(v: &VarRef) -> bool {
    let b = v.borrow();
    !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) && !b.addr_taken
}

fn kill_expr(e: &Expr, k: &mut Kill) {
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Call(..) | ExprKind::Builtin(..) => k.all = true,
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => match &strip_casts(l).kind {
            ExprKind::Var(v) if own_local(v) => k.vars.push(vkey(v)),
            // (a named global's part, not volatile: only what is read of
            // that object, or through a pointer, changed (NOAVOBJ; ext
            // tftps.c tftps_sendack, gold probe gl7))
            _ => match obj_root(strip_casts(l)) {
                // (only a byte stored into an array's element: corpus af.c
                // rds_pi_received and kernel.c key_poll read again after
                // stores to bit fields, words and a union's member)
                Some(o) if std::env::var("NOAVOBJ").is_err() && !vol(&l.ty) && l.ty.q & Q_IO == 0 && size(&l.ty) == 1 && matches!(&strip_casts(l).kind, ExprKind::Deref(_)) && !matches!(&strip_casts(l).kind, ExprKind::Member(..)) => k.objs.push(o),
                _ => k.all = true,
            },
        },
        _ => {}
    });
}

fn kill_stmt(s: &Stmt, k: &mut Kill) {
    fn opaque(s: &Stmt) -> bool {
        match s {
            Stmt::Asm(..) | Stmt::Label(..) | Stmt::Decl(..) => true,
            Stmt::Block(v, ..) => v.iter().any(opaque),
            Stmt::If(_, a, b, _) => opaque(a) || b.as_ref().map_or(false, |b| opaque(b)),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => opaque(b),
            _ => false,
        }
    }
    k.all |= opaque(s);
    walk_stmt(s, &mut |e| kill_expr(e, k));
}

impl Av {
    fn drop(&self, st: &mut State, k: &Kill) {
        if let Some(m) = st {
            if k.all { m.clear(); } else { m.retain(|_, o| !self.occs[*o].vars.iter().any(|v| k.vars.contains(v)) && (k.objs.is_empty() || self.occs[*o].root.map_or(false, |r| !k.objs.contains(&r)))); }
        }
    }

    fn join(a: State, b: State) -> State {
        match (a, b) {
            (None, x) | (x, None) => x,
            (Some(mut a), Some(b)) => { a.retain(|k, o| b.get(k) == Some(o)); Some(a) }
        }
    }

    /// The reads of a value.
    fn visit(&mut self, e: &mut Expr, r: usize, st: &mut State) {
        if cand(e) {
            let Some(m) = st else { return };
            let k = key(e);
            if let Some(&o) = m.get(&k) {
                let at = e as *mut Expr;
                self.occs[o].uses.push(at);
                if self.occs[o].region == r { self.occs[o].hoist = true; }
                return;
            }
            self.visit_lv(e, r, st);
            let mut vars = vec![];
            walk_expr(e, &mut |x| if let ExprKind::Var(v) = &x.kind { vars.push(vkey(v)); });
            // (only a member of a global struct by its name: corpus af.c
            // rds_pi_received, kernel.c key_poll read their globals again)
            let root = if matches!(&e.kind, ExprKind::Member(b, ..) if matches!(&b.kind, ExprKind::Var(_))) { obj_root(e) } else { None };
            self.occs.push(Occ { at: e as *mut Expr, root, uses: vec![], vars, region: r, hoist: false });
            if let Some(m) = st { m.insert(k, self.occs.len() - 1); }
            return;
        }
        match &mut e.kind {
            ExprKind::Member(..) | ExprKind::Deref(_) => self.visit_lv(e, r, st),
            ExprKind::Addr(x) => self.visit_lv(x, r, st),
            ExprKind::Cast(x, _) | ExprKind::Un(_, x) => self.visit(x, r, st),
            // (conditional parts: read or not, left alone)
            ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Cond(..) => {}
            ExprKind::Bin(_, a, b) => {
                self.visit(a, r, st);
                self.visit(b, r, st);
            }
            _ => {}
        }
    }

    /// The reads of an lvalue's address.
    fn visit_lv(&mut self, e: &mut Expr, r: usize, st: &mut State) {
        match &mut e.kind {
            ExprKind::Member(b, ..) => self.visit_lv(b, r, st),
            ExprKind::Deref(p) => self.visit(p, r, st),
            _ => {}
        }
    }

    fn region(&mut self, e: &mut Expr) -> usize {
        self.regions.push(e as *mut Expr);
        self.regions.len() - 1
    }

    /// A test: the states where it holds and where it does not.
    fn cond(&mut self, e: &mut Expr, mut st: State) -> (State, State) {
        match &mut e.kind {
            ExprKind::Bin(BinOp::LAnd, a, b) => {
                let (t, f) = self.cond(a, st);
                let (t, f2) = self.cond(b, t);
                (t, Av::join(f, f2))
            }
            ExprKind::Bin(BinOp::LOr, a, b) => {
                let (t, f) = self.cond(a, st);
                let (t2, f) = self.cond(b, f);
                (Av::join(t, t2), f)
            }
            ExprKind::Un(UnOp::LNot, a) => {
                let (t, f) = self.cond(a, st);
                (f, t)
            }
            _ => {
                self.expr(e, &mut st);
                (st.clone(), st)
            }
        }
    }

    /// A whole expression: its reads, then its stores and calls.
    fn expr(&mut self, e: &mut Expr, st: &mut State) {
        if let ExprKind::Comma(a, b) = &mut e.kind {
            self.expr(a, st);
            self.expr(b, st);
            return;
        }
        let mut k = Kill::default();
        kill_expr(e, &mut k);
        let n = effects(e);
        let r = self.region(e);
        match &mut e.kind {
            _ if n == 0 => match &mut e.kind {
                ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) => { let (t, f) = self.cond(e, st.take()); *st = Av::join(t, f); }
                ExprKind::Cond(c, a, b) => {
                    let (mut t, mut f) = self.cond(c, st.take());
                    self.expr(a, &mut t);
                    self.expr(b, &mut f);
                    *st = Av::join(t, f);
                }
                _ => self.visit(e, r, st),
            },
            ExprKind::Assign(_, l, rr) if n == 1 => {
                let mut x = &mut **rr;
                while matches!(&x.kind, ExprKind::Cast(y, _) if matches!(y.kind, ExprKind::Cond(..) | ExprKind::Cast(..))) {
                    let ExprKind::Cast(y, _) = &mut x.kind else { unreachable!() };
                    x = y;
                }
                if matches!(x.kind, ExprKind::Cond(..)) {
                    if matches!(strip_casts(l).kind, ExprKind::Var(_)) { self.expr(x, st); }
                } else {
                    self.visit(rr, r, st);
                    self.visit_lv(l, r, st);
                }
            }
            ExprKind::IncDec(_, _, l) if n == 1 => self.visit_lv(l, r, st),
            ExprKind::Call(_, args) if n == 1 => args.iter_mut().for_each(|a| self.visit(a, r, st)),
            ExprKind::Assign(None, _, rr) if n == 2 => {
                let x = crate::opt::strip_casts_mut_pub(rr);
                if let ExprKind::Call(_, args) = &mut x.kind { args.iter_mut().for_each(|a| self.visit(a, r, st)); }
            }
            _ => {}
        }
        self.drop(st, &k);
    }

    /// The state a loop's parts may count on: nothing the loop changes.
    fn loop_entry(&self, s: &Stmt, st: &mut State) {
        let mut k = Kill::default();
        kill_stmt(s, &mut k);
        self.drop(st, &k);
    }

    fn stmt(&mut self, s: &mut Stmt, st: &mut State) {
        match s {
            Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) => {
                if let Stmt::For(Some(i), ..) = s { self.expr(i, st); }
                self.loop_entry(s, st);
                self.brk.push(vec![]);
                let inn = st.clone();
                match s {
                    Stmt::While(c, b, ..) => {
                        let (mut t, _) = self.cond(c, inn);
                        self.stmt(b, &mut t);
                    }
                    Stmt::DoWhile(b, c, ..) => {
                        let mut x = inn.clone();
                        self.stmt(b, &mut x);
                        let cont = has_cont(b);
                        self.cond(c, if cont { inn } else { x });
                    }
                    Stmt::For(_, c, step, b, ..) => {
                        let mut t = match c { Some(c) => self.cond(c, inn.clone()).0, None => inn.clone() };
                        self.stmt(b, &mut t);
                        if let Some(p) = step { let mut x = if has_cont(b) { inn } else { t }; self.expr(p, &mut x); }
                    }
                    _ => unreachable!(),
                }
                self.brk.pop();
            }
            Stmt::Expr(e) => self.expr(e, st),
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| self.stmt(x, st)),
            Stmt::If(c, a, b, _) => {
                let (mut t, mut f) = self.cond(c, st.take());
                self.stmt(a, &mut t);
                if let Some(b) = b { self.stmt(b, &mut f); }
                *st = Av::join(t, f);
            }
            Stmt::Switch(e, b, _) => {
                self.expr(e, st);
                self.sw.push(st.clone());
                self.dflt.push(false);
                self.brk.push(vec![]);
                let mut x = None;
                self.stmt(b, &mut x);
                for y in self.brk.pop().unwrap() { x = Av::join(x, y); }
                let h = self.sw.pop().unwrap();
                *st = if self.dflt.pop().unwrap() { x } else { Av::join(x, h) };
            }
            Stmt::Case(..) | Stmt::Default(_) => {
                if matches!(s, Stmt::Default(_)) { if let Some(d) = self.dflt.last_mut() { *d = true; } }
                let h = self.sw.last().cloned().flatten();
                *st = Av::join(st.take(), Some(h.unwrap_or_default()));
            }
            Stmt::Break(_) => { let x = st.take(); if let Some(b) = self.brk.last_mut() { b.push(x); } }
            Stmt::Return(e, _) => {
                if let Some(e) = e { self.expr(e, st); }
                *st = None;
            }
            Stmt::Continue(_) | Stmt::Goto(..) => *st = None,
            Stmt::Label(..) | Stmt::Asm(..) | Stmt::Decl(..) => *st = Some(Default::default()),
            Stmt::Empty(_) => {}
        }
    }
}

fn has_cont(s: &Stmt) -> bool {
    match s {
        Stmt::Continue(_) => true,
        Stmt::Block(v, ..) => v.iter().any(has_cont),
        Stmt::If(_, a, b, _) => has_cont(a) || b.as_ref().map_or(false, |b| has_cont(b)),
        Stmt::Switch(_, b, _) => has_cont(b),
        _ => false,
    }
}

fn set_var(e: &Expr) -> ExprKind {
    match &e.kind { ExprKind::Assign(None, l, _) => l.kind.clone(), _ => ExprKind::Const(0) }
}

pub fn cse_avail(body: &mut Stmt) -> Vec<VarRef> {
    KEPT.with(|m| m.borrow_mut().clear());
    HOISTED.with(|m| m.borrow_mut().clear());
    if std::env::var("NOAVAIL").is_ok() {
        return vec![];
    }
    let mut a = Av::default();
    let mut st = Some(Default::default());
    a.stmt(body, &mut st);
    let mut out = vec![];
    let mut wraps: Vec<(usize, Expr)> = vec![];
    for o in a.occs.iter().filter(|o| !o.uses.is_empty()) {
        // SAFETY: every place is a node of `body` found once, nothing moved
        // since: a node replaced keeps its children's boxes, and a read
        // replaced by the temporary had none of its parts recorded
        unsafe {
            let (ty, line) = ((*o.at).ty.unqual(), (*o.at).line);
            let mut t = atemp(&ty);
            if let ExprKind::Var(v) = &t.kind {
                v.borrow_mut().name = ".ct".into();
                out.push(v.clone());
            }
            t.line = line;
            for &u in &o.uses {
                let (uty, ul) = ((*u).ty.clone(), (*u).line);
                *u = Expr { kind: t.kind.clone(), ty: uty, line: ul };
            }
            let x = std::mem::replace(&mut *o.at, t.clone());
            if let ExprKind::Var(v) = &t.kind { KEPT.with(|m| m.borrow_mut().insert(vkey(v), x.clone())); }
            let set = Expr { kind: ExprKind::Assign(None, Box::new(t), Box::new(x)), ty: ty.clone(), line };
            if o.hoist { if let ExprKind::Var(v) = &set_var(&set) { HOISTED.with(|m| m.borrow_mut().insert(vkey(v))); } wraps.push((o.region, set)); } else { *o.at = set; }
        }
    }
    for (r, set) in wraps.into_iter().rev() {
        unsafe {
            let root = a.regions[r];
            let (ty, line) = ((*root).ty.clone(), (*root).line);
            let e = std::mem::replace(&mut *root, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
            *root = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(e)), ty, line };
        }
    }
    if std::env::var("DBGAV").is_ok() && !out.is_empty() { crate::opt::st_dump(body, 0); }
    out
}
