//! Optimized: calls to `#pragma inline` functions with parameters, locals,
//! loops or several returns made in line (NOINLBODY; gold probes m11in,
//! m12in).
//!
//! The arguments are set into new locals on the call's line, the body
//! follows on its own lines, each `return E;` sets a result variable, and
//! the calling statement then reads that. Returns are made into if/else
//! arms, so that no label or jump is needed; a body they can't be put so in
//! (a return inside a loop or a switch) is left a call, as is one with a
//! label, a goto, asm or a static local.

use crate::ast::*;
use crate::opt::{side_effects, strip_casts};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The `{` line of a block made of an inlined body: this and the copy's
/// number.
pub const INL_BLOCK: u32 = 0xE000_0000;
/// A copy's labels until they are numbered: this, and COPY_LABS for each
/// copy before it.
pub const COPY_BASE: u32 = 1_000_000;
pub const COPY_LABS: u32 = 10_000;

/// What is known of a copy.
#[derive(Clone, Default)]
pub struct Copy {
    /// the function copied
    pub from: usize,
    /// its arguments set before it
    pub sets: bool,
    /// its only statement returns from both arms, or a conditional value: a
    /// label more before its own
    pub bump: bool,
    /// labels taken after its own
    pub tail: u32,
    /// returns a conditional value: that one's end label kept
    pub cond: bool,
    /// its value follows it (one return, at its end)
    pub value: bool,
    /// a copy put in for a statement `f();`: the call's line (NOINLCALLN)
    pub bare_line: u32,
    /// its last return taken out as its value (NOINLRET): a label more in
    /// its span (NOCPYSPAN)
    pub ret_tail: bool,
}

thread_local! {
    static NVAR: Cell<u32> = const { Cell::new(0) };
    static COPIES: RefCell<Vec<Copy>> = const { RefCell::new(vec![]) };
    /// a copy's local -> the function's own
    static ORIG: RefCell<std::collections::HashMap<usize, (usize, VarRef)>> = RefCell::new(Default::default());
}

/// The copy's number, from its block's `{` line.
pub fn copy_no(st: u32) -> Option<u32> {
    (INL_BLOCK..INL_BLOCK + 0x0800_0000).contains(&st).then(|| st - INL_BLOCK)
}

pub fn copy_of(s: &Stmt) -> Option<u32> {
    match s {
        Stmt::Block(_, _, st) => copy_no(*st),
        _ => None,
    }
}

pub fn copy(n: u32) -> Copy {
    COPIES.with(|c| c.borrow().get(n as usize).cloned().unwrap_or_default())
}

/// Whether a copy of the function (its var's address) was put in anywhere.
pub fn is_copied(f: usize) -> bool {
    COPIES.with(|c| c.borrow().iter().any(|x| x.from == f))
}

/// The copy's exit label's number.
pub fn copy_base(n: u32) -> u32 {
    COPY_BASE + n * COPY_LABS
}

/// The function and its local that a copy's local stands for.
pub fn orig_local(v: &VarRef) -> Option<(usize, VarRef)> {
    ORIG.with(|m| m.borrow().get(&(Rc::as_ptr(v) as usize)).cloned())
}

fn new_copy(c: Copy) -> u32 {
    COPIES.with(|v| {
        let mut v = v.borrow_mut();
        v.push(c);
        v.len() as u32 - 1
    })
}

/// The copies in the order met.
pub fn copies_in(s: &Stmt, out: &mut Vec<u32>) {
    each_stmt(s, &mut |x| out.extend(copy_of(x)));
}

/// The name of a copy's exit, for a jump to it.
pub fn exit_name(n: u32) -> Rc<str> {
    format!("\u{2}{}", n).into()
}

pub fn exit_no(name: &str) -> Option<u32> {
    name.strip_prefix('\u{2}').and_then(|x| x.parse().ok())
}

/// The returns as sets of `res` and jumps to the exit (a return in a loop or
/// a switch).
fn jumping(s: Stmt, res: Option<&VarRef>, n: u32) -> Option<Stmt> {
    let go = |b: Box<Stmt>| jumping(*b, res, n).map(Box::new);
    Some(match s {
        Stmt::Return(e, l) => {
            let g = Stmt::Goto(exit_name(n), if e.is_none() { l } else { 0 });
            match (e, res) {
                (None, _) => g,
                (Some(e), Some(r)) => Stmt::Block(vec![Stmt::Expr(set_expr(r, e, l)), g], u32::MAX, u32::MAX),
                _ => return None,
            }
        }
        Stmt::Block(v, e, st) => Stmt::Block(v.into_iter().map(|x| jumping(x, res, n)).collect::<Option<Vec<_>>>()?, e, st),
        Stmt::If(c, a, b, l) => Stmt::If(c, go(a)?, match b { Some(b) => Some(go(b)?), None => None }, l),
        Stmt::While(c, b, x, y, z) => Stmt::While(c, go(b)?, x, y, z),
        Stmt::DoWhile(b, c, x, y) => Stmt::DoWhile(go(b)?, c, x, y),
        Stmt::For(i, c, t, b, x, y, z) => Stmt::For(i, c, t, go(b)?, x, y, z),
        Stmt::Switch(e, b, l) => Stmt::Switch(e, go(b)?, l),
        s => s,
    })
}

/// A body put in place of a call with no arguments: a copy.
pub fn as_copy(s: &mut Stmt, from: &VarRef) {
    if std::env::var("NOINLBODY").is_ok() {
        return;
    }
    renumber(s);
    if let Stmt::Block(_, _, st) = s {
        *st = INL_BLOCK + new_copy(Copy { from: Rc::as_ptr(from) as usize, sets: false, bump: false, ..Default::default() });
    }
}

/// A copy put in for a statement `f();`: the call's line (NOINLCALLN).
pub fn set_bare_line(s: &Stmt, line: u32) {
    if let Some(n) = copy_of(s) {
        COPIES.with(|v| v.borrow_mut()[n as usize].bare_line = line);
    }
}

/// A copy of a body with copies in it: those numbered anew.
fn renumber(s: &mut Stmt) {
    let mut map: Vec<(u32, u32)> = vec![];
    fn go(s: &mut Stmt, map: &mut Vec<(u32, u32)>) {
        match s {
            Stmt::Block(v, _, st) => {
                if let Some(n) = copy_no(*st) {
                    let m = new_copy(copy(n));
                    map.push((n, m));
                    *st = INL_BLOCK + m;
                }
                v.iter_mut().for_each(|x| go(x, map));
            }
            Stmt::If(_, a, b, _) => {
                go(a, map);
                if let Some(b) = b {
                    go(b, map);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, map),
            // (its jumps are inside the copy)
            Stmt::Goto(x, _) | Stmt::Label(x, _) => {
                if let Some((_, m)) = exit_no(x).and_then(|n| map.iter().rev().find(|(a, _)| *a == n)) {
                    *x = exit_name(*m);
                }
            }
            _ => {}
        }
    }
    go(s, &mut map);
}

#[derive(Clone)]
struct Cand {
    var: VarRef,
    params: Vec<VarRef>,
    locals: Vec<VarRef>,
    ret: Ty,
    body: Vec<Stmt>,
    close: u32,
}

fn each_stmt(s: &Stmt, f: &mut dyn FnMut(&Stmt)) {
    f(s);
    match s {
        Stmt::Block(v, ..) => v.iter().for_each(|x| each_stmt(x, f)),
        Stmt::If(_, a, b, _) => {
            each_stmt(a, f);
            if let Some(b) = b {
                each_stmt(b, f);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => each_stmt(b, f),
        _ => {}
    }
}

pub(crate) fn has_return(s: &Stmt) -> bool {
    let mut r = false;
    each_stmt(s, &mut |x| r |= matches!(x, Stmt::Return(..)));
    r
}

/// Control never goes past the statement (through returns only).
fn always_returns(s: &Stmt) -> bool {
    match s {
        Stmt::Return(..) => true,
        Stmt::Block(v, ..) => v.iter().any(always_returns),
        Stmt::If(_, a, Some(b), _) => always_returns(a) && always_returns(b),
        _ => false,
    }
}

fn same_ty(x: &Ty, y: &Ty) -> bool {
    let m = Default::default();
    x.size(&m) == y.size(&m) && x.is_signed() == y.is_signed() && x.is_ptr() == y.is_ptr() && x.is_integer() == y.is_integer() && x.is_float() == y.is_float()
}

fn conv(e: Expr, ty: &Ty) -> Expr {
    if same_ty(&e.ty, ty) {
        return e;
    }
    let line = e.line;
    crate::parse::fold_expr(Expr { kind: ExprKind::Cast(Box::new(e), true), ty: ty.unqual(), line })
}

fn var_expr(v: &VarRef, line: u32) -> Expr {
    Expr { kind: ExprKind::Var(v.clone()), ty: v.borrow().ty.clone(), line }
}

fn set_expr(v: &VarRef, e: Expr, line: u32) -> Expr {
    let ty = v.borrow().ty.unqual();
    let r = conv(e, &ty);
    Expr { kind: ExprKind::Assign(None, Box::new(var_expr(v, line)), Box::new(r)), ty, line }
}

/// The statements with each return a set of `res`, what follows a returning
/// arm put in the other one. None: not possible.
fn structured(v: Vec<Stmt>, res: Option<&VarRef>) -> Option<Vec<Stmt>> {
    let mut out = vec![];
    let mut it = v.into_iter();
    while let Some(s) = it.next() {
        if !has_return(&s) {
            out.push(s);
            continue;
        }
        let mut rest: Vec<Stmt> = it.collect();
        match s {
            Stmt::Return(None, l) => {
                out.push(Stmt::Empty(l | 0x4000_0000));
            }
            Stmt::Return(Some(e), l) => out.push(Stmt::Expr(match res {
                Some(r) => set_expr(r, e, l),
                None => return None,
            })),
            Stmt::Block(w, e, st) => {
                if !rest.is_empty() && !always_returns(&Stmt::Block(w.clone(), e, st)) {
                    return None;
                }
                out.push(Stmt::Block(structured(w, res)?, e, st));
            }
            Stmt::If(c, a, b, l) => {
                let ra = always_returns(&a);
                let rb = b.as_deref().map_or(false, always_returns);
                let arm = |s: Stmt| -> Option<Box<Stmt>> {
                    let (w, e, st) = match s {
                        Stmt::Block(w, e, st) => (w, e, st),
                        x => return Some(Box::new(match structured(vec![x], res)? {
                            mut w if w.len() == 1 => w.pop().unwrap(),
                            w => Stmt::Block(w, u32::MAX, u32::MAX),
                        })),
                    };
                    Some(Box::new(Stmt::Block(structured(w, res)?, e, st)))
                };
                let join = |b: Option<Box<Stmt>>, rest: Vec<Stmt>| -> Option<Box<Stmt>> {
                    if rest.is_empty() {
                        return b;
                    }
                    let mut w = vec![];
                    if let Some(b) = b {
                        w.push(*b);
                    }
                    w.extend(rest);
                    Some(Box::new(if w.len() == 1 { w.pop().unwrap() } else { Stmt::Block(w, u32::MAX, u32::MAX) }))
                };
                let (a, b) = if ra && rb {
                    (a, b)
                } else if ra {
                    (a, join(b, std::mem::take(&mut rest)))
                } else if rb {
                    (join(Some(a), std::mem::take(&mut rest))?, b)
                } else if rest.is_empty() {
                    (a, b)
                } else {
                    return None;
                };
                let b = match b {
                    Some(b) => Some(arm(*b)?),
                    None => None,
                };
                out.push(Stmt::If(c, arm(*a)?, b, l));
            }
            _ => return None,
        }
        return Some(out);
    }
    Some(out)
}

fn remap_expr(e: &mut Expr, map: &[(VarRef, Expr)]) {
    crate::opt::walk_mut(e, &mut |x| {
        if let ExprKind::Var(v) = &x.kind {
            if let Some((_, n)) = map.iter().find(|(p, _)| Rc::ptr_eq(p, v)) {
                let line = x.line;
                let q = x.ty.clone();
                *x = n.clone();
                x.line = line;
                if matches!(x.kind, ExprKind::Var(_)) {
                    x.ty = q;
                }
                return true;
            }
        }
        false
    });
}

fn remap_init(i: &mut Init, map: &[(VarRef, Expr)]) {
    match i {
        Init::Expr(e) => remap_expr(e, map),
        Init::List(v) => v.iter_mut().for_each(|x| remap_init(x, map)),
        Init::Str(_) => {}
    }
}

fn remap(s: &mut Stmt, map: &[(VarRef, Expr)]) {
    crate::opt::stmt_exprs_mut(s, &mut |e| remap_expr(e, map));
    fn decls(s: &mut Stmt, map: &[(VarRef, Expr)]) {
        match s {
            Stmt::Decl(v, _) => {
                if let Some((_, Expr { kind: ExprKind::Var(n), .. })) = map.iter().find(|(p, _)| Rc::ptr_eq(p, v)) {
                    *v = n.clone();
                }
            }
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| decls(x, map)),
            Stmt::If(_, a, b, _) => {
                decls(a, map);
                if let Some(b) = b {
                    decls(b, map);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => decls(b, map),
            _ => {}
        }
    }
    decls(s, map);
}

/// The function as a candidate, if its body can be made in line.
fn cand_of(f: &Func) -> Option<Cand> {
    let vb = f.var.borrow();
    let ft = vb.ty.func()?;
    let void = matches!(ft.ret.kind, TyKind::Base(Base::Void));
    if ft.interrupt || ft.variadic || ft.nosavereg || ft.ret.is_struct() {
        return None;
    }
    if f.locals.iter().any(|l| l.borrow().storage == Storage::Static) {
        return None;
    }
    if f.params.iter().any(|p| p.borrow().ty.is_struct()) {
        return None;
    }
    let mut ok = true;
    each_stmt(&f.body, &mut |x| ok &= match x {
        Stmt::Goto(n, _) | Stmt::Label(n, _) => exit_no(n).is_some(),
        Stmt::Asm(..) => false,
        _ => true,
    });
    walk_stmt(&f.body, &mut |e| match &e.kind {
        ExprKind::Builtin(n, _) if n.starts_with("__asm") => ok = false,
        // (one calling itself)
        ExprKind::Var(v) if Rc::ptr_eq(v, &f.var) => ok = false,
        _ => {}
    });
    if !ok {
        return None;
    }
    let body = match &f.body {
        Stmt::Block(v, ..) => v.clone(),
        b => vec![b.clone()],
    };
    // (a value, but not returned on every way out: left a call)
    if !void && !always_returns(&f.body) {
        return None;
    }
    Some(Cand { var: f.var.clone(), params: f.params.clone(), locals: f.locals.clone(), ret: ft.ret.clone(), body, close: f.close_line })
}

/// The parameter read exactly once, and not in a loop.
fn once(body: &[Stmt], p: &VarRef) -> bool {
    let count = |s: &Stmt| {
        let mut n = 0;
        walk_stmt(s, &mut |e| n += matches!(&e.kind, ExprKind::Var(v) if Rc::ptr_eq(v, p)) as u32);
        n
    };
    let mut looped = false;
    body.iter().for_each(|s| each_stmt(s, &mut |x| looped |= matches!(x, Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..)) && count(x) > 0));
    !looped && body.iter().map(count).sum::<u32>() == 1
}

struct Inl<'a> {
    cands: &'a [Cand],
    locals: Vec<VarRef>,
    /// calls made in line
    n: usize,
}

impl Inl<'_> {
    fn cand(&self, e: &Expr) -> Option<&Cand> {
        let ExprKind::Call(g, a) = &e.kind else { return None };
        let ExprKind::Addr(x) = &g.kind else { return None };
        let ExprKind::Var(v) = &x.kind else { return None };
        self.cands.iter().find(|c| Rc::ptr_eq(&c.var, v) && c.params.len() == a.len())
    }

    fn fresh(&mut self, from: &VarRef, name: Option<&str>, ty: Option<&Ty>) -> VarRef {
        let mut v: Var = (*from.borrow()).clone();
        v.id = 0x4800_0000 + NVAR.with(|c| c.replace(c.get() + 1));
        if let Some(n) = name {
            v.name = n.into();
            v.storage = Storage::Auto;
            v.param = false;
            v.global = false;
            v.offset = 0;
            v.init = None;
            v.has_init = false;
            v.used = true;
            v.referenced = true;
        }
        if let Some(t) = ty {
            v.ty = t.unqual();
            v.addr_taken = false;
            v.label = None;
        }
        let v: VarRef = crate::ast::newvar(v);
        self.locals.push(v.clone());
        v
    }

    /// A call that is made whatever the rest of the expression gives, with
    /// nothing else in it having an effect: taken out, its place to be filled.
    fn take<'e>(&self, e: &'e mut Expr) -> Option<&'e mut Expr> {
        if self.cand(e).is_some() {
            return Some(e);
        }
        let holds = |x: &Expr| {
            let mut h = false;
            walk_expr(x, &mut |y| h |= self.cand(y).is_some());
            h
        };
        if !holds(e) {
            return None;
        }
        let mut kids: Vec<&mut Expr> = vec![];
        let mut first_only = false;
        match &mut e.kind {
            ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b) | ExprKind::Comma(a, b) => {
                first_only = true;
                kids.push(a);
                kids.push(b);
            }
            ExprKind::Cond(a, b, c) => {
                first_only = true;
                kids.push(a);
                kids.push(b);
                kids.push(c);
            }
            ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) => {
                kids.push(a);
                kids.push(b);
            }
            ExprKind::Un(_, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Member(x, ..) => kids.push(x),
            ExprKind::Call(g, args) => {
                kids.push(g);
                kids.extend(args.iter_mut());
            }
            _ => return None,
        }
        if first_only {
            return self.take(kids.into_iter().next().unwrap());
        }
        let at = kids.iter().position(|k| holds(k))?;
        // (another operand's only effect a call made in line too, its
        // arguments without any: that one after it (NOINLPAIR; gold probe
        // pa96 ag96_e e1, ext PakUart.c GetPak_Uart `CRC(..) == Calc(..)`))
        let pair = std::env::var("NOINLPAIR").is_err();
        if kids.iter().enumerate().any(|(i, k)| i != at && side_effects(k) && !(pair && i > at && self.only_cands(k))) {
            return None;
        }
        self.take(kids.into_iter().nth(at).unwrap())
    }

    /// Nothing with an effect in `e` but calls made in line whose
    /// arguments have none (NOINLPAIR).
    fn only_cands(&self, e: &Expr) -> bool {
        if self.cand(e).is_some() {
            let ExprKind::Call(_, args) = &e.kind else { return false };
            return args.iter().all(|a| !side_effects(a));
        }
        if matches!(e.kind, ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Call(..) | ExprKind::Builtin(..)) || e.ty.q & (Q_VOLATILE | crate::ast::Q_IO) != 0 {
            return false;
        }
        let mut ok = true;
        crate::ast::walk_children(e, &mut |x| ok &= self.only_cands(x));
        ok
    }

    /// The call's statements; its value's variable.
    fn expand(&mut self, call: &Expr, line: u32) -> Option<(Vec<Stmt>, Option<Expr>)> {
        let c = self.cand(call)?.clone();
        let ExprKind::Call(_, args) = &call.kind else { return None };
        let void = matches!(c.ret.kind, TyKind::Base(Base::Void));
        // (the result's type may be a byte: kept as the function gives it)
        let keep = self.locals.len();
        let res = if void { None } else { Some(self.fresh(&c.var, Some(".inr"), Some(&c.ret))) };
        // (one return, the last statement: its value where the call was
        // (NOINLRET; m11in c2, m13in c4, c7, d2))
        let mut src = c.body.clone();
        let mut tail: Option<(Expr, u32)> = None;
        if !void && std::env::var("NOINLRET").is_err() {
            while matches!(src.last(), Some(Stmt::Empty(_))) {
                src.pop();
            }
            if matches!(src.last(), Some(Stmt::Return(Some(e), _)) if !matches!(&e.kind, ExprKind::Cast(x, _) if matches!(strip_casts(x).kind, ExprKind::Var(_))) && !matches!(strip_casts(e).kind, ExprKind::Cond(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..))) && !src[..src.len() - 1].iter().any(has_return) {
                if let Some(Stmt::Return(Some(e), l)) = src.pop() {
                    tail = Some((conv(e, &c.ret), l));
                }
            }
        }
        let no = new_copy(Copy { from: Rc::as_ptr(&c.var) as usize, sets: false, bump: false, ..Default::default() });
        let mut body = match structured(src.clone(), res.as_ref()) {
            Some(b) => b,
            None => {
                let b = src.clone().into_iter().map(|x| jumping(x, res.as_ref(), no)).collect::<Option<Vec<_>>>();
                let Some(mut b) = b else {
                    self.locals.truncate(keep);
                    return None;
                };
                // (a jump as the last thing: none needed)
                fn trim(v: &mut Vec<Stmt>, no: u32) {
                    let gone = match v.last_mut() {
                        Some(Stmt::Block(w, ..)) => { trim(w, no); false }
                        Some(Stmt::Goto(n, 0)) => exit_no(n) == Some(no),
                        _ => false,
                    };
                    if gone {
                        v.pop();
                    }
                }
                trim(&mut b, no);
                b
            }
        };
        body.iter_mut().for_each(renumber);
        let mut out = vec![];
        let mut sets: Vec<Expr> = vec![];
        let mut map: Vec<(VarRef, Expr)> = vec![];
        for (p, a) in c.params.iter().zip(args) {
            let mut wr = p.borrow().addr_taken || p.borrow().ty.q & Q_VOLATILE != 0;
            for s in &c.body {
                walk_stmt(s, &mut |e| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) = &e.kind {
                    wr |= matches!(&strip_casts(l).kind, ExprKind::Var(v) if Rc::ptr_eq(&v, p));
                });
            }
            let ty = p.borrow().ty.unqual();
            // (a constant: itself where the parameter isn't written)
            if !wr && matches!(strip_casts(a).kind, ExprKind::Const(_)) && ty.is_integer() {
                let k = conv(a.clone(), &ty);
                if matches!(k.kind, ExprKind::Const(_)) {
                    map.push((p.clone(), k));
                    continue;
                }
            }
            // (read once, not in a loop, the argument only of the caller's
            // own variables: read there (NOINLONCE; m12in c2-c4, m13in c3, c4))
            if !wr && std::env::var("NOINLONCE").is_err() && !side_effects(a) && once(&c.body, p) {
                let mut own = matches!(&a.kind, ExprKind::Var(_)) && same_ty(&a.ty, &ty);
                walk_expr(a, &mut |y| match &y.kind {
                    ExprKind::Var(v) => {
                        let b = v.borrow();
                        own &= !b.global && !b.addr_taken && !matches!(b.storage, Storage::Static | Storage::Extern) && !b.ty.is_array() && !b.ty.is_struct();
                    }
                    ExprKind::Deref(_) | ExprKind::Member(..) | ExprKind::Addr(_) => own = false,
                    _ => {}
                });
                if own {
                    map.push((p.clone(), conv(a.clone(), &ty)));
                    continue;
                }
            }
            let nv = self.fresh(p, Some(".inp"), None);
            sets.push(set_expr(&nv, a.clone(), line));
            map.push((p.clone(), var_expr(&nv, line)));
        }
        for l in &c.locals {
            let nv = self.fresh(l, None, None);
            ORIG.with(|m| m.borrow_mut().insert(Rc::as_ptr(&nv) as usize, (Rc::as_ptr(&c.var) as usize, l.clone())));
            map.push((l.clone(), var_expr(&nv, line)));
        }
        for (_, n) in &map {
            if let ExprKind::Var(n) = &n.kind {
                let mut init = n.borrow_mut().init.take();
                if let Some(i) = &mut init {
                    remap_init(i, &map);
                }
                n.borrow_mut().init = init;
            }
        }
        body.iter_mut().for_each(|s| remap(s, &map));
        if void {
            body.push(Stmt::Empty(if body.is_empty() { INLINE_END } else { c.close | INLINE_END }));
        }
        // (constants put in: folded, or to the right of + & | ^ as written there)
        body.iter_mut().for_each(|s| crate::opt::stmt_exprs_mut(s, &mut |e| crate::opt::walk_mut(e, &mut |x| {
            if let ExprKind::Bin(BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor, a, b) = &mut x.kind {
                if matches!(strip_casts(a).kind, ExprKind::Const(_)) && !matches!(strip_casts(b).kind, ExprKind::Const(_)) && same_ty(&a.ty, &b.ty) && x.ty.is_integer() {
                    std::mem::swap(a, b);
                }
            }
            false
        })));
        let real: Vec<&Stmt> = c.body.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect();
        let cond = matches!(real.last(), Some(Stmt::Return(Some(e), _)) if matches!(strip_casts(e).kind, ExprKind::Cond(..)));
        let both = real.len() == 1 && matches!(real[0], Stmt::If(_, _, Some(_), _)) && always_returns(real[0]);
        let mut sw = false;
        c.body.iter().for_each(|s| each_stmt(s, &mut |x| sw |= matches!(x, Stmt::Switch(_, b, _) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) if has_return(b))));
        COPIES.with(|v| {
            let x = &mut v.borrow_mut()[no as usize];
            // (arguments but constants)
            x.sets = args.iter().any(|a| !matches!(strip_casts(a).kind, ExprKind::Const(_)));
            x.bump = cond || both;
            let logic = matches!(real.last(), Some(Stmt::Return(Some(e), _)) if matches!(strip_casts(e).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)));
            x.tail = (both || sw || logic) as u32;
            x.cond = cond;
            x.value = matches!(&tail, Some((e, _)) if !matches!(e.kind, ExprKind::Var(_)));
            x.ret_tail = tail.is_some();
        });
        // (all on one line)
        if let Some(e) = sets.into_iter().reduce(|a, b| { let ty = b.ty.clone(); Expr { kind: ExprKind::Comma(Box::new(a), Box::new(b)), ty, line } }) {
            out.push(Stmt::Expr(e));
        } else if args.iter().any(|a| !matches!(strip_casts(a).kind, ExprKind::Const(_))) {
            // (put in directly: the call's line all the same)
            out.push(Stmt::Empty(line | 0x4000_0000));
        }
        let jumps = { let mut j = false; body.iter().for_each(|s| each_stmt(s, &mut |x| j |= matches!(x, Stmt::Goto(n, _) if exit_no(n) == Some(no)))); j };
        if jumps {
            body.push(Stmt::Label(exit_name(no), 0));
        }
        self.n += 1;
        // (a plain variable: its line, and it)
        if let Some((Expr { kind: ExprKind::Var(_), .. }, l)) = &tail {
            body.push(Stmt::Empty(*l | 0x4000_0000));
        }
        out.push(Stmt::Block(body, c.close, INL_BLOCK + no));
        let val = match tail {
            Some((mut e, l)) => {
                remap_expr(&mut e, &map);
                let ty = e.ty.clone();
                if matches!(e.kind, ExprKind::Var(_)) {
                    return Some((out, Some(e)));
                }
                let k = Expr { kind: ExprKind::Const(l as i64), ty: Ty::int(), line };
                Some(Expr { kind: ExprKind::Builtin("__inl".into(), vec![k, e]), ty, line })
            }
            None => res.map(|r| var_expr(&r, line)),
        };
        Some((out, val))
    }

    /// The statement's calls out of `e`, as statements before it.
    fn pull(&mut self, e: &mut Expr, line: u32, out: &mut Vec<Stmt>) {
        for _ in 0..16 {
            let Some(slot) = self.take(e) else { return };
            let call = slot.clone();
            // (its arguments' own calls first)
            let mut call2 = call.clone();
            if let ExprKind::Call(_, args) = &mut call2.kind {
                for i in 0..args.len() {
                    if args.iter().enumerate().any(|(j, x)| j != i && side_effects(x)) {
                        continue;
                    }
                    let mut a = args[i].clone();
                    self.pull(&mut a, line, out);
                    args[i] = a;
                }
            }
            let got = self.expand(&call2, line);
            let slot = self.take(e).unwrap();
            match got {
                Some((v, Some(r))) => {
                    out.extend(v);
                    *slot = conv(r, &call.ty);
                }
                // (a void one is not an operand)
                _ => {
                    *slot = call2;
                    return;
                }
            }
        }
    }

    fn one(&mut self, s: Stmt) -> Vec<Stmt> {
        let mut out = vec![];
        match s {
            Stmt::Expr(mut e) => {
                let line = e.line;
                if self.cand(&e).is_some() {
                    let mut call = e.clone();
                    if let ExprKind::Call(_, args) = &mut call.kind {
                        for i in 0..args.len() {
                            if args.iter().enumerate().any(|(j, x)| j != i && side_effects(x)) {
                                continue;
                            }
                            let mut a = args[i].clone();
                            self.pull(&mut a, line, &mut out);
                            args[i] = a;
                        }
                    }
                    match self.expand(&call, line) {
                        Some((v, r)) => {
                            out.extend(v);
                            if let Some(e @ Expr { kind: ExprKind::Builtin(..), .. }) = r {
                                if matches!(&e.kind, ExprKind::Builtin(_, a) if side_effects(&a[1])) {
                                    out.push(Stmt::Expr(e));
                                }
                            }
                        }
                        None => out.push(Stmt::Expr(call)),
                    }
                    return out;
                }
                self.pull(&mut e, line, &mut out);
                out.push(Stmt::Expr(e));
            }
            Stmt::Return(Some(mut e), l) => {
                self.pull(&mut e, l, &mut out);
                out.push(Stmt::Return(Some(e), l));
            }
            Stmt::Block(v, e, st) => out.push(Stmt::Block(self.list(v), e, st)),
            Stmt::If(mut c, a, b, l) => {
                self.pull(&mut c, l, &mut out);
                // (`if (a && f(x))`, no else: f's body inside a first if)
                if b.is_none() {
                    if let ExprKind::Bin(BinOp::LAnd, x, y) = &c.kind {
                        let mut h = false;
                        walk_expr(y, &mut |z| h |= self.cand(z).is_some());
                        let n0 = self.n;
                        let mut y = (**y).clone();
                        let mut w = vec![];
                        if h {
                            self.pull(&mut y, l, &mut w);
                        }
                        if self.n > n0 {
                            let a = self.boxed(*a);
                            w.push(Stmt::If(y, a, None, l));
                            out.push(Stmt::If((**x).clone(), Box::new(Stmt::Block(w, u32::MAX, u32::MAX)), None, l));
                            return out;
                        }
                    }
                }
                let a = self.boxed(*a);
                let b = b.map(|b| self.boxed(*b));
                out.push(Stmt::If(c, a, b, l));
            }
            Stmt::Switch(mut c, b, l) => {
                self.pull(&mut c, l, &mut out);
                let b = self.boxed(*b);
                out.push(Stmt::Switch(c, b, l));
            }
            Stmt::While(c, b, x, y, z) => out.push(Stmt::While(c, self.boxed(*b), x, y, z)),
            Stmt::DoWhile(b, c, x, y) => out.push(Stmt::DoWhile(self.boxed(*b), c, x, y)),
            Stmt::For(i, c, st, b, x, y, z) => out.push(Stmt::For(i, c, st, self.boxed(*b), x, y, z)),
            s => out.push(s),
        }
        out
    }

    fn boxed(&mut self, s: Stmt) -> Box<Stmt> {
        let mut v = self.one(s);
        Box::new(if v.len() == 1 { v.pop().unwrap() } else { Stmt::Block(v, u32::MAX, u32::MAX) })
    }

    fn list(&mut self, v: Vec<Stmt>) -> Vec<Stmt> {
        v.into_iter().flat_map(|s| self.one(s)).collect()
    }
}

/// The calls made in line through the file; the functions that can be.
pub fn run(unit: &mut crate::parse::Unit, names: &[String], other: &dyn Fn(&Func) -> bool) -> Vec<VarRef> {
    if std::env::var("NOINLBODY").is_ok() {
        return vec![];
    }
    let named: Vec<usize> = (0..unit.items.len())
        .filter(|&i| matches!(&unit.items[i], TopItem::Func(f) if names.iter().any(|n| **n == *f.var.borrow().name) && !other(f)))
        .collect();
    if named.is_empty() {
        return vec![];
    }
    let mut cands: Vec<Cand> = vec![];
    // the named ones first, each once those it calls are done
    let mut left = named.clone();
    let mut order = vec![];
    while !left.is_empty() {
        let vars: Vec<VarRef> = left.iter().map(|&i| match &unit.items[i] { TopItem::Func(f) => f.var.clone(), _ => unreachable!() }).collect();
        let free = left.iter().position(|&i| {
            let TopItem::Func(f) = &unit.items[i] else { return false };
            let mut dep = false;
            walk_stmt(&f.body, &mut |e| if let ExprKind::Var(v) = &e.kind {
                dep |= !Rc::ptr_eq(v, &f.var) && vars.iter().any(|w| Rc::ptr_eq(v, w));
            });
            !dep
        });
        // (calling each other: none of them)
        let Some(k) = free else { break };
        order.push(left.remove(k));
    }
    let mut work = |i: usize, cands: &[Cand], unit: &mut crate::parse::Unit| {
        let TopItem::Func(f) = &mut unit.items[i] else { return };
        let mut g = Inl { cands, locals: vec![], n: 0 };
        let body = std::mem::replace(&mut f.body, Stmt::Empty(0));
        f.body = match body {
            Stmt::Block(v, e, st) => Stmt::Block(g.list(v), e, st),
            b => b,
        };
        f.locals.extend(g.locals);
    };
    for &i in &order {
        work(i, &cands, unit);
        if let TopItem::Func(f) = &unit.items[i] {
            if let Some(c) = cand_of(f) {
                cands.push(c);
            }
        }
    }
    for i in 0..unit.items.len() {
        if !order.contains(&i) {
            work(i, &cands, unit);
        }
    }
    cands.into_iter().map(|c| c.var).collect()
}
