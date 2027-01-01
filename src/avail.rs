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

/// key's form with variables by number, temporaries by name: the same from
/// one try to the next (NOARSKIP)
fn key_id(e: &Expr) -> String {
    let t = |e: &Expr| format!("{}{}", size(&e.ty), if e.ty.is_signed() { 's' } else { 'u' });
    match &e.kind {
        ExprKind::Var(v) => { let b = v.borrow(); if b.id != 0 { format!("v{}", b.id) } else { format!("t{}", b.name) } }
        ExprKind::Const(x) => format!("c{}", x),
        ExprKind::Cast(x, _) => format!("({}>{})", key_id(x), t(e)),
        ExprKind::Un(o, x) => format!("({:?} {})", o, key_id(x)),
        ExprKind::Bin(o, a, b) => format!("({:?} {} {}{})", o, key_id(a), key_id(b), t(e)),
        ExprKind::Deref(x) => format!("*{}:{}", key_id(x), size(&e.ty)),
        ExprKind::Addr(x) => format!("&{}", key_id(x)),
        ExprKind::Member(x, _, off, _) => format!("{}.{}:{}", key_id(x), off, size(&e.ty)),
        _ => "?".into(),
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
    /// (cse_arith: values left to be worked out again, by first line and
    /// form, and each temporary's (NOARSKIP))
    pub static AR_SKIP: std::cell::RefCell<std::collections::HashSet<(u32, String)>> = std::cell::RefCell::new(Default::default());
    pub static AR_ID: std::cell::RefCell<std::collections::HashMap<VKey, (u32, String)>> = std::cell::RefCell::new(Default::default());
    /// What each temporary stands for.
    static KEPT: std::cell::RefCell<std::collections::HashMap<VKey, Expr>> = std::cell::RefCell::new(Default::default());
    static HOISTED: std::cell::RefCell<std::collections::HashSet<VKey>> = std::cell::RefCell::new(Default::default());
    /// A pointer may point to something volatile: no read through one shared.
    static PTR_VOL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Named local pointers set once, to a global array's element (NOAVGELP).
    static GELP: std::cell::RefCell<Vec<VKey>> = std::cell::RefCell::new(Vec::new());
}

/// (the address of a global array's element, `&g[i]`, `&g[2]`, `g + i`)
fn gel_addr(e: &Expr) -> bool {
    let ga = |x: &Expr| matches!(&strip_casts(x).kind, ExprKind::Var(v) if { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.is_array() });
    let root = |p: &Expr| -> bool {
        let mut p = strip_casts(p);
        while let ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) = &p.kind { p = strip_casts(a); }
        ga(p) || matches!(&p.kind, ExprKind::Addr(x) if ga(x))
    };
    let e = strip_casts(e);
    match &e.kind {
        ExprKind::Addr(x) => {
            let mut y = strip_casts(x);
            while let ExprKind::Member(z, _, _, None) = &y.kind { y = strip_casts(z); }
            matches!(&y.kind, ExprKind::Deref(p) if root(p))
        }
        ExprKind::Bin(BinOp::Add | BinOp::Sub, ..) => root(e),
        _ => false,
    }
}

/// (the named local pointer a read is through, if any)
fn base_var(e: &Expr) -> Option<VKey> {
    match &e.kind {
        ExprKind::Member(b, ..) => base_var(b),
        ExprKind::Deref(p) => {
            let mut p = strip_casts(p);
            while let ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) = &p.kind { p = strip_casts(a); }
            match &p.kind { ExprKind::Var(v) => Some(vkey(v)), _ => None }
        }
        _ => None,
    }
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
    // (not through a named local pointer set only once, to a global
    // array's element: gold reads it again (NOAVGELP; gold probes pa59
    // ag59_m m6, m7, ag59_o o2, o3, o6, ag59_p p2, ext tcp.c tcp_send))
    if let Some(k) = base_var(x) { if GELP.with(|m| m.borrow().contains(&k)) { return false; } }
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
                // (a plain scalar global by its name, not volatile: only
                // what is read of it changed; a member of another global
                // struct is kept over it; only a constant stored, not a
                // value read (corpus af.c rds_pi_received reads a union's
                // member again after storing it to a global) (NOAVSTGV;
                // gold probes pa70 ag70_c c2, c5-c8, pa67 ag67_b b7))
                Some(o) if std::env::var("NOAVSTGV").is_err() && matches!(&x.kind, ExprKind::Assign(None, _, r) if matches!(strip_casts(r).kind, ExprKind::Const(_))) && !vol(&l.ty) && l.ty.q & Q_IO == 0 && matches!(&strip_casts(l).kind, ExprKind::Var(v) if { let b = v.borrow(); !b.ty.is_array() && !b.ty.is_struct() && b.ty.q & (Q_VOLATILE | Q_IO) == 0 && (b.ty.is_integer() || b.ty.is_ptr()) }) => k.objs.push(o),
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

/// (NOAVGELP's pointers, for the function's body)
pub fn gelp_load(body: &Stmt) {
    GELP.with(|m| m.borrow_mut().clear());
    if std::env::var("NOAVGELP").is_err() {
        let mut defs: std::collections::HashMap<VKey, (usize, bool, VarRef)> = Default::default();
        crate::opt::each_expr(body, &mut |e| walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Assign(op, l, r) => if let ExprKind::Var(v) = &strip_casts(l).kind { let d = defs.entry(vkey(v)).or_insert((0, true, v.clone())); d.0 += 1; d.1 &= op.is_none() && gel_addr(r); },
            ExprKind::IncDec(_, _, l) => if let ExprKind::Var(v) = &strip_casts(l).kind { let d = defs.entry(vkey(v)).or_insert((0, true, v.clone())); d.0 += 1; d.1 = false; },
            _ => {}
        }));
        let g: Vec<VKey> = defs.into_iter().filter(|(_, (n, ok, v))| { let b = v.borrow(); *n == 1 && *ok && !b.global && !b.param && !b.addr_taken && b.ty.is_ptr() && !b.name.starts_with('.') && !matches!(b.storage, Storage::Extern | Storage::Static) && !b.has_init }).map(|(k, _)| k).collect();
        GELP.with(|m| *m.borrow_mut() = g);
    }
}

/// (one of them)
pub fn gelp_has(k: VKey) -> bool {
    GELP.with(|m| m.borrow().contains(&k))
}

pub fn cse_avail(body: &mut Stmt) -> Vec<VarRef> {
    KEPT.with(|m| m.borrow_mut().clear());
    HOISTED.with(|m| m.borrow_mut().clear());
    if std::env::var("NOAVAIL").is_ok() {
        return vec![];
    }
    gelp_load(body);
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

/// -O 1 and up: a value worked out from local variables and parameters
/// alone (no address of one taken, none volatile) and constants, by + - *
/// & | ^ << >> ~ and casts, met again in a later statement, a test's arm or
/// a later call's argument, its variables not written between: kept in a
/// temporary from the first (NOARCSE; gold probes pa31 ag31_b f1-f6,
/// ag31_c c2-c8, c11, c12, c15, c16, ag31_e e2, e8, e10, e12, e14-e16; the
/// same as the temporary written out, ag31_d).  Not where the first is a
/// plain store's whole right side (gold carries it in A or reads the
/// store back, c1, c13, e1, e3, e13), nor twice in one statement (e4),
/// nor anything with a global in it (e11), nor into a loop from outside
/// it (gold hoists, e7), nor inside an address.
pub fn cse_arith(body: &mut Stmt) -> Vec<VarRef> {
    if std::env::var("NOARCSE").is_ok() {
        return vec![];
    }
    struct Occ { at: *mut Expr, uses: Vec<*mut Expr>, vars: Vec<VKey>, region: usize, bad: bool, hoist: bool, holder: Option<Expr> }
    type St = BTreeMap<String, usize>;
    struct A { occs: Vec<Occ>, regions: Vec<*mut Expr>, holder: Option<(*const Expr, Expr)> }
    fn leaf_ok(e: &Expr) -> (bool, bool) {
        // (all parts allowed, some operation in it)
        let mut ok = true;
        let mut op = false;
        let mut var = false;
        walk_expr(e, &mut |x| {
            // (a pointer only as a variable, cast to an integer)
            let pv = matches!(&x.kind, ExprKind::Var(_)) && x.ty.is_ptr() && size(&x.ty) == 4 && !x.ty.pointee().map_or(false, |t| t.is_func());
            if !x.ty.is_integer() && !pv || if pv { x.ty.q & (Q_VOLATILE | Q_IO) != 0 } else { vol(&x.ty) } { ok = false; return; }
            match &x.kind {
                ExprKind::Var(v) => {
                    let b = v.borrow();
                    var = true;
                    ok &= own_local(v) && (if pv { b.ty.q & (Q_VOLATILE | Q_IO) == 0 } else { !vol(&b.ty) }) && (b.ty.is_integer() || pv) && !b.name.starts_with('.');
                }
                ExprKind::Const(_) | ExprKind::Cast(..) => {}
                ExprKind::Un(UnOp::Neg | UnOp::Not, _) => op = true,
                ExprKind::Bin(o, ..) => {
                    op = true;
                    ok &= matches!(o, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl | BinOp::Shr | BinOp::And | BinOp::Or | BinOp::Xor);
                }
                _ => ok = false,
            }
        });
        (ok && var, op)
    }
    fn acand(e: &Expr) -> bool {
        if !e.ty.is_integer() || !matches!(size(&e.ty), 1 | 2 | 4) || vol(&e.ty) {
            return false;
        }
        if !matches!(&e.kind, ExprKind::Bin(..) | ExprKind::Un(..) | ExprKind::Cast(..)) {
            return false;
        }
        // (not `~v`, `-v`: ext CAN.c onCANTransmit_0, `t = R; R &= ~t;
        // b &= ~t;` gold gives t no home, ~t a register)
        if let ExprKind::Un(_, x) = &strip_casts(e).kind {
            if matches!(&strip_casts(x).kind, ExprKind::Var(_)) { return false; }
        }
        let (ok, op) = leaf_ok(e);
        if std::env::var("DBGARC").is_ok() { eprintln!("ARC {} ok={} op={}", crate::opt::sx(e), ok, op); }
        ok && op
    }
    fn kills(e: &Expr, out: &mut Vec<VKey>) {
        walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => {
                if let ExprKind::Var(v) = &strip_casts(l).kind { out.push(vkey(v)); }
            }
            _ => {}
        });
    }
    impl A {
        fn drop(&self, st: &mut St, e: &Expr, r: usize) {
            let mut k = vec![];
            kills(e, &mut k);
            // (a held value's own store: not a change of it)
            st.retain(|_, o| self.occs[*o].holder.is_some() && self.occs[*o].region == r || !self.occs[*o].vars.iter().any(|v| k.contains(v)));
        }
        fn visit(&mut self, e: &mut Expr, r: usize, st: &mut St, top: bool, hz: bool) {
            if acand(e) {
                let k = key(e);
                if let Some(&o) = st.get(&k) {
                    if self.occs[o].region == r { self.occs[o].bad = true; }
                    self.occs[o].uses.push(e as *mut Expr);
                    return;
                }
                // (a store's whole right side: kept as met, never set from)
                // (but a statement storing it to a local: that local read
                // again for it while neither changes (NOARHOLD; gold probe
                // pa67 ag67_w w1, w3-w6, ag58_d d4))
                let mut vars = vec![];
                walk_expr(e, &mut |x| if let ExprKind::Var(v) = &x.kind { vars.push(vkey(v)); });
                let sk = AR_SKIP.with(|m| { let m = m.borrow(); !m.is_empty() && m.contains(&(e.line, key_id(e))) });
                let holder = if top && self.holder.as_ref().map_or(false, |h| std::ptr::eq(h.0, e as *const Expr)) { self.holder.take().map(|h| h.1) } else { None };
                if let Some(ExprKind::Var(v)) = holder.as_ref().map(|h| &h.kind) { vars.push(vkey(v)); }
                self.occs.push(Occ { at: e as *mut Expr, uses: vec![], vars, region: r, bad: top && holder.is_none() || sk, hoist: hz, holder });
                st.insert(k, self.occs.len() - 1);
            }
            let e_root = std::ptr::eq(self.regions[r] as *const Expr, e as *const Expr);
            match &mut e.kind {
                ExprKind::Cast(x, _) => self.visit(x, r, st, top, hz),
                ExprKind::Un(UnOp::Neg | UnOp::Not, x) => self.visit(x, r, st, false, hz),
                ExprKind::Bin(o, a, b) if !e.ty.is_ptr() && !matches!(o, BinOp::LAnd | BinOp::LOr) && !a.ty.is_ptr() && !b.ty.is_ptr() => {
                    // (a product's operands set ahead of the statement)
                    let h = hz || matches!(o, BinOp::Mul);
                    self.visit(a, r, st, false, h);
                    self.visit(b, r, st, false, h);
                }
                // (the right of a store, a compound one's as an operand)
                ExprKind::Assign(op, l, rr) => {
                    let t = op.is_none();
                    let root = e_root;
                    self.holder = None;
                    if t && root && std::env::var("NOARHOLD").is_err() && crate::opt::OPT_LEVEL.with(|x| x.get()) >= 1 {
                        if let ExprKind::Var(v) = &l.kind {
                            let b = v.borrow();
                            // (not a value read from the local itself, nor one
                            // with a store, step or call inside: wrong code
                            // before, volgen 73140 `r = (r & 255) + (1 << n);
                            // r &= 8191;` twice, the second taken as r)
                            let lk = vkey(v);
                            let mut own = false;
                            walk_expr(rr, &mut |x| match &x.kind {
                                ExprKind::Var(w) if vkey(w) == lk => own = true,
                                ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Call(..) => own = true,
                                _ => {}
                            });
                            if !own && own_local(v) && b.ty.is_integer() && !vol(&b.ty) && !b.name.starts_with('.') && size(&b.ty) == size(&rr.ty) && b.ty.is_signed() == rr.ty.is_signed() {
                                drop(b);
                                self.holder = Some((&**rr as *const Expr, (**l).clone()));
                            }
                        }
                    }
                    self.visit(rr, r, st, t, hz);
                    self.holder = None;
                }
                ExprKind::Call(_, args) => {
                    // (an argument's: ahead of the statement)
                    for a in args.iter_mut() { self.visit(a, r, st, false, true); }
                }
                _ => {}
            }
        }
        fn expr(&mut self, e: &mut Expr, st: &mut St, top: bool) {
            let r = self.regions.len();
            self.regions.push(e as *mut Expr);
            self.visit(e, r, st, top, false);
            self.drop(st, e, r);
        }
        fn stmt(&mut self, s: &mut Stmt, st: &mut St) {
            // (a case label inside: reached past what came before it)
            let entry = !matches!(s, Stmt::Switch(..)) && has_entry(s);
            self.stmt_in(s, st);
            if entry { st.clear(); }
        }
        fn stmt_in(&mut self, s: &mut Stmt, st: &mut St) {
            match s {
                Stmt::Expr(e) => self.expr(e, st, false),
                Stmt::Block(v, ..) => v.iter_mut().for_each(|x| self.stmt(x, st)),
                Stmt::If(..) => {
                    let mut k = vec![];
                    walk_stmt(s, &mut |e| kills(e, &mut k));
                    let Stmt::If(c, a, b, _) = s else { unreachable!() };
                    self.expr(c, st, false);
                    let mut t = st.clone();
                    self.stmt(a, &mut t);
                    if let Some(b) = b { let mut f = st.clone(); self.stmt(b, &mut f); }
                    st.retain(|_, o| !self.occs[*o].vars.iter().any(|v| k.contains(v)));
                }
                Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) => {
                    if let Stmt::For(Some(i), ..) = s { self.expr(i, st, false); }
                    let mut inner = St::default();
                    match s {
                        Stmt::While(c, b, ..) => { self.expr(c, &mut inner, false); self.stmt(b, &mut inner); }
                        Stmt::DoWhile(b, ..) => self.stmt(b, &mut inner),
                        Stmt::For(_, c, _, b, ..) => { if let Some(c) = c { self.expr(c, &mut inner, false); } self.stmt(b, &mut inner); }
                        Stmt::Switch(e, b, _) => { self.expr(e, st, false); self.stmt(b, &mut inner); }
                        _ => unreachable!(),
                    }
                    self.kill_all_written(s, st);
                }
                Stmt::Case(..) | Stmt::Default(_) | Stmt::Label(..) | Stmt::Asm(..) | Stmt::Decl(..) => st.clear(),
                Stmt::Break(_) | Stmt::Continue(_) | Stmt::Goto(..) => st.clear(),
                Stmt::Return(..) => st.clear(),
                Stmt::Empty(_) => {}
            }
        }
        fn kill_all_written(&self, s: &Stmt, st: &mut St) {
            let mut k = vec![];
            walk_stmt(s, &mut |e| kills(e, &mut k));
            st.retain(|_, o| !self.occs[*o].vars.iter().any(|v| k.contains(v)));
        }
    }
    fn has_entry(s: &Stmt) -> bool {
        match s {
            Stmt::Case(..) | Stmt::Default(_) | Stmt::Label(..) => true,
            Stmt::Block(v, ..) => v.iter().any(has_entry),
            Stmt::If(_, a, b, _) => has_entry(a) || b.as_ref().map_or(false, |b| has_entry(b)),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => has_entry(b),
            // (a switch's own cases are its body's)
            Stmt::Switch(_, b, _) => { fn lab(s: &Stmt) -> bool { match s { Stmt::Label(..) => true, Stmt::Block(v, ..) => v.iter().any(lab), Stmt::If(_, a, b, _) => lab(a) || b.as_ref().map_or(false, |b| lab(b)), Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => lab(b), _ => false } } lab(b) }
            _ => false,
        }
    }
    // (no goto in the function: a label reached from anywhere)
    fn has_goto(s: &Stmt) -> bool {
        match s {
            Stmt::Goto(..) | Stmt::Label(..) => true,
            Stmt::Block(v, ..) => v.iter().any(has_goto),
            Stmt::If(_, a, b, _) => has_goto(a) || b.as_ref().map_or(false, |b| has_goto(b)),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => has_goto(b),
            _ => false,
        }
    }
    fn top_stmts(s: &mut Stmt, a: &mut A, st: &mut St) {
        if has_goto(s) { return; }
        a.stmt(s, st);
    }
    let mut a = A { occs: vec![], regions: vec![], holder: None };
    let mut st = St::default();
    top_stmts(body, &mut a, &mut st);
    let mut out = vec![];
    let mut wraps: Vec<(usize, Expr)> = vec![];
    for o in a.occs.iter().filter(|o| !o.uses.is_empty() && !o.bad) {
        if let Some(h) = &o.holder {
            // SAFETY: as below
            unsafe {
                for &u in &o.uses {
                    let (uty, ul) = ((*u).ty.clone(), (*u).line);
                    *u = Expr { kind: h.kind.clone(), ty: uty, line: ul };
                }
            }
            continue;
        }
        // (set ahead: not past a write of its variables in the statement)
        if o.hoist {
            let mut k = vec![];
            kills(unsafe { &*a.regions[o.region] }, &mut k);
            if o.vars.iter().any(|v| k.contains(v)) { continue; }
        }
        // SAFETY: as cse_avail's: each place a node of `body` found once; a
        // use's parts were not recorded, a set keeps its children's boxes
        unsafe {
            let (ty, line) = ((*o.at).ty.unqual(), (*o.at).line);
            let mut t = atemp(&ty);
            if let ExprKind::Var(v) = &t.kind {
                v.borrow_mut().name = ".ar".into();
                AR_ID.with(|m| m.borrow_mut().insert(vkey(v), (line, key_id(&*o.at))));
                out.push(v.clone());
            }
            t.line = line;
            for &u in &o.uses {
                let (uty, ul) = ((*u).ty.clone(), (*u).line);
                *u = Expr { kind: t.kind.clone(), ty: uty, line: ul };
            }
            let x = std::mem::replace(&mut *o.at, t.clone());
            let set = Expr { kind: ExprKind::Assign(None, Box::new(t), Box::new(x)), ty: ty.clone(), line };
            if o.hoist { wraps.push((o.region, set)); } else { *o.at = set; }
        }
    }
    // (sets ahead of a statement: one found inside another's set first)
    for (r, set) in wraps {
        unsafe {
            let root = a.regions[r];
            let (ty, line) = ((*root).ty.clone(), (*root).line);
            let e = std::mem::replace(&mut *root, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
            *root = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(e)), ty, line };
        }
    }
    if std::env::var("DBGAR").is_ok() && !out.is_empty() { crate::opt::st_dump(body, 0); }
    out
}
