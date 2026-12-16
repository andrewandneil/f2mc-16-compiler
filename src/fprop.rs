//! -O 1 and up: a float or double local's known constant read in its
//! place along the way the code runs, into `if` and `switch` bodies and
//! loops that do not set it, and past an `if` neither of whose arms sets
//! it; a store left with no read is then dropped (dead_flocals).  Learnt
//! from the original's output (FLOAT-NOTES.md, "Constants carried into
//! branches"; probes l70e e1-e14, wc8 p2, p3; fuzz seed 1021 at -O 4,
//! where `x0 = 53.0` was read in an `if`'s arm and `(53.0 * gs.d) * b`
//! reordered as `(b * 53.0) * gs.d`, so the value differed).
//!
//! What the original does at a join is plain: a local set in either arm
//! of an `if` is not known after it, even when both arms set the same
//! constant (e7, e8, e9); one set anywhere in a loop is not known in it
//! (e5).  Straight-line copies are dcopy_prop's: a constant is read in
//! place here only where that pass leaves it.
//!
//! A child module of `codegen`, as float.rs is.

use super::*;
use std::collections::HashMap;

type VK = *const std::cell::RefCell<crate::ast::Var>;

fn key(e: &Expr) -> Option<VK> {
    match &e.kind {
        ExprKind::Var(v) => Some(std::rc::Rc::as_ptr(v)),
        _ => None,
    }
}

/// Whether e writes k.
fn writes(e: &Expr, k: VK) -> bool {
    let mut w = false;
    crate::ast::walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => w |= key(l) == Some(k),
        _ => {}
    });
    w
}

/// Whether s writes k anywhere (a declaration of it too).
fn s_writes(s: &Stmt, k: VK) -> bool {
    let mut w = false;
    crate::opt::each_expr(s, &mut |e| w |= writes(e, k));
    fn decl(s: &Stmt, k: VK) -> bool {
        match s {
            Stmt::Decl(d, _) => std::rc::Rc::as_ptr(d) == k,
            Stmt::Block(v, ..) => v.iter().any(|x| decl(x, k)),
            Stmt::If(_, a, b, _) => decl(a, k) || b.as_deref().map_or(false, |b| decl(b, k)),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => decl(b, k),
            _ => false,
        }
    }
    w || decl(s, k)
}

fn has_labels(s: &Stmt) -> bool {
    match s {
        Stmt::Label(..) | Stmt::Goto(..) => true,
        Stmt::Block(v, ..) => v.iter().any(has_labels),
        Stmt::If(_, a, b, _) => has_labels(a) || b.as_deref().map_or(false, has_labels),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => has_labels(b),
        _ => false,
    }
}

struct P {
    cands: Vec<VK>,
    /// locals with a read replaced
    touched: std::cell::RefCell<Vec<VK>>,
    /// a read replaced in the expression at hand
    hit: std::cell::Cell<bool>,
}

impl P {
    /// The reads of known locals in e replaced; a write in e other than
    /// e's own top store: that local left alone in e.
    fn subst(&self, e: &mut Expr, env: &HashMap<VK, Expr>) {
        self.hit.set(false);
        self.subst1(e, env);
        if self.hit.get() {
            refold(e);
        }
    }

    fn subst1(&self, e: &mut Expr, env: &HashMap<VK, Expr>) {
        for (k, src) in env {
            match &mut e.kind {
                ExprKind::Assign(_, l, r) if key(l) == Some(*k) => {
                    if !writes(r, *k) {
                        crate::opt::walk_mut(r, &mut |x| self.sub(x, *k, src));
                    }
                }
                _ => {
                    if !writes(e, *k) {
                        crate::opt::walk_mut(e, &mut |x| self.sub(x, *k, src));
                    }
                }
            }
        }
    }

    fn sub(&self, x: &mut Expr, k: VK, src: &Expr) -> bool {
        let r = float::subst_read(x, k, src);
        if r && !self.touched.borrow().contains(&k) {
            self.touched.borrow_mut().push(k);
        }
        if r {
            self.hit.set(true);
        }
        r
    }

    /// What e leaves known.
    fn update(&self, e: &Expr, env: &mut HashMap<VK, Expr>) {
        for k in &self.cands {
            if writes(e, *k) {
                env.remove(k);
            }
        }
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if let Some(k) = key(l) {
                if self.cands.contains(&k) && float::dconst_bits(r).is_some() {
                    env.insert(k, (**r).clone());
                }
            }
        }
    }

    fn kill(&self, s: &Stmt, env: &mut HashMap<VK, Expr>) {
        env.retain(|k, _| !s_writes(s, *k));
    }

    fn stmt(&self, s: &mut Stmt, env: &mut HashMap<VK, Expr>) {
        match s {
            Stmt::Expr(e) => {
                self.subst(e, env);
                self.update(e, env);
            }
            Stmt::Return(Some(e), _) => self.subst(e, env),
            Stmt::Decl(v, _) => {
                let k = std::rc::Rc::as_ptr(v);
                let init = match &mut v.borrow_mut().init {
                    Some(crate::ast::Init::Expr(e)) => {
                        self.subst(e, env);
                        Some(e.clone())
                    }
                    _ => None,
                };
                env.remove(&k);
                if let Some(e) = init {
                    if self.cands.contains(&k) && float::dconst_bits(&e).is_some() {
                        env.insert(k, e);
                    }
                }
            }
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| self.stmt(x, env)),
            Stmt::If(c, a, b, _) => {
                self.subst(c, env);
                let mut ea = env.clone();
                self.stmt(a, &mut ea);
                if let Some(b) = b {
                    let mut eb = env.clone();
                    self.stmt(b, &mut eb);
                    self.kill(b, env);
                }
                self.kill(a, env);
            }
            Stmt::While(..) | Stmt::DoWhile(..) => {
                self.kill(s, env);
                match s {
                    Stmt::While(c, b, ..) => {
                        self.subst(c, env);
                        let mut eb = env.clone();
                        self.stmt(b, &mut eb);
                    }
                    Stmt::DoWhile(b, c, ..) => {
                        let mut eb = env.clone();
                        self.stmt(b, &mut eb);
                        self.subst(c, env);
                    }
                    _ => unreachable!(),
                }
            }
            Stmt::For(..) => {
                if let Stmt::For(Some(i), ..) = s {
                    self.subst(i, env);
                    let i = i.clone();
                    self.update(&i, env);
                }
                let mut loop_env = env.clone();
                if let Stmt::For(_, c, st, b, ..) = s {
                    loop_env.retain(|k, _| !s_writes(b, *k) && !c.as_ref().map_or(false, |x| writes(x, *k)) && !st.as_ref().map_or(false, |x| writes(x, *k)));
                    if let Some(c) = c {
                        self.subst(c, &loop_env);
                    }
                    if let Some(st) = st {
                        self.subst(st, &loop_env);
                    }
                    let mut eb = loop_env.clone();
                    self.stmt(b, &mut eb);
                }
                *env = loop_env;
            }
            Stmt::Switch(c, b, _) => {
                self.subst(c, env);
                let w: Vec<VK> = env.keys().copied().filter(|k| s_writes(b, *k)).collect();
                for k in w {
                    env.remove(&k);
                }
                let entry = env.clone();
                self.switch_body(b, &entry);
            }
            _ => {}
        }
    }

    /// A switch's body: at each case label, what was known on entering.
    fn switch_body(&self, b: &mut Stmt, entry: &HashMap<VK, Expr>) {
        match b {
            Stmt::Block(v, ..) => {
                let mut env = entry.clone();
                for x in v.iter_mut() {
                    if matches!(x, Stmt::Case(..) | Stmt::Default(..)) {
                        env = entry.clone();
                    }
                    self.stmt(x, &mut env);
                }
            }
            _ => {
                let mut env = entry.clone();
                self.stmt(b, &mut env);
            }
        }
    }
}

/// The locals with a read replaced.
pub(super) fn run(body: &mut Stmt, locals: &[VarRef]) -> Vec<VK> {
    float::set_vanished(vec![]);
    if std::env::var("NOFPROP").is_ok() || has_labels(body) {
        return vec![];
    }
    let cands: Vec<VK> = locals
        .iter()
        .filter(|l| {
            let b = l.borrow();
            b.ty.is_float() && !b.addr_taken && !b.param && b.ty.q & crate::ast::Q_VOLATILE == 0 && b.storage == crate::ast::Storage::Auto && !b.name.starts_with('.')
        })
        .map(std::rc::Rc::as_ptr)
        .collect();
    if cands.is_empty() {
        return vec![];
    }
    let p = P { cands, touched: Default::default(), hit: Default::default() };
    let mut env = HashMap::new();
    p.stmt(body, &mut env);
    if std::env::var("NOFPROPDEAD").is_err() {
        dead(body, &p.cands);
    }
    p.touched.into_inner()
}

fn reads(e: &Expr, k: VK) -> bool {
    let mut r = false;
    crate::ast::walk_expr(e, &mut |x| r |= key(x) == Some(k));
    // (a store's own target is not a read)
    if let ExprKind::Assign(None, l, rhs) = &e.kind {
        if key(l) == Some(k) {
            let mut r2 = false;
            crate::ast::walk_expr(rhs, &mut |x| r2 |= key(x) == Some(k));
            return r2;
        }
    }
    r
}

fn s_reads(s: &Stmt, k: VK) -> bool {
    let mut r = false;
    crate::opt::each_expr(s, &mut |e| r |= reads(e, k));
    r
}

/// A constant store to a candidate whose next store in its list comes
/// before any read: dropped (probe l70e e6: `x0 = 53.0` read once, in
/// place, then `x0 = gd[3] * b`).
fn dead(s: &mut Stmt, cands: &[VK]) {
    match s {
        Stmt::Block(v, ..) => {
            let mut i = 0;
            while i < v.len() {
                let target = match &v[i] {
                    Stmt::Decl(d, _) => {
                        let k = std::rc::Rc::as_ptr(d);
                        let c = matches!(&d.borrow().init, Some(crate::ast::Init::Expr(e)) if float::dconst_bits(e).is_some());
                        (c && cands.contains(&k)).then_some(k)
                    }
                    Stmt::Expr(e) => match &e.kind {
                        ExprKind::Assign(None, l, r) if float::dconst_bits(r).is_some() => key(l).filter(|k| cands.contains(k)),
                        _ => None,
                    },
                    _ => None,
                };
                let mut gone = false;
                if let Some(k) = target {
                    for x in &v[i + 1..] {
                        // (an `if` or a loop between: kept (probe l72e e3
                        // at -O 1))
                        if s_reads(x, k) || !matches!(x, Stmt::Expr(_) | Stmt::Decl(..) | Stmt::Empty(_)) && std::env::var("NOFDEADCF").is_err() {
                            break;
                        }
                        if let Stmt::Expr(e) = x {
                            if matches!(&e.kind, ExprKind::Assign(None, l, _) if key(l) == Some(k)) {
                                gone = true;
                                break;
                            }
                        }
                        if s_writes(x, k) {
                            break;
                        }
                    }
                }
                if gone {
                    match &v[i] {
                        Stmt::Decl(d, _) => float::mark_dead_decl(d),
                        Stmt::Expr(e) => {
                            let line = e.line;
                            v[i] = Stmt::Empty(line | 0x4000_0000);
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            v.iter_mut().for_each(|x| dead(x, cands));
        }
        Stmt::If(_, a, b, _) => {
            dead(a, cands);
            if let Some(b) = b {
                dead(b, cands);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => dead(b, cands),
        _ => {}
    }
}

// ------------------------------------------------------------ dead stores
//
// A store to a float or double local that nothing reads before the next
// store or the end, its value pure: dropped, again until none is left
// (probes l70z z3, z7, z9, z10 at -O 1 and -O 4). A value with a call in
// it stays (z4: `x0 = g1(b)` dead, the result still stored). Below -O 3 a
// constant stays (z3: `x0 = 53.0`, read only by a dead store, kept at -O
// 1 and -O 2). Loops and switches: a local read anywhere in one is live
// all through it.

use std::collections::HashSet;

fn pure(e: &Expr) -> bool {
    let mut p = e.ty.q & crate::ast::Q_VOLATILE == 0;
    crate::ast::walk_expr(e, &mut |x| p &= !matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) && x.ty.q & crate::ast::Q_VOLATILE == 0);
    p
}

struct D<'a> {
    cands: &'a [VK],
    keep_k: bool,
    changed: bool,
    /// the locals never read as written
    early: bool,
    /// live sets a break or a continue jumps with
    jumps: Vec<HashSet<VK>>,
}

/// The one call a value is made from, the rest pure (conversions,
/// arithmetic with pure operands).
fn call_only(e: &Expr) -> Option<&Expr> {
    if e.ty.q & crate::ast::Q_VOLATILE != 0 {
        return None;
    }
    match &e.kind {
        ExprKind::Call(_, args) if args.iter().all(pure) => Some(e),
        ExprKind::Cast(x, _) | ExprKind::Un(_, x) => call_only(x),
        ExprKind::Bin(op, a, b) if !matches!(op, BinOp::LAnd | BinOp::LOr | BinOp::Div | BinOp::Mod) || e.ty.is_float() && matches!(op, BinOp::Div) => {
            if pure(a) {
                call_only(b)
            } else if pure(b) {
                call_only(a)
            } else {
                None
            }
        }
        _ => None,
    }
}

impl D<'_> {
    fn add_reads(&self, e: &Expr, live: &mut HashSet<VK>) {
        crate::ast::walk_expr(e, &mut |x| {
            if let Some(k) = key(x) {
                if self.cands.contains(&k) {
                    live.insert(k);
                }
            }
        });
    }

    /// Reads of a store's own right side only (its target not read).
    fn expr(&self, e: &Expr, live: &mut HashSet<VK>) {
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if let Some(k) = key(l) {
                live.remove(&k);
                self.add_reads(r, live);
                return;
            }
        }
        self.add_reads(e, live);
    }

    fn all_reads(&self, s: &Stmt) -> HashSet<VK> {
        let mut l = HashSet::new();
        crate::opt::each_expr(s, &mut |e| self.add_reads(e, &mut l));
        l
    }

    fn removable(&self, k: VK, r: &Expr, live: &HashSet<VK>) -> bool {
        self.cands.contains(&k) && !live.contains(&k) && pure(r) && !(self.keep_k && float::dconst_bits(r).is_some())
    }

    fn stmt(&mut self, s: &mut Stmt, live: &mut HashSet<VK>) {
        match s {
            Stmt::Expr(e) => {
                if let ExprKind::Assign(None, l, r) = &e.kind {
                    if let Some(k) = key(l) {
                        if self.removable(k, r, live) {
                            let line = e.line;
                            *s = Stmt::Empty(line | 0x4000_0000);
                            self.changed = true;
                            return;
                        }
                        // (a local never read as written, stored a value
                        // made by one call: the call alone, its value's
                        // conversion and arithmetic dropped (NOFDSECALL;
                        // probe l74z2 z1, z2, z5, z6, z8; fuzz seed 1101 f2))
                        // (a local read before too: only a converted or
                        // worked-on value, the call's own stored still
                        // (NOFDSECALLR; fuzz seed 1193 f1; l74z2 z4))
                        let late_ok = |c: &Expr| self.early || !std::ptr::eq(c, &**r) && std::env::var("NOFDSECALLR").is_err();
                        if self.cands.contains(&k) && !live.contains(&k) && std::env::var("NOFDSECALL").is_err() {
                            if let Some(c) = call_only(r).filter(|c| late_ok(c)) {
                                // (named as in RW0 only when the value was
                                // the call's own, unconverted)
                                if std::ptr::eq(c, &**r) {
                                    float::note_call_only(k);
                                }
                                let mut c = c.clone();
                                c.line = e.line;
                                *e = c;
                                self.changed = true;
                                self.add_reads(e, live);
                                return;
                            }
                        }
                    }
                }
                self.expr(e, live);
            }
            Stmt::Return(e, _) => {
                live.clear();
                if let Some(e) = e {
                    self.add_reads(e, live);
                }
            }
            Stmt::Decl(v, _) => {
                let k = std::rc::Rc::as_ptr(v);
                if float::dead_decl(v) {
                    live.remove(&k);
                    return;
                }
                let init = match &v.borrow().init {
                    Some(crate::ast::Init::Expr(e)) => Some(e.clone()),
                    _ => None,
                };
                if let Some(e) = init {
                    if self.removable(k, &e, live) {
                        float::mark_dead_decl(v);
                        self.changed = true;
                        live.remove(&k);
                        return;
                    }
                    live.remove(&k);
                    self.add_reads(&e, live);
                } else {
                    live.remove(&k);
                }
            }
            Stmt::Block(v, ..) => {
                for x in v.iter_mut().rev() {
                    self.stmt(x, live);
                }
            }
            Stmt::If(c, a, b, _) => {
                let mut la = live.clone();
                self.stmt(a, &mut la);
                let mut lb = live.clone();
                if let Some(b) = b {
                    self.stmt(b, &mut lb);
                }
                *live = &la | &lb;
                self.add_reads(c, live);
            }
            Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) => {
                let mut ll: HashSet<VK> = &*live | &self.all_reads(s);
                match s {
                    Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => {
                        self.add_reads(c, &mut ll);
                        self.jumps.push(ll.clone());
                        let mut lb = ll.clone();
                        self.stmt(b, &mut lb);
                        self.jumps.pop();
                        *live = ll;
                    }
                    Stmt::For(i, c, st, b, ..) => {
                        for x in [c, st].into_iter().flatten() {
                            self.add_reads(x, &mut ll);
                        }
                        self.jumps.push(ll.clone());
                        let mut lb = ll.clone();
                        self.stmt(b, &mut lb);
                        self.jumps.pop();
                        *live = ll;
                        if let Some(i) = i {
                            self.expr(i, live);
                        }
                    }
                    _ => unreachable!(),
                }
            }
            Stmt::Switch(c, b, _) => {
                let sl: HashSet<VK> = &*live | &self.all_reads(b);
                self.jumps.push(sl.clone());
                let mut lb = sl.clone();
                self.stmt(b, &mut lb);
                self.jumps.pop();
                *live = sl;
                self.add_reads(c, live);
            }
            Stmt::Case(..) | Stmt::Default(..) => {
                if let Some(j) = self.jumps.last() {
                    live.extend(j.iter().copied());
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) => {
                if let Some(j) = self.jumps.last() {
                    *live = j.clone();
                }
            }
            _ => {}
        }
    }
}

thread_local! {
    static READ0: std::cell::RefCell<Vec<VK>> = const { std::cell::RefCell::new(vec![]) };
}

/// The function's locals read anywhere, as written (before -O 1's passes).
pub(super) fn note_reads(body: &Stmt, locals: &[VarRef]) {
    let v = locals
        .iter()
        .map(std::rc::Rc::as_ptr)
        .filter(|k| {
            let mut r = false;
            crate::opt::each_expr(body, &mut |e| r |= reads(e, *k));
            r
        })
        .collect();
    READ0.with(|r| *r.borrow_mut() = v);
}

/// Dead stores dropped, by level (see above): early, of the locals never
/// read as written; else of the others.
pub(super) fn dse(body: &mut Stmt, locals: &[VarRef], early: bool) {
    if std::env::var("NOFDSE").is_ok() || has_labels(body) {
        return;
    }
    let cands: Vec<VK> = locals
        .iter()
        .filter(|l| {
            let b = l.borrow();
            b.ty.is_float() && !b.addr_taken && !b.param && b.ty.q & crate::ast::Q_VOLATILE == 0 && b.storage == crate::ast::Storage::Auto && !b.name.starts_with('.')
        })
        .map(std::rc::Rc::as_ptr)
        .collect();
    if cands.is_empty() {
        return;
    }
    // (early: the locals never read as written, before the constants were
    // carried (probe l72 a-c, g); late: the others)
    let cands: Vec<VK> = if std::env::var("NOFDSEREAD").is_ok() {
        if early { vec![] } else { cands }
    } else {
        READ0.with(|r| cands.into_iter().filter(|k| r.borrow().contains(k) != early).collect())
    };
    if cands.is_empty() {
        return;
    }
    let lv = crate::opt::OPT_LEVEL.with(|l| l.get());
    let keep_k = lv < 3;
    if lv >= 4 && std::env::var("NOFSELF").is_err() {
        self_fed(body, &cands);
    }
    for _ in 0..8 {
        let mut d = D { cands: &cands, keep_k, changed: false, early, jumps: vec![] };
        let mut live = HashSet::new();
        d.stmt(body, &mut live);
        if !d.changed {
            break;
        }
    }
}

/// -O 4: a local read only by pure stores to itself (`x = x * b` in a
/// loop, never read after): every store dropped (probe l70z z5; kept at
/// -O 3 and below).
fn self_fed(body: &mut Stmt, cands: &[VK]) {
    for &k in cands {
        let mut other = false;
        let mut own = 0usize;
        crate::opt::each_expr(body, &mut |e| {
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if key(l) == Some(k) {
                    if pure(r) {
                        own += 1;
                    } else {
                        other = true;
                    }
                    return;
                }
            }
            other |= reads(e, k) || writes(e, k);
        });
        if other || own == 0 {
            continue;
        }
        drop_stores(body, k);
    }
}

fn drop_stores(s: &mut Stmt, k: VK) {
    match s {
        Stmt::Decl(d, _) if std::rc::Rc::as_ptr(d) == k => {
            let p = matches!(&d.borrow().init, Some(crate::ast::Init::Expr(e)) if pure(e));
            if p {
                float::mark_dead_decl(d);
            }
        }
        Stmt::Expr(e) => {
            if matches!(&e.kind, ExprKind::Assign(None, l, _) if key(l) == Some(k)) {
                let line = e.line;
                *s = Stmt::Empty(line | 0x4000_0000);
            }
        }
        Stmt::Block(v, ..) => v.iter_mut().for_each(|x| drop_stores(x, k)),
        Stmt::If(_, a, b, _) => {
            drop_stores(a, k);
            if let Some(b) = b {
                drop_stores(b, k);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => drop_stores(b, k),
        _ => {}
    }
}

// ------------------------------------------------------------ vanishing
//
// A float or double local never read (`x += e` counts as a store), every
// store pure, none in a loop or a switch, and one at least in an `if`'s
// arm: the local is gone, its declaration with no line and no symbol, the
// stores in a then-arm with no line, those elsewhere with their line; an
// `if` left with no code is dropped, its test unmade (probe l71v v1, v2,
// v3, v8, v10; v4 (a call setting it), v5 (a test with a side effect),
// v6 (a call in the arm) and v9 (in a loop) keep it; l70z z8). From -O 1.

/// Whether every store to k is a plain pure one (a declaration's too).
fn all_pure_stores(body: &Stmt, k: VK) -> bool {
    let mut ok = true;
    crate::opt::each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Assign(op, l, r) if key(l) == Some(k) => ok &= op.is_none() && pure(r),
            ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) if key(l) == Some(k) => ok = false,
            _ => {}
        })
    });
    ok
}

fn store_of(e: &Expr, k: VK) -> bool {
    matches!(&e.kind, ExprKind::Assign(_, l, r) if key(l) == Some(k) && pure(r))
}

/// Whether s's statements, as far as k goes, allow k to vanish: its
/// uses all pure stores; in_if: within an `if`; out: one such seen.
/// A store to k, outside an `if`'s arm, of a value made by one call and
/// converted or computed on: the call, to be kept alone when k vanishes
/// (NOFVANCALL; probe l74z2 z6).
fn conv_call_store(e: &Expr, k: VK) -> Option<Expr> {
    if std::env::var("NOFVANCALL").is_ok() {
        return None;
    }
    let ExprKind::Assign(None, l, r) = &e.kind else { return None };
    if key(l) != Some(k) || reads(r, k) {
        return None;
    }
    let c = call_only(r)?;
    if std::ptr::eq(c, &**r) {
        return None;
    }
    let mut c = c.clone();
    c.line = e.line;
    Some(c)
}

fn vanish_ok(s: &Stmt, k: VK, in_if: bool, seen: &mut bool) -> bool {
    match s {
        Stmt::Expr(e) if !in_if && conv_call_store(e, k).is_some() => true,
        Stmt::Expr(e) => {
            if store_of(e, k) {
                if let ExprKind::Assign(_, _, r) = &e.kind {
                    if reads(r, k) {
                        return false;
                    }
                }
                *seen |= in_if;
                return true;
            }
            !reads(e, k) && !writes(e, k)
        }
        Stmt::Return(Some(e), _) => !reads(e, k),
        Stmt::Decl(d, _) => {
            if std::rc::Rc::as_ptr(d) == k {
                return match &d.borrow().init {
                    None => true,
                    Some(crate::ast::Init::Expr(e)) => pure(e),
                    _ => false,
                };
            }
            match &d.borrow().init {
                Some(crate::ast::Init::Expr(e)) => !reads(e, k),
                _ => true,
            }
        }
        Stmt::Block(v, ..) => v.iter().all(|x| vanish_ok(x, k, in_if, seen)),
        Stmt::If(c, a, b, _) => {
            let mut here = false;
            let ok = !reads(c, k) && !writes(c, k) && vanish_ok(a, k, true, &mut here) && b.as_deref().map_or(true, |b| vanish_ok(b, k, true, &mut here));
            // (a test with a side effect: kept, v5; so is an `if` with
            // other code in it, r4, r6)
            *seen |= here;
            ok && (!here || pure(c) && only_k(a, k) && b.as_deref().map_or(true, |b| only_k(b, k)))
        }
        Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) => !s_reads(s, k) && !s_writes(s, k),
        _ => true,
    }
}

/// Whether s holds nothing but stores to k (in `if`s with pure tests).
fn only_k(s: &Stmt, k: VK) -> bool {
    match s {
        Stmt::Empty(_) => true,
        Stmt::Expr(e) => store_of(e, k),
        Stmt::Block(v, ..) => v.iter().all(|x| only_k(x, k)),
        Stmt::If(c, a, b, _) => pure(c) && only_k(a, k) && b.as_deref().map_or(true, |b| only_k(b, k)),
        _ => false,
    }
}

/// Whether s makes no code: empty, a dropped store, a block of those.
fn no_code(s: &Stmt) -> bool {
    match s {
        Stmt::Empty(_) => true,
        Stmt::Block(v, ..) => v.iter().all(no_code),
        _ => false,
    }
}

fn vanish_in(s: &mut Stmt, k: VK, arm: bool) {
    match s {
        Stmt::Decl(d, _) if std::rc::Rc::as_ptr(d) == k => d.borrow_mut().init = None,
        Stmt::Expr(e) if !arm && conv_call_store(e, k).is_some() => {
            *e = conv_call_store(e, k).unwrap();
        }
        Stmt::Expr(e) if store_of(e, k) => {
            let line = e.line;
            *s = if arm { Stmt::Empty(u32::MAX) } else { Stmt::Empty(line | 0x4000_0000) };
        }
        Stmt::Block(v, ..) => {
            // (a declaration's own store: no line, as the declaration)
            let mut dl = None;
            for x in v.iter_mut() {
                if let Stmt::Decl(d, l) = x {
                    if std::rc::Rc::as_ptr(d) == k {
                        dl = Some(*l);
                    }
                }
                if let Stmt::Expr(e) = x {
                    if dl == Some(e.line) && store_of(e, k) {
                        *x = Stmt::Empty(u32::MAX);
                        dl = None;
                        continue;
                    }
                }
                vanish_in(x, k, arm);
            }
        }
        Stmt::If(c, a, b, _) => {
            vanish_in(a, k, true);
            if let Some(b) = b {
                vanish_in(b, k, true);
            }
            if pure(c) && no_code(a) && b.as_deref().map_or(true, no_code) {
                *s = if_gone(s, false, false);
            }
        }
        _ => {}
    }
}

pub(super) fn vanish(body: &mut Stmt, locals: &[VarRef]) {
    if std::env::var("NOFVANISH").is_ok() || has_labels(body) {
        return;
    }
    let mut gone = vec![];
    for l in locals {
        let ok = {
            let b = l.borrow();
            b.ty.is_float() && !b.addr_taken && !b.param && b.ty.q & crate::ast::Q_VOLATILE == 0 && b.storage == crate::ast::Storage::Auto && !b.name.starts_with('.')
        };
        if !ok {
            continue;
        }
        let k = std::rc::Rc::as_ptr(l);
        let mut seen = false;
        // (or read only under a test known false, its stores pure (probe
        // l74n n6, n7))
        let dead_read = std::env::var("NOFVANDEAD").is_err() && s_reads(body, k) && float::stmt_reads_live(body, k) == Some(0) && all_pure_stores(body, k);
        if !dead_read && (!vanish_ok(body, k, false, &mut seen) || !seen) {
            continue;
        }
        vanish_in(body, k, false);
        gone.push(k);
    }
    float::set_vanished(gone);
}

/// An `if` with no code in its arms, as what is left of it: the labels it
/// takes, its test made for its side effects (with the `if`'s line) unless
/// the local in its arms went too (then no line), a block arm's `}` line,
/// an else arm's lines; a then arm's dropped stores without theirs (probe
/// l71v v4, v5, v1, v2).
fn if_gone(s: &mut Stmt, keep_test: bool, late: bool) -> Stmt {
    let Stmt::If(c, a, b, line) = s else { unreachable!() };
    let mut v = vec![Stmt::Empty(match (b.is_some(), late) {
        (true, false) => float::IF_GONE3,
        (false, false) => float::IF_GONE2,
        (true, true) => float::IF_DROP3,
        (false, true) => float::IF_DROP2,
    })];
    if keep_test {
        if pure(c) {
            v.push(Stmt::Empty(*line | 0x4000_0000));
        } else {
            let mut e = c.clone();
            e.line = *line;
            v.push(Stmt::Expr(e));
        }
    }
    let mut a = std::mem::replace(&mut **a, Stmt::Empty(u32::MAX));
    unline(&mut a);
    v.push(a);
    if let Some(b) = b.take() {
        v.push(*b);
    }
    Stmt::Block(v, u32::MAX, u32::MAX)
}

/// A then arm's dropped stores: no line (a dropped `if`'s own test line
/// kept, probe l72m f1 at -O 3).
fn unline(s: &mut Stmt) {
    match s {
        Stmt::Empty(l) if *l != u32::MAX && *l & 0x4000_0000 != 0 && *l < 0x8000_0000 => *l = u32::MAX,
        Stmt::Block(v, ..) => {
            let skip = matches!(v.first(), Some(Stmt::Empty(l)) if float::if_gone_labels(*l) >= 2) as usize;
            for (i, x) in v.iter_mut().enumerate() {
                if skip == 0 || i != 1 {
                    unline(x);
                }
            }
        }
        _ => {}
    }
}

fn unline_all(s: &mut Stmt) {
    match s {
        Stmt::Empty(l) if *l != u32::MAX && *l & 0x4000_0000 != 0 && *l < 0x8000_0000 => *l = u32::MAX,
        Stmt::Block(v, ..) => v.iter_mut().for_each(unline_all),
        _ => {}
    }
}

/// Whether s holds an `if` dead stores emptied.
fn has_dropped_if(s: &Stmt) -> bool {
    match s {
        Stmt::Empty(l) => *l == float::IF_DROP2 || *l == float::IF_DROP3,
        Stmt::Block(v, ..) => v.iter().any(has_dropped_if),
        _ => false,
    }
}

/// Whether s holds a store fprop dropped.
fn has_dropped(s: &Stmt) -> bool {
    match s {
        Stmt::Empty(l) => *l != u32::MAX && *l & 0x4000_0000 != 0 && *l < 0x8000_0000,
        Stmt::Block(v, ..) => v.iter().any(has_dropped),
        _ => false,
    }
}

/// After the dead stores: an `if` left with no code by them dropped (its
/// test kept for its side effects). late: by stores dead though their
/// local is read (fprop::dse), not by a local never read (dead_flocals).
pub(super) fn drop_dead_ifs(s: &mut Stmt, late: bool) {
    if std::env::var("NOFDEADIF").is_ok() {
        return;
    }
    match s {
        Stmt::Block(v, ..) => v.iter_mut().for_each(|x| drop_dead_ifs(x, late)),
        Stmt::If(_, a, b, _) => {
            drop_dead_ifs(a, late);
            let mut elif = false;
            if let Some(b) = b {
                elif = matches!(&**b, Stmt::If(..));
                drop_dead_ifs(b, late);
                // (`else if` dropped: no line of it left, the else kept
                // (probe l72m f2))
                if elif && late && matches!(&**b, Stmt::Block(v, ..) if matches!(v.first(), Some(Stmt::Empty(l)) if *l == float::IF_DROP2 || *l == float::IF_DROP3)) {
                    unline_all(b);
                } else {
                    elif = false;
                }
            }
            if no_code(a) && b.as_deref().map_or(true, no_code) && (has_dropped(a) || b.as_deref().map_or(false, has_dropped)) {
                *s = if_gone(s, true, late);
            } else if late && !elif && b.as_deref().map_or(false, |b| no_code(b) && has_dropped_if(b)) && std::env::var("NOFELSEGONE").is_err() {
                // (an else arm left with no code by an `if` dropped in it:
                // the `if` made as one with none, its label taken (probe
                // l72 f-i; fuzz seed 1021 f3); one left by a store dropped
                // keeps its arm (c, j))
                let Stmt::If(_, _, b, _) = s else { unreachable!() };
                let mut rest = b.take().unwrap();
                unline(&mut rest);
                let i = std::mem::replace(s, Stmt::Empty(u32::MAX));
                *s = Stmt::Block(vec![i, Stmt::Empty(float::ELSE_GONE), *rest], u32::MAX, u32::MAX);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => drop_dead_ifs(b, late),
        _ => {}
    }
}

/// -O 3 and up: a float or double local's constant store sunk into an
/// `else` as an integer's is (opt::sink_to_else; probe wc8 e7, e8 at -O 4;
/// NOFSINK).
pub(crate) fn fsink_ok(x: &VarRef, r: &Expr) -> bool {
    let b = x.borrow();
    std::env::var("NOFSINK").is_err() && b.ty.is_float() && !b.global && b.storage == crate::ast::Storage::Auto && float::dconst_bits(r).is_some()
}

/// An expression a constant was carried into: what is now constant in it
/// folded, inside out, as the original does (probe l74k k1-k5, k8-k10:
/// `(int)x0`, `x0 * 2.0`, `x0 + 1.0 + b`, `x0 > 3.0`; fuzz seed 1029 f5;
/// NOFREFOLD). Only a node whose operands are all constants.
pub(super) fn refold(e: &mut Expr) {
    if std::env::var("NOFREFOLD").is_ok() {
        return;
    }
    refold1(e);
}

/// Whether e was folded to a constant.
fn refold1(e: &mut Expr) -> bool {
    let mut left = false;
    match &mut e.kind {
        ExprKind::Bin(_, a, b) => {
            left = refold1(a);
            refold1(b);
        }
        ExprKind::Assign(_, _, b) => {
            refold1(b);
        }
        ExprKind::Comma(a, b) => {
            refold1(a);
            refold1(b);
        }
        ExprKind::Cond(a, b, c) => {
            refold1(a);
            refold1(b);
            refold1(c);
        }
        ExprKind::Un(_, x) | ExprKind::Cast(x, _) => {
            refold1(x);
        }
        ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => {
            refold1(x);
        }
        ExprKind::Call(_, args) | ExprKind::Builtin(_, args) => args.iter_mut().for_each(|a| {
            refold1(a);
        }),
        _ => {}
    }
    let k = |x: &Expr| matches!(x.kind, ExprKind::FConst(_) | ExprKind::Const(_));
    let all_k = match &e.kind {
        ExprKind::Bin(op, a, b) => !matches!(op, BinOp::LAnd | BinOp::LOr) && k(a) && k(b) && (a.ty.is_float() || b.ty.is_float()),
        ExprKind::Un(_, x) | ExprKind::Cast(x, _) => matches!(x.kind, ExprKind::FConst(_)) || e.ty.is_float() && k(x),
        _ => false,
    };
    if all_k {
        if let Some(n) = float::fold_float(e) {
            if k(&n) {
                *e = n;
                return true;
            }
        }
    }
    // (a constant folded on the left of + or *: put on the right, as a
    // written one is (k5))
    if left {
        if let Some(n) = float::kswap_pub(e) {
            *e = n;
        }
    }
    false
}

/// -O 1 and up: every expression under an `if`'s arm that a constant test
/// never takes, for cond_temps to give no temporary (probe l74w w1-w4: a
/// float ?: there takes no frame room; fuzz seed 1032 f2; NOFDEADTMP).
pub(super) fn dead_arm_temps(body: &Stmt, marks: &[(*const Expr, usize)], v: &mut [u32]) {
    let mut dead = std::collections::HashSet::new();
    dead_arm_exprs(body, &mut dead);
    if dead.is_empty() {
        return;
    }
    let mut prev = 0;
    for (p, n) in marks {
        if dead.contains(p) {
            for x in &mut v[prev..*n] {
                *x = 0;
            }
        }
        prev = *n;
    }
}

fn dead_arm_exprs(body: &Stmt, out: &mut std::collections::HashSet<*const Expr>) {
    if crate::opt::OPT_LEVEL.with(|l| l.get()) < 1 || std::env::var("NOFDEADTMP").is_ok() {
        return;
    }
    fn kv(c: &Expr) -> Option<bool> {
        match &c.kind {
            ExprKind::Const(v) => Some(*v != 0),
            ExprKind::FConst(v) => Some(*v != 0.0),
            _ => None,
        }
    }
    fn all(s: &Stmt, out: &mut std::collections::HashSet<*const Expr>) {
        crate::ast::walk_stmt(s, &mut |e| {
            out.insert(e as *const Expr);
        });
    }
    fn go(s: &Stmt, out: &mut std::collections::HashSet<*const Expr>) {
        match s {
            Stmt::Block(v, ..) => v.iter().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, _) => {
                match kv(c) {
                    Some(false) => all(a, out),
                    _ => go(a, out),
                }
                if let Some(b) = b {
                    match kv(c) {
                        Some(true) => all(b, out),
                        _ => go(b, out),
                    }
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, out);
}
