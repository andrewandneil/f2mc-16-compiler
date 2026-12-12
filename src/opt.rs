//! The optimizer (-O 1 and above): passes over a function's code.

use crate::ast::*;
use std::rc::Rc;
use crate::codegen::Line;

/// Statement-level rewrites of a function's body.
pub fn optimize(mut body: Stmt) -> Stmt {
    KC_FOLDED.with(|m| m.borrow_mut().clear());
    KC_DEADCASE.with(|m| m.borrow_mut().clear());
    if OPT_LEVEL.with(|l| l.get()) >= 3 && std::env::var("NOIMPL").is_err() {
        stmts(&mut body, &mut implied_elif);
    }
    LEAD_END.with(|m| m.borrow_mut().clear());
    LEAD_DUP.with(|m| m.borrow_mut().clear());
    if OPT_LEVEL.with(|l| l.get()) >= 3 && std::env::var("NOLEADCONJ").is_err() {
        lead_conj(&mut body);
    }
    if OPT_LEVEL.with(|l| l.get()) >= 3 && (std::env::var("NOKNOWNC").is_err() || std::env::var("DBGKC").is_ok()) {
        let mut has_goto = false;
        stmts(&mut body, &mut |s| has_goto |= matches!(s, Stmt::Goto(..) | Stmt::Label(..)));
        if !has_goto {
            KC_ADDR.with(|c| c.set(std::env::var("NOKCADDR").is_err()));
            known_conds(&mut body, &mut Facts::default());
            KC_ADDR.with(|c| c.set(false));
        }
    }
    if OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOSWCONST").is_err() {
        stmts(&mut body, &mut switch_default_only);
    }
    // (a struct read through a pointer, its value unused: only the
    // pointer's step)
    if OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NODISCST").is_err() {
        stmts(&mut body, &mut |s| {
            if let Stmt::Expr(e) = s {
                if let ExprKind::Deref(p) = &e.kind {
                    if e.ty.is_struct() && matches!(p.kind, ExprKind::IncDec(..)) && e.ty.q & Q_VOLATILE == 0 {
                        let line = e.line;
                        let mut x = (**p).clone();
                        x.line = line;
                        *e = x;
                    }
                }
            }
        });
    }
    if OPT_LEVEL.with(|l| l.get()) >= 3 && std::env::var("NOIFDUP").is_err() {
        stmts(&mut body, &mut dup_arms);
    }
    SINK_ORDER.with(|m| m.borrow_mut().clear());
    if OPT_LEVEL.with(|l| l.get()) >= 3 && std::env::var("NOSINKELSE").is_err() {
        stmts(&mut body, &mut sink_to_else);
    }
    stmts(&mut body, &mut |s| {
        if let Stmt::Expr(e) = s {
            chain_const(e);
            // (`x op= 0` with op | ^ + - << >>: x stored as itself)
            if std::env::var("NOOPZERO").is_err() {
                if let ExprKind::Assign(Some(op), l, r) = &e.kind {
                    if matches!(op, BinOp::Or | BinOp::Xor | BinOp::Add | BinOp::Sub | BinOp::Shl | BinOp::Shr) && const_val(r) == Some(0) && l.ty.is_integer() {
                        let mut rv = (**l).clone();
                        rv.line = r.line;
                        e.kind = ExprKind::Assign(None, l.clone(), Box::new(rv));
                    }
                }
            }
        }
    });
    if OPT_LEVEL.with(|l| l.get()) >= 1 && std::env::var("NOSWPRE").is_err() {
        stmts(&mut body, &mut switch_pre);
    }
    if std::env::var("NOIFV").is_err() {
        stmts(&mut body, &mut if_to_value);
    }
    if OPT_LEVEL.with(|l| l.get()) >= 2 && std::env::var("NOSWNE").is_err() {
        switch_excluded(&mut body);
    }
    if std::env::var("NOGCP").is_err() {
        gconst_prop(&mut body);
    }
    if std::env::var("NOGDSE").is_err() {
        global_dse(&mut body);
    }
    if std::env::var("NOULKEEP").is_err() && OPT_LEVEL.with(|l| l.get()) >= 1 {
        stmts(&mut body, &mut long_member_keep);
    }
    if std::env::var("NOCONDT").is_err() {
        LVB.with(|m| m.borrow_mut().clear());
        stmts(&mut body, &mut cond_temp);
    }
    if std::env::var("DBGLH").is_ok() {
        fn walk(s: &Stmt, depth: u32) {
            match s {
                Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) => {
                    each_expr(b, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Bin(BinOp::Mul, a, k) = &x.kind {
                        eprintln!("LH d{} {} * {}", depth, sx(a), sx(k));
                    }));
                    walk(b, depth + 1);
                }
                Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, depth)),
                Stmt::If(_, a, b, _) => { walk(a, depth); if let Some(b) = b { walk(b, depth); } }
                Stmt::Switch(_, b, _) => walk(b, depth),
                _ => {}
            }
        }
        walk(&body, 0);
    }
    if std::env::var("NOLHOIST").is_err() && (OPT_LEVEL.with(|l| l.get()) <= 2 || std::env::var("NOLHO3").is_err() && OPT_LEVEL.with(|l| l.get()) == 3 || ks("lh")) {
        LH_NEST.with(|m| m.borrow_mut().clear());
        LH_AFTCP.with(|m| m.borrow_mut().clear());
        LH_LW.with(|m| m.borrow_mut().clear());
        loop_hoist(&mut body);
    }
    if std::env::var("NOFDEC").is_err() {
        field_dec(&mut body);
    }
    if std::env::var("NOSINKST").is_err() && OPT_LEVEL.with(|l| l.get()) >= 4 {
        sink_store(&mut body);
    }
    if std::env::var("NOCONDTST").is_err() {
        cond_in_test(&mut body);
    }
    if std::env::var("NOCVT").is_err() && (OPT_LEVEL.with(|l| l.get()) < 3 || std::env::var("NOCVTKS").is_err() && KSIZE_ON.with(|c| c.get())) {
        cond_value_temps(&mut body);
    }
    if std::env::var("NOLCONST").is_err() {
        local_const(&mut body);
    }
    if std::env::var("NOSTOPMERGE").is_err() {
        store_op_merge(&mut body);
    }
    let mut uses = std::collections::HashMap::new();
    count_uses(&body, &mut uses);
    SUNK_W.with(|m| m.borrow_mut().clear());
    if std::env::var("NOPATEMP").is_err() {
        addr_temp(&mut body);
    }
    // (stores merged past joins at the end instead: cross_jump)
    if std::env::var("SINK").is_ok() {
        sink_stores(&mut body, &uses, false);
    }
    body
}

/// (a byte of a wider local read through its address: the address put in
/// a variable of its own first, never read)
fn addr_temp(s: &mut Stmt) {
    match s {
        Stmt::Block(v, ..) => {
            let mut k = 0;
            while k < v.len() {
                let mut found: Option<(Expr, u32)> = None;
                if let Stmt::Expr(e) = &v[k] {
                    crate::ast::walk_expr(e, &mut |x| {
                        if found.is_some() {
                            return;
                        }
                        if let ExprKind::Deref(p) = &x.kind {
                            let mut q: &Expr = p;
                            while let ExprKind::Cast(z, _) = &q.kind {
                                q = z;
                            }
                            if let ExprKind::Addr(y) = &q.kind {
                                if let ExprKind::Var(w) = &y.kind {
                                    let b = w.borrow();
                                    if !b.param && !b.global && matches!(b.storage, Storage::Auto) && x.ty.size(&Default::default()) == 1 && b.ty.size(&Default::default()) >= 2 && !b.ty.is_array() && !b.ty.is_struct() && !matches!(p.kind, ExprKind::Addr(_)) {
                                        found = Some((q.clone(), e.line));
                                    }
                                }
                            }
                        }
                    });
                }
                if let Some((a, line)) = found {
                    let mut t = atemp(&a.ty);
                    if let ExprKind::Var(x) = &t.kind {
                        x.borrow_mut().name = ".pa".into();
                    }
                    t.line = line;
                    let set = Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(t), Box::new(a.clone())), ty: a.ty.clone(), line });
                    v.insert(k, set);
                    k += 2;
                    continue;
                }
                addr_temp(&mut v[k]);
                k += 1;
            }
        }
        Stmt::If(_, a, b, _) => {
            addr_temp(a);
            if let Some(b) = b {
                addr_temp(b);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => addr_temp(b),
        _ => {}
    }
}

/// A store to a global overwritten on every way on before anything could
/// read it (a read, a call, a read through a pointer, the function's end):
/// gone.
fn global_dse(body: &mut Stmt) {
    fn is_g(v: &VarRef) -> bool {
        let b = v.borrow();
        !b.ty.is_func() && !b.ty.is_array() && !b.ty.is_struct() && !b.ty.is_float()
            && (b.global || matches!(b.storage, Storage::Extern | Storage::Static))
            && b.ty.q & (Q_VOLATILE | Q_IO) == 0
    }
    // (a store's target: only its address computed)
    fn target(l: &Expr) -> bool {
        match &strip_casts(l).kind {
            ExprKind::Deref(x) => mem_read(x),
            ExprKind::Member(x, ..) => target(x),
            _ => false,
        }
    }
    // (a read through a pointer, or any asm: could read anything)
    fn mem_read(e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Assign(_, l, r) => mem_read(r) || target(l) || matches!(e.kind, ExprKind::Assign(Some(_), ..)) && !matches!(strip_casts(l).kind, ExprKind::Var(_)),
            ExprKind::Deref(x) => !matches!(strip_casts(x).kind, ExprKind::Addr(_)) || mem_read(x),
            ExprKind::Builtin(..) => true,
            _ => {
                let mut r = false;
                match &e.kind {
                    ExprKind::Bin(_, a, b) | ExprKind::Comma(a, b) => r = mem_read(a) || mem_read(b),
                    ExprKind::Cond(a, b, c) => r = mem_read(a) || mem_read(b) || mem_read(c),
                    ExprKind::Un(_, x) | ExprKind::Cast(x, _) | ExprKind::Member(x, ..) | ExprKind::Addr(x) | ExprKind::IncDec(_, _, x) => r = mem_read(x),
                    ExprKind::Call(..) => r = true,
                    _ => {}
                }
                r
            }
        }
    }
    let fl = flow(body);
    let n = fl.nodes.len();
    let mut preds = vec![0usize; n];
    for nd in fl.nodes.iter() {
        for &s in nd.succ.iter() {
            preds[s] += 1;
        }
    }
    let mut gone: std::collections::HashSet<*const Expr> = Default::default();
    for k in 0..n {
        let Some(e) = fl.nodes[k].expr else { continue };
        let e = unsafe { &*e };
        let ExprKind::Assign(None, l, r) = &e.kind else { continue };
        // (a global's bit field: written again, the same field)
        let fld = |l: &Expr| -> Option<(VKey, u32, (u32, u32))> {
            match &strip_casts(l).kind {
                ExprKind::Member(b, _, off, Some(bf)) => match &b.kind {
                    ExprKind::Var(g) if {
                        let x = g.borrow();
                        (x.global || matches!(x.storage, Storage::Extern | Storage::Static)) && x.ty.q & (Q_VOLATILE | Q_IO) == 0 && l.ty.q & Q_VOLATILE == 0
                    } => Some((vkey(g), *off, *bf)),
                    _ => None,
                },
                _ => None,
            }
        };
        let my_fld = if std::env::var("NOGDSEBF").is_err() && OPT_LEVEL.with(|l| l.get()) < 4 { fld(l) } else { None };
        // (a field: only along straight code)
        if my_fld.is_some() {
            let mut j = k;
            let mut ok = false;
            loop {
                let sc = &fl.nodes[j].succ;
                if sc.len() != 1 || preds[sc[0]] != 1 {
                    break;
                }
                j = sc[0];
                let nd = &fl.nodes[j];
                if nd.expr.map_or(false, |x| matches!(&unsafe { &*x }.kind, ExprKind::Assign(None, l2, _) if fld(l2) == my_fld)) {
                    ok = true;
                    break;
                }
            }
            if !ok {
                continue;
            }
        }
        let gk = match (&strip_casts(l).kind, my_fld) {
            (_, Some((k, ..))) => {
                if side_effects(r) {
                    continue;
                }
                k
            }
            (ExprKind::Var(g), None) => {
                if !is_g(g) || side_effects(r) {
                    continue;
                }
                vkey(g)
            }
            _ => continue,
        };
        // (every way on: written again before it could be read)
        let mut seen = vec![false; n];
        let mut stack: Vec<usize> = fl.nodes[k].succ.clone();
        let mut dead = !stack.is_empty();
        while let Some(j) = stack.pop() {
            if seen[j] {
                continue;
            }
            seen[j] = true;
            let nd = &fl.nodes[j];
            if my_fld.is_some() {
                let same = nd.expr.map_or(false, |x| matches!(&unsafe { &*x }.kind, ExprKind::Assign(None, l2, r2) if fld(l2) == my_fld && !side_effects(r2) && !mem_read(r2) && !mentions(r2, gk)));
                if same {
                    continue;
                }
            }
            let reads = nd.uses.contains(&gk) || nd.call || nd.expr.map_or(false, |x| mem_read(unsafe { &*x }));
            if reads {
                dead = false;
                break;
            }
            if nd.defs.contains(&gk) && my_fld.is_none() {
                continue;
            }
            if nd.succ.is_empty() || fl.fin.contains(&j) {
                dead = false;
                break;
            }
            stack.extend(nd.succ.iter().copied());
        }
        if dead {
            gone.insert(e as *const Expr);
        }
    }
    if !gone.is_empty() {
        drop_stores(body, &gone);
    }
}

/// A local set once, to a constant, by a statement of the function's own
/// block, read only after it: the constant read instead.
fn local_const(body: &mut Stmt) {
    let Stmt::Block(v, ..) = body else { return };
    // every write of each local, and where its first read is
    let mut writes: std::collections::HashMap<VKey, usize> = Default::default();
    let mut bad: std::collections::HashSet<VKey> = Default::default();
    for s in v.iter() {
        each_expr(s, &mut |e| {
            crate::ast::walk_expr(e, &mut |x| match &x.kind {
                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
                    if let ExprKind::Var(w) = &strip_casts(l).kind {
                        *writes.entry(vkey(w)).or_default() += 1;
                    }
                }
                ExprKind::Addr(l) => {
                    if let ExprKind::Var(w) = &strip_casts(l).kind {
                        bad.insert(vkey(w));
                    }
                }
                _ => {}
            })
        });
        if let Stmt::Decl(w, _) = s {
            if w.borrow().init.is_some() {
                *writes.entry(vkey(w)).or_default() += 1;
            }
        }
    }
    let mut todo: Vec<(VKey, Expr, usize)> = vec![];
    for (i, s) in v.iter().enumerate() {
        let Stmt::Expr(e) = s else { continue };
        let ExprKind::Assign(None, l, r) = &e.kind else { continue };
        let ExprKind::Var(w) = &l.kind else { continue };
        let k = vkey(w);
        let Some(c) = const_val(strip_casts(r)) else { continue };
        let b = w.borrow();
        if b.global || b.param || b.addr_taken || matches!(b.storage, Storage::Static | Storage::Extern) || b.ty.q & Q_VOLATILE != 0 || !b.ty.is_integer() || b.ty.size(&Default::default()) > 2 || b.name.starts_with('.') {
            continue;
        }
        if writes.get(&k).copied() != Some(1) || bad.contains(&k) {
            continue;
        }
        // (not read before it)
        let mut early = false;
        for x in v[..i].iter() {
            each_expr(x, &mut |e| early |= mentions(e, k));
        }
        if early {
            continue;
        }
        let ty = l.ty.clone();
        todo.push((k, Expr { kind: ExprKind::Const(c), ty, line: 0 }, i));
    }
    for (k, c, i) in todo {
        for s in v[i + 1..].iter_mut() {
            stmt_exprs_mut(s, &mut |e| {
                walk_mut(e, &mut |x| {
                    if let ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Addr(..) = &x.kind {
                        return false;
                    }
                    if matches!(&x.kind, ExprKind::Var(w) if vkey(w) == k) {
                        let line = x.line;
                        let ty = x.ty.clone();
                        *x = Expr { kind: c.kind.clone(), ty, line };
                        return true;
                    }
                    false
                })
            });
        }
    }
}

/// A global stored a constant: read again in the straight code after,
/// the constant (until a call, a store through a pointer or another store).
/// Folds constants met in an element's address (after propagation).
fn gc_fold(e: &mut Expr, in_addr: bool) {
    let addr = in_addr || matches!(&e.kind, ExprKind::Bin(BinOp::Add | BinOp::Sub, a, b) if a.ty.is_ptr() || b.ty.is_ptr() || a.ty.is_array() || b.ty.is_array());
    let deref = matches!(e.kind, ExprKind::Deref(_));
    match &mut e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            gc_fold(a, addr);
            gc_fold(b, addr);
        }
        ExprKind::Cast(x, _) | ExprKind::Un(_, x) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::IncDec(_, _, x) => gc_fold(x, addr && !deref),
        ExprKind::Member(x, ..) => gc_fold(x, false),
        ExprKind::Call(f, args) => {
            gc_fold(f, false);
            for a in args.iter_mut() {
                gc_fold(a, false);
            }
        }
        ExprKind::Cond(c, a, b) => {
            gc_fold(c, false);
            gc_fold(a, false);
            gc_fold(b, false);
        }
        _ => {}
    }
    // (an element at index 0: the address itself)
    if let ExprKind::Bin(BinOp::Add | BinOp::Sub, a, b) = &e.kind {
        if a.ty.is_ptr() && e.ty.is_ptr() && matches!(b.kind, ExprKind::Const(0)) && std::env::var("NOGCF0").is_err() {
            let mut a = (**a).clone();
            a.ty = e.ty.clone();
            *e = a;
            return;
        }
    }
    if in_addr && matches!(&e.kind, ExprKind::Cast(..) | ExprKind::Bin(BinOp::Mul | BinOp::Add | BinOp::Sub | BinOp::Shl, ..)) && !e.ty.is_ptr() {
        let x = std::mem::replace(e, konst(0, &Ty::int()));
        *e = crate::parse::fold_expr(x);
    }
}

/// After `if (x == k) return;` in the function's own block, x a local
/// not written since: a later `switch (x)` loses its case k, with the
/// statements only it reaches; the next case keeps the dropped one's line.
fn switch_excluded(body: &mut Stmt) {
    let Stmt::Block(v, ..) = body else { return };
    let mut ex: Vec<(VKey, i64)> = vec![];
    for st in v.iter_mut() {
        match st {
            Stmt::If(c, a, None, _) => {
                let exits = match &**a {
                    Stmt::Return(..) => true,
                    Stmt::Block(w, ..) => matches!(w.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))), Some(Stmt::Return(..))),
                    _ => false,
                };
                if let ExprKind::Bin(BinOp::Eq, l, r) = &strip_casts(c).kind {
                    if let (ExprKind::Var(x), Some(k)) = (&strip_casts(l).kind, const_val(r)) {
                        let b = x.borrow();
                        if exits && !b.global && b.storage != Storage::Static && !b.addr_taken && b.ty.q & Q_VOLATILE == 0 {
                            drop(b);
                            ex.push((vkey(x), k));
                            continue;
                        }
                    }
                }
            }
            Stmt::Switch(c, sb, _) => {
                let mut sbr: &mut Stmt = &mut **sb;
                while matches!(sbr, Stmt::Block(w, ..) if w.len() == 1 && matches!(w[0], Stmt::Block(..))) {
                    let Stmt::Block(w, ..) = sbr else { unreachable!() };
                    sbr = &mut w[0];
                }
                if let (ExprKind::Var(x), Stmt::Block(w, ..)) = (&strip_casts(c).kind, sbr) {
                    let xk = vkey(x);
                    // (each case in a block of its own: whole blocks dropped)
                    let lead = |y: &Stmt| match y { Stmt::Block(b, ..) => b.first().cloned(), _ => None };
                    let exit = |y: &Stmt| matches!(y, Stmt::Break(_) | Stmt::Return(..) | Stmt::Goto(..) | Stmt::Continue(_)) || matches!(y, Stmt::Block(b, ..) if matches!(b.iter().rev().find(|z| !matches!(z, Stmt::Empty(_))), Some(Stmt::Break(_) | Stmt::Return(..) | Stmt::Goto(..) | Stmt::Continue(_))));
                    if w.len() > 1 && w.iter().any(|y| matches!(lead(y), Some(Stmt::Case(..)))) {
                        let mut i = 0;
                        while i < w.len() {
                            let drop_it = matches!(lead(&w[i]), Some(Stmt::Case(k, _)) if ex.contains(&(xk, k)));
                            let after_exit = i == 0 || exit(&w[i - 1]);
                            let has_label = { let mut h = false; stmts(&mut w[i], &mut |y| h |= matches!(y, Stmt::Label(..))); h };
                            if drop_it && after_exit && !has_label {
                                let Some(Stmt::Case(_, line)) = lead(&w[i]) else { unreachable!() };
                                if std::env::var("DBGIF").is_ok() { eprintln!("DCASE block line {}", line); }
                                w[i] = Stmt::Label(format!("\u{0}case{}", line).into(), line);
                                i += 1;
                                // (its own break)
                                if matches!(w.get(i), Some(Stmt::Break(_))) {
                                    w.remove(i);
                                }
                                if let Some(Stmt::Block(b, ..)) = w.get_mut(i) {
                                    if let Some(Stmt::Case(_, l) | Stmt::Default(l)) = b.first_mut() {
                                        *l = line;
                                    }
                                }
                                continue;
                            }
                            i += 1;
                        }
                    }
                    let mut i = 0;
                    while i < w.len() {
                        let drop_it = matches!(&w[i], Stmt::Case(k, _) if ex.contains(&(xk, *k)));
                        let after_exit = i == 0 || matches!(w[..i].iter().rev().find(|y| !matches!(y, Stmt::Empty(_))), Some(Stmt::Break(_) | Stmt::Return(..) | Stmt::Goto(..) | Stmt::Continue(_)));
                        if drop_it && after_exit {
                            let Stmt::Case(_, line) = w[i] else { unreachable!() };
                            let mut j = i + 1;
                            while j < w.len() && !matches!(w[j], Stmt::Case(..) | Stmt::Default(_)) {
                                j += 1;
                            }
                            // (a label inside: kept)
                            if w[i + 1..j].iter().any(|y| matches!(y, Stmt::Label(..))) {
                                i += 1;
                                continue;
                            }
                            w.drain(i..j);
                            if let Some(Stmt::Case(_, l) | Stmt::Default(l)) = w.get_mut(i) {
                                *l = line;
                            }
                            // (its label's number still taken)
                            if std::env::var("DBGIF").is_ok() { eprintln!("DCASE drain line {}", line); }
                            if std::env::var("DCASEL").is_ok() {
                                w.insert(i, Stmt::Label("\u{0}take1".into(), line));
                                i += 1;
                            }
                            continue;
                        }
                        i += 1;
                    }
                }
            }
            _ => {}
        }
        // (a fact lost once its local is written)
        let mut vars = vec![];
        let mut mem = false;
        each_expr(st, &mut |e| writes(e, &mut vars, &mut mem));
        ex.retain(|(k, _)| !vars.contains(k));
    }
}

fn gconst_prop(s: &mut Stmt) {
    fn is_g(v: &VarRef) -> bool {
        let b = v.borrow();
        !b.ty.is_func() && !b.ty.is_array() && !b.ty.is_struct() && !b.ty.is_float()
            && (b.global || matches!(b.storage, Storage::Extern | Storage::Static))
            && b.ty.q & (Q_VOLATILE | Q_IO) == 0
    }
    fn root(e: &Expr) -> Option<&VarRef> {
        match &strip_casts(e).kind {
            ExprKind::Var(v) => Some(v),
            ExprKind::Member(x, ..) => root(x),
            _ => None,
        }
    }
    // (an element of a named array: that array's)
    fn arr_root(e: &Expr) -> Option<&VarRef> {
        fn base(x: &Expr) -> Option<&VarRef> {
            match &strip_casts(x).kind {
                ExprKind::Addr(y) => root(y),
                ExprKind::Bin(BinOp::Add | BinOp::Sub, a, b) => if strip_casts(a).ty.is_ptr() { base(a) } else if strip_casts(b).ty.is_ptr() { base(b) } else { None },
                _ => None,
            }
        }
        match &strip_casts(e).kind {
            ExprKind::Deref(x) if std::env::var("NOGCARR").is_err() => base(x),
            ExprKind::Member(x, ..) => arr_root(x),
            _ => None,
        }
    }
    fn replace(e: &mut Expr, known: &[(VarRef, i64)], ok: bool) {
        walk_mut(e, &mut |x| {
            match &mut x.kind {
                ExprKind::Assign(op, l, r) => {
                    let _ = op;
                    // (the target itself not read through)
                    if !matches!(strip_casts(l).kind, ExprKind::Var(_)) {
                        replace(l, known, ok);
                    }
                    replace(r, known, ok);
                    true
                }
                ExprKind::IncDec(..) | ExprKind::Addr(_) => true,
                ExprKind::Call(f, args) => {
                    replace(f, known, ok);
                    for a in args.iter_mut() {
                        replace(a, known, true);
                    }
                    true
                }
                ExprKind::Var(v) if ok => {
                    if let Some((_, k)) = known.iter().find(|(g, _)| Rc::ptr_eq(g, v)) {
                        let (ty, line) = (x.ty.clone(), x.line);
                        *x = konst(*k, &ty);
                        x.line = line;
                    }
                    true
                }
                _ => false,
            }
        });
    }
    // (a global's value read from the local it was set from)
    fn replace_copy(e: &mut Expr, copies: &[(VarRef, VarRef)], ok: bool) {
        walk_mut(e, &mut |x| {
            match &mut x.kind {
                // (past a chain's first operand: after a branch, not read through)
                ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) if std::env::var("NOGCPLAND").is_err() => {
                    replace_copy(a, copies, ok);
                    true
                }
                ExprKind::Assign(_, l, r) => {
                    if !matches!(strip_casts(l).kind, ExprKind::Var(_)) {
                        replace_copy(l, copies, ok);
                    }
                    replace_copy(r, copies, ok);
                    true
                }
                ExprKind::IncDec(..) | ExprKind::Addr(_) => true,
                ExprKind::Call(f, args) => {
                    if std::env::var("NOGFWDARG").is_err() {
                        replace_copy(f, copies, ok);
                        for a in args.iter_mut() {
                            replace_copy(a, copies, true);
                        }
                    }
                    true
                }
                ExprKind::Var(v) if ok => {
                    if let Some((_, l)) = copies.iter().find(|(g, _)| Rc::ptr_eq(g, v)) {
                        if std::env::var("DBGGFWD").is_ok() {
                            eprintln!("GCOPY {} <- {} line {}", v.borrow().name, l.borrow().name, x.line);
                        }
                        x.kind = ExprKind::Var(l.clone());
                    }
                    true
                }
                _ => false,
            }
        });
    }
    match s {
        Stmt::Block(v, ..) => {
            let mut known: Vec<(VarRef, i64)> = vec![];
            let mut copies: Vec<(VarRef, VarRef)> = vec![];
            let fwd = std::env::var("NOGFWD").is_err();
            for x in v.iter_mut() {
                match x {
                    Stmt::Expr(e) | Stmt::Return(Some(e), _) => {
                        let mut call = false;
                        crate::ast::walk_expr(e, &mut |y| call |= matches!(y.kind, ExprKind::Call(..)) || matches!(&y.kind, ExprKind::Builtin(n, _) if n.contains("asm")));
                        if fwd && !copies.is_empty() {
                            replace_copy(e, &copies, !call);
                        }
                        // (a known global stepped: set to the next value)
                        if !call && std::env::var("NOGCINC").is_err() {
                            if let ExprKind::IncDec(inc, _, x) = &e.kind {
                                if let ExprKind::Var(g) = &x.kind {
                                    if let Some((_, k)) = known.iter().find(|(h, _)| Rc::ptr_eq(h, g)) {
                                        let k = if *inc { k + 1 } else { k - 1 };
                                        let (ty, line) = (x.ty.clone(), e.line);
                                        let l = (**x).clone();
                                        *e = Expr { kind: ExprKind::Assign(None, Box::new(l), Box::new(konst(k, &ty))), ty, line };
                                    }
                                }
                            }
                        }
                        if !known.is_empty() {
                            replace(e, &known, !call);
                            if std::env::var("NOGCFOLD").is_err() {
                                gc_fold(e, false);
                            }
                        }
                        if call {
                            known.clear();
                        }
                        // (stores: through a pointer every global forgotten)
                        let mut all = false;
                        let mut gone: Vec<VarRef> = vec![];
                        crate::ast::walk_expr(e, &mut |y| match &y.kind {
                            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => match root(l).or_else(|| if matches!(y.kind, ExprKind::Addr(_)) { None } else { arr_root(l) }) {
                                Some(r) => gone.push(r.clone()),
                                None => all = true,
                            },
                            _ => {}
                        });
                        if all {
                            known.clear();
                        }
                        known.retain(|(g, _)| !gone.iter().any(|x| Rc::ptr_eq(x, g)));
                        if call || all {
                            copies.clear();
                        }
                        copies.retain(|(g, l)| !gone.iter().any(|x| Rc::ptr_eq(x, g) || Rc::ptr_eq(x, l)));
                        if fwd {
                            if let ExprKind::Assign(None, l, r) = &e.kind {
                                if let (ExprKind::Var(g), ExprKind::Var(lv)) = (&strip_casts(l).kind, &strip_casts(r).kind) {
                                    let lb = lv.borrow();
                                    let local = !lb.global && !matches!(lb.storage, Storage::Extern | Storage::Static) && !lb.addr_taken && !lb.ty.is_float() && lb.ty.size(&Default::default()) == g.borrow().ty.size(&Default::default()) && lb.ty.is_signed() == g.borrow().ty.is_signed();
                                    let same = lb.ty.size(&Default::default()) == g.borrow().ty.size(&Default::default()) && lb.ty.is_signed() == g.borrow().ty.is_signed();
                                    drop(lb);
                                    let other_g = std::env::var("NOGFWDG").is_err() && same && is_g(lv) && !Rc::ptr_eq(g, lv);
                                    if is_g(g) && (local || other_g) {
                                        copies.push((g.clone(), lv.clone()));
                                    }
                                }
                            }
                        }
                        if let ExprKind::Assign(None, l, r) = &e.kind {
                            if let (ExprKind::Var(g), Some(k)) = (&strip_casts(l).kind, const_val(r)) {
                                if is_g(g) {
                                    let ty = g.borrow().ty.clone();
                                    let bits = 8 * ty.size(&Default::default()).min(8) as u32;
                                    let mut k = if bits >= 64 { k } else { k & ((1i64 << bits) - 1) };
                                    if ty.is_signed() && bits < 64 && k >> (bits - 1) & 1 == 1 {
                                        k -= 1i64 << bits;
                                    }
                                    known.push((g.clone(), k));
                                }
                            }
                        }
                    }
                    Stmt::Empty(_) | Stmt::Decl(..) => {}
                    other => {
                        // (a test made next: read as the constant too)
                        if std::env::var("NOGCPIF").is_err() && !known.is_empty() {
                            if let Stmt::If(c, ..) | Stmt::Switch(c, ..) = other {
                                let mut call = false;
                                crate::ast::walk_expr(c, &mut |y| call |= matches!(y.kind, ExprKind::Call(..)));
                                replace(c, &known, !call);
                            }
                        }
                        if fwd && !copies.is_empty() && std::env::var("NOGFWDIF").is_err() {
                            if let Stmt::If(c, ..) | Stmt::Switch(c, ..) = other {
                                let mut call = false;
                                crate::ast::walk_expr(c, &mut |y| call |= matches!(y.kind, ExprKind::Call(..)));
                                replace_copy(c, &copies, !call);
                            }
                        }
                        // (an if or switch with no call, no store through a
                        // pointer, and no label: what it leaves unwritten
                        // still known after it)
                        let mut keep: Option<Vec<VarRef>> = None;
                        if std::env::var("NOGCPAST").is_err() && matches!(other, Stmt::If(..) | Stmt::Switch(..)) {
                            let mut bad = false;
                            let mut gone: Vec<VarRef> = vec![];
                            fn labels(s: &Stmt) -> bool {
                                match s {
                                    Stmt::Label(..) | Stmt::Goto(..) => true,
                                    Stmt::Block(v, ..) => v.iter().any(labels),
                                    Stmt::If(_, a, b, _) => labels(a) || b.as_ref().map_or(false, |b| labels(b)),
                                    Stmt::Switch(_, b, _) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => labels(b),
                                    _ => false,
                                }
                            }
                            bad |= labels(other);
                            each_expr(other, &mut |e| crate::ast::walk_expr(e, &mut |y| match &y.kind {
                                ExprKind::Call(..) => bad = true,
                                ExprKind::Builtin(n, _) if n.contains("asm") => bad = true,
                                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => match root(l).or_else(|| if matches!(y.kind, ExprKind::Addr(_)) { None } else { arr_root(l) }) {
                                    Some(r) => gone.push(r.clone()),
                                    None => bad = true,
                                },
                                _ => {}
                            }));
                            if !bad {
                                keep = Some(gone);
                            }
                        }
                        match keep {
                            Some(gone) => known.retain(|(g, _)| !gone.iter().any(|x| Rc::ptr_eq(x, g))),
                            None => known.clear(),
                        }
                        copies.clear();
                        gconst_prop(other);
                        // (an if one arm of which returns, the other ending
                        // by setting a global from a local: the copy known)
                        if fwd && std::env::var("NOGFWDIFE").is_err() {
                            if let Stmt::If(_, a, Some(b), _) = &*other {
                                fn rets(s: &Stmt) -> bool {
                                    match s {
                                        Stmt::Return(..) => true,
                                        Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, rets),
                                        _ => false,
                                    }
                                }
                                fn last_copy(s: &Stmt) -> Option<(VarRef, VarRef)> {
                                    let e = match s {
                                        Stmt::Expr(e) => e,
                                        Stmt::Block(v, ..) => match v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))) { Some(Stmt::Expr(e)) => e, _ => return None },
                                        _ => return None,
                                    };
                                    if let ExprKind::Assign(None, l, r) = &e.kind {
                                        if let (ExprKind::Var(g), ExprKind::Var(lv)) = (&strip_casts(l).kind, &strip_casts(r).kind) {
                                            return Some((g.clone(), lv.clone()));
                                        }
                                    }
                                    None
                                }
                                let arm = if rets(b) { Some(&**a) } else if rets(a) { Some(&**b) } else { None };
                                if let Some((g, lv)) = arm.and_then(last_copy) {
                                    let lb = lv.borrow();
                                    let local = !lb.global && !matches!(lb.storage, Storage::Extern | Storage::Static) && !lb.addr_taken && !lb.ty.is_float() && lb.ty.size(&Default::default()) == g.borrow().ty.size(&Default::default()) && lb.ty.is_signed() == g.borrow().ty.is_signed();
                                    drop(lb);
                                    if is_g(&g) && local {
                                        copies.push((g, lv));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Stmt::If(_, a, b, _) => {
            gconst_prop(a);
            if let Some(b) = b {
                gconst_prop(b);
            }
        }
        // (a do-while's body ending by setting a global from a local: its
        // test reads the local)
        Stmt::DoWhile(b, c, ..) if std::env::var("NOGFWDDW").is_err() => {
            gconst_prop(b);
            fn cont(s: &Stmt) -> bool {
                match s {
                    Stmt::Continue(_) => true,
                    Stmt::Block(v, ..) => v.iter().any(cont),
                    Stmt::If(_, a, b, _) => cont(a) || b.as_ref().map_or(false, |b| cont(b)),
                    Stmt::Switch(_, b, _) => cont(b),
                    _ => false,
                }
            }
            if let Stmt::Block(v, ..) = &**b {
                if !cont(b) {
                    if let Some(Stmt::Expr(e)) = v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..))) {
                        if let ExprKind::Assign(None, l, r) = &e.kind {
                            if let (ExprKind::Var(g), ExprKind::Var(lv)) = (&strip_casts(l).kind, &strip_casts(r).kind) {
                                let lb = lv.borrow();
                                let local = !lb.global && !matches!(lb.storage, Storage::Extern | Storage::Static) && !lb.addr_taken && !lb.ty.is_float() && lb.ty.size(&Default::default()) == g.borrow().ty.size(&Default::default()) && lb.ty.is_signed() == g.borrow().ty.is_signed();
                                drop(lb);
                                if is_g(g) && local {
                                    let copies = vec![(g.clone(), lv.clone())];
                                    replace_copy(c, &copies, false);
                                }
                            }
                        }
                    }
                }
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => gconst_prop(b),
        _ => {}
    }
}

/// The temporaries the optimizer made (named `.lv`), each once.
pub fn synth_locals(body: &Stmt) -> Vec<VarRef> {
    let mut out: Vec<VarRef> = vec![];
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Var(v) = &x.kind {
                if matches!(&*v.borrow().name, ".lv" | ".pa" | ".ct" | ".lh" | ".lw" | ".fd" | ".sk" | ".ul") && !out.iter().any(|o| Rc::ptr_eq(o, v)) {
                    out.push(v.clone());
                }
            }
        });
    });
    out
}

/// `if (c) return 1; else return 0;`: `return c` (and 0/1: `return !c`).
fn if_to_value(s: &mut Stmt) {
    fn ret_const(s: &Stmt) -> Option<(i64, &Expr)> {
        match s {
            Stmt::Return(Some(e), _) => const_val(e).map(|k| (k, e)),
            Stmt::Block(v, ..) => {
                let v: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect();
                if v.len() == 1 { ret_const(v[0]) } else { None }
            }
            _ => None,
        }
    }
    let Stmt::If(c, a, Some(b), line) = s else { return };
    let (Some((ka, ea)), Some((kb, _))) = (ret_const(a), ret_const(b)) else { return };
    if !matches!((ka, kb), (1, 0) | (0, 1)) || ea.ty.is_float() || ea.ty.size(&Default::default()) > 2 {
        return;
    }
    let ty = ea.ty.clone();
    let l = *line;
    let v = if ka == 1 {
        c.clone()
    } else if let (ExprKind::Un(UnOp::LNot, x), true) = (&c.kind, std::env::var("NODBLNOT").is_err()) {
        // (`!!x`: x tested against 0)
        let z = Expr { kind: ExprKind::Const(0), ty: Ty::int(), line: l };
        let x = if x.ty.size(&Default::default()) < 2 { Expr { kind: ExprKind::Cast(x.clone(), true), ty: Ty::int(), line: x.line } } else { (**x).clone() };
        Expr { kind: ExprKind::Bin(BinOp::Ne, Box::new(x), Box::new(z)), ty: Ty::int(), line: l }
    } else {
        Expr { kind: ExprKind::Un(UnOp::LNot, Box::new(c.clone())), ty: Ty::int(), line: l }
    };
    // (a chain: a value of its own, set to 0, then to 1 when true)
    if matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && std::env::var("NOLV").is_err() {
        let mut t = atemp(&Ty::int());
        if let ExprKind::Var(x) = &t.kind {
            x.borrow_mut().name = ".lv".into();
        }
        t.line = l;
        let set = |k: i64| {
            let kc = Expr { kind: ExprKind::Const(k), ty: Ty::int(), line: l };
            Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(kc)), ty: Ty::int(), line: l })
        };
        let r = if ty.size(&Default::default()) != 2 || !ty.is_signed() { Expr { kind: ExprKind::Cast(Box::new(t.clone()), true), ty, line: l } } else { t.clone() };
        *s = Stmt::Block(vec![set(0), Stmt::If(v, Box::new(set(1)), None, NOLINE), Stmt::Return(Some(r), l)], l, l);
        return;
    }
    let v = if v.ty.size(&Default::default()) != ty.size(&Default::default()) || v.ty.is_signed() != ty.is_signed() {
        Expr { kind: ExprKind::Cast(Box::new(v), true), ty, line: l }
    } else {
        v
    };
    *s = Stmt::Return(Some(v), l);
}

/// `l = c ? a : b` not made as two stores (converted, or stored other
/// than to a variable): the value set in a temporary of its own (a register
/// one), then stored.
/// A loop's row offset (`x * k`, k not a power of two, x unchanged in the
/// loop): worked out once, before the loop, into a temporary. A call (for
/// a global) or a store to x ends where the value holds; one reaching back
/// to the loop's test: none.
thread_local! {
    /// named locals held to a branch's farther target (BRLIVE)
    pub static BRL: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// kept globals' addresses given up for want of a register (counted
    /// as candidates still, NOCSBLGM)
    pub static GMISS_N: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// common values set inside a hoisted value's own set: RW0-RW2, else the frame (NOLHSUBF)
    pub static LHSUB: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// the hoisted candidate is a global's read
    static LH_LOAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// (loop_hoist's kept widened locals, with their locals)
    static LH_LW: std::cell::RefCell<Vec<(VKey, VKey)>> = Default::default();
}

/// A store to the local `v` (or its address taken) anywhere in `s`.
fn stmt_clobbers_any(s: &Stmt, v: VKey) -> bool {
    let mut hit = false;
    each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => hit |= matches!(&strip_casts(l).kind, ExprKind::Var(w) if vkey(w) == v),
        ExprKind::Addr(a) => hit |= matches!(&strip_casts(a).kind, ExprKind::Var(w) if vkey(w) == v),
        _ => {}
    }));
    hit
}

fn loop_hoist(s: &mut Stmt) {
    // (-O 1: the after-loop reads made outermost block first (NOLHAFTTD))
    let td = OPT_LEVEL.with(|l| l.get()) < 3 && std::env::var("NOLHAFTTD").is_err();
    LH_TD.with(|c| c.set(td));
    loop_hoist_x(s, 0);
    if std::env::var("NOLHAFT").is_err() && td {
        let mut g = vec![];
        each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
            if let ExprKind::Var(t) = &l.kind {
                let mut gl = false;
                crate::ast::walk_expr(r, &mut |y| gl |= matches!(&y.kind, ExprKind::Var(w) if w.borrow().global));
                if &*t.borrow().name == ".lh" && gl { g.push(vkey(t)); }
            }
        }));
        LH_GDEF.with(|m| *m.borrow_mut() = g);
        loop_hoist_x(s, 1);
    }
}

fn loop_hoist_x(s: &mut Stmt, mode: u8) {
    fn cand(e: &Expr) -> Option<(VKey, i64)> {
        // (-O 1: a global's scalar read, and a local less or plus a constant)
        if std::env::var("NOLH2").is_err() {
            let sz = e.ty.size(&Default::default());
            let scalar = |v: &VarRef| { let b = v.borrow(); b.global && !b.ty.is_array() && !b.ty.is_struct() && b.ty.q & Q_VOLATILE == 0 && !b.name.starts_with('.') };
            let o3 = OPT_LEVEL.with(|l| l.get()) >= 3 && std::env::var("LHO3K").is_ok();
            match &e.kind {
                ExprKind::Var(_) | ExprKind::Member(..) if o3 => return None,
                ExprKind::Var(v) if (sz == 1 || sz == 2) && scalar(v) && e.ty.is_integer() => return Some((vkey(v), -1)),
                ExprKind::Member(b, _, off, None) if (sz == 1 || sz == 2) && e.ty.is_integer() => {
                    if let ExprKind::Var(v) = &b.kind {
                        let vb = v.borrow();
                        if vb.global && vb.ty.is_struct() && vb.ty.q & Q_VOLATILE == 0 {
                            return Some((vkey(v), -2 - *off as i64));
                        }
                    }
                }
                ExprKind::Bin(op @ (BinOp::Sub | BinOp::Add), a, k) if sz == 2 && std::env::var("NOLHGK").is_err() && const_val(k).map_or(false, |k| (0..=15).contains(&k)) && cand(strip_casts(a)).map_or(false, |c| c.1 < 0 && c.1 > -100) => {
                    // (a global's read less or plus a constant)
                    let (v, c) = cand(strip_casts(a)).unwrap();
                    let k = const_val(k).unwrap();
                    return Some((v, -1_000_000 * if *op == BinOp::Sub { 1 } else { 2 } + c * 64 - k));
                }
                ExprKind::Bin(op @ (BinOp::Sub | BinOp::Add), a, k) if sz == 2 => {
                    if let (Some(k), ExprKind::Var(v)) = (const_val(k), &strip_casts(a).kind) {
                        let vb = v.borrow();
                        if !vb.global && !vb.addr_taken && !vb.ty.is_array() && !vb.ty.is_struct() && !vb.name.starts_with('.') && (0..=15).contains(&k) {
                            return Some((vkey(v), if *op == BinOp::Sub { -100 - k } else { -200 - k }));
                        }
                    }
                }
                _ => {}
            }
        }
        if let ExprKind::Bin(BinOp::Mul, a, k) = &e.kind {
            let k = const_val(k)?;
            let pw = std::env::var("NOLHPOW2").is_err() && k >= 4 && matches!(&strip_casts(a).kind, ExprKind::Var(v) if v.borrow().global || std::env::var("NOLHPOWL").is_err());
            // (a long product of a widened local by a constant not a power
            // of two: a helper's call, kept (NOLHLONG); no copy for a loop inside)
            if std::env::var("NOLHLONG").is_err() && k > 2 && k & (k - 1) != 0 && e.ty.size(&Default::default()) == 4 && e.ty.is_integer() {
                if let (ExprKind::Cast(..), ExprKind::Var(v)) = (&a.kind, &strip_casts(a).kind) {
                    {
                        let b = v.borrow();
                        if b.ty.size(&Default::default()) <= 2 && !b.global && !b.addr_taken && !b.ty.is_array() && !b.ty.is_struct() && !b.name.starts_with('.') {
                            return Some((vkey(v), k + (1 << 40)));
                        }
                    }
                }
            }
            if k > 2 && (k & (k - 1) != 0 || pw) && e.ty.size(&Default::default()) == 2 {
                if let ExprKind::Var(v) = &strip_casts(a).kind {
                    let b = v.borrow();
                    if !b.addr_taken && !b.ty.is_array() && !b.ty.is_struct() && !b.name.starts_with('.') {
                        return Some((vkey(v), k));
                    }
                }
            }
        }
        None
    }
    fn clobbers(e: &Expr, v: VKey, global: bool) -> bool {
        let mut hit = false;
        crate::ast::walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Call(..) if global => hit = true,
            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
                if matches!(&strip_casts(l).kind, ExprKind::Var(w) if vkey(w) == v) {
                    hit = true;
                }
                // (a global's read: any store to memory)
                if global && std::env::var("NOLH2").is_err() && LH_LOAD.with(|c| c.get()) {
                    let local = matches!(&strip_casts(l).kind, ExprKind::Var(w) if { let b = w.borrow(); !b.global && !b.addr_taken && !b.ty.is_array() && !b.ty.is_struct() });
                    hit |= !local;
                }
                // (a global's product: a store through a pointer variable (NOLHPST))
                if global && std::env::var("NOLHPST").is_err() && matches!(&strip_casts(l).kind, ExprKind::Deref(p) if { let mut q = strip_casts(p); while let ExprKind::Bin(BinOp::Add | BinOp::Sub, a, _) = &q.kind { q = strip_casts(a); } matches!(&q.kind, ExprKind::Var(w) if w.borrow().ty.is_ptr()) }) {
                    hit = true;
                }
            }
            // (a global's read: its address taken is not a store, any store
            // to memory counting already)
            ExprKind::Addr(a) if matches!(&strip_casts(a).kind, ExprKind::Var(w) if vkey(w) == v) && !(global && LH_LOAD.with(|c| c.get()) && std::env::var("NOLHGK").is_err()) => hit = true,
            _ => {}
        });
        hit
    }
    fn stmt_clobbers(s: &Stmt, v: VKey, global: bool) -> bool {
        let mut hit = false;
        each_expr(s, &mut |e| hit |= clobbers(e, v, global));
        hit
    }
    // (count the uses replaced; Err: a clobber reaches the loop's test)
    struct St { clob: bool, term: bool, bad: bool, n: usize }
    fn repl(e: &mut Expr, key: (VKey, i64), t: Option<&Expr>, n: &mut usize) {
        walk_mut(e, &mut |x| {
            if cand(x) == Some(key) {
                *n += 1;
                if let Some(t) = t {
                    let line = x.line;
                    *x = t.clone();
                    x.line = line;
                }
                return true;
            }
            false
        });
    }
    fn go(s: &mut Stmt, key: (VKey, i64), global: bool, t: Option<&Expr>, st: &mut St) {
        if st.term {
            return;
        }
        match s {
            Stmt::Expr(e) | Stmt::Return(Some(e), _) => {
                if !st.clob {
                    repl(e, key, t, &mut st.n);
                }
                if std::env::var("DBGLH").is_ok() && clobbers(e, key.0, global) { eprintln!("LHCLOB {}", sx(e)); }
                st.clob |= clobbers(e, key.0, global);
                // (in an arm leaving the loop: a global's product, any store)
                if global && LH_XD.with(|c| c.get()) > 0 {
                    st.clob |= stmt_stores_mem(&Stmt::Expr(e.clone()));
                }
                if matches!(s, Stmt::Return(..)) {
                    st.term = true;
                }
            }
            Stmt::Return(None, _) | Stmt::Break(_) => st.term = true,
            Stmt::Continue(_) => {
                if st.clob {
                    st.bad = true;
                }
                st.term = true;
            }
            Stmt::Block(v, ..) => {
                for x in v.iter_mut() {
                    go(x, key, global, t, st);
                }
            }
            Stmt::If(c, a, b, _) => {
                if !st.clob {
                    repl(c, key, t, &mut st.n);
                }
                st.clob |= clobbers(c, key.0, global);
                let mut sa = St { clob: st.clob, term: false, bad: false, n: 0 };
                let xa = global && LH_XD.with(|c| c.get()) >= 0 && std::env::var("NOLHXARM").is_err() && OPT_LEVEL.with(|l| l.get()) < 3 && {
                    // (or by return (NOLHXRET; gold probe lx x5))
                    fn ends_break(s: &Stmt) -> bool {
                        match s {
                            Stmt::Break(_) => true,
                            Stmt::Return(..) => std::env::var("NOLHXRET").is_err(),
                            Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, ends_break),
                            _ => false,
                        }
                    }
                    ends_break(a)
                };
                if xa { LH_XD.with(|c| c.set(c.get() + 1)); }
                go(a, key, global, t, &mut sa);
                if xa { LH_XD.with(|c| c.set(c.get() - 1)); }
                let mut sb = St { clob: st.clob, term: false, bad: false, n: 0 };
                if let Some(b) = b {
                    go(b, key, global, t, &mut sb);
                }
                st.n += sa.n + sb.n;
                st.bad |= sa.bad || sb.bad;
                if std::env::var("DBGLH").is_ok() { eprintln!("LHIF {} sa={} {} sb={} {}", sx(c), sa.clob, sa.term, sb.clob, sb.term); }
                st.clob = sa.clob && !sa.term || sb.clob && !sb.term;
                st.term = sa.term && sb.term;
            }
            Stmt::For(..) | Stmt::While(..) | Stmt::DoWhile(..) | Stmt::Switch(..) => {
                if stmt_clobbers(s, key.0, global) {
                    st.clob = true;
                } else if !st.clob {
                    stmt_exprs_mut(s, &mut |e| repl(e, key, t, &mut st.n));
                }
                if global && LH_XD.with(|c| c.get()) > 0 && stmt_stores_mem(s) {
                    st.clob = true;
                }
            }
            _ => {}
        }
    }
    // (NOLHAFT's after-loop reads, for one block)
    fn lhaft(v: &mut Vec<Stmt>) {
        for i in 0..v.len() {
            let Stmt::For(Some(init), ..) = &v[i] else { continue };
            let mut hits: Vec<((VKey, i64), Expr, bool)> = vec![];
            // (-O 1: a global's too, the loop calling nothing (NOLHAFTG))
            // (a store to a named scalar global no store to memory here
            // (NOLHAFTGX; gold probe lx a3/a4))
            let gok = LH_TD.with(|c| c.get()) && std::env::var("NOLHAFTG").is_err() && !stmt_has_call(&v[i]) && !(if std::env::var("NOLHAFTGX").is_err() { stmt_stores_mem_ind(&v[i]) } else { stmt_stores_mem(&v[i]) });
            // (products only: no global read's key left from the loops' pass
            // (NOLHAFTLD; gold probe lx a6))
            if std::env::var("NOLHAFTLD").is_err() { LH_LOAD.with(|c| c.set(false)); }
            crate::ast::walk_expr(init, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
                if matches!(&l.kind, ExprKind::Var(w) if &*w.borrow().name == ".lh") {
                    if let Some(k) = cand(r) {
                        let local = matches!(&strip_casts(match &r.kind { ExprKind::Bin(_, a, _) => a, _ => r }).kind, ExprKind::Var(w) if { let b = w.borrow(); !b.global && !b.param && matches!(b.storage, Storage::Auto | Storage::Register) });
                        let glob = gok && matches!(&strip_casts(match &r.kind { ExprKind::Bin(_, a, _) => a, _ => r }).kind, ExprKind::Var(w) if { let b = w.borrow(); b.global && b.ty.q & (Q_VOLATILE | Q_IO) == 0 && !b.ty.is_array() && !b.ty.is_struct() && !b.addr_taken });
                        if k.1 > 0 && k.1 < (1 << 40) && (local || glob) {
                            hits.push((k, l.as_ref().clone(), glob));
                        }
                    }
                }
            });
            if std::env::var("DBGLH").is_ok() { eprintln!("LHAFT? i={} hits={} {}", i, hits.len(), sx(init)); }
            for (key, t, glob) in hits {
                if stmt_clobbers_any(&v[i], key.0) {
                    if std::env::var("DBGLH").is_ok() { eprintln!("LHAFT clobbered"); }
                    continue;
                }
                let mut st = St { clob: false, term: false, bad: false, n: 0 };
                for j in i + 1..v.len() {
                    fn lab_goto(s: &Stmt, l: &mut Vec<Rc<str>>, g: &mut Vec<Rc<str>>, sw: &mut bool) {
                        match s {
                            Stmt::Label(n, _) => l.push(n.clone()),
                            Stmt::Goto(n, _) => g.push(n.clone()),
                            Stmt::Case(..) | Stmt::Default(..) => *sw = true,
                            Stmt::Block(v, ..) => v.iter().for_each(|x| lab_goto(x, l, g, sw)),
                            Stmt::If(_, a, b, _) => { lab_goto(a, l, g, sw); if let Some(b) = b { lab_goto(b, l, g, sw); } }
                            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => lab_goto(b, l, g, sw),
                            Stmt::Switch(_, b, _) => { let mut d = false; lab_goto(b, l, g, &mut d); }
                            _ => {}
                        }
                    }
                    let (mut ls, mut gs, mut sw) = (vec![], vec![], false);
                    lab_goto(&v[j], &mut ls, &mut gs, &mut sw);
                    let mut before = vec![];
                    for x in &v[..i] { lab_goto(x, &mut vec![], &mut before, &mut sw); }
                    if sw || ls.iter().any(|l| before.contains(l)) || st.clob || st.term {
                        if std::env::var("DBGLH").is_ok() { eprintln!("LHAFT stop j={}", j); }
                        break;
                    }
                    go(&mut v[j], key, glob, Some(&t), &mut st);
                    // (a later loop's kept product now a copy: nested so)
                    if let ExprKind::Var(tv) = &t.kind {
                        let tk = vkey(tv);
                        each_expr(&v[j], &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
                            if let (ExprKind::Var(a), ExprKind::Var(b)) = (&l.kind, &r.kind) {
                                if &*a.borrow().name == ".lh" && vkey(b) == tk {
                                    LH_NEST.with(|m| { let mut m = m.borrow_mut(); if !m.contains(&(vkey(a), tk)) { m.push((vkey(a), tk)); } });
                                    LH_AFTCP.with(|m| m.borrow_mut().push((vkey(a), tk)));
                                }
                            }
                        }));
                        // (-O 1: in that loop's arms leaving it, the earlier
                        // product read, not the copy (NOLHXSRC))
                        if std::env::var("NOLHXSRC").is_err() && LH_TD.with(|c| c.get()) {
                            fn ends_break(s: &Stmt) -> bool {
                                match s {
                                    Stmt::Break(_) => true,
                                    Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, ends_break),
                                    _ => false,
                                }
                            }
                            fn arms(s: &mut Stmt, c: VKey, t: &Expr) {
                                match s {
                                    Stmt::Block(v, ..) => v.iter_mut().for_each(|x| arms(x, c, t)),
                                    Stmt::If(_, a, b, _) => {
                                        for x in std::iter::once(&mut **a).chain(b.as_mut().map(|b| &mut **b)) {
                                            if ends_break(x) {
                                                stmt_exprs_mut(x, &mut |e| walk_mut(e, &mut |y| { if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == c) { let l = y.line; *y = t.clone(); y.line = l; return true; } false }));
                                            } else {
                                                arms(x, c, t);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            fn loops(s: &mut Stmt, tk: VKey, t: &Expr) {
                                match s {
                                    Stmt::For(Some(init), _, _, b, ..) => {
                                        let mut cs = vec![];
                                        crate::ast::walk_expr(init, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
                                            if let (ExprKind::Var(a), ExprKind::Var(bb)) = (&l.kind, &r.kind) { if &*a.borrow().name == ".lh" && vkey(bb) == tk { cs.push(vkey(a)); } }
                                        });
                                        for c in cs { arms(b, c, t); }
                                    }
                                    Stmt::Block(v, ..) => v.iter_mut().for_each(|x| loops(x, tk, t)),
                                    Stmt::If(_, a, b, _) => { loops(a, tk, t); if let Some(b) = b { loops(b, tk, t); } }
                                    _ => {}
                                }
                            }
                            loops(&mut v[j], tk, &t);
                        }
                    }
                    if std::env::var("DBGLH").is_ok() { eprintln!("LHAFT {} j={} n={} clob={} term={}", sx(&t), j, st.n, st.clob, st.term); }
                }
            }
        }
    }
    if mode == 1 {
        match s {
            Stmt::Block(v, ..) => {
                lhaft(v);
                // (a loop in another's body keeping a copy of its kept
                // product: the copy read after it in its block (NOLHCPAFT))
                if std::env::var("NOLHCPAFT").is_err() {
                    for i in 0..v.len() {
                        let Stmt::For(Some(init), _, _, fb, ..) = &v[i] else { continue };
                        // (left only by its test)
                        if crate::codegen::has_break(fb) { continue; }
                        let mut cps: Vec<(Expr, VKey)> = vec![];
                        crate::ast::walk_expr(init, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
                            if let (ExprKind::Var(a), ExprKind::Var(b)) = (&l.kind, &r.kind) {
                                if &*a.borrow().name == ".lh" && &*b.borrow().name == ".lh" && !LH_AFTCP.with(|m| m.borrow().contains(&(vkey(a), vkey(b)))) && !LH_GDEF.with(|m| m.borrow().contains(&vkey(b))) {
                                    cps.push((l.as_ref().clone(), vkey(b)));
                                }
                            }
                        });
                        for (t, src) in cps {
                            let ExprKind::Var(tv) = &t.kind else { continue };
                            let tk = vkey(tv);
                            for j in i + 1..v.len() {
                                if has_label_stmt(&v[j]) { break; }
                                let mut sets = false;
                                each_expr(&v[j], &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) = &x.kind { sets |= matches!(&strip_casts(l).kind, ExprKind::Var(w) if vkey(w) == tk || vkey(w) == src); }));
                                if sets { break; }
                                stmt_exprs_mut(&mut v[j], &mut |e| walk_mut(e, &mut |y| { if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == src) { let l = y.line; *y = t.clone(); y.line = l; return true; } false }));
                            }
                        }
                    }
                }
                v.iter_mut().for_each(|x| loop_hoist_x(x, 1));
            }
            Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => loop_hoist_x(b, 1),
            Stmt::If(_, a, b, _) => { loop_hoist_x(a, 1); if let Some(b) = b { loop_hoist_x(b, 1); } }
            _ => {}
        }
        return;
    }
    match s {
        Stmt::For(init, c, step, b, ..) => {
            let mut keys: Vec<(VKey, i64, Expr)> = vec![];
            // (not one inside another)
            let mut look = |e: &Expr| {
                let mut e2 = e.clone();
                walk_mut(&mut e2, &mut |x| match cand(x) {
                    Some(k) => {
                        if !keys.iter().any(|(a, b, _)| (*a, *b) == k) {
                            keys.push((k.0, k.1, x.clone()));
                        }
                        true
                    }
                    None => false,
                });
            };
            for e in [&*c, &*step].into_iter().flatten() {
                look(e);
            }
            each_expr(b, &mut look);
            let mut sets = vec![];
            for (v, k, m) in keys {
                LH_LOAD.with(|c| c.set(k < 0 && (k > -100 || k <= -1_000_000)));
                let mut base: &Expr = match &m.kind { ExprKind::Bin(_, a, _) => a, ExprKind::Member(b, ..) => b, _ => &m };
                if k <= -1_000_000 {
                    base = strip_casts(base);
                    if let ExprKind::Member(b, ..) = &base.kind { base = b; }
                }
                let global = matches!(&strip_casts(base).kind, ExprKind::Var(w) if w.borrow().global || !matches!(w.borrow().storage, Storage::Auto | Storage::Register));
                if [&*c, &*step].into_iter().flatten().any(|e| clobbers(e, v, global)) {
                    continue;
                }
                let mut st = St { clob: false, term: false, bad: false, n: 0 };
                for e in [&*c, &*step].into_iter().flatten() {
                    let mut e2 = e.clone();
                    repl(&mut e2, (v, k), None, &mut st.n);
                }
                go(b, (v, k), global, None, &mut st);
                if std::env::var("DBGLH").is_ok() {
                    eprintln!("LHK {} bad={} clob={} term={} n={}", sx(&m), st.bad, st.clob, st.term, st.n);
                }
                if st.bad || st.clob && !st.term || st.n == 0 {
                    continue;
                }
                // (a local's product read only in arms leaving the loop: not
                // kept (NOLHOUT))
                if std::env::var("NOLHOUT").is_err() && k > 0 && k < (1 << 40) && {
                    fn ends_out(s: &Stmt) -> bool {
                        match s {
                            Stmt::Break(_) | Stmt::Return(..) => true,
                            Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, ends_out),
                            Stmt::If(_, a, Some(b), _) => ends_out(a) && ends_out(b),
                            _ => false,
                        }
                    }
                    fn back(s: &Stmt, key: (VKey, i64), n: &mut usize) {
                        match s {
                            Stmt::Block(v, ..) => v.iter().for_each(|x| back(x, key, n)),
                            Stmt::If(c, a, b, _) => {
                                let mut e2 = c.clone();
                                repl(&mut e2, key, None, n);
                                if !ends_out(a) { back(a, key, n); }
                                if let Some(b) = b { if !ends_out(b) { back(b, key, n); } }
                            }
                            s => each_expr(s, &mut |e| { let mut e2 = e.clone(); repl(&mut e2, key, None, n); }),
                        }
                    }
                    let mut nb = 0;
                    for e in [&*c, &*step].into_iter().flatten() {
                        let mut e2 = e.clone();
                        repl(&mut e2, (v, k), None, &mut nb);
                    }
                    back(b, (v, k), &mut nb);
                    nb == 0
                } {
                    continue;
                }
                // (a global read only in the test of an if leaving the loop
                // by a break, the loop's only statement: not kept)
                if LH_LOAD.with(|c| c.get()) && std::env::var("NOLHBRK1").is_err() && {
                    let mut x: &Stmt = b;
                    while let Stmt::Block(v, ..) = x { let w: Vec<&Stmt> = v.iter().filter(|y| !matches!(y, Stmt::Empty(_))).collect(); if w.len() == 1 { x = w[0]; } else { break; } }
                    match x {
                        Stmt::If(_, a, None, _) => { let mut y: &Stmt = a; while let Stmt::Block(v, ..) = y { if v.len() == 1 { y = &v[0]; } else { break; } } matches!(y, Stmt::Break(_)) }
                        _ => false,
                    }
                } {
                    continue;
                }
                // (a global's read: not past any call or store to memory,
                // even one leaving the loop)
                if LH_LOAD.with(|c| c.get()) && std::env::var("NOLHLDEXIT").is_err() && stmt_clobbers(b, v, true) {
                    // (only a store to the global itself, when what leaves
                    // the loop does so by a break)
                    let own = { let mut w = false; each_expr(b, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { let mut y = strip_casts(l); while let ExprKind::Member(z, ..) = &y.kind { y = strip_casts(z); } w |= matches!(&y.kind, ExprKind::Var(q) if vkey(q) == v); })); w };
                    let mut ret = false;
                    fn has_ret(s: &Stmt, r: &mut bool) {
                        match s {
                            Stmt::Return(..) => *r = true,
                            Stmt::Block(v, ..) => v.iter().for_each(|x| has_ret(x, r)),
                            Stmt::If(_, a, b, _) => { has_ret(a, r); if let Some(b) = b { has_ret(b, r); } }
                            Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => has_ret(b, r),
                            _ => {}
                        }
                    }
                    has_ret(b, &mut ret);
                    // (and read on a way back to the test, not only on the
                    // way out)
                    fn ends_out(s: &Stmt) -> bool {
                        match s {
                            Stmt::Break(_) | Stmt::Return(..) => true,
                            Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, ends_out),
                            Stmt::If(_, a, Some(b), _) => ends_out(a) && ends_out(b),
                            _ => false,
                        }
                    }
                    fn back_uses(s: &Stmt, key: (VKey, i64), n: &mut usize) {
                        let mut cnt = |e: &Expr| { let mut e2 = e.clone(); repl(&mut e2, key, None, n); };
                        match s {
                            Stmt::Expr(e) => cnt(e),
                            Stmt::Block(v, ..) => v.iter().for_each(|x| back_uses(x, key, n)),
                            Stmt::If(c, a, b, _) => {
                                cnt(c);
                                if std::env::var("LHBRKARM").is_ok() {
                                    if !ends_out(a) { back_uses(a, key, n); }
                                    if let Some(b) = b { if !ends_out(b) { back_uses(b, key, n); } }
                                }
                            }
                            _ => {}
                        }
                    }
                    let mut nb = 0;
                    back_uses(b, (v, k), &mut nb);
                    // (every read in the loop replaced: none on the way out)
                    let mut tot = 0;
                    each_expr(b, &mut |e| { let mut e2 = e.clone(); repl(&mut e2, (v, k), None, &mut tot); });
                    if std::env::var("NOLHBRK").is_ok() || own || ret || nb == 0 || tot > st.n {
                        continue;
                    }
                }
                let mut t = atemp(&m.ty);
                if let ExprKind::Var(x) = &t.kind {
                    x.borrow_mut().name = ".lh".into();
                }
                t.line = m.line;
                let mut n = 0;
                for e in [&mut *c, &mut *step].into_iter().flatten() {
                    repl(e, (v, k), Some(&t), &mut n);
                }
                let mut st = St { clob: false, term: false, bad: false, n: 0 };
                go(b, (v, k), global, Some(&t), &mut st);
                // (a loop inside reading it: a copy of its own, set as that
                // loop starts)
                if std::env::var("NOLHNEST").is_err() && k < (1 << 40) {
                    fn nest(s: &mut Stmt, t: &Expr) {
                        let ExprKind::Var(tv) = &t.kind else { return };
                        match s {
                            Stmt::For(..) => {
                                let mut uses = 0;
                                let tk = vkey(tv);
                                if let Stmt::For(_, c, st, b, ..) = &*s {
                                    for e in [c, st].into_iter().flatten() { crate::ast::walk_expr(e, &mut |y| uses += matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk) as usize); }
                                    each_expr(b, &mut |e| crate::ast::walk_expr(e, &mut |y| uses += matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk) as usize));
                                }
                                if uses == 0 { return; }
                                let mut t2 = atemp(&t.ty);
                                if let ExprKind::Var(x) = &t2.kind { x.borrow_mut().name = ".lh".into(); }
                                t2.line = t.line;
                                let Stmt::For(init, c, st, b, ..) = s else { return };
                                let mut sub = |e: &mut Expr| walk_mut(e, &mut |y| { if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk) { let l = y.line; *y = t2.clone(); y.line = l; return true; } false });
                                for e in [&mut *c, &mut *st].into_iter().flatten() { sub(e); }
                                stmt_exprs_mut(b, &mut sub);
                                let line = init.as_ref().map_or(t.line, |i| i.line);
                                if let ExprKind::Var(x2) = &t2.kind { LH_NEST.with(|m| m.borrow_mut().push((vkey(x2), tk))); }
                                let set = Expr { kind: ExprKind::Assign(None, Box::new(t2.clone()), Box::new(t.clone())), ty: t.ty.clone(), line };
                                *init = Some(match init.take() {
                                    Some(i) => { let ty = set.ty.clone(); Expr { kind: ExprKind::Comma(Box::new(i), Box::new(set)), ty, line } }
                                    None => set,
                                });
                            }
                            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| nest(x, t)),
                            Stmt::If(_, a, b, _) => { nest(a, t); if let Some(b) = b { nest(b, t); } }
                            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => nest(b, t),
                            _ => {}
                        }
                    }
                    nest(b, &t);
                }
                // (a long product's widened local: kept too, for reads
                // after the loop (NOLHLW))
                if std::env::var("NOLHLW").is_err() && k >= (1 << 40) && !stmt_clobbers(b, v, false) {
                    if let ExprKind::Bin(BinOp::Mul, a, kk) = &m.kind {
                        let mut w = atemp(&a.ty);
                        if let ExprKind::Var(x) = &w.kind { x.borrow_mut().name = ".lw".into(); LH_LW.with(|l| l.borrow_mut().push((vkey(x), v))); }
                        w.line = m.line;
                        sets.push(Expr { kind: ExprKind::Assign(None, Box::new(w.clone()), Box::new((**a).clone())), ty: a.ty.clone(), line: m.line });
                        let m2 = Expr { kind: ExprKind::Bin(BinOp::Mul, Box::new(w.clone()), kk.clone()), ty: m.ty.clone(), line: m.line };
                        sets.push(Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(m2)), ty: m.ty.clone(), line: m.line });
                        continue;
                    }
                }
                sets.push(Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(m.clone())), ty: m.ty.clone(), line: m.line });
            }
            // (two kept products read only as their sum: the sum kept)
            if std::env::var("NOLHSUM").is_err() {
                let tkey = |e: &Expr| match &e.kind { ExprKind::Assign(None, l, _) => match &l.kind { ExprKind::Var(v) => Some(vkey(v)), _ => None }, _ => None };
                let mut i = 0;
                while i < sets.len() {
                    let mut merged = false;
                    for j in i + 1..sets.len() {
                        let (Some(p), Some(q)) = (tkey(&sets[i]), tkey(&sets[j])) else { continue };
                        let (mut np, mut nq, mut ns) = (0usize, 0usize, 0usize);
                        let mut cnt = |e: &Expr| crate::ast::walk_expr(e, &mut |x| {
                            match &x.kind {
                                ExprKind::Var(v) if vkey(v) == p => np += 1,
                                ExprKind::Var(v) if vkey(v) == q => nq += 1,
                                ExprKind::Bin(BinOp::Add, a, b) if matches!(&a.kind, ExprKind::Var(v) if vkey(v) == p) && matches!(&b.kind, ExprKind::Var(v) if vkey(v) == q) => ns += 1,
                                _ => {}
                            }
                        });
                        for e in [&*c, &*step].into_iter().flatten() { cnt(e); }
                        each_expr(b, &mut cnt);
                        if ns == 0 || np != ns || nq != ns {
                            continue;
                        }
                        let mut sub = |e: &mut Expr| walk_mut(e, &mut |x| {
                            if matches!(&x.kind, ExprKind::Bin(BinOp::Add, a, b) if matches!(&a.kind, ExprKind::Var(v) if vkey(v) == p) && matches!(&b.kind, ExprKind::Var(v) if vkey(v) == q)) {
                                let ExprKind::Bin(_, a, _) = &x.kind else { unreachable!() };
                                let line = x.line;
                                *x = (**a).clone();
                                x.line = line;
                                return true;
                            }
                            false
                        });
                        for e in [&mut *c, &mut *step].into_iter().flatten() { sub(e); }
                        stmt_exprs_mut(b, &mut sub);
                        let sq = sets.remove(j);
                        let ExprKind::Assign(None, _, rq) = sq.kind else { unreachable!() };
                        if let ExprKind::Assign(None, _, rp) = &mut sets[i].kind {
                            let ty = rp.ty.clone();
                            let line = rp.line;
                            let old = std::mem::replace(&mut **rp, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
                            **rp = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(old), rq), ty, line };
                        }
                        merged = true;
                        break;
                    }
                    if !merged {
                        i += 1;
                    }
                }
            }
            for set in sets {
                *init = Some(match init.take() {
                    Some(i) => {
                        let ty = set.ty.clone();
                        let line = i.line;
                        Expr { kind: ExprKind::Comma(Box::new(i), Box::new(set)), ty, line }
                    }
                    None => set,
                });
            }
            loop_hoist_x(b, 0);
        }
        Stmt::Block(v, ..) => {
            v.iter_mut().for_each(|x| loop_hoist_x(x, 0));
            // (a loop's kept product of a local: read so after the loop too,
            // until the local is set (NOLHAFT); a later loop's own kept product
            // becomes a copy of it)
            if std::env::var("NOLHAFT").is_err() && !LH_TD.with(|c| c.get()) {
                lhaft(v);
            }
            // (a loop's kept widened local: read so after the loop, until set)
            let lw = LH_LW.with(|l| l.borrow().clone());
            for i in 0..v.len() {
                let Stmt::For(Some(init), ..) = &v[i] else { continue };
                let mut hit = None;
                crate::ast::walk_expr(init, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
                    if let ExprKind::Var(w) = &l.kind {
                        if let Some((_, vk)) = lw.iter().find(|(wk, _)| *wk == vkey(w)) { hit = Some((l.as_ref().clone(), *vk, r.as_ref().clone())); }
                    }
                });
                let Some((w, vk, cast)) = hit else { continue };
                for j in i + 1..v.len() {
                    if has_label_stmt(&v[j]) || stmt_clobbers_any(&v[j], vk) { break; }
                    stmt_exprs_mut(&mut v[j], &mut |e| walk_mut(e, &mut |x| {
                        if matches!(x.kind, ExprKind::Cast(..)) && x.ty.size(&Default::default()) == cast.ty.size(&Default::default()) && x.ty.is_integer() && matches!(&strip_casts(x).kind, ExprKind::Var(y) if vkey(y) == vk) && strip_casts(x).ty.size(&Default::default()) <= 2 {
                            let line = x.line;
                            *x = w.clone();
                            x.line = line;
                            return true;
                        }
                        false
                    }));
                }
            }
        }
        Stmt::If(_, a, b, _) => {
            loop_hoist_x(a, 0);
            if let Some(b) = b {
                loop_hoist_x(b, 0);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => loop_hoist_x(b, 0),
        _ => {}
    }
}

/// `if (.. && f > 0) { f--; ..`, f a field of several bits: the value the
/// test read kept in a temporary for the decrement.
fn field_dec(s: &mut Stmt) {
    fn last_leaf(e: &mut Expr) -> &mut Expr {
        match e.kind {
            ExprKind::Bin(BinOp::LAnd, _, ref mut b) => last_leaf(b),
            _ => e,
        }
    }
    fn wide_field(e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Member(_, _, _, Some((_, w))) if *w >= 2)
    }
    match s {
        Stmt::If(c, a, b, _) => {
            let first = match &mut **a {
                Stmt::Block(v, ..) => v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..))),
                x => Some(x),
            };
            let leaf = last_leaf(c);
            let fld = match &leaf.kind {
                ExprKind::Bin(BinOp::Gt | BinOp::Ne, f, z) if const_val(z) == Some(0) && wide_field(strip_casts(f)) => Some(strip_casts(f).clone()),
                _ => None,
            };
            if let (Some(f), Some(Stmt::Expr(e))) = (fld, first) {
                let dec = match &e.kind {
                    ExprKind::IncDec(false, _, x) => crate::codegen::same_lvalue(strip_casts(x), &f),
                    _ => false,
                };
                if dec {
                    let mut t = atemp(&f.ty);
                    if let ExprKind::Var(x) = &t.kind {
                        x.borrow_mut().name = ".fd".into();
                    }
                    t.line = leaf.line;
                    if let ExprKind::Bin(_, l, _) = &mut leaf.kind {
                        let old = (**l).clone();
                        let ty = old.ty.clone();
                        let line = old.line;
                        **l = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(old)), ty, line };
                    }
                    let line = e.line;
                    let one = Expr { kind: ExprKind::Const(1), ty: t.ty.clone(), line };
                    let sub = Expr { kind: ExprKind::Bin(BinOp::Sub, Box::new(t.clone()), Box::new(one)), ty: t.ty.clone(), line };
                    *e = Expr { kind: ExprKind::Assign(None, Box::new(f.clone()), Box::new(sub)), ty: f.ty.clone(), line };
                }
            }
            field_dec(a);
            if let Some(b) = b {
                field_dec(b);
            }
        }
        Stmt::Block(v, ..) => v.iter_mut().for_each(field_dec),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => field_dec(b),
        _ => {}
    }
}

/// Level 4: `if ((g op= k) == c) g = d;`: the new value made in a
/// temporary and tested, then either stored (`else g = t;`).
fn sink_store(s: &mut Stmt) {
    match s {
        Stmt::If(c, a, b, ln) if b.is_none() => {
            let one = match &**a {
                Stmt::Block(v, ..) => {
                    let w: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect();
                    if w.len() == 1 { Some(w[0].clone()) } else { None }
                }
                x => Some(x.clone()),
            };
            let mut done = false;
            if let ExprKind::Bin(cop @ (BinOp::Eq | BinOp::Ne), l, k2) = &c.kind {
                if let (ExprKind::Assign(Some(op @ (BinOp::Add | BinOp::Sub)), g, k), Some(_)) = (&strip_casts(l).kind, const_val(k2)) {
                    let g_ok = matches!(&strip_casts(g).kind, ExprKind::Var(v) if v.borrow().global) && const_val(k).is_some();
                    let arm_ok = matches!(&one, Some(Stmt::Expr(e)) if matches!(&e.kind, ExprKind::Assign(None, x, r) if crate::codegen::same_lvalue(strip_casts(x), strip_casts(g)) && const_val(r).is_some()));
                    if g_ok && arm_ok {
                        let mut t = atemp(&g.ty);
                        if let ExprKind::Var(x) = &t.kind {
                            x.borrow_mut().name = ".sk".into();
                        }
                        let line = l.line;
                        t.line = line;
                        let gty = g.ty.clone();
                        let val = Expr { kind: ExprKind::Bin(*op, g.clone(), k.clone()), ty: gty.clone(), line };
                        let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(val)), ty: gty.clone(), line };
                        let cty = c.ty.clone();
                        let cline = c.line;
                        let newc = Expr { kind: ExprKind::Bin(*cop, Box::new(set), k2.clone()), ty: cty, line: cline };
                        let store = Expr { kind: ExprKind::Assign(None, g.clone(), Box::new(t.clone())), ty: gty, line: *ln };
                        *c = newc;
                        SINK_ORDER.with(|m| m.borrow_mut().push(cline));
                        *b = Some(Box::new(Stmt::Block(vec![Stmt::Expr(store)], *ln, LATE_ELSE)));
                        done = true;
                    }
                }
            }
            if !done {
                sink_store(a);
            }
        }
        Stmt::If(_, a, Some(b), _) => {
            sink_store(a);
            sink_store(b);
        }
        Stmt::Block(v, ..) => v.iter_mut().for_each(sink_store),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => sink_store(b),
        _ => {}
    }
}

/// `if (a && (c ? x : y))`: the conditional's value through a temporary
/// (a register), set at its join.
fn cond_in_test(s: &mut Stmt) {
    fn leaf(e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b) => {
                leaf(a);
                leaf(b);
            }
            ExprKind::Un(UnOp::LNot, a) => leaf(a),
            ExprKind::Cond(..) if e.ty.is_integer() && e.ty.size(&Default::default()) <= 2 => {
                let mut t = atemp(&e.ty);
                if let ExprKind::Var(x) = &t.kind {
                    x.borrow_mut().name = ".ct".into();
                }
                t.line = e.line;
                let c = e.clone();
                e.kind = ExprKind::Assign(None, Box::new(t), Box::new(c));
            }
            _ => {}
        }
    }
    match s {
        Stmt::If(c, a, b, _) => {
            if matches!(c.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) {
                leaf(c);
            }
            cond_in_test(a);
            if let Some(b) = b {
                cond_in_test(b);
            }
        }
        Stmt::Block(v, ..) => v.iter_mut().for_each(cond_in_test),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => cond_in_test(b),
        _ => {}
    }
}

fn cond_temp(s: &mut Stmt) {
    let Stmt::Expr(e) = s else { return };
    let line = e.line;
    let ExprKind::Assign(None, l, r) = &e.kind else { return };
    let ExprKind::Cond(..) = &strip_casts(r).kind else { return };
    let cv = strip_casts(r);
    if matches!(r.kind, ExprKind::Cond(..)) && matches!(l.kind, ExprKind::Var(_)) {
        return;
    }
    let reuse = std::env::var("NOCONDRE").is_err()
        && matches!(&cv.kind, ExprKind::Cond(c, a, b) if matches!(&strip_casts(c).kind, ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne, x, y) if const_val(y).is_some() && const_val(b).is_some() && crate::codegen::same_lvalue(strip_casts(x), strip_casts(a))));
    if cv.ty.is_float() || cv.ty.size(&Default::default()) > 2 || !cv.ty.is_integer() || l.ty.is_float() || l.ty.size(&Default::default()) > 2 || is_bitfield(l) && !reuse && std::env::var("NOCQBF").is_ok() {
        return;
    }
    let tty = match &cv.kind {
        ExprKind::Cond(_, a, _) if reuse && std::env::var("NOCRTY").is_err() => strip_casts(a).ty.clone(),
        _ if is_bitfield(l) && std::env::var("NOCQBF").is_err() && std::env::var("NOCQBFW").is_ok() => l.ty.clone(),
        _ => cv.ty.clone(),
    };
    let mut t = atemp(&tty);
    if let ExprKind::Var(x) = &t.kind {
        x.borrow_mut().name = ".lv".into();
        if is_bitfield(l) && std::env::var("NOCQBFW").is_err() {
            LVB.with(|m| m.borrow_mut().insert(vkey(x)));
        }
    }
    t.line = line;
    let set = Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(cv.clone())), ty: cv.ty.clone(), line });
    let rv = if reuse && tty.size(&Default::default()) < 2 && std::env::var("NOCRZ").is_err() {
        // (read as the conditional's int)
        Expr { kind: ExprKind::Cast(Box::new(t.clone()), true), ty: cv.ty.clone(), line }
    } else if r.ty.size(&Default::default()) == tty.size(&Default::default()) && r.ty.is_signed() == tty.is_signed() {
        t.clone()
    } else {
        Expr { kind: ExprKind::Cast(Box::new(t.clone()), true), ty: r.ty.clone(), line }
    };
    // (a global array's element indexed by a parameter: the index in a
    // register first)
    let mut l2 = (**l).clone();
    let mut pre = vec![];
    if std::env::var("NOCONDIX").is_err() {
        if let ExprKind::Deref(p) = &mut l2.kind {
            if let ExprKind::Bin(BinOp::Add, x, y) = &mut p.kind {
                let g = |z: &Expr| matches!(&z.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global));
                let o = if g(x) { Some(y) } else if g(y) { Some(x) } else { None };
                if let Some(o) = o {
                    if matches!(&strip_casts(o).kind, ExprKind::Var(v) if v.borrow().param) && o.ty.size(&Default::default()) == 2 {
                        let mut ti = atemp(&o.ty);
                        if let ExprKind::Var(x) = &ti.kind {
                            x.borrow_mut().name = ".lv".into();
                        }
                        ti.line = line;
                        pre.push(Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(ti.clone()), Box::new((**o).clone())), ty: o.ty.clone(), line }));
                        **o = ti;
                    }
                }
            }
        }
    }
    let store = Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(l2), Box::new(rv)), ty: e.ty.clone(), line });
    let mut set = set;
    if !pre.is_empty() && std::env::var("NOSETL0").is_err() {
        if let Stmt::Expr(x) = &mut set {
            x.line = 0;
        }
    }
    // (the value tested then the one taken: kept from the test, only the
    // other set)
    if reuse {
        if let ExprKind::Cond(c, a, b) = &cv.kind {
            if let ExprKind::Bin(op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne), x, y) = &strip_casts(c).kind {
                if const_val(y).is_some() && crate::codegen::same_lvalue(strip_casts(x), strip_casts(a)) && const_val(b).is_some() {
                    let tl = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new((**a).clone())), ty: cv.ty.clone(), line };
                    let tb = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new((**b).clone())), ty: cv.ty.clone(), line };
                    let tv = if t.ty.size(&Default::default()) < 2 { Expr { kind: ExprKind::Cast(Box::new(t.clone()), true), ty: Ty::int(), line } } else { t.clone() };
                    let test = Expr { kind: ExprKind::Bin(*op, Box::new(tv), y.clone()), ty: Ty::int(), line };
                    let keep = Stmt::Expr(Expr { kind: ExprKind::Const(0), ty: Ty::int(), line });
                    set = Stmt::Block(vec![Stmt::Expr(tl), Stmt::If(test, Box::new(Stmt::Block(vec![keep], 0, KEEP_JUMP)), Some(Box::new(Stmt::Expr(tb))), NOLINE)], line, 0);
                }
            }
        }
    }
    pre.push(set);
    pre.push(store);
    *s = Stmt::Block(pre, line, 0);
}

/// The `{` line of a then arm made by the optimizer whose jump over the else
/// is kept.
pub const KEEP_JUMP: u32 = u32::MAX - 11;

/// A statement made by the optimizer without a line of its own.
pub const NOLINE: u32 = u32::MAX - 1;

/// The line of a store moved past a join: made at the next line.
pub const SUNK: u32 = u32::MAX;

/// The line of a value put in a variable's place (marked so).
pub const SUBST_MARK: u32 = 0x4000_0000;

/// The statement a branch ends with: an assignment, maybe in blocks.
fn last_assign(s: &mut Stmt) -> Option<&mut Expr> {
    match s {
        Stmt::Expr(e) if matches!(e.kind, ExprKind::Assign(None, ..)) => Some(e),
        Stmt::Block(v, ..) => v.iter_mut().rev().find(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..)) || matches!(x, Stmt::Decl(..))).and_then(|x| last_assign(x)),
        _ => None,
    }
}

fn same_var(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Var(x), ExprKind::Var(y)) => Rc::ptr_eq(x, y) && a.ty.size(&Default::default()) == b.ty.size(&Default::default()),
        _ => false,
    }
}

/// The stores each way out of a switch (with a default) ends with: each
/// break's and the last arm's; the first break's line (where the store goes).
fn switch_leaves(b: &mut Stmt, out: &mut Vec<*mut Expr>, line: &mut u32) -> bool {
    // the body's statements in order, a labelled statement's taken apart
    fn flat(s: &mut Stmt, out: &mut Vec<*mut Stmt>) {
        match s {
            Stmt::Block(v, ..) if v.first().map_or(false, |x| matches!(x, Stmt::Case(..) | Stmt::Default(_))) || out.is_empty() => {
                for x in v.iter_mut() {
                    flat(x, out);
                }
            }
            _ => out.push(s as *mut Stmt),
        }
    }
    let mut v: Vec<*mut Stmt> = vec![];
    flat(b, &mut v);
    let v: Vec<&mut Stmt> = v.into_iter().map(|p| unsafe { &mut *p }).collect();
    if !v.iter().any(|x| matches!(x, Stmt::Default(_))) {
        return false;
    }
    // (no break deeper in: it would join too)
    fn inner_break(s: &Stmt) -> bool {
        match s {
            Stmt::Break(_) => true,
            Stmt::Block(v, ..) => v.iter().any(inner_break),
            Stmt::If(_, a, b, _) => inner_break(a) || b.as_ref().map_or(false, |b| inner_break(b)),
            _ => false,
        }
    }
    let idx: Vec<usize> = (0..v.len()).filter(|&i| !matches!(v[i], Stmt::Empty(_) | Stmt::Decl(..))).collect();
    let mut want: Vec<usize> = vec![];
    for (j, &i) in idx.iter().enumerate() {
        match &*v[i] {
            Stmt::Break(l) => {
                if j == 0 {
                    return false;
                }
                // (the store follows the switch's own end marker: no line)
                let _ = l;
                *line = 0;
                want.push(idx[j - 1]);
            }
            x => {
                if inner_break(x) {
                    return false;
                }
            }
        }
    }
    match idx.last() {
        Some(&i) if !matches!(v[i], Stmt::Break(_)) => want.push(i),
        _ => {}
    }
    let mut v = v;
    for i in want {
        match &mut *v[i] {
            Stmt::Expr(e) if matches!(e.kind, ExprKind::Assign(None, ..)) => out.push(e as *mut Expr),
            _ => return false,
        }
    }
    true
}

/// if (c) { ..; x = e1; } else { ..; x = e2; }: each arm's value left in
/// A, the store made once after the join.
thread_local! {
    /// per variable, the stores merged into one past a join (less one)
    pub static SUNK_W: std::cell::RefCell<std::collections::HashMap<VKey, u64>> = Default::default();
    /// switch temporaries: the variable, its switch's value, its reads
    pub static SW_TMP: std::cell::RefCell<Vec<(VKey, *const Expr, u64)>> = Default::default();
    /// locals switched on with no register: a register copy compared (SWFRAME)
    pub static SW_FRAME: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}

/// The last statement of an arm, through blocks.
fn last_stmt(s: &mut Stmt) -> &mut Stmt {
    let i = match s {
        Stmt::Block(v, ..) => v.iter().rposition(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..))),
        _ => None,
    };
    match (s, i) {
        (Stmt::Block(v, ..), Some(i)) => last_stmt(&mut v[i]),
        (s, _) => s,
    }
}

/// The stores each path through an if/else chain ends with (an arm ending
/// in another if/else: through its arms); None if a path ends otherwise.
fn leaf_stores(s: &mut Stmt, out: &mut Vec<*mut Expr>) -> bool {
    let t = last_stmt(s);
    match t {
        Stmt::If(_, a, Some(b), _) => leaf_stores(a, out) && leaf_stores(b, out),
        Stmt::Expr(e) if matches!(e.kind, ExprKind::Assign(None, ..)) => {
            out.push(e as *mut Expr);
            true
        }
        _ => false,
    }
}

/// if (c) { ..; x = e1; } else { ..; x = e2; }: each arm's value left in
/// A, the store made once after the join (shared: the statement ends where
/// other paths join too, so its arms' last stores cannot move past it).
fn sink_stores(s: &mut Stmt, uses: &std::collections::HashMap<VKey, usize>, shared: bool) {
    match s {
        Stmt::Block(v, ..) => {
            let last = v.iter().rposition(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..)));
            for (i, x) in v.iter_mut().enumerate() {
                sink_stores(x, uses, shared && Some(i) == last);
            }
        }
        Stmt::If(_, a, b, _) => {
            sink_stores(a, uses, true);
            if let Some(b) = b {
                sink_stores(b, uses, true);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => sink_stores(b, uses, true),
        _ => {}
    }
    if shared {
        return;
    }
    let mut leaves = vec![];
    let mut at_line = SUNK;
    if let Stmt::Switch(_, b, _) = s {
        if std::env::var("NOSWSINK").is_ok() || !switch_leaves(b, &mut leaves, &mut at_line) || leaves.len() < 2 {
            return;
        }
    } else {
        let Stmt::If(_, _, Some(_), _) = s else { return };
        if !leaf_stores(s, &mut leaves) || leaves.len() < 2 {
            return;
        }
    }
    let es: Vec<&Expr> = leaves.iter().map(|p| unsafe { &**p }).collect();
    let ExprKind::Assign(None, l1, _) = &es[0].kind else { return };
    let ExprKind::Var(v) = &l1.kind else { return };
    {
        let vb = v.borrow();
        // (not a local never read: its stores go)
        if !vb.global && !matches!(vb.storage, Storage::Extern | Storage::Static) && !uses.contains_key(&vkey(v)) {
            return;
        }
        if !(vb.ty.q & Q_VOLATILE == 0 && (vb.ty.is_scalar() || vb.ty.is_ptr()) && !vb.ty.is_float() && l1.ty.size(&Default::default()) <= 2) {
            return;
        }
    }
    for e in &es {
        let ExprKind::Assign(None, l, r) = &e.kind else { return };
        if !same_var(l1, l) || r.ty.size(&Default::default()) > 2 {
            return;
        }
        // (a constant MOVN cannot load is stored as an immediate)
        if const_val(r).map_or(false, |k| !(0..=15).contains(&k)) {
            return;
        }
    }
    let lv = (**l1).clone();
    let tv = atemp(&lv.ty);
    let swm = std::env::var("SUNKW").ok().and_then(|x| x.parse::<u32>().ok()).unwrap_or(1);
    if swm == 2 || swm == 1 && matches!(s, Stmt::Switch(..)) {
        let k = vkey(v);
        let n = leaves.len() as u64 - 1;
        SUNK_W.with(|m| *m.borrow_mut().entry(k).or_insert(0) += n);
    }
    for p in leaves {
        let x = unsafe { &mut *p };
        if let ExprKind::Assign(None, l, _) = &mut x.kind {
            let line = l.line;
            **l = tv.clone();
            l.line = line;
        }
    }
    let store = Expr { kind: ExprKind::Assign(None, Box::new(lv.clone()), Box::new(tv)), ty: lv.ty.clone(), line: at_line };
    let old = std::mem::replace(s, Stmt::Empty(0));
    *s = Stmt::Block(vec![old, Stmt::Expr(store)], 0, 0);
}

/// The stand-in for a value left in A.
pub fn atemp(ty: &Ty) -> Expr {
    let t = Var {
        name: ".a".into(),
        ty: ty.clone(),
        storage: Storage::Auto,
        global: false,
        defined: true,
        has_init: false,
        offset: 0,
        param: false,
        id: 0,
        used: true,
        label: None,
        line: 0,
        file: 0,
        init: None,
        addr_taken: false,
        ord: 0,
        referenced: true,
        implicit: false,
        implicit_read: 0,
    };
    Expr { kind: ExprKind::Var(Rc::new(std::cell::RefCell::new(t))), ty: ty.clone(), line: 0 }
}

/// Each statement, depth first.
fn stmts(s: &mut Stmt, f: &mut dyn FnMut(&mut Stmt)) {
    match s {
        Stmt::Block(v, ..) => {
            for x in v {
                stmts(x, f);
            }
        }
        Stmt::If(_, a, b, _) => {
            stmts(a, f);
            if let Some(b) = b {
                stmts(b, f);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => stmts(b, f),
        _ => {}
    }
    f(s);
}

/// `u.l op= k; ..; u.l op= k;` in one block, u a local aggregate, nothing
/// between writing it: the long's new value kept in a temporary, the
/// second reading that.
fn long_member_keep(s: &mut Stmt) {
    let Stmt::Block(v, ..) = s else { return };
    fn lmem(e: &Expr) -> Option<&VarRef> {
        let ExprKind::Member(b, _, _, None) = &e.kind else { return None };
        if e.ty.size(&Default::default()) != 4 || e.ty.is_float() { return None; }
        match &b.kind {
            ExprKind::Var(x) => { let xb = x.borrow(); if !xb.global && matches!(xb.storage, Storage::Auto | Storage::Register) && (xb.ty.is_struct()) { Some(x) } else { None } }
            _ => None,
        }
    }
    fn root_of(e: &Expr) -> Option<VKey> {
        match &strip_casts(e).kind {
            ExprKind::Var(x) => Some(vkey(x)),
            ExprKind::Member(b, ..) => root_of(b),
            _ => None,
        }
    }
    let mut i = 0;
    while i < v.len() {
        let key = match &v[i] {
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign(Some(_), l, r) if const_val(r).is_some() => lmem(l).map(|x| (vkey(x), (**l).clone())),
                _ => None,
            },
            _ => None,
        };
        let Some((xk, lv)) = key else { i += 1; continue };
        // the next statement the same, nothing between writing x
        let mut j = i + 1;
        let mut found = None;
        while j < v.len() {
            if let Stmt::Expr(e) = &v[j] {
                if let ExprKind::Assign(Some(_), l, r) = &e.kind {
                    if const_val(r).is_some() && crate::codegen::same_lvalue(l, &lv) {
                        found = Some(j);
                        break;
                    }
                }
            }
            let mut w = false;
            each_expr(&v[j], &mut |e| crate::ast::walk_expr(e, &mut |y| match &y.kind {
                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => if root_of(l) == Some(xk) || root_of(l).is_none() { w = true },
                ExprKind::Call(..) => w = true,
                _ => {}
            }));
            if w { break; }
            j += 1;
        }
        let Some(j) = found else { i += 1; continue };
        let mut t = atemp(&lv.ty);
        if let ExprKind::Var(x) = &t.kind {
            x.borrow_mut().name = ".ul".into();
        }
        t.line = lv.line;
        // first: u.l = (t = u.l op k)
        if let Stmt::Expr(e) = &mut v[i] {
            if let ExprKind::Assign(Some(op), l, r) = &e.kind {
                let line = e.line;
                let ty = l.ty.clone();
                let val = Expr { kind: ExprKind::Bin(*op, l.clone(), r.clone()), ty: ty.clone(), line };
                let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(val)), ty: ty.clone(), line };
                *e = Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(set)), ty, line };
            }
        }
        // second: u.l = t op k
        if let Stmt::Expr(e) = &mut v[j] {
            if let ExprKind::Assign(Some(op), l, r) = &e.kind {
                let line = e.line;
                let ty = l.ty.clone();
                let mut tt = t.clone();
                tt.line = line;
                let val = Expr { kind: ExprKind::Bin(*op, Box::new(tt), r.clone()), ty: ty.clone(), line };
                *e = Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(val)), ty, line };
            }
        }
        i = j + 1;
    }
}

fn is_bitfield(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Member(_, _, _, Some(_)))
}

/// `x.a = x.b = k` (bit fields): two stores of the constant.
fn chain_const(e: &mut Expr) {
    // (a longer chain of fields: each set in turn, the innermost first)
    if std::env::var("NOCHAINN").is_err() {
        let mut targets: Vec<Expr> = vec![];
        let mut cur: &Expr = e;
        while let ExprKind::Assign(None, l, r) = &cur.kind {
            if !is_bitfield(l) {
                break;
            }
            targets.push((**l).clone());
            cur = strip_casts(r);
        }
        if targets.len() >= 3 && matches!(cur.kind, ExprKind::Const(_)) && targets.len() == {
            let mut n = 0;
            let mut c: &Expr = e;
            while let ExprKind::Assign(None, _, r) = &c.kind {
                n += 1;
                c = strip_casts(r);
            }
            n
        } {
            let mut v = const_val(cur).unwrap();
            let mut acc: Option<Expr> = None;
            for t in targets.iter().rev() {
                let a = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(konst(v, &t.ty))), ty: t.ty.clone(), line: e.line };
                acc = Some(match acc {
                    None => a,
                    Some(p) => Expr { kind: ExprKind::Comma(Box::new(p), Box::new(a)), ty: t.ty.clone(), line: e.line },
                });
                v = width_of(t).map_or(v, |w| v & ((1 << w) - 1));
            }
            *e = acc.unwrap();
            return;
        }
    }
    let ExprKind::Assign(None, l, r) = &mut e.kind else { return };
    let ExprKind::Assign(None, l2, k) = &mut strip_mut(r).kind else { return };
    if !is_bitfield(l) || !is_bitfield(l2) {
        return;
    }
    let Some(k) = const_val(k) else { return };
    let inner = Expr { kind: ExprKind::Assign(None, l2.clone(), Box::new(konst(k, &l2.ty))), ty: l2.ty.clone(), line: e.line };
    chain_const_inner(&mut *l2.clone());
    let w = width_of(l2).map_or(k, |w| k & ((1 << w) - 1));
    let outer = Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(konst(w, &l.ty))), ty: l.ty.clone(), line: e.line };
    *e = Expr { kind: ExprKind::Comma(Box::new(inner), Box::new(outer)), ty: e.ty.clone(), line: e.line };
}

fn chain_const_inner(_e: &mut Expr) {}

fn width_of(e: &Expr) -> Option<u32> {
    match e.kind {
        ExprKind::Member(_, _, _, Some((_, w))) => Some(w),
        _ => None,
    }
}

fn strip_mut(e: &mut Expr) -> &mut Expr {
    if let ExprKind::Cast(..) = e.kind {
        let ExprKind::Cast(x, _) = &mut e.kind else { unreachable!() };
        return strip_mut(x);
    }
    e
}

fn const_val(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Const(k) => Some(*k),
        ExprKind::Cast(x, _) => const_val(x),
        _ => None,
    }
}

fn konst(k: i64, ty: &Ty) -> Expr {
    Expr { kind: ExprKind::Const(k), ty: ty.clone(), line: 0 }
}

pub fn is_line(l: &Line) -> bool {
    matches!(l, Line::Dbg(s) if s.trim_start_matches(['\u{0}', '\u{7}', '\u{8}', '\u{6}', '\u{e}']).starts_with("._LINE"))
}

/// Single-bit stores of one value to one byte in consecutive statements:
/// one AND/OR with a mask through A.
fn merge_bits(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let Line::Ins(op, a) = &body[i] {
            if (op == "SETB" || op == "CLRB") && !a.starts_with("I:") && !a.contains('@') {
                if let Some((sym, bit)) = a.rsplit_once(':') {
                    let mut mask = 1u32 << bit.parse::<u32>().unwrap_or(0);
                    let mut j = i + 1;
                    let mut last = i;
                    while j < body.len() {
                        match &body[j] {
                            l if is_line(l) => j += 1,
                            Line::Ins(o2, a2) if o2 == op => match a2.rsplit_once(':') {
                                Some((s2, b2)) if s2 == sym => {
                                    mask |= 1 << b2.parse::<u32>().unwrap_or(0);
                                    last = j;
                                    j += 1;
                                }
                                _ => break,
                            },
                            _ => break,
                        }
                    }
                    if last > i {
                        let k = if op == "SETB" { mask } else { !mask & 0xFF };
                        out.push(Line::Ins("MOV".into(), format!("A, #{}", k)));
                        for l in &body[i + 1..last] {
                            if is_line(l) {
                                out.push(l.clone());
                            }
                        }
                        out.push(Line::Ins((if op == "SETB" { "OR" } else { "AND" }).into(), format!("{}, A", sym.trim_start_matches("S:"))));
                        i = last + 1;
                        continue;
                    }
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

/// The branch with the opposite condition.
pub fn invert(op: &str) -> Option<&'static str> {
    Some(match op {
        "BEQ" => "BNE",
        "BNE" => "BEQ",
        "BLT" => "BGE",
        "BGE" => "BLT",
        "BGT" => "BLE",
        "BLE" => "BGT",
        "BC" => "BNC",
        "BNC" => "BC",
        "BHI" => "BLS",
        "BLS" => "BHI",
        "BN" => "BP",
        "BP" => "BN",
        "BV" => "BNV",
        "BNV" => "BV",
        "BBC" => "BBS",
        "BBS" => "BBC",
        "CBNE" => "CBEQ",
        "CBEQ" => "CBNE",
        "CWBNE" if std::env::var("NOCWINV").is_err() => "CWBEQ",
        "CWBEQ" => "CWBNE",
        _ => return None,
    })
}

/// Bcc L1; BRA L2; L1:  ->  B!cc L2; L1:
/// Whether control from `from` (falling through, following branches) gets
/// to the line `to`.
fn reaches(body: &[Line], from: usize, to: usize) -> bool {
    let pos: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
    let mut seen = vec![false; body.len() + 1];
    let mut st = vec![from];
    while let Some(i) = st.pop() {
        if i >= body.len() || seen[i] {
            continue;
        }
        if i == to {
            return true;
        }
        seen[i] = true;
        match &body[i] {
            Line::Br(o, a, t) => {
                if let Some(&p) = pos.get(t.as_str()) {
                    st.push(p);
                }
                if !(o.starts_with("BRA") && a.is_empty()) {
                    st.push(i + 1);
                }
            }
            Line::Ins(o, _) if matches!(o.as_str(), "RET" | "RETP" | "JMP" | "JMPP" | "RETI") => {}
            _ => st.push(i + 1),
        }
    }
    false
}

fn invert_over(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        let bitkeep = std::env::var("BITINV").is_err();
        if let (Line::Br(op, pre, l1), Some(inv)) = (&body[i], body.get(i).and_then(|l| if let Line::Br(o, ..) = l { if bitkeep && o.starts_with("BB") { None } else { invert(o) } } else { None })) {
            let _ = op;
            // (line markers between: dropped, unless the target repeats
            // the line, as a break's label does)
            let mut k = i + 1;
            while k < body.len() && is_line(&body[k]) {
                k += 1;
            }
            if let Some(Line::Br(b, _, l2)) = body.get(k) {
                if b == "BRA" {
                    let mut j = k + 1;
                    while j < body.len() && matches!(&body[j], Line::Dbg(d) if d != "\u{0}dead") {
                        j += 1;
                    }
                    if matches!(body.get(j), Some(Line::Label(n)) if n == l1) {
                        // (a load's truth, the last of a chain whose operand before
                        // goes to the same place)
                        let mut rv = out.iter().rev().filter(|l| !matches!(l, Line::Dbg(_)));
                        let after_load = matches!(rv.next(), Some(Line::Ins(o, a)) if matches!(o.as_str(), "MOV" | "MOVW" | "MOVX") && a.starts_with("A, "))
                            && matches!(rv.next(), Some(Line::Br(_, _, t)) if t == l2)
                            && body[i + 1..k].iter().any(is_line);
                        // (a load's truth, the test before it going to the
                        // same place, a line between: left as it is)
                        if std::env::var("NOINVKEEP1").is_err() && !op.starts_with('C') && body[i + 1..k].iter().any(is_line) && {
                            let mut rv = out.iter().rev().filter(|l| !matches!(l, Line::Dbg(_)));
                            matches!(rv.next(), Some(Line::Ins(o, a)) if o == "MOVW" && (a.starts_with("A, RW") || a.starts_with("A, VW")))
                                && matches!(rv.next(), Some(Line::Br(po, _, t)) if t == l1 && !po.starts_with("BB"))
                        } {
                            out.push(body[i].clone());
                            i += 1;
                            continue;
                        }
                        // (a compare-branch over a jump with two lines or
                        // more between, a case's emptied statements: left
                        // as it is)
                        if std::env::var("NOINVCKEEP").is_err() && op.starts_with('C') && body[i + 1..k].iter().filter(|l| is_line(l)).count() >= 2 {
                            out.push(body[i].clone());
                            i += 1;
                            continue;
                        }
                        // (a byte's compare with a constant, now branching when
                        // unequal: the compare-branch)
                        let cb = std::env::var("NOINVCB").is_err() && inv == "BNE" && pre.is_empty() && matches!(out.last(), Some(Line::Ins(o, a)) if o == "CMP" && a.starts_with("A, #"));
                        if cb {
                            let Some(Line::Ins(_, a)) = out.pop() else { unreachable!() };
                            out.push(Line::Br("CBNE".into(), format!("{}, ", a), l2.clone()));
                        } else {
                        out.push(Line::Br(inv.into(), pre.clone(), l2.clone()));
                        }
                        // (put back as it was if the branch turns out far)
                        if std::env::var("NOINVFAR").is_err() && !op.starts_with('C') && after_load {
                            let ls: Vec<String> = body[i + 1..k].iter().filter_map(|l| if let Line::Dbg(d) = l { Some(d.clone()) } else { None }).collect();
                            out.push(Line::Dbg(format!("\u{0}inv\t{}\t{}", l1, ls.join("\u{1}"))));
                        }
                        let at = body.iter().position(|l| matches!(l, Line::Label(n) if n == l2));
                        let next = at.and_then(|p| body[p + 1..].iter().find(|l| !matches!(l, Line::Label(_))));
                        // (a jump back, a loop's continue: its line kept)
                        let back = std::env::var("NOINVBACK").is_err() && at.map_or(false, |p| p < i
                            // (or to a jump back, as a continue's label is)
                            || std::env::var("NOINVBACKT").is_err() && matches!(body[p + 1..].iter().find(|l| !matches!(l, Line::Label(_) | Line::Dbg(_))), Some(Line::Br(b, _, t)) if b == "BRA" && body[..i].iter().any(|y| matches!(y, Line::Label(n) if n == t))));
                        let cur = out.iter().rev().find(|l| is_line(l)).cloned();
                        // (within a loop's body: the lines kept too)
                        // (but not for a jump on within it)
                        let inloop = std::env::var("NOINVLOOP").is_err() && body[k..].iter().enumerate().any(|(q, x)| matches!(x, Line::Br(_, _, u) if body[..i].iter().any(|y| matches!(y, Line::Label(n) if n == u))) && !at.map_or(false, |p| p > i && p <= k + q)
                            // (and the code after it reaching that jump back)
                            && (std::env::var("INVLREACH").is_err() || reaches(&body, k + 1, k + q)))
                            // (a return's jump out to the exit: its line dropped)
                            && !(std::env::var("NOINVRET").is_err() && at.map_or(false, |p| p > k && !body[p + 1..].iter().any(|y| matches!(y, Line::Br(..) | Line::Label(_))))
                                && (matches!(body[k + 1..].iter().find(|y| !matches!(y, Line::Label(_)) && !matches!(y, Line::Dbg(d) if d.starts_with('\u{0}'))), Some(l) if is_line(l))
                                    && (body[k + 1..].iter().take_while(|y| matches!(y, Line::Label(_)) || matches!(y, Line::Dbg(d) if d.starts_with('\u{0}'))).all(|y| !matches!(y, Line::Label(n) if n != l1)))));
                        // (the skipped label followed by another's: an
                        // enclosing if's end; its lines dropped; NOINVLAB)
                        let lab_next = std::env::var("NOINVLAB").is_err() && matches!(body[j + 1..].iter().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Label(_)));
                        for l in &body[i + 1..k] {
                            // (not a return's jump out within a loop's body (NOINVLABL))
                            let to_exit = at.map_or(false, |p| p > k && !body[p + 1..].iter().any(|y| matches!(y, Line::Br(..) | Line::Label(_) | Line::Ins(..))));
                            if lab_next && !(inloop && to_exit && next != Some(l) && std::env::var("NOINVLABL").is_err()) {
                                break;
                            }
                            if next == Some(l) || back && cur.as_ref() != Some(l) || inloop && cur.as_ref() != Some(l) {
                                // (kept only for the target's repeat: gone if
                                // the branch turns out far)
                                if std::env::var("NOFARLINE").is_err() && next == Some(l) && !(back && cur.as_ref() != Some(l)) && !(std::env::var("NOFLINLOOP").is_err() && inloop && cur.as_ref() != Some(l)) {
                                    out.push(Line::Dbg("\u{0}fline".into()));
                                }
                                out.push(l.clone());
                            }
                        }
                        i = k + 1;
                        continue;
                    }
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

fn drop_unused_labels(body: Vec<Line>) -> Vec<Line> {
    let used: std::collections::HashSet<String> = body
        .iter()
        .filter_map(|l| match l {
            Line::Br(_, _, t) => Some(t.clone()),
            // (a jump table's entries, its own address)
            Line::Ins(o, a) if o == ".DATA.H" => Some(a.clone()),
            Line::Ins(_, a) if a.contains("#L_") => a.split("#").nth(1).map(|x| x.to_string()),
            _ => None,
        })
        .collect();
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut dropped = false;
    let mut dcase = false;
    for (i, l) in body.iter().cloned().enumerate() {
        if dcase {
            if matches!(l, Line::Label(_)) {
                dcase = false;
            } else {
                continue;
            }
        }
        if matches!(&l, Line::Label(n) if n.starts_with("L_") && !used.contains(n)) {
            if matches!(body.get(i + 1), Some(Line::Dbg(d)) if d == "\u{0}dcase") {
                dcase = true;
            }
            dropped = true;
            continue;
        }
        // (the same line marker on both sides of a dropped label: once)
        if dropped && is_line(&l) && out.last() == Some(&l) && !(std::env::var("NODUPKEEP").is_err() && out.len() >= 2 && matches!(&out[out.len() - 2], Line::Label(m) if body[..i].iter().any(|x| matches!(x, Line::Br(_, _, t) if t == m)))) {
            dropped = false;
            continue;
        }
        dropped = false;
        out.push(l);
    }
    out
}

/// Adjacent labels: one name (the last).
/// A bit field's test marked after the branch at `i` (past labels and
/// line markers).
fn noinv_after(body: &[Line], i: usize) -> bool {
    let mut j = i + 1;
    while let Some(l) = body.get(j) {
        match l {
            Line::Dbg(d) if d.contains("noinv") => return true,
            Line::Dbg(_) | Line::Label(_) if std::env::var("NOINVNEXT").is_err() => j += 1,
            _ => return false,
        }
    }
    false
}

/// A field's value compared (shifted down, compared with a constant): its
/// branch's label kept as a bit test's is.
fn field_cmp_at(body: &[Line], i: usize) -> bool {
    std::env::var("NOFLDKEEP").is_err() && i >= 3
        && matches!(&body[i - 1], Line::Ins(o, a) if o == "CMPW" && a == "A")
        && matches!(&body[i - 2], Line::Ins(o, a) if o == "MOVN" && a.starts_with("A, #"))
        && matches!(&body[i - 3], Line::Ins(o, a) if o == "LSRW" && (a == "A, R0" || std::env::var("NOFLDLSR").is_err() && a == "A"))
}

fn merge_labels(body: Vec<Line>) -> Vec<Line> {
    // (a label only bit branches reach: kept)
    let mut bit_only: std::collections::HashMap<String, bool> = Default::default();
    if std::env::var("NOBITKEEP").is_err() {
        for l in &body {
            if let Line::Br(o, _, t) = l {
                let e = bit_only.entry(t.clone()).or_insert(true);
                *e &= o.starts_with("BB");
            }
        }
    }
    // (a label bit branches reach: kept for them, others passed on)
    let bitany = std::env::var("NOBITANY").is_err();
    let mut bit_any: std::collections::HashSet<String> = Default::default();
    if bitany {
        let fld = std::env::var("NOFLDBR").is_err();
        for (i, l) in body.iter().enumerate() {
            if let Line::Br(o, _, t) = l {
                // (a field's bits tested: AND with a mask, then the branch)
                let field = fld && matches!(o.as_str(), "BNE" | "BEQ") && (noinv_after(&body, i) || field_cmp_at(&body, i));
                if o.starts_with("BB") || field {
                    bit_any.insert(t.clone());
                }
            }
        }
    }
    // (BITNUM, now opt-out: whichever is numbered first)
    let kept_for_bits = |a: &str, b: &str, bit_only: &std::collections::HashMap<String, bool>| -> bool {
        let num = |x: &str| x.get(2..).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0);
        (num(a) > num(b) || std::env::var("NOBITNUM").is_err()) && if bitany { bit_any.contains(a) } else { bit_only.get(a).copied().unwrap_or(false) }
    };
    let mut map_nb: std::collections::HashMap<String, String> = Default::default();
    let num = |x: &str| x.get(2..).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0);
    // (a switch's break line between its end label and the next: dropped
    // when the two are merged)
    let mut body = body;
    if body.iter().any(|l| matches!(l, Line::Dbg(d) if d.contains('\u{8}'))) {
        let mut b2 = Vec::with_capacity(body.len());
        for i in 0..body.len() {
            if let Line::Dbg(d) = &body[i] {
                if d.contains('\u{8}') {
                    let between = match (i.checked_sub(1).map(|j| &body[j]), body.get(i + 1)) {
                        (Some(Line::Label(a)), Some(Line::Label(b))) if a.starts_with("L_") && b.starts_with("L_") => {
                            if kept_for_bits(a, b, &bit_only) || std::env::var("NOBRKNUM").is_err() && num(a) < num(b) && bit_any.contains(a) {
                                map_nb.insert(a.clone(), b.clone());
                                false
                            } else {
                                true
                            }
                        }
                        _ => false,
                    };
                    if !between {
                        b2.push(Line::Dbg(d.replace('\u{8}', "")));
                    }
                    continue;
                }
            }
            b2.push(body[i].clone());
        }
        body = b2;
    }
    // (a chain's closing line: after each label of its run but the last)
    let mut run_lines: Vec<(String, String, bool)> = vec![];
    if body.iter().any(|l| matches!(l, Line::Dbg(d) if d.contains('\u{f}'))) {
        let mut b2: Vec<Line> = Vec::with_capacity(body.len());
        for i in 0..body.len() {
            if let Line::Dbg(d) = &body[i] {
                if d.contains('\u{f}') {
                    // (after a label of its own: none)
                    let mut bit_before = false;
                    let mut any_before = false;
                    for l in b2.iter().rev() {
                        match l {
                            Line::Label(a) => {
                                bit_before |= if bitany && std::env::var("NORUNBO").is_ok() { bit_any.contains(a) } else { bit_only.get(a).copied().unwrap_or(false) };
                                any_before |= bit_any.contains(a);
                            }
                            _ => break,
                        }
                    }
                    let anchor = match body.get(i + 1) {
                        Some(Line::Label(b)) if !bit_before => Some(b.clone()),
                        // (a run going on past its label: from it)
                        Some(Line::Label(b)) if std::env::var("NORUNBB").is_err() && matches!(body.get(i + 2), Some(Line::Label(_))) => { run_lines.push((b.clone(), d.replace('\u{f}', ""), true)); continue; }
                        _ => None,
                    };
                    if let Some(a) = anchor {
                        run_lines.push((a, d.replace('\u{f}', ""), any_before));
                    }
                    continue;
                }
            }
            b2.push(body[i].clone());
        }
        body = b2;
    }
    let mut map = std::collections::HashMap::new();
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let Line::Label(a) = &body[i] {
            let mut j = i;
            while let Some(Line::Label(_)) = body.get(j + 1) {
                j += 1;
            }
            if j > i {
                let Line::Label(last) = &body[j] else { unreachable!() };
                if a.starts_with("L_") && last.starts_with("L_") {
                    for k in i..j {
                        if let Line::Label(n) = &body[k] {
                            // (a later label before an earlier one: both kept)
                            let keep = std::env::var("KEEPLATE").is_ok() && num(n) > num(last) && num(n) < 50000
                                && (std::env::var("KEEPLATE2").is_err() || body.iter().any(|l| matches!(l, Line::Br(_, _, t) if t == n)) && body.iter().any(|l| matches!(l, Line::Br(_, _, t) if t == last)))
                                || kept_for_bits(n, last, &bit_only);
                            if keep {
                                map_nb.insert(n.clone(), last.clone());
                            }
                            if n.starts_with("L_") && !keep {
                                map.insert(n.clone(), last.clone());
                                continue;
                            }
                        }
                        out.push(body[k].clone());
                    }
                    out.push(body[j].clone());
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    let fld = std::env::var("NOFLDBR").is_err();
    let field_at: Vec<bool> = (0..out.len()).map(|i| fld && matches!(&out[i], Line::Br(o, ..) if matches!(o.as_str(), "BNE" | "BEQ")) && (noinv_after(&out, i) || field_cmp_at(&out, i))).collect();
    for (i, l) in out.iter_mut().enumerate() {
        match l {
            Line::Br(o, _, t) => {
                if let Some(n) = map.get(t) {
                    *t = n.clone();
                } else if !o.starts_with("BB") && !field_at[i] {
                    if let Some(n) = map_nb.get(t) {
                        *t = map.get(n).unwrap_or(n).clone();
                    }
                }
            }
            Line::Ins(o, a) if o == ".DATA.H" => {
                if let Some(n) = map.get(a) {
                    *a = n.clone();
                }
            }
            _ => {}
        }
    }
    // (a chain's closing line after its end label: again after each
    // bit-test label following it but the last)
    if std::env::var("NORUN7").is_err() {
        let mut k = 0;
        while k < out.len() {
            if let Line::Dbg(d) = &out[k] {
                if d.contains('\u{7}') && k > 0 && matches!(out[k - 1], Line::Label(_)) {
                    let x = Line::Dbg(d.replace('\u{7}', ""));
                    let mut j = k + 1;
                    while let (Some(Line::Label(l1)), Some(Line::Label(l2))) = (out.get(j), out.get(j + 1)) {
                        if kept_for_bits(l1, l2, &bit_only) && !(std::env::var("NORUN7NB").is_err() && out.iter().any(|l| matches!(l, Line::Br(o, _, t) if t == l1 && o.starts_with("BB")))) {
                            out.insert(j + 1, x.clone());
                            j += 2;
                        } else {
                            j += 1;
                        }
                    }
                    k = j;
                    continue;
                }
            }
            k += 1;
        }
    }
    for (a, x, from_a) in run_lines {
        let a = map.get(&a).cloned().unwrap_or(a);
        let Some(p) = out.iter().position(|l| matches!(l, Line::Label(n) if *n == a)) else { continue };
        let mut s0 = p;
        while s0 > 0 && !from_a && matches!(out[s0 - 1], Line::Label(_)) {
            s0 -= 1;
        }
        let mut e0 = p;
        while matches!(out.get(e0 + 1), Some(Line::Label(_))) {
            e0 += 1;
        }
        for k in (s0..e0).rev() {
            let (Line::Label(l1), Line::Label(l2)) = (&out[k], &out[k + 1]) else { continue };
            if kept_for_bits(l1, l2, &bit_only) {
                out.insert(k + 1, Line::Dbg(x.clone()));
            }
        }
    }
    out
}

/// A jump to the label that follows: gone.
fn drop_jump_next(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    for (i, l) in body.iter().enumerate() {
        if let Line::Br(op, _, t) = l {
            if op == "BRA" {
                let mut j = i + 1;
                let mut hit = false;
                while let Some(x) = body.get(j) {
                    match x {
                        Line::Dbg(d) if d == "\u{0}dead" => break,
                        Line::Dbg(_) => {}
                        Line::Label(n) => {
                            if n == t {
                                hit = true;
                                break;
                            }
                        }
                        _ => break,
                    }
                    j += 1;
                }
                if hit {
                    // (its line marker, after another with no code between: gone too)
                    if std::env::var("NOJNLINE").is_err() && out.len() >= 2 && is_line(&out[out.len() - 1]) && is_line(&out[out.len() - 2]) {
                        out.pop();
                    }
                    continue;
                }
            }
        }
        out.push(l.clone());
    }
    out
}

/// MOVW RWn, A then MOVW A, RWn: the value is still in A (when what
/// follows does not read AH).
/// A label reached only by one conditional branch on a compare of A, the
/// code before it ending in a jump, A loaded from (or stored to) `r` before
/// that compare (or itself at such a label): A holds `r` there.
fn a_held_at(out: &[Line], lab: &str, r: &str, depth: u32) -> bool {
    if depth == 0 {
        return false;
    }
    let Some(li) = out.iter().rposition(|x| matches!(x, Line::Label(y) if y == lab)) else { return false };
    let before = out[..li].iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
    if !matches!(before, Some(Line::Br(o, _, _)) if o == "BRA" || o == "BRA16") {
        return false;
    }
    let refs: Vec<usize> = out.iter().enumerate().filter(|(_, x)| matches!(x, Line::Br(_, _, t) if t == lab)).map(|(k, _)| k).collect();
    if refs.len() != 1 || refs[0] > li {
        return false;
    }
    let bi = refs[0];
    if !matches!(&out[bi], Line::Br(o, p, _) if o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW")) {
        return false;
    }
    let mut seen_cmp = false;
    let mut k = bi;
    while k > 0 {
        k -= 1;
        match &out[k] {
            Line::Dbg(_) => {}
            Line::Ins(o, p) if matches!(o.as_str(), "CMPW" | "CMP") && p.starts_with("A, ") => seen_cmp = true,
            // (an earlier compare's branch: A unchanged)
            Line::Br(o, p, _) if seen_cmp && o != "BRA" && o != "BRA16" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW") => {}
            Line::Ins(o, p) if seen_cmp && o == "MOVW" && (*p == format!("A, {}", r) || *p == format!("{}, A", r)) => return true,
            Line::Label(l2) if seen_cmp => return a_held_at(out, l2, r, depth - 1),
            _ => return false,
        }
    }
    false
}

fn drop_reload(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    // (labels where A holds a register's value, its reload dropped)
    let mut a_at: std::collections::HashMap<String, String> = Default::default();
    for (i, l) in body.iter().enumerate() {
        if let Line::Ins(op, a) = l {
            // (a word just stored through a pointer or to a symbol: A holds it)
            if op == "MOVW" && (a.starts_with("A, @") || a.starts_with("A, _") || a.starts_with("A, S:_")) && !a.contains("+_") && std::env::var("NORLMEM").is_err() {
                let src = &a[3..];
                let prev = out.iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                if matches!(prev, Some(Line::Ins(o, p)) if o == "MOVW" && *p == format!("{}, A", src)) {
                    continue;
                }
            }
            // (a word in memory after a label reached only by a branch on
            // its compare, the code before it ending in a jump: A holds it)
            let byte_ok = std::env::var("RLLABB").is_ok() && op == "MOV";
            if (op == "MOVW" || byte_ok) && ((a.starts_with("A, @RW") || a.starts_with("A, @VW")) && !a.contains('+') || a.starts_with("A, _")) && std::env::var("NORLLABM").is_err() {
                let src = &a[3..];
                if let Some(Line::Label(lab)) = out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))) {
                    let li = out.iter().rposition(|x| matches!(x, Line::Label(y) if y == lab)).unwrap();
                    let before = out[..li].iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                    let jumps_away = matches!(before, Some(Line::Br(o, _, _)) if o == "BRA" || o == "BRA16");
                    let refs: Vec<usize> = out.iter().enumerate().filter(|(_, x)| matches!(x, Line::Br(_, _, t) if t == lab)).map(|(k, _)| k).collect();
                    if jumps_away && refs.len() == 1 && !body[i + 1..].iter().any(|x| matches!(x, Line::Br(_, _, t) if t == lab)) {
                        let bi = refs[0];
                        let conditional = matches!(&out[bi], Line::Br(o, p, _) if o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW"));
                        let mut it = out[..bi].iter().rev().filter(|x| !matches!(x, Line::Dbg(_)));
                        let cmp = if op == "MOV" { "CMP" } else { "CMPW" };
                        let ok = conditional && matches!(it.next(), Some(Line::Ins(o, p)) if o == cmp && p.starts_with("A, ")) && matches!(it.next(), Some(Line::Ins(o, p)) if o == op && p == a);
                        let _ = src;
                        if ok {
                            continue;
                        }
                    }
                }
            }
            // (a long register through a compare with it and its branch:
            // A holds it)
            if op == "MOVL" && (a.starts_with("A, VL") || a.starts_with("A, RL")) && std::env::var("NORLLCMP").is_err() {
                let r = &a[3..];
                let used = |lab: &str| body.iter().any(|x| matches!(x, Line::Br(_, _, t) if t == lab));
                let mut it = out.iter().rev().filter(|x| !matches!(x, Line::Dbg(_)) && !matches!(x, Line::Label(l) if !used(l)));
                let ok = matches!(it.next(), Some(Line::Br(o, p, _)) if o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW"))
                    && matches!(it.next(), Some(Line::Ins(o, p)) if o == "CMPL" && p.starts_with("A, ") && &p[3..] != r)
                    && matches!(it.next(), Some(Line::Ins(o, p)) if o == "MOVL" && (*p == format!("A, {}", r) || *p == format!("{}, A", r)));
                if ok {
                    continue;
                }
            }
            // (a long just stored to a symbol: A holds it)
            if op == "MOVL" && (a.starts_with("A, _") || a.starts_with("A, VL") || std::env::var("NORLLP").is_err() && a.starts_with("A, @") && !a.contains("+_")) && std::env::var("NORLL").is_err() {
                let prev = out.iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                if matches!(prev, Some(Line::Ins(o, p)) if o == "MOVL" && *p == format!("{}, A", &a[3..])) {
                    continue;
                }
            }
            // (a byte just read and kept in a register: A holds it)
            if op == "MOV" && a.starts_with("A, _") && std::env::var("NORLB").is_err() && (std::env::var("NORLBCONV").is_ok() || CONV_G.with(|m| m.borrow().contains(&a[3..]))) {
                let mut it = out.iter().rev().filter(|x| !matches!(x, Line::Dbg(_)));
                if let (Some(Line::Ins(o1, p1)), Some(Line::Ins(o2, p2))) = (it.next(), it.next()) {
                    let next = body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_)));
                    let cb = !matches!(next, Some(Line::Br(o, ..)) if matches!(o.as_str(), "BNE" | "BEQ" | "BNE16" | "BEQ16"));
                    if o1 == "MOVW" && (p1.starts_with("RW") || p1.starts_with("VW")) && p1.ends_with(", A") && o2 == "MOV" && p2 == a && !cb {
                        continue;
                    }
                }
            }
            let swk = std::env::var("NOSWKEEP").is_err() && out.iter().rev().take_while(|x| matches!(x, Line::Dbg(_))).any(|x| matches!(x, Line::Dbg(d) if d == "\u{0}swld"));
            if op == "MOVW" && (a.starts_with("A, VW") || a == "A, RW0") {
                let r = &a[3..];
                let thru = std::env::var("NORLCMP").is_err();
                let skip = |x: &Line| match x {
                    Line::Ins(o, p) => matches!(o.as_str(), "CMPW" | "CMP") && (p.starts_with("A, #") || std::env::var("NORLCMPM").is_err() && p.starts_with("A, ")),
                    Line::Br(o, p, _) => o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW")
                        || std::env::var("NOSWCWB").is_err() && matches!(o.as_str(), "CWBEQ" | "CBEQ"),
                    _ => false,
                };
                // (a bit test's branch: A unchanged)
                let bitb = std::env::var("NORLBB").is_err();
                let skip = |x: &Line| skip(x) || bitb && matches!(x, Line::Br(o, _, _) if o.starts_with("BB"));
                // (through a compare with a constant and its branch: A unchanged)
                let pi = out.iter().rposition(|x| !matches!(x, Line::Dbg(_)) && !(thru && skip(x)));
                let cmp_between = pi.map_or(false, |p| out[p + 1..].iter().any(|x| matches!(x, Line::Ins(o, _) if o.starts_with("CMP")) || std::env::var("NOSWCWB").is_err() && matches!(x, Line::Br(o, _, _) if o == "CWBEQ" || o == "CBEQ")));
                let prev = out.iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                let bb_between = bitb && pi.map_or(false, |p| out[p + 1..].iter().any(|x| matches!(x, Line::Br(o, _, _) if o.starts_with("BB"))));
                // (or a zero test of the register just loaded)
                let zt_between = std::env::var("NORLZT").is_err() && pi.map_or(false, |p| matches!(&out[p], Line::Ins(o, a) if o == "MOVW" && (*a == format!("A, {}", r) || std::env::var("NOZTST").is_err() && !swk && *a == format!("{}, A", r))) && out[p + 1..].iter().any(|x| matches!(x, Line::Br(..))));
                let prev = if cmp_between || bb_between || zt_between { pi.map(|p| &out[p]) } else { prev };
                // (a switch's first read of its value: kept)
                // (unless the value was stored in the prologue)
                let in_prologue = std::env::var("NORLPRO").is_err() && !matches!(body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Br(..))) && out.iter().rposition(|x| !matches!(x, Line::Dbg(_))).map_or(false, |p| !out[..p].iter().any(|x| is_line(x)) && !matches!(out[..p].iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, a)) if o == "MOVW" && a.starts_with("A, @RW3+")));
                // (a store merged at a join just before: not kept)
                let joined = std::env::var("NOSWJOIN").is_err() && {
                    let mut it = out.iter().rev().filter(|l| !matches!(l, Line::Dbg(_)));
                    matches!(it.next(), Some(Line::Ins(o, p)) if o == "MOVW" && *p == format!("{}, A", r)) && (std::env::var("NOJOINANY").is_err() && out.iter().any(|x| is_line(x)) && {
                        let p = out.iter().rposition(|x| !matches!(x, Line::Dbg(_))).unwrap();
                        out[..p].iter().any(|x| is_line(x))
                    } || matches!(it.next(), Some(Line::Label(_))))
                };
                // (or stored there, only compares and their branches since)
                let in_prologue = in_prologue || std::env::var("NOSWPRO").is_err() && cmp_between && pi.map_or(false, |p| matches!(&out[p], Line::Ins(o, q) if o == "MOVW" && *q == format!("{}, A", r)) && !out[..p].iter().any(|x| is_line(x)));
                let crosses_line = (matches!(out.last(), Some(Line::Dbg(d)) if d == "\u{0}keep") || out.iter().rev().take_while(|x| matches!(x, Line::Dbg(_))).any(|x| matches!(x, Line::Dbg(d) if d == "\u{0}keepc"))) && std::env::var("RLX").is_err() && !in_prologue && !joined;
                let prev = if crosses_line { None } else { prev };
                // (a parameter's prologue copy, zero tested at once: read again)
                let ptest = std::env::var("NOPZTEST").is_err() && !swk
                    && matches!(body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Br(o, p, _)) if matches!(o.as_str(), "BEQ" | "BNE") && p.is_empty())
                    && {
                        let mut it = out.iter().rev().filter(|x| !matches!(x, Line::Dbg(_)));
                        matches!(it.next(), Some(Line::Ins(o, q)) if o == "MOVW" && *q == format!("{}, A", r))
                            && matches!(it.next(), Some(Line::Ins(o, q)) if (o == "MOV" || o == "MOVW") && q.starts_with("A, @RW3+"))
                    }
                    && out.iter().rposition(|x| !matches!(x, Line::Dbg(_))).map_or(false, |p| !out[..p].iter().any(|x| is_line(x)));
                let prev = if ptest { None } else { prev };
                // (a switch's value stored, then compared: read again for
                // the next compare)
                let prev = if std::env::var("NOSWSTCMP").is_err() && swk && cmp_between && !in_prologue && matches!(prev, Some(Line::Ins(o, q)) if o == "MOVW" && *q == format!("{}, A", r)) { None } else { prev };
                // (a switch's value at a label reached only by one branch on
                // its compare right after the value was stored: A holds it)
                if let Some(Line::Label(lab)) = prev.filter(|_| std::env::var("NOSWLABST").is_err() && swk) {
                    let li = out.iter().rposition(|x| matches!(x, Line::Label(y) if y == lab)).unwrap();
                    let before = out[..li].iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                    let jumps_away = matches!(before, Some(Line::Br(o, _, _)) if o == "BRA" || o == "BRA16");
                    let refs: Vec<usize> = out.iter().enumerate().filter(|(_, x)| matches!(x, Line::Br(_, _, t) if t == lab)).map(|(k, _)| k).collect();
                    if jumps_away && refs.len() == 1 && !body[i + 1..].iter().any(|x| matches!(x, Line::Br(_, _, t) if t == lab)) {
                        let bi = refs[0];
                        let conditional = matches!(&out[bi], Line::Br(o, p, _) if o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW"));
                        let mut it = out[..bi].iter().enumerate().rev().filter(|(_, x)| !matches!(x, Line::Dbg(_)));
                        let ok = conditional && matches!(it.next(), Some((_, Line::Ins(o, p))) if o == "CMPW" && p.starts_with("A, #")) && matches!(it.next(), Some((k, Line::Ins(o, p))) if o == "MOVW" && (*p == format!("{}, A", r) || *p == format!("A, {}", r)) ) && {
                            // (on the switch's first path: no label since its value was stored)
                            let st = out[..bi].iter().rposition(|x| matches!(x, Line::Ins(o, p) if o == "MOVW" && *p == format!("{}, A", r)));
                            st.map_or(false, |s0| !out[s0..bi].iter().any(|x| matches!(x, Line::Label(_))))
                        };
                        if ok {
                            continue;
                        }
                    }
                }
                // (after a label reached only by one branch on a compare of
                // A, the code before it ending in a jump: A as at the branch)
                if let Some(Line::Label(lab)) = prev.filter(|_| std::env::var("NORLLAB").is_err() && !swk) {
                    let li = out.iter().rposition(|x| matches!(x, Line::Label(y) if y == lab)).unwrap();
                    let before = out[..li].iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                    let jumps_away = matches!(before, Some(Line::Br(o, _, _)) if o == "BRA" || o == "BRA16");
                    let refs: Vec<usize> = out.iter().enumerate().filter(|(_, x)| matches!(x, Line::Br(_, _, t) if t == lab)).map(|(k, _)| k).collect();
                    if jumps_away && refs.len() == 1 && !body[i + 1..].iter().any(|x| matches!(x, Line::Br(_, _, t) if t == lab)) {
                        let bi = refs[0];
                        // (a compare-and-branch: the reload marked, dropped
                        // only if the branch turns out far)
                        let cwb = std::env::var("NORLCW").is_err() && matches!(&out[bi], Line::Br(o, p, _) if o.starts_with("CWB") && p.starts_with("A, #"));
                        let conditional = cwb || matches!(&out[bi], Line::Br(o, p, _) if o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW"));
                        let mut k = bi;
                        let mut seen_cmp = cwb;
                        let mut ok = false;
                        while conditional && k > 0 {
                            k -= 1;
                            match &out[k] {
                                Line::Dbg(_) => {}
                                Line::Ins(o, p) if matches!(o.as_str(), "CMPW" | "CMP") && p.starts_with("A, ") && !seen_cmp => seen_cmp = true,
                                Line::Ins(o, p) if seen_cmp && o == "MOVW" && (*p == format!("A, {}", r) || *p == format!("{}, A", r)) => {
                                    ok = true;
                                    break;
                                }
                                // (or a label where A held it already)
                                Line::Label(l2) if seen_cmp && std::env::var("NOLABCHAIN").is_err() && (a_at.get(l2).map_or(false, |x| x == r) || std::env::var("NORLCHAIN2").is_err() && a_held_at(&out, l2, r, 4)) => {
                                    ok = true;
                                    break;
                                }
                                // (or its zero tested on loading)
                                Line::Ins(o, p) if !seen_cmp && o == "MOVW" && (*p == format!("A, {}", r) || std::env::var("NORLZS").is_err() && *p == format!("{}, A", r)) && std::env::var("NORLZ").is_err() => {
                                    ok = true;
                                    break;
                                }
                                _ => break,
                            }
                        }
                        let next = body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_)));
                        let keep = matches!(next, Some(Line::Ins(o, n)) if (o == "MOV" || o == "MOVW") && n.starts_with('_') && n.ends_with(", A") && std::env::var("NOKEEPRLG").is_err());
                        // (the load testing the value for the branch after it: kept)
                        let zt = std::env::var("NORLLABZT").is_err() && matches!(next, Some(Line::Br(o, p, _)) if o != "BRA" && p.is_empty() && !o.starts_with("BB") && !o.starts_with("CB") && !o.starts_with("CW"));
                        if ok && !zt && (!keep || std::env::var("KEEPRLLAB").is_err()) {
                            if cwb {
                                out.push(Line::Dbg(format!("\u{0}rlcw\t{}", lab)));
                                out.push(l.clone());
                                continue;
                            }
                            a_at.insert(lab.clone(), r.to_string());
                            continue;
                        }
                    }
                }
                let swld = out.iter().rev().take_while(|x| matches!(x, Line::Dbg(_))).any(|x| matches!(x, Line::Dbg(d) if d == "\u{0}swld"));
                let ld = std::env::var("NORLLD").is_err() && if std::env::var("RLLDCMP").is_ok() { !matches!(body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, _)) if o.starts_with("CMP")) } else { !swld };
                if matches!(prev, Some(Line::Ins(o, p)) if o == "MOVW" && (*p == format!("{}, A", r) || ld && (cmp_between || zt_between) && *p == format!("A, {}", r))) {
                    let next = body[i + 1..].iter().find(|x| !matches!(x, Line::Dbg(_)));
                    let reads_ah = matches!(next, Some(Line::Ins(o, n)) if n == "A" && o != "PUSHW" || n.starts_with("A, ") && matches!(o.as_str(), "CMPW" | "CMP"));
                    let reads_ah = reads_ah && !matches!(next, Some(Line::Ins(o, n)) if o == "CMPW" && n != "A");
                    // (a store to a global symbol: the reload kept)
                    let was_load = matches!(prev, Some(Line::Ins(_, p)) if p.starts_with("A, ")) && std::env::var("NORLLDG").is_err();
                    // (an operation on A alone: AH not read)
                    let reads_ah = reads_ah && !((was_load || std::env::var("NORLSHST").is_err()) && std::env::var("NORLSH").is_err() && matches!(next, Some(Line::Ins(o, n)) if n == "A" && matches!(o.as_str(), "LSLW" | "LSRW" | "ASRW" | "NEGW" | "NOTW")));
                    // (only after a call's arguments are dropped)
                    let after_addsp = std::env::var("NOKRLADD").is_ok() || {
                        let mut it = out.iter().rev().filter(|x| !matches!(x, Line::Dbg(_)));
                        let _ = it.next();
                        matches!(it.next(), Some(Line::Ins(o, _)) if o == "ADDSP") || matches!(out.iter().rev().filter(|x| !matches!(x, Line::Dbg(_))).nth(1), Some(Line::Label(_)))
                    };
                    let reads_ah = reads_ah || !was_load && after_addsp && std::env::var("NOKEEPRLG").is_err() && matches!(next, Some(Line::Ins(o, n)) if (o == "MOV" || o == "MOVW") && (n.starts_with('_') || std::env::var("NOKEEPRLGP").is_err() && a.starts_with("A, VW") && (n.starts_with("@VW") || n.starts_with("@RW")) && !n.contains('+')) && n.ends_with(", A"));
                    if !reads_ah {
                        continue;
                    }
                }
            }
        }
        out.push(l.clone());
    }
    out
}

/// A byte stored, then read back for a field's mask: the byte still in
/// A, extended, the mask made a word's.
fn reuse_stored_byte(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let (Line::Ins(o1, a1), Some(Line::Ins(o2, a2))) = (&body[i], body.get(i + 1)) {
            if o1 == "MOV" && o2 == "AND" && a2.starts_with("A, #") {
                if let Some(sym) = a1.strip_prefix("A, ") {
                    let prev = out.iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                    if sym.starts_with('_') && matches!(prev, Some(Line::Ins(o, p)) if o == "MOV" && *p == format!("{}, A", sym)) {
                        if let Ok(m) = a2[4..].parse::<i64>() {
                            // (for a test: the field's own mask)
                            let test = std::env::var("NORSBTST").is_err() && matches!(body[i + 2..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Br(b, ..)) if b == "BEQ" || b == "BNE" || std::env::var("NORSBCW").is_err() && (b.starts_with("CWB") || b.starts_with("CBB")));
                            // (or extended next: the byte's own mask)
                            let test = test || std::env::var("NORSBZX").is_err() && matches!(body[i + 2..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, _)) if o == "ZEXT");
                            out.push(Line::Ins("ZEXT".into(), String::new()));
                            out.push(Line::Ins("ANDW".into(), format!("A, #{}", if test { m } else { (m | 0xFF00) as u16 as i16 as i64 })));
                            i += 2;
                            continue;
                        }
                    }
                }
            }
        }
        // any byte read back just after it was stored: the byte still in A
        if let Line::Ins(o1, a1) = &body[i] {
            if (o1 == "MOV" || o1 == "MOVX") && std::env::var("NORSB").is_err() {
                if let Some(x) = a1.strip_prefix("A, ") {
                    let prev = out.iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                    if !x.starts_with('#') && !x.starts_with("R") && matches!(prev, Some(Line::Ins(o, p)) if o == "MOV" && *p == format!("{}, A", x)) {
                        out.push(Line::Ins(if o1 == "MOV" { "ZEXT" } else { "EXT" }.into(), String::new()));
                        // (through a pointer, then masked for a test: the word masked)
                        if o1 == "MOV" && x.starts_with('@') && std::env::var("NORSBT").is_err() {
                            if let (Some(Line::Ins(o2, a2)), Some(Line::Br(b, ..))) = (body.get(i + 1), body.get(i + 2)) {
                                if o2 == "AND" && a2.starts_with("A, #") && matches!(b.as_str(), "BEQ" | "BNE") {
                                    out.push(Line::Ins("ANDW".into(), a2.clone()));
                                    i += 2;
                                    continue;
                                }
                            }
                        }
                        i += 1;
                        continue;
                    }
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

/// Cross-jumping: when every way into a label (jumps to it, all plain
/// BRA, and the fall from above) ends with the same instructions, those
/// are made once after the label (after its first line marker).
fn cross_jump(mut body: Vec<Line>) -> Vec<Line> {
    let ends = |l: &Line| match l {
        Line::Br(o, a, _) => o == "BRA" && a.is_empty() || o == "JMP",
        Line::Ins(o, _) => matches!(o.as_str(), "RETP" | "RET" | "RETI" | "JMP" | "JMPP" | "BRA16"),
        _ => false,
    };
    let mut guard = 0;
    'again: loop {
        guard += 1;
        if guard > 200 {
            return body;
        }
        for i in 0..body.len() {
            let Line::Label(n) = &body[i] else { continue };
            if !n.starts_with("L_") {
                continue;
            }
            let n = n.clone();
            // the jumps to it: all plain BRA
            let mut preds: Vec<usize> = vec![];
            let mut bad = false;
            for (k, l) in body.iter().enumerate() {
                match l {
                    Line::Br(o, a, t) if *t == n => {
                        if o == "BRA" && a.is_empty() {
                            preds.push(k);
                        } else {
                            bad = true;
                        }
                    }
                    Line::Ins(o, a) if (o == ".DATA.H" && *a == n) || a.ends_with(&format!("#{}", n)) => bad = true,
                    _ => {}
                }
            }
            if bad || preds.is_empty() {
                continue;
            }
            // the fall from above
            let p = (0..i).rev().find(|&k| !matches!(body[k], Line::Dbg(_)));
            let Some(p) = p else { continue };
            match &body[p] {
                Line::Label(_) => continue,
                l if ends(l) => {}
                _ => preds.push(i),
            }
            if preds.len() < 2 {
                continue;
            }
            // each one's instructions back from its end
            let tail = |end: usize| -> Vec<usize> {
                let mut v = vec![];
                let mut k = end;
                while k > 0 {
                    k -= 1;
                    match &body[k] {
                        Line::Dbg(_) => continue,
                        Line::Ins(o, _) if !o.starts_with('.') && !matches!(o.as_str(), "RETP" | "RET" | "RETI" | "JMP" | "JMPP") => v.push(k),
                        _ => break,
                    }
                }
                v
            };
            let tails: Vec<Vec<usize>> = preds.iter().map(|&e| tail(e)).collect();
            let mut m = 0;
            // (a mask as a byte after a byte load, as a word elsewhere: the
            // same once the high byte is zero; merged as the word's
            // (NOXJANDW))
            let mut andw_at: Option<usize> = None;
            loop {
                let Some(&k0) = tails[0].get(m) else { break };
                if tails.iter().all(|t| t.get(m).map_or(false, |&k| body[k] == body[k0])) {
                    m += 1;
                } else if andw_at.is_none() && std::env::var("NOXJANDW").is_err() && {
                    let kk = match &body[k0] { Line::Ins(o, a) if (o == "AND" || o == "ANDW") && a.starts_with("A, #") => Some(a.clone()), _ => None };
                    kk.map_or(false, |kk| kk[4..].parse::<i64>().map_or(false, |v| (0..=255).contains(&v)) && tails.iter().all(|t| match t.get(m).map(|&k| &body[k]) {
                        Some(Line::Ins(o, a)) if o == "ANDW" && *a == kk => true,
                        Some(Line::Ins(o, a)) if o == "AND" && *a == kk => matches!(t.get(m + 1).map(|&k| &body[k]), Some(Line::Ins(o2, a2)) if o2 == "MOV" && a2.starts_with("A, ") && !a2.starts_with("A, #") && !a2.starts_with("A, R") && !a2.contains("@A")),
                        _ => false,
                    }) && tails.iter().any(|t| matches!(t.get(m).map(|&k| &body[k]), Some(Line::Ins(o, _)) if o == "ANDW")))
                } {
                    andw_at = Some(m);
                    m += 1;
                } else {
                    break;
                }
            }
            if m == 0 {
                continue;
            }
            let mut moved: Vec<Line> = tails[0][..m].iter().rev().map(|&k| body[k].clone()).collect();
            if let Some(am) = andw_at {
                let ix = m - 1 - am;
                if let Line::Ins(o, _) = &mut moved[ix] { *o = "ANDW".into(); }
            }
            let mut gone: Vec<usize> = tails.iter().flat_map(|t| t[..m].iter().copied()).collect();
            // (a register reloaded on some paths, just stored from A on the
            // others: the reload merged too)
            if std::env::var("NOXJRELOAD").is_err() {
                let at_m: Vec<Option<&Line>> = tails.iter().map(|t| t.get(m).map(|&k| &body[k])).collect();
                let reg = at_m.iter().find_map(|l| match l { Some(Line::Ins(o, a)) if o == "MOVW" && a.starts_with("A, RW") || o == "MOVW" && a.starts_with("A, VW") => Some(a[3..].to_string()), _ => None });
                if let Some(r) = reg {
                    let load = format!("A, {}", r);
                    let store = format!("{}, A", r);
                    let ok = at_m.iter().all(|l| matches!(l, Some(Line::Ins(o, a)) if o == "MOVW" && (*a == load || *a == store)))
                        && at_m.iter().any(|l| matches!(l, Some(Line::Ins(_, a)) if *a == store));
                    if ok {
                        moved.insert(0, Line::Ins("MOVW".into(), load.clone()));
                        for t in &tails {
                            if matches!(&body[t[m]], Line::Ins(_, a) if *a == load) {
                                gone.push(t[m]);
                            }
                        }
                    }
                }
            }
            // after the label's first line marker
            let mut at = i + 1;
            let mut moved = moved;
            if matches!(body.get(at), Some(Line::Dbg(d)) if d.contains("._LINE")) {
                at += 1;
            } else if body[at..].iter().all(|l| matches!(l, Line::Dbg(_))) {
                // (at the function's end: after the closing line, put out later)
                at = body.len();
                moved.insert(0, Line::Dbg("\u{5}".into()));
            }
            // (the stored register read back next: A holds it)
            // (not within one statement: the arms on the join's own line)
            let line_at = |k: usize| -> Option<String> { (0..k).rev().find_map(|j| match &body[j] { Line::Dbg(d) if d.contains("._LINE") => Some(d.trim_start_matches(|c: char| c < ' ').to_string()), _ => None }) };
            let join_line = match body.get(i + 1) { Some(Line::Dbg(d)) if d.contains("._LINE") => Some(d.trim_start_matches(|c: char| c < ' ').to_string()), _ => None };
            let same_line = std::env::var("NOXJSAME").is_err() && join_line.is_some() && preds.iter().all(|&p| line_at(p) == join_line);
            if std::env::var("NOXJDROP").is_err() && !same_line && moved.iter().filter(|l| !matches!(l, Line::Dbg(_))).count() == 1 {
                if let Some(Line::Ins(o, a)) = moved.last() {
                    if o == "MOVW" && a.ends_with(", A") && (a.starts_with("VW") || a.starts_with("RW") && std::env::var("XJDROPRW").is_ok()) {
                        let load = format!("A, {}", &a[..a.len() - 3]);
                        if let Some(k) = (at..body.len()).find(|&k| !matches!(body[k], Line::Dbg(_))) {
                            if matches!(&body[k], Line::Ins(o2, a2) if o2 == "MOVW" && *a2 == load) {
                                gone.push(k);
                            }
                        }
                    }
                }
            }
            gone.sort();
            let mut out = Vec::with_capacity(body.len());
            for (k, l) in body.iter().enumerate() {
                if k == at {
                    out.extend(moved.iter().cloned());
                }
                if gone.binary_search(&k).is_err() {
                    out.push(l.clone());
                }
            }
            if at == body.len() {
                out.extend(moved.iter().cloned());
            }
            body = out;
            continue 'again;
        }
        return body;
    }
}

fn used_labels(body: &[Line]) -> std::collections::HashSet<String> {
    body.iter()
        .filter_map(|l| match l {
            Line::Br(_, _, t) => Some(t.clone()),
            Line::Ins(o, a) if o == ".DATA.H" => Some(a.clone()),
            Line::Ins(_, a) if a.contains("#L_") => a.split('#').nth(1).map(|x| x.to_string()),
            _ => None,
        })
        .collect()
}

/// A block of line markers and a jump, reached only by one jump and not
/// fallen into: put in that jump's place, its markers with it.
fn move_jump_block(mut body: Vec<Line>) -> Vec<Line> {
    let mut i = 0;
    while i < body.len() {
        let Line::Label(n) = &body[i] else { i += 1; continue };
        if !n.starts_with("L_") || i == 0 {
            i += 1;
            continue;
        }
        // not fallen into
        let before = body[..i].iter().rev().find(|l| !matches!(l, Line::Dbg(_)));
        if !matches!(before, Some(Line::Br(o, a, _)) if (o == "BRA" || o == "BRA16") && a.is_empty()) && !matches!(before, Some(Line::Ins(o, _)) if matches!(o.as_str(), "RET" | "RETP" | "JMP" | "JMPP")) {
            i += 1;
            continue;
        }
        // the labels, the markers, the jump, the markers after
        let mut j = i;
        let mut labels = vec![];
        while let Some(Line::Label(m)) = body.get(j) {
            labels.push(m.clone());
            j += 1;
        }
        let k0 = j;
        while matches!(body.get(j), Some(Line::Dbg(d)) if d.starts_with("._LINE")) {
            j += 1;
        }
        let Some(Line::Br(o, a, t)) = body.get(j) else { i += 1; continue };
        if o != "BRA" || !a.is_empty() || labels.contains(t) || j == k0 {
            i += 1;
            continue;
        }
        let mut e = j + 1;
        while matches!(body.get(e), Some(Line::Dbg(d)) if d.starts_with("._LINE")) {
            e += 1;
        }
        if !matches!(body.get(e), Some(Line::Label(_)) | None) {
            i += 1;
            continue;
        }
        // its one jump
        let refs: Vec<usize> = body.iter().enumerate().filter(|(_, l)| match l {
            Line::Br(_, _, x) => labels.contains(x),
            Line::Ins(_, a) => labels.iter().any(|lb| a.contains(lb.as_str())),
            _ => false,
        }).map(|(k, _)| k).collect();
        let uncond: Vec<usize> = refs.iter().copied().filter(|&k| matches!(&body[k], Line::Br(o, a, _) if (o == "BRA" || o == "BRA16") && a.is_empty())).collect();
        let others_cond = refs.iter().all(|&k| uncond.contains(&k) || matches!(&body[k], Line::Br(o, _, _) if o != "BRA" && o != "BRA16"));
        if uncond.len() != 1 || !matches!(&body[uncond[0]], Line::Br(o, _, _) if o == "BRA") || (uncond[0] >= i && uncond[0] < e) || !(refs.len() == 1 || std::env::var("NOMOVJBC").is_err() && others_cond) {
            i += 1;
            continue;
        }
        let keep_orig = refs.len() > 1;
        let r = uncond[0];
        // (the end of an arm's straight code)
        if !matches!(body[..r].iter().rev().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Ins(o, _)) if !o.starts_with('.')) {
            i += 1;
            continue;
        }
        let block: Vec<Line> = body[k0..e].to_vec();
        if keep_orig {
            let grow = block.len() - 1;
            body.splice(r..r + 1, block);
            i = if r < i { e + grow } else { e };
            continue;
        }
        body.drain(i..e);
        let r = if r > i { r - (e - i) } else { r };
        body.splice(r..r + 1, block);
        i = 0;
    }
    body
}

/// A jump to a jump: to where that one goes. Then a block no one jumps
/// to, after a jump, dropped with its line markers.
fn thread_jumps(mut body: Vec<Line>) -> Vec<Line> {
    let mut map: std::collections::HashMap<String, String> = Default::default();
    // (through an else-if chain's closing line: not a bit test's branch)
    let mut map_nb: std::collections::HashMap<String, String> = Default::default();
    for (i, l) in body.iter().enumerate() {
        if let Line::Label(n) = l {
            if !n.starts_with("L_") {
                continue;
            }
            let mut j = i + 1;
            while matches!(body.get(j), Some(Line::Dbg(_)) | Some(Line::Label(_))) {
                j += 1;
            }
            // (an else-if chain's closing line: kept)
            if body[i + 1..j].iter().any(|l| matches!(l, Line::Dbg(d) if d.contains('\u{7}'))) {
                // (not a label next to another: an empty block's)
                let alone = !matches!(body.get(i + 1), Some(Line::Label(_))) && !(i > 0 && matches!(body.get(i - 1), Some(Line::Label(_))));
                if std::env::var("NOTHRNB").is_err() && alone && !n[2..].parse::<u32>().map_or(false, |k| k >= 50000) {
                    if let Some(Line::Br(o, a, t)) = body.get(j) {
                        if o == "BRA" && a.is_empty() && t != n {
                            map_nb.insert(n.clone(), t.clone());
                        }
                    }
                }
                continue;
            }
            // (a value's own label, numbered apart: kept)
            if n[2..].parse::<u32>().map_or(false, |k| k >= 50000) && std::env::var("THR5").is_err() {
                continue;
            }
            // (a loop's entry jump reached past a break's line: kept)
            if body[i + 1..j].iter().any(|l| matches!(l, Line::Dbg(d) if d == "\u{0}entry")) && body[i + 1..j].iter().filter(|l| is_line(l)).count() >= 2 {
                continue;
            }
            if let Some(Line::Br(o, a, t)) = body.get(j) {
                if o == "BRA" && a.is_empty() && t != n {
                    map.insert(n.clone(), t.clone());
                }
            }
        }
    }
    // (a label falling into another: a jump to it goes on to the last)
    let mut map_ll: std::collections::HashMap<String, String> = Default::default();
    // (through a function's last closing line: any but a bit test's)
    let mut map_ll6: std::collections::HashMap<String, String> = Default::default();
    let mut ll_top: std::collections::HashSet<String> = Default::default();
    if std::env::var("NOTHRLL").is_err() {
        for (i, l) in body.iter().enumerate() {
            if let Line::Label(n) = l {
                if !n.starts_with("L_") {
                    continue;
                }
                let mut j = i + 1;
                let mut last = None;
                let mut own = false;
                while let Some(x) = body.get(j) {
                    match x {
                        // (a label kept apart from the one before it)
                        Line::Dbg(d) if d == "\u{0}keep" => break,
                        Line::Dbg(d) => own |= d.starts_with('\u{6}'),
                        Line::Label(m) if m.starts_with("L_") => last = Some(m.clone()),
                        _ => break,
                    }
                    j += 1;
                }
                if let Some(m) = last {
                    if own {
                        map_ll6.insert(n.clone(), m.clone());
                    }
                    // (a loop's top, jumped back to: not reached past a line)
                    if std::env::var("NOLLTOP").is_err() && body[i + 1..j].iter().any(is_line) && (std::env::var("LLANY").is_ok() || body[j..].iter().any(|l| matches!(l, Line::Br(_, _, t) if *t == m))) {
                        ll_top.insert(n.clone());
                    }
                    map_ll.insert(n.clone(), m);
                }
            }
        }
    }
    if map.is_empty() && map_nb.is_empty() && map_ll.is_empty() && map_ll6.is_empty() {
        return body;
    }
    let resolve = |t: &String| -> String {
        let mut t = t.clone();
        for _ in 0..16 {
            match map.get(&t) {
                Some(n) => t = n.clone(),
                None => break,
            }
        }
        t
    };
    let resolve_nb = |t: &String| -> String {
        let mut t = t.clone();
        for _ in 0..16 {
            match map.get(&t).or_else(|| map_nb.get(&t)) {
                Some(n) => t = n.clone(),
                None => break,
            }
        }
        t
    };
    let llc = std::env::var("NOLLCOND").is_err();
    let field_at: Vec<bool> = (0..body.len()).map(|i| {
        let mut j = i + 1;
        while let Some(l) = body.get(j) {
            match l {
                Line::Dbg(d) if d.contains("noinv") => return true,
                Line::Dbg(_) | Line::Label(_) => j += 1,
                _ => return false,
            }
        }
        false
    }).collect();
    // (labels reaching their jump past another label)
    let thru_label: std::collections::HashSet<String> = (0..body.len()).filter_map(|i| match &body[i] {
        Line::Label(n) => {
            let mut j = i + 1;
            let mut lab = false;
            while let Some(l) = body.get(j) {
                match l {
                    Line::Dbg(_) => {}
                    Line::Label(_) => lab = true,
                    _ => break,
                }
                j += 1;
            }
            (lab && matches!(body.get(j), Some(Line::Br(o, a, _)) if o == "BRA" && a.is_empty())).then(|| n.clone())
        }
        _ => None,
    }).collect();
    // (a field's value compared: as a bit test's branch)
    let field_cmp: Vec<bool> = (0..body.len()).map(|i| {
        std::env::var("NOTHRFLD").is_err() && i >= 4 && matches!(&body[i], Line::Br(o, a, _) if a.is_empty() && (o == "BNE" || o == "BEQ"))
            && matches!(&body[i - 1], Line::Ins(o, a) if o == "CMPW" && a == "A")
            && matches!(&body[i - 2], Line::Ins(o, a) if o == "MOVN" && a.starts_with("A, #"))
            && matches!(&body[i - 3], Line::Ins(o, a) if o == "LSRW" && (a == "A, R0" || std::env::var("NOFLDLSR").is_err() && a == "A"))
        // (or a low field's truth: its bits masked)
        || std::env::var("NOFLDAND").is_err() && i >= 3 && matches!(&body[i], Line::Br(o, a, _) if a.is_empty() && (o == "BNE" || o == "BEQ"))
            && matches!(&body[i - 1], Line::Ins(o, a) if o == "ANDW" && a == "A")
            && matches!(&body[i - 2], Line::Ins(o, a) if o == "MOVN" && a.starts_with("A, #"))
            && matches!(&body[i - 3], Line::Ins(o, a) if o == "MOV" && a.starts_with("A, _"))
    }).collect();
    // (a low field's value compared: masked, then a constant: not on
    // through an else-if chain's closing line)
    let fld_and2: Vec<bool> = (0..body.len()).map(|i| {
        std::env::var("NOFLDAND2").is_err() && i >= 6 && matches!(&body[i], Line::Br(o, a, _) if a.is_empty() && (o == "BNE" || o == "BEQ"))
            && matches!(&body[i - 1], Line::Ins(o, a) if o == "CMPW" && a == "A")
            && matches!(&body[i - 2], Line::Ins(o, a) if o == "MOVN" && a.starts_with("A, #"))
            && matches!(&body[i - 3], Line::Ins(o, a) if o == "ANDW" && a == "A")
            && matches!(&body[i - 4], Line::Ins(o, a) if o == "MOVN" && a.starts_with("A, #"))
            && matches!(&body[i - 5], Line::Ins(o, a) if o == "MOV" && a.starts_with("A, _"))
    }).collect();
    let body_prev = body.clone();
    let mut held: std::collections::HashSet<String> = Default::default();
    let mut hoist: Vec<usize> = vec![];
    for pass in 0..2 {
    for (i, l) in body.iter_mut().enumerate() {
        if let Line::Br(o, _, t) = l {
            if (o == "BRA") != (pass == 1) {
                continue;
            }
            let t0 = t.clone();
            // (a jump to the label next, reaching its own past another
            // label: put before the lines ahead of it)
            if pass == 1 && o == "BRA" && std::env::var("NOBRAHOIST").is_err() && thru_label.contains(t0.as_str()) && {
                let mut ok = false;
                for l in &body_prev[i + 1..] {
                    match l {
                        Line::Dbg(_) | Line::Label(_) if !matches!(l, Line::Label(n) if *n == t0) => {}
                        Line::Label(_) => {
                            ok = true;
                            break;
                        }
                        Line::Br(b, a, u) if b == "BRA" && a.is_empty() && *u == t0 => {}
                        _ => break,
                    }
                }
                ok
            } {
                hoist.push(i);
            }
            // (a jump to the label next, kept for a bit test's branch:
            // left for its drop)
            if std::env::var("NOJNEXTKEEP").is_err() && o == "BRA" && {
                let mut ok = false;
                let mut h = false;
                for l in &body_prev[i + 1..] {
                    match l {
                        Line::Dbg(_) => {}
                        Line::Label(n) => {
                            h |= held.contains(n.as_str());
                            if n == t {
                                ok = h;
                                break;
                            }
                        }
                        Line::Br(b, a, u) if b == "BRA" && a.is_empty() && u == t => {}
                        _ => break,
                    }
                }
                ok
            } {
                continue;
            }
            let fni = field_at[i] && matches!(o.as_str(), "BNE" | "BEQ") && matches!(&body_prev[i.saturating_sub(1)], Line::Ins(p, a) if p == "CMPW" && a == "A");
            *t = if (field_cmp[i] && std::env::var("NOFLDNOTHR").is_err() || o.starts_with("BB") && std::env::var("NOBBNOTHR").is_err() || std::env::var("NOCCNOTHR").is_err() && o != "BRA") && thru_label.contains(t.as_str()) { t.clone() } else if (o.starts_with("BB") || std::env::var("NOFLDTHRSTOP").is_err() && (fni || field_cmp[i])) && std::env::var("NOBBTHRSTOP").is_err() {
                // (a bit test's: up to a label reaching its jump past another)
                let mut t = t.clone();
                for _ in 0..16 {
                    match map.get(&t) {
                        Some(n) => t = n.clone(),
                        None => break,
                    }
                    if thru_label.contains(t.as_str()) {
                        break;
                    }
                }
                t
            } else if o.starts_with("BB") || field_cmp[i] || fld_and2[i] { resolve(t) } else { resolve_nb(t) };
            if pass == 0 && thru_label.contains(t.as_str()) {
                held.insert(t.clone());
            }
            let kept = o != "BRA" && ST_KEEP.with(|m| m.borrow().contains(t.as_str()));
            // (a field compared with a variable, not a constant: on past
            // labels falling into others as any test)
            let fvar = std::env::var("NOFLDVARLL").is_err() && field_at[i] && matches!(o.as_str(), "BNE" | "BEQ")
                && matches!(&body_prev[i.saturating_sub(1)], Line::Ins(p, a) if p == "CMPW" && a == "A")
                && matches!(&body_prev[i.saturating_sub(2)], Line::Ins(p, a) if p.starts_with("MOV") && a.starts_with("A, ") && !a.starts_with("A, #"));
            if kept {
            } else if fld_and2[i] && map_nb.contains_key(t.as_str()) {
            } else if o == "BRA" || llc && !o.starts_with("BB") && (!field_at[i] || fvar) && !field_cmp[i] && map_ll.contains_key(t.as_str()) && !(ll_top.contains(t.as_str()) && *t == t0) {
                if let Some(m) = map_ll.get(t) {
                    *t = resolve_nb(m);
                }
            } else if !o.starts_with("BB") && std::env::var("NOLL6").is_err() && !(std::env::var("NOLL6FLD").is_err() && field_cmp[i]) {
                if let Some(m) = map_ll6.get(t) {
                    *t = resolve_nb(m);
                }
            }
        }
        // (a jump table's entry for a case that only breaks: to the end)
        if let Line::Ins(o, a) = l {
            if pass == 1 && o == ".DATA.H" && std::env::var("NOTBLTHR").is_err() {
                *a = resolve(a);
                // (and on past a label falling into another)
                if std::env::var("NOTBLLL").is_err() {
                    if let Some(m) = map_ll.get(a.as_str()) {
                        *a = resolve_nb(m);
                    }
                }
            }
        }
    }
    }
    for &i in hoist.iter().rev() {
        let mut k = i;
        while k > 0 && matches!(&body[k - 1], Line::Dbg(d) if d.starts_with("._LINE")) {
            k -= 1;
        }
        if k < i && k > 0 && matches!(&body[k - 1], Line::Ins(..)) {
            let b = body.remove(i);
            body.insert(k, b);
        }
    }
    // unreachable blocks
    loop {
        let used = used_labels(&body);
        let mut out: Vec<Line> = Vec::with_capacity(body.len());
        let mut i = 0;
        let mut changed = false;
        while i < body.len() {
            if let Line::Label(n) = &body[i] {
                let after_jump = matches!(out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Br(o, a, _)) if o == "BRA" && a.is_empty())
                    || std::env::var("NOTBLLL").is_err() && matches!(out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, _)) if o == ".DATA.H");
                if n.starts_with("L_") && !used.contains(n) && after_jump {
                    i += 1;
                    let b0 = i;
                    while i < body.len() && !matches!(body[i], Line::Label(_)) {
                        i += 1;
                    }
                    // (a loop's entry jump alone: its lines kept)
                    let blk = &body[b0..i];
                    if std::env::var("NODEADENTRY").is_err() && blk.iter().any(|l| matches!(l, Line::Dbg(d) if d == "\0entry")) && blk.iter().all(|l| matches!(l, Line::Dbg(_) | Line::Br(..))) && blk.iter().filter(|l| matches!(l, Line::Br(..))).count() == 1 {
                        out.extend(blk.iter().filter(|l| matches!(l, Line::Dbg(d) if d.starts_with("._LINE"))).cloned());
                    }
                    changed = true;
                    continue;
                }
            }
            out.push(body[i].clone());
            i += 1;
        }
        body = out;
        if !changed {
            break;
        }
    }
    body
}

/// Instructions after an unconditional jump, before the next label:
/// never reached (line markers kept).
fn drop_after_jump(body: Vec<Line>) -> Vec<Line> {
    if std::env::var("NODAJ").is_ok() {
        return body;
    }
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut dead = false;
    for l in body {
        match &l {
            Line::Label(_) | Line::Raw(_) => dead = false,
            Line::Ins(..) | Line::Br(..) if dead => continue,
            _ => {}
        }
        if let Line::Br(o, a, _) = &l {
            if o == "BRA" && a.is_empty() {
                dead = true;
            }
        }
        out.push(l);
    }
    out
}

/// A label no one jumps to before nothing but line markers: gone with
/// them.
fn drop_empty_blocks(body: Vec<Line>) -> Vec<Line> {
    // (a table's entry before nothing but line markers: the next label)
    let jumped: std::collections::HashSet<String> = body.iter().filter_map(|l| match l {
        Line::Br(_, _, t) => Some(t.clone()),
        _ => None,
    }).collect();
    let mut map: std::collections::HashMap<String, String> = Default::default();
    for i in 0..body.len() {
        if let Line::Label(n) = &body[i] {
            if n.starts_with("L_") && !jumped.contains(n) {
                let mut j = i + 1;
                while matches!(body.get(j), Some(l) if is_line(l) || matches!(l, Line::Dbg(d) if d.starts_with("\u{0}elb"))) {
                    j += 1;
                }
                if j > i + 1 {
                    if let Some(Line::Label(m)) = body.get(j) {
                        map.insert(n.clone(), m.clone());
                    }
                }
            }
        }
    }
    let mut body = body;
    if !map.is_empty() {
        let resolve = |t: &String| -> String {
            let mut t = t.clone();
            while let Some(n) = map.get(&t) {
                t = n.clone();
            }
            t
        };
        for l in body.iter_mut() {
            if let Line::Ins(o, a) = l {
                if o == ".DATA.H" {
                    *a = resolve(a);
                }
            }
        }
    }
    let used = used_labels(&body);
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let Line::Label(n) = &body[i] {
            if n.starts_with("L_") && !used.contains(n) {
                let mut j = i + 1;
                while matches!(body.get(j), Some(Line::Dbg(d)) if is_line(&Line::Dbg(d.clone())) || d.starts_with("\u{0}elb")) {
                    j += 1;
                }
                if j > i + 1 && matches!(body.get(j), Some(Line::Label(_))) {
                    // (a line marked as a block's close: kept, after the label)
                    if std::env::var("NOKEEPELB").is_err() && matches!(&body[i + 1], Line::Dbg(d) if d == "\u{0}elb") && body[i + 2..j].iter().all(|l| is_line(l)) && j > i + 2 && matches!(body.get(j + 1), Some(Line::Label(_))) {
                        out.push(body[j].clone());
                        out.extend(body[i + 1..j].iter().cloned());
                        i = j + 1;
                        continue;
                    }
                    i = j;
                    continue;
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

fn ptrace(k: usize, body: &[Line]) {
    if let Ok(n) = std::env::var("PTDUMP") {
        if let Some(i) = body.iter().position(|l| matches!(l, Line::Label(x) if *x == n)) {
            let w: usize = std::env::var("PTW").ok().and_then(|x| x.parse().ok()).unwrap_or(5); eprintln!("PD {} {:?}", k, &body[i.saturating_sub(4)..(i + w).min(body.len())]);
        }
    }
    if let Ok(n) = std::env::var("PTRACE") {
        let c = body.iter().filter(|l| format!("{:?}", l).contains(&n)).count();
        eprintln!("PT {} {}", k, c);
    }
}

/// A field's value merged from two loads at a join: masked as a word.
fn tail_andw(mut body: Vec<Line>) -> Vec<Line> {
    let prev_ins = |b: &[Line], i: usize| (0..i).rev().find(|&j| !matches!(b[j], Line::Dbg(_))).map(|j| b[j].clone());
    let is_load = |l: Option<Line>| matches!(l, Some(Line::Ins(o, a)) if (o == "MOV" || o == "MOVW") && a.starts_with("A, ") && a != "A, #0");
    for i in 0..body.len() {
        let Line::Label(l) = &body[i] else { continue };
        let l = l.clone();
        let Some(k) = (i + 1..body.len()).find(|&j| !matches!(body[j], Line::Dbg(_))) else { continue };
        if !matches!(&body[k], Line::Ins(o, a) if o == "AND" && a.starts_with("A, #")) || !matches!(body.get(k + 1), Some(Line::Ins(o, a)) if o == "ORW" && a.starts_with("A, RW")) {
            continue;
        }
        if !is_load(prev_ins(&body, i)) {
            continue;
        }
        let jumps: Vec<usize> = (0..body.len()).filter(|&j| matches!(&body[j], Line::Br(o, _, t) if o == "BRA" && *t == l)).collect();
        if jumps.is_empty() || !jumps.iter().all(|&j| is_load(prev_ins(&body, j))) {
            continue;
        }
        if let Line::Ins(o, _) = &mut body[k] {
            *o = "ANDW".into();
        }
    }
    body
}

pub fn peephole(body: Vec<Line>) -> Vec<Line> {
    if std::env::var("NOPEEP").is_ok() {
        return body;
    }
    if std::env::var("DUMPPRE").is_ok() {
        for l in &body {
            eprintln!("PRE {:?}", l);
        }
    }
    let body = if std::env::var("NOIXDIST").is_err() { index_distribute(body) } else { body };
    // (a long stored, read back and stored again in the same register: once
    // (NOLSTTWICE))
    let body = if std::env::var("NOLSTTWICE").is_err() {
        let mut out: Vec<Line> = Vec::with_capacity(body.len());
        for l in body {
            if let Line::Ins(o, a) = &l {
                let n = out.len();
                if o == "MOVL" && a.ends_with(", A") && n >= 2 {
                    let r = &a[..a.len() - 3];
                    if matches!(&out[n - 1], Line::Ins(o1, a1) if o1 == "MOVL" && *a1 == format!("A, {}", r)) && matches!(&out[n - 2], Line::Ins(o2, a2) if o2 == "MOVL" && a2 == a) {
                        out.pop();
                        continue;
                    }
                }
            }
            out.push(l);
        }
        out
    } else { body };
    ptrace(1, &body);
    let mut body = drop_reload(body);
    // (a long stored to the frame and saved in a register: saved first)
    if std::env::var("NOLCSE").is_err() {
        for i in 0..body.len().saturating_sub(1) {
            let st = matches!(&body[i], Line::Ins(o, a) if o == "MOVL" && a.starts_with("@RW3+-") && a.ends_with(", A"));
            let sv = matches!(&body[i + 1], Line::Ins(o, a) if o == "MOVL" && a.starts_with("RL") && a.ends_with(", A"));
            if st && sv {
                body.swap(i, i + 1);
            }
        }
    }
    ptrace(2, &body);
    let body = reuse_stored_byte(body);
    ptrace(3, &body);
    ST_KEEP.with(|m| m.borrow_mut().clear());
    let body = if std::env::var("NOSTOPP").is_err() { same_test_k(body, true) } else { body };
    let body = drop_unused_labels(body);
    ptrace(4, &body);
    let body = merge_bits(body);
    ptrace(5, &body);
    // (an empty loop's jump to its test, over the body's label: gone first)
    let body = if std::env::var("NOJNEARLY").is_err() {
        let mut out: Vec<Line> = Vec::with_capacity(body.len());
        for (i, l) in body.iter().enumerate() {
            if let Line::Br(op, a, t) = l {
                if op == "BRA" && a.is_empty() {
                    let mut j = i + 1;
                    let mut labs = vec![];
                    let mut hit = None;
                    while let Some(x) = body.get(j) {
                        match x {
                            Line::Dbg(_) => {}
                            Line::Label(n) if n == t => {
                                hit = Some(j);
                                break;
                            }
                            Line::Label(n) => labs.push(n.clone()),
                            _ => break,
                        }
                        j += 1;
                    }
                    if let Some(h) = hit {
                        if !labs.is_empty() && labs.iter().all(|n| body[h..].iter().any(|x| matches!(x, Line::Br(_, _, u) if u == n))) {
                            continue;
                        }
                    }
                }
            }
            out.push(l.clone());
        }
        drop_unused_labels(out)
    } else { body };
    let body = if std::env::var("NOMOVJB").is_err() { move_jump_block(body) } else { body };
    let body = if std::env::var("NOINVPRE").is_err() { invert_over(body) } else { body };
    let body = if std::env::var("NOTHR0").is_err() { thread_jumps(body) } else { body };
    ptrace(6, &body);
    let body = merge_labels(body);
    ptrace(7, &body);
    let body = invert_over(body);
    ptrace(8, &body);
    let body = thread_jumps(body);
    let body = if std::env::var("NOSAMETEST").is_err() { same_test(body) } else { body };
    let body = if std::env::var("NOREDTEST").is_err() && OPT_LEVEL.with(|l| l.get()) >= 3 { red_test(body) } else { body };
    let body = if std::env::var("NOPASSTEST").is_err() && OPT_LEVEL.with(|l| l.get()) >= 3 { passed_test(body) } else { body };
    let body = if std::env::var("NOELSESINK").is_err() { else_sink(body) } else { body };
    ptrace(9, &body);
    let mut body = drop_jump_next(body);
    ptrace(10, &body);
    loop {
        let n = body.len();
        body = drop_jump_next(body);
    ptrace(11, &body);
        if body.len() == n {
            break;
        }
    }
    let body = drop_empty_blocks(body);
    ptrace(12, &body);
    let body = drop_after_jump(body);
    ptrace(13, &body);
    let body = merge_labels(body);
    ptrace(14, &body);
    let body = if std::env::var("NODUL2").is_err() { drop_unused_labels(body) } else { body };
    ptrace(15, &body);
    let body = if std::env::var("NOINV2").is_err() { invert_over(body) } else { body };
    ptrace(16, &body);
    let body = if std::env::var("NOPDEARLY").is_err() && std::env::var("NOPDIRECT").is_err() { param_direct(body) } else { body };
    let lxfirst = std::env::var("NOLXFIRST").is_err() && std::env::var("NOLOOPX").is_err() && !(IN_LATE.with(|l| l.get()) && std::env::var("LATELOOPX").is_err());
    let body = if lxfirst { loop_exit_jump(body) } else { body };
    let body = if std::env::var("NOXJUMP").is_err() { drop_reload(cross_jump(body)) } else { body };
    let body = if std::env::var("NOTAILANDW").is_err() { tail_andw(body) } else { body };
    ptrace(17, &body);
    let body = if std::env::var("NORSBX").is_err() { reuse_stored_byte(body) } else { body };
    ptrace(18, &body);
    let body = if !lxfirst && std::env::var("NOLOOPX").is_err() && !(IN_LATE.with(|l| l.get()) && std::env::var("LATELOOPX").is_err()) { loop_exit_jump(body) } else { body };
    ptrace(19, &body);
    let body = if std::env::var("NODEADIX").is_err() && OPT_LEVEL.with(|l| l.get()) >= 1 { dead_index_movea(body) } else { body };
    let body = if std::env::var("NOPDIRECT").is_err() { param_direct(body) } else { body };
    ptrace(20, &body);
    let body = drop_unused_labels(body);
    if std::env::var("NOBLK128").is_err() && OPT_LEVEL.with(|l| l.get()) >= 1 { block_line_128(body) } else { body }
}

/// A straight run of more than 128 statements: the 129th's line marked
/// again after its code.
fn block_line_128(body: Vec<Line>) -> Vec<Line> {
    let is_line = |l: &Line| matches!(l, Line::Dbg(d) if d.starts_with("._LINE"));
    let mut out: Vec<Line> = Vec::with_capacity(body.len() + 2);
    let mut n = 0usize;
    let mut pending: Option<Line> = None;
    for l in body.into_iter() {
        match &l {
            Line::Label(_) => {
                if let Some(p) = pending.take() { out.push(p); }
                n = 0;
            }
            Line::Br(..) => {
                if let Some(p) = pending.take() { out.push(p); }
            }
            Line::Dbg(_) if is_line(&l) => {
                if let Some(p) = pending.take() { out.push(p); }
                n += 1;
                if n % 128 == 1 && n > 1 {
                    pending = Some(l.clone());
                }
            }
            _ => {}
        }
        let br = matches!(l, Line::Br(..));
        out.push(l);
        if br {
            n = 0;
        }
    }
    if let Some(p) = pending.take() { out.push(p); }
    out
}

/// A store through `@VWn+sym` (n a variable's register, dead after):
/// the element's address made in VWn first, by MOVEA.
/// A register plus a symbol's address, pushed or stored as it is: made
/// with MOVEA through the register.
pub fn addr_movea(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let (Line::Ins(o1, a1), Some(Line::Ins(o2, a2))) = (&body[i], body.get(i + 1)) {
            let r = a1.strip_prefix("A, ").filter(|r| o1 == "MOVW" && (r.starts_with("VW") || r.starts_with("RW")) && matches!(&r[2..], "0" | "1" | "2" | "3"));
            let sym = a2.strip_prefix("A, #_").filter(|_| o2 == "ADDW");
            if let (Some(r), Some(sym)) = (r, sym) {
                let next = body[i + 2..].iter().find(|x| !matches!(x, Line::Dbg(_)));
                let used = matches!(next, Some(Line::Ins(o, a)) if o == "PUSHW" && a == "A" || o == "MOVW" && a.ends_with(", A") && !a.starts_with('A'));
                if used {
                    out.push(Line::Ins("MOVEA".into(), format!("A, @{}+_{}", r, sym)));
                    i += 2;
                    continue;
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

/// `MOVEA RWa, X` then `MOVEA RWb, X` (a, b of RW4, RW5): the second
/// gone, RWb read as RWa up to the statement's end.
pub fn movea_twice(mut body: Vec<Line>) -> Vec<Line> {
    let mut i = 0;
    while i + 1 < body.len() {
        if let (Line::Ins(o1, a1), Line::Ins(o2, a2)) = (&body[i], &body[i + 1]) {
            if o1 == "MOVEA" && o2 == "MOVEA" {
                if let (Some((ra, x1)), Some((rb, x2))) = (a1.split_once(", "), a2.split_once(", ")) {
                    if x1 == x2 && ra != rb && matches!(ra, "RW4" | "RW5") && matches!(rb, "RW4" | "RW5") && !x1.contains(ra) {
                        let (ra, rb) = (ra.to_string(), rb.to_string());
                        let mut j = i + 2;
                        let mut ok = true;
                        while j < body.len() {
                            match &body[j] {
                                Line::Ins(_, a) if a.starts_with(&format!("{},", rb)) || a.starts_with(&format!("{},", ra)) => { ok = false; break; }
                                Line::Ins(..) => {}
                                _ => break,
                            }
                            j += 1;
                        }
                        if ok {
                            body.remove(i + 1);
                            for l in &mut body[i + 1..j - 1] {
                                if let Line::Ins(_, a) = l {
                                    *a = a.replace(&format!("@{}", rb), &format!("@{}", ra));
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    body
}

fn dead_index_movea(mut body: Vec<Line>) -> Vec<Line> {
    let mentions = |a: &str, r: &str| {
        let mut k = 0;
        while let Some(p) = a[k..].find(r) {
            let e = k + p + r.len();
            if !a[e..].starts_with(|c: char| c.is_ascii_digit()) {
                return true;
            }
            k = e;
        }
        false
    };
    let mut i = 1;
    while i < body.len() {
        let hit = match (&body[i - 1], &body[i]) {
            (Line::Ins(o1, a1), Line::Ins(o2, a2)) if (o1 == "MOV" || o1 == "MOVW" || o1 == "MOVN") && a1.starts_with("A, ") && !a1.contains('@') && (o2 == "MOV" || o2 == "MOVW") && a2.starts_with("@VW") && a2.ends_with(", A") => {
                let addr = &a2[..a2.len() - 3];
                match addr[1..].split_once('+') {
                    Some((r, sym)) if sym.starts_with('_') && !sym.contains('+') && !mentions(a1, r) => Some((r.to_string(), sym.to_string())),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((r, sym)) = hit {
            // dead after: written before read, or the end reached
            let mut dead = true;
            for l in &body[i + 1..] {
                match l {
                    Line::Ins(o, a) => {
                        if a.starts_with(&format!("{}, ", r)) && (o == "MOVW" || o == "MOVN" || o == "MOV" || o == "MOVEA") && !mentions(&a[r.len() + 2..], &r) {
                            if std::env::var("NODEADIXEND").is_err() {
                                dead = false;
                            }
                            break;
                        }
                        if mentions(a, &r) {
                            dead = false;
                            break;
                        }
                    }
                    Line::Label(_) | Line::Br(..) => {
                        dead = false;
                        break;
                    }
                    _ => {}
                }
            }
            if dead {
                let Line::Ins(o2, _) = body[i].clone() else { unreachable!() };
                body[i] = Line::Ins(o2, format!("@{}, A", r));
                body.insert(i - 1, Line::Ins("MOVEA".into(), format!("{}, @{}+{}", r, r, sym)));
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    body
}

/// `sym[x - c]` (scaled by shifts): x scaled, then c times the scale
/// less the member's offset taken off, then the bare symbol added.
fn index_distribute(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        // the constant taken off
        let (c, n0) = match (&body[i], body.get(i + 1)) {
            (Line::Ins(o, a), Some(Line::Ins(o2, a2))) if o == "MOVN" && o2 == "SUBW" && a2 == "A" => (a.strip_prefix("A, #").and_then(|x| x.parse::<i64>().ok()), 2),
            (Line::Ins(o, a), _) if o == "SUBW" && a.starts_with("A, #") => (a[4..].parse::<i64>().ok(), 1),
            _ => (None, 0),
        };
        if let Some(c) = c {
            let mut j = i + n0;
            let mut sh = 0u32;
            while matches!(body.get(j), Some(Line::Ins(o, a)) if o == "LSLW" && a == "A") {
                sh += 1;
                j += 1;
            }
            let add = match body.get(j) {
                Some(Line::Ins(o, a)) if o == "ADDW" && a.starts_with("A, #_") => {
                    let t = &a[4..];
                    match t.split_once('+') {
                        Some((s, m)) => m.parse::<i64>().ok().map(|m| (s.to_string(), m)),
                        None if !t.contains('-') => Some((t.to_string(), 0)),
                        None => None,
                    }
                }
                _ => None,
            };
            if let (true, Some((sym, m))) = (sh > 0, add) {
                for _ in 0..sh {
                    out.push(Line::Ins("LSLW".into(), "A".into()));
                }
                let net = (c << sh) - m;
                if (1..=15).contains(&net) {
                    out.push(Line::Ins("MOVN".into(), format!("A, #{}", net)));
                    out.push(Line::Ins("SUBW".into(), "A".into()));
                } else if net != 0 {
                    out.push(Line::Ins("SUBW".into(), format!("A, #{}", net)));
                }
                out.push(Line::Ins("ADDW".into(), format!("A, #{}", sym)));
                i = j + 1;
                continue;
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

/// A stored to two registers in a row: the second copied from the first.
/// A register copied to itself (marked by codegen): dropped, when what
/// follows sets A afresh.
pub fn drop_selfcp(body: &mut Vec<Line>) {
    let mut i = 0;
    while i < body.len() {
        if !matches!(&body[i], Line::Dbg(d) if d == "\u{0}selfcp") { i += 1; continue; }
        let ins: Vec<usize> = (i + 1..body.len()).filter(|&j| !matches!(body[j], Line::Dbg(_))).take(2).collect();
        let pair = ins.len() == 2 && match (&body[ins[0]], &body[ins[1]]) {
            (Line::Ins(o1, a1), Line::Ins(o2, a2)) => o1 == "MOVW" && o2 == "MOVW" && a1.strip_prefix("A, ").map_or(false, |r| r.starts_with("RW") && *a2 == format!("{}, A", r)),
            _ => false,
        };
        // (what follows: A set afresh, through a jump and labels)
        let fresh = pair && {
            let mut j = ins[1] + 1;
            let mut hops = 0;
            loop {
                match body.get(j) {
                    Some(Line::Dbg(_)) | Some(Line::Label(_)) => j += 1,
                    Some(Line::Br(o, a, t)) if o == "BRA" && a.is_empty() && hops == 0 => {
                        hops += 1;
                        match body.iter().position(|l| matches!(l, Line::Label(n) if n == t)) { Some(k) => j = k + 1, None => break false }
                    }
                    Some(Line::Ins(o, a)) => break matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVL") && a.starts_with("A, ") && !a.contains("@A") && body.iter().skip(j + 1).filter(|l| !matches!(l, Line::Dbg(_))).next().map_or(false, |n| matches!(n, Line::Ins(o2, a2) if matches!(o2.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVL") && a2.starts_with("A, ") && !a2.contains("@A") || o2 == "CALLP")),
                    _ => break false,
                }
            }
        };
        if fresh {
            body.remove(ins[1]);
            body.remove(ins[0]);
        }
        body.remove(i);
    }
}

pub fn reg_copy(mut body: Vec<Line>) -> Vec<Line> {
    let reg = |x: &str| (x.starts_with("VW") || x.starts_with("RW")) && x[2..].parse::<u32>().is_ok();
    for i in 1..body.len() {
        let mut j = i - 1;
        while j > 0 && matches!(body[j], Line::Dbg(_)) {
            j -= 1;
        }
        let first = match &body[j] {
            Line::Ins(o, a) if o == "MOVW" && j < i => a.strip_suffix(", A").filter(|r| reg(r)).map(|r| r.to_string()),
            _ => None,
        };
        if let (Some(r1), Line::Ins(o, a)) = (first, &mut body[i]) {
            if o == "MOVW" {
                if let Some(r2) = a.strip_suffix(", A").filter(|r| reg(r)).map(|r| r.to_string()) {
                    if r2 != r1 {
                        *a = format!("{}, {}", r2, r1);
                    }
                }
            }
        }
    }
    body
}

/// A parameter loaded into its register: straight from the frame, not
/// through A (when what follows does not read A).
fn param_direct(body: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let (Line::Ins(o1, a1), Some(Line::Ins(o2, a2))) = (&body[i], body.get(i + 1)) {
            // (a word parameter's entry copy, A read next: copied direct, A
            // loaded from the copy)
            if std::env::var("NOPDPARAM").is_err() && i == 0 && o1 == "MOVW" && o2 == "MOVW" && matches!(body[i + 2..].iter().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, a)) if o == "PUSHW" && a == "A") {
                if let (Some(src), Some(r)) = (a1.strip_prefix("A, ").filter(|x| x.starts_with("@RW3+")), a2.strip_suffix(", A")) {
                    if (r.starts_with("VW") || r.starts_with("RW")) && r[2..].parse::<u32>().is_ok() {
                        out.push(Line::Ins("MOVW".into(), format!("{}, {}", r, src)));
                        i += 2;
                        while matches!(body.get(i), Some(Line::Dbg(_))) {
                            out.push(body[i].clone());
                            i += 1;
                        }
                        out.push(Line::Ins("MOVW".into(), format!("A, {}", r)));
                        continue;
                    }
                }
            }
            if o1 == "MOVW" && o2 == "MOVW" {
                let src_any = a1.strip_prefix("A, ").filter(|x| std::env::var("NOMDIRECT").is_err() && (x.starts_with('_') && !x.contains(':') || x.starts_with("@RW") && x.len() >= 4 || (x.starts_with("RW") || x.starts_with("VW")) && x[2..].parse::<u32>().is_ok()));
                if let (Some(src), Some(r), false) = (src_any, a2.strip_suffix(", A"), a1.starts_with("A, @RW3+")) {
                    let reg = (r.starts_with("VW") || r.starts_with("RW")) && r[2..].parse::<u32>().is_ok();
                    let lab = std::env::var("NOPDLAB").is_err();
                    let mut ins = body[i + 2..].iter().filter(|x| !matches!(x, Line::Dbg(_)) && !(lab && matches!(x, Line::Label(_))));
                    let next = ins.next();
                    // (a load into A then an operation on both: the old A read)
                    let then_both = std::env::var("NOPDBOTH").is_err() && matches!(ins.next(), Some(Line::Ins(_, a)) if a == "A");
                    let a_dead = !then_both && match next {
                        Some(Line::Ins(o, a)) => {
                            matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVN" | "MOVX" | "MOVEA") && a.starts_with("A, ") && !a[3..].contains('A')
                                || matches!(o.as_str(), "CALLP" | "CALL" | "INC" | "DEC" | "INCW" | "DECW" | "SETB" | "CLRB") && !a.starts_with('A') && !a.contains(", A")
                        }
                        Some(Line::Br(o, p, _)) => o == "BRA" && p.is_empty(),
                        _ => false,
                    };
                    // (a register's word into RW4 before a long loaded:
                    // through A as it was (NOMDLONG))
                    let rl = std::env::var("NOMDLONG").is_err() && (r == "RW4" || r == "VW4") && (src.starts_with("RW") || src.starts_with("VW")) && matches!(next, Some(Line::Ins(o, a)) if o == "MOVL" && (a.starts_with("A, RL") || a.starts_with("A, VL")));
                    // (not a register to itself; not through the register written)
                    if reg && a_dead && !rl && src != r && !src.contains(&format!("@{}", r)) {
                        out.push(Line::Ins("MOVW".into(), format!("{}, {}", r, src)));
                        i += 2;
                        continue;
                    }
                }
                if let (Some(src), Some(r)) = (a1.strip_prefix("A, @RW3+"), a2.strip_suffix(", A")) {
                    let reg = (r.starts_with("VW") || r.starts_with("RW")) && r[2..].parse::<u32>().is_ok();
                    // (a label passed too, as above; NOPDLAB2)
                    let lab2 = std::env::var("NOPDLAB2").is_err();
                    let next = body[i + 2..].iter().find(|x| !matches!(x, Line::Dbg(_)) && !(lab2 && matches!(x, Line::Label(_))));
                    let a_dead = match next {
                        Some(Line::Ins(o, a)) => {
                            matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVN" | "MOVX" | "MOVEA") && a.starts_with("A, ") && !a[3..].contains('A')
                                || o.starts_with("MOV") && !a.contains('A') && !a.contains("RW")
                                || matches!(o.as_str(), "CALLP" | "CALL" | "INC" | "DEC" | "INCW" | "DECW" | "SETB" | "CLRB") && !a.starts_with('A') && !a.contains(", A")
                        }
                        Some(Line::Br(o, p, _)) => o == "BRA" && p.is_empty(),
                        _ => false,
                    };
                    // (a local's slot too (NOPDNEG))
                    if reg && a_dead && (src.parse::<u32>().is_ok() || std::env::var("NOPDNEG").is_err() && src.parse::<i32>().is_ok()) {
                        out.push(Line::Ins("MOVW".into(), format!("{}, @RW3+{}", r, src)));
                        i += 2;
                        continue;
                    }
                }
            }
        }
        out.push(body[i].clone());
        i += 1;
    }
    out
}

/// A loop's test branching back with a jump out after it: the test made the
/// jump out, the loop closed by the jump back (as the original leaves it
/// when the exit label goes straight to a jump).
thread_local! {
    /// (the body labels of loops a break directly follows)
    pub static LXSW: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}
fn loop_exit_jump(mut body: Vec<Line>) -> Vec<Line> {
    let pos: std::collections::HashMap<String, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.clone(), i)) } else { None }).collect();
    let mut i = 0;
    while i < body.len() {
        if let Line::Br(op, pre, l1) = &body[i] {
            if let Some(inv) = invert(op) {
                let back = pos.get(l1).map_or(false, |&p| p < i);
                let mut k = i + 1;
                while k < body.len() && matches!(body[k], Line::Dbg(_)) {
                    k += 1;
                }
                if back && pre.is_empty() {
                    if let Some(Line::Br(b, bp, l2)) = body.get(k) {
                        // (a loop entered at its test by a jump: left as it is)
                        let entered = std::env::var("NOLXENTRY").is_err() && {
                            let top = pos[l1];
                            let mut p = top;
                            while p > 0 && matches!(body[p - 1], Line::Dbg(_)) { p -= 1; }
                            p > 0 && matches!(&body[p - 1], Line::Br(o, _, t) if o == "BRA" && pos.get(t).map_or(false, |&q| q > top && q < i))
                        };
                        // (or the jump a break out of a loop around it: an
                        // enclosing loop's jump back before its target)
                        let encl = std::env::var("NOLXENC").is_err() && entered && pos.get(l2).map_or(false, |&q| q > k && body[k + 1..q].iter().any(|x| matches!(x, Line::Br(_, _, t) if pos.get(t).map_or(false, |&r| r < pos[l1]))));
                        // (but a loop a break directly follows, the break out of the
                        // enclosing loop: made the test's jump out (NOLXBRK))
                        let lxb = std::env::var("NOLXBRK").is_err() && encl && LXSW.with(|m| m.borrow().contains(l1));
                        let entered = if lxb { false } else if std::env::var("NOLXENC").is_err() { encl } else { entered };
                        if b == "BRA" && bp.is_empty() && pos.get(l2).map_or(false, |&p| p > k) && !entered {
                            let (l1, l2) = (l1.clone(), l2.clone());
                            body[i] = Line::Br(inv.to_string(), String::new(), l2);
                            body[k] = Line::Br("BRA".into(), String::new(), l1);
                            i = k + 1;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    body
}

// ------------------------------------------------------------------ locals

type VKey = *const std::cell::RefCell<Var>;

pub fn vkey(v: &VarRef) -> VKey {
    Rc::as_ptr(v)
}

/// The locals the optimizer may keep anywhere: scalar, address never taken.
pub fn candidates(locals: &[VarRef]) -> std::collections::HashSet<VKey> {
    locals
        .iter()
        .filter(|v| {
            let b = v.borrow();
            matches!(b.storage, Storage::Auto | Storage::Register)
                && !b.addr_taken
                && !b.param
                && (b.ty.is_scalar() || b.ty.is_ptr())
                && !b.ty.is_float()
                && b.ty.q & Q_VOLATILE == 0
        })
        .map(vkey)
        .collect()
}

#[derive(Clone)]
struct Avail {
    /// local -> its value (an expression to read again), what it reads
    map: Vec<(VKey, Expr, Vec<VKey>, bool)>,
    /// (-O 1) constants carried past an if: the line that set each
    crossed: Vec<(VKey, u32)>,
}

impl Avail {
    fn new() -> Self {
        Avail { map: vec![], crossed: vec![] }
    }
    fn clear(&mut self) {
        self.map.clear();
        self.crossed.clear();
    }
    fn get(&self, k: VKey) -> Option<&Expr> {
        self.map.iter().find(|x| x.0 == k).map(|x| &x.1)
    }
    /// v written: its value and every value reading it forgotten
    fn kill_var(&mut self, k: VKey) {
        self.map.retain(|x| x.0 != k && !x.2.contains(&k));
        self.crossed.retain(|x| x.0 != k);
    }
    /// memory written (calls, stores through pointers)
    fn kill_mem(&mut self) {
        self.map.retain(|x| !x.3);
    }
}

/// A value that may be read again in its place: a constant, a variable.
fn simple(e: &Expr, cands: &std::collections::HashSet<VKey>) -> Option<(Vec<VKey>, bool)> {
    match &e.kind {
        ExprKind::Const(_) => Some((vec![], false)),
        ExprKind::Cast(x, _) => {
            if e.ty.is_float() || x.ty.is_float() {
                return None;
            }
            // (a local narrowed: not put in the copy's place, a register
            // holding it would be read whole (NONARPROP))
            if std::env::var("NONARPROP").is_err() && e.ty.size(&Default::default()) < x.ty.size(&Default::default()) && matches!(&strip_casts(x).kind, ExprKind::Var(v) if cands.contains(&vkey(v))) {
                return None;
            }
            simple(x, cands)
        }
        ExprKind::Var(v) => {
            let b = v.borrow();
            if e.ty.q & (Q_VOLATILE | Q_IO) != 0 || b.ty.q & (Q_VOLATILE | Q_IO) != 0 || b.ty.is_array() || b.ty.is_struct() || b.ty.is_float() {
                return None;
            }
            if cands.contains(&vkey(v)) {
                Some((vec![vkey(v)], false))
            } else if b.global || b.storage == Storage::Static {
                Some((vec![vkey(v)], true))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// What an expression writes: locals and globals assigned, calls, stores
/// through pointers.
fn writes(e: &Expr, vars: &mut Vec<VKey>, mem: &mut bool) {
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => match &strip_casts(l).kind {
            ExprKind::Var(v) => vars.push(vkey(v)),
            _ => *mem = true,
        },
        ExprKind::Call(..) | ExprKind::Builtin(..) => *mem = true,
        _ => {}
    });
}

fn strip_casts_mut(e: &mut Expr) -> &mut Expr {
    if matches!(e.kind, ExprKind::Cast(..)) {
        let ExprKind::Cast(x, ..) = &mut e.kind else { unreachable!() };
        return strip_casts_mut(x);
    }
    e
}

fn strip_casts(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Cast(x, _) => strip_casts(x),
        _ => e,
    }
}

/// Uses replaced by their known values (in the part of `e` evaluated
/// before any branch).
fn subst(e: &mut Expr, av: &Avail) {
    match &mut e.kind {
        ExprKind::Var(v) => {
            if let Some(x) = av.get(vkey(v)) {
                if let Some(&(k, ln)) = av.crossed.iter().find(|c| c.0 == vkey(v)) {
                    CROSS_K.with(|m| {
                        m.borrow_mut().entry(k).or_insert(ln);
                    });
                }
                let ty = e.ty.clone();
                let line = e.line;
                if let ExprKind::Cast(y, _) = &x.kind {
                    if let ExprKind::Var(g) = &y.kind {
                        let gb = g.borrow();
                        if (gb.global || matches!(gb.storage, Storage::Extern | Storage::Static)) && (y.ty.size(&Default::default()) != x.ty.size(&Default::default()) || y.ty.is_signed() != x.ty.is_signed()) {
                            CONV_G.with(|m| m.borrow_mut().insert(format!("_{}", gb.name)));
                        }
                    }
                }
                *e = x.clone();
                e.line = line;
                let sz = |t: &Ty| t.as_base().map(|b| b.size());
                if !matches!(e.kind, ExprKind::Const(_)) && sz(&e.ty) != sz(&ty) {
                    *e = Expr { kind: ExprKind::Cast(Box::new(e.clone()), true), ty, line };
                } else {
                    e.ty = ty;
                }
            }
        }
        ExprKind::Assign(op, l, r) => {
            // (a local known to be a constant shifted: set to the constant
            // shifted)
            if std::env::var("NOPCOMP").is_err() && matches!(op, Some(BinOp::Shl)) && l.ty.is_integer() {
                if let ExprKind::Var(v) = &l.kind {
                    if let Some(x) = av.get(vkey(v)).filter(|x| matches!(x.kind, ExprKind::Const(_))) {
                        let k = const_val(x).unwrap();
                        subst(r, av);
                        let ity = Ty::int();
                        let line = e.line;
                        let bin = Expr { kind: ExprKind::Bin(BinOp::Shl, Box::new(konst(k, &ity)), r.clone()), ty: ity, line };
                        let lty = l.ty.clone();
                        let nl = l.clone();
                        *e = Expr { kind: ExprKind::Assign(None, nl, Box::new(Expr { kind: ExprKind::Cast(Box::new(bin), std::env::var("NOPCOMPT").is_err()), ty: lty.clone(), line })), ty: lty, line };
                        return;
                    }
                }
            }
            if op.is_some() || !matches!(strip_casts(l).kind, ExprKind::Var(_)) {
                subst_lv(l, av);
            }
            subst(r, av);
        }
        ExprKind::IncDec(_, _, x) | ExprKind::Addr(x) => subst_lv(x, av),
        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) => subst(a, av),
        ExprKind::Cond(c, _, _) => subst(c, av),
        ExprKind::Bin(op, a, b) => {
            let op = *op;
            let had = !(const_val(a).is_some() && const_val(b).is_some());
            subst(a, av);
            // (a signed byte global widened as the right operand: kept in
            // its local, no direct operand for it)
            let keep_b = std::env::var("NOPGSX").is_err() && matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) && matches!(&b.kind, ExprKind::Cast(y, _) if b.ty.size(&Default::default()) == 2 && matches!(&y.kind, ExprKind::Var(v) if y.ty.size(&Default::default()) == 1 && y.ty.is_signed() && av.get(vkey(v)).map_or(false, |x| x.ty.size(&Default::default()) == 1 && x.ty.is_signed() && matches!(&strip_casts(x).kind, ExprKind::Var(g) if { let gb = g.borrow(); gb.global || matches!(gb.storage, Storage::Extern | Storage::Static) }))));
            if !keep_b {
                subst(b, av);
            }
            // (constants put in: the operation made)
            if had && std::env::var("NOPFOLD").is_err() && e.ty.is_integer() {
                if let (Some(x), Some(y)) = (const_val(a), const_val(b)) {
                    let v = match op {
                        BinOp::Add => Some(x.wrapping_add(y)),
                        BinOp::Sub => Some(x.wrapping_sub(y)),
                        BinOp::And => Some(x & y),
                        BinOp::Or => Some(x | y),
                        BinOp::Xor => Some(x ^ y),
                        _ => None,
                    };
                    if let Some(v) = v {
                        let bits = 8 * e.ty.size(&Default::default()).min(8) as u32;
                        let mut v = if bits >= 64 { v } else { v & ((1i64 << bits) - 1) };
                        if e.ty.is_signed() && bits < 64 && v >> (bits - 1) & 1 == 1 {
                            v -= 1i64 << bits;
                        }
                        let line = e.line;
                        let ty = e.ty.clone();
                        *e = konst(v, &ty);
                        e.line = line;
                    }
                }
            }
        }
        ExprKind::Comma(a, b) => {
            subst(a, av);
            subst(b, av);
        }
        ExprKind::Cast(x, _) => {
            let was = matches!(x.kind, ExprKind::Const(_));
            subst(x, av);
            // (a constant now: converted)
            if !was && std::env::var("NOPFOLD").is_err() && e.ty.is_integer() && x.ty.is_integer() {
                if let ExprKind::Const(k) = x.kind {
                    let bits = 8 * e.ty.size(&Default::default()).min(8) as u32;
                    let mut v = if bits >= 64 { k } else { k & ((1i64 << bits) - 1) };
                    if e.ty.is_signed() && bits < 64 && v >> (bits - 1) & 1 == 1 {
                        v -= 1i64 << bits;
                    }
                    let line = e.line;
                    let ty = e.ty.clone();
                    *e = konst(v, &ty);
                    e.line = line;
                }
            }
        }
        ExprKind::Un(_, x) | ExprKind::Deref(x) | ExprKind::Member(x, ..) => subst(x, av),
        ExprKind::Call(f, args) => {
            subst(f, av);
            for a in args {
                subst(a, av);
            }
        }
        ExprKind::Builtin(_, args) => {
            for a in args {
                subst(a, av);
            }
        }
        _ => {}
    }
}

/// An lvalue: only the values inside it (indices, pointers).
fn subst_lv(e: &mut Expr, av: &Avail) {
    match &mut e.kind {
        ExprKind::Var(_) => {}
        ExprKind::Cast(x, _) => subst_lv(x, av),
        ExprKind::Member(x, ..) => subst_lv(x, av),
        _ => subst(e, av),
    }
}

/// The values known after `e` runs.
fn update(e: &Expr, av: &mut Avail, cands: &std::collections::HashSet<VKey>) {
    let mut vars = vec![];
    let mut mem = false;
    writes(e, &mut vars, &mut mem);
    if mem {
        av.kill_mem();
    }
    for v in &vars {
        av.kill_var(*v);
    }
    if let ExprKind::Assign(None, l, r) = &e.kind {
        if let ExprKind::Var(v) = &l.kind {
            if cands.contains(&vkey(v)) {
                if let Some((deps, m)) = simple(r, cands) {
                    if !deps.contains(&vkey(v)) {
                        av.map.push((vkey(v), (**r).clone(), deps, m));
                    }
                }
            }
        }
    }
}

fn av_crossed_line(c: &[(VKey, u32)], k: VKey) -> Option<u32> {
    c.iter().find(|x| x.0 == k).map(|x| x.1)
}

fn has_branch(e: &Expr) -> bool {
    let mut b = false;
    walk_expr(e, &mut |x| b |= matches!(x.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Cond(..)));
    b
}

thread_local! {
    /// locals whose constants were carried past a one-exit switch
    pub static SWONE_VARS: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// what is known on entering each switch being walked
    static SW_ENTRY: std::cell::RefCell<Vec<(Vec<(VKey, Expr, Vec<VKey>, bool)>, Vec<(VKey, u32)>)>> = Default::default();
}

fn propagate(s: &mut Stmt, av: &mut Avail, cands: &std::collections::HashSet<VKey>) {
    match s {
        Stmt::Expr(e) => {
            // (a local of known constant value stepped: set to the next)
            if std::env::var("NOINCK").is_err() {
                if let ExprKind::IncDec(inc, _, x) = &e.kind {
                    if let ExprKind::Var(v) = &x.kind {
                        let k = vkey(v);
                        if let Some(c) = av.get(k).and_then(const_val) {
                            let ty = x.ty.clone();
                            let sz = ty.size(&Default::default());
                            let n = if *inc { c + 1 } else { c - 1 };
                            let n = match (sz, ty.is_signed()) {
                                (1, false) => n & 0xff,
                                (1, true) => n as i8 as i64,
                                (2, false) => n & 0xffff,
                                (2, true) => n as i16 as i64,
                                _ => n,
                            };
                            if sz <= 2 && !ty.is_ptr() {
                                let line = e.line;
                                let kc = Expr { kind: ExprKind::Const(n), ty: ty.clone(), line };
                                *e = Expr { kind: ExprKind::Assign(None, x.clone(), Box::new(kc)), ty, line };
                                if let Some(&(_, ln)) = av.crossed.iter().find(|c| c.0 == k) {
                                    CROSS_K.with(|m| {
                                        m.borrow_mut().entry(k).or_insert(ln);
                                    });
                                    update(e, av, cands);
                                    av.crossed.retain(|c| c.0 != k);
                                    av.crossed.push((k, ln));
                                    return;
                                }
                            }
                        }
                    }
                }
            }
            // (a local of known constant value combined with a constant:
            // set to the result)
            if std::env::var("NOCMPDK").is_err() {
                if let ExprKind::Assign(Some(op), x, r) = &e.kind {
                    if let (ExprKind::Var(v), Some(rc)) = (&x.kind, const_val(strip_casts(r))) {
                        let k = vkey(v);
                        let ty = x.ty.clone();
                        let sz = ty.size(&Default::default());
                        if let (Some(c), true) = (av.get(k).and_then(const_val), sz <= 2 && !ty.is_ptr() && ty.is_integer()) {
                            let n = match op {
                                BinOp::Or => Some(c | rc),
                                BinOp::And => Some(c & rc),
                                BinOp::Xor => Some(c ^ rc),
                                BinOp::Add => Some(c.wrapping_add(rc)),
                                BinOp::Sub => Some(c.wrapping_sub(rc)),
                                _ => None,
                            };
                            if let Some(n) = n {
                                let n = match (sz, ty.is_signed()) {
                                    (1, false) => n & 0xff,
                                    (1, true) => n as i8 as i64,
                                    (2, false) => n & 0xffff,
                                    _ => n as i16 as i64,
                                };
                                let line = e.line;
                                let kc = Expr { kind: ExprKind::Const(n), ty: ty.clone(), line };
                                *e = Expr { kind: ExprKind::Assign(None, x.clone(), Box::new(kc)), ty, line };
                                // (past an if: the setting store kept, as for a step)
                                if std::env::var("NOCMPDCROSS").is_err() {
                                    if let Some(&(_, ln)) = av.crossed.iter().find(|c| c.0 == k) {
                                        CROSS_K.with(|m| {
                                            m.borrow_mut().entry(k).or_insert(ln);
                                        });
                                    }
                                }
                                update(e, av, cands);
                                return;
                            }
                        }
                    }
                }
            }
            subst(e, av);
            if has_branch(e) {
                let mut vars = vec![];
                let mut mem = false;
                writes(e, &mut vars, &mut mem);
                if mem || !vars.is_empty() {
                    av.clear();
                    return;
                }
            }
            update(e, av, cands);
        }
        Stmt::Decl(v, _) => {
            let mut b = v.borrow_mut();
            let k = vkey(v);
            if let Some(Init::Expr(e)) = &mut b.init {
                subst(e, av);
                let e = e.clone();
                drop(b);
                update(&e, av, cands);
                av.kill_var(k);
                if cands.contains(&k) {
                    if let Some((deps, m)) = simple(&e, cands) {
                        av.map.push((k, e, deps, m));
                    }
                }
            }
        }
        Stmt::Block(v, ..) => {
            for x in v {
                propagate(x, av, cands);
            }
        }
        Stmt::If(c, a, b, _) => {
            subst(c, av);
            let before = av.crossed.clone();
            // (a local's constant value, the local set in neither arm:
            // known after the statement too)
            let lv1 = (OPT_LEVEL.with(|l| l.get()) == 1 || ks("ifk")) && std::env::var("NOIFKEEP1").is_err();
            let keep: Vec<(VKey, Expr, Vec<VKey>, bool)> = if (OPT_LEVEL.with(|l| l.get()) >= 2 || lv1) && std::env::var("NOIFKEEPK").is_err() {
                let mut vars = vec![];
                let mut mem = false;
                each_expr(a, &mut |e| writes(e, &mut vars, &mut mem));
                if let Some(b) = b {
                    each_expr(b, &mut |e| writes(e, &mut vars, &mut mem));
                }
                av.map.iter().filter(|x| x.2.is_empty() && !x.3 && const_val(&x.1).is_some() && !vars.contains(&x.0)).cloned().collect()
            } else {
                vec![]
            };
            // (the constants known before it: known in each arm)
            let into: Vec<(VKey, Expr, Vec<VKey>, bool)> = if std::env::var("NOCARRYIN").is_err() {
                av.map.iter().filter(|x| x.2.is_empty() && !x.3 && const_val(&x.1).is_some()).cloned().collect()
            } else {
                vec![]
            };
            let into_x: Vec<(VKey, u32)> = if lv1 && std::env::var("NOCARRYINX").is_err() { into.iter().map(|x| (x.0, av_crossed_line(&before, x.0).unwrap_or(x.1.line))).collect() } else { vec![] };
            av.clear();
            av.map = into.clone();
            av.crossed = into_x.clone();
            propagate(a, av, cands);
            av.clear();
            if let Some(b) = b {
                av.map = into.clone();
                av.crossed = into_x.clone();
                propagate(b, av, cands);
                av.clear();
            }
            let crossed: Vec<(VKey, u32)> = if lv1 { keep.iter().map(|x| (x.0, av_crossed_line(&before, x.0).unwrap_or(x.1.line))).collect() } else { vec![] };
            av.map = keep;
            av.crossed = crossed;
        }
        Stmt::Return(Some(e), _) => {
            subst(e, av);
            av.clear();
        }
        Stmt::Switch(e, b, _) => {
            subst(e, av);
            // (a local's constant, the local set nowhere in the switch:
            // known in it and after it)
            let keep: Vec<(VKey, Expr, Vec<VKey>, bool)> = if std::env::var("NOSWKEEPK").is_err() {
                let mut vars = vec![];
                let mut mem = false;
                each_expr(b, &mut |x| writes(x, &mut vars, &mut mem));
                av.map.iter().filter(|x| x.2.is_empty() && !x.3 && const_val(&x.1).is_some() && !vars.contains(&x.0)).cloned().collect()
            } else {
                vec![]
            };
            let before = av.crossed.clone();
            let crossed: Vec<(VKey, u32)> = keep.iter().map(|x| (x.0, av_crossed_line(&before, x.0).unwrap_or(x.1.line))).collect();
            av.clear();
            av.map = keep.clone();
            av.crossed = crossed.clone();
            SW_ENTRY.with(|v| v.borrow_mut().push((keep.clone(), crossed.clone())));
            // (one case leaving the switch by its break, every other one
            // returning: what is known at that break known after it)
            let one = std::env::var("NOSWONE").is_err() && match &**b {
                Stmt::Block(v, ..) => {
                    let mut segs: Vec<Vec<&Stmt>> = vec![];
                    let lab = |x: &Stmt| matches!(x, Stmt::Case(..) | Stmt::Default(_));
                    let mut ok = true;
                    let mut dflt = false;
                    for x in v.iter() {
                        match x {
                            Stmt::Block(w, ..) if w.first().map_or(false, |y| lab(y)) => {
                                dflt |= matches!(w[0], Stmt::Default(_));
                                segs.push(vec![]);
                                for y in &w[1..] {
                                    if lab(y) { ok = false; }
                                    segs.last_mut().unwrap().push(y);
                                }
                            }
                            _ if lab(x) => { dflt |= matches!(x, Stmt::Default(_)); segs.push(vec![]); }
                            _ => match segs.last_mut() { Some(l) => l.push(x), None => ok = false },
                        }
                    }
                    let mut brk = None;
                    let mut ok = ok && !segs.is_empty() && dflt;
                    for (i, sg) in segs.iter().enumerate() {
                        let nested = sg.iter().any(|x| !matches!(x, Stmt::Expr(_) | Stmt::Break(_) | Stmt::Return(..)));
                        match sg.last() {
                            Some(Stmt::Return(..)) if !nested && !sg[..sg.len() - 1].iter().any(|x| matches!(x, Stmt::Break(_))) => {}
                            Some(Stmt::Break(_)) if !nested && brk.is_none() && sg[..sg.len() - 1].iter().all(|x| matches!(x, Stmt::Expr(_))) => brk = Some(i),
                            _ => ok = false,
                        }
                    }
                    ok && brk.is_some()
                }
                _ => false,
            };
            let mut at_break: Option<(Vec<(VKey, Expr, Vec<VKey>, bool)>, Vec<(VKey, u32)>)> = None;
            if one {
                if let Stmt::Block(v, ..) = &mut **b {
                    for x in v.iter_mut() {
                        if matches!(x, Stmt::Break(_)) {
                            at_break = Some((av.map.clone(), av.crossed.clone()));
                        }
                        propagate(x, av, cands);
                        if let Stmt::Block(w, ..) = x {
                            if matches!(w.last(), Some(Stmt::Break(_))) {
                                // (the break inside the case's block: what
                                // its statements left known)
                                at_break = None;
                            }
                        }
                    }
                }
            } else {
                propagate(b, av, cands);
            }
            SW_ENTRY.with(|v| v.borrow_mut().pop());
            av.clear();
            if let Some((m, c)) = at_break {
                SWONE_VARS.with(|x| x.borrow_mut().extend(m.iter().filter(|y| !keep.iter().any(|z| z.0 == y.0)).map(|y| y.0)));
                av.map = m;
                av.crossed = c;
            } else {
                av.map = keep;
                av.crossed = crossed;
            }
        }
        // (a case label: what was known on entering its switch)
        Stmt::Case(..) | Stmt::Default(_) if SW_ENTRY.with(|v| !v.borrow().is_empty()) => {
            av.clear();
            let (m, c) = SW_ENTRY.with(|v| v.borrow().last().cloned().unwrap());
            av.map = m;
            av.crossed = c;
        }
        Stmt::For(init, _, _, b, ..) => {
            if let Some(i) = init {
                subst(i, av);
            }
            av.clear();
            propagate(b, av, cands);
            av.clear();
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) => {
            av.clear();
            propagate(b, av, cands);
            av.clear();
        }
        _ => av.clear(),
    }
}

/// Reads of each local.
fn count_uses(s: &Stmt, n: &mut std::collections::HashMap<VKey, usize>) {
    let mut f = |e: &Expr| {
        // (a statement x++ or x op= y alone does not read x for anyone)
        match &e.kind {
            ExprKind::IncDec(_, _, x) if matches!(strip_casts(x).kind, ExprKind::Var(_)) => {}
            ExprKind::Assign(Some(_), l, r) if matches!(strip_casts(l).kind, ExprKind::Var(_)) => count_expr(r, n),
            _ => count_expr(e, n),
        }
    };
    each_stmt_expr(s, &mut f);
}

/// Each statement's top expression (conditions and initializers whole).
fn each_stmt_expr(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    each_expr(s, f)
}

fn count_expr(e: &Expr, n: &mut std::collections::HashMap<VKey, usize>) {
    match &e.kind {
        ExprKind::Var(v) => *n.entry(vkey(v)).or_insert(0) += 1,
        ExprKind::Assign(op, l, r) => {
            if op.is_some() {
                count_expr(l, n);
            } else if !matches!(strip_casts(l).kind, ExprKind::Var(_)) {
                count_expr(l, n);
            }
            count_expr(r, n);
        }
        ExprKind::IncDec(_, _, x) => {
            // (x++ reads x too, but a statement x++ alone is no use)
            count_expr(x, n);
        }
        ExprKind::Bin(_, a, b) | ExprKind::Comma(a, b) => {
            count_expr(a, n);
            count_expr(b, n);
        }
        ExprKind::Cond(a, b, c) => {
            count_expr(a, n);
            count_expr(b, n);
            count_expr(c, n);
        }
        ExprKind::Un(_, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Member(x, ..) | ExprKind::Addr(x) => count_expr(x, n),
        ExprKind::Call(f, args) => {
            count_expr(f, n);
            for a in args {
                count_expr(a, n);
            }
        }
        ExprKind::Builtin(_, args) => {
            for a in args {
                count_expr(a, n);
            }
        }
        _ => {}
    }
}

/// Every expression of a statement (conditions, initializers included).
/// For each local the optimizer keeps: the first line that sets it and
/// the last that reads it.
pub fn def_use_lines(body: &Stmt, locals: &[VarRef], dead: &std::collections::HashSet<VKey>) -> std::collections::HashMap<VKey, (u32, u32)> {
    let cands = candidates(locals);
    let mut m: std::collections::HashMap<VKey, (u32, u32)> = Default::default();
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| {
            match &x.kind {
                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
                    if let ExprKind::Var(v) = &strip_casts(l).kind {
                        let k = vkey(v);
                        if cands.contains(&k) && !dead.contains(&k) {
                            let en = m.entry(k).or_insert((u32::MAX, 0));
                            en.0 = en.0.min(x.line);
                        }
                    }
                }
                _ => {}
            }
            if let ExprKind::Var(v) = &x.kind {
                let k = vkey(v);
                if cands.contains(&k) && !dead.contains(&k) {
                    let en = m.entry(k).or_insert((u32::MAX, 0));
                    en.1 = en.1.max(x.line);
                }
            }
        });
    });
    m
}

pub fn each_expr(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Expr(e) => f(e),
        Stmt::Block(v, ..) => v.iter().for_each(|x| each_expr(x, f)),
        Stmt::If(c, a, b, _) => {
            f(c);
            each_expr(a, f);
            if let Some(b) = b {
                each_expr(b, f);
            }
        }
        Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) | Stmt::Switch(c, b, _) => {
            f(c);
            each_expr(b, f);
        }
        Stmt::For(i, c, st, b, ..) => {
            for e in [i, c, st].into_iter().flatten() {
                f(e);
            }
            each_expr(b, f);
        }
        Stmt::Return(Some(e), _) => f(e),
        Stmt::Decl(v, _) => {
            if let Some(Init::Expr(e)) = &v.borrow().init {
                f(e);
            }
        }
        _ => {}
    }
}

fn side_effects(e: &Expr) -> bool {
    let mut b = false;
    walk_expr(e, &mut |x| {
        b |= matches!(x.kind, ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Call(..) | ExprKind::Builtin(..))
            || x.ty.q & (Q_VOLATILE | Q_IO) != 0
    });
    b
}

/// Statements storing to dead locals: dropped (their line kept).
fn drop_dead(s: &mut Stmt, dead: &std::collections::HashSet<VKey>) {
    match s {
        Stmt::Expr(e) => {
            let target = match &e.kind {
                ExprKind::Assign(_, l, r) => match &strip_casts(l).kind {
                    ExprKind::Var(v) if dead.contains(&vkey(v)) => Some(Some((**r).clone())),
                    _ => None,
                },
                ExprKind::IncDec(_, _, x) => match &strip_casts(x).kind {
                    ExprKind::Var(v) if dead.contains(&vkey(v)) => Some(None),
                    _ => None,
                },
                _ => None,
            };
            if let Some(r) = target {
                let line = e.line;
                *e = match r {
                    Some(r) if side_effects(&r) => r,
                    _ => Expr { kind: ExprKind::Const(0), ty: e.ty.clone(), line },
                };
                e.line = line;
            }
        }
        Stmt::Block(v, ..) => v.iter_mut().for_each(|x| drop_dead(x, dead)),
        Stmt::If(_, a, b, _) => {
            drop_dead(a, dead);
            if let Some(b) = b {
                drop_dead(b, dead);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => drop_dead(b, dead),
        Stmt::Decl(v, _) => {
            if dead.contains(&vkey(v)) {
                let mut b = v.borrow_mut();
                if matches!(&b.init, Some(Init::Expr(e)) if !side_effects(e)) {
                    b.init = Some(Init::Expr(Expr { kind: ExprKind::Const(0), ty: Ty::base(Base::Int), line: 0 }));
                }
            }
        }
        _ => {}
    }
}

/// Locals: values propagated, dead stores dropped. Returns the locals
/// that no longer need a place.
thread_local! {
    /// the lines of the reads of those
    pub static COPY_LINES: std::cell::RefCell<std::collections::HashMap<u32, u32>> = Default::default();
    /// plain copies of one local into another, as written: (copy, source, weight)
    pub static COPY_W: std::cell::RefCell<Vec<(VKey, VKey, u64)>> = Default::default();
    /// a local left in A past a copy into a local never read
    pub static COPY_DEAD: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a local left in A read again only through a far table row kept in RL2
    pub static ROW_ONCE: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a local left in A, read again only through a far table row kept by
    /// cse_lrow (a shifted product): not put in its place
    pub static ROW_KEEP: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// globals read again in a local's place through a conversion
    pub static CONV_G: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
    /// (-O 1) a local's constant carried past an if: the line setting it
    static CROSS_K: std::cell::RefCell<std::collections::HashMap<VKey, u32>> = Default::default();
}

pub fn locals(body: &mut Stmt, locals: &[VarRef]) -> (std::collections::HashSet<VKey>, std::collections::HashSet<VKey>, std::collections::HashSet<VKey>) {
    let cands = candidates(locals);
    CROSS_K.with(|m| m.borrow_mut().clear());
    CONV_G.with(|m| m.borrow_mut().clear());
    ROW_ONCE.with(|m| m.borrow_mut().clear());
    ROW_KEEP.with(|m| m.borrow_mut().clear());
    COPY_DEAD.with(|m| m.borrow_mut().clear());
    COPY_LINES.with(|m| m.borrow_mut().clear());
    FOLDED.with(|m| m.borrow_mut().clear());
    if std::env::var("NOCMPDFOLD").is_err() {
        fold_compound(body, &cands);
    }
    // (plain copies of one local into another, as written: counted for
    // the source if the copy goes)
    COPY_W.with(|m| m.borrow_mut().clear());
    if std::env::var("NOCOPYW").is_err() {
        fn walk(s: &Stmt, d: u32, cands: &std::collections::HashSet<VKey>, out: &mut Vec<(VKey, VKey, u64)>) {
            match s {
                Stmt::Expr(e) => {
                    if let ExprKind::Assign(None, l, r) = &e.kind {
                        if let (ExprKind::Var(x), ExprKind::Var(v)) = (&strip_casts(l).kind, &strip_casts(r).kind) {
                            if cands.contains(&vkey(x)) && cands.contains(&vkey(v)) && vkey(x) != vkey(v) {
                                out.push((vkey(x), vkey(v), 10u64.pow(d.min(6))));
                            }
                        }
                    }
                }
                Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, d, cands, out)),
                Stmt::If(_, a, b, _) => { walk(a, d, cands, out); if let Some(b) = b { walk(b, d, cands, out); } }
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => walk(b, d + 1, cands, out),
                Stmt::Switch(_, b, _) => walk(b, d, cands, out),
                _ => {}
            }
        }
        let mut out = vec![];
        walk(body, 0, &cands, &mut out);
        COPY_W.with(|m| *m.borrow_mut() = out);
    }
    let mut av = Avail::new();
    propagate(body, &mut av, &cands);
    let mut n = std::collections::HashMap::new();
    count_uses(body, &mut n);
    // a call's value read once, first thing, by the next statement: left in A
    let mut in_a = std::collections::HashSet::new();
    MULTI.with(|m| m.borrow_mut().clear());
    if std::env::var("NOFWDMULTI").is_err() {
        let mut pairs = std::collections::HashMap::new();
        let mut defs = std::collections::HashMap::new();
        pair_defs(body, &mut pairs, &mut defs);
        MULTI.with(|m| {
            for (k, p) in pairs.iter() {
                if *p > 1 && defs.get(k) == Some(p) && n.get(k) == Some(p) {
                    m.borrow_mut().insert(*k);
                }
            }
        });
    }
    forward(body, &cands, &n, &mut in_a);
    // (read once but set more than once: a variable of its own)
    if std::env::var("NOFWD1DEF").is_err() {
        let mut pairs = std::collections::HashMap::new();
        let mut defs = std::collections::HashMap::new();
        pair_defs(body, &mut pairs, &mut defs);
        // (constant settings never read not counted)
        let mut kdefs: std::collections::HashMap<VKey, usize> = Default::default();
        if std::env::var("NOR1KDEAD").is_err() {
            each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                if let ExprKind::Assign(None, l, r) = &x.kind {
                    if let (ExprKind::Var(v), Some(_)) = (&l.kind, const_val(r)) {
                        *kdefs.entry(vkey(v)).or_default() += 1;
                    }
                }
            }));
        }
        in_a.retain(|k| !(n.get(k).copied() == Some(1) && defs.get(k).copied().unwrap_or(0) - kdefs.get(k).copied().unwrap_or(0) > 1));
        // (those constant settings dropped)
        let gone: std::collections::HashSet<VKey> = in_a.iter().filter(|k| n.get(k).copied() == Some(1) && kdefs.get(k).copied().unwrap_or(0) > 0 && defs.get(k).copied().unwrap_or(0) > 1).copied().collect();
        if !gone.is_empty() {
            fn drop_k(s: &mut Stmt, gone: &std::collections::HashSet<VKey>) {
                match s {
                    Stmt::Block(v, ..) => v.iter_mut().for_each(|x| drop_k(x, gone)),
                    Stmt::If(_, a, b, _) => { drop_k(a, gone); if let Some(b) = b { drop_k(b, gone); } }
                    Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => drop_k(b, gone),
                    Stmt::Expr(e) => {
                        if let ExprKind::Assign(None, l, r) = &e.kind {
                            if matches!(&l.kind, ExprKind::Var(v) if gone.contains(&vkey(v))) && const_val(r).is_some() {
                                let k = (**r).clone();
                                *e = k;
                            }
                        }
                    }
                    _ => {}
                }
            }
            drop_k(body, &gone);
        }
    }
    if std::env::var("DBGINA").is_ok() {
        for l in locals {
            if in_a.contains(&vkey(l)) {
                eprintln!("INA {}", l.borrow().name);
            }
        }
    }
    // (a ?: value's own temporary: kept in its register)
    if std::env::var("NOCONDKEEP").is_err() {
        each_expr(body, &mut |e| {
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if let ExprKind::Var(x) = &l.kind {
                    if matches!(strip_casts(r).kind, ExprKind::Cond(..)) && &*x.borrow().name == ".lv" {
                        in_a.remove(&vkey(x));
                    }
                }
            }
        });
    }
    // (a call's value narrowed: extended again where it is read)
    let mut wide = std::collections::HashSet::new();
    each_expr(body, &mut |e| {
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if let ExprKind::Var(x) = &l.kind {
                let c = strip_casts(r);
                if in_a.contains(&vkey(x)) && matches!(c.kind, ExprKind::Call(..)) && c.ty.size(&Default::default()) > l.ty.size(&Default::default()) {
                    wide.insert(vkey(x));
                }
            }
        }
    });
    // (a value carried in A reading another carried in A: its own store
    // kept; else the first's store is lost: wrong code (NOSUBCHAIN))
    if std::env::var("NOSUBCHAIN").is_err() && std::env::var("NOSUBCHAIN2").is_ok() {
        let mut drop: Vec<VKey> = vec![];
        // (the ones put in place: not a call's value)
        let mut put: std::collections::HashSet<VKey> = Default::default();
        each_expr(body, &mut |e| {
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if let ExprKind::Var(x) = &l.kind {
                    if in_a.contains(&vkey(x)) && !matches!(strip_casts(r).kind, ExprKind::Call(..) | ExprKind::Cond(..)) && !ROW_KEEP.with(|m| m.borrow().contains(&vkey(x))) { put.insert(vkey(x)); }
                }
            }
        });
        each_expr(body, &mut |e| {
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if let ExprKind::Var(x) = &l.kind {
                    if in_a.contains(&vkey(x)) && !matches!(strip_casts(r).kind, ExprKind::Call(..)) && !ROW_KEEP.with(|m| m.borrow().contains(&vkey(x))) {
                        let mut hit = false;
                        crate::ast::walk_expr(r, &mut |y| if let ExprKind::Var(z) = &y.kind { hit |= vkey(z) != vkey(x) && put.contains(&vkey(z)); });
                        if hit { drop.push(vkey(x)); }
                    }
                }
            }
        });
        for k in drop { in_a.remove(&k); }
    }
    // (any other value: put in its place)
    let mut subst: std::collections::HashMap<VKey, Expr> = Default::default();
    stmt_exprs_mut(body, &mut |e| {
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if let ExprKind::Var(x) = &l.kind {
                // (a ?: value's own temporary: kept)
                let cond_t = matches!(strip_casts(r).kind, ExprKind::Cond(..)) && &*x.borrow().name == ".lv" && std::env::var("NOCONDKEEP").is_err();
                if in_a.contains(&vkey(x)) && !cond_t && !matches!(strip_casts(r).kind, ExprKind::Call(..)) && !ROW_KEEP.with(|m| m.borrow().contains(&vkey(x))) && std::env::var("KEEPA").is_err() {
                    let k = vkey(x);
                    let mut v = (**r).clone();
                    if v.ty.size(&Default::default()) != l.ty.size(&Default::default()) || v.ty.is_signed() != l.ty.is_signed() {
                        v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: l.ty.clone(), line: r.line };
                    }
                    subst.insert(k, v);
                    let line = e.line;
                    *e = Expr { kind: ExprKind::Const(0), ty: e.ty.clone(), line };
                }
            }
        }
    });
    if !subst.is_empty() {
        let mut done_row: std::collections::HashSet<VKey> = Default::default();
        // (a value carried in A reading another: that one put in too, in
        // the reader's own value (NOSUBCHAIN2))
        let rounds = if std::env::var("NOSUBCHAIN2").is_err() { 4 } else { 1 };
        for _ in 0..rounds {
        stmt_exprs_mut(body, &mut |e| {
            walk_mut(e, &mut |x| {
                if let ExprKind::Var(v) = &x.kind {
                    if ROW_ONCE.with(|m| m.borrow().contains(&vkey(v))) && !done_row.insert(vkey(v)) {
                        return false;
                    }
                    let vk = vkey(v);
                    if let Some(r) = subst.get(&vk) {
                        let line = x.line;
                        let dline = r.line & !SUBST_MARK;
                        *x = r.clone();
                        let c = strip_casts(x);
                        let dmode = std::env::var("SUBD").ok().and_then(|x| x.parse::<u32>().ok()).unwrap_or(1);
                        let deref_computed = match &c.kind {
                            ExprKind::Deref(a) => dmode == 1 || dmode == 2 && !matches!(strip_casts(a).kind, ExprKind::Var(_) | ExprKind::Addr(_)),
                            _ => false,
                        };
                        let bf = std::env::var("NOSUBBF").is_err() && matches!(c.kind, ExprKind::Member(_, _, _, Some(_)))
                            || COPY_DEAD.with(|m| m.borrow().contains(&vk));
                        let mem = std::env::var("NOSUBMEM").is_err() && matches!(c.kind, ExprKind::Member(..));
                        let computed = (!matches!(c.kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Member(..) | ExprKind::Deref(_)) || deref_computed || bf || mem) && std::env::var("NOSUBM").is_err();
                        x.line = line | if computed { SUBST_MARK } else { 0 };
                        if computed && COPY_DEAD.with(|m| m.borrow().contains(&vk)) {
                            COPY_LINES.with(|m| m.borrow_mut().insert(line & !SUBST_MARK, dline));
                        }
                        if computed {
                            if let ExprKind::Cast(z, _) = &mut x.kind {
                                if z.ty.size(&Default::default()) == 1 {
                                    z.line |= SUBST_MARK;
                                }
                            }
                        }
                        return true;
                    }
                }
                false
            })
        });
        }
    }
    let mut dead: std::collections::HashSet<VKey> = cands.iter().filter(|k| n.get(k).copied().unwrap_or(0) == 0).copied().collect();
    // (a call passing a struct by value: its result is stored all the same)
    each_expr(body, &mut |e| {
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if let (ExprKind::Var(v), ExprKind::Call(_, args)) = (&l.kind, &strip_casts(r).kind) {
                if args.iter().any(|a| a.ty.is_struct()) || std::env::var("NOCALLKEEP").is_err() && (l.ty.size(&Default::default()) == 1 || std::env::var("NOCALLKEEPW").is_err() && l.ty.size(&Default::default()) == 2 && strip_casts(r).ty.size(&Default::default()) == 2) {
                    dead.remove(&vkey(v));
                }
            }
        }
    });
    // (-O 1: one read only through a constant carried past an if: the
    // store setting it kept)
    let cross: std::collections::HashMap<VKey, u32> = CROSS_K.with(|m| m.borrow().clone());
    for k in cross.keys() {
        if dead.contains(k) && !in_a.contains(k) {
            let mut had = false;
            each_expr(body, &mut |e| {
                if let ExprKind::Assign(None, l, r) = &e.kind {
                    if matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == *k) && r.line == cross[k] && const_val(r).is_some() {
                        had = true;
                    }
                }
            });
            if had {
                dead.remove(k);
            }
        }
    }
    // (a local never read, kept for a call's value: the stores of a value
    // narrowed dropped all the same)
    if std::env::var("NOCALLKEEPN").is_err() {
        let unread: std::collections::HashSet<VKey> = cands.iter().filter(|k| n.get(k).copied().unwrap_or(0) == 0 && !dead.contains(k) && !in_a.contains(k)).copied().collect();
        stmt_exprs_mut(body, &mut |e| {
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if let ExprKind::Var(v) = &l.kind {
                    let c = strip_casts(r);
                    if unread.contains(&vkey(v)) && matches!(c.kind, ExprKind::Call(..)) && c.ty.size(&Default::default()) > l.ty.size(&Default::default()) && l.ty.size(&Default::default()) == 1 {
                        let line = e.line;
                        let mut c = c.clone();
                        c.line = line;
                        *e = c;
                    }
                }
            }
        });
    }
    dead.extend(in_a.iter().copied());
    // (an address put aside: kept)
    for l in locals {
        if matches!(&*l.borrow().name, ".pa" | ".ct") {
            dead.remove(&vkey(l));
        }
    }
    if std::env::var("DBGDEAD").is_ok() {
        for l in locals { eprintln!("LOCAL {} cand={} n={:?} dead={}", l.borrow().name, cands.contains(&vkey(l)), n.get(&vkey(l)), dead.contains(&vkey(l))); }
    }
    let mut d2 = dead.clone();
    ROW_KEEP.with(|m| for k in m.borrow().iter() { d2.remove(k); });
    drop_dead(body, &d2);
    // (a dead local set inside an expression: its value used as it is)
    if std::env::var("NODEADIN").is_err() {
        stmt_exprs_mut(body, &mut |e| {
            walk_mut(e, &mut |x| {
                if let ExprKind::Assign(None, l, r) = &x.kind {
                    if let ExprKind::Var(v) = &strip_casts(l).kind {
                        if d2.contains(&vkey(v)) {
                            let (ty, line) = (l.ty.clone(), x.line);
                            let r = (**r).clone();
                            *x = Expr { kind: ExprKind::Cast(Box::new(r), true), ty, line };
                        }
                    }
                }
                false
            });
        });
    }
    // stores whose value is never read
    let fl = flow(body);
    let mut gone: std::collections::HashSet<*const Expr> = Default::default();
    for (k, nd) in fl.nodes.iter().enumerate() {
        if let Some(e) = nd.expr {
            let e = unsafe { &*e };
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if let ExprKind::Var(v) = &strip_casts(l).kind {
                    let kept = cross.get(&vkey(v)).map_or(false, |&ln| r.line == ln && const_val(r).is_some() && !dead.contains(&vkey(v)));
                    if cands.contains(&vkey(v)) && !fl.live_out[k].contains(&vkey(v)) && !side_effects(r) && !kept && &*v.borrow().name != ".pa" {
                        gone.insert(e as *const Expr);
                    }
                }
            }
        }
    }
    drop_stores(body, &gone);
    (dead, in_a, wide)
}

/// The expression a statement evaluates first, when the value in A goes
/// straight into it.
fn first_leaf(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        ExprKind::Var(_) => Some(e),
        ExprKind::Cast(x, _) => first_leaf(x),
        ExprKind::Un(crate::ast::UnOp::LNot, x) => first_leaf(x),
        ExprKind::Bin(op, a, b) if const_val(b).is_some() && matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) => first_leaf(a),
        // (a word compared with a file-level word: A against it)
        ExprKind::Bin(BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a, b)
            if std::env::var("NOCMPA").is_err()
                && strip_casts(a).ty.size(&Default::default()) == 2
                && matches!(&strip_casts(b).kind, ExprKind::Var(v) if v.borrow().global && v.borrow().ty.q & Q_VOLATILE == 0 && v.borrow().ty.size(&Default::default()) == 2)
                && matches!(strip_casts(a).kind, ExprKind::Var(_)) =>
        {
            first_leaf(a)
        }
        ExprKind::Assign(None, l, r) if matches!(strip_casts(l).kind, ExprKind::Var(_)) => first_leaf(r),
        // (an element of a frame array at a constant place: stored after)
        ExprKind::Assign(None, l, r) if std::env::var("NOFLEL").is_err() && const_place(l) => first_leaf(r),
        // (a call's last argument: pushed first)
        ExprKind::Call(_, args) if std::env::var("NOFLCALL").is_err() && args.last().map_or(false, |a| !a.ty.is_struct() && a.ty.size(&Default::default()) <= 2) => first_leaf(args.last().unwrap()),
        // (a global's element at a constant place)
        ExprKind::Assign(None, l, r) if std::env::var("NOGFLEL").is_err() && gconst_place(l) => first_leaf(r),
        ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, a, b) if std::env::var("NOFLAR").is_err() && const_val(b).is_some() => first_leaf(a),
        // (a word compared with a local word)
        ExprKind::Bin(BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a, b)
            if std::env::var("NOCMPLOC").is_err()
                && strip_casts(a).ty.size(&Default::default()) == 2
                && matches!(strip_casts(a).kind, ExprKind::Var(_))
                && matches!(&strip_casts(b).kind, ExprKind::Var(v) if { let vb = v.borrow(); !vb.global && !matches!(vb.storage, Storage::Extern | Storage::Static) && vb.ty.q & Q_VOLATILE == 0 && !vb.addr_taken && vb.ty.size(&Default::default()) == 2 }) =>
        {
            first_leaf(a)
        }
        // (an operation with a local)
        ExprKind::Bin(BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, a, b) if std::env::var("NOFLVAR").is_err() && matches!(&strip_casts(b).kind, ExprKind::Var(v) if { let vb = v.borrow(); !vb.global && !matches!(vb.storage, Storage::Extern | Storage::Static) && vb.ty.q & Q_VOLATILE == 0 && !vb.addr_taken }) => first_leaf(a),
        // (a shift by a constant)
        ExprKind::Bin(BinOp::Shr | BinOp::Shl, a, b) if std::env::var("NOFLSH").is_err() && const_val(b).is_some() => first_leaf(a),
        // (a far table's element by a long product: the index first)
        ExprKind::Assign(None, l, r) if std::env::var("NOFLMUL").is_err() && matches!(&strip_casts(l).kind, ExprKind::Member(x, _, _, Some(_)) if matches!(&strip_casts(x).kind, ExprKind::Var(g) if g.borrow().global || matches!(g.borrow().storage, Storage::Extern | Storage::Static))) => first_leaf(r),
        ExprKind::Deref(p) if std::env::var("NOFLMUL").is_err() && p.ty.q & 0 == 0 && matches!(&p.ty.kind, crate::ast::TyKind::Ptr(..)) => {
            // &table + (index * k) (+ constant)
            let mut q = strip_casts(p);
            if let ExprKind::Bin(BinOp::Add, a, b) = &q.kind {
                if const_val(b).is_some() {
                    q = strip_casts(a);
                }
            }
            match &q.kind {
                ExprKind::Bin(BinOp::Add, a, b) if matches!(strip_casts(a).kind, ExprKind::Addr(_)) => match &strip_casts(b).kind {
                    ExprKind::Bin(BinOp::Mul, x, k) if matches!(const_val(k), Some(c) if c > 0 && (c & (c - 1) != 0 || std::env::var("NOFLMUL2").is_err() && c > 1)) && strip_casts(b).ty.size(&Default::default()) == 4 => first_leaf(x),
                    _ => None,
                },
                _ => None,
            }
        }
        // (a member of a far table's row)
        ExprKind::Member(x, _, _, None) if std::env::var("NOFLMUL2").is_err() && matches!(x.kind, ExprKind::Deref(_)) => first_leaf(x),
        _ => None,
    }
}

/// A non-volatile global's element at a constant place.
fn gconst_place(e: &Expr) -> bool {
    if e.ty.q & Q_VOLATILE != 0 {
        return false;
    }
    let g = |x: &Expr| matches!(&strip_casts(x).kind, ExprKind::Var(v) if { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO) == 0 });
    match &strip_casts(e).kind {
        ExprKind::Member(x, _, _, None) => g(x) || gconst_place(x),
        ExprKind::Deref(x) => match &strip_casts(x).kind {
            ExprKind::Bin(BinOp::Add, a, b) => const_val(b).is_some() && matches!(&strip_casts(a).kind, ExprKind::Addr(y) if g(y) || gconst_place(y)),
            _ => false,
        },
        _ => false,
    }
}

/// An lvalue addressed without computing: a local's element or member at a
/// constant place.
fn const_place(e: &Expr) -> bool {
    match &strip_casts(e).kind {
        ExprKind::Var(v) => !v.borrow().global && !matches!(v.borrow().storage, Storage::Extern | Storage::Static),
        ExprKind::Member(x, _, _, None) => const_place(x),
        ExprKind::Deref(x) => match &strip_casts(x).kind {
            ExprKind::Bin(BinOp::Add, a, b) => const_val(b).is_some() && matches!(&strip_casts(a).kind, ExprKind::Addr(y) if const_place(y)),
            ExprKind::Addr(y) => const_place(y),
            _ => false,
        },
        _ => false,
    }
}

fn stmt_first_leaf(s: &Stmt) -> Option<&Expr> {
    match s {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) | Stmt::If(e, ..) | Stmt::Switch(e, ..) => first_leaf(e),
        _ => None,
    }
}

thread_local! {
    /// (locals set more than once, each value read once by the next statement)
    static MULTI: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}

/// Each `x = v;` followed by a statement reading x once, first: counted.
fn pair_defs(s: &Stmt, pairs: &mut std::collections::HashMap<VKey, usize>, defs: &mut std::collections::HashMap<VKey, usize>) {
    match s {
        Stmt::Block(v, ..) => {
            let flat: Vec<Stmt> = v.iter().flat_map(|x| match x {
                Stmt::Block(w, ..) if matches!(w.first(), Some(Stmt::Case(..) | Stmt::Default(..))) => w.clone(),
                _ => vec![x.clone()],
            }).collect();
            for k in 0..flat.len() {
                if let Stmt::Expr(e) = &flat[k] {
                    if let ExprKind::Assign(None, l, _) = &e.kind {
                        if let ExprKind::Var(x) = &l.kind {
                            let key = vkey(x);
                            *defs.entry(key).or_default() += 1;
                            if k + 1 < flat.len() {
                                if let Some(u) = stmt_first_leaf(&flat[k + 1]) {
                                    if matches!(&u.kind, ExprKind::Var(y) if vkey(y) == key) {
                                        let mut m = std::collections::HashMap::new();
                                        count_uses(&flat[k + 1], &mut m);
                                        if m.get(&key).copied() == Some(1) {
                                            *pairs.entry(key).or_default() += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !matches!(&flat[k], Stmt::Expr(_)) {
                    pair_defs(&flat[k], pairs, defs);
                }
            }
        }
        Stmt::If(_, a, b, _) => {
            pair_defs(a, pairs, defs);
            if let Some(b) = b {
                pair_defs(b, pairs, defs);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => pair_defs(b, pairs, defs),
        Stmt::Expr(e) => {
            each_assign_var(e, defs);
        }
        _ => {}
    }
}

fn each_assign_var(e: &Expr, defs: &mut std::collections::HashMap<VKey, usize>) {
    crate::ast::walk_expr(e, &mut |x| {
        if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
            if let ExprKind::Var(v) = &l.kind {
                *defs.entry(vkey(v)).or_default() += 1;
            }
        }
    });
}

thread_local! {
    static FOLDED: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
}

/// `x = r; x op= k;`: one store, `x = r op k`, at the second statement.
fn fold_compound(s: &mut Stmt, cands: &std::collections::HashSet<VKey>) {
    match s {
        Stmt::Block(v, ..) => {
            for k in 0..v.len() {
                if k + 1 < v.len() {
                    let hit = match (&v[k], &v[k + 1]) {
                        (Stmt::Expr(e1), Stmt::Expr(e2)) => match (&e1.kind, &e2.kind) {
                            (ExprKind::Assign(None, l1, _), ExprKind::Assign(Some(op), l2, c)) => matches!((&l1.kind, &l2.kind), (ExprKind::Var(a), ExprKind::Var(b)) if vkey(a) == vkey(b) && cands.contains(&vkey(a)))
                                && (const_val(c).is_some() || std::env::var("NOFOLDK").is_err() && matches!(op, BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Add) && matches!(&e1.kind, ExprKind::Assign(None, _, r1) if const_val(r1).is_some()) && pure_read(c) && !matches!(&l1.kind, ExprKind::Var(a) if mentions(c, vkey(a))))
                                && matches!(op, BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Add | BinOp::Sub)
                                && l1.ty.is_integer() && l1.ty.size(&Default::default()) <= 2,
                            _ => false,
                        },
                        _ => false,
                    };
                    if hit {
                        let (Stmt::Expr(e1), Stmt::Expr(e2)) = (v[k].clone(), v[k + 1].clone()) else { unreachable!() };
                        let (ExprKind::Assign(None, l1, r1), ExprKind::Assign(Some(op), _, c)) = (e1.kind, e2.kind) else { unreachable!() };
                        let t = l1.ty.clone();
                        let mut a = *r1;
                        if a.ty.size(&Default::default()) != t.size(&Default::default()) || a.ty.is_signed() != t.is_signed() {
                            a = Expr { kind: ExprKind::Cast(Box::new(a), true), ty: t.unqual(), line: e2.line };
                        }
                        let bt = if t.size(&Default::default()) == 1 { Ty::int() } else { t.unqual() };
                        if a.ty.size(&Default::default()) != bt.size(&Default::default()) {
                            a = Expr { kind: ExprKind::Cast(Box::new(a), true), ty: bt.clone(), line: e2.line };
                        }
                        let mut c = *c;
                        if c.ty.size(&Default::default()) != bt.size(&Default::default()) || c.ty.is_signed() != bt.is_signed() {
                            c = Expr { kind: ExprKind::Cast(Box::new(c), true), ty: bt.clone(), line: e2.line };
                        }
                        // (a constant first, the value second: the value, then the constant)
                        let swapped = const_val(&a).is_some() && const_val(&c).is_none();
                        let (a, c) = if swapped { (c, Expr { kind: ExprKind::Const(const_val(&a).unwrap()), ty: bt.clone(), line: e2.line }) } else { (a, c) };
                        let kk = match (const_val(&a), const_val(&c)) {
                            (Some(x), Some(y)) if std::env::var("NOFOLDKK").is_err() => match op {
                                BinOp::And => Some(x & y),
                                BinOp::Or => Some(x | y),
                                BinOp::Xor => Some(x ^ y),
                                BinOp::Add => Some(x.wrapping_add(y)),
                                BinOp::Sub => Some(x.wrapping_sub(y)),
                                _ => None,
                            },
                            _ => None,
                        };
                        let mut val = if let Some(n) = kk {
                            let n = match (t.size(&Default::default()), t.is_signed()) {
                                (1, false) => n & 0xff,
                                (1, true) => n as i8 as i64,
                                (2, false) => n & 0xffff,
                                _ => n as i16 as i64,
                            };
                            Expr { kind: ExprKind::Const(n), ty: bt.clone(), line: e2.line }
                        } else {
                            Expr { kind: ExprKind::Bin(op, Box::new(a), Box::new(c)), ty: bt.clone(), line: e2.line }
                        };
                        if bt.size(&Default::default()) != t.size(&Default::default()) {
                            val = Expr { kind: ExprKind::Cast(Box::new(val), true), ty: t.unqual(), line: e2.line };
                        }
                        v[k] = Stmt::Expr(Expr { kind: ExprKind::Const(0), ty: e1.ty.clone(), line: e1.line });
                        if !swapped {
                            FOLDED.with(|m| m.borrow_mut().insert(e2.line));
                        }
                        v[k + 1] = Stmt::Expr(Expr { kind: ExprKind::Assign(None, l1, Box::new(val)), ty: e2.ty.clone(), line: e2.line });
                    }
                }
                fold_compound(&mut v[k], cands);
            }
        }
        Stmt::If(_, a, b, _) => {
            fold_compound(a, cands);
            if let Some(b) = b {
                fold_compound(b, cands);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => fold_compound(b, cands),
        _ => {}
    }
}

fn forward(s: &Stmt, cands: &std::collections::HashSet<VKey>, n: &std::collections::HashMap<VKey, usize>, in_a: &mut std::collections::HashSet<VKey>) {
    match s {
        Stmt::Block(v, ..) => {
            // (a case's first statement grouped with its label: the
            // statements after it follow on)
            let flat: Vec<Stmt>;
            let v = if std::env::var("NOFWDCASE").is_err() && v.iter().any(|x| matches!(x, Stmt::Block(w, ..) if matches!(w.first(), Some(Stmt::Case(..) | Stmt::Default(..))))) {
                flat = v.iter().flat_map(|x| match x {
                    Stmt::Block(w, ..) if matches!(w.first(), Some(Stmt::Case(..) | Stmt::Default(..))) => w.clone(),
                    _ => vec![x.clone()],
                }).collect();
                &flat
            } else {
                v
            };
            for k in 0..v.len() {
                if k + 1 < v.len() {
                    if let Stmt::Expr(e) = &v[k] {
                        if let ExprKind::Assign(None, l, r) = &e.kind {
                            if let ExprKind::Var(x) = &l.kind {
                                let _ = r;
                                let key = vkey(x);
                                // (a switch compared through a tree: the
                                // variable kept)
                                let tree = std::env::var("NOSWTREEKEEP").is_err() && matches!(&v[k + 1], Stmt::Switch(_, b, _) if {
                                    let mut cs = vec![];
                                    case_vals(b, &mut cs);
                                    cs.sort();
                                    let nn = cs.len() as i64;
                                    (nn >= 6 || std::env::var("NOSWLINKEEP").is_err() && nn >= std::env::var("SWLKN").ok().and_then(|x| x.parse().ok()).unwrap_or(2)) && !(nn >= 6 && cs[cs.len() - 1] - cs[0] + 1 < 2 * nn)
                                });
                                // (past stores of a nonzero constant to a global byte: A untouched)
                                let mut j = k + 1;
                                if std::env::var("NOFWDK").is_err() {
                                    while j + 1 < v.len() && matches!(&v[j], Stmt::Expr(e2) if matches!(&e2.kind, ExprKind::Assign(None, l2, r2) if l2.ty.size(&Default::default()) == 1 && matches!(const_val(r2), Some(c) if c != 0) && matches!(&strip_casts(l2).kind, ExprKind::Var(g) if g.borrow().global || matches!(g.borrow().storage, Storage::Extern | Storage::Static)) && l2.ty.q & Q_VOLATILE == 0)) {
                                        j += 1;
                                    }
                                }
                                // (past a global's one bit set or cleared: A untouched)
                                if std::env::var("NOFWDBIT").is_err() {
                                    while j + 1 < v.len() && matches!(&v[j], Stmt::Expr(e2) if matches!(&e2.kind, ExprKind::Assign(None, l2, r2) if matches!(const_val(r2), Some(0 | 1)) && matches!(&strip_casts(l2).kind, ExprKind::Member(b2, _, _, Some((_, 1))) if l2.ty.q & Q_VOLATILE == 0 && matches!(&b2.kind, ExprKind::Var(g) if g.borrow().global || matches!(g.borrow().storage, Storage::Extern | Storage::Static))))) {
                                        j += 1;
                                    }
                                }
                                // (read only as one far table's row, the product kept for the
                                // statements after: read once)
                                let row_once = std::env::var("NOFLMUL").is_err() && {
                                    let cnt = n.get(&key).copied().unwrap_or(0);
                                    let mut prods: Vec<String> = vec![];
                                    let mut seen = 0usize;
                                    let mut i = j;
                                    while i < v.len() && seen < cnt {
                                        let Stmt::Expr(e2) = &v[i] else { break };
                                        let mut here = 0usize;
                                        let mut all = 0usize;
                                        walk_expr(e2, &mut |y| {
                                            if let ExprKind::Bin(BinOp::Mul, a2, k2) = &y.kind {
                                                if matches!(&strip_casts(a2).kind, ExprKind::Var(z) if vkey(z) == key) && matches!(const_val(k2), Some(c) if c > 0 && (c & (c - 1) != 0 || std::env::var("NOFLMUL2").is_err() && c > 1)) && y.ty.size(&Default::default()) == 4 {
                                                    here += 1;
                                                    prods.push(sx(y));
                                                }
                                            }
                                            if matches!(&y.kind, ExprKind::Var(z) if vkey(z) == key) {
                                                all += 1;
                                            }
                                        });
                                        if all == 0 || here != all {
                                            break;
                                        }
                                        seen += all;
                                        i += 1;
                                    }
                                    seen == cnt && cnt > 1 && prods.iter().all(|p| *p == prods[0])
                                };
                                // (the product a shift: the row kept by cse_lrow, the
                                // index left in A and read there)
                                let row_keep = row_once && std::env::var("NOFLMUL2").is_err() && {
                                    let mut p2 = false;
                                    if let Stmt::Expr(e2) = &v[j] {
                                        walk_expr(e2, &mut |y| {
                                            if let ExprKind::Bin(BinOp::Mul, a2, k2) = &y.kind {
                                                if matches!(&strip_casts(a2).kind, ExprKind::Var(z) if vkey(z) == key) && matches!(const_val(k2), Some(c) if c > 1 && c & (c - 1) == 0) {
                                                    p2 = true;
                                                }
                                            }
                                        });
                                    }
                                    p2
                                };
                                // (a copy into a local never read, then the read: past it)
                                let mut copied_dead = false;
                                if std::env::var("NOFWDCOPY").is_err() && j + 1 < v.len() && n.get(&key).copied() == Some(2) {
                                    if let Stmt::Expr(e2) = &v[j] {
                                        if let ExprKind::Assign(None, l2, r2) = &e2.kind {
                                            if matches!((&strip_casts(l2).kind, &strip_casts(r2).kind), (ExprKind::Var(y), ExprKind::Var(z)) if vkey(z) == key && cands.contains(&vkey(y)) && n.get(&vkey(y)).copied().unwrap_or(0) == 0) {
                                                copied_dead = true;
                                                j += 1;
                                            }
                                        }
                                    }
                                }
                                if std::env::var("DBGFWD").ok().as_deref() == Some(&*x.borrow().name) {
                                    eprintln!("FWD cand={} n={:?} tree={} next={}", cands.contains(&key), n.get(&key), tree, match &v[j] { Stmt::Expr(e) => sx(e), Stmt::Switch(e, ..) => format!("switch {}", sx(e)), _ => "other".into() });
                                }
                                // (a compound assignment folded: not carried in A)
                                let sw_val = std::env::var("NOFOLDKEEP").is_err() && FOLDED.with(|m| m.borrow().contains(&e.line));
                                if cands.contains(&key) && (n.get(&key).copied() == Some(1) || row_once || copied_dead || MULTI.with(|m| m.borrow().contains(&key)) && j == k + 1 && matches!(strip_casts(r).kind, ExprKind::Call(..)) && strip_casts(r).ty.size(&Default::default()) < l.ty.size(&Default::default())) && (x.borrow().ty.size(&Default::default()) <= 2 || std::env::var("NOFWDLONG").is_err() && x.borrow().ty.size(&Default::default()) == 4 && x.borrow().ty.is_integer()) && !tree && !sw_val {
                                    if let Some(u) = stmt_first_leaf(&v[j]) {
                                        if matches!(&u.kind, ExprKind::Var(y) if vkey(y) == key) {
                                            if copied_dead {
                                                COPY_DEAD.with(|m| m.borrow_mut().insert(key));
                                            }
                                            if row_keep && n.get(&key).copied() != Some(1) {
                                                ROW_KEEP.with(|m| m.borrow_mut().insert(key));
                                            } else if row_once && n.get(&key).copied() != Some(1) {
                                                ROW_ONCE.with(|m| m.borrow_mut().insert(key));
                                            }
                                            in_a.insert(key);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                forward(&v[k], cands, n, in_a);
            }
        }
        Stmt::If(_, a, b, _) => {
            forward(a, cands, n, in_a);
            if let Some(b) = b {
                forward(b, cands, n, in_a);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => forward(b, cands, n, in_a),
        _ => {}
    }
}

/// The case values of a switch's body (not of a switch inside it).
fn case_vals(s: &Stmt, out: &mut Vec<i64>) {
    match s {
        Stmt::Case(k, _) => out.push(*k),
        Stmt::Block(v, ..) => v.iter().for_each(|x| case_vals(x, out)),
        Stmt::If(_, a, b, _) => {
            case_vals(a, out);
            if let Some(b) = b {
                case_vals(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => case_vals(b, out),
        Stmt::Label(..) => {}
        _ => {}
    }
}

fn drop_stores(s: &mut Stmt, gone: &std::collections::HashSet<*const Expr>) {
    match s {
        Stmt::Expr(e) => {
            if gone.contains(&(e as *const Expr)) {
                let line = e.line;
                *e = Expr { kind: ExprKind::Const(0), ty: e.ty.clone(), line };
            }
        }
        Stmt::Block(v, ..) => v.iter_mut().for_each(|x| drop_stores(x, gone)),
        Stmt::If(_, a, b, _) => {
            drop_stores(a, gone);
            if let Some(b) = b {
                drop_stores(b, gone);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => drop_stores(b, gone),
        _ => {}
    }
}

// ------------------------------------------------------------- flow graph

#[derive(Default, Clone)]
pub struct Node {
    pub uses: Vec<VKey>,
    pub defs: Vec<VKey>,
    pub succ: Vec<usize>,
    pub depth: u32,
    // (the depth counted for register weights)
    pub wdepth: u32,
    pub call: bool,
    pub expr: Option<*const Expr>,
}

#[derive(Default)]
struct Cfg {
    nodes: Vec<Node>,
    depth: u32,
    wdepth: u32,
    // (the enclosing loops' bodies: whether each has a break)
    lbrk: Vec<bool>,
    brk: Vec<Vec<usize>>,
    cont: Vec<Vec<usize>>,
    labels: std::collections::HashMap<Rc<str>, usize>,
    gotos: Vec<(usize, Rc<str>)>,
    cases: Vec<Vec<usize>>,
}

/// An operation the code does by calling a runtime helper (MULL, DIVW, ...).
fn helper_op(op: BinOp, ty: &Ty, b: &Expr) -> bool {
    let sz = ty.size(&Default::default());
    if ty.is_float() || !ty.is_integer() {
        return false;
    }
    let pow2 = matches!(strip_casts(b).kind, ExprKind::Const(k) if k > 0 && (k & (k - 1)) == 0);
    match op {
        BinOp::Mul => sz == 4 && !pow2,
        BinOp::Div | BinOp::Mod => sz == 4 && !pow2 || sz == 2 && ty.is_signed(),
        _ => false,
    }
}

fn refs(e: &Expr, uses: &mut Vec<VKey>, defs: &mut Vec<VKey>, call: &mut bool) {
    // (a runtime helper's call: a call)
    if std::env::var("NOHELPCALL").is_err() {
        match &e.kind {
            ExprKind::Bin(op, _, b) if helper_op(*op, &e.ty, b) => *call = true,
            ExprKind::Assign(Some(op), l, b) if helper_op(*op, &l.ty, b) => *call = true,
            _ => {}
        }
    }
    match &e.kind {
        ExprKind::Var(v) => uses.push(vkey(v)),
        ExprKind::Assign(op, l, r) => {
            refs(r, uses, defs, call);
            match &strip_casts(l).kind {
                ExprKind::Var(v) => {
                    if op.is_some() {
                        uses.push(vkey(v));
                    }
                    defs.push(vkey(v));
                }
                _ => refs(l, uses, defs, call),
            }
        }
        ExprKind::IncDec(_, _, x) => match &strip_casts(x).kind {
            ExprKind::Var(v) => {
                uses.push(vkey(v));
                defs.push(vkey(v));
            }
            _ => refs(x, uses, defs, call),
        },
        ExprKind::Bin(_, a, b) | ExprKind::Comma(a, b) => {
            refs(a, uses, defs, call);
            refs(b, uses, defs, call);
        }
        ExprKind::Cond(a, b, c) => {
            refs(a, uses, defs, call);
            refs(b, uses, defs, call);
            refs(c, uses, defs, call);
        }
        ExprKind::Un(_, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Member(x, ..) | ExprKind::Addr(x) => refs(x, uses, defs, call),
        ExprKind::Call(f, args) => {
            *call = true;
            refs(f, uses, defs, call);
            for a in args {
                refs(a, uses, defs, call);
            }
        }
        ExprKind::Builtin(_, args) => {
            for a in args {
                refs(a, uses, defs, call);
            }
        }
        _ => {}
    }
}

impl Cfg {
    /// The `break`s leaving the loop whose body is `s`.
    fn nbrk(s: &Stmt) -> usize {
        match s {
            Stmt::Break(..) => 1,
            Stmt::Block(v, _, _) => v.iter().map(Self::nbrk).sum(),
            Stmt::If(_, a, b, _) => Self::nbrk(a) + b.as_ref().map_or(0, |b| Self::nbrk(b)),
            _ => 0,
        }
    }
    // (for register weights: a loop left by two breaks or more, inside a
    // loop itself left by a break, counts no deeper than that loop
    // (NOBRKD; af_mark_heard))
    fn loop_dd(&self, b: &Stmt) -> u32 {
        if std::env::var("NOBRKD").is_err() && self.wdepth >= 1 && Self::nbrk(b) >= 2 && self.lbrk.last().copied().unwrap_or(false) { 0 } else { 1 }
    }

    fn node(&mut self, e: Option<&Expr>, preds: &[usize]) -> usize {
        let mut n = Node { depth: self.depth, wdepth: self.wdepth, expr: e.map(|e| e as *const Expr), ..Default::default() };
        if let Some(e) = e {
            let mut call = false;
            refs(e, &mut n.uses, &mut n.defs, &mut call);
            n.call = call;
            // (a temporary set first, then read: not live before)
            if std::env::var("NOCOMMADEF").is_err() {
                if let ExprKind::Comma(a, _) = &e.kind {
                    if let ExprKind::Assign(None, l, r) = &a.kind {
                        if let ExprKind::Var(t) = &l.kind {
                            let tk = vkey(t);
                            if &*t.borrow().name == ".cset" && !mentions(r, tk) {
                                n.uses.retain(|u| *u != tk);
                            }
                        }
                    }
                }
            }
            // (a common value set first in a test, through its first
            // operands: not live before)
            if std::env::var("NOCDLAND").is_err() {
                let mut x = e;
                let mut logic = false;
                loop {
                    match &x.kind {
                        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) => {
                            logic = true;
                            x = a
                        }
                        ExprKind::Cast(a, _) => x = a,
                        ExprKind::Comma(a, _) => {
                            if let ExprKind::Assign(None, l, r) = &a.kind {
                                if let ExprKind::Var(t) = &l.kind {
                                    let tk = vkey(t);
                                    if logic && t.borrow().name.starts_with(".cse") && !mentions(r, tk) {
                                        n.uses.retain(|u| *u != tk);
                                    }
                                }
                            }
                            break;
                        }
                        _ => break,
                    }
                }
            }
        }
        let k = self.nodes.len();
        self.nodes.push(n);
        for p in preds {
            self.nodes[*p].succ.push(k);
        }
        k
    }
    fn link(&mut self, from: &[usize], to: usize) {
        for p in from {
            self.nodes[*p].succ.push(to);
        }
    }
    fn stmt(&mut self, s: &Stmt, cur: Vec<usize>) -> Vec<usize> {
        match s {
            Stmt::Expr(e) => vec![self.node(Some(e), &cur)],
            Stmt::Decl(v, _) => match &v.borrow().init {
                Some(Init::Expr(e)) => {
                    let n = self.node(Some(e), &cur);
                    self.nodes[n].defs.push(vkey(v));
                    vec![n]
                }
                _ => cur,
            },
            Stmt::Block(v, ..) => {
                let mut c = cur;
                for x in v {
                    c = self.stmt(x, c);
                }
                c
            }
            Stmt::If(c, a, b, _) => {
                let n = self.node(Some(c), &cur);
                if std::env::var("NOCSBDEF").is_err() {
                    csb_def_first(c, &mut self.nodes[n]);
                }
                let mut fa = self.stmt(a, vec![n]);
                match b {
                    Some(b) => fa.extend(self.stmt(b, vec![n])),
                    None => fa.push(n),
                }
                fa
            }
            Stmt::While(c, b, ..) => {
                let dd = self.loop_dd(b);
                self.lbrk.push(Self::nbrk(b) >= 1);
                self.depth += 1; self.wdepth += dd;
                let h = self.node(Some(c), &cur);
                self.brk.push(vec![]);
                self.cont.push(vec![]);
                let fb = self.stmt(b, vec![h]);
                self.link(&fb, h);
                let cs = self.cont.pop().unwrap();
                self.link(&cs, h);
                self.depth -= 1; self.wdepth -= dd; self.lbrk.pop();
                let mut out = vec![h];
                out.extend(self.brk.pop().unwrap());
                out
            }
            Stmt::DoWhile(b, c, ..) => {
                let dd = self.loop_dd(b);
                self.lbrk.push(Self::nbrk(b) >= 1);
                self.depth += 1; self.wdepth += dd;
                let h = self.node(None, &cur);
                self.brk.push(vec![]);
                self.cont.push(vec![]);
                let mut fb = self.stmt(b, vec![h]);
                fb.extend(self.cont.pop().unwrap());
                let t = self.node(Some(c), &fb);
                self.link(&[t], h);
                self.depth -= 1; self.wdepth -= dd; self.lbrk.pop();
                let mut out = vec![t];
                out.extend(self.brk.pop().unwrap());
                out
            }
            Stmt::For(i, c, st, b, ..) => {
                let cur = match i {
                    Some(i) => vec![self.node(Some(i), &cur)],
                    None => cur,
                };
                let dd = self.loop_dd(b);
                self.lbrk.push(Self::nbrk(b) >= 1);
                self.depth += 1; self.wdepth += dd;
                let h = self.node(c.as_ref(), &cur);
                self.brk.push(vec![]);
                self.cont.push(vec![]);
                let mut fb = self.stmt(b, vec![h]);
                fb.extend(self.cont.pop().unwrap());
                let t = self.node(st.as_ref(), &fb);
                self.link(&[t], h);
                self.depth -= 1; self.wdepth -= dd; self.lbrk.pop();
                let mut out = if c.is_some() { vec![h] } else { vec![] };
                out.extend(self.brk.pop().unwrap());
                out
            }
            Stmt::Switch(e, b, _) => {
                let n = self.node(Some(e), &cur);
                self.brk.push(vec![]);
                self.cases.push(vec![n]);
                let fb = self.stmt(b, vec![]);
                let _ = self.cases.pop();
                let mut out = fb;
                // (without a default: on past the switch)
                if !has_default(b) {
                    out.push(n);
                }
                out.extend(self.brk.pop().unwrap());
                out
            }
            Stmt::Case(..) | Stmt::Default(..) => {
                let mut p = cur;
                if let Some(c) = self.cases.last() {
                    p.extend(c.iter().copied());
                }
                vec![self.node(None, &p)]
            }
            Stmt::Break(_) => {
                if let Some(b) = self.brk.last_mut() {
                    b.extend(cur);
                }
                vec![]
            }
            Stmt::Continue(_) => {
                if let Some(c) = self.cont.last_mut() {
                    c.extend(cur);
                }
                vec![]
            }
            Stmt::Return(e, _) => {
                self.node(e.as_ref(), &cur);
                vec![]
            }
            Stmt::Goto(l, _) => {
                for p in &cur {
                    self.gotos.push((*p, l.clone()));
                }
                vec![]
            }
            Stmt::Label(l, _) => {
                let n = self.node(None, &cur);
                self.labels.insert(l.clone(), n);
                vec![n]
            }
            _ => cur,
        }
    }
}

fn has_default(s: &Stmt) -> bool {
    match s {
        Stmt::Default(_) => true,
        Stmt::Block(v, ..) => v.iter().any(has_default),
        Stmt::If(_, a, b, _) => has_default(a) || b.as_ref().map_or(false, |b| has_default(b)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => has_default(b),
        _ => false,
    }
}

/// The graph and each node's live-out set.
pub struct Flow {
    pub nodes: Vec<Node>,
    pub live_out: Vec<std::collections::HashSet<VKey>>,
    /// (the nodes falling off the function's end)
    pub fin: Vec<usize>,
}

/// A node expression's variable reads and plain writes, in order:
/// (is a write, variable).
fn expr_order(e: &Expr, ev: &mut Vec<(bool, VKey)>) {
    match &e.kind {
        ExprKind::Var(v) => ev.push((false, vkey(v))),
        ExprKind::Assign(op, l, r) => {
            if let ExprKind::Var(v) = &strip_casts(l).kind {
                if op.is_some() {
                    ev.push((false, vkey(v)));
                }
                expr_order(r, ev);
                ev.push((true, vkey(v)));
            } else {
                expr_order(l, ev);
                expr_order(r, ev);
            }
        }
        ExprKind::Bin(_, a, b) | ExprKind::Comma(a, b) => {
            expr_order(a, ev);
            expr_order(b, ev);
        }
        ExprKind::Un(_, a) | ExprKind::IncDec(_, _, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) => expr_order(a, ev),
        ExprKind::Cond(a, b, c) => {
            expr_order(a, ev);
            expr_order(b, ev);
            expr_order(c, ev);
        }
        ExprKind::Call(g, args) => {
            expr_order(g, ev);
            args.iter().for_each(|x| expr_order(x, ev));
        }
        ExprKind::Builtin(_, args) => args.iter().for_each(|x| expr_order(x, ev)),
        _ => {}
    }
}

/// (a kept product set where first read, before any read of it, in an
/// if's test: not live before (NOCSBDEF))
fn csb_def_first(e: &Expr, n: &mut Node) {
    let tks: Vec<VKey> = n.defs.iter().copied().filter(|d| unsafe { (&**d).borrow().name.starts_with(".csb") }).collect();
    for tk in tks {
        let hit = std::cell::Cell::new(None);
        let r = sure_first(e, &|y| match &y.kind {
            ExprKind::Assign(None, l, r) if matches!(&l.kind, ExprKind::Var(t) if vkey(t) == tk) => { hit.set(Some(!mentions(r, tk))); true }
            ExprKind::Var(t) if vkey(t) == tk => { hit.set(Some(false)); true }
            _ => false,
        }, None);
        if r == Some(true) && hit.get() == Some(true) {
            n.uses.retain(|u| *u != tk);
        }
    }
}

pub fn flow(body: &Stmt) -> Flow {
    let mut g = Cfg::default();
    let entry = g.node(None, &[]);
    let fin = g.stmt(body, vec![entry]);
    for (p, l) in std::mem::take(&mut g.gotos) {
        if let Some(&n) = g.labels.get(&l) {
            g.nodes[p].succ.push(n);
        }
    }
    let n = g.nodes.len();
    // (a temporary set inside a node's expression before it is read
    // there: not live into the node (NOCTUE; lcd_send_seg_a); also a
    // block's kept scaled index and a kept far row offset (NOCSBUE))
    let mut ue: Vec<Vec<VKey>> = g.nodes.iter().map(|x| x.uses.clone()).collect();
    let csbue = std::env::var("NOCSBUE").is_err();
    // (a named local set there before any read: not live into the node either (NOUENAMED))
    let uen = std::env::var("NOUENAMED").is_err();
    if std::env::var("NOCTUE").is_err() {
        for (k, nd) in g.nodes.iter().enumerate() {
            let Some(e) = nd.expr else { continue };
            let e: &Expr = unsafe { &*e };
            let mut ev = vec![];
            expr_order(e, &mut ev);
            let mut cts: Vec<VKey> = vec![];
            crate::ast::walk_expr(e, &mut |x| if let ExprKind::Var(v) = &x.kind { if v.borrow().name.starts_with(".ct") || csbue && matches!(&*v.borrow().name, ".csb" | ".lc") || uen && !v.borrow().name.starts_with('.') || &*v.borrow().name == ".xl" || std::env::var("NOCSRUE").is_err() && &*v.borrow().name == ".csr" { cts.push(vkey(v)); } });
            ue[k].retain(|u| {
                let tmp = cts.contains(u);
                !(tmp && matches!(ev.iter().find(|x| x.1 == *u), Some((true, _))))
            });
        }
    }
    let mut live_in: Vec<std::collections::HashSet<VKey>> = vec![Default::default(); n];
    let mut live_out: Vec<std::collections::HashSet<VKey>> = vec![Default::default(); n];
    loop {
        let mut changed = false;
        for k in (0..n).rev() {
            let mut out = std::collections::HashSet::new();
            for s in &g.nodes[k].succ {
                out.extend(live_in[*s].iter().copied());
            }
            let mut inn: std::collections::HashSet<VKey> = out.iter().filter(|v| !g.nodes[k].defs.contains(v)).copied().collect();
            inn.extend(ue[k].iter().copied());
            if inn != live_in[k] || out != live_out[k] {
                live_in[k] = inn;
                live_out[k] = out;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Flow { nodes: g.nodes, live_out, fin }
}

/// Registers for the locals still needing a place.
pub fn allocate(body: &Stmt, locals: &[VarRef], dead: &std::collections::HashSet<VKey>) -> std::collections::HashMap<VKey, u8> {
    allocate_w(body, locals, dead, &Default::default(), &[0, 1])
}

/// Whether a switch's value is kept in RW0 for its compares.
pub fn switch_holds_rw0(s: &Stmt) -> bool {
    fn cases(s: &Stmt, out: &mut Vec<i64>) {
        match s {
            Stmt::Case(k, _) => out.push(*k),
            Stmt::Block(v, ..) => v.iter().for_each(|x| cases(x, out)),
            Stmt::If(_, a, b, _) => {
                cases(a, out);
                if let Some(b) = b {
                    cases(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => cases(b, out),
            _ => {}
        }
    }
    match s {
        Stmt::Switch(e, b, _) => {
            if switch_holds_rw0_here(s) {
                return true;
            }
            let _ = e;
            switch_holds_rw0(b)
        }
        Stmt::Block(v, ..) => v.iter().any(switch_holds_rw0),
        Stmt::If(_, a, b, _) => switch_holds_rw0(a) || b.as_ref().map_or(false, |b| switch_holds_rw0(b)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => switch_holds_rw0(b),
        _ => false,
    }
}

/// Optimized: each switch compared through a tree keeps its value in a
/// temporary variable, given a register as the others are.
pub fn switch_temps(body: &Stmt) -> Vec<(VarRef, *const Expr)> {
    fn cases(s: &Stmt, out: &mut Vec<i64>) {
        match s {
            Stmt::Case(k, _) => out.push(*k),
            Stmt::Block(v, ..) => v.iter().for_each(|x| cases(x, out)),
            Stmt::If(_, a, b, _) => {
                cases(a, out);
                if let Some(b) = b {
                    cases(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => cases(b, out),
            _ => {}
        }
    }
    // reads of the value by a tree of n values: on its first path, after
    fn loads(n: usize, first: bool) -> (u64, u64) {
        let add = |a: (u64, u64), b: (u64, u64)| (a.0 + b.0, a.1 + b.1);
        let one = if first { (1, 0) } else { (0, 1) };
        if n < if first { 6 } else { 5 } {
            return (one.0 * n as u64, one.1 * n as u64);
        }
        let m = (n - 1) / 2;
        add(add((2 * one.0, 2 * one.1), loads(m, first)), loads(n - m - 1, false))
    }
    let mk = |name: &str, line: u32, id: u32| -> VarRef {
        std::rc::Rc::new(std::cell::RefCell::new(Var {
            name: name.into(),
            ty: Ty::base(Base::UInt),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id,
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
    };
    fn walk(s: &Stmt, out: &mut Vec<(VarRef, *const Expr)>, mk: &dyn Fn(&str, u32, u32) -> VarRef) {
        match s {
            Stmt::Switch(e, b, _) => {
                let mut v = vec![];
                cases(b, &mut v);
                // (a case falling straight into the default: not tested)
                if std::env::var("NOSWUNT").is_err() {
                    let un = untested_cases(b);
                    let mut drop = vec![];
                    fn cs(s: &Stmt, un: &std::collections::HashSet<*const Stmt>, out: &mut Vec<i64>) {
                        match s {
                            Stmt::Case(k, _) if un.contains(&(s as *const Stmt)) => out.push(*k),
                            Stmt::Block(v, ..) => v.iter().for_each(|x| cs(x, un, out)),
                            Stmt::If(_, a, b, _) => {
                                cs(a, un, out);
                                if let Some(b) = b {
                                    cs(b, un, out);
                                }
                            }
                            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => cs(b, un, out),
                            _ => {}
                        }
                    }
                    cs(b, &un, &mut drop);
                    v.retain(|x| !drop.contains(x));
                }
                v.sort();
                v.dedup();
                // (a tree's: a few compared in turn keep a scratch register)
                // (or a few compared in turn, on a value computed: one temporary)
                let fr = v.len() > 1 && matches!(&strip_casts(e).kind, ExprKind::Var(x) if SW_FRAME.with(|m| m.borrow().contains(&vkey(x))));
                let small = v.len() < 6 && (v.len() > 1 || std::env::var("NOSWT1").is_ok()) && std::env::var("NOSWTSMALL").is_err() && (!matches!(strip_casts(e).kind, ExprKind::Var(_)) || fr) && !is_bitfield(strip_casts(e));
                if (switch_holds_rw0_here(s) || fr && std::env::var("SWFTEMP").is_ok()) && (v.len() >= 6 || small || std::env::var("SWTALL").is_ok()) {
                    let se = strip_casts(e);
                    let gref = std::env::var("NOSWG").is_err() && matches!(&se.kind, ExprKind::Deref(x) if matches!(&x.kind, ExprKind::Var(t) if &*t.borrow().name == ".g"));
                    // (a plain member of a global: a load too)
                    let gmem = std::env::var("NOSWVMEM").is_err() && !is_bitfield(se) && {
                        let mut b = se;
                        while let ExprKind::Member(x, ..) = &b.kind {
                            b = strip_casts(x);
                        }
                        !std::ptr::eq(b, se) && matches!(&b.kind, ExprKind::Var(g) if { let gb = g.borrow(); gb.global || matches!(gb.storage, Storage::Extern | Storage::Static) })
                    };
                    let simple = (matches!(se.kind, ExprKind::Var(_)) && !fr || gref || gmem) && se.ty.q & Q_VOLATILE == 0;
                    let byte = se.ty.size(&Default::default()) == 1;
                    let (f, o) = loads(v.len(), true);
                    let _ = byte;
                    // (a value not a variable's: held in one first, its
                    // first path compared with that)
                    if !simple && !small && std::env::var("NOSWV2").is_err() {
                        let tv = mk(".swv", e.line, u32::MAX - 1000 - out.len() as u32);
                        let wv = std::env::var("SWVW").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(1);
                        SW_TMP.with(|m| m.borrow_mut().push((vkey(&tv), e as *const Expr, wv)));
                        out.push((tv, e as *const Expr));
                    }
                    // (a few compared in turn: a temporary like any other)
                    let tv = mk(if small && std::env::var("NOSWSN").is_err() { ".tsw" } else { ".sw" }, e.line, u32::MAX - out.len() as u32);
                    let n = if simple || std::env::var("NOSWV2").is_ok() { f * (!simple) as u64 + o } else { o };
                    SW_TMP.with(|m| m.borrow_mut().push((vkey(&tv), e as *const Expr, 1 + n)));
                    out.push((tv, e as *const Expr));
                }
                walk(b, out, mk);
            }
            Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, out, mk)),
            Stmt::If(_, a, b, _) => {
                walk(a, out, mk);
                if let Some(b) = b {
                    walk(b, out, mk);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => walk(b, out, mk),
            _ => {}
        }
    }
    SW_TMP.with(|m| m.borrow_mut().clear());
    let mut out = vec![];
    walk(body, &mut out, &mk);
    out
}

/// Small switches (2 to 5 values) on a plain local: (the local, the value).
pub fn small_var_switches(s: &Stmt, out: &mut Vec<VarRef>) {
    match s {
        Stmt::Switch(e, b, _) => {
            if let ExprKind::Var(v) = &strip_casts(e).kind {
                let mut n = 0;
                fn cnt(s: &Stmt, n: &mut usize) { match s { Stmt::Case(..) => *n += 1, Stmt::Block(v, ..) => v.iter().for_each(|x| cnt(x, n)), Stmt::If(_, a, b, _) => { cnt(a, n); if let Some(b) = b { cnt(b, n); } } Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => cnt(b, n), _ => {} } }
                cnt(b, &mut n);
                let vb = v.borrow();
                if (2..6).contains(&n) && !vb.global && matches!(vb.storage, Storage::Auto | Storage::Register) && !vb.param && !vb.name.starts_with('.') && vb.ty.q & Q_VOLATILE == 0 {
                    out.push(v.clone());
                }
            }
            small_var_switches(b, out);
        }
        Stmt::Block(v, ..) => v.iter().for_each(|x| small_var_switches(x, out)),
        Stmt::If(_, a, b, _) => { small_var_switches(a, out); if let Some(b) = b { small_var_switches(b, out); } }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => small_var_switches(b, out),
        _ => {}
    }
}

/// The variables a switch holding its value in RW0 reads for it.
fn switch_rw0_vars(s: &Stmt, out: &mut std::collections::HashSet<VKey>) {
    match s {
        Stmt::Switch(e, b, _) => {
            if switch_holds_rw0_here(s) {
                crate::ast::walk_expr(e, &mut |x| {
                    if let ExprKind::Var(v) = &x.kind {
                        out.insert(vkey(v));
                    }
                });
            }
            switch_rw0_vars(b, out);
        }
        Stmt::Block(v, ..) => v.iter().for_each(|x| switch_rw0_vars(x, out)),
        Stmt::If(_, a, b, _) => {
            switch_rw0_vars(a, out);
            if let Some(b) = b {
                switch_rw0_vars(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => switch_rw0_vars(b, out),
        _ => {}
    }
}

/// This switch (not those inside it) keeps its value in RW0.
fn switch_holds_rw0_here(s: &Stmt) -> bool {
    fn cases(s: &Stmt, out: &mut Vec<i64>) {
        match s {
            Stmt::Case(k, _) => out.push(*k),
            Stmt::Block(v, ..) => v.iter().for_each(|x| cases(x, out)),
            Stmt::If(_, a, b, _) => {
                cases(a, out);
                if let Some(b) = b {
                    cases(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => cases(b, out),
            _ => {}
        }
    }
    match s {
        Stmt::Switch(e, b, _) => {
            let mut v = vec![];
            cases(b, &mut v);
            v.sort();
            v.dedup();
            // (one value tested, not a variable's: compared from A)
            if std::env::var("NOSWT1").is_err() && std::env::var("NOSWH1").is_err() && v.len() >= 2 {
                let un = untested_cases(b);
                let mut cs: Vec<(*const Stmt, i64)> = vec![];
                fn walk(s: &Stmt, out: &mut Vec<(*const Stmt, i64)>) {
                    match s {
                        Stmt::Case(k, _) => out.push((s as *const Stmt, *k)),
                        Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, out)),
                        Stmt::If(_, a, b, _) => {
                            walk(a, out);
                            if let Some(b) = b {
                                walk(b, out);
                            }
                        }
                        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => walk(b, out),
                        _ => {}
                    }
                }
                walk(b, &mut cs);
                let mut t: Vec<i64> = cs.iter().filter(|(p, _)| !un.contains(p)).map(|x| x.1).collect();
                t.sort();
                t.dedup();
                let table = v.len() >= 6 && v[v.len() - 1] - v[0] + 1 < 2 * v.len() as i64;
                if t.len() == 1 && !table {
                    return false;
                }
            }
            let n = v.len() as i64;
            if n > 0 {
                let (lo, hi) = (v[0], v[v.len() - 1]);
                let table = n >= 6 && hi - lo + 1 < 2 * n;
                let se = strip_casts(e);
                // (a global read through its kept address: as the global)
                let gref = std::env::var("NOSWG").is_err() && matches!(&se.kind, ExprKind::Deref(x) if matches!(&x.kind, ExprKind::Var(t) if &*t.borrow().name == ".g"));
                let simple = (matches!(se.kind, ExprKind::Var(_)) || gref) && se.ty.q & Q_VOLATILE == 0;
                let byte = se.ty.size(&Default::default()) == 1;
                if std::env::var("NOSWRV0").is_err() && SWBF_ON.with(|c| c.get()) && !table && matches!(&se.kind, ExprKind::Var(v) if { let b = v.borrow(); b.name.starts_with(".cse") && !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) }) {
                    return false;
                }
                if SWBF_ON.with(|c| c.get()) && is_bitfield(se) && n < 6 {
                    return false;
                }
                if !table && (n >= 6 && !(simple && !byte) || !simple) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

thread_local! {
    /// a bitfield switch's value not counted as holding RW0
    pub static SWBF_ON: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

thread_local! {
    /// a far table's address kept in RL0: RW0 and RW1 not given out
    pub static RESV01: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

/// O1: the far table read most in the function, its address kept in RL0
pub fn far_base_pick(body: &Stmt) -> Option<VarRef> {
    let min = std::env::var("FBWT").ok().and_then(|x| x.parse::<usize>().ok()).unwrap_or(6);
    let mut cnt: Vec<(VarRef, usize)> = vec![];
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Var(v) = &x.kind {
                let b = v.borrow();
                if (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.is_array() && b.ty.q & Q_FAR != 0 {
                    // (not a table of structures)
                    let mut el = &b.ty;
                    while let TyKind::Array(x, _) = &el.kind { el = x; }
                    if std::env::var("NOFBNOST").is_err() && el.is_struct() { return; }
                    drop(b);
                    match cnt.iter_mut().find(|q| Rc::ptr_eq(&q.0, v)) {
                        Some(q) => q.1 += 1,
                        None => cnt.push((v.clone(), 1)),
                    }
                }
            }
        })
    });
    let mut best: Option<(VarRef, usize)> = None;
    if std::env::var("DBGFB").is_ok() {
        for (v, n) in &cnt {
            if *n >= 3 { eprintln!("FB {} {}", v.borrow().name, n); }
        }
    }
    for (v, n) in cnt {
        if n >= min && best.as_ref().map_or(true, |b| n > b.1) {
            best = Some((v, n));
        }
    }
    FB_N.with(|c| c.set(best.as_ref().map_or(0, |b| b.1)));
    best.map(|b| b.0)
}

thread_local! {
    /// the far base's read count (the last pick)
    pub static FB_N: std::cell::Cell<usize> = std::cell::Cell::new(0);
}

thread_local! {
    /// kept globals' registers (the last allocation)
    pub static G_REGKEYS: std::cell::RefCell<Vec<(u8, VKey)>> = Default::default();
    /// kept globals dropped for a local the code put off RW4/RW5
    pub static EVICT: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    pub static EVICT_NEED: std::cell::Cell<Option<VKey>> = std::cell::Cell::new(None);
    pub static CV_REGS: std::cell::RefCell<std::collections::HashSet<u8>> = Default::default();
    /// a pointer plus an index less a constant summed into a second
    /// scratch (PRIXK at rt 1): the sites made so far, those to be made the
    /// old way, and one that found no register (the function made again)
    pub static PRIXK_N: std::cell::Cell<u32> = std::cell::Cell::new(0);
    pub static PRIXK_OFF: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
    pub static PRIXK_FAIL: std::cell::Cell<Option<u32>> = std::cell::Cell::new(None);
}

thread_local! {
    /// a row-and-index sum in a loop before named locals (the retry)
    static CSR_FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// (a named local left in the frame: a loop's row-and-index sums ahead of
/// the named locals, and allocated again (NOCSRSPILL))
pub fn allocate_w(body: &Stmt, locals: &[VarRef], dead: &std::collections::HashSet<VKey>, given: &std::collections::HashMap<VKey, u64>, gregs: &[u8]) -> std::collections::HashMap<VKey, u8> {
    let r = allocate_w0(body, locals, dead, given, gregs);
    if std::env::var("NOCSRSPILL").is_ok() {
        return r;
    }
    let cands = candidates(locals);
    let live: Vec<&VarRef> = locals.iter().filter(|v| cands.contains(&vkey(v)) && !dead.contains(&vkey(v))).collect();
    if live.iter().any(|v| &*v.borrow().name == ".csr") && live.iter().any(|v| !v.borrow().name.starts_with('.') && v.borrow().ty.size(&Default::default()) <= 2 && !r.contains_key(&vkey(v))) {
        CSR_FIRST.with(|c| c.set(true));
        let r2 = allocate_w0(body, locals, dead, given, gregs);
        CSR_FIRST.with(|c| c.set(false));
        return r2;
    }
    r
}

fn allocate_w0(body: &Stmt, locals: &[VarRef], dead: &std::collections::HashSet<VKey>, given: &std::collections::HashMap<VKey, u64>, gregs: &[u8]) -> std::collections::HashMap<VKey, u8> {
    let cands = candidates(locals);
    let live: Vec<&VarRef> = locals.iter().filter(|v| cands.contains(&vkey(v)) && !dead.contains(&vkey(v))).collect();
    let fl = flow(body);
    // weights: references, ten times over per loop level
    let mut w: std::collections::HashMap<VKey, u64> = Default::default();
    for n in &fl.nodes {
        let f = 10u64.pow(n.wdepth.min(6));
        for v in n.uses.iter().chain(n.defs.iter()) {
            *w.entry(*v).or_insert(0) += f;
        }
    }
    // (a copy dropped: counted for its source, three times over)
    if std::env::var("NOCOPYW").is_err() {
        for (x, v, f) in COPY_W.with(|m| m.borrow().clone()) {
            if !live.iter().any(|l| vkey(l) == x) && w.contains_key(&v) {
                let k: u64 = std::env::var("COPYW").ok().and_then(|t| t.parse().ok()).unwrap_or(3);
                *w.get_mut(&v).unwrap() += k * f;
            }
        }
    }
    // (a hoisted value's copy for a loop inside: that read not counted)
    if std::env::var("NOLHNESTW").is_err() {
        for (c, src) in LH_NEST.with(|m| m.borrow().clone()) {
            for n in &fl.nodes {
                if n.defs.contains(&c) && n.uses.contains(&src) {
                    if let Some(x) = w.get_mut(&src) { *x = x.saturating_sub(10u64.pow(n.depth.min(6))); }
                }
            }
        }
    }
    // (a chain's kept lead value: ahead of the others)
    if std::env::var("NOLTW").is_err() {
        for v in live.iter().filter(|v| &*v.borrow().name == ".lt") {
            if let Some(x) = w.get_mut(&vkey(v)) {
                *x += 1_000_000;
            }
        }
    }
    // (a local stored by one statement and read first by the next, the
    // value still in A: that read not counted (NOSTW; lcd_send_seg_a))
    if std::env::var("NOSTW").is_err() {
        fn lead(e: &Expr) -> Option<&Expr> {
            match &e.kind {
                ExprKind::Comma(a, _) => lead(a),
                ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(t) if t.borrow().name.starts_with('.')) => lead(r),
                ExprKind::Bin(BinOp::Mul, a, c) if const_val(c).is_some() => lead(a),
                _ => first_leaf(e),
            }
        }
        fn pairs(s: &Stmt, out: &mut Vec<(*const Expr, VKey)>) {
            match s {
                Stmt::Block(v, ..) => {
                    for k in 0..v.len() {
                        if let (Stmt::Expr(e), Some(Stmt::Expr(e2))) = (&v[k], v.get(k + 1)) {
                            if let ExprKind::Assign(None, l, _) = &e.kind {
                                if let ExprKind::Var(x) = &strip_casts(l).kind {
                                    if !x.borrow().name.starts_with('.') && matches!(lead(e2).map(|u| &strip_casts(u).kind), Some(ExprKind::Var(y)) if vkey(y) == vkey(x)) {
                                        out.push((e2 as *const Expr, vkey(x)));
                                    }
                                }
                            }
                        }
                        pairs(&v[k], out);
                    }
                }
                Stmt::If(_, a, b, _) => {
                    pairs(a, out);
                    if let Some(b) = b {
                        pairs(b, out);
                    }
                }
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) | Stmt::For(_, _, _, b, ..) => pairs(b, out),
                _ => {}
            }
        }
        let mut ps = vec![];
        pairs(body, &mut ps);
        for (e, k) in ps {
            if let Some(n) = fl.nodes.iter().find(|n| n.expr == Some(e)) {
                if std::env::var("DBGSTW").is_ok() {
                    eprintln!("stw {}", unsafe { &*e }.line);
                }
                if let Some(x) = w.get_mut(&k) {
                    *x = x.saturating_sub(10u64.pow(n.wdepth.min(6)));
                }
            }
        }
    }
    // (stores merged past a join: counted as written)
    SUNK_W.with(|m| {
        for (k, x) in m.borrow().iter() {
            if w.contains_key(k) {
                *w.get_mut(k).unwrap() += *x;
            }
        }
    });
    // (a switch on a local compares in turn, reading it for each case;
    // in a loop, ten times for each loop around)
    // (not where a switch's value has a temporary of its own)
    if std::env::var("NOSWRDW").is_err() {
        let tmp_exprs: Vec<*const Expr> = SW_TMP.with(|m| m.borrow().iter().map(|x| x.1).collect());
        for v in live.iter().filter(|v| !v.borrow().name.starts_with('.')) {
            let k = vkey(v);
            if std::env::var("SWRDSKIP").is_ok() && tmp_exprs.iter().any(|e| mentions(unsafe { &**e }, k)) {
                continue;
            }
            let x = switch_reads_d(body, k, 1, std::env::var("NOSWRDD").is_err()) as u64;
            if x > 0 {
                *w.entry(k).or_insert(0) += x;
            }
        }
    }
    // (a parameter's stand-in: its prologue copy not counted)
    if std::env::var("PSW").is_ok() {
        for k in PSTAND.with(|m| m.borrow().clone()) {
            if let Some(x) = w.get_mut(&k) {
                *x = x.saturating_sub(1);
            }
        }
    }
    for (k, x) in given {
        w.insert(*k, *x);
    }
    let swt: Vec<(VKey, *const Expr, u64)> = SW_TMP.with(|m| m.borrow().clone());
    let sw_node = |e: *const Expr| fl.nodes.iter().position(|n| n.expr == Some(e));
    for (k, e, n) in &swt {
        let d = sw_node(*e).map_or(0, |i| fl.nodes[i].depth);
        w.insert(*k, n * 10u64.pow(d.min(6)));
    }
    if std::env::var("DBGNODES").is_ok() {
        for (i, n) in fl.nodes.iter().enumerate() { eprintln!("NODE {} d={} call={} succ={:?} {}", i, n.depth, n.call, n.succ, n.expr.map_or(String::new(), |e| sx(unsafe { &*e }))); }
    }
    if std::env::var("DBGLIVE").is_ok() {
        for v in &live { let k = vkey(v); let ln: Vec<usize> = (0..fl.nodes.len()).filter(|&i| fl.live_out[i].contains(&k)).collect(); let d: Vec<usize> = (0..fl.nodes.len()).filter(|&i| fl.nodes[i].defs.contains(&k)).collect(); let u: Vec<usize> = (0..fl.nodes.len()).filter(|&i| fl.nodes[i].uses.contains(&k)).collect(); eprintln!("LIVE {} out={:?} defs={:?} uses={:?}", v.borrow().name, ln, d, u); }
    }
    // interference: a variable written while another is live
    let mut inter: std::collections::HashSet<(VKey, VKey)> = Default::default();
    let mut across_call: std::collections::HashSet<VKey> = Default::default();
    // (a local never read: its stores live nowhere)
    let unread_ok = std::env::var("NOUNREADINT").is_err();
    let read: std::collections::HashSet<VKey> = fl.nodes.iter().flat_map(|n| n.uses.iter().copied()).collect();
    for (k, n) in fl.nodes.iter().enumerate() {
        let out = &fl.live_out[k];
        for d in &n.defs {
            for o in out {
                if unread_ok && !read.contains(d) && live.iter().any(|v| vkey(v) == *o && v.borrow().name.starts_with(".cse")) && !fl.nodes[..=k].iter().any(|n| n.defs.contains(o)) {
                    continue;
                }
                // (a row's scaled index (CSEFLD) not yet reached: not live)
                if std::env::var("NOFLDLIVE").is_err() && FLD_S.with(|m| m.borrow().contains(o)) && !fl.nodes[..=k].iter().any(|n| n.defs.contains(o) || n.uses.contains(o)) {
                    continue;
                }
                if o != d {
                    inter.insert((*d, *o));
                    inter.insert((*o, *d));
                }
            }
        }
        // (a value set inside a node's expression: live with what the
        // expression reads after)
        let ctue = std::env::var("NOCTUE").is_err();
        if let (Some(e), false) = (n.expr, std::env::var("NOINNERDEF").is_ok()) {
            let e: &Expr = unsafe { &*e };
            fn order(e: &Expr, ev: &mut Vec<(bool, VKey)>) {
                match &e.kind {
                    ExprKind::Var(v) => ev.push((false, vkey(v))),
                    ExprKind::Assign(op, l, r) => {
                        if let ExprKind::Var(v) = &strip_casts(l).kind {
                            if op.is_some() {
                                ev.push((false, vkey(v)));
                            }
                            order(r, ev);
                            ev.push((true, vkey(v)));
                        } else {
                            order(l, ev);
                            order(r, ev);
                        }
                    }
                    ExprKind::Bin(_, a, b) | ExprKind::Comma(a, b) => {
                        order(a, ev);
                        order(b, ev);
                    }
                    ExprKind::Un(_, a) | ExprKind::IncDec(_, _, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) => order(a, ev),
                    ExprKind::Cond(a, b, c) => {
                        order(a, ev);
                        order(b, ev);
                        order(c, ev);
                    }
                    ExprKind::Call(g, args) => {
                        order(g, ev);
                        args.iter().for_each(|x| order(x, ev));
                    }
                    ExprKind::Builtin(_, args) => args.iter().for_each(|x| order(x, ev)),
                    _ => {}
                }
            }
            let mut ev = vec![];
            order(e, &mut ev);
            for (i, (isdef, d)) in ev.iter().enumerate() {
                if !*isdef || !n.defs.contains(d) || !live.iter().any(|v| vkey(v) == *d && (&*v.borrow().name == ".cse2" || ctue && v.borrow().name.starts_with(".ct"))) {
                    continue;
                }
                for (_, o) in &ev[i + 1..] {
                    if o != d {
                        inter.insert((*d, *o));
                        inter.insert((*o, *d));
                    }
                }
            }
        }
        if n.call {
            for o in out {
                // (a kept product set in a test making a call, read after it (NOCSBDEF))
                if !n.defs.contains(o) || std::env::var("NOCSBDEF").is_err() && !n.uses.contains(o) && unsafe { (&**o).borrow().name.starts_with(".csb") } {
                    across_call.insert(*o);
                }
            }
            // (a value used by the call's node and live after it)
            for u in &n.uses {
                if out.contains(u) {
                    across_call.insert(*u);
                }
            }
        }
    }
    // (a row made in a test, read by a loop's start after the loop's
    // counter is set there: apart from what that start sets)
    let crs = IFROW_X.with(|m| m.borrow().clone());
    for n in &fl.nodes {
        for u in n.uses.iter().filter(|u| crs.contains(u)) {
            for d in n.defs.iter().filter(|d| *d != u) {
                inter.insert((*d, *u));
                inter.insert((*u, *d));
            }
        }
    }
    // (a hoisted value's copy for a loop inside: apart from what it copies,
    // its last read there too (NOLHCPINT))
    if std::env::var("NOLHCPINT").is_err() && (OPT_LEVEL.with(|l| l.get()) < 3 || KSIZE_ON.with(|c| c.get())) {
        for (c, src) in LH_NEST.with(|m| m.borrow().clone()) {
            // (-O 1: not where what it copies is read no more (NOLHCPDEAD))
            if std::env::var("NOLHCPDEAD").is_err() && OPT_LEVEL.with(|l| l.get()) < 3 && !KSIZE_ON.with(|c| c.get()) && (0..fl.nodes.len()).filter(|&i| fl.nodes[i].defs.contains(&c)).all(|i| !fl.live_out[i].contains(&src)) && fl.nodes.iter().any(|n| n.defs.contains(&c)) {
                continue;
            }
            inter.insert((c, src));
            inter.insert((src, c));
        }
    }
    // (a switch's temporary: live with all live at its switch, and its
    // other)
    for (k, e, _) in &swt {
        for (k2, e2, _) in &swt {
            if e == e2 && k != k2 {
                inter.insert((*k, *k2));
            }
        }
        if let Some(i) = sw_node(*e) {
            for o in fl.nodes[i].uses.iter().chain(fl.live_out[i].iter()) {
                inter.insert((*k, *o));
                inter.insert((*o, *k));
            }
        }
    }
    // (a few compared in turn: its temporary live through the switch's body)
    if std::env::var("SWTINT").is_ok() {
        fn find<'a>(s: &'a Stmt, e: *const Expr) -> Option<&'a Stmt> {
            match s {
                Stmt::Switch(x, b, _) => if std::ptr::eq(x, e) { Some(&**b) } else { find(b, e) },
                Stmt::Block(v, ..) => v.iter().find_map(|y| find(y, e)),
                Stmt::If(_, a, b, _) => find(a, e).or_else(|| b.as_ref().and_then(|b| find(b, e))),
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => find(b, e),
                _ => None,
            }
        }
        for (k, e, _) in &swt {
            if !live.iter().any(|v| vkey(v) == *k && &*v.borrow().name == ".tsw") {
                continue;
            }
            if let Some(b) = find(body, *e) {
                let mut defs: std::collections::HashSet<VKey> = Default::default();
                each_expr(b, &mut |x| crate::ast::walk_expr(x, &mut |y| {
                    if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &y.kind {
                        if let ExprKind::Var(v) = &strip_casts(l).kind {
                            defs.insert(vkey(v));
                        }
                    }
                }));
                for d in defs {
                    if d != *k {
                        inter.insert((*k, d));
                        inter.insert((d, *k));
                    }
                }
            }
        }
    }
    let across_live = across_call.clone();
    // (also: a call between a variable's first and last reference)
    let mut span: std::collections::HashMap<VKey, (usize, usize)> = Default::default();
    for (k, n) in fl.nodes.iter().enumerate() {
        for v in n.uses.iter().chain(n.defs.iter()) {
            let e = span.entry(*v).or_insert((k, k));
            e.1 = k;
        }
    }
    for (v, (a, b)) in &span {
        if a < b && fl.nodes[*a + 1..*b].iter().any(|n| n.call) || fl.nodes[*a..=*b].iter().any(|n| n.call && n.uses.contains(v)) {
            across_call.insert(*v);
        }
    }
    // (a block's kept scaled index: set and read in its own run of
    // statements, live there only)
    let csb: std::collections::HashSet<VKey> = CSEB_USES.with(|m| m.borrow().keys().copied().collect());
    if !csb.is_empty() && std::env::var("NOCSBINT").is_err() {
        inter.retain(|(x, y)| !csb.contains(x) && !csb.contains(y));
        if std::env::var("NOCSBALL").is_err() {
            // (no register shared with a variable of the function; a kept
            // far row offset only where live (NOCSBALLLC))
            let csblc = std::env::var("NOCSBUE").is_err() && std::env::var("NOCSBALLLC").is_err();
            let unread = |o: VKey| std::env::var("CSBUNREAD").is_ok() && !fl.nodes.iter().any(|n| n.uses.contains(&o));
            for k in &csb {
                for v in live.iter() {
                    let o = vkey(v);
                    if !csb.contains(&o) && !unread(o) && !(std::env::var("NOTSW4").is_err() && &*v.borrow().name == ".tsw") && !(csblc && &*v.borrow().name == ".lc") && &*v.borrow().name != ".xl" {
                        inter.insert((*k, o));
                        inter.insert((o, *k));
                    }
                }
            }
        }
        for k in &csb {
            let Some(&(a, b)) = span.get(k) else { continue };
            for i in a..=b {
                let n = &fl.nodes[i];
                let mut others: Vec<VKey> = fl.live_out[i].iter().copied().collect();
                others.extend(n.uses.iter().copied());
                others.extend(n.defs.iter().copied());
                for o in others {
                    if o == *k {
                        continue;
                    }
                    if csb.contains(&o) && !span.get(&o).map_or(false, |&(c, d)| c <= b && a <= d) {
                        continue;
                    }
                    if CSB_DERIV.with(|m| m.borrow().iter().any(|p| *p == (*k, o) || *p == (o, *k))) && { let (c, d) = span.get(&o).copied().unwrap_or((0, 0)); c == b || d == a } {
                        continue;
                    }
                    inter.insert((*k, o));
                    inter.insert((o, *k));
                }
            }
        }
    }
    // (a local a switch tests: held through the switch's body; not in a
    // leaf function (NOSWLLEAF))
    if std::env::var("NOSWLIVE").is_err() && !(std::env::var("NOSWLLEAF").is_err() && !fl.nodes.iter().any(|n| n.call)) {
        fn sws(s: &Stmt, out: &mut Vec<(VKey, Vec<VKey>)>) {
            match s {
                Stmt::Switch(e, b, _) => {
                    let mut nc = 0usize;
                    fn cc(s: &Stmt, n: &mut usize) { match s { Stmt::Case(..) => *n += 1, Stmt::Block(v, ..) => v.iter().for_each(|x| cc(x, n)), _ => {} } }
                    cc(b, &mut nc);
                    let maxc: usize = std::env::var("SWLIVEN").ok().and_then(|t| t.parse().ok()).unwrap_or(3);
                    if nc > maxc { sws(b, out); return; }
                    if let ExprKind::Var(v) = &strip_casts(e).kind {
                        let mut d = vec![];
                        each_expr(b, &mut |x| crate::ast::walk_expr(x, &mut |y| {
                            if let ExprKind::Assign(_, l, _) = &y.kind {
                                if let ExprKind::Var(t) = &strip_casts(l).kind { d.push(vkey(t)); }
                            }
                        }));
                        out.push((vkey(v), d));
                    }
                    sws(b, out);
                }
                Stmt::Block(v, ..) => v.iter().for_each(|x| sws(x, out)),
                Stmt::If(_, a, b, _) => { sws(a, out); if let Some(b) = b { sws(b, out); } }
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => sws(b, out),
                _ => {}
            }
        }
        let mut v = vec![];
        sws(body, &mut v);
        for (k, ds) in v {
            if !live.iter().any(|x| vkey(x) == k && !x.borrow().name.starts_with('.')) { continue; }
            for d in ds {
                if d != k && live.iter().any(|x| vkey(x) == d && !x.borrow().name.starts_with('.')) {
                    inter.insert((k, d));
                    inter.insert((d, k));
                }
            }
        }
    }
    // (in a leaf function without loops, a named word or byte last read
    // in an if's test: held to the test's farther target, the function's
    // end for a branch out (NOBRLIVE))
    BRL.with(|m| m.borrow_mut().clear());
    if std::env::var("NOBRLIVE").is_err() {
        let named = |k: VKey| live.iter().any(|x| vkey(x) == k && !x.borrow().name.starts_with('.') && x.borrow().ty.size(&Default::default()) <= 2);
        let leafok = std::env::var("BRLIVEALL").is_ok() || !fl.nodes.iter().any(|n| n.call || n.depth >= 1);
        fn ifconds(s: &Stmt, out: &mut Vec<*const Expr>) {
            match s {
                Stmt::Block(v, ..) => v.iter().for_each(|x| ifconds(x, out)),
                Stmt::If(c, a, b, _) => { out.push(c as *const Expr); ifconds(a, out); if let Some(b) = b { ifconds(b, out); } }
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => ifconds(b, out),
                _ => {}
            }
        }
        let mut conds = vec![];
        ifconds(body, &mut conds);
        for i in 0..fl.nodes.len() {
            let n = &fl.nodes[i];
            if !leafok || !n.expr.map_or(false, |e| conds.contains(&e)) { continue; }
            let exit = n.succ.len() < 2 || n.succ.iter().any(|&s| fl.nodes[s].succ.is_empty() && fl.nodes[s].expr.is_none());
            let t = if exit { fl.nodes.len() } else { n.succ.iter().copied().max().unwrap_or(i) };
            if t <= i + 1 { continue; }
            for &k in &n.uses {
                if fl.live_out[i].contains(&k) || !named(k) { continue; }
                for j in i + 1..t {
                    let m = &fl.nodes[j];
                    let mut others: Vec<VKey> = fl.live_out[j].iter().copied().collect();
                    others.extend(m.defs.iter().copied());
                    others.extend(m.uses.iter().copied());
                    for o in others {
                        if o != k && named(o) {
                            if inter.insert((k, o)) { BRL.with(|m| m.borrow_mut().insert(k)); }
                            inter.insert((o, k));
                        }
                    }
                }
            }
        }
    }
    // (an index into a global array: addressed @RWn+symbol, RW0-RW3 only)
    let mut indexing: std::collections::HashSet<VKey> = Default::default();
    // (a pointer read through with no displacement: @RW0..@RW2 only)
    let mut deref0: std::collections::HashSet<VKey> = Default::default();
    if std::env::var("NODEREF012").is_err() {
        each_expr(body, &mut |e| {
            let mut lhs: std::collections::HashSet<*const Expr> = Default::default();
            crate::ast::walk_expr(e, &mut |x| {
                if let ExprKind::Assign(None, l, _) = &x.kind {
                    lhs.insert(&**l as *const Expr);
                }
                // (a member at a displacement: @RWn+d serves)
                if let ExprKind::Member(y, _, off, _) = &x.kind {
                    if *off != 0 || lhs.contains(&(x as *const Expr)) {
                        lhs.insert(&**y as *const Expr);
                    }
                }
                if let ExprKind::Deref(p) = &x.kind {
                    if !lhs.contains(&(x as *const Expr)) {
                        if let ExprKind::Var(v) = &strip_casts(p).kind {
                            if v.borrow().ty.is_ptr() {
                                deref0.insert(vkey(v));
                            }
                        }
                    }
                }
            })
        });
    }
    each_expr(body, &mut |e| {
        // (a kept scaled index's own setting: its index not indexing)
        if std::env::var("CSBNOIDX").is_ok() && matches!(&e.kind, ExprKind::Assign(None, l, _) if matches!(&strip_casts(l).kind, ExprKind::Var(v) if &*v.borrow().name == ".csb")) {
            return;
        }
        let mut e = e.clone();
        walk_mut(&mut e, &mut |x| {
            // (a variable multiplied by a constant not a power of two)
            if let ExprKind::Bin(BinOp::Mul, a, b) = &x.kind {
                if std::env::var("NOMULLOW").is_err() {
                    for (p, c) in [(a, b), (b, a)] {
                        if let (ExprKind::Var(v), Some(k)) = (&strip_casts(p).kind, const_val(strip_casts(c))) {
                            if k > 0 && k & (k - 1) != 0 {
                                indexing.insert(vkey(v));
                            }
                        }
                    }
                }
            }
            if let ExprKind::Bin(BinOp::Add, a, b) = &x.kind {
                for (p, i) in [(a, b), (b, a)] {
                    let glob = matches!(&strip_casts(p).kind, ExprKind::Addr(y) if matches!(&y.kind, ExprKind::Var(g) if { let g = g.borrow(); g.global || matches!(g.storage, Storage::Extern | Storage::Static) }));
                    if glob {
                        if let ExprKind::Var(v) = &strip_casts(i).kind {
                            indexing.insert(vkey(v));
                        }
                        if let ExprKind::Bin(BinOp::Mul | BinOp::Shl, y, _) = &strip_casts(i).kind {
                            if let ExprKind::Var(v) = &strip_casts(y).kind {
                                indexing.insert(vkey(v));
                            }
                        }
                    }
                }
            }
            false
        });
    });
    // (in a leaf, a local set and read once, multiplied by a constant: the
    // leaf list)
    let mut mulleaf: std::collections::HashSet<VKey> = Default::default();
    if std::env::var("NOMULLEAF").is_err() && !fl.nodes.iter().any(|n| n.call) {
        for v in live.iter() {
            let k = vkey(v);
            if indexing.contains(&k) && !v.borrow().name.starts_with('.') && fl.nodes.iter().filter(|n| n.uses.contains(&k)).count() == 1 && fl.nodes.iter().filter(|n| n.defs.contains(&k)).count() == 1 {
                let mut mul = false;
                let mut idx = false;
                each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                    if let ExprKind::Bin(BinOp::Mul, a, b) = &x.kind {
                        for (p, c) in [(a, b), (b, a)] {
                            if matches!(&strip_casts(p).kind, ExprKind::Var(y) if vkey(y) == k) && const_val(strip_casts(c)).is_some() { mul = true; }
                        }
                    }
                    if let ExprKind::Bin(BinOp::Add, a, b) = &x.kind {
                        for (p, i) in [(a, b), (b, a)] {
                            if matches!(&strip_casts(p).kind, ExprKind::Addr(_)) && crate::opt::mentions(i, k) { idx = true; }
                        }
                    }
                }));
                if mul && !idx {
                    indexing.remove(&k);
                    mulleaf.insert(k);
                }
            }
        }
    }
    // (a bit-field's read-back value and a later one: not shared)
    if std::env::var("NOCSENOSHARE").is_err() {
        let sh: Vec<VKey> = live.iter().filter(|v| { let n = v.borrow().name.clone(); &*n == ".cse2" || &*n == ".fd" }).map(|v| vkey(v)).collect();
        for a in &sh { for b in &sh { if a != b { inter.insert((*a, *b)); } } }
    }
    // (an address put aside, never read: its register held to the end)
    for g in live.iter().filter(|v| &*v.borrow().name == ".pa") {
        let gk = vkey(g);
        let Some(lo) = fl.nodes.iter().position(|n| n.defs.contains(&gk)) else { continue };
        for o in live.iter() {
            let ok = vkey(o);
            if ok != gk && fl.nodes.iter().enumerate().any(|(i, n)| i > lo && (n.defs.contains(&ok) || n.uses.contains(&ok))) {
                inter.insert((gk, ok));
                inter.insert((ok, gk));
            }
        }
    }
    // (a function's only kept global address: a .lv temporary within its
    // extent kept off its register)
    if std::env::var("NOGLVIVL").is_err() && live.iter().filter(|v| &*v.borrow().name == ".g").count() == 1 {
        let ext = |k: &VKey| -> Option<(usize, usize)> {
            let a = fl.nodes.iter().position(|n| n.defs.contains(k) || n.uses.contains(k))?;
            let b = fl.nodes.iter().rposition(|n| n.defs.contains(k) || n.uses.contains(k))?;
            Some((a, b))
        };
        for g in live.iter().filter(|v| &*v.borrow().name == ".g") {
            let gk = vkey(g);
            let Some((ga, gb)) = ext(&gk) else { continue };
            for o in live.iter().filter(|v| &*v.borrow().name == ".lv") {
                let ok = vkey(o);
                if let Some((oa, ob)) = ext(&ok) {
                    if oa < gb && ga < ob {
                        inter.insert((gk, ok));
                        inter.insert((ok, gk));
                    }
                }
            }
        }
    }
    // (a named local live across a call whose extent meets a kept global
    // address's: kept off its register)
    if std::env::var("NOGLOCIVL").is_err() {
        let ext = |k: &VKey| -> Option<(usize, usize)> {
            let a = fl.nodes.iter().position(|n| n.defs.contains(k) || n.uses.contains(k))?;
            let b = fl.nodes.iter().rposition(|n| n.defs.contains(k) || n.uses.contains(k))?;
            Some((a, b))
        };
        for g in live.iter().filter(|v| &*v.borrow().name == ".g") {
            let gk = vkey(g);
            let Some((ga, gb)) = ext(&gk) else { continue };
            for o in live.iter().filter(|v| !v.borrow().name.starts_with('.')) {
                let ok = vkey(o);
                if !across_live.contains(&ok) { continue; }
                if let Some((oa, ob)) = ext(&ok) {
                    if oa < gb && ga < ob {
                        inter.insert((gk, ok));
                        inter.insert((ok, gk));
                    }
                }
            }
        }
    }
    if std::env::var("DBGINT").is_ok() {
        for a in live.iter() {
            for b in live.iter() {
                if inter.contains(&(vkey(a), vkey(b))) {
                    eprintln!("INT {}@{} {}@{}", a.borrow().name, a.borrow().line, b.borrow().name, b.borrow().line);
                }
            }
        }
        for (i, n) in fl.nodes.iter().enumerate() {
            let nm = |k: &VKey| live.iter().find(|v| vkey(v) == *k).map(|v| v.borrow().name.to_string()).unwrap_or("?".into());
            eprintln!("NODE {} defs={:?} uses={:?} out={:?}", i, n.defs.iter().map(nm).collect::<Vec<_>>(), n.uses.iter().map(nm).collect::<Vec<_>>(), fl.live_out[i].iter().map(nm).collect::<Vec<_>>());
        }
    }
    // (a common value holding a local array's address: after a named local
    // of weight five or less)
    let mut faddr: std::collections::HashSet<VKey> = Default::default();
    if std::env::var("NOFADDRLAST").is_err() {
        each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(None, l, r) = &x.kind {
                if let (ExprKind::Var(v), ExprKind::Addr(y)) = (&strip_casts(l).kind, &strip_casts(r).kind) {
                    if v.borrow().name.starts_with(".cse") && matches!(&strip_casts(y).kind, ExprKind::Var(g) if { let g = g.borrow(); !g.global && !matches!(g.storage, Storage::Extern | Storage::Static) && !g.name.starts_with('.') }) {
                        faddr.insert(vkey(v));
                    }
                }
            }
        }));
    }
    let fth: u64 = 5;
    // (a local set by the statement reading such an address last: kept off
    // its register)
    // (a named local whose extent holds such an address's: kept off its
    // register)
    if std::env::var("NOFADDRIVL").is_err() {
        let ext = |k: &VKey| -> Option<(usize, usize)> {
            let a = fl.nodes.iter().position(|n| n.defs.contains(k) || n.uses.contains(k))?;
            let b = fl.nodes.iter().rposition(|n| n.defs.contains(k) || n.uses.contains(k))?;
            Some((a, b))
        };
        let fm = std::env::var("NOFADDRIN").is_err();
        for k in faddr.iter() {
            let Some((ka, kb)) = ext(k) else { continue };
            for o in live.iter().filter(|o| !o.borrow().name.starts_with('.')) {
                let ok = vkey(o);
                if let Some((oa, ob)) = ext(&ok) {
                    // (the address's extent within the local's)
                    let hit = if fm { oa <= ka && kb <= ob } else { oa <= kb && ka <= ob };
                    if hit {
                        inter.insert((*k, ok));
                        inter.insert((ok, *k));
                    }
                }
            }
        }
    }
    if std::env::var("NOFADDRDEF").is_err() {
        for k in faddr.iter() {
            let Some(lu) = fl.nodes.iter().rposition(|n| n.uses.contains(k)) else { continue };
            for o in live.iter() {
                let ok = vkey(o);
                if ok != *k && fl.nodes[lu].defs.contains(&ok) {
                    inter.insert((*k, ok));
                    inter.insert((ok, *k));
                }
            }
        }
    }
    // (a local that is some operation's right operand, not against a
    // constant: in a leaf function RW1 before RW2)
    let mut rop: std::collections::HashSet<VKey> = Default::default();
    if std::env::var("NOOPRW1").is_err() {
        each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Bin(op, a, b) = &x.kind {
                if !matches!(strip_casts(a).kind, ExprKind::Const(..)) {
                    if let ExprKind::Var(v) = &strip_casts(b).kind { rop.insert(vkey(v)); }
                }
                // (so too a compare's left operand against a local (NOROPCMP))
                if std::env::var("NOROPCMP").is_err() && matches!(op, BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne) && matches!(strip_casts(b).kind, ExprKind::Var(..)) {
                    if let ExprKind::Var(v) = &strip_casts(a).kind { if !v.borrow().name.starts_with('.') { rop.insert(vkey(v)); } }
                }
            }
        }));
    }
    let mut order: Vec<(usize, &VarRef)> = live.iter().enumerate().map(|(i, v)| (i, *v)).collect();
    // (a parameter's stand-in read only in conditional code outside loops:
    // a pointer's not weighted up)
    fn top_reads(s: &Stmt, k: VKey) -> bool {
        let rd = |e: &Expr| {
            let e = match &e.kind { ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(x) if vkey(x) == k) => &**r, _ => e };
            !matches!(&e.kind, ExprKind::Var(x) if x.borrow().param) && mentions(e, k)
        };
        match s {
            Stmt::Expr(e) | Stmt::Return(Some(e), _) => rd(e),
            Stmt::Block(v, ..) => v.iter().any(|x| top_reads(x, k)),
            Stmt::If(c, ..) | Stmt::Switch(c, ..) => rd(c),
            Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => rd(c) || top_reads(b, k),
            Stmt::For(i, c, st, b, ..) => i.as_ref().map_or(false, |e| rd(e)) || c.as_ref().map_or(false, |e| rd(e)) || (st.as_ref().map_or(false, |e| rd(e)) || top_reads(b, k)),
            _ => false,
        }
    }
    let topuse = |k: VKey| top_reads(body, k);
    // (read at the top level other than where it is set)
    fn top_reads_nd(s: &Stmt, k: VKey) -> bool {
        let sets = |e: &Expr| { let mut d = false; crate::ast::walk_expr(e, &mut |x| d |= matches!(&x.kind, ExprKind::Assign(_, l, _) if matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == k))); d };
        let rd = |e: &Expr| !sets(e) && mentions(e, k);
        match s {
            Stmt::Expr(e) | Stmt::Return(Some(e), _) => rd(e),
            Stmt::Block(v, ..) => v.iter().any(|x| top_reads_nd(x, k)),
            Stmt::If(c, ..) | Stmt::Switch(c, ..) => rd(c),
            Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => rd(c) || top_reads_nd(b, k),
            Stmt::For(i, c, st, b, ..) => i.as_ref().map_or(false, |e| rd(e)) || c.as_ref().map_or(false, |e| rd(e)) || (st.as_ref().map_or(false, |e| rd(e)) || top_reads_nd(b, k)),
            _ => false,
        }
    }
    let topnd = |k: VKey| std::env::var("NOFAUSE").is_ok() || top_reads_nd(body, k) || fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&k));
    let jpreds = { let mut p = vec![0usize; fl.nodes.len()]; for n in &fl.nodes { for s in &n.succ { p[*s] += 1; } } p };
    let joinv = |k: VKey| (0..fl.nodes.len()).any(|i| jpreds[i] >= 2 && (fl.nodes[i].uses.contains(&k) || fl.live_out[i].contains(&k)));
    let tiedj = std::env::var("NOTIEDJ").is_err();
    // (a leaf function without loops: a parameter's stand-in, not a
    // pointer, index or pointer read through, after the named locals
    // (NOPSLAST); a named local held to a branch's farther target first
    // (NOBRFIRST))
    let leafnl = !fl.nodes.iter().any(|n| n.call || n.depth >= 1);
    let psl = |v: &VarRef| std::env::var("NOPSLAST").is_err() && leafnl && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && !v.borrow().ty.is_ptr() && !indexing.contains(&vkey(v)) && !deref0.contains(&vkey(v));
    let nlv = |v: &VarRef| !v.borrow().name.starts_with('.');
    let brf = |v: &VarRef| std::env::var("NOBRFIRST").is_err() && leafnl && BRL.with(|m| m.borrow().contains(&vkey(v)));
    order.sort_by(|a, b| {
        if psl(a.1) && nlv(b.1) { return std::cmp::Ordering::Greater; }
        if psl(b.1) && nlv(a.1) { return std::cmp::Ordering::Less; }
        if brf(a.1) && nlv(b.1) && !brf(b.1) { return std::cmp::Ordering::Less; }
        if brf(b.1) && nlv(a.1) && !brf(a.1) { return std::cmp::Ordering::Greater; }
        // (a parameter stand-in switched on, across calls: before a kept
        // global's address)
        // (two short common values of one weight: the later first)
        if std::env::var("NOCSELATE").is_err() {
            let sh = |v: &VarRef| { let n = v.borrow().name.clone(); (n.starts_with(".cse") || &*n == ".fd") && !PSTAND.with(|m| m.borrow().contains(&vkey(v))) };
            if sh(a.1) && sh(b.1) && w.get(&vkey(a.1)) == w.get(&vkey(b.1)) {
                let first = |k: VKey| fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)).unwrap_or(0);
                let o = first(vkey(b.1)).cmp(&first(vkey(a.1)));
                if o != std::cmp::Ordering::Equal { return o; }
            }
        }
        if std::env::var("NOGFIRST").is_err() {
            let t: u64 = std::env::var("GFIRST").ok().and_then(|t| t.parse().ok()).unwrap_or(20);
            let g = |v: &VarRef| &*v.borrow().name == ".g" && w.get(&vkey(v)).copied().unwrap_or(0) >= t;
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.');
            if g(a.1) && nl(b.1) { return std::cmp::Ordering::Less; }
            if g(b.1) && nl(a.1) { return std::cmp::Ordering::Greater; }
            // (a kept global's address of over a third a named local's weight: first)
            if std::env::var("NOGFR").is_err() {
                let k: u64 = std::env::var("GFR").ok().and_then(|t| t.parse().ok()).unwrap_or(3);
                let gmin: u64 = std::env::var("GFRMIN").ok().and_then(|t| t.parse().ok()).unwrap_or(17);
                let wv = |v: &VarRef| w.get(&vkey(v)).copied().unwrap_or(0);
                let gg = |v: &VarRef, o: &VarRef| &*v.borrow().name == ".g" && wv(v) >= gmin && nl(o) && wv(v) * k > wv(o);
                if gg(a.1, b.1) { return std::cmp::Ordering::Less; }
                if gg(b.1, a.1) { return std::cmp::Ordering::Greater; }
            }
        }
        // (a parameter stand-in switched on, not across calls: after named
        // locals not across calls)
        if std::env::var("NOPSAFTER").is_err() {
            let ps = |v: &VarRef| PSTAND.with(|m| m.borrow().contains(&vkey(v))) && !across_call.contains(&vkey(v)) && switched_on(body, vkey(v));
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.') && !across_call.contains(&vkey(v));
            if ps(a.1) && nl(b.1) { return std::cmp::Ordering::Greater; }
            if ps(b.1) && nl(a.1) { return std::cmp::Ordering::Less; }
        }
        if std::env::var("NOSWCSEG").is_err() {
            let sc = |v: &VarRef| v.borrow().name.starts_with(".cse") && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && across_call.contains(&vkey(v)) && switch_reads_of(body, vkey(v)) > 0;
            let g = |v: &VarRef| &*v.borrow().name == ".g";
            if sc(a.1) && g(b.1) { return std::cmp::Ordering::Less; }
            if sc(b.1) && g(a.1) { return std::cmp::Ordering::Greater; }
        }
        if std::env::var("NOFADDRLP").is_err() {
            // (a kept local array address live through a loop not using it:
            // ahead of named locals)
            let thr = |v: &VarRef| {
                let k = vkey(v);
                let a = fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k));
                let b = fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k));
                faddr.contains(&k) && matches!((a, b), (Some(a), Some(b)) if fl.nodes[a..=b].iter().any(|n| n.depth >= 1)) && !fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&k) || n.defs.contains(&k)))
            };
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.');
            if thr(a.1) && nl(b.1) { return std::cmp::Ordering::Less; }
            if thr(b.1) && nl(a.1) { return std::cmp::Ordering::Greater; }
        }
        // (a switch's value ahead of a local array's kept address)
        if std::env::var("NOSWFADDR").is_err() {
            let sw = |v: &VarRef| v.borrow().name.starts_with(".sw");
            if sw(a.1) && faddr.contains(&vkey(b.1)) { return std::cmp::Ordering::Less; }
            if sw(b.1) && faddr.contains(&vkey(a.1)) { return std::cmp::Ordering::Greater; }
        }
        let fl5 = |v: &VarRef, o: &VarRef| faddr.contains(&vkey(v)) && !o.borrow().name.starts_with('.') && !(std::env::var("NOFL5PTR").is_err() && o.borrow().ty.is_ptr()) && w.get(&vkey(o)).copied().unwrap_or(0) <= fth;
        if fl5(a.1, b.1) { return std::cmp::Ordering::Greater; }
        if fl5(b.1, a.1) { return std::cmp::Ordering::Less; }
        // (two local arrays' kept addresses: the one referenced first first)
        if std::env::var("NOFADDRORD").is_err() && faddr.contains(&vkey(a.1)) && faddr.contains(&vkey(b.1)) {
            let first = |k: VKey| fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)).unwrap_or(0);
            let o = first(vkey(a.1)).cmp(&first(vkey(b.1)));
            if o != std::cmp::Ordering::Equal { return o; }
        }
        // (not a named pointer referenced in a loop within a loop (NOPMULD2))
        let mul = std::env::var("CSEMUL").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(3);
        let fa = |v: &VarRef| topnd(vkey(v)) && (v.borrow().name.starts_with(".cse") || std::env::var("NOPALLMUL").is_err() && !v.borrow().name.starts_with('.') && !(std::env::var("NOPMULD2").is_err() && fl.nodes.iter().any(|n| n.depth >= 2 && (n.uses.contains(&vkey(v)) || n.defs.contains(&vkey(v)))))) && v.borrow().ty.is_ptr() && !(std::env::var("NOPMULC").is_err() && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && !topuse(vkey(v)) && !(fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&vkey(v))))) && !(std::env::var("PSMUL").is_ok() && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && (std::env::var("PSMULX").is_ok() || !across_call.contains(&vkey(v))));
        let pm: u64 = std::env::var("PSM").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
        let ps = |v: &VarRef| pm > 0 && v.borrow().ty.is_ptr() && PSTAND.with(|m| m.borrow().contains(&vkey(v)));
        // (a parameter's stand-in live across a call, or in a function with
        // calls one no switch tests: its load not counted)
        let psacr = |v: &VarRef| std::env::var("NOPSACR").is_err() && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && (across_call.contains(&vkey(v)) || std::env::var("NOPSNSW").is_err() && fl.nodes.iter().any(|n| n.call) && switch_reads_of(body, vkey(v)) == 0);
        let pm1 = |v: &VarRef| -> u64 { if psacr(v) { 1 } else { 0 } };
        let wa = (w.get(&vkey(a.1)).copied().unwrap_or(0) * if ps(a.1) { pm } else if fa(a.1) { mul } else { 1 }).saturating_sub(pm1(a.1));
        let wb = (w.get(&vkey(b.1)).copied().unwrap_or(0) * if ps(b.1) { pm } else if fa(b.1) { mul } else { 1 }).saturating_sub(pm1(b.1));
        let cf = std::env::var("CSEFIRST").is_ok();
        let ca = cf && a.1.borrow().name.starts_with(".cse");
        let cb = cf && b.1.borrow().name.starts_with(".cse");
        // (a block's kept scaled index: after the rest)
        let hi = std::env::var("NOCSBHI").is_err();
        // (a row kept from an if's test for its else arm: first)
        let csbif = |v: &VarRef| std::env::var("NOCSBIFE").is_err() && CSB_ELSE.with(|m| m.borrow().contains(&vkey(v)));
        let la = hi && &*a.1.borrow().name == ".csb" && !csbif(a.1) || &*a.1.borrow().name == ".pa";
        let lb = hi && &*b.1.borrow().name == ".csb" && !csbif(b.1) || &*b.1.borrow().name == ".pa";
        let (efa, efb) = (csbif(a.1), csbif(b.1));
        let gf = std::env::var("NOGFIRST").is_err();
        // (a kept global's address used in a loop: first; so too a kept
        // pointer global's value)
        let gloop = |v: &VarRef| (&*v.borrow().name == ".g" || std::env::var("NOPLOOP").is_err() && &*v.borrow().name == ".p") && fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&vkey(v)) && (std::env::var("NOGLOOPV").is_ok() || n.expr.map_or(true, |e| {
            // (read through, not only an array's base)
            let mut rd = false;
            let (mut nd, mut ns) = (0, 0);
            crate::ast::walk_expr(unsafe { &*e }, &mut |x| {
                if let ExprKind::Deref(p) = &x.kind {
                    if matches!(&strip_casts(p).kind, ExprKind::Var(y) if vkey(y) == vkey(v)) {
                        nd += 1;
                    }
                    // (or at a constant offset)
                    if std::env::var("NOGLOFF").is_err() && matches!(&strip_casts(p).kind, ExprKind::Bin(BinOp::Add, a, k) if const_val(k).is_some() && matches!(&strip_casts(a).kind, ExprKind::Var(y) if vkey(y) == vkey(v))) {
                        nd += 1;
                    }
                }
                // (only stored to: not read through)
                if let ExprKind::Assign(None, l, _) = &x.kind {
                    if matches!(&strip_casts(l).kind, ExprKind::Deref(p) if matches!(&strip_casts(p).kind, ExprKind::Var(y) if vkey(y) == vkey(v))) {
                        ns += 1;
                    }
                }
                if let ExprKind::Member(p, ..) = &x.kind {
                    rd |= matches!(&strip_casts(p).kind, ExprKind::Deref(q) if matches!(&strip_casts(q).kind, ExprKind::Var(y) if vkey(y) == vkey(v)));
                }
                // (a base indexed by something not only kept globals)
                if let ExprKind::Bin(BinOp::Add, a, b) = &x.kind {
                    for (p, q) in [(a, b), (b, a)] {
                        if matches!(&strip_casts(p).kind, ExprKind::Var(y) if vkey(y) == vkey(v)) {
                            let mut other = false;
                            crate::ast::walk_expr(q, &mut |z| other |= matches!(&z.kind, ExprKind::Var(y) if &*y.borrow().name != ".g"));
                            rd |= other;
                        }
                    }
                }
            });
            rd || nd > if std::env::var("NOGLOOPRD").is_err() { ns } else { 0 }
        })));
        // (only the heaviest kept global put first for a loop)
        let gmax = live.iter().filter(|v| &*v.borrow().name == ".g" || std::env::var("NOPLOOP").is_err() && &*v.borrow().name == ".p").map(|v| given.get(&vkey(v)).copied().unwrap_or(0)).max().unwrap_or(0);
        let heavy = |v: &VarRef| std::env::var("NOGLOOPMAX").is_ok() || given.get(&vkey(v)).copied().unwrap_or(0) >= gmax;
        // (or read for a loop's hoisted value, set before the loop)
        let glh = |v: &VarRef| std::env::var("NOGLHLOOP").is_err() && &*v.borrow().name == ".g" && fl.nodes.iter().any(|n| n.uses.contains(&vkey(v)) && n.expr.map_or(false, |e| { let mut hit = false; crate::ast::walk_expr(unsafe { &*e }, &mut |x| hit |= matches!(&x.kind, ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(t) if &*t.borrow().name == ".lh") && mentions(r, vkey(v)) && matches!(&r.kind, ExprKind::Bin(BinOp::Mul, _, k) if const_val(k).map_or(false, |k| k > 0 && k & (k - 1) == 0)))); hit }));
        // (not ahead of a named pointer read in the loop several times as much)
        let gptr = |v: &VarRef, x: &VarRef| std::env::var("NOGLPTR").is_err() && !x.borrow().name.starts_with('.') && x.borrow().ty.is_ptr() && w.get(&vkey(x)).copied().unwrap_or(0) >= 4 * w.get(&vkey(v)).copied().unwrap_or(0) && fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&vkey(x)));
        // (a leaf function whose loops all sit in a switch's arms: no kept
        // global put first for a loop)
        let glx = std::env::var("NOGLFSW").is_err() && !fl.nodes.iter().any(|n| n.call) && loops_in_switch_only(body);
        // (not when two named locals live across calls, heavier and live
        // with each other, meet it, one of them not referenced between its
        // first and last reads: they keep RW0/RW1 and it no register
        // (NOG2X))
        let g2x = |v: &VarRef| std::env::var("NOG2X").is_err() && {
            let q: Vec<VKey> = live.iter().filter(|x| !x.borrow().name.starts_with('.') && across_call.contains(&vkey(x)) && inter.contains(&(vkey(x), vkey(v))) && w.get(&vkey(x)).copied().unwrap_or(0) > w.get(&vkey(v)).copied().unwrap_or(0)).map(|x| vkey(x)).collect();
            // (referenced between its first and last reads)
            let gu0 = fl.nodes.iter().position(|n| n.uses.contains(&vkey(v))).unwrap_or(0);
            let gu1 = fl.nodes.iter().rposition(|n| n.uses.contains(&vkey(v))).unwrap_or(0);
            let co = |x: &VKey| fl.nodes[gu0..=gu1.max(gu0)].iter().any(|n| n.uses.contains(x) || n.defs.contains(x));
            q.iter().any(|x| q.iter().any(|y| inter.contains(&(*x, *y)) && !co(y)))
        };
        // (in loops only an indexed array's base stored to, another kept
        // global read there in more statements: not first)
        let gst = |v: &VarRef| &*v.borrow().name == ".g" && fl.nodes.iter().filter(|n| n.depth >= 1 && n.uses.contains(&vkey(v))).all(|n| n.expr.map_or(false, |e| {
            let e = unsafe { &*e };
            let mut tot = 0;
            crate::ast::walk_expr(e, &mut |x| tot += matches!(&x.kind, ExprKind::Var(y) if vkey(y) == vkey(v)) as usize);
            let mut st = 0;
            crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, _) = &x.kind {
                if let ExprKind::Deref(p) = &strip_casts(l).kind {
                    if matches!(&strip_casts(p).kind, ExprKind::Bin(BinOp::Add, ..)) && const_val(p).is_none() {
                        crate::ast::walk_expr(p, &mut |z| st += matches!(&z.kind, ExprKind::Var(y) if vkey(y) == vkey(v)) as usize);
                    }
                }
            });
            tot > 0 && st == tot
        }));
        let lpn = |v: &VarRef| fl.nodes.iter().filter(|n| n.depth >= 1 && n.uses.contains(&vkey(v))).count();
        let gstx = |v: &VarRef| std::env::var("NOGSTORE2").is_err() && gst(v) && live.iter().any(|x| vkey(x) != vkey(v) && gloop(x) && !gst(x) && lpn(x) > lpn(v));
        // (one of weight one read in loops only for its value, a scalar's,
        // and stored to: not first (NOGLIGHT))
        let glight = |v: &VarRef| std::env::var("NOGLIGHT").is_err() && &*v.borrow().name == ".g" && given.get(&vkey(v)).copied().unwrap_or(0) <= 1 && fl.nodes.iter().filter(|n| n.depth >= 1 && n.uses.contains(&vkey(v))).all(|n| n.expr.map_or(false, |e| {
            let e = unsafe { &*e };
            let (mut tot, mut val) = (0, 0);
            crate::ast::walk_expr(e, &mut |x| {
                tot += matches!(&x.kind, ExprKind::Var(y) if vkey(y) == vkey(v)) as usize;
                if let ExprKind::Deref(p) = &x.kind {
                    val += (matches!(&p.kind, ExprKind::Var(y) if vkey(y) == vkey(v)) && x.ty.is_integer()) as usize;
                }
            });
            let mut st = false;
            crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) = &x.kind { st |= matches!(&strip_casts(l).kind, ExprKind::Deref(p) if matches!(&p.kind, ExprKind::Var(y) if vkey(y) == vkey(v))); });
            tot > 0 && tot == val && !st
        })) && fl.nodes.iter().any(|n| n.expr.map_or(false, |e| {
            let mut st = false;
            crate::ast::walk_expr(unsafe { &*e }, &mut |x| if let ExprKind::Assign(_, l, _) = &x.kind { st |= matches!(&strip_casts(l).kind, ExprKind::Deref(p) if matches!(&p.kind, ExprKind::Var(y) if vkey(y) == vkey(v))); });
            st
        }));
        let ga = gf && !glx && (gloop(a.1) || glh(a.1)) && heavy(a.1) && !gptr(a.1, b.1) && !g2x(a.1) && !gstx(a.1) && !glight(a.1);
        let gb = gf && !glx && (gloop(b.1) || glh(b.1)) && heavy(b.1) && !gptr(b.1, a.1) && !g2x(b.1) && !gstx(b.1) && !glight(b.1);
        // (at equal weight: a kept global's address before a switch's value)
        let gs = |v: &VarRef| std::env::var("NOGSWTIE").is_err() && &*v.borrow().name == ".g";
        let lf = std::env::var("NOLONGFIRST").is_err();
        let isl = |v: &VarRef| { let b = v.borrow(); b.ty.size(&Default::default()) == 4 && !b.ty.is_ptr() && !b.ty.is_float() && b.ty.as_base().is_some() };
        let lmin = std::env::var("LONGMIN").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(4);
        let l4a = lf && isl(a.1) && w.get(&vkey(a.1)).copied().unwrap_or(0) >= lmin;
        let l4b = lf && isl(b.1) && w.get(&vkey(b.1)).copied().unwrap_or(0) >= lmin;
        let cta = l4a && &*a.1.borrow().name == ".ct";
        let ctb = l4b && &*b.1.borrow().name == ".ct";
        // (at equal weight, no calls: a stepped pointer stand-in after)
        let sp = |v: &VarRef| std::env::var("NOPSTEPLAST").is_err() && !fl.nodes.iter().any(|n| n.call) && v.borrow().name.starts_with(".cse") && v.borrow().ty.is_ptr() && fl.nodes.iter().filter(|n| n.defs.contains(&vkey(v))).count() >= 2 && fl.nodes.iter().filter(|n| n.uses.contains(&vkey(v))).count() <= 2;
        // (a kept value live across a call before a local that is not; not
        // a stand-in read only in conditional code outside loops, never
        // live past a call)
        let pxm = std::env::var("NOPACROSS").err();
        let px = |v: &VarRef, o: &VarRef| pxm.is_some() && !(std::env::var("NOPXC").is_err() && !topuse(vkey(v)) && !fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&vkey(v))) && !(0..fl.nodes.len()).any(|i| fl.nodes[i].call && fl.live_out[i].contains(&vkey(v)))) && v.borrow().ty.is_ptr() && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && across_call.contains(&vkey(v)) && !o.borrow().name.starts_with('.') && !across_call.contains(&vkey(o));
        let pxa = px(a.1, b.1);
        let pxb = px(b.1, a.1);
        // (a switch's held value before named locals; so too a parameter's
        // stand-in live across a call, weighted only by a switch's reads,
        // against a local at most one heavier)
        // (not, in a leaf function, before a heavier local the switch reads
        // (NOSWFW))
        let swf = |v: &VarRef, o: &VarRef| std::env::var("NOSWFIRST").is_err() && !o.borrow().name.starts_with('.') && (&*v.borrow().name == ".sw" && !(std::env::var("NOSWFW").is_err() && !fl.nodes.iter().any(|n| n.call) && w.get(&vkey(o)).copied().unwrap_or(0) > w.get(&vkey(v)).copied().unwrap_or(0) && switch_reads_of(body, vkey(o)) > 0) || std::env::var("NOSWFP").is_err() && PSTAND.with(|m| m.borrow().contains(&vkey(v))) && across_call.contains(&vkey(v)) && switch_reads_of(body, vkey(v)) as u64 + 1 >= w.get(&vkey(v)).copied().unwrap_or(0) && w.get(&vkey(v)).copied().unwrap_or(0) + 1 >= w.get(&vkey(o)).copied().unwrap_or(0));
        let sfa = swf(a.1, b.1);
        let sfb = swf(b.1, a.1);
        // (a named local set but never read: before any other of weight
        // four or less but a kept global's address)
        let dead0 = |v: &VarRef, o: &VarRef| std::env::var("NODEADFIRST").is_err() && !v.borrow().name.starts_with('.') && &*o.borrow().name != ".g" && w.get(&vkey(o)).copied().unwrap_or(0) <= 4 && (std::env::var("NODEADLE").is_ok() || !(!o.borrow().name.starts_with('.') && across_call.contains(&vkey(o)) && !across_call.contains(&vkey(v)) && {
            let at = |k: VKey| fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k));
            let end = |k: VKey| fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k));
            matches!((at(vkey(o)), end(vkey(o)), at(vkey(v))), (Some(a), Some(e), Some(f)) if a < f && e > f)
        })) && !fl.nodes.iter().any(|n| n.uses.contains(&vkey(v))) && fl.nodes.iter().any(|n| n.defs.contains(&vkey(v)));
        // (in a leaf function with no long, named locals outside loops tied
        // on weight, one of them such an operand: the one last referenced
        // later first, then in declaration order)
        let lq = |v: &VarRef| std::env::var("NOLEAFLAST").is_err() && !v.borrow().name.starts_with('.') && !live.iter().any(|x| x.borrow().ty.size(&Default::default()) > 2) && !fl.nodes.iter().any(|n| n.call) && !fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&vkey(v)) || n.defs.contains(&vkey(v))));
        if lq(a.1) && lq(b.1) && w.get(&vkey(a.1)) == w.get(&vkey(b.1)) && (rop.contains(&vkey(a.1)) || rop.contains(&vkey(b.1))) {
            let last = |k: VKey| fl.nodes.iter().rposition(|n| n.uses.contains(&k) || n.defs.contains(&k)).unwrap_or(0);
            let first = |k: VKey| fl.nodes.iter().position(|n| n.uses.contains(&k) || n.defs.contains(&k)).unwrap_or(0);
            let o = last(vkey(b.1)).cmp(&last(vkey(a.1)));
            // (then the one first referenced later first (NOLLFIRST))
            let o = if std::env::var("NOLLFIRST").is_err() { o.then(first(vkey(b.1)).cmp(&first(vkey(a.1)))) } else { o };
            let o = o.then(a.0.cmp(&b.0));
            if o != std::cmp::Ordering::Equal { return o; }
        }
        // (in a function with calls, its only kept global address and only
        // named local, a byte: the address first, but for a local read twice)
        if std::env::var("NOGU2").is_err() {
            let uses = |v: &VarRef| fl.nodes.iter().filter(|n| n.uses.contains(&vkey(v))).count();
            let g1 = live.iter().filter(|x| &*x.borrow().name == ".g").count() == 1 && live.iter().filter(|x| !x.borrow().name.starts_with('.')).count() == 1 && fl.nodes.iter().any(|n| n.call);
            let pr = |g: &VarRef, l: &VarRef| g1 && &*g.borrow().name == ".g" && !l.borrow().name.starts_with('.') && uses(l) != 2 && l.borrow().ty.size(&Default::default()) == 1;
            if pr(a.1, b.1) { return std::cmp::Ordering::Less; }
            if pr(b.1, a.1) { return std::cmp::Ordering::Greater; }
        }
        // (a row-and-index sum kept for a chain of tests: before a
        // parameter's stand-in weighing less for each node it is live out of)
        if CSR_FIRST.with(|c| c.get()) {
            let c = |v: &VarRef| &*v.borrow().name == ".csr" && fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&vkey(v)));
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.');
            if c(a.1) && nl(b.1) { return std::cmp::Ordering::Less; }
            if c(b.1) && nl(a.1) { return std::cmp::Ordering::Greater; }
        }
        if std::env::var("NOCSRPS").is_err() {
            let lc = |v: &VarRef| fl.live_out.iter().filter(|o| o.contains(&vkey(v))).count().max(1) as u64;
            let wt = |v: &VarRef| w.get(&vkey(v)).copied().unwrap_or(0);
            let pr = |c: &VarRef, p: &VarRef| &*c.borrow().name == ".csr" && PSTAND.with(|m| m.borrow().contains(&vkey(p))) && wt(c) * lc(p) > wt(p) * lc(c);
            if pr(a.1, b.1) { return std::cmp::Ordering::Less; }
            if pr(b.1, a.1) { return std::cmp::Ordering::Greater; }
        }
        // (an index named local, outside loops and not across a call: before
        // a parameter's stand-in across one)
        if std::env::var("NOPSLAST").is_err() {
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.') && !across_call.contains(&vkey(v)) && indexing.contains(&vkey(v)) && !fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&vkey(v)) || n.defs.contains(&vkey(v))));
            let ps = |v: &VarRef| PSTAND.with(|m| m.borrow().contains(&vkey(v))) && across_call.contains(&vkey(v));
            if nl(a.1) && ps(b.1) { return std::cmp::Ordering::Less; }
            if nl(b.1) && ps(a.1) { return std::cmp::Ordering::Greater; }
        }
        efb.cmp(&efa).then(dead0(b.1, a.1).cmp(&dead0(a.1, b.1))).then(sfb.cmp(&sfa)).then(la.cmp(&lb)).then(l4b.cmp(&l4a)).then(ctb.cmp(&cta)).then(gb.cmp(&ga)).then(pxb.cmp(&pxa)).then(cb.cmp(&ca)).then_with(|| sp(a.1).cmp(&sp(b.1))).then(wb.cmp(&wa)).then_with(|| {
            // (at equal weight: a named local before such a stand-in)
            // (and before a .lv temporary)
            let pst = |v: &VarRef| psacr(v) || std::env::var("NOLVTIE").is_err() && &*v.borrow().name == ".lv";
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.');
            if pst(a.1) && nl(b.1) { std::cmp::Ordering::Greater } else if pst(b.1) && nl(a.1) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }
        }).then_with(|| {
            // (at equal weight: a named local before a sunk value's
            // temporary (NOCTTIE))
            let ct = |v: &VarRef| std::env::var("NOCTTIE").is_err() && &*v.borrow().name == ".ct";
            let nl = |v: &VarRef| !v.borrow().name.starts_with('.');
            if ct(a.1) && nl(b.1) { std::cmp::Ordering::Greater } else if ct(b.1) && nl(a.1) { std::cmp::Ordering::Less } else if ct(a.1) && ct(b.1) {
                let first = |k: VKey| fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)).unwrap_or(0);
                first(vkey(a.1)).cmp(&first(vkey(b.1)))
            } else { std::cmp::Ordering::Equal }
        // (named locals of one declaration tied: in its order, but at -O 1
        // with a local array's address kept, the later first)
        }).then_with(|| if b.1.borrow().name.starts_with(".sw") && gs(a.1) { std::cmp::Ordering::Less } else if a.1.borrow().name.starts_with(".sw") && gs(b.1) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }).then_with(|| if std::env::var("NOTIEDECL").is_err() && (!tiedj || joinv(vkey(a.1)) != joinv(vkey(b.1))) && !a.1.borrow().name.starts_with('.') && !b.1.borrow().name.starts_with('.') && a.1.borrow().line == b.1.borrow().line && a.1.borrow().line != 0 { if std::env::var("NOTIEREVF").is_err() && !faddr.is_empty() && (OPT_LEVEL.with(|l| l.get()) <= 1 || std::env::var("NOREVFALL").is_err()) { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) } } else { std::cmp::Ordering::Equal }).then_with(|| {
            // (named locals still tied: a byte before a word)
            if std::env::var("NOSZTIE").is_err() && !a.1.borrow().name.starts_with('.') && !b.1.borrow().name.starts_with('.') {
                let sz = |v: &VarRef| v.borrow().ty.size(&Default::default()); let o = sz(a.1).cmp(&sz(b.1));
                if o != std::cmp::Ordering::Equal { return o; }
            }
            // (named locals still tied: one across a call first)
            if std::env::var("NOACRTIE").is_err() && !a.1.borrow().name.starts_with('.') && !b.1.borrow().name.starts_with('.') {
                let n: usize = std::env::var("ACRN").ok().and_then(|t| t.parse().ok()).unwrap_or(3);
                let calls = |k: VKey| {
                    let f = fl.nodes.iter().position(|x| x.defs.contains(&k) || x.uses.contains(&k));
                    let l = fl.nodes.iter().rposition(|x| x.defs.contains(&k) || x.uses.contains(&k));
                    match (f, l) { (Some(f), Some(l)) => fl.nodes[f..=l].iter().filter(|x| x.call).count(), _ => 0 }
                };
                let ac = |v: &VarRef| across_call.contains(&vkey(v)) && calls(vkey(v)) >= n;
                let o = ac(b.1).cmp(&ac(a.1));
                if o != std::cmp::Ordering::Equal { return o; }
            }
            // (named locals still tied: the one first referenced later
            // first, as probed)
            if std::env::var("NOTIEFIRST").is_ok() || a.1.borrow().name.starts_with('.') || b.1.borrow().name.starts_with('.') {
                return std::cmp::Ordering::Equal;
            }
            let first = |k: VKey| fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)).unwrap_or(0);
            first(vkey(b.1)).cmp(&first(vkey(a.1)))
        }).then(b.0.cmp(&a.0))
    });
    // (a conditional's read-modify-write temporaries: after the rest; its
    // value, then the pointer, then the old value)
    if std::env::var("NOCRMW").is_err() {
        let rk = |v: &VarRef| match &*v.borrow().name { ".rc" => 1, ".ra" => 2, ".rb" => 3, _ => 0 };
        order.sort_by_key(|x| rk(x.1));
    }
    // (in a leaf function, a switch's temporary first, in RW4, and the
    // locals then RW5 and RW1; the code's own temporary for a computed
    // switch value likewise, two named locals or more set before it)
    let leafsw = std::env::var("NOLEAFSW").is_err() && !fl.nodes.iter().any(|n| n.call) && order.iter().any(|(_, v)| &*v.borrow().name == ".tsw");
    // (a call's value stored through a pointer read from memory, the
    // address held over the call: named locals kept to RW0..RW2)
    let heldcall = std::env::var("NOHCALL6").is_err() && {
        let mut hit = false;
        each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, r) = &x.kind {
                if crate::codegen::has_call(r) && !crate::codegen::has_call(l) {
                    let mut far = false;
                    crate::ast::walk_expr(l, &mut |y| if let ExprKind::Deref(p) = &y.kind {
                        far |= !matches!(&strip_casts(p).kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && matches!(b.storage, Storage::Auto | Storage::Register) && !b.addr_taken });
                    });
                    hit |= far && matches!(&strip_casts(l).kind, ExprKind::Member(..) | ExprKind::Deref(..));
                }
            }
        }));
        hit
    };
    let leafswt = std::env::var("NOLEAFSWT").is_err() && !leafsw && !fl.nodes.iter().any(|n| n.call) && temp_switch(body) && {
        // (two named locals or more set before the switch, at the body's top)
        let mut set: Vec<VKey> = vec![];
        let top = std::env::var("NOLSWTOP").is_ok() || matches!(body, Stmt::Block(v, ..) if v.iter().any(|s| matches!(s, Stmt::Switch(..)) && temp_switch(s)));
        if let Stmt::Block(v, ..) = body {
            for st in v {
                if matches!(st, Stmt::Switch(..)) { break; }
                each_stmt_expr(st, &mut |e| if let ExprKind::Assign(None, l, _) = &e.kind { if let ExprKind::Var(x) = &strip_casts(l).kind { if !x.borrow().name.starts_with('.') && live.iter().any(|y| vkey(y) == vkey(x)) && !set.contains(&vkey(x)) { set.push(vkey(x)); } } });
            }
        }
        top && set.len() >= 2
    };
    if leafsw {
        if let Some(i) = order.iter().position(|(_, v)| &*v.borrow().name == ".tsw") {
            let it = order.remove(i);
            order.insert(0, it);
        }
    }
    // (a switch's temporary before the named local it copies; not, in a
    // leaf function, before a heavier one the switch reads: NOSWFW)
    if std::env::var("NOSWTFIRST").is_err() {
        let mut i = 0;
        while i < order.len() {
            let t = order[i].1;
            if t.borrow().name.starts_with(".sw") {
                let tk = vkey(t);
                let at = order[..i].iter().position(|(_, x)| !x.borrow().name.starts_with('.') && swt.iter().any(|(k, e, _)| *k == tk && mentions(unsafe { &**e }, vkey(x))));
                if let Some(j) = at.filter(|&j| j > 0 || std::env::var("NOSWTF0").is_ok() || across_call.contains(&vkey(order[j].1))).filter(|&j| !(std::env::var("NOSWFW").is_err() && t.borrow().name.as_ref() == ".sw" && !fl.nodes.iter().any(|n| n.call) && w.get(&vkey(order[j].1)).copied().unwrap_or(0) > w.get(&tk).copied().unwrap_or(0) && switch_reads_of(body, vkey(order[j].1)) > 0)) {
                    let it = order.remove(i);
                    order.insert(j, it);
                }
            }
            i += 1;
        }
    }
    // (a switch's temporary after the local it copies, that local not
    // across a call and of twice its weight or more)
    if std::env::var("NOSWAFT").is_err() {
        let mut i = 0;
        while i < order.len() {
            let t = order[i].1;
            if t.borrow().name.starts_with(".sw") {
                let tk = vkey(t);
                let at = order[i + 1..].iter().position(|(_, x)| !x.borrow().name.starts_with('.') && !across_call.contains(&vkey(x)) && 2 * w.get(&tk).copied().unwrap_or(0) <= w.get(&vkey(x)).copied().unwrap_or(0) && swt.iter().any(|(k, e, _)| *k == tk && mentions(unsafe { &**e }, vkey(x))));
                if let Some(j) = at {
                    let it = order.remove(i);
                    order.insert(i + j + 1, it);
                    continue;
                }
            }
            i += 1;
        }
    }
    // (at equal weight: a local a switch tests before a parameter's stand-in)
    if std::env::var("NOSWTIE").is_err() {
        let swl = |v: &VarRef| !v.borrow().name.starts_with('.') && switch_reads_of(body, vkey(v)) > 0;
        for i in 1..order.len() {
            let (a, b) = (order[i - 1].1, order[i].1);
            if swl(b) && &*a.borrow().name == ".cse" && w.get(&vkey(a)) == w.get(&vkey(b)) {
                order.swap(i - 1, i);
            }
        }
    }
    // (a row's long member address kept apart, then the row: by weight,
    // ahead of lighter locals)
    for (t2, row) in CSB_LOFFP.with(|m| m.borrow().clone()) {
        let (Some(a), Some(b)) = (order.iter().position(|(_, x)| vkey(x) == t2), order.iter().position(|(_, x)| vkey(x) == row)) else { continue };
        let wt = w.get(&t2).copied().unwrap_or(0).max(w.get(&row).copied().unwrap_or(0));
        let ta = order[a];
        let tb = order[b];
        order.retain(|(_, x)| vkey(x) != t2 && vkey(x) != row);
        let at = order.iter().position(|(_, x)| w.get(&vkey(x)).copied().unwrap_or(0) < wt).unwrap_or(order.len());
        order.insert(at, tb);
        order.insert(at, ta);
    }
    // (a row's member temporaries (CSEFLD): first, the last made first)
    if std::env::var("NOFLDREGS").is_err() {
        for t in FLD_T.with(|m| m.borrow().clone()) {
            if let Some(i) = order.iter().position(|(_, x)| vkey(x) == t) {
                let it = order.remove(i);
                order.insert(0, it);
            }
        }
        // (the scaled indexes in the order made)
        let fs = FLD_S.with(|m| m.borrow().clone());
        let pos: Vec<usize> = (0..order.len()).filter(|&i| fs.contains(&vkey(order[i].1))).collect();
        let mut its: Vec<(usize, &VarRef)> = pos.iter().map(|&i| order[i]).collect();
        its.sort_by_key(|x| fs.iter().position(|y| *y == vkey(x.1)));
        for (p, it) in pos.into_iter().zip(its) {
            order[p] = it;
        }
    }
    // (a hoisted value copied for a loop inside, made from a named local
    // at its last read: ahead of the copy when the two outweigh it (NOLHSRCW))
    if std::env::var("NOLHSRCW").is_err() {
        for (c, src) in LH_NEST.with(|m| m.borrow().clone()) {
            let Some(ps) = order.iter().position(|(_, x)| vkey(x) == src) else { continue };
            if !order.iter().any(|(_, x)| vkey(x) == c) { continue; }
            let Some(d) = fl.nodes.iter().position(|n| n.defs.contains(&src)) else { continue };
            let us: Vec<VKey> = fl.nodes[d].uses.iter().copied().filter(|u| *u != src && !fl.live_out[d].contains(u) && live.iter().any(|x| vkey(x) == *u && !x.borrow().name.starts_with('.'))).collect();
            if us.len() != 1 { continue; }
            let wt = |k: VKey| w.get(&k).copied().unwrap_or(0);
            let eff = wt(src) + wt(us[0]);
            let pc = order.iter().position(|(_, x)| vkey(x) == c).unwrap();
            if pc < ps && eff > wt(c) {
                let it = order.remove(ps);
                order.insert(pc, it);
            }
        }
    }
    // (-O 1: an earlier loop's kept product read after it, copied for a
    // later loop: ahead of the copy (NOLHAFTSRC))
    if std::env::var("NOLHAFTSRC").is_err() && OPT_LEVEL.with(|l| l.get()) < 3 {
        for (c, src) in LH_AFTCP.with(|m| m.borrow().clone()) {
            let Some(ps) = order.iter().position(|(_, x)| vkey(x) == src) else { continue };
            let Some(pc) = order.iter().position(|(_, x)| vkey(x) == c) else { continue };
            if pc < ps {
                let it = order.remove(ps);
                order.insert(pc, it);
            }
        }
    }
    // (a parameter's stand-in after the hoisted values a block's kept sum
    // it meets is made from; not then kept low (NOLHPS))
    let mut psmoved: std::collections::HashSet<VKey> = Default::default();
    if std::env::var("NOLHPS").is_err() {
        // (the hoisted values a block's kept sum is made from)
        let mut lhcsr: std::collections::HashSet<VKey> = Default::default();
        each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |z| if let ExprKind::Assign(None, l, r) = &z.kind {
            if !matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".csr") { return; }
            crate::ast::walk_expr(r, &mut |y| if let ExprKind::Var(h) = &y.kind { if &*h.borrow().name == ".lh" { lhcsr.insert(vkey(h)); } });
        }));
        let mut i = 0;
        while i < order.len() {
            let v = order[i].1;
            let k = vkey(v);
            if !psmoved.contains(&k) && PSTAND.with(|m| m.borrow().contains(&k)) && !indexing.contains(&k) && !v.borrow().ty.is_ptr() {
                if let Some(last) = (i + 1..order.len()).filter(|&j| { let x = order[j].1; lhcsr.contains(&vkey(x)) && inter.contains(&(k, vkey(x))) }).last() {
                    let it = order.remove(i);
                    order.insert(last, it);
                    psmoved.insert(k);
                    continue;
                }
            }
            i += 1;
        }
    }
    // (hoisted values' sources (NOLHPREV): in the order the loop's start copies them)
    {
        let pos: Vec<usize> = (0..order.len()).filter(|&i| &*order[i].1.borrow().name == ".lp").collect();
        let mut its: Vec<_> = pos.iter().map(|&i| order[i]).collect();
        its.sort_by_key(|x| std::cmp::Reverse(x.1.borrow().id));
        for (p, it) in pos.into_iter().zip(its) { order[p] = it; }
    }
    // (a kept row's copy and offset row: right after the row (NOCSBOFFROW))
    for (src, d) in CSB_ORD.with(|m| m.borrow().clone()) {
        let Some(ps) = order.iter().position(|(_, x)| vkey(x) == src) else { continue };
        let Some(pd) = order.iter().position(|(_, x)| vkey(x) == d) else { continue };
        let it = order.remove(pd);
        let ps = if pd < ps { ps - 1 } else { ps };
        order.insert(ps + 1, it);
    }
    // (a common value set inside a hoisted value's own set)
    let mut lhsub: std::collections::HashSet<VKey> = Default::default();
    each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
        if matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".lh") {
            crate::ast::walk_expr(r, &mut |y| if let ExprKind::Assign(None, l2, _) = &y.kind { if let ExprKind::Var(c) = &l2.kind { if &*c.borrow().name == ".cse" { lhsub.insert(vkey(c)); } } });
        }
    }));
    if std::env::var("NOLHSUBF").is_ok() { lhsub.clear(); }
    let mut lhadd: std::collections::HashSet<VKey> = Default::default();
    let mut lhprod: std::collections::HashSet<VKey> = Default::default();
    each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind {
        if let ExprKind::Var(h) = &l.kind {
            if &*h.borrow().name == ".lh" {
                let mut pr = false;
                crate::ast::walk_expr(r, &mut |y| pr |= matches!(&y.kind, ExprKind::Bin(BinOp::Mul | BinOp::Shl, _, k) if const_val(k).is_some()));
                if pr { lhprod.insert(vkey(h)); }
            }
        }
    }));
    each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |z| if let ExprKind::Assign(None, l, r) = &z.kind {
        if !matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".csr") { return; }
        crate::ast::walk_expr(r, &mut |x| if let ExprKind::Bin(BinOp::Add, a, b) = &x.kind {
            for (p, q) in [(a, b), (b, a)] {
                if let (ExprKind::Var(h), ExprKind::Var(c)) = (&strip_casts(p).kind, &strip_casts(q).kind) { if lhprod.contains(&vkey(h)) { lhadd.insert(vkey(c)); } }
            }
        });
    }));
    LHSUB.with(|m| *m.borrow_mut() = lhsub.clone());
    let mut sw0: std::collections::HashSet<VKey> = Default::default();
    if std::env::var("NOSWV").is_err() && swt.is_empty() {
        switch_rw0_vars(body, &mut sw0);
    }
    let mut out: std::collections::HashMap<VKey, u8> = Default::default();
    let mut longs: std::collections::HashSet<VKey> = Default::default();
    let mut has_long = std::env::var("NOLONGRV").is_err() && live.iter().any(|v| v.borrow().ty.size(&Default::default()) == 4 && !v.borrow().ty.is_ptr() && !v.borrow().ty.is_float() && v.borrow().ty.as_base().is_some());
    let mut has_far = false;
    if std::env::var("NOFARNO45").is_err() && !has_long && !RESV01.with(|c| c.get()) {
        each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| has_long |= x.ty.is_ptr() && x.ty.size(&Default::default()) == 4));
        has_far = has_long && std::env::var("FAR012").is_ok();
    }
    if std::env::var("DBGLIVE").is_ok() {
        eprintln!("ORDER {:?}", order.iter().map(|(_, v)| v.borrow().name.to_string()).collect::<Vec<_>>());
    }
    ALLOC_ORDER.with(|m| *m.borrow_mut() = order.iter().map(|(_, v)| vkey(v)).collect());
    // (a far array of three dimensions indexed through two helper products:
    // RL3 kept for the first, so no local in RW6/RW7)
    let far3 = std::env::var("NOFAR3SP").is_err() && crate::codegen::has_far_sum3(body);
    let lcf4 = std::env::var("NOLCF4").is_err() && std::env::var("NOLCRL3").is_err() && OPT_LEVEL.with(|l| l.get()) >= 4;
    let fes: Vec<VarRef> = order.iter().filter(|(_, v)| &*v.borrow().name == ".fe").map(|(_, v)| (*v).clone()).collect();
    for (_, v) in order {
        let k = vkey(v);
        // (a far element's kept address: after the others)
        if &*v.borrow().name == ".fe" {
            continue;
        }
        let is_long = std::env::var("NOLONGRV").is_err() && v.borrow().ty.size(&Default::default()) == 4 && !v.borrow().ty.is_ptr() && !v.borrow().ty.is_float() && v.borrow().ty.as_base().is_some();
        if !is_long && v.borrow().ty.as_base().map_or(!v.borrow().ty.is_ptr(), |b| b.size() > 2) {
            continue;
        }
        // (a kept widened local (lrow_base): the frame)
        // (with a named long among the locals; else as other kept rows (NOLROWBFN))
        if is_long && LROW_BF.with(|m| m.borrow().contains(&k)) && (std::env::var("NOLROWBFN").is_ok() || live.iter().any(|x| !x.borrow().name.starts_with('.') && x.borrow().ty.size(&Default::default()) == 4 && !x.borrow().ty.is_ptr() && !x.borrow().ty.is_float() && x.borrow().ty.as_base().is_some())) {
            continue;
        }
        // (else: RL0, or RL3 live out of a call (NOLROWBFR))
        if is_long && LROW_BF.with(|m| m.borrow().contains(&k)) && std::env::var("NOLROWBFR").is_err() {
            let call = fl.nodes.iter().enumerate().any(|(i, n)| n.call && fl.live_out[i].contains(&k));
            let r = if call { 6u8 } else { 0 };
            let busy = out.iter().any(|(o, q)| (*q == r || *q == r + 1 || longs.contains(o) && *q + 1 == r) && inter.contains(&(k, *o)));
            if !busy {
                out.insert(k, r);
                longs.insert(k);
            }
            continue;
        }
        // (a row's column sum (lrow_xgrp): RL0; its copies: the frame)
        if is_long && LROW_XF.with(|m| m.borrow().contains(&k)) {
            continue;
        }
        if is_long && LROW_X.with(|m| m.borrow().contains(&k)) && !out.iter().any(|(o, r)| (*r <= 1 || longs.contains(o) && *r == 0) && inter.contains(&(k, *o))) {
            out.insert(k, 0);
            longs.insert(k);
            continue;
        }
        // (live out of no call: an argument's use alone is not across)
        let strict = std::env::var("NOLROW1S").is_err() && !fl.nodes.iter().enumerate().any(|(i, n)| n.call && fl.live_out[i].contains(&k));
        if is_long && LROW_T.with(|m| m.borrow().contains(&k)) && !LROW_A.with(|m| m.borrow().contains(&k)) && (!LROW_H.with(|c| c.get()) || LROW_S.with(|m| m.borrow().contains(&k))) && (!across_call.contains(&k) || strict) && std::env::var("NOLROWRL2").is_err() {
            let l3 = std::env::var("NOLCRL3").is_err() && live.iter().any(|x| &*x.borrow().name == ".csb" && inter.contains(&(k, vkey(x))));
            // (-K SIZE / -O 4: the frame, its first read from RL2 where it
            // was made (NOLCF4))
            if l3 && lcf4 && LCH4.with(|m| m.borrow().contains(&k)) {
                LCF4.with(|m| m.borrow_mut().insert(k));
                continue;
            }
            if std::env::var("DBGLRA").is_ok() { eprintln!("LRA {} l3={}", v.borrow().name, l3); }
            // (set on a loop's cycle: the frame (NOLROWCYC))
            if !l3 && std::env::var("NOLROWCYC").is_err() && fl.nodes.iter().enumerate().any(|(i, n)| n.defs.contains(&k) && {
                let mut seen = vec![false; fl.nodes.len()];
                let mut st: Vec<usize> = n.succ.clone();
                let mut hit = false;
                while let Some(j) = st.pop() {
                    if j == i { hit = true; break; }
                    if j < seen.len() && !seen[j] { seen[j] = true; st.extend(fl.nodes[j].succ.iter().copied()); }
                }
                hit
            }) {
                continue;
            }
            // (nothing else live beside it, no call: RL0 (NOLROWRL0))
            let r0 = !l3 && std::env::var("NOLROWRL0").is_err() && !fl.nodes.iter().enumerate().any(|(i, n)| n.call && (std::env::var("NOLROWRL0C").is_ok() || fl.live_out[i].contains(&k))) && !live.iter().any(|x| vkey(x) != k && inter.contains(&(k, vkey(x))) && (&*x.borrow().name != ".lc" || LROW_S.with(|m| m.borrow().contains(&k)))) && !out.iter().any(|(o, r)| *r <= 1 && inter.contains(&(k, *o)));
            if std::env::var("DBGLRA").is_ok() { eprintln!("LRA0 {} r0={}", v.borrow().name, r0); }
            out.insert(k, if l3 { 6 } else if r0 { 0 } else { 4 });
            longs.insert(k);
            continue;
        }
        // (a far row's kept offset live out of two calls or more: the frame; NOLROWFR)
        if is_long && std::env::var("NOLROWFR").is_err() && LROW_T.with(|m| m.borrow().contains(&k)) && across_call.contains(&k) && fl.nodes.iter().enumerate().filter(|(i, n)| n.call && fl.live_out[*i].contains(&k)).count() >= 2 {
            continue;
        }
        // (an if's kept far row offset: the frame)
        if is_long && &*v.borrow().name == ".ilr" {
            continue;
        }
        // (a bit-field's kept row (cse_bfrow): the frame with a named long
        // among the locals, else RL0, else RL2 (NOBFROWL0))
        if is_long && std::env::var("NOBFROWL0").is_err() && BFROW_T.with(|m| m.borrow().contains(&k)) {
            let named_long = live.iter().any(|x| !x.borrow().name.starts_with('.') && x.borrow().ty.size(&Default::default()) == 4 && !x.borrow().ty.is_ptr() && !x.borrow().ty.is_float() && x.borrow().ty.as_base().is_some());
            if !named_long {
                for p in [0u8, 4] {
                    let clash = out.iter().any(|(o, rr)| (*rr == p || *rr == p + 1 || longs.contains(o) && *rr + 1 == p) && inter.contains(&(k, *o)));
                    if !clash && !(p == 0 && (sw0.contains(&k) || RESV01.with(|c| c.get()))) {
                        out.insert(k, p);
                        longs.insert(k);
                        break;
                    }
                }
            }
            continue;
        }
        if is_long {
            // (a long: the pair RW0, RW1)
            let clash = out.iter().any(|(o, rr)| (*rr <= 1 || longs.contains(o) && *rr == 0) && inter.contains(&(k, *o)));
            // (a named long whose shifts, the uses needing it in a
            // register, are all outside the deepest loop a named word
            // local is used in, it used in a loop: the frame (NOLONGRANK))
            let clash = clash || std::env::var("NOLONGRANK").is_err() && !v.borrow().name.starts_with('.') && {
                let wd = live.iter().filter(|x| { let b = x.borrow(); !b.name.starts_with('.') && vkey(x) != k && b.ty.size(&Default::default()) <= 2 && !b.ty.is_array() })
                    .flat_map(|x| { let xk = vkey(x); fl.nodes.iter().filter(move |n| n.uses.contains(&xk) || n.defs.contains(&xk)).map(|n| n.depth as i64) }).max();
                let sd = fl.nodes.iter().filter(|n| n.expr.map_or(false, |e| { let e: &Expr = unsafe { &*e }; let mut h = false; crate::ast::walk_expr(e, &mut |y| h |= match &y.kind {
                    ExprKind::Assign(Some(BinOp::Shl | BinOp::Shr), l, _) => matches!(&strip_casts(l).kind, ExprKind::Var(w) if vkey(w) == k),
                    ExprKind::Bin(BinOp::Shl | BinOp::Shr, l, _) => matches!(&strip_casts(l).kind, ExprKind::Var(w) if vkey(w) == k),
                    _ => false }); h })).map(|n| n.depth as i64).max().unwrap_or(-1);
                matches!(wd, Some(d) if d >= 1 && sd < d) && fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&k) || n.defs.contains(&k)))
            };
            if !clash && !sw0.contains(&k) && !RESV01.with(|c| c.get()) && &*v.borrow().name != ".ul" && &*v.borrow().name != ".lf" {
                out.insert(k, 0);
                longs.insert(k);
            }
            if std::env::var("DBGA").is_ok() {
                eprintln!("LONG {} w={} reg={:?}", v.borrow().name, w.get(&k).copied().unwrap_or(0), out.get(&k));
            }
            continue;
        }
        // (a common value not kept over a call: a scratch register)
        let synth = v.borrow().name.starts_with('.');
        let _ = synth;
        // (in a leaf function with no pointer about, a named local outside
        // loops, against an index it meets: not kept low on that account;
        // that index, outweighed by such a local, RW1 first)
        // (a leaf function's only local, an index: RW4 first)
        let solo = std::env::var("NOLEAF1V").is_err() && live.len() == 1 && indexing.contains(&k) && !fl.nodes.iter().any(|n| n.call) && !deref0.contains(&k) && !v.borrow().name.starts_with('.');
        let leaf_only = !solo && (std::env::var("NOLEAF").is_err() && fl.nodes.iter().any(|n| n.call)
            || std::env::var("NOLOWALL").is_err() && !(std::env::var("NOLEAFIDX").is_err() && !fl.nodes.iter().any(|n| n.call) && !indexing.contains(&k) && !deref0.contains(&k) && !v.borrow().name.starts_with('.') && (!fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&k) || n.defs.contains(&k))) && !live.iter().any(|x| deref0.contains(&vkey(x)) || x.borrow().ty.is_ptr()) && live.iter().any(|x| vkey(x) != k && indexing.contains(&vkey(x)) && inter.contains(&(k, vkey(x)))))) && live.iter().any(|x| indexing.contains(&vkey(x)) && (std::env::var("NOCSBLOW").is_ok() || &*x.borrow().name != ".csb")));
        // (in a leaf function: RW4, RW5, then RW2 before RW1 and RW0; a
        // loop's local not kept low when no pointer is about)
        // (a switch's temporary low as elsewhere when the switch is in a
        // loop, in a leaf function too (NOSWLOOP))
        // (a kept product set in a test, the test's own call the only one
        // it is kept over: RW0..RW2 first (NOCSBDEF))
        let csb_tc = std::env::var("NOCSBDEF").is_err() && &*v.borrow().name == ".csb" && across_call.contains(&k) && { let f = fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)); let l = fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k)); matches!((f, l), (Some(f), Some(l)) if fl.nodes[f].call && fl.nodes[f].defs.contains(&k) && !fl.nodes[f].uses.contains(&k) && !(f + 1..l).any(|i| fl.nodes[i].call)) };
        let regs: &[u8] = if lhsub.contains(&k) { &[0, 1, 2] } else if csb_tc { &[0, 1, 2, 7, 6] } else if matches!(&*v.borrow().name, ".csf" | ".cx") { &[] } else if &*v.borrow().name == ".xl" { &[4, 5, 6, 7] } else if &*v.borrow().name == ".lp" { &[0] } else if matches!(&*v.borrow().name, ".g" | ".p") { gregs } else if CSB_LOFF.with(|m| m.borrow().contains(&k)) { &[0, 1, 2] } else if &*v.borrow().name == ".csb" && std::env::var("NOCSB67").is_err() && across_call.contains(&k) && !CSB_ELSE.with(|m| m.borrow().contains(&k)) && { let f = fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)); let l = fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k)); matches!((f, l), (Some(f), Some(l)) if (f..l).any(|i| fl.nodes[i].call)) } { &[7, 6] } else if &*v.borrow().name == ".csb" && std::env::var("NOCSB02").is_err() { if std::env::var("NOCSBHI").is_err() { if std::env::var("NOCSBNO2").is_err() { if std::env::var("NOCSBLEAF1").is_err() && !fl.nodes.iter().any(|n| n.call) && live.len() + if std::env::var("NOCSBLGM").is_err() { GMISS_N.with(|c| c.get()) } else { 0 } <= 2 { &[1, 0, 4, 5] } else { &[0, 1, 4, 5] } } else { &[0, 1, 2, 4, 5] } } else { &[0, 1, 2] } } else if deref0.contains(&k) || std::env::var("NOLHLOW").is_err() && &*v.borrow().name == ".lh" && !across_call.contains(&k) { if std::env::var("NOLHLOW67").is_err() && !(std::env::var("NOLHLEAF012").is_err() && !fl.nodes.iter().any(|n| n.call)) && (indexing.contains(&k) || std::env::var("NOLH67B").is_err() && !live.iter().any(|x| vkey(x) != k && &*x.borrow().name == ".lh" && inter.contains(&(k, vkey(x))) && !LH_NEST.with(|m| m.borrow().iter().any(|p| *p == (vkey(x), k) || *p == (k, vkey(x)))))) { &[0, 1, 2, 6, 7] } else { &[0, 1, 2] } } else if across_call.contains(&k) || v.borrow().name.starts_with(".sw") && !(std::env::var("NOSWLEAF").is_err() && !fl.nodes.iter().any(|n| n.call) && !(std::env::var("NOSWLOOP").is_err() && &*v.borrow().name == ".sw" && swt.iter().any(|(t, e, _)| *t == k && sw_node(*e).map_or(false, |i| fl.nodes[i].depth >= 1)))) || indexing.contains(&k) || leaf_only || std::env::var("NOLOOPLOW").is_err() && !(std::env::var("NOLOOPLEAF").is_err() && !fl.nodes.iter().any(|n| n.call) && !live.iter().any(|x| deref0.contains(&vkey(x)) || x.borrow().ty.is_ptr())) && fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&k) || n.defs.contains(&k))) || std::env::var("NOLONGNO45").is_err() && has_long { if R0145.with(|c| c.get()) && !across_call.contains(&k) && !indexing.contains(&k) && !has_long && fl.nodes.iter().any(|n| n.call) && !v.borrow().name.starts_with('.') && switch_reads_of(body, k) == 0 && (std::env::var("NOR0145DEF").is_ok() || fl.nodes.iter().filter(|n| n.defs.contains(&k)).count() == 1) && !fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&k) || n.defs.contains(&k))) { &[0, 1, 4, 5, 2, 6, 7] } else if std::env::var("NOLEAFIDX1").is_err() && !fl.nodes.iter().any(|n| n.call) && !fl.nodes.iter().any(|n| n.depth >= 1 && (n.uses.contains(&k) || n.defs.contains(&k))) && indexing.contains(&k) && !across_call.contains(&k) && !live.iter().any(|x| deref0.contains(&vkey(x)) || x.borrow().ty.is_ptr()) && live.iter().any(|x| vkey(x) != k && !indexing.contains(&vkey(x)) && !x.borrow().name.starts_with('.') && inter.contains(&(k, vkey(x))) && w.get(&vkey(x)).copied().unwrap_or(0) > w.get(&k).copied().unwrap_or(0)) { &[1, 0, 2, 6, 7] } else { &[0, 1, 2, 6, 7] } } else if leafsw { &[4, 5, 1, 2, 0, 6, 7] } else if leafswt { &[5, 1, 2, 0, 6, 7] } else if rop.contains(&k) { &[4, 5, 1, 2, 0, 6, 7] } else if std::env::var("NOLEAF3").is_err() { &[4, 5, 2, 1, 0, 6, 7] } else { &[4, 5, 0, 1, 2, 6, 7] };
        let swrv = std::env::var("NOSWRV0").is_err() && gregs.len() == 2 && v.borrow().name.starts_with(".cse") && switch_reads_of(body, k) > 0 && across_call.contains(&k) && live.iter().any(|x| &*x.borrow().name == ".g");
        let pstl = std::env::var("NOPSTLEAF").is_err() && !fl.nodes.iter().any(|n| n.call) && live.len() == 2 && live.iter().any(|x| PSTAND.with(|m| m.borrow().contains(&vkey(x))) && x.borrow().ty.is_ptr() && !across_call.contains(&vkey(x))) && fl.nodes.iter().any(|n| n.depth >= 1);
        let regs: &[u8] = if mulleaf.contains(&k) { &[4, 5, 2, 1, 0, 6, 7] } else { regs };
        let regs: &[u8] = if swrv { &[1, 2, 6, 7] } else { regs };
        let regs: &[u8] = if pstl { if PSTAND.with(|m| m.borrow().contains(&k)) { &[5, 4, 2, 1, 0, 6, 7] } else if !v.borrow().name.starts_with('.') { &[1, 0, 2, 6, 7] } else { regs } } else { regs };
        // (a switch's value held for its first compares: RW4/RW5 before RW2)
        // (a local array's kept address held over no more than two nodes:
        // RW7 before RW6)
        let regs: &[u8] = if std::env::var("NOFADDR7").is_err() && faddr.contains(&k) && regs == &[0, 1, 2, 6, 7] && { let a = fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)); let b = fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k)); matches!((a, b), (Some(a), Some(b)) if b - a <= 1) } { &[0, 1, 2, 7, 6] } else { regs };
        // (in a leaf function, a common value or .lv temporary placed after a
        // kept global's address: kept low)
        let regs: &[u8] = if std::env::var("NOLEAFG").is_err() && regs == &[4, 5, 2, 1, 0, 6, 7] && (v.borrow().name.starts_with(".cse") || &*v.borrow().name == ".lv") && live.iter().any(|x| &*x.borrow().name == ".g" && out.contains_key(&vkey(x))) { &[0, 1, 2, 6, 7] } else { regs };
        let regs: &[u8] = if solo { &[4, 5, 2, 1, 0, 6, 7] } else { regs };
        // (a leaf function's logical value, the function with a loop: kept
        // low)
        let regs: &[u8] = if regs == &[4, 5, 2, 1, 0, 6, 7] && &*v.borrow().name == ".lv" && std::env::var("NOLVLOOP").is_err() && fl.nodes.iter().any(|n| n.depth >= 1) { &[0, 1, 2, 6, 7] } else { regs };
        // (not a named local held to a branch's target (NOBRHI))
        // (in a leaf function with one kept global address, read fewer than
        // seven times: its named locals kept low)
        let regs: &[u8] = if std::env::var("NOLEAFGN").is_err() && (regs == &[4, 5, 2, 1, 0, 6, 7] || std::env::var("NOLEAFGN2").is_err() && regs == &[4, 5, 1, 2, 0, 6, 7]) && !v.borrow().name.starts_with('.') && !(std::env::var("NOBRHI").is_err() && BRL.with(|m| m.borrow().contains(&k))) && (live.iter().filter(|x| &*x.borrow().name == ".g").count() == 1 || std::env::var("NOLEAFGN2").is_err() && live.iter().any(|x| &*x.borrow().name == ".g")) && live.iter().filter(|x| &*x.borrow().name == ".g").all(|x| fl.nodes.iter().filter(|n| n.uses.contains(&vkey(x))).count() < 7) { &[0, 1, 2, 6, 7] } else { regs };
        // (a leaf function with a nested loop, no pointer or common value
        // about: RW6/RW7 before RW1/RW0)
        let regs: &[u8] = if std::env::var("NOLEAFNEST").is_err() && !fl.nodes.iter().any(|n| n.call) && fl.nodes.iter().any(|n| n.depth >= 2) && !v.borrow().name.starts_with('.') && !live.iter().any(|x| deref0.contains(&vkey(x)) || x.borrow().ty.is_ptr() || x.borrow().name.starts_with('.')) { &[4, 5, 2, 6, 7, 1, 0] } else { regs };
        // (a kept address never read: RW4/RW5 before RW2)
        let regs: &[u8] = if std::env::var("NOPADEAD").is_err() && &*v.borrow().name == ".pa" && !fl.nodes.iter().any(|n| n.uses.contains(&k)) { &[0, 1, 4, 5, 2, 6, 7] } else { regs };
        let regs: &[u8] = if std::env::var("NOSWV45").is_err() && &*v.borrow().name == ".swv" && !across_call.contains(&k) && regs == &[0, 1, 2, 6, 7] { &[0, 1, 4, 5, 2, 6, 7] } else { regs };
        // (a conditional's read-modify-write temporaries: low only)
        // (a leaf function's loop local, the low ones taken: RW4/RW5 after;
        // not one live out of more than five nodes (NOLL45S), unless set
        // once and read once (NOLL451; gold probe sl t0/t1))
        let regs: &[u8] = if std::env::var("NOLEAFLOOP45").is_err() && regs == &[0, 1, 2, 6, 7] && !fl.nodes.iter().any(|n| n.call) && !v.borrow().name.starts_with('.') && !(std::env::var("NOLL45S").is_err() && fl.live_out.iter().filter(|o| o.contains(&k)).count() > 5 && !(std::env::var("NOLL451").is_err() && fl.nodes.iter().filter(|n| n.defs.contains(&k)).count() == 1 && fl.nodes.iter().filter(|n| n.uses.contains(&k)).count() == 1)) { &[0, 1, 2, 6, 7, 4, 5] } else { regs };
        // (a leaf function's local read rarely, never in a loop, live
        // through one and long: kept in the frame)
        let regs: &[u8] = if std::env::var("NOLEAFTHRU").is_err() && !fl.nodes.iter().any(|n| n.call) && !v.borrow().name.starts_with('.') && !fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&k)) && (0..fl.nodes.len()).any(|i| fl.nodes[i].depth >= 1 && fl.live_out[i].contains(&k)) && (0..fl.nodes.len()).filter(|&i| fl.live_out[i].contains(&k)).count() >= 100 && w.get(&k).copied().unwrap_or(0) <= 20 { &[] } else { regs };
        // (in a function with calls, a named local set in a loop, read once
        // and never in one, live through a loop node not setting it: kept
        // low or not at all (NOTHRU1; af_store_freq's flag))
        let regs: &[u8] = if std::env::var("NOTHRU1").is_err() && fl.nodes.iter().any(|n| n.call) && !v.borrow().name.starts_with('.') && !fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&k)) && fl.nodes.iter().any(|n| n.depth >= 1 && n.defs.contains(&k)) && (0..fl.nodes.len()).any(|i| fl.nodes[i].depth >= 1 && fl.live_out[i].contains(&k) && !fl.nodes[i].defs.contains(&k)) && fl.nodes.iter().filter(|n| n.uses.contains(&k)).count() == 1 { &[0, 1, 2] } else { regs };
        // (a leaf function's parameter stand-in in a loop, the low ones
        // taken: not kept)
        let regs: &[u8] = if std::env::var("NOPSTLOW").is_err() && !psmoved.contains(&k) && regs == &[0, 1, 2, 6, 7] && (!fl.nodes.iter().any(|n| n.call) || std::env::var("NOPSTLOWC").is_err() && fl.nodes.iter().any(|n| n.depth >= 1 && n.uses.contains(&k))) && PSTAND.with(|m| m.borrow().contains(&k))
            // (but for an index, no named local it meets still to place
            // (NOPSTLOWN))
            && !(std::env::var("NOPSTLOWN").is_err() && indexing.contains(&k) && !live.iter().any(|x| vkey(x) != k && !x.borrow().name.starts_with('.') && inter.contains(&(k, vkey(x))) && !out.contains_key(&vkey(x)))) { &[0, 1, 2] } else { regs };
        let regs: &[u8] = if std::env::var("NOLVBREGS").is_err() && LVB.with(|m| m.borrow().contains(&k)) { &[0, 1, 2, 6] } else { regs };
        let regs: &[u8] = if &*v.borrow().name == ".lf" { &[] } else { regs };
        let regs: &[u8] = if heldcall && regs == &[0, 1, 2, 6, 7] && !v.borrow().name.starts_with('.') { &[0, 1, 2] } else { regs };
        let regs: &[u8] = if std::env::var("NOCRMW").is_err() && matches!(&*v.borrow().name, ".ra" | ".rb" | ".rc") { if v.borrow().ty.size(&Default::default()) == 4 { &[0] } else { &[0, 1, 2] } } else { regs };
        // (a long in RL0: the others only in RW0..RW2; not a row index
        // kept over a call, RW7 then RW6)
        // (a row kept for a then arm, its index not live with it: the
        // index's register first)
        let idx_owned: Vec<u8>;
        let regs: &[u8] = match CSB_IDX.with(|m| m.borrow().get(&k).copied()).filter(|_| std::env::var("NOCSBIDXR").is_err()).and_then(|i| out.get(&i).copied()).filter(|r| !out.iter().any(|(o, rr)| rr == r && Some(*o) != CSB_IDX.with(|m| m.borrow().get(&k).copied()) && inter.contains(&(k, *o)))) {
            Some(r) => {
                idx_owned = std::iter::once(r).chain(regs.iter().copied().filter(|x| *x != r)).collect();
                &idx_owned
            }
            None => regs,
        };
        // (a switch's temporary unread in the flow, RW0 a named local's
        // already: RW4/RW5 first)
        // (a leaf function's switch temporary with logical values about:
        // RW5, they RW4)
        let regs: &[u8] = if std::env::var("NOTSWLV5").is_err() && leafsw && &*v.borrow().name == ".tsw" && live.iter().any(|x| &*x.borrow().name == ".lv") { &[5, 4, 2, 1, 0, 6, 7] } else { regs };
        let regs: &[u8] = if std::env::var("NOTSW4").is_err() && &*v.borrow().name == ".tsw" && regs.first() == Some(&0) && out.iter().any(|(o, r)| *r == 0 && live.iter().any(|x| vkey(x) == *o && !x.borrow().name.starts_with('.'))) && !fl.nodes.iter().any(|n| n.defs.contains(&k) || n.uses.contains(&k)) { &[4, 5, 2, 1, 0, 6, 7] } else { regs };
        let regs: &[u8] = if std::env::var("NOLOC1G").is_err() && regs == &[0, 1, 2, 6, 7] && !v.borrow().name.starts_with('.') && fl.nodes.iter().any(|n| n.call) && live.iter().filter(|x| &*x.borrow().name == ".g").count() >= 2 && {
            let span = |k: VKey| (fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)), fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k)));
            let (vf, _) = span(vkey(v));
            fl.nodes.iter().filter(|n| n.defs.contains(&vkey(v))).count() >= 3 &&
            live.iter().any(|x| &*x.borrow().name == ".g" && matches!((span(vkey(x)).1, vf), (Some(l), Some(f)) if l < f))
                && live.iter().any(|x| &*x.borrow().name == ".g" && matches!((span(vkey(x)), vf), ((Some(a), Some(l)), Some(f)) if a < f && l > f))
        } { &[1, 0, 2, 6, 7] } else { regs };
        let regs: &[u8] = if std::env::var("NOCSHORT").is_err() && (regs == &[0, 1, 2, 6, 7] || std::env::var("NOCSHORT45").is_err() && regs == &[0, 1, 2, 6, 7, 4, 5]) && !v.borrow().name.starts_with('.') && indexing.contains(&k) && !fl.nodes.iter().any(|n| n.call) && { let k = vkey(v); let p: Vec<usize> = fl.nodes.iter().enumerate().filter(|(_, n)| n.defs.contains(&k) || n.uses.contains(&k)).map(|(i, _)| i).collect(); p.len() == 2 && p[1] == p[0] + 1 } { &[4, 5, 2, 1, 0, 6, 7] } else { regs };
        // (a named local set in one node and read only by the next, a call's
        // argument, set other than by a call: RW4/RW5 first)
        let regs: &[u8] = if std::env::var("NOSHORT1C").is_err() && !v.borrow().name.starts_with('.') && { let p: Vec<usize> = fl.nodes.iter().enumerate().filter(|(_, n)| n.defs.contains(&k) || n.uses.contains(&k)).map(|(i, _)| i).collect(); p.len() == 2 && p[1] == p[0] + 1 && fl.nodes[p[0]].defs.contains(&k) && !fl.nodes[p[0]].uses.contains(&k) && !fl.nodes[p[1]].defs.contains(&k) && fl.nodes[p[1]].call && !fl.nodes[p[0]].call } { &[4, 5, 2, 1, 0, 6, 7] } else { regs };
        // (the scaled indexes made with a row's member temporaries:
        // RW4/RW5 first)
        let regs: &[u8] = if std::env::var("NOFLDREGS").is_err() && FLD_S.with(|m| m.borrow().contains(&k)) { &[4, 5, 0, 1, 2, 6, 7] } else { regs };
        // (a named local added to a hoisted product in a block's kept sum,
        // not an index itself: RW1 first (NOLHC1))
        let regs: &[u8] = if std::env::var("NOLHC1").is_err() && regs.first() == Some(&0) && !v.borrow().name.starts_with('.') && !indexing.contains(&k) && lhadd.contains(&k) { &[1, 0, 2, 6, 7] } else { regs };
        if std::env::var("DBGREGS").is_ok() { eprintln!("REGS {} {:?} deref0={} idx={} loff={}", v.borrow().name, regs, deref0.contains(&k), indexing.contains(&k), CSB_LOFF.with(|m| m.borrow().contains(&k))); }
        // (a kept scaled index beside a kept long row in RL3: RW5 before RW4)
        let lc3 = std::env::var("NOLCRL3").is_err() && &*v.borrow().name == ".csb" && longs.iter().any(|o| out.get(o) == Some(&6) && inter.contains(&(k, *o)));
        // (one beside a kept long row put in the frame at -K SIZE: RW7
        // before RW4..RW6)
        let regs_f: Vec<u8>;
        let regs: &[u8] = if lcf4 && &*v.borrow().name == ".csb" && live.iter().any(|x| &*x.borrow().name == ".lc" && LCH4.with(|m| m.borrow().contains(&vkey(x))) && inter.contains(&(k, vkey(x)))) { regs_f = regs.iter().copied().filter(|r| *r < 4).chain([7, 6]).collect(); &regs_f } else { regs };
        let regs_v: Vec<u8>;
        if lc3 { LC3_CSB.with(|m| m.borrow_mut().insert(k)); }
        let regs: &[u8] = if lc3 { regs_v = regs.iter().map(|r| match r { 4 => 5, 5 => 4, x => *x }).collect(); &regs_v } else { regs };
        // (a block's kept scaled index: barred from RW4..RW7 only by a long
        // in RL0 or one live where it is (NOCSBL012))
        let l012i = std::env::var("NOCSBUE").is_err() && std::env::var("NOCSBL012").is_err() && &*v.borrow().name == ".csb";
        let l012 = std::env::var("NOLONG012").is_err() && (!l012i && !longs.is_empty() || l012i && longs.iter().any(|o| out.get(o) == Some(&0) || !(std::env::var("NOLCRL3").is_err() && out.get(o) == Some(&6)) && span.get(&k).map_or(true, |&(a, b)| (a..=b).any(|i| fl.live_out[i].contains(o) || fl.nodes[i].uses.contains(o) || fl.nodes[i].defs.contains(o)))) || has_far && !matches!(&*v.borrow().name, ".csb" | ".g" | ".p")) && (std::env::var("LONG012G").is_ok() || !matches!(&*v.borrow().name, ".g" | ".p"));
        for r in regs {
            if l012 && *r > 2 && !csb_tc && !(std::env::var("NOCSB67").is_err() && &*v.borrow().name == ".csb" && across_call.contains(&k) && { let f = fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)); let l = fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k)); matches!((f, l), (Some(f), Some(l)) if (f..l).any(|i| fl.nodes[i].call)) }) {
                continue;
            }
            if far3 && *r >= 6 {
                continue;
            }
            // (a parameter's stand-in: never RW7)
            if *r == 7 && std::env::var("NOPNO7").is_err() && PSTAND.with(|m| m.borrow().contains(&k)) {
                continue;
            }
            if *r == 7 && std::env::var("NOBNO7").is_err() && !v.borrow().name.starts_with('.') && v.borrow().ty.size(&Default::default()) == 1 {
                continue;
            }
            if *r == 0 && sw0.contains(&k) {
                continue;
            }
            // (a named local not in RW7 with another in RW6, nor the reverse (NO67))
            if (*r == 7 || *r == 6) && std::env::var("NO67").is_err() && (!v.borrow().name.starts_with('.') || std::env::var("NOCT67").is_err() && v.borrow().name.starts_with(".ct")) && out.iter().any(|(o, rr)| *rr == 13 - *r && live.iter().any(|x| vkey(x) == *o && !x.borrow().name.starts_with('.'))) {
                continue;
            }
            if *r <= 1 && RESV01.with(|c| c.get()) && !(std::env::var("NODEADRV01").is_err() && !v.borrow().name.starts_with('.') && !fl.nodes.iter().any(|n| n.uses.contains(&k))) {
                continue;
            }
            let didx = CSB_IDX.with(|m| m.borrow().get(&k).copied()).filter(|_| std::env::var("NOCSBIDXR").is_err());
            if !out.iter().any(|(o, rr)| (rr == r || longs.contains(o) && *rr + 1 == *r) && inter.contains(&(k, *o)) && Some(*o) != didx) {
                out.insert(k, *r);
                break;
            }
        }
        if std::env::var("DBGCL").is_ok() {
            eprintln!("CLASH {} {:?}", v.borrow().name, out.iter().filter(|(o, _)| inter.contains(&(k, **o))).map(|(o, r)| (unsafe { &**o }.borrow().name.to_string(), *r)).collect::<Vec<_>>());
        }
        if std::env::var("DBGA").is_ok() {
            let mut preds = vec![0usize; fl.nodes.len()];
            for n in &fl.nodes {
                for s in &n.succ {
                    preds[*s] += 1;
                }
            }
            let livecnt = fl.live_out.iter().filter(|o| o.contains(&k)).count();
            let join = (0..fl.nodes.len()).any(|i| preds[i] >= 2 && (fl.nodes[i].uses.contains(&k) || fl.live_out[i].contains(&k)));
            let ndefs = fl.nodes.iter().filter(|n| n.defs.contains(&k)).count();
            let nuses = fl.nodes.iter().filter(|n| n.uses.contains(&k)).count();
            let depth = fl.nodes.iter().filter(|n| n.defs.contains(&k) || n.uses.contains(&k)).map(|n| n.depth).max().unwrap_or(0);
            let fcalls = fl.nodes.iter().filter(|n| n.call).count();
            let (a, b) = span.get(&k).copied().unwrap_or((0, 0));
            let calls_in_span = fl.nodes[a..=b.max(a)].iter().filter(|n| n.call).count();
            let first = fl.nodes.iter().position(|n| n.defs.contains(&k) || n.uses.contains(&k)).unwrap_or(0);
            let last = fl.nodes.iter().rposition(|n| n.defs.contains(&k) || n.uses.contains(&k)).unwrap_or(0);
            eprintln!("VAR {} pst={} first={} last={} line={} w={} across={} idx={} live={} join={} defs={} uses={} depth={} fcalls={} spancalls={} span={} size={} reg={:?}",
                v.borrow().name, PSTAND.with(|m| m.borrow().contains(&k)), first, last, v.borrow().line, w.get(&k).copied().unwrap_or(0), across_call.contains(&k), indexing.contains(&k), livecnt, join, ndefs, nuses, depth, fcalls, calls_in_span, b.saturating_sub(a), v.borrow().ty.size(&Default::default()), out.get(&k));
        }
    }
    // (a far element's kept address: RL2, else RL3, else the frame)
    for v in &fes {
        let k = vkey(v);
        let ps: &[u8] = if std::env::var("FERL0").is_ok() { &[4, 0, 6] } else { &[4, 6] };
        for &p in ps {
            if p == 4 && fl.nodes.iter().enumerate().any(|(i, n)| n.call && fl.live_out[i].contains(&k)) {
                continue;
            }
            // (RL0 only with RW0 and RW1 held by nothing)
            if p == 0 && out.iter().any(|(o, r)| *r <= 1 || longs.contains(o) && *r == 0) {
                continue;
            }
            if !out.iter().any(|(o, rr)| (*rr == p || *rr == p + 1 || longs.contains(o) && *rr + 1 == p) && inter.contains(&(k, *o))) {
                out.insert(k, p);
                longs.insert(k);
                break;
            }
        }
        if std::env::var("DBGA").is_ok() {
            eprintln!("FE w={} reg={:?} across={} clash={:?}", w.get(&k).copied().unwrap_or(0), out.get(&k), across_call.contains(&k), out.iter().filter(|(o, _)| inter.contains(&(k, **o))).map(|(o, r)| (unsafe { &**o }.borrow().name.to_string(), *r)).collect::<Vec<_>>());
        }
    }
    // (one left in the frame, the row they are made from in RL2: the row
    // in the frame, the first element's address in RL3, the one made at
    // the row's last read in RL2, the others in the frame)
    LC_SPILL.with(|c| *c.borrow_mut() = None);
    if std::env::var("NOFESPILL").is_err() && fes.iter().any(|v| !out.contains_key(&vkey(v))) {
        let lc = live.iter().find(|v| &*v.borrow().name == ".lc" && out.get(&vkey(v)) == Some(&4) && LROW_T.with(|m| m.borrow().contains(&vkey(v))));
        if let Some(lc) = lc {
            let lk = vkey(lc);
            let dn = fl.nodes.iter().position(|n| n.defs.contains(&lk));
            let cn = fl.nodes.iter().rposition(|n| n.uses.contains(&lk));
            if let (Some(dn), Some(cn)) = (dn, cn) {
                let at = |i: usize| -> Vec<VKey> { fes.iter().map(|v| vkey(v)).filter(|k| fl.nodes[i].defs.contains(k)).collect() };
                let f1 = at(dn);
                let f3 = if cn > dn { at(cn) } else { vec![] };
                let fk: std::collections::HashSet<VKey> = fes.iter().map(|v| vkey(v)).collect();
                let free = |k: VKey, p: u8| !out.iter().any(|(o, rr)| *o != lk && !fk.contains(o) && (*rr == p || *rr == p + 1 || longs.contains(o) && *rr + 1 == p) && inter.contains(&(k, *o)));
                if std::env::var("DBGFES").is_ok() { eprintln!("FESPILL f1={} f3={} dn={} cn={} free6={} free4={}", f1.len(), f3.len(), dn, cn, f1.first().is_some_and(|k| free(*k, 6)), f3.iter().all(|k| free(*k, 4))); }
                if f1.len() == 1 && f3.len() <= 1 && free(f1[0], 6) && f3.iter().all(|k| free(*k, 4)) && cn > dn {
                    out.remove(&lk);
                    longs.remove(&lk);
                    for k in &fk {
                        out.remove(k);
                        longs.remove(k);
                    }
                    out.insert(f1[0], 6);
                    longs.insert(f1[0]);
                    for k in &f3 {
                        out.insert(*k, 4);
                        longs.insert(*k);
                    }
                    LC_SPILL.with(|c| *c.borrow_mut() = Some(lk));
                }
            }
        }
    }
    // (one in the frame: read back at its argument into RL2, else RL3;
    // an argument pushed after it reading RL2's kept address: that one in
    // the frame too)
    FE_RELOAD.with(|m| m.borrow_mut().clear());
    if !fes.is_empty() {
        loop {
            let mut changed = false;
            let mut reload: std::collections::HashMap<VKey, u8> = Default::default();
            for n in &fl.nodes {
                let Some(e) = n.expr else { continue };
                let e: &Expr = unsafe { &*e };
                let mut calls: Vec<*const Expr> = vec![];
                crate::ast::walk_expr(e, &mut |x| if matches!(x.kind, ExprKind::Call(..)) { calls.push(x as *const Expr); });
                for c in calls {
                    let c: &Expr = unsafe { &*c };
                    let ExprKind::Call(_, args) = &c.kind else { continue };
                    for i in 0..args.len() {
                        let Some(fv) = fe_arg(&args[i]) else { continue };
                        let fk = vkey(fv);
                        if out.contains_key(&fk) {
                            continue;
                        }
                        // (the registers read by the arguments pushed after)
                        let mut busy: std::collections::HashSet<u8> = Default::default();
                        let mut fe4: Vec<VKey> = vec![];
                        for a in &args[..i] {
                            crate::ast::walk_expr(a, &mut |y| if let ExprKind::Var(w) = &y.kind {
                                if let Some(r) = out.get(&vkey(w)) {
                                    busy.insert(*r);
                                    if longs.contains(&vkey(w)) {
                                        busy.insert(*r + 1);
                                        if *r == 4 && &*w.borrow().name == ".fe" {
                                            fe4.push(vkey(w));
                                        }
                                    }
                                }
                            });
                        }
                        let wbusy = |r: u8, busy: &std::collections::HashSet<u8>| busy.contains(&r) || busy.contains(&(r + 1));
                        if !wbusy(4, &busy) {
                            reload.insert(fk, 4);
                        } else if !fe4.is_empty() && { let mut b2 = busy.clone(); b2.remove(&4); b2.remove(&5); !wbusy(4, &b2) } {
                            for k2 in fe4 {
                                out.remove(&k2);
                                longs.remove(&k2);
                            }
                            changed = true;
                        } else if !wbusy(6, &busy) {
                            reload.insert(fk, 6);
                        } else {
                            panic!("cse_fe: no register to read a far element's address back into");
                        }
                    }
                }
            }
            if !changed {
                FE_RELOAD.with(|m| *m.borrow_mut() = reload);
                break;
            }
        }
    }
    // (-O 1..3: a kept long row in RL3 set in the statement that sets a kept
    // scaled index, the index in a low register: the frame, its first read
    // from RL2 where it was made, as at -K SIZE (NOLCF1))
    if std::env::var("NOLCF1").is_err() && std::env::var("NOLCF4").is_err() && OPT_LEVEL.with(|l| l.get()) < 4 {
        let ks: Vec<VKey> = out.iter().filter(|(k, r)| **r == 6 && LCH4.with(|m| m.borrow().contains(*k))).map(|(k, _)| *k).collect();
        for k in ks {
            let cs: Vec<VKey> = live.iter().filter(|x| &*x.borrow().name == ".csb" && inter.contains(&(k, vkey(x)))).map(|x| vkey(x)).collect();
            if cs.iter().any(|c| out.get(c).map_or(false, |r| *r <= 2)) {
                for c in &cs { LC3_CSB.with(|m| m.borrow_mut().remove(c)); }
                out.remove(&k);
                longs.remove(&k);
                LCF4.with(|m| m.borrow_mut().insert(k));
            }
        }
    }
    // (a bit-field's kept row (cse_bfrow) in RL0 with a named local in
    // RW0 or RW1: RL2, else the frame (NOBFROWL0))
    if std::env::var("NOBFROWL0").is_err() && live.iter().any(|x| !x.borrow().name.starts_with('.') && out.get(&vkey(x)).map_or(false, |r| *r <= 1)) {
        let ks: Vec<VKey> = out.iter().filter(|(k, r)| **r == 0 && BFROW_T.with(|m| m.borrow().contains(*k))).map(|(k, _)| *k).collect();
        for k in ks {
            out.remove(&k);
            let clash = out.iter().any(|(o, rr)| (*rr == 4 || *rr == 5 || longs.contains(o) && *rr + 1 == 4) && inter.contains(&(k, *o)));
            if !clash {
                out.insert(k, 4);
            }
        }
    }
    out
}

// ----------------------------------------------------- register naming

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Reg {
    W(u8),
    L(u8),
    B(u8),
    V(u8),
}

/// The virtual words (VWn, VLn) live into and out of each line: a
/// plain move into one its setting, every other mention a read.
/// Where a temporary register's value is held, by flow: each line it is
/// live into or out of, or set at.
fn tlive(body: &[Line], fixed: &[bool], r: Reg) -> Vec<bool> {
    let n = body.len();
    let name = match r { Reg::W(k) => format!("RW{}", k), Reg::L(k) => format!("RL{}", k), _ => return vec![false; n] };
    let mut du = vec![(false, false); n];
    for (i, l) in body.iter().enumerate() {
        let (o, a) = match l { Line::Ins(o, a) | Line::Br(o, a, _) if !fixed[i] => (o.as_str(), a.as_str()), _ => continue };
        let ts: Vec<usize> = reg_tokens(a).iter().filter(|t| t.2 == r).map(|t| t.0).collect();
        if ts.is_empty() {
            continue;
        }
        let pure = matches!(o, "MOVW" | "MOVL" | "MOVN" | "MOVX" | "MOVEA" | "MOVZ" | "MOV") && a.starts_with(&format!("{}, ", name)) && ts.len() == 1;
        du[i] = (pure, !pure);
    }
    let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(t) = l { Some((t.as_str(), i)) } else { None }).collect();
    let all_labels: Vec<usize> = labels.values().copied().collect();
    let succs: Vec<Vec<usize>> = (0..n).map(|i| match &body[i] {
        Line::Br(o, _, t) => {
            let mut v: Vec<usize> = labels.get(t.as_str()).copied().into_iter().collect();
            if !matches!(o.as_str(), "BRA" | "JMP" | "JMPP") && i + 1 < n { v.push(i + 1); }
            v
        }
        Line::Ins(o, _) if o.starts_with("RET") => vec![],
        Line::Ins(o, _) if o.starts_with("JMP") => all_labels.clone(),
        _ => if i + 1 < n { vec![i + 1] } else { vec![] },
    }).collect();
    let mut lin = vec![false; n];
    let mut lout = vec![false; n];
    loop {
        let mut ch = false;
        for i in (0..n).rev() {
            let o = succs[i].iter().any(|&j| lin[j]);
            let x = du[i].1 || (o && !du[i].0);
            if o != lout[i] || x != lin[i] { ch = true; lout[i] = o; lin[i] = x; }
        }
        if !ch { break; }
    }
    (0..n).map(|i| lin[i] || lout[i] || du[i].0).collect()
}

fn vlive(body: &[Line]) -> Vec<(u8, u8)> {
    let n = body.len();
    let mut du: Vec<(u8, u8)> = vec![(0, 0); n];
    for (i, l) in body.iter().enumerate() {
        let (o, a) = match l { Line::Ins(o, a) | Line::Br(o, a, _) => (o.as_str(), a.as_str()), _ => continue };
        let mov = matches!(o, "MOVW" | "MOVL" | "MOVN" | "MOVX" | "MOVEA" | "MOVZ");
        let (mut d, mut u) = (0u8, 0u8);
        let b = a.as_bytes();
        let mut k = 0;
        while k + 2 < b.len() + 0 || k + 2 == b.len() {
            if k + 2 >= b.len() { break; }
            let ok = (k == 0 || !(b[k - 1].is_ascii_alphanumeric() || b[k - 1] == b'_')) && b[k] == b'V' && (b[k + 1] == b'W' || b[k + 1] == b'L') && b[k + 2].is_ascii_digit() && (k + 3 >= b.len() || !(b[k + 3].is_ascii_alphanumeric() || b[k + 3] == b'_'));
            if ok {
                let w = b[k + 2] - b'0';
                let m: u8 = if b[k + 1] == b'L' { 3u8 << (w & !1) } else { 1u8 << w };
                let first = k == 0 && a[3..].starts_with(", ");
                if mov && first && !(a[5..].contains(&a[..3])) { d |= m; } else { u |= m; }
                k += 3;
                continue;
            }
            k += 1;
        }
        du[i] = (d, u);
    }
    let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(t) = l { Some((t.as_str(), i)) } else { None }).collect();
    let all_labels: Vec<usize> = labels.values().copied().collect();
    let succ = |i: usize| -> Vec<usize> {
        match &body[i] {
            Line::Br(o, _, t) => {
                let mut v: Vec<usize> = labels.get(t.as_str()).copied().into_iter().collect();
                if !matches!(o.as_str(), "BRA" | "JMP" | "JMPP") && i + 1 < n { v.push(i + 1); }
                v
            }
            Line::Ins(o, _) if o.starts_with("RET") => vec![],
            Line::Ins(o, _) if o.starts_with("JMP") => all_labels.clone(),
            _ => if i + 1 < n { vec![i + 1] } else { vec![] },
        }
    };
    let succs: Vec<Vec<usize>> = (0..n).map(succ).collect();
    let mut lin = vec![0u8; n];
    let mut lout = vec![0u8; n];
    loop {
        let mut ch = false;
        for i in (0..n).rev() {
            let o = succs[i].iter().fold(0u8, |m, &j| m | lin[j]);
            let x = du[i].1 | (o & !du[i].0);
            if o != lout[i] || x != lin[i] { ch = true; lout[i] = o; lin[i] = x; }
        }
        if !ch { break; }
    }
    lin.into_iter().zip(lout).collect()
}

/// The register names in an operand string, with their spans.
fn reg_tokens(s: &str) -> Vec<(usize, usize, Reg)> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let prev_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if prev_ok {
            let tok = |n: usize| -> bool { i + n >= b.len() || !(b[i + n].is_ascii_alphanumeric() || b[i + n] == b'_') };
            if b[i] == b'R' && i + 2 < b.len() + 1 {
                if i + 2 < b.len() + 0 && (b[i + 1] == b'W' || b[i + 1] == b'L') && i + 2 < b.len() && b[i + 2].is_ascii_digit() && tok(3) {
                    let n = b[i + 2] - b'0';
                    let r = if b[i + 1] == b'W' { Reg::W(n) } else { Reg::L(n) };
                    out.push((i, i + 3, r));
                    i += 3;
                    continue;
                }
                if i + 1 < b.len() && b[i + 1].is_ascii_digit() && tok(2) {
                    out.push((i, i + 2, Reg::B(b[i + 1] - b'0')));
                    i += 2;
                    continue;
                }
            }
            if b[i] == b'V' && i + 2 < b.len() && b[i + 1] == b'W' && b[i + 2].is_ascii_digit() && tok(3) {
                out.push((i, i + 3, Reg::V(b[i + 2] - b'0')));
                i += 3;
                continue;
            }
        }
        i += 1;
    }

    out
}

/// The word registers a register name covers.
fn words(r: Reg) -> Vec<u8> {
    match r {
        Reg::W(n) | Reg::V(n) => vec![n],
        Reg::L(n) => vec![2 * n, 2 * n + 1],
        Reg::B(n) => vec![4 + n / 2],
    }
}

fn reg_name(r: Reg) -> String {
    match r {
        Reg::W(n) | Reg::V(n) => format!("RW{}", n),
        Reg::L(n) => format!("RL{}", n),
        Reg::B(n) => format!("R{}", n),
    }
}

fn rename(s: &str, map: &std::collections::HashMap<Reg, Reg>) -> String {
    let toks = reg_tokens(s);
    if toks.is_empty() {
        return s.to_string();
    }
    let mut out = String::new();
    let mut at = 0;
    for (a, b, r) in toks {
        out.push_str(&s[at..a]);
        let r2 = map.get(&r).copied().unwrap_or(r);
        out.push_str(&reg_name(r2));
        at = b;
    }
    out.push_str(&s[at..]);
    out
}

/// Locals' registers (VWn) named; the code's own temporaries that would
/// share them moved to free ones. Returns the word registers in use.
/// Optimized: a local copied from the code's temporary and read once after, never
/// again: read from the temporary instead
pub fn split_copy(body: &mut Vec<Line>) {
    if std::env::var("NOSPLITCP").is_ok() {
        return;
    }
    let mut i = 0;
    while i < body.len() {
        let cand = match &body[i] {
            Line::Ins(o, a) if o == "MOVW" => {
                let t = reg_tokens(a);
                if t.len() == 2 && matches!(t[0].2, Reg::V(_)) && matches!(t[1].2, Reg::W(w) if w != 3) && a.starts_with("VW") { Some((t[0].2, t[1].2, a[t[0].0..t[0].1].to_string(), a[t[1].0..t[1].1].to_string())) } else { None }
            }
            _ => None,
        };
        let Some((v, w, vs, ws)) = cand else { i += 1; continue };
        let has = |l: &Line, r: Reg| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == r));
        let Some(j) = (i + 1..body.len()).find(|&k| has(&body[k], v) || matches!(&body[k], Line::Label(_) | Line::Br(..))) else { i += 1; continue };
        let ok = matches!(&body[j], Line::Ins(_, a) if !reg_tokens(a).iter().any(|t| t.2 == w) && !a.starts_with(&vs))
            && !body[i + 1..j].iter().any(|l| has(l, w))
            && !body[j + 1..].iter().any(|l| has(l, v));
        if ok {
            let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(k, l)| if let Line::Label(n) = l { Some((n.as_str(), k)) } else { None }).collect();
            let back = body.iter().enumerate().any(|(k, l)| k > j && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= j)));
            if !back {
                if let Line::Ins(_, a) = &mut body[j] {
                    *a = a.replace(&vs, &ws);
                }
                body.remove(i);
                continue;
            }
        }
        i += 1;
    }
}

/// A scratch word's settings (each from a plain store to its last read
/// before the next) joined where a jump reaches into one: a jump from
/// within or after one into another merges the two and all between; a
/// label inside a merged run reached from outside it must find the register
/// set by a plain store before any read, branch or label. None if not so.
fn seg_merge(body: &[Line], segs: &[(usize, usize)], r: Reg, name: &str) -> Option<Vec<(usize, usize)>> {
    let mut segs: Vec<(usize, usize)> = segs.to_vec();
    let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
    // (every place naming a label: jumps, and tables naming it)
    let mut refs: Vec<(usize, usize)> = vec![];
    for (j, l) in body.iter().enumerate() {
        match l {
            Line::Br(_, _, t) => {
                if let Some(&ti) = labels.get(t.as_str()) { refs.push((j, ti)); }
            }
            Line::Ins(_, a) => {
                for w in a.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    if let Some(&ti) = labels.get(w) { refs.push((j, ti)); }
                }
            }
            _ => {}
        }
    }
    let mentions = |l: &Line| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == r));
    let set_afresh = |ti: usize| -> bool {
        for l in &body[ti + 1..] {
            match l {
                Line::Label(_) | Line::Br(..) => return false,
                Line::Ins(o, a) if mentions(l) => {
                    return matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX" | "MOVEA") && a.starts_with(&format!("{}, ", name)) && !reg_tokens(&a[name.len()..]).iter().any(|t| t.2 == r);
                }
                Line::Ins(o, _) if o.starts_with("RET") || o.starts_with("JMP") || o.starts_with("CALL") => return false,
                _ => {}
            }
        }
        false
    };
    loop {
        let mut changed = false;
        'outer: for &(j, ti) in &refs {
            let Some(k) = segs.iter().position(|&(a, b)| a < ti && ti <= b) else { continue };
            if segs[k].0 <= j && j <= segs[k].1 || set_afresh(ti) {
                continue;
            }
            // (the run the jump leaves: the one it is in, else the last
            // before it)
            let m = segs.iter().position(|&(a, b)| a <= j && j <= b).or_else(|| segs.iter().rposition(|&(_, b)| b < j));
            match m {
                Some(m) if m != k || j > segs[k].1 => {
                    let (lo, hi) = (m.min(k), m.max(k));
                    // (to the jump itself when past them: a jump back)
                    let merged = (segs[lo].0, segs[hi].1.max(j));
                    segs.drain(lo..=hi);
                    segs.insert(lo, merged);
                    changed = true;
                    break 'outer;
                }
                _ => return None,
            }
        }
        if !changed {
            break;
        }
    }
    Some(segs)
}

/// The places PRIXK summed into the second scratch (`MOVW A, VWp; ADDW A,
/// VWx; MOVW RW1, A; MOV(W) A, @RW1+-k`), in order.
fn prixk_sites(body: &[Line]) -> Vec<usize> {
    (2..body.len().saturating_sub(1)).filter(|&i| matches!(&body[i], Line::Ins(o, a) if o == "MOVW" && a == "RW1, A")
        && matches!(&body[i + 1], Line::Ins(o, a) if (o == "MOV" || o == "MOVW") && a.starts_with("A, @RW1+-"))
        && matches!(&body[i - 1], Line::Ins(o, a) if o == "ADDW" && a.starts_with("A, VW"))
        && matches!(&body[i - 2], Line::Ins(o, a) if o == "MOVW" && a.starts_with("A, VW"))).collect()
}

pub fn finalize_regs(body: &mut Vec<Line>, vars: &std::collections::HashSet<u8>) -> (Vec<u8>, std::collections::HashMap<u8, u8>) {
    // (a scratch word kept over a library helper's call: RW7; so too
    // over any other call)
    // (above -O 1, only one that would otherwise go past RW2)
    let lvl1 = OPT_LEVEL.with(|l| l.get()) == 1 || ks("hx7");
    if std::env::var("NOLCRL3").is_err() {
        hi_row_store(body);
    }
    if std::env::var("DBGFIN").is_ok() { for l in body.iter() { match l { Line::Ins(o, a) => eprintln!("FIN\t{}\t{}", o, a), Line::Label(n) => eprintln!("FIN {}:", n), Line::Br(o, a, t) => eprintln!("FIN\t{}\t{} {}", o, a, t), _ => {} } } }
    if std::env::var("NOHELPX7").is_err() && !vars.contains(&7) && !vars.contains(&6) && (lvl1 || [0u8, 1, 2].iter().all(|w| vars.contains(w))) {
        let mut i = 0;
        while i < body.len() {
            let def = match &body[i] { Line::Ins(o, a) if o == "MOVW" && a.len() == 6 && a.starts_with("RW") && a.ends_with(", A") && a.as_bytes()[2] != b'3' => Some(a[..3].to_string()),
                Line::Ins(o, a) if std::env::var("NOHX7CALL").is_err() && o == "MOVW" && a.len() > 6 && a.starts_with("RW") && a[3..].starts_with(", @") && a.as_bytes()[2] != b'3' && !a[4..].contains(&a[..3]) => Some(a[..3].to_string()),
                _ => None };
            if let Some(r) = def {
                // its next mention after a helper call, nothing else between
                let mut j = i + 1;
                let mut helper = false;
                let mut end = None;
                while j < body.len() {
                    match &body[j] {
                        Line::Label(_) | Line::Br(..) => break,
                        Line::Ins(o, a) => {
                            if o == "CALLP" && a.chars().next().map_or(false, |c| c.is_ascii_uppercase()) { helper = true; }
                            else if o.starts_with("CALL") && std::env::var("NOHX7CALL").is_err() { helper = true; }
                            else if o.starts_with("CALL") { break; }
                            if a.contains(&r) { end = Some(j); break; }
                            if a.contains("RW7") || a.contains("RW6") || a.contains("RL3") { break; }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                if let (true, Some(e)) = (helper, end) {
                    let reads_only = matches!(&body[e], Line::Ins(_, a) if !a.starts_with(&format!("{}, ", r)) && (!a.starts_with(&format!("@{}", r)) || std::env::var("NOHX7CALL").is_err() && matches!(&body[i], Line::Ins(_, d) if d[3..].starts_with(", @"))));
                    if reads_only {
                        for k in [i, e] {
                            if let Line::Ins(_, a) = &mut body[k] { *a = a.replace(&r, "RW7"); }
                        }
                        i = e + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }
    // a block copy's count in RW0 (RW0 kept in RW4 over it): as it is
    let mut fixed = vec![false; body.len()];
    let mut k = 0;
    while k < body.len() {
        // (or RW0 saved on the stack over it)
        let pushed_rw0 = matches!(&body[k], Line::Ins(o, a) if o == "PUSHW" && a == "A") && matches!(body[..k].iter().rev().find(|x| matches!(x, Line::Ins(..))), Some(Line::Ins(o, a)) if o == "MOVW" && (a == "RW0, A" || a == "VW0, A"));
        if pushed_rw0 || matches!(&body[k], Line::Ins(o, a) if o == "MOVW" && a == "A, RW0") && matches!(body.get(k + 1), Some(Line::Ins(o, a)) if o == "PUSHW" && a == "A") {
            if let Some(e) = (k + 2..body.len()).find(|&j| matches!(&body[j], Line::Ins(o, a) if o == "MOVW" && a == "RW0, A") && matches!(&body[j - 1], Line::Ins(o, a) if o == "POPW" && a == "A")) {
                if body[k..e].iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("MOVS"))) && !body[k + 2..e].iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
                    for f in fixed.iter_mut().take(e + 1).skip(k) {
                        *f = true;
                    }
                    k = e + 1;
                    continue;
                }
            }
        }
        if matches!(&body[k], Line::Ins(o, a) if o == "MOVW" && a == "RW4, RW0") {
            if let Some(e) = (k + 1..body.len()).find(|&j| matches!(&body[j], Line::Ins(o, a) if o == "MOVW" && a == "RW0, RW4")) {
                if body[k..e].iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("MOVS"))) {
                    for f in fixed.iter_mut().take(e + 1).skip(k) {
                        *f = true;
                    }
                    k = e + 1;
                    continue;
                }
            }
        }
        k += 1;
    }
    // (a long helper's operand in RL2: there, a split row's copy in RL2
    // set only after the call)
    if std::env::var("NOMULRL2FIX").is_err() {
        for k in 0..body.len() {
            if !matches!(&body[k], Line::Ins(o, a) if o == "CALLP" && matches!(a.as_str(), "MULL" | "MULUL")) { continue; }
            let mut j = k;
            while j > 0 {
                j -= 1;
                match &body[j] {
                    Line::Ins(o, a) if o == "MOVL" && a == "RL2, A" => { fixed[j] = true; break; }
                    Line::Ins(_, a) if a.contains("RL2") || a.contains("RW4") || a.contains("RW5") => break,
                    Line::Label(_) | Line::Br(..) => break,
                    _ => {}
                }
            }
        }
    }
    let mut temps: Vec<Reg> = vec![];
    for (i, l) in body.iter().enumerate() {
        if fixed[i] {
            continue;
        }
        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
            for (_, _, r) in reg_tokens(a) {
                if !matches!(r, Reg::V(_)) && !temps.contains(&r) && r != Reg::W(3) {
                    temps.push(r);
                }
            }
        }
    }
    // a local in a scratch register the code uses itself (or that indexes
    // with a 16-bit displacement): moved to a free one
    let mut vars = vars.clone();
    let mut vmap: std::collections::HashMap<u8, u8> = Default::default();
    let mut keep4: Option<(Vec<Reg>, u8)> = None;
    let temp_words: std::collections::HashSet<u8> = temps.iter().flat_map(|r| words(*r)).collect();
    // (a leaf whose RW4 holds a short local then another set
    // afresh in straight code, the code's own RW4 used only after: the
    // later one in RW5)
    if std::env::var("NOFINSPLIT").is_err() && vars.contains(&4) && !vars.contains(&5) && !temp_words.contains(&5)
        && !body.iter().any(|l| matches!(l, Line::Ins(o, a) if o.starts_with("CALL") || a.contains("VL4") || a.contains("RW3")))
    {
        let has = |l: &Line, r: Reg| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == r));
        let scratch = |l: &Line| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != Reg::W(3)));
        let first_v = body.iter().position(|l| has(l, Reg::V(4)));
        let first_s = body.iter().position(|l| scratch(l));
        if std::env::var("DBGCSB").is_ok() { eprintln!("split fv={:?} fs={:?} {:?}", first_v, first_s, first_s.map(|i| format!("{:?}", body[i]))); }
        if let (Some(fv), Some(fs)) = (first_v, first_s) {
            if fv < fs {
                // (the last fresh setting of VW4 before the code's own RW4)
                let sp = (fv + 1..fs).rev().find(|&i| matches!(&body[i], Line::Ins(o, a) if o == "MOVW" && a == "VW4, A"));
                if let Some(sp) = sp {
                    if !body[..fs].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..))) && body[sp + 1..].iter().any(|l| has(l, Reg::V(4))) {
                        // (its symbol, the first of RW4's: named so)
                        let syms: Vec<usize> = (0..body.len()).filter(|&i| matches!(&body[i], Line::Dbg(d) if d.contains("._SYMBOL") && d.contains("\"VW4\""))).collect();
                        if syms.len() >= 2 {
                            if let Line::Dbg(d) = &mut body[syms[0]] {
                                *d = d.replace("\"VW4\"", "\"RW4\"");
                            }
                        }
                        // (the earlier local kept in RW4 as it is)
                        for i in 0..sp {
                            if let Line::Ins(_, a) | Line::Br(_, a, _) = &mut body[i] {
                                if a.contains("VW4") {
                                    *a = a.replace("VW4", "RW4");
                                    fixed[i] = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // (RW4's local moved with RW5's also there: the pair moved, RW5's
    // first)
    // (RW4's or RW5's register shared by locals set afresh in straight
    // code: each one moved on its own, those whose statements use the
    // code's registers only)
    if std::env::var("NOVSEG").is_err() {
        for v in [4u8, 5] {
            if !vars.contains(&v) { continue; }
            let tok = format!("VW{}", v);
            let has = |l: &Line| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::V(v)));
            if body.iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&format!("@{}", tok)) || a.contains(&format!("VL{}", v)))) { continue; }
            let pos: Vec<usize> = (0..body.len()).filter(|&i| has(&body[i])).collect();
            let mut segs: Vec<(usize, usize)> = vec![];
            for &i in &pos {
                let pure = matches!(&body[i], Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX") && a.starts_with(&format!("{}, ", tok)) && !reg_tokens(&a[tok.len()..]).iter().any(|t| t.2 == Reg::V(v)));
                match segs.last_mut() {
                    Some(s) if !pure => s.1 = i,
                    _ => segs.push((i, i)),
                }
            }
            if segs.len() < 2 { continue; }
            // (labels inside a segment reached only from within it)
            let labels: std::collections::HashMap<String, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.clone(), i)) } else { None }).collect();
            let safe = body.iter().enumerate().all(|(j, l)| match l {
                Line::Br(_, _, t) => labels.get(t).map_or(true, |&ti| segs.iter().all(|&(a, b)| !(a < ti && ti <= b) || (a <= j && j <= b))),
                _ => true,
            });
            if !safe { continue; }
            let is_line = |l: &Line| matches!(l, Line::Dbg(d) if d.contains("._LINE"));
            let region = |s: (usize, usize)| {
                let a = (0..s.0).rev().find(|&i| is_line(&body[i])).unwrap_or(0);
                let b = (s.1..body.len()).find(|&i| is_line(&body[i])).unwrap_or(body.len());
                (a, b)
            };
            let regions: Vec<(usize, usize)> = segs.iter().map(|&s| region(s)).collect();
            let scr = |l: &Line| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != Reg::W(3)));
            let Some(fs) = (segs[0].0..body.len()).find(|&i| scr(&body[i])) else { continue };
            let busy: Vec<bool> = segs.iter().map(|s| s.1 >= fs).collect();
            // (the ones kept: their statements free of the code's registers)
            if segs.iter().zip(&regions).zip(&busy).any(|((_, &(a, b)), &bz)| !bz && body[a..b].iter().any(|l| scr(l))) { continue; }
            if std::env::var("DBGCSB").is_ok() { eprintln!("vseg v={} {:?} {:?}", v, segs, busy); }
            if busy.iter().all(|b| *b) || !busy.iter().any(|b| *b) { continue; }
            let syms: Vec<usize> = (0..body.len()).filter(|&i| matches!(&body[i], Line::Dbg(d) if d.contains("._SYMBOL") && d.contains(&format!("\"{}\"", tok)))).collect();
            if syms.len() != segs.len() { continue; }
            for (k, &s) in segs.iter().enumerate() {
                if !busy[k] { continue; }
                let (ra, rb) = regions[k];
                let Some(to) = [0u8, 1, 2, 6, 7].into_iter().find(|w| !vars.contains(w) && !body[ra..rb].iter().any(|l| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| words(t.2).contains(w))))) else { continue };
                for i in s.0..=s.1 {
                    if let Line::Ins(_, a) | Line::Br(_, a, _) = &mut body[i] {
                        let toks = reg_tokens(a);
                        let mut out = String::new();
                        let mut at = 0;
                        for (x, y, r) in toks {
                            out.push_str(&a[at..x]);
                            if r == Reg::V(v) { out.push_str(&format!("VW{}", to)); } else { out.push_str(&a[x..y]); }
                            at = y;
                        }
                        out.push_str(&a[at..]);
                        *a = out;
                    }
                }
                if let Line::Dbg(d) = &mut body[syms[k]] {
                    *d = d.replace(&format!("\"{}\"", tok), &format!("\"VW{}\"", to));
                }
                vars.insert(to);
            }
        }
    }
    let pair = std::env::var("NOR45PAIR").is_err() && vars.contains(&4) && vars.contains(&5);
    let mut moved4 = false;
    let mut pend5 = false;
    for v in [4u8, 5] {
        if !vars.contains(&v) {
            continue;
        }
        let indexes = body.iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&format!("@VW{}+", v)) && a.split(&format!("@VW{}+", v)).nth(1).map_or(false, |d| d.starts_with('_') || d.split(',').next().unwrap_or(d).trim().parse::<i32>().map_or(true, |k| !(-128..=127).contains(&k)))));
        // (the code's own registers used in the statements it lives in)
        let refs: Vec<usize> = body.iter().enumerate().filter(|(_, l)| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::V(v)))).map(|(i, _)| i).collect();
        let is_line = |l: &Line| matches!(l, Line::Dbg(d) if d.contains("._LINE"));
        let hi = CSB_HI.with(|m| m.borrow().contains(&v));
        // (a kept scaled index: only the statements reading it)
        let busy_hi = hi && refs.iter().any(|&r| {
            let a = (0..r).rev().find(|&i| is_line(&body[i])).unwrap_or(0);
            let b = (r..body.len()).find(|&i| is_line(&body[i])).unwrap_or(body.len());
            body[a..b].iter().any(|l| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| !matches!(t.2, Reg::V(_)) && words(t.2).contains(&v))))
        });
        let busy = if hi { busy_hi } else { match (refs.first(), refs.last()) {
            (Some(&a), Some(&b)) => {
                let is_line = |l: &Line| matches!(l, Line::Dbg(d) if d.contains("._LINE"));
                // (set first by a plain store: the code before it not counted)
                let def0 = std::env::var("NOC4DEF").is_err() && body.iter().any(|l| matches!(l, Line::Ins(o, x) if o.starts_with("CALL") && x.starts_with('_'))) && matches!(&body[a], Line::Ins(o, x) if o == "MOVW" && *x == format!("VW{}, A", v));
                let a = if def0 { a } else { (0..a).rev().find(|&i| is_line(&body[i])).unwrap_or(0) };
                let b = (b..body.len()).find(|&i| is_line(&body[i])).unwrap_or(body.len());
                body[a..b].iter().any(|l| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != Reg::W(3))))
            }
            _ => false,
        } };
        if std::env::var("DBGCSB").is_ok() {
            eprintln!("fin v={} hi={} busy={} indexes={}", v, hi, busy, indexes);
        }
        // (RW4 busy, RW5 free: the code's temporary moved to RW5 instead)
        if busy && !indexes && v == 4 && !hi && std::env::var("NOSWT5").is_err() {
            // (the conflicting temporaries: each a switch's value, set once
            // and then only read for compares)
            let sw_temp = |w: u8| -> bool {
                let name = format!("RW{}", w);
                let pos: Vec<usize> = (0..body.len()).filter(|&i| !fixed[i] && matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::W(w)))).collect();
                pos.len() >= 3
                    && matches!(&body[pos[0]], Line::Ins(o, a) if o == "MOVW" && *a == format!("{}, A", name))
                    && pos[1..].iter().all(|&i| matches!(&body[i], Line::Ins(o, a) if o == "MOVW" && *a == format!("A, {}", name)))
                    && body[pos[0]..=*pos.last().unwrap()].iter().filter(|l| matches!(l, Line::Ins(o, _) if o == "CMPW" || o == "CMP")).count() >= 2
            };
            let others: Vec<Reg> = temps.iter().copied().filter(|r| !matches!(r, Reg::V(_))).collect();
            // (or a value saved and read back once in straight code)
            let saved = |w: u8| -> bool {
                let name = format!("RW{}", w);
                let pos: Vec<usize> = (0..body.len()).filter(|&i| !fixed[i] && matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::W(w)))).collect();
                std::env::var("NOT5SAVE").is_err() && pos.len() == 2
                    && matches!(&body[pos[0]], Line::Ins(o, a) if o == "MOVW" && *a == format!("{}, A", name))
                    && matches!(&body[pos[1]], Line::Ins(o, a) if o == "MOVW" && *a == format!("A, {}", name))
                    && !body[pos[0]..pos[1]].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)))
            };
            if others.len() == 1 && others.iter().all(|r| matches!(r, Reg::W(w) if sw_temp(*w) || saved(*w))) {
                if let Some(to) = [5u8, 6, 7].iter().find(|w| !vars.contains(w) && !temps.contains(&Reg::W(**w))) {
                    keep4 = Some((others.iter().copied().collect::<Vec<_>>(), *to));
                    continue;
                }
            }
        }
        // (RW4's local short, the code's RW4 set afresh about it: the local
        // kept, the code's settings moved instead)
        if std::env::var("DBGCSB").is_ok() && v == 4 { eprintln!("t4pre vars={:?} tw={:?} k4={}", vars, temp_words, keep4.is_some()); }
        if busy && !indexes && v == 4 && !hi && std::env::var("NOT4SEG").is_err() && !vars.contains(&5) && keep4.is_none() {
            let vpos: Vec<usize> = (0..body.len()).filter(|&i| matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::V(4)))).collect();
            let short = vpos.len() == 2 && !body[vpos[0]..=*vpos.last().unwrap()].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)));
            if std::env::var("DBGCSB").is_ok() { eprintln!("t4seg short={} {:?}", short, vpos); }
            if short {
                continue;
            }
        }
        // (a parameterless leaf function: RW4's local, busy only with the code's
        // own RW4: moved to a free RW5)
        if busy && !indexes && v == 4 && !hi && std::env::var("NOFIN45").is_err() && !vars.contains(&5) && !temp_words.contains(&5) && keep4.is_none() && !body.iter().any(|l| matches!(l, Line::Ins(o, a) if o.starts_with("CALL") || a.contains("RW3"))) && temps.iter().filter(|r| !matches!(r, Reg::V(_))).all(|r| words(*r).iter().all(|w| *w == 4)) {
            vars.remove(&4);
            vars.insert(5);
            vmap.insert(4, 5);
            continue;
        }
        // (a leaf function's only local in RW4, a scaled index: its one
        // temporary moved to RW5)
        if busy && !indexes && v == 4 && !hi && std::env::var("NOLEAF1V").is_err() && vars.len() == 1 && keep4.is_none() && body.iter().any(|l| matches!(l, Line::Ins(o, a) if o == "MULUW" && a == "A, VW4")) && !temp_words.contains(&5) && !body.iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
            let others: Vec<Reg> = temps.iter().copied().filter(|r| !matches!(r, Reg::V(_))).collect();
            if others.len() == 1 && matches!(others[0], Reg::W(t) if t != 4 && t != 5) {
                keep4 = Some((others, 5));
                continue;
            }
        }
        // (in a leaf function with a low local, RW4's busy local moved to
        // RW5 and the code's one temporary into RW4)
        if busy && !indexes && v == 4 && !hi && std::env::var("NOLEAFT4").is_err() && !vars.contains(&5) && !temp_words.contains(&5) && vars.iter().any(|w| *w <= 2) && !body.iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
            let others: Vec<Reg> = temps.iter().copied().filter(|r| !matches!(r, Reg::V(_))).collect();
            if others.len() == 1 && matches!(others[0], Reg::W(t) if !vars.contains(&t) && t != 4) {
                vars.remove(&4);
                vars.insert(5);
                vmap.insert(4, 5);
                keep4 = Some((others, 4));
                continue;
            }
        }
        // (in a leaf function, RW5's busy local kept, the code's one
        // temporary moved into a free RW4)
        if busy && !indexes && v == 5 && !hi && std::env::var("NOFIN5T4").is_err() && !vars.contains(&4) && !temp_words.contains(&4) && keep4.is_none() && !body.iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
            let others: Vec<Reg> = temps.iter().copied().filter(|r| !matches!(r, Reg::V(_))).collect();
            if others.len() == 1 && matches!(others[0], Reg::W(t) if !vars.contains(&t)) {
                keep4 = Some((others, 4));
                continue;
            }
        }
        if pair && v == 4 && (busy || indexes) {
            moved4 = true;
            continue;
        }
        if pair && v == 5 && (moved4 || busy || indexes) {
            pend5 = true;
        }
        if busy || indexes || pend5 {
            let order: &[u8] = &[0, 1, 2, 6, 7];
            let _ = &temp_words;
            let vspan = |w: u8| -> Option<(usize, usize)> {
                let ix: Vec<usize> = body.iter().enumerate().filter(|(_, l)| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::V(w)))).map(|(i, _)| i).collect();
                Some((*ix.first()?, *ix.last()?))
            };
            // (the pair: RW5's local first when its run covers RW4's)
            let rev = std::env::var("NOP54N").is_err() && match (vspan(5), vspan(4)) { (Some((a, b)), Some((c, d))) => a < c && b > d, _ => false };
            if std::env::var("DBGP54").is_ok() && pend5 { eprintln!("P54 rev={} {:?} {:?}", rev, vspan(5), vspan(4)); }
            let todo: Vec<u8> = if pend5 { if rev { vec![5, 4] } else { vec![4, 5] } } else { vec![v] };
            let mspan = std::env::var("NOMOVESPAN").is_err();
            for v in todo {
                let sv = vspan(v);
                let before = |w: u8| -> bool {
                    match (sv, vspan(w)) {
                        (Some((a, _)), Some((_, d))) => d < a && {
                            let labels: Vec<String> = body[..=d].iter().filter_map(|l| if let Line::Label(n) = l { Some(n.clone()) } else { None }).collect();
                            !body[a..].iter().any(|l| matches!(l, Line::Br(_, _, t) if labels.iter().any(|n| n == t)))
                        },
                        _ => false,
                    }
                };
                if let Some(to) = order.iter().find(|w| !vars.contains(w) || mspan && before(**w)) {
                    // (a kept scaled index moved only for its indexing with
                    // a symbol: not into RW6/RW7, which cannot either (NOCSBSTAY))
                    if hi && !busy && indexes && *to >= 6 && std::env::var("NOCSBSTAY").is_err() {
                        continue;
                    }
                    vars.remove(&v);
                    vars.insert(*to);
                    vmap.insert(v, *to);
                }
            }
        }
    }
    if !vmap.is_empty() {
        let m: std::collections::HashMap<Reg, Reg> = vmap.iter().map(|(a, b)| (Reg::V(*a), Reg::V(*b))).collect();
        for l in body.iter_mut() {
            if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
                if a.contains("VW") {
                    let toks = reg_tokens(a);
                    let mut out = String::new();
                    let mut at = 0;
                    for (x, y, r) in toks {
                        out.push_str(&a[at..x]);
                        match (r, m.get(&r)) {
                            (Reg::V(_), Some(Reg::V(n))) => out.push_str(&format!("VW{}", n)),
                            _ => out.push_str(&a[x..y]),
                        }
                        at = y;
                    }
                    out.push_str(&a[at..]);
                    *a = out;
                }
            }
        }
    }
    // (the switch's value moved off the local's register)
    let mut temps = temps;
    if let Some((rs, to)) = &keep4 {
        for l in body.iter_mut() {
            if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
                let toks = reg_tokens(a);
                if toks.iter().any(|t| rs.contains(&t.2)) {
                    let mut out = String::new();
                    let mut at = 0;
                    for (x, y, r) in toks {
                        out.push_str(&a[at..x]);
                        if rs.contains(&r) {
                            out.push_str(&format!("RW{}", to));
                        } else {
                            out.push_str(&a[x..y]);
                        }
                        at = y;
                    }
                    out.push_str(&a[at..]);
                    *a = out;
                }
            }
        }
        temps.retain(|r| !rs.contains(r));
        temps.push(Reg::W(*to));
    }
    let vars = &vars;
    // each temporary's extent
    let mut span: std::collections::HashMap<Reg, (usize, usize)> = Default::default();
    for (i, l) in body.iter().enumerate() {
        if fixed[i] {
            continue;
        }
        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
            for (_, _, r) in reg_tokens(a) {
                let e = span.entry(r).or_insert((i, i));
                e.1 = i;
            }
        }
    }
    // (word, extent) held
    let mut held: Vec<(u8, (usize, usize))> = vec![];
    // (a temporary's settings in straight code: each its own extent)
    let segments = |r: &Reg| -> Option<Vec<(usize, usize)>> {
        if std::env::var("NOSEG").is_ok() {
            return None;
        }
        // (a byte's word written whole: a setting of the byte too (NOSEGBW))
        let bw: Option<Reg> = match r { Reg::B(n) if std::env::var("NOSEGBW").is_err() => Some(Reg::W(4 + n / 2)), _ => None };
        let wwrite = |i: usize| -> bool {
            let Some(w) = bw else { return false };
            let wn = reg_name(w);
            matches!(&body[i], Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOVEA") && a.starts_with(&format!("{}, ", wn)) && !reg_tokens(&a[wn.len()..]).iter().any(|t| t.2 == w || t.2 == *r))
        };
        let pos: Vec<usize> = (0..body.len()).filter(|&i| !fixed[i] && (wwrite(i) || matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == *r)))).collect();
        let name = reg_name(*r);
        let mut segs: Vec<(usize, usize)> = vec![];
        for &i in &pos {
            let pure_write = wwrite(i) || matches!(&body[i], Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX" | "MOVEA" | "MOVL") && a.starts_with(&format!("{}, ", name)) && !reg_tokens(&a[name.len()..]).iter().any(|t| t.2 == *r));
            match segs.last_mut() {
                Some(s) if !pure_write => s.1 = i,
                _ => segs.push((i, i)),
            }
        }
        let flat = segs.iter().all(|&(a, b)| !body[a..=b].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..))));
        // (a word's settings each read only before any label: branching out
        // leaves nothing to read it again)
        let nolab = std::env::var("NOSEGBR").is_err() && (matches!(r, Reg::W(_)) || std::env::var("NOSEGBRB").is_err()) && segs.len() >= 2 && segs.iter().all(|&(a, b)| !body[a..=b].iter().any(|l| matches!(l, Line::Label(_))));
        if flat || nolab { Some(segs) } else { None }
    };
    // (a long temporary set while a word one moved off a local is held:
    // placed after it)
    let mut defer: std::collections::HashSet<Reg> = Default::default();
    // (only with RL3 to go to)
    if std::env::var("NOLDEFER").is_err() && !vars.contains(&6) && !vars.contains(&7) {
        for (k, r) in temps.iter().enumerate() {
            if matches!(r, Reg::L(_)) && words(*r).iter().all(|w| !vars.contains(w)) {
                let sp = span[r];
                let starts: Vec<usize> = if std::env::var("NOLDEFSEG").is_err() { segments(r).unwrap_or(vec![sp]).iter().map(|x| x.0).collect() } else { vec![sp.0] };
                // (only the last setting's)
                let starts: Vec<usize> = if std::env::var("NOLDEFSEG").is_err() && std::env::var("NOLDEFLAST").is_err() { vec![sp.0, *starts.last().unwrap()] } else { starts };
                let before = if std::env::var("NOLDEFSEG").is_err() && temps[k + 1..].iter().all(|q| !matches!(q, Reg::L(_)) || words(*q).iter().any(|w| vars.contains(w))) { &temps[..] } else { &temps[..k] };
                if before.iter().any(|q| matches!(q, Reg::W(_)) && words(*q).iter().any(|w| vars.contains(w)) && { let s2 = span[q]; starts.iter().any(|&st| s2.0 < st && st <= s2.1) }) {
                    defer.insert(*r);
                }
            }
        }
    }
    // (deferred longs placed after the words)
    if std::env::var("NOLDEFSEG").is_err() && !defer.is_empty() {
        let (a, b): (Vec<Reg>, Vec<Reg>) = temps.iter().partition(|r| !defer.contains(r));
        temps = a.into_iter().chain(b).collect();
    }
    for r in &temps {
        if words(*r).iter().all(|w| !vars.contains(w)) && !defer.contains(r) {
            let segs = if matches!(r, Reg::B(_)) || matches!(r, Reg::W(_)) && std::env::var("NOSEGW").is_err() || matches!(r, Reg::L(_)) && std::env::var("NOLSEGH").is_err() { segments(r) } else { None };
            for w in words(*r) {
                match &segs {
                    Some(v) => v.iter().for_each(|sp| held.push((w, *sp))),
                    None => held.push((w, span[r])),
                }
            }
        }
    }
    let free = |held: &Vec<(u8, (usize, usize))>, w: u8, sp: (usize, usize)| -> bool {
        !vars.contains(&w) && w != 3 && !held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1)
    };
    let mut map = std::collections::HashMap::new();
    let mut lspill: Vec<(Vec<(usize, usize)>, u8)> = vec![];
    // (a word temporary wholly before a local first set in its register,
    // nothing jumping back over it: the register shared)
    let before_var = |r: &Reg| -> bool {
        let Reg::W(w) = r else { return false };
        if std::env::var("SHARE").is_err() {
            return false;
        }
        let Some(&vs) = span.get(&Reg::V(*w)) else { return false };
        let ts = span[r];
        // (only a switch's value: set once, then only read for compares)
        let set_once = matches!(&body[ts.0], Line::Ins(o, a) if o == "MOVW" && *a == format!("RW{}, A", w))
            && body[ts.0 + 1..=ts.1].iter().all(|l| match l {
                Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == *r) => *a == format!("A, RW{}", w),
                _ => true,
            })
            && body[ts.0..=ts.1].iter().filter(|l| matches!(l, Line::Ins(o, _) if o == "CMPW" || o == "CMP")).count() >= 2;
        if !set_once {
            return false;
        }
        if ts.1 >= vs.0 || !matches!(&body[vs.0], Line::Ins(o, a) if o == "MOVW" && a.starts_with(&format!("VW{}, ", w))) {
            return false;
        }
        let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
        !body.iter().enumerate().any(|(j, l)| j > ts.0 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= ts.1 && ti < j)))
    };
    // (a word temporary set afresh several times in straight code: each
    // setting moved on its own)
    let mut posmap: std::collections::HashMap<usize, Vec<(Reg, Reg)>> = Default::default();
    let mut split: std::collections::HashSet<Reg> = Default::default();
    if std::env::var("NOSEG").is_err() {
        for r in &temps {
            let Reg::W(n) = r else { continue };
            if !vars.contains(n) || before_var(r) {
                continue;
            }
            let pos: Vec<usize> = (0..body.len()).filter(|&i| !fixed[i] && matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == *r))).collect();
            let mut segs: Vec<(usize, usize)> = vec![];
            for &i in &pos {
                let pure_write = matches!(&body[i], Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX" | "MOVEA") && a.starts_with(&format!("RW{}, ", n)) && !reg_tokens(&a[4..]).iter().any(|t| t.2 == *r));
                match segs.last_mut() {
                    Some(s) if !pure_write => s.1 = i,
                    _ => segs.push((i, i)),
                }
            }
            let flat = segs.iter().all(|&(a, b)| !body[a..=b].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..))))
                || std::env::var("NOSEGBR").is_err() && segs.iter().all(|&(a, b)| !body[a..=b].iter().any(|l| matches!(l, Line::Label(_))));
            // (settings joined by a jump into one: merged, so that a label
            // reached from outside them finds the register set afresh
            // there (NOSEGLAB))
            let mut flat = flat;
            if !flat && segs.len() >= 2 && std::env::var("NOSEGLAB").is_err() {
                let mm = seg_merge(body, &segs, *r, &format!("RW{}", n));
                if std::env::var("DBGSEGLAB").is_ok() { eprintln!("SEGLAB {:?} {:?} -> {:?}", r, segs, mm); }
                if let Some(m) = mm {
                    segs = m;
                    flat = true;
                }
            }
            if segs.len() < 2 || !flat {
                continue;
            }
            let mut ok = true;
            let mut chosen = vec![];
            if std::env::var("DBGSEG").is_ok() { eprintln!("SEG {:?} {:?} held={:?} vars={:?} temps={:?} at {:?}", r, segs, held, vars, temps, segs.iter().map(|s| body[s.0].clone()).collect::<Vec<_>>()); }
            // (a local's register, the local first set after the setting,
            // nothing jumping back from within the local's extent)
            let seg_unborn = |held: &Vec<(u8, (usize, usize))>, w: u8, sp: (usize, usize)| -> bool {
                if std::env::var("NOSEGUB").is_ok() || w == 0 || !vars.contains(&w) || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                    return false;
                }
                let Some(&vs) = span.get(&Reg::V(w)) else { return false };
                if vs.0 <= sp.1 || !matches!(&body[vs.0], Line::Ins(o, a) if o == "MOVW" && a.starts_with(&format!("VW{}, ", w)) && !a[5..].contains(&format!("VW{}", w))) {
                    return false;
                }
                // (nor one the code's own registers there share: a shift's R0)
                if std::env::var("NOSEGUBSH").is_err() && body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w)))) {
                    return false;
                }
                let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                !body.iter().enumerate().any(|(j, l)| j > vs.0 && j <= vs.1 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= sp.1 && ti < j)))
            };
            // (a local's register past its last mention, it set first by a
            // plain store, no jump back to before its first mention or within it)
            let seg_dead = |held: &Vec<(u8, (usize, usize))>, w: u8, sp: (usize, usize)| -> bool {
                if std::env::var("NOSEGDEAD").is_ok() || w < 4 || !vars.contains(&w) || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                    return false;
                }
                let Some(&vs) = span.get(&Reg::V(w)) else { return false };
                if vs.1 >= sp.0 || !matches!(&body[vs.0], Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX") && a.starts_with(&format!("VW{}, ", w)) && !a[5..].contains(&format!("VW{}", w))) {
                    return false;
                }
                // (nor one the code's own registers there share)
                if body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w)))) {
                    return false;
                }
                let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                !body.iter().enumerate().any(|(j, l)| j > vs.1 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti > vs.0 && ti <= vs.1)))
            };
            // (a local's register where the local is dead: set afresh by
            // a plain store after the setting, the code straight from the
            // setting to it, read nowhere between (NOSEGGAP))
            let seg_gap = |held: &Vec<(u8, (usize, usize))>, w: u8, sp: (usize, usize)| -> bool {
                if std::env::var("NOSEGGAP").is_ok() || w < 4 || !vars.contains(&w) || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                    return false;
                }
                let tok = format!("VW{}", w);
                let mentions = |l: &Line| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == Reg::V(w)));
                let Some(nw) = (sp.0..body.len()).find(|&i| mentions(&body[i])) else { return false };
                if !matches!(&body[nw], Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX") && a.starts_with(&format!("{}, ", tok)) && !a[tok.len()..].contains(&tok)) {
                    return false;
                }
                if body[sp.0..nw].iter().any(|l| matches!(l, Line::Br(..)) || matches!(l, Line::Ins(o, _) if o.starts_with("CALL") || o.starts_with("RET") || o.starts_with("JMP"))) {
                    return false;
                }
                // (nor one the code's own registers there share)
                !body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w))))
            };
            // (a high local's register where the local is not live, by flow)
            let seglv = std::env::var("NOSEGLV").is_err();
            let svl = if seglv { vlive(body) } else { vec![] };
            let seg_lv = |held: &Vec<(u8, (usize, usize))>, w: u8, sp: (usize, usize)| -> bool {
                seglv && w >= 4 && vars.contains(&w) && !held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1)
                    && (sp.0..=sp.1).all(|i| (svl[i].0 | svl[i].1) & (1 << w) == 0)
                    && !body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w))))
                    && !body[sp.1..].iter().take_while(|l| !matches!(l, Line::Dbg(d) if d.contains("._LINE"))).any(|l| matches!(l, Line::Ins(_, a) if a.starts_with(&format!("VL{}, ", w & !1)) || a.starts_with(&format!("VW{}, ", w))))
            };
            for (si, &sp) in segs.iter().enumerate() {
                // (held over a call: RW7, then RW6, which the callee keeps)
                let over_call = std::env::var("NOCALLSEG").is_err() && sp.1 > sp.0 && body[sp.0 + 1..sp.1].iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL")));
                let seqw: &[u8] = if over_call { &[0, 1, 7, 6, 2] } else { &[0, 1, 4, 5, 6, 7, 2] };
                let mut pickw = seqw.iter().find(|w| free(&held, **w, sp) || **w >= 4 && (seg_unborn(&held, **w, sp) || seg_dead(&held, **w, sp) || seg_lv(&held, **w, sp) || seg_gap(&held, **w, sp)));
                // (an address read through for a value kept next in a high
                // local's register: that register (NOSEGINTO))
                if std::env::var("NOSEGINTO").is_err() && !over_call {
                    if let Some(Line::Ins(o, a)) = body.get(sp.1 + 1) {
                        if o == "MOVW" && a.len() == 6 && a.starts_with("VW") && a.ends_with(", A") {
                            let w = a.as_bytes()[2] - b'0';
                            if w >= 4 && w <= 7 && matches!(&body[sp.1], Line::Ins(_, x) if x.starts_with(&format!("A, @RW{}", n))) && seg_gap(&held, w, sp) {
                                pickw = [4u8, 5, 6, 7].iter().find(|x| **x == w);
                            }
                        }
                    }
                }
                // (an address read through: RW7 before RW6, which names ADB)
                if std::env::var("NOD7").is_err() && pickw == Some(&6) && free(&held, 7, sp) && body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains(&format!("@RW{}", n)) && !a.contains(&format!("@RW{}+", n)))) {
                    pickw = Some(&7);
                }
                // (or added to a symbol and read through A just after (NOD7SYM))
                let ra = format!("A, RW{}", n);
                if std::env::var("NOD7").is_err() && std::env::var("NOD7SYM").is_err() && pickw == Some(&6) && free(&held, 7, sp) && (sp.0 + 2..=sp.1).any(|i| matches!(&body[i], Line::Ins(o, a) if o == "ADDW" && *a == ra) && matches!(&body[i - 1], Line::Ins(o, a) if o == "MOVW" && a.starts_with("A, #_")) && matches!(body.get(i + 1), Some(Line::Ins(_, a)) if a.ends_with("@A"))) {
                    pickw = Some(&7);
                }
                // (a value summed into the address set next, read through
                // just after: the address's RW7 already)
                if std::env::var("NOD7PRE").is_err() && pickw == Some(&6) && free(&held, 7, sp) {
                    if let Some(&nx) = segs.get(si + 1) {
                        let between = &body[sp.1 + 1..nx.0];
                        if matches!(&body[sp.1], Line::Ins(o, a) if o == "ADDW" && *a == format!("A, RW{}", n))
                            && !between.iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)) || matches!(l, Line::Ins(_, a) if !reg_tokens(a).is_empty()))
                            && matches!(&body[nx.0], Line::Ins(o, a) if o == "MOVW" && *a == format!("RW{}, A", n))
                            && matches!(body.get(nx.0 + 1), Some(Line::Ins(_, a)) if a.contains(&format!("@RW{}", n)) && !a.contains(&format!("@RW{}+", n)))
                            && free(&held, 7, nx)
                        {
                            pickw = Some(&7);
                        }
                    }
                }
                match pickw {
                    Some(w) => {
                        held.push((*w, sp));
                        chosen.push((sp, Reg::W(*w)));
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            split.insert(*r);
            for (sp, t) in chosen {
                for &i in pos.iter().filter(|&&i| i >= sp.0 && i <= sp.1) {
                    posmap.entry(i).or_default().push((*r, t));
                }
            }
        }
    }
    for r in &temps {
        if split.contains(r) {
            continue;
        }
        if (words(*r).iter().any(|w| vars.contains(w)) || defer.contains(r)) && !before_var(r) {
            let sp = span[r];
            let to = match r {
                // (a temporary within straight code: a scratch register
                // first; one held over a branch or label: as a local)
                Reg::W(_) => {
                    // (RW4 taken only by the code's RL2 set and read within
                    // it, RL3 free there: that RL2 moved to RL3, RW4 taken)
                    if std::env::var("NOW4L3").is_err() && !free(&held, 4, sp) && !vars.contains(&4) && !vars.contains(&5) {
                        let blk: Vec<(u8, (usize, usize))> = held.iter().filter(|(h, s)| (*h == 4 || *h == 5) && s.0 <= sp.1 && sp.0 <= s.1).cloned().collect();
                        let l2 = Reg::L(2);
                        let owned = |s: (usize, usize)| (s.0..=s.1).filter(|&i| matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == l2))).count() > 0
                            && !(s.0..=s.1).any(|i| matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 != l2 && !matches!(t.2, Reg::V(_)) && (words(t.2).contains(&4) || words(t.2).contains(&5)))));
                        let segs: Vec<(usize, usize)> = blk.iter().map(|x| x.1).collect::<std::collections::HashSet<_>>().into_iter().collect();
                        if !blk.is_empty() && temps.contains(&l2) && segs.iter().all(|s| sp.0 < s.0 && s.1 < sp.1 && owned(*s) && free(&held, 6, *s) && free(&held, 7, *s)) {
                            held.retain(|(h, s)| !((*h == 4 || *h == 5) && segs.contains(s)));
                            for s in &segs {
                                held.push((6, *s));
                                held.push((7, *s));
                                for i in s.0..=s.1 {
                                    if matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == l2)) {
                                        posmap.entry(i).or_default().push((l2, Reg::L(3)));
                                    }
                                }
                            }
                        }
                    }
                    let flat = std::env::var("TMP45").is_ok() && !body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)));
                    let seq = if std::env::var("TMPRW2").is_ok() { [0u8, 1, 2, 4, 5, 6, 7] } else { [0u8, 1, 4, 5, 6, 7, 2] };
                    // (a local's register, the local first set after it in
                    // straight code, nothing jumping back over it)
                    let unborn = |w: u8| -> bool {
                        if std::env::var("NOTMPVAR").is_ok() || w == 0 || !vars.contains(&w) || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                            return false;
                        }
                        let Some(&vs) = span.get(&Reg::V(w)) else { return false };
                        if vs.0 <= sp.1 || !matches!(&body[vs.0], Line::Ins(o, a) if (o == "MOVW" || o == "MOVEA" && std::env::var("NOUBMOVEA").is_err()) && a.starts_with(&format!("VW{}, ", w)) && !a[5..].contains(&format!("VW{}", w))) {
                            return false;
                        }
                        // (not a register a byte temporary there shares, nor
                        // a low one with a call before the local is set)
                        if std::env::var("NOTMPVARNC").is_err() && body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w)))) {
                            return false;
                        }
                        if std::env::var("NOTMPVARNC").is_err() && w < 4 && body[sp.1..vs.0].iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
                            return false;
                        }
                        if body[sp.0..vs.0].iter().any(|l| matches!(l, Line::Label(_))) && std::env::var("NOCSBUB").is_ok() || !body[sp.1..vs.0].iter().any(|l| matches!(l, Line::Dbg(d) if d.contains("._LINE"))) {
                            return false;
                        }
                        let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                        // (a jump back from within the local's own extent;
                        // labels between allowed)
                        let (from, to) = if std::env::var("NOCSBUB").is_err() { (vs.0, vs.1) } else { (sp.0, usize::MAX) };
                        !body.iter().enumerate().any(|(j, l)| j > from && j <= to && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= sp.1 && ti < j)))
                    };
                    // (a switch's local register, that local's last read
                    // before it, nothing jumping back into the local's span)
                    let dead = |w: u8| -> bool {
                        if std::env::var("NOVDEAD").is_ok() || !vars.contains(&w) || w < 4 || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                            return false;
                        }
                        let vlast = span.get(&Reg::V(w)).map(|x| *x).or_else(|| if std::env::var("NOLSEGDEAD").is_err() { let vl = format!("VL{}", w & !1); body.iter().rposition(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&vl))).map(|i| (i, i)) } else { None });
                        let Some(vs) = vlast else { return false };
                        if vs.1 >= sp.0 {
                            return false;
                        }
                        let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                        let vw = format!("VW{}", w);
                        let set_first = |ti: usize| -> bool {
                            std::env::var("NODEADSET").is_err() && body[ti..].iter().find_map(|l| match l {
                                Line::Ins(o, a) if a.contains(&vw) => Some(matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX" | "MOVEA") && a.starts_with(&format!("{}, ", vw)) && !a[vw.len()..].contains(&vw)),
                                Line::Br(_, a, _) if a.contains(&vw) => Some(false),
                                Line::Label(_) | Line::Br(..) => Some(false),
                                _ => None,
                            }).unwrap_or(false)
                        };
                        !body.iter().enumerate().any(|(j, l)| j > vs.1 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= vs.1 && !set_first(ti + 1))))
                    };
                    let mut seq2 = if flat { [4u8, 5, 0, 1, 2, 6, 7] } else { seq };
                    // (held over a call: RW7, then RW6, never RW4/RW5)
                    if std::env::var("NOCALLSEG").is_err() && sp.1 > sp.0 + 1 && body[sp.0 + 1..sp.1].iter().any(|l| matches!(l, Line::Ins(o, _) if o.starts_with("CALL"))) {
                        seq2 = [0u8, 1, 7, 6, 2, 7, 7];
                    }
                    // (of locals dead before it: the last to die first)
                    // (the code's own uses before it counted too (NODEADLASTH))
                    let dl_end = |w: u8| -> usize {
                        let v = span.get(&Reg::V(w)).map_or(0, |s| s.1);
                        if std::env::var("NODEADLASTH").is_ok() { return v; }
                        held.iter().filter(|(h, x)| *h == w && x.1 < sp.0).map(|(_, x)| x.1).max().unwrap_or(0).max(v)
                    };
                    if std::env::var("NODEADLAST").is_err() && dead(4) && dead(5) && dl_end(5) > dl_end(4) {
                        let a = seq2.iter().position(|&x| x == 4).unwrap();
                        let b = seq2.iter().position(|&x| x == 5).unwrap();
                        seq2.swap(a, b);
                    }
                    // (RW4 not to be had: RW1's local's register after its
                    // last read before RW5)
                    let dlow = |w: u8| -> bool {
                        if std::env::var("NODEADLOW").is_ok() || w >= 4 || w == 0 || !vars.contains(&w) || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                            return false;
                        }
                        // (not a pair of kept compared values')
                        if std::env::var("NODLOWCV").is_err() && CV_REGS.with(|m| m.borrow().contains(&w)) {
                            return false;
                        }
                        let Some(&vs) = span.get(&Reg::V(w)) else { return false };
                        // (no jump back from past it into the local's span)
                        if std::env::var("NODLOWLOOP").is_err() {
                            let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                            if body.iter().enumerate().any(|(j, l)| j > sp.0 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= vs.1 && ti >= vs.0))) {
                                return false;
                            }
                        }
                        vs.1 < sp.0
                    };
                    let r4 = free(&held, 4, sp) || unborn(4) || dead(4);
                    let mut pick = seq2.iter().find(|w| free(&held, **w, sp) || unborn(**w) || dead(**w)).map(|w| Reg::W(*w));
                    // (an address read through for a value kept next in a
                    // high local's register, dead till then: that register
                    // (NOSEGINTO))
                    if std::env::var("NOSEGINTO").is_err() {
                        let Reg::W(n) = r else { unreachable!() };
                        if let (Some(Line::Ins(o, a)), Line::Ins(_, x)) = (body.get(sp.1 + 1), &body[sp.1]) {
                            if o == "MOVW" && a.len() == 6 && a.starts_with("VW") && a.ends_with(", A") && x.starts_with(&format!("A, @RW{}", n)) {
                                let w = a.as_bytes()[2] - b'0';
                                let vw = format!("VW{}", w);
                                if (4..=7).contains(&w) && vars.contains(&w) && !held.iter().any(|(h, s2)| *h == w && s2.0 <= sp.1 && sp.0 <= s2.1)
                                    && !body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)) || matches!(l, Line::Ins(o2, y) if y.contains(&vw) || o2.starts_with("CALL")))
                                    && !body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, y) if reg_tokens(y).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w))))
                                {
                                    pick = Some(Reg::W(w));
                                }
                            }
                        }
                    }
                    // (an address read through: RW7 before RW6, which names ADB)
                    if std::env::var("NOD7").is_err() && pick == Some(Reg::W(6)) && (free(&held, 7, sp) || unborn(7) || dead(7)) {
                        let Reg::W(n) = r else { unreachable!() };
                        if body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains(&format!("@RW{}", n)) && !a.contains(&format!("@RW{}+", n)))) {
                            pick = Some(Reg::W(7));
                        }
                        // (or added to a symbol and read through A just after (NOD7SYM))
                        let ra = format!("A, RW{}", n);
                        if std::env::var("NOD7SYM").is_err() && (sp.0 + 2..=sp.1).any(|i| matches!(&body[i], Line::Ins(o, a) if o == "ADDW" && *a == ra) && matches!(&body[i - 1], Line::Ins(o, a) if o == "MOVW" && a.starts_with("A, #_")) && matches!(body.get(i + 1), Some(Line::Ins(_, a)) if a.ends_with("@A"))) {
                            pick = Some(Reg::W(7));
                        }
                    }
                    // (a shift by R0 within it: RW7 before RW6)
                    if std::env::var("NOR0W7").is_err() && pick == Some(Reg::W(6)) && (free(&held, 7, sp) || unborn(7) || dead(7)) && body[sp.0..=sp.1].iter().any(|l| matches!(l, Line::Ins(o, a) if (o.starts_with("LS") || o.starts_with("AS")) && a.ends_with(", R0"))) {
                        pick = Some(Reg::W(7));
                    }
                    if std::env::var("DBGSEG").is_ok() { eprintln!("WPICK {:?} {:?} {:?} held={:?} at {:?} seq2={:?} d4={} d5={} e4={} e5={} v4={:?} v5={:?}", r, sp, pick, held, &body[sp.0], seq2, dead(4), dead(5), dl_end(4), dl_end(5), span.get(&Reg::V(4)), span.get(&Reg::V(5))); }
                    if !r4 && matches!(pick, Some(Reg::W(x)) if x >= 5) && dlow(1) { Some(Reg::W(1)) } else { pick }
                }
                Reg::L(_) => {
                    let segs = if std::env::var("NOSEGW").is_err() { segments(r).unwrap_or(vec![sp]) } else { vec![sp] };
                    // (set afresh in each statement of straight code: each
                    // setting given the first long free there)
                    let flat = segs.iter().all(|&(a, b)| !body[a..=b].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..))));
                    // (a local's register, that local dead before it,
                    // nothing jumping back into its span)
                    let ldead = |w: u8, sp: (usize, usize)| -> bool {
                        if std::env::var("NOLDEAD").is_ok() || !vars.contains(&w) || w < 4 || held.iter().any(|(h, s)| *h == w && s.0 <= sp.1 && sp.0 <= s.1) {
                            return false;
                        }
                        let Some(&vs) = span.get(&Reg::V(w)) else { return false };
                        if vs.1 >= sp.0 {
                            return false;
                        }
                        let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                        // (a jump back to where the local is set afresh
                        // before any read: not live there)
                        let vw = format!("VW{}", w);
                        let set_first = |ti: usize| -> bool {
                            body[ti..].iter().find_map(|l| match l {
                                Line::Ins(o, a) if a.contains(&vw) => Some(matches!(o.as_str(), "MOVW" | "MOV" | "MOVN" | "MOVX" | "MOVEA") && a.starts_with(&format!("{}, ", vw)) && !a[vw.len()..].contains(&vw)),
                                Line::Br(_, a, _) if a.contains(&vw) => Some(false),
                                Line::Label(_) | Line::Br(..) => Some(false),
                                _ => None,
                            }).unwrap_or(false)
                        };
                        !body.iter().enumerate().any(|(j, l)| j > vs.1 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= vs.1 && !set_first(ti + 1))))
                    };
                    let lsd = std::env::var("NOLSEGDEAD").is_err();
                    // (a long local's pair, its last read before the setting,
                    // nothing jumping back over it)
                    let ldl = |w: u8, s: (usize, usize)| -> bool {
                        let vl = format!("VL{}", w & !1);
                        let Some(last) = body.iter().rposition(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&vl))) else { return false };
                        if last >= s.0 || held.iter().any(|(h, x)| *h == w && x.0 <= s.1 && s.0 <= x.1) {
                            return false;
                        }
                        // (nor its word set as a word local later in the same statement (NOLDLSTMT))
                        if std::env::var("NOLDLSTMT").is_err() && body[s.1..].iter().take_while(|l| !matches!(l, Line::Dbg(d) if d.contains("._LINE"))).any(|l| matches!(l, Line::Ins(_, a) if a.starts_with(&format!("VW{}, ", w)))) {
                            return false;
                        }
                        let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                        !body.iter().enumerate().any(|(j, l)| j > last && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= last)))
                    };
                    // (a long local's pair first set past the setting,
                    // nothing jumping back over it: free there (NOLSEGUB))
                    let lsub = std::env::var("NOLSEGUB").is_err();
                    let vl = if lsub { vlive(body) } else { vec![] };
                    // (RL0 too, held by a long local alone (NOLUB0))
                    let lub0 = std::env::var("NOLUB0").is_err() && body.iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains("VL0"))) && !body.iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains("VW0") || a.contains("VW1")));
                    let lub = |hl: &Vec<(u8, (usize, usize))>, w: u8, s: (usize, usize)| -> bool {
                        (w >= 4 || lub0 && w <= 1) && vars.contains(&w) && !hl.iter().any(|(h, x)| *h == w && x.0 <= s.1 && s.0 <= x.1)
                            && (s.0..=s.1).all(|i| (vl[i].0 | vl[i].1) & (1 << w) == 0)
                            // (nor one set later in the same statement)
                            && !body[s.1..].iter().take_while(|l| !matches!(l, Line::Dbg(d) if d.contains("._LINE"))).any(|l| matches!(l, Line::Ins(_, a) if a.starts_with(&format!("VL{}, ", w & !1)) || a.starts_with(&format!("VW{}, ", w))))
                    };
                    // (not a local's word the code's own registers there
                    // share: a shift's R0)
                    let lsh = |w: u8, s: (usize, usize)| -> bool {
                        std::env::var("NOLSEGSH").is_err() && vars.contains(&w) && body[s.0..=s.1].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| !matches!(t.2, Reg::V(_)) && t.2 != *r && words(t.2).contains(&w))))
                    };
                    if std::env::var("DBGLSEG").is_ok() { eprintln!("LSEG {:?} flat={} segs={:?} vars={:?}", r, flat, segs, vars); }
                    if segs.len() > 1 && flat && std::env::var("NOLSEG").is_err() {
                        let mut chosen = vec![];
                        let mut hl = held.clone();
                        for s in &segs {
                            match [0u8, 2, 3].iter().find(|l| !lsh(2 * **l, *s) && !lsh(2 * **l + 1, *s) && (free(&hl, 2 * **l, *s) || lsd && ldl(2 * **l, *s) || lsub && lub(&hl, 2 * **l, *s)) && (free(&hl, 2 * **l + 1, *s) || lsd && ldl(2 * **l + 1, *s) || lsub && lub(&hl, 2 * **l + 1, *s))) {
                                Some(l) => {
                                    hl.push((2 * *l, *s));
                                    hl.push((2 * *l + 1, *s));
                                    chosen.push((*s, Reg::L(*l)));
                                }
                                None => break,
                            }
                        }
                        if std::env::var("DBGLSEG").is_ok() { eprintln!("LCHOSEN {:?}", chosen); }
                        if chosen.len() == segs.len() && chosen.iter().any(|c| c.1 != chosen[0].1) {
                            held = hl;
                            split.insert(*r);
                            let pos: Vec<usize> = (0..body.len()).filter(|&i| !fixed[i] && matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == *r))).collect();
                            for (sp, t) in chosen {
                                for &i in pos.iter().filter(|&&i| i >= sp.0 && i <= sp.1) {
                                    posmap.entry(i).or_default().push((*r, t));
                                }
                            }
                            continue;
                        }
                    }
                    // (a long local's pair first set after it, nothing
                    // jumping back over)
                    let lunborn = |w: u8, s: (usize, usize)| -> bool {
                        if std::env::var("NOLUNBORN").is_ok() || !vars.contains(&w) || held.iter().any(|(h, x)| *h == w && x.0 <= s.1 && s.0 <= x.1) {
                            return false;
                        }
                        let vl = format!("VL{}", w & !1);
                        let vw = format!("VW{}", w);
                        let Some(first) = body.iter().position(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&vl) || a.contains(&vw))) else { return false };
                        if first <= s.1 || !matches!(&body[first], Line::Ins(o, a) if o == "MOVL" && a.starts_with(&format!("{}, ", vl))) {
                            return false;
                        }
                        let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
                        !body.iter().enumerate().any(|(j, l)| j > s.0 && matches!(l, Line::Br(_, _, t) if labels.get(t.as_str()).map_or(false, |&ti| ti <= s.1 && ti < j)))
                    };
                    let ok = |w: u8, s: (usize, usize)| !lsh(w, s) && (free(&held, w, s) || ldead(w, s) || lunborn(w, s) || !vars.contains(&w) && w != 3 && !held.iter().any(|(h, x)| *h == w && x.0 <= s.1 && s.0 <= x.1));
                    let t = [0u8, 2, 3].iter().find(|l| segs.iter().all(|s| ok(2 * **l, *s) && ok(2 * **l + 1, *s))).map(|l| Reg::L(*l));
                    // (no pair free: one taken over, the words it holds
                    // saved in the frame about it (NOLSPILL))
                    if t.is_none() && std::env::var("NOLSPILL").is_err() {
                        let inner_var = |l: u8| segs.iter().any(|s| body[s.0..=s.1].iter().any(|x| matches!(x, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| matches!(t.2, Reg::V(_)) && (words(t.2).contains(&(2 * l)) || words(t.2).contains(&(2 * l + 1)))) || a.contains(&format!("VL{}", 2 * l)))));
                        let inner_var1 = |l: u8, s: (usize, usize)| body[s.0..=s.1].iter().any(|x| matches!(x, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| matches!(t.2, Reg::V(_)) && (words(t.2).contains(&(2 * l)) || words(t.2).contains(&(2 * l + 1)))) || a.contains(&format!("VL{}", 2 * l))));
                        // (nor one a temporary already placed is used in
                        // there, but for a plain setting from A)
                        let inner_tmp = |l: u8, s: (usize, usize)| (s.0..=s.1).any(|i| match &body[i] {
                            Line::Ins(o, a) | Line::Br(o, a, _) => reg_tokens(a).iter().any(|t| {
                                if t.2 == *r || matches!(t.2, Reg::V(_)) { return false; }
                                let fin = posmap.get(&i).and_then(|v| v.iter().find(|x| x.0 == t.2).map(|x| x.1)).or_else(|| map.get(&t.2).copied()).or_else(|| if words(t.2).iter().all(|w| !vars.contains(w)) { Some(t.2) } else { None });
                                let Some(fr) = fin else { return false };
                                let hit = words(fr).iter().any(|w| *w == 2 * l || *w == 2 * l + 1);
                                hit && !(o == "MOVW" && t.0 == 0 && a[t.1..] == *", A")
                            }),
                            _ => false,
                        });
                        let spill_pair = |s: (usize, usize)| [2u8, 3, 0].into_iter().filter(|l| !inner_var1(*l, s) && !inner_tmp(*l, s)).min_by_key(|l| [2 * *l, 2 * *l + 1].iter().filter(|w| vars.contains(w)).count());
                        // (settings in straight code: each the first pair free
                        // there, the others taken over (NOLSPILLSEG))
                        if segs.len() > 1 && flat && std::env::var("NOLSPILLSEG").is_err() {
                            let mut hl = held.clone();
                            let mut chosen: Vec<((usize, usize), u8, bool)> = vec![];
                            for s in &segs {
                                let pf = |hl: &Vec<(u8, (usize, usize))>, w: u8| free(hl, w, *s) || lsd && ldl(w, *s) || lsub && lub(hl, w, *s);
                                match [0u8, 2, 3].into_iter().find(|l| pf(&hl, 2 * l) && pf(&hl, 2 * l + 1)) {
                                    Some(l) => chosen.push((*s, l, false)),
                                    None => match spill_pair(*s) { Some(l) => chosen.push((*s, l, true)), None => break },
                                }
                                let l = chosen.last().unwrap().1;
                                hl.push((2 * l, *s));
                                hl.push((2 * l + 1, *s));
                            }
                            if chosen.len() == segs.len() {
                                held = hl;
                                split.insert(*r);
                                let pos: Vec<usize> = (0..body.len()).filter(|&i| !fixed[i] && matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| t.2 == *r))).collect();
                                for (sp, l, sv) in chosen {
                                    for &i in pos.iter().filter(|&&i| i >= sp.0 && i <= sp.1) {
                                        posmap.entry(i).or_default().push((*r, Reg::L(l)));
                                    }
                                    if sv {
                                        lspill.push((vec![sp], l));
                                    }
                                }
                                continue;
                            }
                        }
                        if let Some(&p) = [2u8, 3, 0].iter().filter(|l| !inner_var(**l) && segs.iter().all(|s| !inner_tmp(**l, *s))).min_by_key(|l| [2 * **l, 2 * **l + 1].iter().filter(|w| vars.contains(w)).count()) {
                            lspill.push((segs.clone(), p));
                            for w in [2 * p, 2 * p + 1] {
                                for s in &segs {
                                    held.push((w, *s));
                                }
                            }
                            map.insert(*r, Reg::L(p));
                            continue;
                        }
                    }
                    if let (Some(t), true) = (t, segs.len() > 1) {
                        for w in words(t) {
                            for s in &segs {
                                held.push((w, *s));
                            }
                        }
                        map.insert(*r, t);
                        continue;
                    }
                    t
                }
                Reg::B(_) | Reg::V(_) => None,
            };
            // (a word temporary nothing above could place: a register no
            // local is live in by flow, wherever the temporary is, and
            // nothing else there touches; left as it was it would share a
            // live register (NOWLV))
            let mut to = to;
            if to.is_none() && matches!(r, Reg::W(_)) && !map.contains_key(r) && std::env::var("NOWLV").is_err() {
                let lvv = vlive(body);
                let occ = tlive(body, &fixed, *r);
                let pts: Vec<usize> = (0..body.len()).filter(|&i| occ[i]).collect();
                let okw = |w: u8| -> bool {
                    w != 3 && pts.iter().all(|&i| {
                        !held.iter().any(|(h, x)| *h == w && x.0 <= i && i <= x.1)
                            && (lvv[i].0 | lvv[i].1) & (1 << w) == 0
                            && !matches!(&body[i], Line::Ins(o, _) if (w == 4 || w == 5) && o.starts_with("CALL"))
                            && !matches!(&body[i], Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&format!("VL{}", w & !1)) || reg_tokens(a).iter().any(|t| t.2 != *r && match t.2 { Reg::V(v) => v == w, x => words(x).contains(&w) }))
                    })
                };
                if std::env::var("DBGWLV").is_ok() { for &i in &pts { eprintln!("WLV {:?} {} {:?} lv={:?} held={:?}", r, i, body[i], lvv[i], held.iter().filter(|(_, x)| x.0 <= i && i <= x.1).collect::<Vec<_>>()); } }
                if let Some(&w) = [4u8, 5, 0, 1, 2, 6, 7].iter().find(|&&w| okw(w)) {
                    for &i in &pts {
                        held.push((w, (i, i)));
                    }
                    map.insert(*r, Reg::W(w));
                    continue;
                }
            }
            if let Some(t) = to {
                for w in words(t) {
                    held.push((w, sp));
                }
                map.insert(*r, t);
            } else if *r == Reg::W(1) && vars.contains(&1) && !map.contains_key(r) && PRIXK_FAIL.with(|c| c.get().is_none()) {
                // (a second scratch summed for a read less a constant with
                // no register for it: that site made the old way)
                let sites = prixk_sites(body);
                if let Some(k) = sites.iter().rposition(|&i| i >= sp.0 && i <= sp.1) {
                    PRIXK_FAIL.with(|c| c.set(Some(k as u32)));
                } else if !sites.is_empty() {
                    PRIXK_FAIL.with(|c| c.set(Some(u32::MAX)));
                }
            } else if std::env::var("DBGNONE").is_ok() && !matches!(r, Reg::B(_) | Reg::V(_)) && !map.contains_key(r) {
                eprintln!("NONE {:?} vars={:?}", r, vars);
            }
        }
    }
    if std::env::var("DBGT").is_ok() {
        eprintln!("temps {:?} vars {:?} map {:?} first {:?} held {:?} span {:?}", temps, vars, map, body.iter().find(|l| matches!(l, Line::Ins(..))), held, span);
    }
    for v in vars {
        map.insert(Reg::V(*v), Reg::W(*v));
    }
    let mut used: std::collections::BTreeSet<u8> = Default::default();
    for (i, l) in body.iter_mut().enumerate() {
        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
            let vlate = std::env::var("NOVLLATE").is_err();
            let vl = |a: &mut String| for n in [0u8, 2, 4, 6] {
                let t = format!("VL{}", n);
                if a.contains(&t) {
                    *a = a.replace(&t, &format!("RL{}", n / 2));
                }
            };
            if !vlate {
                vl(a);
            }
            if !fixed[i] {
                if let Some(ov) = posmap.get(&i) {
                    let mut m2 = map.clone();
                    for (f, t) in ov {
                        m2.insert(*f, *t);
                    }
                    *a = rename(a, &m2);
                } else {
                    *a = rename(a, &map);
                }
            } else if std::env::var("NOFIXV").is_err() && reg_tokens(a).iter().any(|t| matches!(t.2, Reg::V(_))) {
                // (a local's register in a block copy: still named)
                let mv: std::collections::HashMap<Reg, Reg> = map.iter().filter(|(f, _)| matches!(f, Reg::V(_))).map(|(f, t)| (*f, *t)).collect();
                *a = rename(a, &mv);
            }
            if vlate {
                vl(a);
            }
            for (_, _, r) in reg_tokens(a) {
                used.extend(words(r));
            }
        }
        // (a local's symbol: its register's final name)
        if let Line::Dbg(d) = l {
            if let Some(i) = d.find("R, \"VW") {
                let n = d.as_bytes()[i + 6] - b'0';
                let n = vmap.get(&n).copied().unwrap_or(n);
                *d = format!("{}R, \"RW{}{}", &d[..i], n, &d[i + 7..]);
            }
        }
    }
    // (a temporary sent to RW6 over a short one in RW4 nested in it, RW7
    // saved anyway: it takes RW4 and the short one RW7)
    if std::env::var("NOSWAP47").is_err() && !vars.contains(&6) && !vars.contains(&7) && !vars.contains(&4) {
        let ment = |l: &Line, w: u8| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if reg_tokens(a).iter().any(|t| words(t.2).contains(&w)));
        let def = |l: &Line, w: u8| matches!(l, Line::Ins(o, a) if matches!(o.as_str(), "MOVW" | "MOVEA") && a.starts_with(&format!("RW{}, ", w)) && !a[5..].contains(&format!("RW{}", w)));
        let m6: Vec<usize> = (0..body.len()).filter(|&i| ment(&body[i], 6)).collect();
        if let (Some(&s0), Some(&e0)) = (m6.first(), m6.last()) {
            let flat = !body[s0..=e0].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)) || matches!(l, Line::Ins(o, _) if o.starts_with("CALL")));
            let m4: Vec<usize> = (s0..=e0).filter(|&i| ment(&body[i], 4)).collect();
            let r7_else = (0..body.len()).any(|i| (i < s0 || i > e0) && ment(&body[i], 7));
            let r7_in = (s0..=e0).any(|i| ment(&body[i], 7));
            if flat && def(&body[s0], 6) && !m4.is_empty() && r7_else && !r7_in {
                let (s2, e2) = (m4[0], *m4.last().unwrap());
                let after4 = (e0 + 1..body.len()).find(|&i| ment(&body[i], 4));
                let after7 = (e0 + 1..body.len()).find(|&i| ment(&body[i], 7));
                let before7_read = (0..s0).rev().find(|&i| ment(&body[i], 7)).map_or(false, |_| after7.map_or(false, |i| !def(&body[i], 7)));
                if s2 > s0 && def(&body[s2], 4) && after4.map_or(true, |i| def(&body[i], 4)) && !before7_read {
                    let mut ma: std::collections::HashMap<Reg, Reg> = Default::default();
                    ma.insert(Reg::W(6), Reg::W(4));
                    let mut mb = ma.clone();
                    mb.insert(Reg::W(4), Reg::W(7));
                    for i in s0..=e0 {
                        if let Line::Ins(_, a) = &mut body[i] {
                            *a = rename(a, if i >= s2 && i <= e2 { &mb } else { &ma });
                        }
                    }
                    used.clear();
                    for l in body.iter() {
                        if let Line::Ins(_, a) | Line::Br(_, a, _) = l {
                            for (_, _, r) in reg_tokens(a) {
                                used.extend(words(r));
                            }
                        }
                    }
                }
            }
        }
    }
    // (a scratch temporary set first in RW5, ones set after it in RW4 while
    // it lives: it takes RW4, they RW5)
    if std::env::var("NOSWAP45").is_err() && !vars.contains(&4) && !vars.contains(&5) {
        swap45(body);
    }
    LSPILL_EXTRA.with(|c| c.set(0));
    if !lspill.is_empty() {
        let extra = lspill_apply(body, &lspill, LSPILL_BASE.with(|c| c.get()));
        LSPILL_EXTRA.with(|c| c.set(extra));
    }
    (used.into_iter().collect(), vmap)
}

/// A store through a kept scaled index in a high register (no 16-bit
/// displacement from it), the value a word read through a kept long row
/// plus a symbol: the element's address formed first into a scratch
/// register, the row then added to the symbol from its own register.
fn hi_row_store(body: &mut Vec<Line>) {
    let hi: std::collections::HashSet<u8> = CSB_HI.with(|m| m.borrow().clone());
    let ins = |l: &Line| -> Option<(String, String)> { if let Line::Ins(o, a) = l { Some((o.clone(), a.clone())) } else { None } };
    let mut i = 0;
    while i + 6 < body.len() {
        let w: Vec<Option<(String, String)>> = (0..7).map(|k| ins(&body[i + k])).collect();
        if w.iter().any(|x| x.is_none()) { i += 1; continue; }
        let w: Vec<(String, String)> = w.into_iter().map(|x| x.unwrap()).collect();
        let vl = if w[0].0 == "MOVL" && w[0].1.starts_with("VL") && w[0].1.ends_with(", A") { Some((w[0].1[..3].to_string(), true)) }
            else if w[0].0 == "MOVL" && w[0].1.starts_with("A, VL") && w[0].1.len() == 6 { Some((w[0].1[3..].to_string(), false)) } else { None };
        let Some((vl, def)) = vl else { i += 1; continue };
        let ry = &w[1].1;
        let ok = w[1].0 == "MOVL" && ry.starts_with("RL") && ry.ends_with(", A")
            && w[2].0 == "MOVL" && w[2].1.starts_with("A, #")
            && w[3].0 == "ADDL" && w[3].1 == format!("A, {}", &ry[..3])
            && w[4].0 == "MOVL" && w[4].1.starts_with("RL") && w[4].1.ends_with(", A")
            && matches!(w[5].0.as_str(), "MOVW" | "MOV") && w[5].1 == format!("A, @{}", &w[4].1[..3])
            && w[6].0 == w[5].0 && w[6].1.starts_with("@VW") && w[6].1.ends_with(", A");
        if !ok { i += 1; continue; }
        let h = w[6].1.as_bytes()[3] - b'0';
        let t = &w[6].1[5..w[6].1.len() - 3];
        if !hi.contains(&h) || w[6].1.as_bytes()[4] != b'+' || !t.starts_with('_') { i += 1; continue; }
        let mut rep: Vec<Line> = vec![];
        let mk = |o: &str, a: String| Line::Ins(o.into(), a);
        if def { rep.push(body[i].clone()); }
        // (a member's offset: kept as the store's displacement (NOHIRSD))
        let (t, dd) = match t.split_once('+').and_then(|(b, d)| d.parse::<i32>().ok().map(|d| (b, d))) {
            Some((b, d)) if std::env::var("NOHIRSD").is_err() && (1..=127).contains(&d) => (b.to_string(), format!("+{}", d)),
            _ => (t.to_string(), String::new()),
        };
        rep.push(mk("MOVW", format!("A, #{}", t)));
        rep.push(mk("ADDW", format!("A, VW{}", h)));
        rep.push(mk("MOVW", "RW4, A".into()));
        rep.push(body[i + 2].clone());
        rep.push(mk("ADDL", format!("A, {}", vl)));
        rep.push(body[i + 4].clone());
        rep.push(body[i + 5].clone());
        rep.push(mk(&w[6].0, format!("@RW4{}, A", dd)));
        let n = rep.len();
        body.splice(i..i + 7, rep);
        i += n;
    }
}

/// A word's value read on some path from `from` before it is set again.
fn word_live_from(body: &[Line], from: usize, w: u8) -> bool {
    let labels: std::collections::HashMap<&str, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
    let mut seen = vec![false; body.len() + 1];
    let mut stack = vec![from];
    while let Some(i) = stack.pop() {
        if i >= body.len() || seen[i] {
            continue;
        }
        seen[i] = true;
        match &body[i] {
            Line::Ins(o, a) => {
                if o.starts_with("RET") || o.starts_with("JMP") {
                    continue;
                }
                if o.starts_with("MOVS") || o.starts_with("SCEQ") || o.starts_with("FILS") {
                    if w == 0 { return true; }
                }
                let ts = reg_tokens(a);
                let hit: Vec<&(usize, usize, Reg)> = ts.iter().filter(|t| words(t.2).contains(&w)).collect();
                if !hit.is_empty() {
                    let pure = matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVN" | "MOVX" | "MOVEA") && hit.len() == 1 && hit[0].0 == 0 && a[hit[0].1..].starts_with(", ") && !a.starts_with('@')
                        && (matches!(hit[0].2, Reg::W(_) | Reg::L(_)) || matches!(hit[0].2, Reg::B(_)) && o == "MOV");
                    if pure {
                        continue;
                    }
                    return true;
                }
                stack.push(i + 1);
            }
            Line::Br(o, a, t) => {
                if reg_tokens(a).iter().any(|x| words(x.2).contains(&w)) {
                    return true;
                }
                if let Some(&ti) = labels.get(t.as_str()) {
                    stack.push(ti);
                }
                if !matches!(o.as_str(), "BRA" | "BRA16" | "JMP" | "JMPP") {
                    stack.push(i + 1);
                }
            }
            _ => stack.push(i + 1),
        }
    }
    false
}

/// A long temporary given a pair other values hold: each word that holds a
/// value read after the run saved in the frame where it is made (a plain
/// setting from A inside the run: stored straight there) or just before
/// the run, and read back before its next read (or just after the run).
/// Returns the frame bytes added.
fn lspill_apply(body: &mut Vec<Line>, reqs: &[(Vec<(usize, usize)>, u8)], base: i32) -> i32 {
    let mut pairs: Vec<u8> = reqs.iter().map(|r| r.1).collect();
    pairs.sort();
    pairs.dedup();
    let mut slot_used = vec![false; pairs.len()];
    // (inserts: position, line; replacements: position, text)
    let mut ins: Vec<(usize, Line)> = vec![];
    let mut rep: Vec<(usize, String)> = vec![];
    let ment = |l: &Line, w: u8| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| words(t.2).contains(&w)));
    let straight_end = |l: &Line| matches!(l, Line::Label(_) | Line::Br(..)) || matches!(l, Line::Ins(o, _) if o.starts_with("CALL") || o.starts_with("RET"));
    for (slot, p) in pairs.iter().enumerate() {
        let p = *p;
        // (adjacent settings: one run)
        let mut ss: Vec<(usize, usize)> = reqs.iter().filter(|r| r.1 == p).flat_map(|r| r.0.iter().copied()).collect();
        ss.sort();
        let mut runs: Vec<(usize, usize)> = vec![];
        for s in ss {
            match runs.last_mut() {
                Some(r) if !body[r.1 + 1..s.0].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)) || ment(l, 2 * p) || ment(l, 2 * p + 1)) => r.1 = s.1,
                _ => runs.push(s),
            }
        }
        let pl = Reg::L(p);
        for w in [2 * p, 2 * p + 1] {
            let off = -(base + 4 * (slot as i32 + 1) - 2 * (w as i32 - 2 * p as i32));
            let mem = format!("@RW3+{}", off);
            // (the value only in the slot since the last run)
            let mut in_slot = false;
            for (ri, &(a, b)) in runs.iter().enumerate() {
                let inner: Vec<usize> = (a..=b).filter(|&i| matches!(&body[i], Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| t.2 != pl && words(t.2).contains(&w)))).collect();
                let made_in = match inner.as_slice() {
                    [] => None,
                    [i] if matches!(&body[*i], Line::Ins(o, x) if o == "MOVW" && *x == format!("RW{}, A", w)) => Some(*i),
                    _ => {
                        eprintln!("warning: long spill: RW{} used within the run at {}", w, a);
                        in_slot = false;
                        continue;
                    }
                };
                if !word_live_from(body, b + 1, w) {
                    in_slot = false;
                    continue;
                }
                slot_used[slot] = true;
                if made_in.is_some() || !in_slot {
                    // (set from A in straight code before the run and not
                    // read since: stored straight to the frame there
                    // (NOLSPILLDEF))
                    let made = made_in.or_else(|| {
                        if std::env::var("NOLSPILLDEF").is_ok() { return None; }
                        let mut k = a;
                        while k > 0 {
                            k -= 1;
                            if straight_end(&body[k]) { return None; }
                            if ment(&body[k], w) {
                                return if matches!(&body[k], Line::Ins(o, x) if o == "MOVW" && *x == format!("RW{}, A", w)) { Some(k) } else { None };
                            }
                        }
                        None
                    });
                    match made {
                        Some(i) => rep.push((i, format!("{}, A", mem))),
                        None => ins.push((a, Line::Ins("MOVW".into(), format!("{}, RW{}", mem, w)))),
                    }
                }
                in_slot = true;
                // (its next read in straight code)
                let mut j = None;
                let mut k = b + 1;
                while k < body.len() {
                    if straight_end(&body[k]) { break; }
                    if ment(&body[k], w) { j = Some(k); break; }
                    k += 1;
                }
                let next = runs.get(ri + 1).map(|r| r.0);
                // (none before the next run: left in the slot)
                if let (Some(jj), Some(n)) = (j, next) {
                    if jj > n { continue; }
                }
                if j.is_none() && next.is_some() && !body[b + 1..next.unwrap()].iter().any(|l| straight_end(l)) {
                    continue;
                }
                // (a plain read, the last or the next run before another:
                // from the slot (NOLSPILLMEM))
                if let Some(jj) = j {
                    let rw = format!("RW{}", w);
                    let plain = matches!(&body[jj], Line::Ins(o, x) if matches!(o.as_str(), "MOVW" | "ADDW" | "SUBW" | "CMPW" | "ANDW" | "ORW" | "XORW") && *x == format!("A, {}", rw));
                    let again = (jj + 1..body.len()).take_while(|&q| !straight_end(&body[q]) && next.map_or(true, |n| q < n)).any(|q| ment(&body[q], w));
                    let last = !word_live_from(body, jj + 1, w);
                    if std::env::var("NOLSPILLMEM").is_err() && plain && (last || next.map_or(false, |n| jj < n && !again)) {
                        if let Line::Ins(_, x) = &body[jj] { rep.push((jj, x.replace(&rw, &mem))); }
                        continue;
                    }
                }
                in_slot = false;
                let at = j.unwrap_or(b + 1);
                ins.push((at, Line::Ins("MOVW".into(), format!("RW{}, {}", w, mem))));
                // (the value read back: its last use's symbol not added to it
                // in place, the address made in the pair's other word
                // (NOLSPILLIP))
                if std::env::var("NOLSPILLIP").is_err() && j.is_some() {
                    let t = 2 * p + 1 - (w - 2 * p);
                    let mut k = at;
                    while k + 1 < body.len() {
                        if straight_end(&body[k]) { break; }
                        if let (Line::Ins(o1, x1), Line::Ins(o2, x2)) = (&body[k], &body[k + 1]) {
                            if o1 == "MOVW" && x1.starts_with("A, #_") && o2 == "ADDW" && *x2 == format!("RW{}, A", w) {
                                let rw = format!("RW{}", w);
                                let uses: Vec<usize> = (k + 2..body.len()).take_while(|&q| !matches!(&body[q], Line::Label(_) | Line::Br(..))).filter(|&q| ment(&body[q], w)).collect();
                                let lastu = uses.last().copied();
                                let ok = !uses.is_empty() && uses.iter().all(|&q| matches!(&body[q], Line::Ins(_, x) if reg_tokens(x).iter().filter(|r| words(r.2).contains(&w)).all(|r| r.0 > 0 && &x[r.0 - 1..r.0] == "@" && r.2 == Reg::W(w))))
                                    && lastu.map_or(false, |l| !word_live_from(body, l + 1, w))
                                    && !(k..=lastu.unwrap_or(k)).any(|q| ment(&body[q], t))
                                    && !word_live_from(body, k, t);
                                if ok {
                                    rep.push((k + 1, format!("A, {}", rw)));
                                    ins.push((k + 2, Line::Ins("MOVW".into(), format!("RW{}, A", t))));
                                    for &q in &uses {
                                        if let Line::Ins(_, x) = &body[q] { rep.push((q, x.replace(&format!("@{}", rw), &format!("@RW{}", t)))); }
                                    }
                                }
                                break;
                            }
                        }
                        k += 1;
                    }
                }
            }
        }
    }
    for (i, t) in rep {
        if let Line::Ins(_, a) = &mut body[i] { *a = t; }
    }
    // (later positions first; at one position, in order made)
    ins.sort_by(|x, y| y.0.cmp(&x.0));
    for (i, l) in ins {
        body.insert(i, l);
    }
    // (only the slots used: a pair whose words held nothing live adds none)
    4 * slot_used.iter().filter(|u| **u).count() as i32
}

fn swap45(body: &mut [Line]) {
    // (segments of a word register: set, then read up to its next setting)
    let toks = |l: &Line| -> Vec<Reg> { match l { Line::Ins(_, a) | Line::Br(_, a, _) => reg_tokens(a).into_iter().map(|t| t.2).collect(), _ => vec![] } };
    let segs = |w: u8| -> Vec<(usize, usize, bool)> {
        let mut out: Vec<(usize, usize, bool)> = vec![];
        for (i, l) in body.iter().enumerate() {
            let ts = toks(l);
            if !ts.iter().any(|r| words(*r).contains(&w)) {
                continue;
            }
            let def = match l {
                Line::Ins(o, a) if o.starts_with("MOV") => {
                    let first = reg_tokens(a).first().copied();
                    matches!(first, Some((0, e, r)) if words(r).contains(&w) && a[e..].starts_with(", ") && !reg_tokens(&a[e..]).iter().any(|t| words(t.2).contains(&w)))
                }
                _ => false,
            };
            if def {
                out.push((i, i, true));
            } else if let Some(last) = out.last_mut() {
                last.1 = i;
            } else {
                out.push((i, i, false));
            }
        }
        out
    };
    let s4 = segs(4);
    let s5 = segs(5);
    let flat = |a: usize, b: usize| !body[a..=b].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..)) || matches!(l, Line::Ins(o, _) if o.starts_with("CALL")));
    let mut done: Vec<(usize, usize)> = vec![];
    for &(a, b, d) in &s5 {
        if !d || b == a || !flat(a, b) {
            continue;
        }
        // (a struct argument's address is built in RW5 around the ADDSP)
        if std::env::var("NOSWAP45SP").is_err() && body[a..=b].iter().any(|l| matches!(l, Line::Ins(o, _) if o == "ADDSP")) {
            continue;
        }
        let o: Vec<(usize, usize, bool)> = s4.iter().copied().filter(|&(x, y, _)| x <= b && a <= y).collect();
        if o.is_empty() || o.iter().any(|&(x, y, dd)| x <= a || !dd || !flat(x, y)) {
            continue;
        }
        let lo = a;
        let hi = o.iter().map(|s| s.1).max().unwrap().max(b);
        if s5.iter().any(|&(x, y, _)| (x, y) != (a, b) && x <= hi && lo <= y) || s4.iter().any(|&(x, y, _)| !o.iter().any(|s| (s.0, s.1) == (x, y)) && x <= hi && lo <= y) {
            continue;
        }
        if body[lo..=hi].iter().any(|l| toks(l).iter().any(|r| matches!(r, Reg::L(2) | Reg::B(_)))) || done.iter().any(|&(x, y)| x <= hi && lo <= y) {
            continue;
        }
        if std::env::var("DBGSW45").is_ok() {
            eprintln!("swap45 {}..{} {:?}", lo, hi, body[lo]);
        }
        done.push((lo, hi));
    }
    for (lo, hi) in done {
        let mut m: std::collections::HashMap<Reg, Reg> = Default::default();
        m.insert(Reg::W(4), Reg::W(5));
        m.insert(Reg::W(5), Reg::W(4));
        m.insert(Reg::B(0), Reg::B(2));
        m.insert(Reg::B(1), Reg::B(3));
        m.insert(Reg::B(2), Reg::B(0));
        m.insert(Reg::B(3), Reg::B(1));
        for l in body[lo..=hi].iter_mut() {
            if let Line::Ins(_, x) | Line::Br(_, x, _) = l {
                *x = rename(x, &m);
            }
        }
    }
}

/// @RW4..@RW7 have no 16-bit displacement: an element at a symbol and such
/// a register addressed through A (the symbol, the register added).
pub fn high_index(body: Vec<Line>, used: &mut Vec<u8>, vars: &std::collections::HashSet<u8>) -> Vec<Line> {
    let re = |a: &str| -> Option<(usize, usize, char, String)> {
        // (start, end of the operand, register, symbol and displacement)
        let i = a.find("@RW")?;
        let n = a.as_bytes().get(i + 3).copied()? as char;
        if !('4'..='7').contains(&n) || a.as_bytes().get(i + 4) != Some(&b'+') || a.as_bytes().get(i + 5) != Some(&b'_') {
            return None;
        }
        let end = a[i..].find(',').map_or(a.len(), |e| i + e);
        Some((i, end, n, a[i + 5..end].to_string()))
    };
    let mut out = Vec::with_capacity(body.len());
    // (A set by the next instruction, not read)
    let a_set = |l: Option<&Line>| matches!(l, Some(Line::Ins(o, a)) if matches!(o.as_str(), "MOV" | "MOVW" | "MOVX" | "MOVN" | "MOVL") && a.starts_with("A, ") && !a.contains("@A") && a != "A, A");
    // (A dead after line `j`: plain moves not touching A, then A set (NOHIDEAD))
    let a_dead = |v: &[Line], j: usize| -> bool {
        let reads_a = |a: &str| a.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| matches!(t, "A" | "AH" | "AL"));
        for k in j + 1..v.len() {
            match &v[k] {
                Line::Dbg(_) => continue,
                l @ Line::Ins(o, a) => {
                    if a_set(Some(l)) { return true; }
                    if std::env::var("NOHIDEAD").is_ok() || !matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVN" | "MOVX") || reads_a(a) { return false; }
                }
                _ => return false,
            }
        }
        false
    };
    let v: Vec<Line> = body;
    for j in 0..v.len() {
        let l = v[j].clone();
        if let Line::Ins(o, a) = &l {
            if let Some((i, end, n, sym)) = re(a).filter(|_| o != "MOVEA" || a_dead(&v, j)) {
                let ins = |o: &str, a: String| Line::Ins(o.into(), a);
                if a.starts_with("A, ") && i == 3 && matches!(o.as_str(), "MOV" | "MOVW" | "MOVX") {
                    // (a member's displacement on the symbol: the register
                    // first)
                    if std::env::var("NOHIREGOFF").is_err() && sym.contains('+') {
                        out.push(ins("MOVW", format!("A, RW{}", n)));
                        out.push(ins("ADDW", format!("A, #{}", sym)));
                    } else {
                        out.push(ins("MOVW", format!("A, #{}", sym)));
                        out.push(ins("ADDW", format!("A, RW{}", n)));
                    }
                    out.push(ins(o, "A, @A".into()));
                    continue;
                }
                // (a store, the value just loaded: the address into RW4
                // first, then the value)
                // (RW4's own: in place at its last use, else through a free
                // RW5 (HI4T))
                let ment = |w: u8, l: &Line| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| words(t.2).contains(&w)));
                let t4: Option<u8> = if n == '4' && std::env::var("NOHI4T").is_err() {
                    if !v[j + 1..].iter().any(|l| ment(4, l)) { Some(4) }
                    else if {
                        // (RW5 free from the statement's start on, no way back)
                        let st = out.iter().rposition(|x| matches!(x, Line::Dbg(d) if d.contains("._LINE")) || matches!(x, Line::Label(_) | Line::Br(..))).unwrap_or(0);
                        let labels: Vec<&String> = v[..j].iter().filter_map(|l| if let Line::Label(n) = l { Some(n) } else { None }).collect();
                        !out[st..].iter().any(|l| ment(5, l)) && !v[j..].iter().any(|l| ment(5, l)) && !v[j..].iter().any(|l| matches!(l, Line::Br(_, _, t) if labels.contains(&t)))
                    } { Some(5) } else { None }
                } else if n != '4' { Some(4) } else { None };
                if let (true, Some(tr)) = (std::env::var("NOHISTORE").is_err() && matches!(o.as_str(), "MOV" | "MOVW") && i == 0 && &a[end..] == ", A", t4) {
                    let prev_ok = matches!(out.last(), Some(Line::Ins(po, pa)) if matches!(po.as_str(), "MOV" | "MOVW" | "MOVN" | "MOVX") && pa.starts_with("A, ") && !pa.contains(&format!("RW{}", tr)) && !pa[3..].starts_with('A') && !pa.contains("@A"));
                    if prev_ok {
                        let pl = out.pop().unwrap();
                        let off = sym.contains('+');
                        if off {
                            out.push(ins("MOVW", format!("A, RW{}", n)));
                            out.push(ins("ADDW", format!("A, #{}", sym)));
                        } else {
                            out.push(ins("MOVW", format!("A, #{}", sym)));
                            out.push(ins("ADDW", format!("A, RW{}", n)));
                        }
                        out.push(ins("MOVW", format!("RW{}, A", tr)));
                        out.push(pl);
                        out.push(ins(o, format!("@RW{}, A", tr)));
                        if !used.contains(&tr) {
                            used.push(tr);
                        }
                        continue;
                    }
                }
                // (a store of a value made by the statement: the address
                // into a free high register at the statement's start
                // (HISTMP))
                if std::env::var("NOHISTMP").is_err() && matches!(o.as_str(), "MOV" | "MOVW") && i == 0 && &a[end..] == ", A" {
                    let st = out.iter().rposition(|x| matches!(x, Line::Dbg(d) if d.contains("._LINE")) || matches!(x, Line::Label(_) | Line::Br(..)));
                    let ment = |w: u8, l: &Line| matches!(l, Line::Ins(_, x) | Line::Br(_, x, _) if reg_tokens(x).iter().any(|t| words(t.2).contains(&w)));
                    let nx = (j + 1..v.len()).find(|&q| matches!(&v[q], Line::Dbg(d) if d.contains("._LINE")) || matches!(&v[q], Line::Label(_) | Line::Br(..))).unwrap_or(v.len());
                    let t = st.and_then(|st| [7u8, 6].into_iter().find(|&w| !vars.contains(&w) && !out[st..].iter().any(|l| ment(w, l)) && !v[j..nx].iter().any(|l| ment(w, l)) && !matches!(v.get(nx), Some(Line::Label(_) | Line::Br(..)))));
                    if let (Some(st), Some(t)) = (st, t) {
                        // (past the statement's leading settings of
                        // locals)
                        let mut st = st;
                        loop {
                            let Some(e) = (st + 1..out.len()).find(|&q| matches!(&out[q], Line::Ins(o, x) if o == "MOVW" && x.len() == 6 && x.starts_with("RW") && x.ends_with(", A"))) else { break };
                            let Line::Ins(_, x) = &out[e] else { break };
                            let k = x.as_bytes()[2] - b'0';
                            if !vars.contains(&k) || !a_set(out.get(e + 1)) || out[st + 1..e].iter().any(|l| !matches!(l, Line::Ins(o, x) if !x.starts_with('@') && !matches!(o.as_str(), "MOVW" | "MOV") || x.starts_with("A, "))) {
                                break;
                            }
                            st = e;
                        }
                        if (matches!(&out[st], Line::Dbg(_)) || st + 1 < out.len()) && a_set(out.get(st + 1)) {
                            let mut add = vec![];
                            if sym.contains('+') {
                                add.push(ins("MOVW", format!("A, RW{}", n)));
                                add.push(ins("ADDW", format!("A, #{}", sym)));
                            } else {
                                add.push(ins("MOVW", format!("A, #{}", sym)));
                                add.push(ins("ADDW", format!("A, RW{}", n)));
                            }
                            add.push(ins("MOVW", format!("RW{}, A", t)));
                            out.splice(st + 1..st + 1, add);
                            out.push(ins(o, format!("@RW{}, A", t)));
                            if !used.contains(&t) {
                                used.push(t);
                            }
                            continue;
                        }
                    }
                }
                if o == "MOVEA" && a.starts_with("RW") && end == a.len() {
                    out.push(ins("MOVW", format!("A, #{}", sym)));
                    out.push(ins("ADDW", format!("A, RW{}", n)));
                    out.push(ins("MOVW", format!("{}, A", &a[..3])));
                    continue;
                }
            }
        }
        out.push(l);
    }
    out
}

// ------------------------------------------------- common addresses

/// Each subexpression, children first stopping where `f` says so.
/// A comma whose left side is a constant: its right side (and what that
/// leaves constant, folded).
pub fn fold_commas(body: &mut Stmt) {
    fn go(e: &mut Expr) -> bool {
        let mut hit = false;
        match &mut e.kind {
            ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
                hit |= go(a);
                hit |= go(b);
            }
            ExprKind::Cond(a, b, c) => {
                hit |= go(a);
                hit |= go(b);
                hit |= go(c);
            }
            ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => hit |= go(x),
            ExprKind::Call(g, args) => {
                hit |= go(g);
                for a in args {
                    hit |= go(a);
                }
            }
            _ => {}
        }
        if let ExprKind::Comma(a, b) = &e.kind {
            if matches!(a.kind, ExprKind::Const(_)) {
                let (ty, line) = (e.ty.clone(), e.line);
                let mut b = (**b).clone();
                b.ty = ty;
                b.line = line;
                *e = b;
                return true;
            }
        }
        if hit && matches!(e.kind, ExprKind::Bin(..) | ExprKind::Cast(..) | ExprKind::Un(..)) {
            let x = std::mem::replace(e, konst(0, &Ty::int()));
            *e = crate::parse::fold_expr(x);
        }
        hit
    }
    stmt_exprs_mut(body, &mut |e| {
        go(e);
    });
}

/// Optimized: a test of zero (or a null pointer) written first, its
/// operands turned round: tested as the value against zero.
pub fn zero_left(body: &mut Stmt) {
    stmt_exprs_mut(body, &mut |e| {
        walk_mut(e, &mut |x| {
            if let ExprKind::Bin(BinOp::Eq | BinOp::Ne, a, b) = &mut x.kind {
                if const_val(a) == Some(0) && const_val(b).is_none() {
                    std::mem::swap(a, b);
                }
            }
            false
        })
    });
}

pub(crate) fn walk_mut(e: &mut Expr, f: &mut dyn FnMut(&mut Expr) -> bool) {
    if f(e) {
        return;
    }
    match &mut e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            walk_mut(a, f);
            walk_mut(b, f);
        }
        ExprKind::Cond(a, b, c) => {
            walk_mut(a, f);
            walk_mut(b, f);
            walk_mut(c, f);
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => walk_mut(x, f),
        ExprKind::Call(g, args) => {
            walk_mut(g, f);
            args.iter_mut().for_each(|a| walk_mut(a, f));
        }
        ExprKind::Builtin(_, args) => args.iter_mut().for_each(|a| walk_mut(a, f)),
        _ => {}
    }
}

fn stmt_exprs_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Expr)) {
    match s {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => f(e),
        Stmt::Block(v, ..) => v.iter_mut().for_each(|x| stmt_exprs_mut(x, f)),
        Stmt::If(c, a, b, _) => {
            f(c);
            stmt_exprs_mut(a, f);
            if let Some(b) = b {
                stmt_exprs_mut(b, f);
            }
        }
        Stmt::While(c, b, ..) => {
            f(c);
            stmt_exprs_mut(b, f);
        }
        Stmt::DoWhile(b, c, ..) => {
            stmt_exprs_mut(b, f);
            f(c);
        }
        Stmt::For(i, c, st, b, ..) => {
            if let Some(i) = i {
                f(i);
            }
            if let Some(c) = c {
                f(c);
            }
            if let Some(st) = st {
                f(st);
            }
            stmt_exprs_mut(b, f);
        }
        Stmt::Switch(e, b, _) => {
            f(e);
            stmt_exprs_mut(b, f);
        }
        Stmt::Decl(v, _) => {
            if let Some(Init::Expr(e)) = &mut v.borrow_mut().init {
                f(e);
            }
        }
        _ => {}
    }
}

/// A frame array's address as a value (not under a dereference).
fn frame_addr(e: &Expr) -> Option<VKey> {
    if let ExprKind::Addr(x) = &e.kind {
        if let ExprKind::Var(v) = &x.kind {
            let b = v.borrow();
            if matches!(b.storage, Storage::Auto | Storage::Register) && !b.param && b.ty.is_array() {
                return Some(vkey(v));
            }
        }
    }
    None
}

fn value_addrs(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    walk_mut(e, &mut |x| {
        if matches!(x.kind, ExprKind::Deref(_) | ExprKind::Member(..)) {
            // (an element's address: the access itself; only its index)
            if let ExprKind::Deref(p) = &mut x.kind {
                if let ExprKind::Bin(_, a, b) = &mut p.kind {
                    if frame_addr(a).is_some() {
                        value_addrs(b, f);
                        return true;
                    }
                    if frame_addr(b).is_some() {
                        value_addrs(a, f);
                        return true;
                    }
                }
                if frame_addr(p).is_some() {
                    return true;
                }
            }
            return false;
        }
        // (a frame address plus a constant: an address of its own)
        if std::env::var("NOADDRK").is_err() && (OPT_LEVEL.with(|l| l.get()) == 1 || ks("addrk") || std::env::var("NOADDRKALL").is_err()) {
            if let ExprKind::Bin(BinOp::Add, a, b) = &mut x.kind {
                if frame_addr(a).is_some() && const_val(strip_casts(b)).is_some() {
                    return true;
                }
                if frame_addr(a).is_some() && std::env::var("NOADDRX").is_err() && (OPT_LEVEL.with(|l| l.get()) == 1 || ks("addrx") || std::env::var("NOADDRKALL").is_err()) {
                    value_addrs(b, f);
                    return true;
                }
            }
        }
        if frame_addr(x).is_some() {
            f(x);
            return true;
        }
        false
    });
}

/// A frame array's address used twice or more: kept in a new local,
/// set where the first use's statement begins. Returns the new locals.
pub fn cse_addrs(body: &mut Stmt, skip: &std::collections::HashSet<VKey>) -> Vec<VarRef> {
    let mut n: Vec<(VKey, usize, Expr)> = vec![];
    stmt_exprs_mut(body, &mut |e| {
        value_addrs(e, &mut |x| {
            let k = frame_addr(x).unwrap();
            match n.iter_mut().find(|y| y.0 == k) {
                Some(y) => y.1 += 1,
                None => n.push((k, 1, x.clone())),
            }
        })
    });
    let mut out = vec![];
    for (k, c, a) in n {
        if c < 2 || skip.contains(&k) {
            continue;
        }
        let ExprKind::Addr(x) = &a.kind else { continue };
        let ExprKind::Var(av) = &x.kind else { continue };
        let b = av.borrow();
        let t = Var {
            name: ".cse".into(),
            ty: a.ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: b.id,
            used: true,
            label: None,
            line: b.line,
            file: b.file,
            init: None,
            addr_taken: false,
            ord: b.ord,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        };
        drop(b);
        let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(t));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: a.ty.clone(), line: a.line };
        // (kept to go back to: the set may have no statement to go in)
        let saved = body.clone();
        // the uses replaced
        stmt_exprs_mut(body, &mut |e| {
            value_addrs(e, &mut |x| {
                if frame_addr(x) == Some(k) {
                    let line = x.line;
                    *x = tvar.clone();
                    x.line = line;
                }
            })
        });
        // the set ahead of the first use, in its statement
        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(a.clone())), ty: a.ty.clone(), line: a.line };
        // (a case or label after the set's statement: a use reached around the set)
        let lab = std::env::var("NOCSELAB").is_err() && label_after_first(body, vkey(&tv));
        if lab || !insert_first(body, &tv, &set) {
            // (the uses as they were: a temporary never set read nothing)
            *body = saved;
            if std::env::var("OLDCSEFAIL").is_ok() {
                return vec![];
            }
            // (each inner block using it twice: kept there)
            if std::env::var("NOCSENEST").is_err() {
                cse_addrs_nested(body, skip, k, &mut out);
            }
            continue;
        }
        out.push(tv);
    }
    out
}

/// The frame address `k` kept in each inner block using it twice or more.
fn cse_addrs_nested(s: &mut Stmt, skip: &std::collections::HashSet<VKey>, k: VKey, out: &mut Vec<VarRef>) {
    let mut sub = |b: &mut Stmt, out: &mut Vec<VarRef>| {
        let got = cse_addrs_only(b, skip, k);
        if got.is_empty() {
            cse_addrs_nested(b, skip, k, out);
        }
        out.extend(got);
    };
    match s {
        Stmt::Block(v, ..) => {
            for x in v.iter_mut() {
                match x {
                    Stmt::Block(..) => sub(x, out),
                    _ => cse_addrs_nested(x, skip, k, out),
                }
            }
        }
        Stmt::If(_, a, b, _) => {
            sub(a, out);
            if let Some(b) = b {
                sub(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => sub(b, out),
        _ => {}
    }
}

/// cse_addrs for the one address `k`.
fn cse_addrs_only(body: &mut Stmt, skip: &std::collections::HashSet<VKey>, k: VKey) -> Vec<VarRef> {
    if !matches!(body, Stmt::Block(..)) {
        return vec![];
    }
    let mut sk = skip.clone();
    let mut all: Vec<VKey> = vec![];
    stmt_exprs_mut(body, &mut |e| value_addrs(e, &mut |x| all.push(frame_addr(x).unwrap())));
    sk.extend(all.into_iter().filter(|x| *x != k));
    cse_addrs(body, &sk)
}

/// A case, default or label in `s` (outside inner switches).
fn has_label(s: &Stmt) -> bool {
    match s {
        Stmt::Case(..) | Stmt::Default(..) | Stmt::Label(..) => true,
        Stmt::Block(v, ..) => v.iter().any(has_label),
        Stmt::If(_, a, b, _) => has_label(a) || b.as_ref().map_or(false, |b| has_label(b)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => has_label(b),
        _ => false,
    }
}

/// A case, default or label following the statement that first mentions `k`
/// in the block holding it (where insert_first would set it).
fn label_after_first(s: &Stmt, k: VKey) -> bool {
    if let Stmt::Block(v, ..) = s {
        for (i, x) in v.iter().enumerate() {
            let mut hit = false;
            each_expr(x, &mut |e| hit |= mentions(e, k));
            if hit {
                return v[i + 1..].iter().any(has_label) || label_after_first(x, k);
            }
        }
    }
    false
}

/// A label (anywhere, inner switches too), case or default (outside inner
/// switches) in `s`: a place reached around a set ahead of it.
fn has_entry(s: &Stmt, top: bool) -> bool {
    match s {
        Stmt::Label(..) => true,
        Stmt::Case(..) | Stmt::Default(..) => top,
        Stmt::Block(v, ..) => v.iter().any(|x| has_entry(x, top)),
        Stmt::If(_, a, b, _) => has_entry(a, top) || b.as_ref().map_or(false, |b| has_entry(b, top)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => has_entry(b, top),
        Stmt::Switch(_, b, _) => has_entry(b, false),
        _ => false,
    }
}

/// (a set put in `v[i]`: some later statement entered around it)
fn entry_after(v: &[Stmt], i: usize) -> bool {
    std::env::var("NOCSELAB2").is_err() && v[i + 1..].iter().any(|x| has_entry(x, true))
}

/// Whether temporary `tk` is set when `e` ends true and when it ends
/// false, given `s` set already on entry; `bad` marks a read of it on
/// some path where unset. (An assignment's sides: each counted from the
/// state on entry.)
pub(crate) fn set_flow(e: &Expr, tk: VKey, s: bool, bad: &mut bool) -> (bool, bool) {
    let both = |x: (bool, bool)| x.0 && x.1;
    match &e.kind {
        ExprKind::Var(v) if vkey(v) == tk => {
            *bad |= !s;
            (s, s)
        }
        ExprKind::Assign(op, l, r) => {
            let is_t = matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == tk);
            if !is_t || op.is_some() {
                let a = both(set_flow(l, tk, s, bad));
                let b = both(set_flow(r, tk, s, bad));
                let o = a || b;
                return (o, o);
            }
            let _ = set_flow(r, tk, s, bad);
            (true, true)
        }
        ExprKind::Bin(BinOp::LAnd, a, b) => {
            let (at, af) = set_flow(a, tk, s, bad);
            let (bt, bf) = set_flow(b, tk, at, bad);
            (bt, af && bf)
        }
        ExprKind::Bin(BinOp::LOr, a, b) => {
            let (at, af) = set_flow(a, tk, s, bad);
            let (bt, bf) = set_flow(b, tk, af, bad);
            (at && bt, bf)
        }
        ExprKind::Un(UnOp::LNot, a) => {
            let (t, f) = set_flow(a, tk, s, bad);
            (f, t)
        }
        ExprKind::Cond(c, x, y) => {
            let (ct, cf) = set_flow(c, tk, s, bad);
            let (xt, xf) = set_flow(x, tk, ct, bad);
            let (yt, yf) = set_flow(y, tk, cf, bad);
            let o = xt && xf && yt && yf;
            (o, o)
        }
        ExprKind::Comma(a, b) => {
            let s2 = both(set_flow(a, tk, s, bad));
            let (t, f) = set_flow(b, tk, s2, bad);
            (t, f)
        }
        ExprKind::Cast(a, _) => set_flow(a, tk, s, bad),
        ExprKind::Bin(_, a, b) => {
            let s2 = both(set_flow(a, tk, s, bad));
            let o = both(set_flow(b, tk, s2, bad));
            (o, o)
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => {
            let o = both(set_flow(x, tk, s, bad));
            (o, o)
        }
        ExprKind::Call(g, args) => {
            let mut st = both(set_flow(g, tk, s, bad));
            for a in args {
                st = both(set_flow(a, tk, st, bad));
            }
            (st, st)
        }
        ExprKind::Builtin(_, args) => {
            let mut st = s;
            for a in args {
                st = both(set_flow(a, tk, st, bad));
            }
            (st, st)
        }
        _ => (s, s),
    }
}

/// The first `pred` node of `e` (in walk order): read wherever `e` is
/// true (`pos` Some(true)), false (Some(false)) or at all (None)? None
/// when `e` holds none. A set put there reaches a later use.
pub(crate) fn sure_first(e: &Expr, pred: &dyn Fn(&Expr) -> bool, pos: Option<bool>) -> Option<bool> {
    if std::env::var("NOCSELAB2").is_ok() {
        let mut hit = false;
        crate::ast::walk_expr(e, &mut |x| hit |= pred(x));
        return hit.then_some(true);
    }
    if pred(e) {
        return Some(true);
    }
    match &e.kind {
        ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b) => {
            if let Some(r) = sure_first(a, pred, pos) {
                return Some(r);
            }
            // (the right: read only when the left does not decide)
            sure_first(b, pred, pos).map(|r| r && pos == Some(*op == BinOp::LAnd))
        }
        ExprKind::Un(UnOp::LNot, a) => sure_first(a, pred, pos.map(|p| !p)),
        ExprKind::Cond(a, b, c) => sure_first(a, pred, None).or_else(|| sure_first(b, pred, None).or_else(|| sure_first(c, pred, None)).map(|_| false)),
        ExprKind::Comma(a, b) => sure_first(a, pred, None).or_else(|| sure_first(b, pred, pos)),
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) => sure_first(a, pred, None).or_else(|| sure_first(b, pred, None)),
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => sure_first(x, pred, if matches!(e.kind, ExprKind::Cast(..)) { pos } else { None }),
        ExprKind::Call(g, args) => std::iter::once(&**g).chain(args.iter()).find_map(|a| sure_first(a, pred, None)),
        ExprKind::Builtin(_, args) => args.iter().find_map(|a| sure_first(a, pred, None)),
        _ => None,
    }
}

pub(crate) fn mentions(e: &Expr, k: VKey) -> bool {
    let mut n = std::collections::HashMap::new();
    count_expr(e, &mut n);
    n.contains_key(&k)
}

fn insert_first(s: &mut Stmt, tv: &VarRef, set: &Expr) -> bool {
    let k = vkey(tv);
    match s {
        Stmt::Block(v, ..) => {
            for i in 0..v.len() {
                let mut hit = false;
                each_expr(&v[i], &mut |e| hit |= mentions(e, k));
                if hit {
                    return !entry_after(v, i) && insert_first(&mut v[i], tv, set);
                }
            }
            false
        }
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => {
            let line = e.line;
            let ty = e.ty.clone();
            let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
            *e = Expr { kind: ExprKind::Comma(Box::new(set.clone()), Box::new(old)), ty, line };
            true
        }
        _ => false,
    }
}

/// optimized: a variable never written, scaled as an index (`v * size`)
/// twice or more: the scaled value kept in a new local, set ahead of the
/// first use's statement. Returns the new locals.
thread_local! {
    static BRKARM: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

thread_local! {
    /// (cse_scaled's row member temporaries, in the order made; the
    /// scaled indexes made with them)
    pub static FLD_T: std::cell::RefCell<Vec<VKey>> = Default::default();
    pub static FLD_S: std::cell::RefCell<Vec<VKey>> = Default::default();
}
pub fn cse_scaled(body: &mut Stmt) -> Vec<VarRef> {
    FLD_T.with(|m| m.borrow_mut().clear());
    FLD_S.with(|m| m.borrow_mut().clear());
    if std::env::var("NOSCSE").is_ok() {
        return vec![];
    }
    let mut written: std::collections::HashSet<VKey> = Default::default();
    each_expr(body, &mut |e| {
        let mut b = e.clone();
        walk_mut(&mut b, &mut |x| {
            match &x.kind {
                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
                    if let ExprKind::Var(v) = &strip_casts(l).kind {
                        written.insert(vkey(v));
                    }
                }
                ExprKind::Addr(l) => {
                    if let ExprKind::Var(v) = &strip_casts(l).kind {
                        written.insert(vkey(v));
                    }
                }
                _ => {}
            }
            false
        });
    });
    let key_of = |x: &Expr| -> Option<(VKey, i64, bool)> {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || vb.global || vb.storage == Storage::Static || !vb.ty.is_integer() {
            return None;
        }
        Some((vkey(v), k, matches!(a.kind, ExprKind::Cast(..))))
    };
    let mut out = vec![];
    // (a row's member at a nonzero offset, `*(&a + v * k + m)`, reached
    // twice or more: the scaled index plus the offset kept as well
    // (CSEFLD; ser_load))
    if std::env::var("NOCSEFLD").is_err() {
        let fkey = |x: &Expr| -> Option<(String, (VKey, i64, bool), u32)> {
            let ExprKind::Member(b, _, off, None) = &x.kind else { return None };
            if *off == 0 {
                return None;
            }
            let ExprKind::Deref(p) = &b.kind else { return None };
            let ExprKind::Bin(BinOp::Add, pp, r) = &p.kind else { return None };
            if !pp.ty.is_ptr() || !matches!(strip_casts(pp).kind, ExprKind::Addr(_)) {
                return None;
            }
            let k = key_of(r)?;
            if written.contains(&k.0) {
                return None;
            }
            Some((sx(pp), k, *off))
        };
        let mut fs: Vec<((String, (VKey, i64, bool), u32), usize, Expr)> = vec![];
        stmt_exprs_mut(body, &mut |e| {
            if std::env::var("DBGFLD").is_ok() { eprintln!("FLD {}", sx(e)); }
            walk_mut(e, &mut |x| {
                if let Some(k) = fkey(x) {
                    match fs.iter_mut().find(|y| y.0 == k) {
                        Some(y) => y.1 += 1,
                        None => fs.push((k, 1, x.clone())),
                    }
                    return true;
                }
                false
            })
        });
        for (fk, c, a) in fs {
            if c < 2 {
                continue;
            }
            let ExprKind::Member(mb, ..) = &a.kind else { continue };
            let ExprKind::Deref(p) = &mb.kind else { continue };
            let ExprKind::Bin(_, _, sc) = &p.kind else { continue };
            let ExprKind::Var(av) = &strip_casts(match &sc.kind { ExprKind::Bin(_, x, _) => x, _ => continue }).kind else { continue };
            let b = av.borrow();
            let t = Var { name: ".cse".into(), ty: sc.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: b.id, used: true, label: None, line: b.line, file: b.file, init: None, addr_taken: false, ord: b.ord, referenced: true, implicit: false, implicit_read: 0 };
            drop(b);
            let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(t));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: sc.ty.clone(), line: a.line };
            let val = Expr { kind: ExprKind::Bin(BinOp::Add, sc.clone(), Box::new(konst(fk.2 as i64, &sc.ty))), ty: sc.ty.clone(), line: a.line };
            let rep = |x: &mut Expr| {
                let ExprKind::Member(b, _, off, None) = &mut x.kind else { return };
                *off = 0;
                let ExprKind::Deref(p) = &mut b.kind else { return };
                let ExprKind::Bin(BinOp::Add, _, r) = &mut p.kind else { return };
                let line = r.line;
                **r = tvar.clone();
                r.line = line;
            };
            let mut b2 = body.clone();
            stmt_exprs_mut(&mut b2, &mut |e| {
                walk_mut(e, &mut |x| {
                    if fkey(x).as_ref() == Some(&fk) {
                        rep(x);
                        return true;
                    }
                    false
                })
            });
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(val)), ty: sc.ty.clone(), line: a.line };
            if insert_first_cond(&mut b2, &tv, &set) {
                *body = b2;
                FLD_T.with(|m| m.borrow_mut().push(vkey(&tv)));
                out.push(tv);
            }
        }
    }
    let mut n: Vec<((VKey, i64, bool), usize, Expr)> = vec![];
    stmt_exprs_mut(body, &mut |e| {
        walk_mut(e, &mut |x| {
            if let Some(k) = key_of(x) {
                if !written.contains(&k.0) {
                    match n.iter_mut().find(|y| y.0 == k) {
                        Some(y) => y.1 += 1,
                        None => n.push((k, 1, x.clone())),
                    }
                    return true;
                }
            }
            false
        })
    });
    // (-O 4: the last scaled index found made first)
    if std::env::var("NOSCREV").is_err() && OPT_LEVEL.with(|l| l.get()) >= 4 {
        n.reverse();
    }
    for (k, c, a) in n {
        if c < 2 {
            continue;
        }
        let ExprKind::Var(av) = &strip_casts(match &a.kind { ExprKind::Bin(_, x, _) => x, _ => unreachable!() }).kind else { continue };
        let b = av.borrow();
        let t = Var {
            name: ".cse".into(),
            ty: a.ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: b.id,
            used: true,
            label: None,
            line: b.line,
            file: b.file,
            init: None,
            addr_taken: false,
            ord: b.ord,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        };
        drop(b);
        let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(t));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: a.ty.clone(), line: a.line };
        let mut b2 = body.clone();
        stmt_exprs_mut(&mut b2, &mut |e| {
            walk_mut(e, &mut |x| {
                if key_of(x) == Some(k) {
                    let line = x.line;
                    *x = tvar.clone();
                    x.line = line;
                    return true;
                }
                false
            })
        });
        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(a.clone())), ty: a.ty.clone(), line: a.line };
        if insert_first_cond(&mut b2, &tv, &set) {
            *body = b2;
            if FLD_T.with(|m| !m.borrow().is_empty()) {
                FLD_S.with(|m| m.borrow_mut().push(vkey(&tv)));
            }
            out.push(tv);
        }
    }
    out
}

/// A local's scaled index used again in an arm every path of which
/// returns, the local not set there: kept in a temporary set at its first
/// use (the local dead after it).
pub fn cse_scaled_tail(body: &mut Stmt) -> Vec<VarRef> {
    cse_scaled_tail2(body, false)
}

/// (`brk`: arms every path of which leaves by a return or a break, after
/// the block CSE)
pub fn cse_scaled_tail2(body: &mut Stmt, brk: bool) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOSCTAIL").is_ok() {
        return out;
    }
    BRKARM.with(|c| c.set(brk));
    fn key_of(x: &Expr) -> Option<(VKey, i64)> {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || vb.global || vb.storage == Storage::Static || !vb.ty.is_integer() || vb.name.starts_with('.') {
            return None;
        }
        Some((vkey(v), k))
    }
    fn returns(s: &Stmt) -> bool {
        match s {
            Stmt::Return(..) => true,
            Stmt::Break(_) => BRKARM.with(|c| c.get()),
            Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, returns),
            // (a break only as the arm's own last statement)
            Stmt::If(..) if BRKARM.with(|c| c.get()) && std::env::var("BRKIFX").is_err() => false,
            Stmt::If(_, a, Some(b), _) => returns(a) && returns(b),
            _ => false,
        }
    }
    fn writes(s: &Stmt, k: VKey) -> bool {
        let mut w = false;
        each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                w |= matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == k);
            }
            if let ExprKind::Addr(l) = &x.kind {
                w |= matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == k);
            }
        }));
        w
    }
    fn arm(a: &mut Stmt, ic: Option<&Expr>, out: &mut Vec<VarRef>) -> bool {
        let mut done = false;
        // (break mode: the if's own test reading a scaled index too:
        // left to the block CSE)
        let brk = BRKARM.with(|c| c.get()) && std::env::var("NOBRKCT").is_err();
        let ctest = |k: (VKey, i64)| brk && ic.map_or(false, |ic| { let mut h = false; crate::ast::walk_expr(ic, &mut |x| h |= key_of(x) == Some(k)); h });
        let mut n: Vec<((VKey, i64), usize, Expr)> = vec![];
        stmt_exprs_mut(a, &mut |e| walk_mut(e, &mut |x| {
            if let Some(k) = key_of(x) {
                match n.iter_mut().find(|y| y.0 == k) {
                    Some(y) => y.1 += 1,
                    None => n.push((k, 1, x.clone())),
                }
                return true;
            }
            false
        }));
        for (k, c, m) in n {
            // (a break's arm with a loop keeping the value as it
            // starts: left to that loop's copy (NOBRKLH))
            let lh_init = BRKARM.with(|c| c.get()) && std::env::var("NOBRKLH").is_err() && {
                fn f(s: &Stmt, k: (VKey, i64)) -> bool {
                    match s {
                        Stmt::For(Some(i), _, _, b, ..) => {
                            let mut h = false;
                            crate::ast::walk_expr(i, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind { h |= matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".lh") && key_of(strip_casts(r)) == Some(k); });
                            h || f(b, k)
                        }
                        Stmt::Block(v, ..) => v.iter().any(|x| f(x, k)),
                        Stmt::If(_, a, b, _) => f(a, k) || b.as_ref().map_or(false, |b| f(b, k)),
                        Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => f(b, k),
                        _ => false,
                    }
                }
                f(a, k)
            };
            if c < 2 || writes(a, k.0) || lh_init || ctest(k) {
                continue;
            }
            let mut t = atemp(&m.ty);
            if let ExprKind::Var(x) = &t.kind {
                x.borrow_mut().name = ".cset".into();
            }
            t.line = m.line;
            let tv = match &t.kind { ExprKind::Var(v) => v.clone(), _ => unreachable!() };
            let mut a2 = (*a).clone();
            stmt_exprs_mut(&mut a2, &mut |e| walk_mut(e, &mut |x| {
                if key_of(x) == Some(k) {
                    let line = x.line;
                    *x = t.clone();
                    x.line = line;
                    return true;
                }
                false
            }));
            let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(m.clone())), ty: m.ty.clone(), line: m.line };
            // (every use inside one arm of one if: set in that arm)
            fn descend(s: &mut Stmt, k: VKey) -> &mut Stmt {
                if !BRKARM.with(|c| c.get()) { return s; }
                let m = |x: &Stmt| { let mut h = false; each_expr(x, &mut |e| h |= mentions(e, k)); h };
                let pick: Option<(usize, bool)> = match &*s {
                    Stmt::Block(v, ..) => {
                        let hits: Vec<usize> = (0..v.len()).filter(|&i| m(&v[i])).collect();
                        match (hits.len(), hits.first().map(|&i| &v[i])) {
                            (1, Some(Stmt::If(c, a, b, _))) if !mentions(c, k) && (m(a) != b.as_ref().map_or(false, |b| m(b))) => Some((hits[0], m(a))),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                match pick {
                    Some((i, then)) => {
                        let Stmt::Block(v, ..) = s else { unreachable!() };
                        let Stmt::If(_, a, b, _) = &mut v[i] else { unreachable!() };
                        if then { descend(a, k) } else { descend(b.as_mut().unwrap(), k) }
                    }
                    None => s,
                }
            }
            let ok = { let d = descend(&mut a2, vkey(&tv)); insert_first_cond(d, &tv, &set) };
            if ok {
                *a = a2;
                out.push(tv);
                done = true;
            }
        }
        done
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::If(ic, a, b, _) => {
                let done = returns(a) && arm(a, Some(ic), out);
                if !done {
                    go(a, out);
                }
                if let Some(b) = b {
                    // (break mode: an else every path of which leaves too (NOBRKELSE))
                    let done_b = BRKARM.with(|c| c.get()) && std::env::var("NOBRKELSE").is_err() && returns(b) && arm(b, None, out);
                    if !done_b {
                        go(b, out);
                    }
                }
            }
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// A global's scaled index used again within one test with no calls: kept
/// in a temporary set where first used.
pub fn cse_gcond(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOGCOND").is_ok() {
        return out;
    }
    fn key_of(x: &Expr) -> Option<(VKey, i64)> {
        // (a global byte indexing a symbol at a constant past it: keyed by
        // the negated constant)
        if let ExprKind::Bin(BinOp::Add, a, c) = &x.kind {
            if std::env::var("NOGCADD").is_err() {
                if let (ExprKind::Var(v), ExprKind::Bin(BinOp::Add, s, k)) = (&strip_casts(a).kind, &c.kind) {
                    let vb = v.borrow();
                    if let (ExprKind::Addr(_), ExprKind::Const(k)) = (&s.kind, &k.kind) {
                        if *k > 0 && vb.global && !vb.addr_taken && vb.ty.q & Q_VOLATILE == 0 && vb.ty.is_integer() && vb.ty.size(&Default::default()) == 1 && strip_casts(a).ty.size(&Default::default()) == 1 && a.ty.size(&Default::default()) == 2 {
                            return Some((vkey(v), -*k));
                        }
                    }
                }
            }
            return None;
        }
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || !vb.global || !vb.ty.is_integer() {
            return None;
        }
        Some((vkey(v), k))
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::If(c, a, b, _) => {
                if std::env::var("DBGGC").is_ok() { eprintln!("GC {}", sx(c)); }
                let mut calls = false;
                let mut keys: Vec<((VKey, i64), usize, Expr)> = vec![];
                crate::ast::walk_expr(c, &mut |x| {
                    calls |= matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..));
                    if let Some(k) = key_of(x) {
                        match keys.iter_mut().find(|y| y.0 == k) {
                            Some(y) => y.1 += 1,
                            None => keys.push((k, 1, x.clone())),
                        }
                    }
                });
                if !calls {
                    for (k, n, m) in keys {
                        if n < 2 {
                            continue;
                        }
                        let mut t = atemp(&m.ty);
                        if let ExprKind::Var(x) = &t.kind {
                            x.borrow_mut().name = ".cse".into();
                        }
                        t.line = m.line;
                        let tv = match &t.kind { ExprKind::Var(v) => v.clone(), _ => unreachable!() };
                        // (the value: the global plus the constant; each use the
                        // temporary plus the symbol)
                        let val = if k.1 < 0 {
                            let ExprKind::Bin(_, a, _) = &m.kind else { unreachable!() };
                            Expr { kind: ExprKind::Bin(BinOp::Add, a.clone(), Box::new(Expr { kind: ExprKind::Const(-k.1), ty: a.ty.clone(), line: m.line })), ty: a.ty.clone(), line: m.line }
                        } else { m.clone() };
                        if k.1 < 0 {
                            t.ty = val.ty.clone();
                            if let ExprKind::Var(x) = &t.kind { x.borrow_mut().ty = val.ty.clone(); }
                        }
                        walk_mut(c, &mut |x| {
                            if key_of(x) == Some(k) {
                                let line = x.line;
                                if k.1 < 0 {
                                    let ExprKind::Bin(_, _, c2) = &x.kind else { unreachable!() };
                                    let ExprKind::Bin(_, s, _) = &c2.kind else { unreachable!() };
                                    let mut tt = t.clone();
                                    tt.line = line;
                                    *x = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(tt), s.clone()), ty: x.ty.clone(), line };
                                } else {
                                    *x = t.clone();
                                    x.line = line;
                                }
                                return true;
                            }
                            false
                        });
                        let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(val.clone())), ty: val.ty.clone(), line: m.line };
                        // (the temporary now stands in each use: found by it)
                        let tk = vkey(&tv);
                        fn has_t(e: &Expr, tk: VKey) -> bool {
                            let mut h = false;
                            crate::ast::walk_expr(e, &mut |x| h |= matches!(&x.kind, ExprKind::Var(v) if vkey(v) == tk));
                            h
                        }
                        fn wrap_t(e: &mut Expr, tk: VKey, set: &Expr, top: bool) {
                            match &mut e.kind {
                                ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b) if !top => {
                                    if has_t(a, tk) { wrap_t(a, tk, set, false) } else { wrap_t(b, tk, set, false) }
                                }
                                ExprKind::Un(UnOp::LNot, a) if !top && matches!(a.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => wrap_t(a, tk, set, false),
                                _ => {
                                    let line = e.line;
                                    let ty = e.ty.clone();
                                    let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
                                    *e = Expr { kind: ExprKind::Comma(Box::new(set.clone()), Box::new(old)), ty, line };
                                }
                            }
                        }
                        let c0 = c.clone();
                        wrap_t(c, tk, &set, false);
                        // (a read reached around the set: set ahead of the whole test)
                        let mut bad = false;
                        let (sure, _) = set_flow(c, tk, false, &mut bad);
                        if bad && std::env::var("NOCSELAB2").is_err() {
                            *c = c0;
                            wrap_t(c, tk, &set, true);
                        }
                        let sure = sure || bad;
                        if k.1 < 0 && (sure || std::env::var("NOCSELAB2").is_ok()) {
                            let first = match &mut **a {
                                Stmt::Block(v, ..) => v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_))),
                                x => Some(x),
                            };
                            if let Some(Stmt::Expr(e)) = first {
                                let hit = match &e.kind {
                                    ExprKind::IncDec(true, _, g) => k.1 == -1 && matches!(&strip_casts(g).kind, ExprKind::Var(v) if vkey(v) == k.0),
                                    _ => false,
                                };
                                if hit {
                                    let ExprKind::IncDec(_, _, g) = &e.kind else { unreachable!() };
                                    let g = g.clone();
                                    let line = e.line;
                                    let mut tt = t.clone();
                                    tt.line = line;
                                    *e = Expr { kind: ExprKind::Assign(None, g.clone(), Box::new(tt)), ty: g.ty.clone(), line };
                                }
                            }
                        }
                        out.push(tv);
                    }
                }
                go(a, out);
                if let Some(b) = b {
                    go(b, out);
                }
            }
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

thread_local! {
    /// lines of kept scaled indexes (cse_block) left with no register:
    /// not kept again (NOCSBSKIP; cleared per function)
    pub static CSB_SKIP: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
    /// block-local scaled indexes: each temporary's number of reads
    pub static CSEB_USES: std::cell::RefCell<std::collections::HashMap<VKey, usize>> = Default::default();
    /// a row kept from an if's test for its then arm: the row's index
    pub static CSB_IDX: std::cell::RefCell<std::collections::HashMap<VKey, VKey>> = Default::default();
    /// a row kept from an if's test for its else arm
    pub static CSB_ELSE: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a conditional's word temporary for a bit field
    pub static LVB: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a nested loop's copy of a hoisted value: (copy, source)
    pub static LH_NEST: std::cell::RefCell<Vec<(VKey, VKey)>> = Default::default();
    /// (those made by a read after an earlier loop (NOLHAFT))
    pub static LH_AFTCP: std::cell::RefCell<Vec<(VKey, VKey)>> = Default::default();
    pub static LH_TD: std::cell::Cell<bool> = Default::default();
    /// (-O 1 hoisting a global's product: inside how many arms leaving the loop (NOLHXARM))
    pub static LH_XD: std::cell::Cell<i32> = Default::default();
    /// (kept products of a global's value)
    pub static LH_GDEF: std::cell::RefCell<Vec<VKey>> = Default::default();
    /// the high registers holding one
    pub static CSB_HI: std::cell::RefCell<std::collections::HashSet<u8>> = Default::default();
    /// and each one's last read
    pub static CSEB_LAST: std::cell::RefCell<std::collections::HashSet<(VKey, u32)>> = Default::default();
    /// a kept row and the row at an offset made from it in its place (NOCSBOFFROW)
    pub static CSB_DERIV: std::cell::RefCell<Vec<(VKey, VKey)>> = Default::default();
    /// kept rows and those made from them, in allocation order; the copies
    pub static CSB_ORD: std::cell::RefCell<Vec<(VKey, VKey)>> = Default::default();
    pub static CSB_COPY: std::cell::RefCell<Vec<VKey>> = Default::default();
    /// the frame's size before finalize_regs, and the bytes its spills add
    pub static LSPILL_BASE: std::cell::Cell<i32> = std::cell::Cell::new(0);
    pub static LSPILL_EXTRA: std::cell::Cell<i32> = std::cell::Cell::new(0);
    /// kept scaled indexes put in RW5 beside a kept long row in RL3
    pub static LC3_CSB: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// kept long rows put in the frame at -K SIZE beside a kept scaled index
    pub static LCF4: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// kept long rows set ahead of a kept scaled index at -K SIZE (lc_hoist)
    pub static LCH4: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}

/// Optimized: a scaled index (v * k) used again in a run of plain
/// statements, v not set between: kept in a temporary set at its first use.
/// A long division or remainder of a variable by a constant, in one
/// statement and again in the next: made once, into a temporary.
/// A far table's row offset (long products of unwritten locals by
/// constants) repeated in a run of statements: worked out once, kept.
thread_local! {
    pub static LROW_T: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    pub static LROW_H: std::cell::Cell<bool> = Default::default();
    pub static LROW_A: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a row's copy for its uses with a constant column (set after the product)
    pub static LROW_S: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a row's column sum made at the setting (lrow_xgrp): RL0
    pub static LROW_X: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// the copies it is made from: the frame
    pub static LROW_XF: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// kept widened locals (lrow_base)
    pub static LROW_BF: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// and each one's nesting depth (the frame: the deepest nearest the top)
    pub static LROW_BFD: std::cell::RefCell<std::collections::HashMap<VKey, u32>> = Default::default();
    pub static LROW_DEPTH: std::cell::Cell<u32> = Default::default();
}

pub fn cse_lrow(body: &mut Stmt) -> Vec<VarRef> {
    LROW_T.with(|m| m.borrow_mut().clear());
    LROW_H.with(|c| c.set(false));
    LROW_A.with(|m| m.borrow_mut().clear());
    LROW_S.with(|m| m.borrow_mut().clear());
    LROW_X.with(|m| m.borrow_mut().clear());
    LROW_XF.with(|m| m.borrow_mut().clear());
    LROW_BF.with(|m| m.borrow_mut().clear());
    LROW_BFD.with(|m| m.borrow_mut().clear());
    LROW_DEPTH.with(|c| c.set(0));
    let mut out = vec![];
    if std::env::var("NOLROW").is_ok() {
        return out;
    }
    // (a global's too, nothing called while the row is kept)
    // (a long product of a plain local by a constant, a power of two:
    // no helper's operand in RL2)
    fn term(x: &Expr) -> Option<VKey> {
        // (a local widened, a byte table's index)
        if std::env::var("NOLROW1").is_err() {
            if let ExprKind::Cast(a, _) = &x.kind {
                if x.ty.size(&Default::default()) == 4 && a.ty.size(&Default::default()) <= 2 && a.ty.is_integer() {
                    if let ExprKind::Var(v) = &strip_casts(a).kind {
                        let b = v.borrow();
                        if !(b.global || b.storage == Storage::Static || b.addr_taken || b.ty.q & Q_VOLATILE != 0 || b.name.starts_with('.')) {
                            return Some(vkey(v));
                        }
                    }
                }
            }
        }
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        if x.ty.size(&Default::default()) != 4 || !const_val(strip_casts(c)).is_some_and(|k| k > 0 && k & (k - 1) == 0 || std::env::var("NOLROWP2").is_ok() || std::env::var("NOLROWH").is_err()) {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let b = v.borrow();
        let g = (b.global || b.storage == Storage::Static) && std::env::var("NOLROWG").is_err() && !b.ty.is_ptr();
        if (b.global || b.storage == Storage::Static) && !g || b.addr_taken && !g || b.ty.q & Q_VOLATILE != 0 || b.name.starts_with('.') && &*b.name != ".cse" {
            return None;
        }
        Some(vkey(v))
    }
    // (a pointer plus its terms: the terms' keys and variables)
    fn chain(x: &Expr) -> Option<(String, Vec<VKey>)> {
        if !x.ty.is_ptr() {
            return None;
        }
        let mut ts = vec![];
        let mut y = x;
        while let ExprKind::Bin(BinOp::Add, a, b) = &y.kind {
            let Some(k) = term(b) else { break };
            ts.push((sx(b), k));
            y = a;
        }
        if ts.is_empty() || term(y).is_some() || !matches!(strip_casts(y).kind, ExprKind::Addr(_) | ExprKind::Var(_)) {
            return None;
        }
        ts.reverse();
        let key = ts.iter().map(|t| t.0.clone()).collect::<Vec<_>>().join("+");
        Some((key, ts.into_iter().map(|t| t.1).collect()))
    }
    fn writes(e: &Expr, ks: &[VKey]) -> bool {
        let mut w = false;
        let glob = ks.iter().any(|k| unsafe { let b = (&**k).borrow(); b.global || b.storage == Storage::Static });
        crate::ast::walk_expr(e, &mut |x| {
            if glob && matches!(x.kind, ExprKind::Call(..)) {
                w = true;
            }
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                if matches!(&strip_casts(l).kind, ExprKind::Var(v) if ks.contains(&vkey(v))) {
                    w = true;
                }
            }
        });
        w
    }
    fn count(e: &Expr, key: &str) -> usize {
        let mut n = 0;
        crate::ast::walk_expr(e, &mut |x| {
            if let Some((k, _)) = chain(x) {
                n += (k == key) as usize;
            }
        });
        n
    }
    // (nothing using RL2 for a helper: long products, quotients, floats)
    let mut helper = false;
    each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
        let l4 = x.ty.size(&Default::default()) == 4;
        helper |= x.ty.is_float() || l4 && match &x.kind {
            ExprKind::Bin(BinOp::Div | BinOp::Mod, ..) | ExprKind::Assign(Some(BinOp::Div | BinOp::Mod | BinOp::Mul), ..) => true,
            ExprKind::Bin(BinOp::Mul, _, c) => !const_val(strip_casts(c)).is_some_and(|k| k > 0 && k & (k - 1) == 0),
            _ => false,
        };
    }));
    if helper && std::env::var("NOLROWP2").is_err() {
        if std::env::var("NOLROWH").is_ok() {
            return out;
        }
        LROW_H.with(|c| c.set(true));
    }
    // (a row with a constant column added: left to the row's own keeping;
    // not when no helper is in the function (NOLROWBADH), nor one of two
    // terms or more with none (NOLROWB2))
    let mut bad: std::collections::HashSet<String> = Default::default();
    each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
        if let ExprKind::Bin(BinOp::Add, a, c) = &x.kind {
            if const_val(strip_casts(c)).is_some() {
                if let Some((k, ts)) = chain(a) {
                    if !(std::env::var("NOLROWB2").is_err() && ts.len() >= 2 && !helper) && !(std::env::var("NOLROWBADH").is_err() && !helper) {
                        bad.insert(k);
                    }
                }
            }
        }
    }));
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>, bad: &std::collections::HashSet<String>) {
        match s {
            Stmt::Block(v, ..) => {
                for i in 0..v.len() {
                    walk(&mut v[i], out, bad);
                }
                let mut i = 0;
                let lx = std::env::var("NOLROWX").is_err();
                while i < v.len() {
                    // (or an if's test, the row reached unconditionally there:
                    // kept for the statements after it)
                    let e1: &Expr = match &v[i] {
                        Stmt::Expr(e) => e,
                        Stmt::If(c, ..) if lx && !has_label_stmt(&v[i]) => c,
                        _ => { i += 1; continue }
                    };
                    let is_if = matches!(v[i], Stmt::If(..));
                    if is_if {
                        // (not under a short-circuit or a choice)
                        let mut bad_ctx = false;
                        crate::ast::walk_expr(e1, &mut |x| if matches!(x.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Cond(..)) { bad_ctx = true; });
                        if bad_ctx {
                            // (a row in a short-circuit's first operand and again
                            // in its second: kept within the test)
                            if std::env::var("NOLROWA").is_err() {
                                if let Some(t) = lrow_and(&mut v[i]) { out.push(t); }
                            }
                            i += 1;
                            continue;
                        }
                    }
                    // (the longest chain first: the whole row)
                    let mut best: Option<(String, Vec<VKey>)> = None;
                    crate::ast::walk_expr(e1, &mut |x| {
                        if let Some(c) = chain(x) {
                            if best.as_ref().map_or(true, |b| c.1.len() > b.1.len()) {
                                best = Some(c);
                            }
                        }
                    });
                    let Some((key, ks)) = best else { i += 1; continue };
                    if bad.contains(&key) && std::env::var("NOLROWBAD").is_err() {
                        i += 1;
                        continue;
                    }
                    if writes(e1, &ks) {
                        i += 1;
                        continue;
                    }
                    // (an if's arms writing the terms: not kept past it)
                    if is_if {
                        let mut w = false;
                        each_expr(&v[i], &mut |e| w |= writes(e, &ks));
                        if w { i += 1; continue; }
                    }
                    let mut last = i;
                    for b in i + 1..v.len() {
                        if lx && (is_if || !matches!(v[b], Stmt::Expr(_))) {
                            if has_label_stmt(&v[b]) {
                                break;
                            }
                            let mut c = 0;
                            let mut w = false;
                            each_expr(&v[b], &mut |e| { c += count(e, &key); w |= writes(e, &ks); });
                            if std::env::var("DBGLROW").is_ok() { each_expr(&v[b], &mut |e| crate::ast::walk_expr(e, &mut |x| if let Some((k, _)) = chain(x) { if k == key { eprintln!("  HIT {}", sx(x)); } })); }
                            if w {
                                // (an if's test reading it, the arms writing: the last)
                                if std::env::var("NOLROWIT").is_err() {
                                    if let Stmt::If(cc, ..) = &v[b] {
                                        if count(cc, &key) > 0 && !writes(cc, &ks) {
                                            last = b;
                                        }
                                    }
                                }
                                break;
                            }
                            if c > 0 {
                                last = b;
                            }
                            continue;
                        }
                        let Stmt::Expr(e) = &v[b] else { break };
                        if count(e, &key) > 0 {
                            last = b;
                        }
                        if writes(e, &ks) {
                            break;
                        }
                    }
                    if std::env::var("DBGLROW").is_ok() { eprintln!("LROW key={} i={} last={} n={}", key, i, last, v.len()); }
                    if last == i {
                        // (a one-term row of a widened local not used again, the
                        // widened local the term of another table's row after:
                        // the widened value kept (NOLROWBASE))
                        if std::env::var("NOLROWBASE").is_err() {
                            if let Some(t) = lrow_base(v, i, is_if, lx) { out.push(t); }
                        }
                        i += 1;
                        continue;
                    }
                    let lty ={ let mut t = None; crate::ast::walk_expr(e1, &mut |x| if t.is_none() { if let Some((k, _)) = chain(x) { if k == key { if let ExprKind::Bin(_, _, b) = &x.kind { t = Some(b.ty.clone()); } } } }); t.unwrap() };
                    let mut t = atemp(&lty);
                    if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".lc".into(); }
                    let mut first = true;
                    let saved: Vec<Stmt> = v[i..=last].to_vec();
                    for b in i..=last {
                        let mut f = |e: &mut Expr| { walk_mut(e, &mut |x| {
                            let Some((k, _)) = chain(x) else { return false };
                            if k != key {
                                return false;
                            }
                            // (split: the pointer, the sum of the terms)
                            let mut terms = vec![];
                            let mut y = x.clone();
                            while let ExprKind::Bin(BinOp::Add, a, b) = y.kind.clone() {
                                if term(&b).is_none() { break; }
                                terms.push(*b);
                                y = *a;
                            }
                            terms.reverse();
                            let line = x.line;
                            let off = if first {
                                first = false;
                                let mut sum = terms[0].clone();
                                for z in &terms[1..] {
                                    sum = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(sum), Box::new(z.clone())), ty: lty.clone(), line };
                                }
                                t.line = line;
                                Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(sum)), ty: lty.clone(), line }
                            } else {
                                let mut z = t.clone();
                                z.line = line;
                                z
                            };
                            *x = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(y), Box::new(off)), ty: x.ty.clone(), line };
                            true
                        }); };
                        match &mut v[b] {
                            Stmt::Expr(e) => f(e),
                            Stmt::If(c, ..) if b == i && std::env::var("NOLROWIA").is_ok() => f(c),
                            s => stmt_exprs_mut(s, &mut f),
                        }
                    }
                    // (a read reached around the set, within its statement: as it was)
                    if let (Stmt::Expr(e), ExprKind::Var(x), true) = (&v[i], &t.kind, std::env::var("NOCSELAB2").is_err()) {
                        let mut bad = false;
                        let (a, b) = set_flow(e, vkey(x), false, &mut bad);
                        if bad || !(a && b) {
                            for (k, st) in saved.into_iter().enumerate() { v[i + k] = st; }
                            i += 1;
                            continue;
                        }
                    }
                    if let ExprKind::Var(x) = &t.kind { LROW_T.with(|m| m.borrow_mut().insert(vkey(x))); out.push(x.clone()); }
                    // (uses with a constant column and uses without: each
                    // kind its own copy, the first's set from the other's)
                    if std::env::var("NOLROWSPLIT").is_err() {
                        let (a, rest) = v.split_at_mut(last + 1);
                        if let Some(t2) = lrow_split(&mut a[i..], rest, &t) {
                            out.push(t2.clone());
                            if let Some(x) = lrow_xgrp(&mut a[i..], &t, &t2) { out.push(x); }
                        }
                    }
                    i = last + 1;
                }
            }
            Stmt::If(_, a, b, _) => {
                LROW_DEPTH.with(|c| c.set(c.get() + 1));
                walk(a, out, bad);
                if let Some(b) = b { walk(b, out, bad); }
                LROW_DEPTH.with(|c| c.set(c.get() - 1));
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => {
                LROW_DEPTH.with(|c| c.set(c.get() + 1));
                walk(b, out, bad);
                LROW_DEPTH.with(|c| c.set(c.get() - 1));
            }
            _ => {}
        }
    }
    // (a one-term row's widened local: the widening, mutable)
    fn base_of(x: &mut Expr) -> Option<&mut Expr> {
        if !x.ty.is_ptr() {
            return None;
        }
        let ExprKind::Bin(BinOp::Add, p, t) = &mut x.kind else { return None };
        if term(t).is_none() || term(p).is_some() || !matches!(strip_casts(p).kind, ExprKind::Addr(_) | ExprKind::Var(_)) {
            return None;
        }
        let w: &mut Expr = if matches!(t.kind, ExprKind::Cast(..)) { &mut **t } else {
            match &mut t.kind {
                ExprKind::Bin(BinOp::Mul, a, _) => &mut **a,
                _ => return None,
            }
        };
        let ExprKind::Cast(a, _) = &w.kind else { return None };
        if w.ty.size(&Default::default()) != 4 || a.ty.size(&Default::default()) > 2 || !matches!(strip_casts(a).kind, ExprKind::Var(_)) {
            return None;
        }
        Some(w)
    }
    fn base_count(s: &Stmt, key: &str) -> usize {
        let mut n = 0;
        let mut s2 = s.clone();
        stmt_exprs_mut(&mut s2, &mut |e| { walk_mut(e, &mut |x| { if let Some(w) = base_of(x) { n += (sx(w) == key) as usize; } false }); });
        n
    }
    fn lrow_base(v: &mut [Stmt], i: usize, is_if: bool, lx: bool) -> Option<VarRef> {
        let e1: Expr = match &v[i] {
            Stmt::Expr(e) => e.clone(),
            Stmt::If(c, ..) => c.clone(),
            _ => return None,
        };
        let mut e1m = e1.clone();
        let mut key: Option<(String, VKey, Ty)> = None;
        walk_mut(&mut e1m, &mut |x| {
            if key.is_some() { return true; }
            if let Some(w) = base_of(x) {
                if let ExprKind::Cast(a, _) = &w.kind { if let ExprKind::Var(vv) = &strip_casts(a).kind { key = Some((sx(w), vkey(vv), w.ty.clone())); } }
                return true;
            }
            false
        });
        let (key, vk, ty) = key?;
        // (the first row a scaled one: a byte table's first, not (NOLROWB1))
        if std::env::var("LROWB1").is_ok() {
            let mut scaled = false;
            let mut e2 = e1.clone();
            walk_mut(&mut e2, &mut |x| {
                if let ExprKind::Bin(BinOp::Add, _, t) = &x.kind { if x.ty.is_ptr() && matches!(t.kind, ExprKind::Bin(BinOp::Mul, ..)) && base_of(&mut x.clone()).is_some_and(|w| sx(w) == key) { scaled = true; return true; } }
                if base_of(&mut x.clone()).is_some() { return true; }
                false
            });
            if !scaled { return None; }
        }
        let ks = [vk];
        if writes(&e1, &ks) { return None; }
        if is_if {
            let mut w = false;
            each_expr(&v[i], &mut |e| w |= writes(e, &ks));
            if w { return None; }
        }
        let mut last = i;
        for b in i + 1..v.len() {
            if !(lx && (is_if || !matches!(v[b], Stmt::Expr(_)))) && !matches!(v[b], Stmt::Expr(_)) {
                break;
            }
            if has_label_stmt(&v[b]) { break; }
            let mut w = false;
            each_expr(&v[b], &mut |e| w |= writes(e, &ks));
            if w { break; }
            if base_count(&v[b], &key) > 0 { last = b; }
        }
        if last == i { return None; }
        if std::env::var("DBGLROW").is_ok() { eprintln!("LROWBASE key={} i={} last={}", key, i, last); }
        let t = atemp(&ty);
        let ExprKind::Var(tv) = &t.kind else { return None };
        tv.borrow_mut().name = ".lc".into();
        let mut first = true;
        for b in i..=last {
            stmt_exprs_mut(&mut v[b], &mut |e| { walk_mut(e, &mut |x| {
                let Some(w) = base_of(x) else { return false };
                if sx(w) != key { return false; }
                let line = w.line;
                let mut z = t.clone();
                z.line = line;
                *w = if first {
                    first = false;
                    Expr { kind: ExprKind::Assign(None, Box::new(z), Box::new(w.clone())), ty: ty.clone(), line }
                } else { z };
                true
            }); });
        }
        let x = tv.clone();
        LROW_T.with(|m| m.borrow_mut().insert(vkey(&x)));
        LROW_BF.with(|m| m.borrow_mut().insert(vkey(&x)));
        LROW_BFD.with(|m| m.borrow_mut().insert(vkey(&x), LROW_DEPTH.with(|c| c.get())));
        Some(x)
    }
    fn lrow_split(ss: &mut [Stmt], rest: &[Stmt], t: &Expr) -> Option<VarRef> {
        let ExprKind::Var(tv) = &t.kind else { return None };
        let tk = vkey(tv);
        let is_t = |n: &Expr| match &n.kind {
            ExprKind::Var(y) => vkey(y) == tk,
            ExprKind::Assign(None, l, _) => matches!(&l.kind, ExprKind::Var(y) if vkey(y) == tk),
            _ => false,
        };
        let (mut total, mut nb) = (0usize, 0usize);
        let mut scan = |e: &mut Expr, rep: Option<&Expr>, nb: &mut usize, total: &mut usize| {
            walk_mut(e, &mut |x| {
                if is_t(x) { *total += 1; return true; }
                let tn: Option<&mut Expr> = match &mut x.kind {
                    ExprKind::Member(b, _, off, None) if *off != 0 => match &mut b.kind {
                        ExprKind::Deref(a) => match &mut a.kind { ExprKind::Bin(BinOp::Add, _, r) if is_t(r) => Some(&mut **r), _ => None },
                        _ => None,
                    },
                    ExprKind::Bin(BinOp::Add, a, c) if const_val(strip_casts(c)).is_some_and(|k| k != 0) => match &mut a.kind {
                        ExprKind::Bin(BinOp::Add, _, r) if is_t(r) => Some(&mut **r),
                        _ => None,
                    },
                    _ => None,
                };
                let Some(tn) = tn else { return false };
                if matches!(tn.kind, ExprKind::Assign(..)) {
                    *total += 1 << 32;
                }
                *nb += 1;
                *total += 1;
                if let Some(t2) = rep {
                    let line = tn.line;
                    let mut z = t2.clone();
                    z.line = line;
                    if matches!(tn.kind, ExprKind::Assign(..)) {
                        *tn = Expr { kind: ExprKind::Assign(None, Box::new(z), Box::new(tn.clone())), ty: tn.ty.clone(), line };
                    } else {
                        *tn = z;
                    }
                }
                true
            });
        };
        let mut cp: Vec<Stmt> = ss.to_vec();
        // (the first statement with a column use: its index, its count)
        let mut firstc: Option<(usize, usize)> = None;
        for (j, s) in cp.iter_mut().enumerate() {
            let nb0 = nb;
            stmt_exprs_mut(s, &mut |e| scan(e, None, &mut nb, &mut total));
            if firstc.is_none() && nb > nb0 { firstc = Some((j, nb - nb0)); }
        }
        // (the set not among the uses with a column: nothing would set the
        // copy; wrong code. Unless the first column use is a plain
        // statement's only one: there the copy is set from the row (NOLRSPLITCP))
        let set_in = total >> 32 != 0;
        total &= (1 << 32) - 1;
        // (the row one index's term, not a sum of two: a two-dimensional
        // row keeps the one copy)
        let mut one = false;
        for s in cp.iter_mut() { stmt_exprs_mut(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind { if matches!(&l.kind, ExprKind::Var(y) if vkey(y) == tk) && !matches!(strip_casts(r).kind, ExprKind::Bin(BinOp::Add, ..)) { one = true; } })); }
        // (a column use setting a local passed as a call's argument after:
        // its element's address kept (cse_fe), the row spilled; no copy)
        let fe_like = |s: &Stmt| {
            let Stmt::Expr(e) = s else { return false };
            let ExprKind::Assign(None, l, _) = &e.kind else { return false };
            let ExprKind::Var(x) = &l.kind else { return false };
            if x.borrow().name.starts_with('.') { return false; }
            let xk = vkey(x);
            let mut hit = false;
            for r in ss.iter().chain(rest.iter()) {
                each_expr(r, &mut |e| crate::ast::walk_expr(e, &mut |y| if let ExprKind::Call(_, args) = &y.kind {
                    hit |= args.iter().any(|a| matches!(&strip_casts(a).kind, ExprKind::Var(w) if vkey(w) == xk));
                }));
            }
            hit
        };
        let fe_in = std::env::var("NOLRSPLITFE").is_err() && cp.iter().any(|s| {
            let mut c = 0;
            let mut s2 = s.clone();
            stmt_exprs_mut(&mut s2, &mut |e| scan(e, None, &mut c, &mut 0));
            c > 0 && fe_like(s)
        });
        let setcp = !set_in && one && !fe_in && std::env::var("NOLRSPLITCP").is_err() && firstc.is_some_and(|(j, c)| c == 1 && matches!(ss[j], Stmt::Expr(_)));
        if !set_in && !setcp && std::env::var("NOLRSPLITSET").is_err() {
            return None;
        }
        if nb == 0 || nb == total {
            return None;
        }
        // (the setting the only use with a column: no copy (NOLRSPLIT1))
        if set_in && nb == 1 && std::env::var("NOLRSPLIT1").is_err() {
            return None;
        }
        let t2 = atemp(&t.ty);
        if let ExprKind::Var(x) = &t2.kind { x.borrow_mut().name = ".lc".into(); }
        let (mut a, mut b) = (0, 0);
        for s in ss.iter_mut() { stmt_exprs_mut(s, &mut |e| scan(e, Some(&t2), &mut a, &mut b)); }
        if setcp {
            // (the first column use: the copy set there from the row)
            let (j, _) = firstc.unwrap();
            let t2k = match &t2.kind { ExprKind::Var(y) => vkey(y), _ => return None };
            let mut done = false;
            stmt_exprs_mut(&mut ss[j], &mut |e| walk_mut(e, &mut |x| {
                if done { return true; }
                if matches!(&x.kind, ExprKind::Var(y) if vkey(y) == t2k) {
                    let mut z = t.clone();
                    z.line = x.line;
                    *x = Expr { kind: ExprKind::Assign(None, Box::new(x.clone()), Box::new(z)), ty: x.ty.clone(), line: x.line };
                    done = true;
                    return true;
                }
                false
            }));
        }
        let ExprKind::Var(x) = &t2.kind else { return None };
        LROW_T.with(|m| m.borrow_mut().insert(vkey(x)));
        LROW_S.with(|m| m.borrow_mut().insert(vkey(x)));
        if std::env::var("DBGLRS").is_ok() { eprintln!("LRSPLIT nb={} total={}", nb, total); }
        Some(x.clone())
    }
    // (the setting's column read again: X = (t2 = (t = R)) + col made at
    // the setting, X's uses at member offset 0; X in RL0, the copies in the
    // frame; t2 left out with no other column use (NOLROWX))
    fn lrow_xgrp(ss: &mut [Stmt], t: &Expr, t2: &VarRef) -> Option<VarRef> {
        if std::env::var("NOLROWX").is_ok() { return None; }
        let ExprKind::Var(tv) = &t.kind else { return None };
        let (tk, t2k) = (vkey(tv), vkey(t2));
        let is_v = |e: &Expr, k: VKey| matches!(&e.kind, ExprKind::Var(y) if vkey(y) == k);
        // (the setting: *(B + (t2 = (t = R))).m, m's offset the column)
        let is_set = |e: &Expr| matches!(&e.kind, ExprKind::Assign(None, l, r) if is_v(l, t2k) && matches!(&r.kind, ExprKind::Assign(None, l2, _) if is_v(l2, tk)));
        let col_of = |x: &Expr, set: bool| -> Option<i64> {
            let ExprKind::Member(b, _, off, None) = &x.kind else { return None };
            let ExprKind::Deref(a) = &b.kind else { return None };
            let ExprKind::Bin(BinOp::Add, _, r) = &a.kind else { return None };
            if *off == 0 { return None; }
            if set { is_set(r).then_some(*off as i64) } else { is_v(r, t2k).then_some(*off as i64) }
        };
        let mut col = None;
        let mut nset = 0;
        for s in ss.iter_mut() { stmt_exprs_mut(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if let Some(c) = col_of(x, true) { col = Some(c); nset += 1; })); }
        let col = col?;
        if nset != 1 { return None; }
        let (mut same, mut other) = (0, 0);
        for s in ss.iter_mut() { stmt_exprs_mut(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if let Some(c) = col_of(x, false) { if c == col { same += 1; } else { other += 1; } })); }
        if same == 0 { return None; }
        // (every mention of t2 a column use)
        let mut n2 = 0;
        for s in ss.iter_mut() { stmt_exprs_mut(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if is_v(x, t2k) { n2 += 1; })); }
        if n2 != same + other + 1 { return None; }
        let xe = atemp(&t.ty);
        let ExprKind::Var(xv) = &xe.kind else { return None };
        xv.borrow_mut().name = ".lc".into();
        let xk = vkey(xv);
        for s in ss.iter_mut() {
            stmt_exprs_mut(s, &mut |e| walk_mut(e, &mut |x| {
                let set = col_of(x, true).is_some();
                let use_ = !set && col_of(x, false) == Some(col);
                if !set && !use_ { return false; }
                let ExprKind::Member(b, _, off, None) = &mut x.kind else { return false };
                *off = 0;
                let ExprKind::Deref(a) = &mut b.kind else { return false };
                let ExprKind::Bin(BinOp::Add, _, r) = &mut a.kind else { return false };
                let line = r.line;
                let mut z = xe.clone();
                z.line = line;
                if set {
                    let inner = if other == 0 { let ExprKind::Assign(_, _, i) = &r.kind else { return false }; (**i).clone() } else { (**r).clone() };
                    let k = Expr { kind: ExprKind::Const(col), ty: t.ty.clone(), line };
                    let sum = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(inner), Box::new(k)), ty: t.ty.clone(), line };
                    **r = Expr { kind: ExprKind::Assign(None, Box::new(z), Box::new(sum)), ty: t.ty.clone(), line };
                } else {
                    **r = z;
                }
                true
            }));
        }
        LROW_T.with(|m| m.borrow_mut().insert(xk));
        LROW_X.with(|m| m.borrow_mut().insert(xk));
        LROW_XF.with(|m| { m.borrow_mut().insert(tk); if other > 0 { m.borrow_mut().insert(t2k); } });
        Some(xv.clone())
    }
    fn lrow_and(s: &mut Stmt) -> Option<VarRef> {
        let Stmt::If(c, ..) = s else { return None };
        let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, r) = &c.kind else { return None };
        let mut best: Option<(String, Vec<VKey>)> = None;
        crate::ast::walk_expr(l, &mut |x| {
            if let Some(c) = chain(x) {
                if best.as_ref().map_or(true, |b| c.1.len() > b.1.len()) { best = Some(c); }
            }
        });
        let (key, ks) = best?;
        if count(r, &key) == 0 || writes(c, &ks) { return None; }
        let mut lty = None;
        crate::ast::walk_expr(l, &mut |x| if lty.is_none() { if let Some((k, _)) = chain(x) { if k == key { if let ExprKind::Bin(_, _, b) = &x.kind { lty = Some(b.ty.clone()); } } } });
        let lty = lty?;
        let mut t = atemp(&lty);
        if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".lc".into(); }
        let mut first = true;
        let mut f = |x: &mut Expr| {
            let Some((k, _)) = chain(x) else { return false };
            if k != key { return false; }
            let mut terms = vec![];
            let mut y = x.clone();
            while let ExprKind::Bin(BinOp::Add, a, b) = y.kind.clone() {
                if term(&b).is_none() { break; }
                terms.push(*b);
                y = *a;
            }
            terms.reverse();
            let line = x.line;
            let off = if first {
                first = false;
                let mut sum = terms[0].clone();
                for z in &terms[1..] {
                    sum = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(sum), Box::new(z.clone())), ty: lty.clone(), line };
                }
                t.line = line;
                Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(sum)), ty: lty.clone(), line }
            } else {
                let mut z = t.clone();
                z.line = line;
                z
            };
            *x = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(y), Box::new(off)), ty: x.ty.clone(), line };
            true
        };
        let Stmt::If(c, ..) = s else { return None };
        let ExprKind::Bin(_, l, r) = &mut c.kind else { return None };
        walk_mut(l, &mut f);
        walk_mut(r, &mut f);
        let ExprKind::Var(x) = &t.kind else { return None };
        LROW_T.with(|m| m.borrow_mut().insert(vkey(x)));
        // (beside the far addresses formed in RL2: a long's own register)
        LROW_A.with(|m| m.borrow_mut().insert(vkey(x)));
        Some(x.clone())
    }
    walk(body, &mut out, &bad);
    out
}

/// Optimized: a bit-field of a local read in a plain statement of the
/// function's body, the local not written after it: the value kept for
/// the later reads (none in a short-circuit's second operand or a choice).
pub fn cse_lbf(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOLBF").is_ok() {
        return out;
    }
    fn base(e: &Expr) -> Option<VarRef> {
        let mut x = e;
        while let ExprKind::Member(a, ..) = &x.kind {
            x = a;
        }
        let ExprKind::Var(v) = &x.kind else { return None };
        let b = v.borrow();
        if b.global || b.param || b.storage == Storage::Static || b.addr_taken || b.ty.q & Q_VOLATILE != 0 || b.name.starts_with('.') {
            return None;
        }
        Some(v.clone())
    }
    fn rep(x: &mut Expr, key: &str, t: Option<&Expr>, n: &mut usize) {
        walk_mut(x, &mut |y| {
            let hit = is_bitfield(y) && sx(y) == key;
            match &mut y.kind {
                ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) => { rep(a, key, t, n); true }
                ExprKind::Cond(c, ..) => { rep(c, key, t, n); true }
                _ if hit => {
                    if let Some(t) = t { let line = y.line; *y = t.clone(); y.line = line; }
                    *n += 1;
                    true
                }
                _ => false,
            }
        });
    }
    let Stmt::Block(v, ..) = body else { return out };
    let mut done: std::collections::HashSet<String> = Default::default();
    for i in 0..v.len() {
        let Stmt::Expr(e) = &v[i] else { continue };
        let src: &Expr = match &e.kind { ExprKind::Assign(None, _, r) => r, _ => e };
        let mut cands: Vec<(String, VarRef, Ty)> = vec![];
        crate::ast::walk_expr(src, &mut |x| if is_bitfield(x) { if let Some(b) = base(x) { cands.push((sx(x), b, x.ty.clone())); } });
        for (key, bv, ty) in cands {
            if !done.insert(key.clone()) { continue; }
            let k = vkey(&bv);
            // (the local not written again)
            let mut w = false;
            // (nor in its own statement)
            let from = if std::env::var("NOCSELAB2").is_err() { i } else { i + 1 };
            for s in &v[from..] {
                each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| match &x.kind {
                    ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => { if base(l).map_or(false, |b| vkey(&b) == k) || matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == k) { w = true; } }
                    ExprKind::Addr(a) => { if mentions(a, k) { w = true; } }
                    _ => {}
                }));
            }
            if w { continue; }
            let mut n = 0;
            for s in v[i + 1..].iter_mut() {
                stmt_exprs_mut(s, &mut |e| rep(e, &key, None, &mut n));
            }
            if n == 0 { continue; }
            let mut t = atemp(&ty);
            if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".bf".into(); }
            let Stmt::Expr(e) = &mut v[i] else { continue };
            let mut first = true;
            // (set where always read: not in a short-circuit's second
            // operand or a choice's arms)
            let sure = std::env::var("NOCSELAB2").is_err();
            let mut blocked = false;
            walk_mut(e, &mut |x| {
                if sure && first {
                    match &mut x.kind {
                        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) | ExprKind::Cond(a, ..) => {
                            let mut hit = false;
                            crate::ast::walk_expr(a, &mut |y| hit |= is_bitfield(y) && sx(y) == key);
                            if hit {
                                return false;
                            }
                            // (none where always read: not kept)
                            first = false;
                            blocked = true;
                            return true;
                        }
                        _ => {}
                    }
                }
                if first && is_bitfield(x) && sx(x) == key && !matches!(&x.kind, ExprKind::Assign(..)) {
                    first = false;
                    let line = x.line;
                    t.line = line;
                    *x = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(x.clone())), ty: ty.clone(), line };
                    return true;
                }
                false
            });
            if first || blocked { continue; }
            let mut n = 0;
            for s in v[i + 1..].iter_mut() {
                stmt_exprs_mut(s, &mut |e| rep(e, &key, Some(&t), &mut n));
            }
            if let ExprKind::Var(x) = &t.kind { out.push(x.clone()); }
        }
    }
    out
}

/// Optimized: a row offset (`x * k`) read in an if's test and hoisted
/// for a loop the then arm starts with: made once, in the test, and the
/// loop's copy set from it.
thread_local! {
    pub static IFROW_X: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
/// A local set from a far table's element and read once, as a call's
/// argument a few statements on: the element's address worked out at the
/// set, kept in a long temporary (`.fe`), the element read at the push.
thread_local! {
    /// the locals cse_fe left without a set or a read
    pub static FE_GONE: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// a kept far row, its elements' kept addresses too many for the long
    /// registers: in RL2 at its set, put in the frame at its next read
    pub static LC_SPILL: std::cell::RefCell<Option<VKey>> = Default::default();
    /// a far element's kept address in the frame: the long register it is
    /// read back into at its argument
    pub static FE_RELOAD: std::cell::RefCell<std::collections::HashMap<VKey, u8>> = Default::default();
}

/// The .fe variable an argument reads its element through.
pub fn fe_arg(a: &Expr) -> Option<&VarRef> {
    let m = strip_casts(a);
    let p = match &m.kind {
        ExprKind::Member(d, _, _, None) => match &d.kind { ExprKind::Deref(p) => p, _ => return None },
        ExprKind::Deref(p) => p,
        _ => return None,
    };
    match &p.kind {
        ExprKind::Var(v) if &*v.borrow().name == ".fe" => Some(v),
        _ => None,
    }
}

pub fn cse_fe(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    FE_GONE.with(|m| m.borrow_mut().clear());
    if std::env::var("NOFWDFE").is_ok() {
        return out;
    }
    // (every mention of each variable, sets included)
    let mut cnt: std::collections::HashMap<VKey, usize> = Default::default();
    each_expr(body, &mut |e| crate::ast::walk_expr(e, &mut |x| {
        if let ExprKind::Var(v) = &x.kind {
            *cnt.entry(vkey(v)).or_default() += 1;
        }
    }));
    fn plain_local(v: &VarRef) -> bool {
        let b = v.borrow();
        !(b.global || matches!(b.storage, Storage::Extern | Storage::Static) || b.addr_taken || b.param || b.ty.q & (Q_VOLATILE | Q_IO) != 0 || b.name.starts_with('.') || !b.ty.is_integer() || b.ty.size(&Default::default()) > 2)
    }
    // (the element: `*(P).m` or `*P`, P a far table's element address)
    fn elem(r: &Expr) -> Option<&Expr> {
        let m = strip_casts(r);
        if m.ty.q & (Q_VOLATILE | Q_IO) != 0 || !m.ty.is_integer() || m.ty.size(&Default::default()) > 2 {
            return None;
        }
        let p = match &m.kind {
            ExprKind::Member(d, _, _, None) => match &d.kind { ExprKind::Deref(p) => p, _ => return None },
            ExprKind::Deref(p) => p,
            _ => return None,
        };
        if p.ty.size(&Default::default()) != 4 {
            return None;
        }
        let mut b = &**p;
        while let ExprKind::Bin(BinOp::Add, a, _) = &b.kind {
            b = a;
        }
        let far = matches!(&strip_casts(b).kind, ExprKind::Addr(g) if matches!(&g.kind, ExprKind::Var(g) if { let g = g.borrow(); (g.global || matches!(g.storage, Storage::Extern | Storage::Static)) && g.ty.is_array() && g.ty.q & Q_FAR != 0 }));
        far.then_some(m)
    }
    // (anything stored to memory, or called)
    fn impure(e: &Expr) -> bool {
        let mut b = false;
        crate::ast::walk_expr(e, &mut |x| {
            b |= match &x.kind {
                ExprKind::Call(..) | ExprKind::Builtin(..) => true,
                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => !matches!(&strip_casts(l).kind, ExprKind::Var(v) if { let v = v.borrow(); !v.global && !matches!(v.storage, Storage::Extern | Storage::Static) && !v.addr_taken }),
                _ => false,
            } || x.ty.q & (Q_VOLATILE | Q_IO) != 0
        });
        b
    }
    fn sets(e: &Expr, out: &mut std::collections::HashSet<VKey>) {
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                if let ExprKind::Var(v) = &strip_casts(l).kind {
                    out.insert(vkey(v));
                }
            }
        });
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>, cnt: &std::collections::HashMap<VKey, usize>) {
        match s {
            Stmt::Block(v, ..) => {
                for x in v.iter_mut() {
                    walk(x, out, cnt);
                }
                for i in 0..v.len() {
                    let Stmt::Expr(e) = &v[i] else { continue };
                    let ExprKind::Assign(None, l, r) = &e.kind else { continue };
                    let ExprKind::Var(x) = &l.kind else { continue };
                    if !plain_local(x) || cnt.get(&vkey(x)).copied() != Some(2) {
                        continue;
                    }
                    let Some(m) = elem(r) else { continue };
                    let xk = vkey(x);
                    // (the variables the address reads, not to be set after)
                    let mut pv: std::collections::HashSet<VKey> = Default::default();
                    crate::ast::walk_expr(m, &mut |y| if let ExprKind::Var(w) = &y.kind { pv.insert(vkey(w)); });
                    let mut call_at = None;
                    for j in i + 1..v.len() {
                        let Stmt::Expr(e2) = &v[j] else { break };
                        let mut here = false;
                        crate::ast::walk_expr(e2, &mut |y| here |= matches!(&y.kind, ExprKind::Var(w) if vkey(w) == xk));
                        if here {
                            let c = match &e2.kind {
                                ExprKind::Call(..) => e2,
                                ExprKind::Assign(None, l2, r2) if matches!(strip_casts(l2).kind, ExprKind::Var(_)) => strip_casts(r2),
                                _ => break,
                            };
                            let ExprKind::Call(f, args) = &c.kind else { break };
                            let direct = args.iter().any(|a| matches!(&strip_casts(a).kind, ExprKind::Var(w) if vkey(w) == xk));
                            if direct && !impure(f) && !args.iter().any(|a| impure(a)) {
                                call_at = Some(j);
                            }
                            break;
                        }
                        if impure(e2) {
                            break;
                        }
                        let mut st = Default::default();
                        sets(e2, &mut st);
                        if st.iter().any(|k| pv.contains(k)) {
                            break;
                        }
                    }
                    let Some(j) = call_at else { continue };
                    // (the address, its member's place added)
                    let (p, off) = match &m.kind {
                        ExprKind::Member(d, _, off, None) => match &d.kind { ExprKind::Deref(p) => ((**p).clone(), *off), _ => unreachable!() },
                        ExprKind::Deref(p) => ((**p).clone(), 0),
                        _ => unreachable!(),
                    };
                    let line = e.line;
                    let shape = std::env::var("FESHAPE").unwrap_or_else(|_| "inner".into());
                    let addr = if off != 0 && shape == "inner" && matches!(&p.kind, ExprKind::Bin(BinOp::Add, a, _) if matches!(strip_casts(a).kind, ExprKind::Addr(_))) {
                        let ExprKind::Bin(_, a, b) = &p.kind else { unreachable!() };
                        let k = Expr { kind: ExprKind::Const(off as i64), ty: Ty::base(Base::Int), line };
                        let a2 = Expr { kind: ExprKind::Bin(BinOp::Add, a.clone(), Box::new(k)), ty: a.ty.clone(), line };
                        if std::env::var("FEORD").is_ok() {
                            Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(a2), b.clone()), ty: p.ty.clone(), line }
                        } else {
                            Expr { kind: ExprKind::Bin(BinOp::Add, b.clone(), Box::new(a2)), ty: p.ty.clone(), line }
                        }
                    } else if off != 0 {
                        Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(p.clone()), Box::new(Expr { kind: ExprKind::Const(off as i64), ty: Ty::base(Base::Int), line })), ty: p.ty.clone(), line }
                    } else {
                        p.clone()
                    };
                    let mut t = atemp(&p.ty);
                    t.line = line;
                    let ExprKind::Var(tv) = &t.kind else { unreachable!() };
                    tv.borrow_mut().name = ".fe".into();
                    out.push(tv.clone());
                    // (the read: the element through the temporary)
                    let mut rd = m.clone();
                    match &mut rd.kind {
                        ExprKind::Member(d, _, off, None) => {
                            *off = 0;
                            if let ExprKind::Deref(q) = &mut d.kind {
                                **q = t.clone();
                            }
                        }
                        ExprKind::Deref(q) => **q = t.clone(),
                        _ => unreachable!(),
                    }
                    let lty = l.ty.clone();
                    if rd.ty.size(&Default::default()) != lty.size(&Default::default()) || rd.ty.is_signed() != lty.is_signed() {
                        rd = Expr { kind: ExprKind::Cast(Box::new(rd), true), ty: lty, line };
                    }
                    let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(addr)), ty: p.ty.clone(), line };
                    v[i] = Stmt::Expr(set);
                    FE_GONE.with(|m| m.borrow_mut().insert(xk));
                    let Stmt::Expr(e2) = &mut v[j] else { unreachable!() };
                    walk_mut(e2, &mut |y| {
                        if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == xk) {
                            let ln = y.line;
                            *y = rd.clone();
                            y.line = ln;
                            return true;
                        }
                        false
                    });
                }
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out, cnt);
                if let Some(b) = b {
                    walk(b, out, cnt);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out, cnt),
            _ => {}
        }
    }
    walk(body, &mut out, &cnt);
    out
}

pub fn cse_ifrow(body: &mut Stmt) -> Vec<VarRef> {
    IFROW_X.with(|m| m.borrow_mut().clear());
    let mut out = vec![];
    if std::env::var("NOIFROW").is_ok() {
        return out;
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, _) => {
                go(a, out);
                if let Some(b) = b { go(b, out); }
                // (the then arm's loop, first or after plain statements)
                let Stmt::Block(av, ..) = &mut **a else { return };
                let Some(fi) = av.iter().position(|x| matches!(x, Stmt::For(Some(_), ..))) else { return };
                let Stmt::For(Some(init), ..) = &av[fi] else { return };
                let mut sets: Vec<(String, Expr)> = vec![];
                crate::ast::walk_expr(init, &mut |x| {
                    if let ExprKind::Assign(None, l, r) = &x.kind {
                        if matches!(&l.kind, ExprKind::Var(v) if &*v.borrow().name == ".lh") && matches!(r.kind, ExprKind::Bin(BinOp::Mul, ..)) {
                            sets.push((sx(r), (**r).clone()));
                        }
                    }
                });
                for (key, m) in sets {
                    let ExprKind::Bin(_, xv, _) = &m.kind else { continue };
                    let ExprKind::Var(xv) = &strip_casts(xv).kind else { continue };
                    let xk = vkey(xv);
                    let mut n = 0;
                    crate::ast::walk_expr(c, &mut |x| if sx(x) == key { n += 1 });
                    if n == 0 { continue; }
                    let mut w = false;
                    for st in &av[..fi] {
                        each_expr(st, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { if matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == xk) { w = true; } }));
                    }
                    if w { continue; }
                    // (read wherever the test holds)
                    if sure_first(c, &|x| sx(x) == key, Some(true)) != Some(true) { continue; }
                    let mut t = atemp(&m.ty);
                    if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".cr".into(); }
                    t.line = c.line;
                    let mut first = true;
                    walk_mut(c, &mut |x| {
                        if first && sx(x) == key {
                            first = false;
                            let line = x.line;
                            *x = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(x.clone())), ty: m.ty.clone(), line };
                            return true;
                        }
                        false
                    });
                    let Stmt::For(Some(init), ..) = &mut av[fi] else { continue };
                    walk_mut(init, &mut |x| {
                        if let ExprKind::Assign(None, l, r) = &mut x.kind {
                            if matches!(&l.kind, ExprKind::Var(v) if &*v.borrow().name == ".lh") && sx(r) == key {
                                let line = r.line;
                                **r = t.clone();
                                r.line = line;
                                return true;
                            }
                        }
                        false
                    });
                    if let ExprKind::Var(x) = &t.kind { IFROW_X.with(|m| m.borrow_mut().insert(vkey(x))); out.push(x.clone()); }
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// Optimized: a kept index plus a constant read in an if's test and again
/// in its then arm: made once, in the test.
pub fn cse_ifplus(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    IFP_SPLIT.with(|m| m.borrow_mut().clear());
    if std::env::var("NOIFPLUS").is_ok() {
        return out;
    }
    // ((p + v) + k: the index part v + k)
    // (p + (v - k) / p + (v + k), a plain local's index: the same)
    fn inner(x: &Expr) -> Option<(&Expr, &Expr, i64)> {
        if std::env::var("NOIFPSUB").is_ok() { return None; }
        let ExprKind::Bin(BinOp::Add, p, ix) = &x.kind else { return None };
        if !x.ty.is_ptr() || !p.ty.is_ptr() { return None; }
        let ixs = strip_casts(ix);
        let ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub), a, k) = &ixs.kind else { return None };
        let k = const_val(strip_casts(k))?;
        if k == 0 { return None; }
        let ExprKind::Var(_) = &strip_casts(a).kind else { return None };
        Some((p, a, if *op == BinOp::Add { k } else { -k }))
    }
    fn key(x: &Expr) -> Option<(VKey, i64)> {
        if let Some((_, a, k)) = inner(x) {
            if IFP_DEPTH.with(|d| d.get()) > 0 && std::env::var("IFPLOOP").is_err() { return None; }
            let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
            let vb = v.borrow();
            if vb.name.starts_with('.') || vb.global || vb.storage == Storage::Static || vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || !vb.ty.is_integer() {
                return None;
            }
            return Some((vkey(v), k));
        }
        let ExprKind::Bin(BinOp::Add, pa, k) = &x.kind else { return None };
        let k = const_val(k)?;
        if !x.ty.is_ptr() || k == 0 { return None; }
        let ExprKind::Bin(BinOp::Add, p, a) = &pa.kind else { return None };
        if !p.ty.is_ptr() || a.ty.size(&Default::default()) != 2 { return None; }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        if !v.borrow().name.starts_with(".cs") {
            // (or a plain local: opt-in IFPLOC, stale: off costs nothing and
            // lowers distance)
            let vb = v.borrow();
            if std::env::var("IFPLOC").is_err() || vb.name.starts_with('.') || vb.global || vb.storage == Storage::Static || vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || !vb.ty.is_integer() {
                return None;
            }
        }
        Some((vkey(v), k))
    }
    fn split(x: &Expr, t: &Expr) -> Expr {
        if let Some((p, _, _)) = inner(x) {
            return Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(p.clone()), Box::new(t.clone())), ty: x.ty.clone(), line: x.line };
        }
        let ExprKind::Bin(_, pa, _) = &x.kind else { unreachable!() };
        let ExprKind::Bin(_, p, _) = &pa.kind else { unreachable!() };
        Expr { kind: ExprKind::Bin(BinOp::Add, p.clone(), Box::new(t.clone())), ty: x.ty.clone(), line: x.line }
    }
    fn idx(x: &Expr) -> Expr {
        if let Some((_, _, _)) = inner(x) {
            let ExprKind::Bin(_, _, ix) = &x.kind else { unreachable!() };
            return (**ix).clone();
        }
        let ExprKind::Bin(_, pa, k) = &x.kind else { unreachable!() };
        let ExprKind::Bin(_, _, a) = &pa.kind else { unreachable!() };
        Expr { kind: ExprKind::Bin(BinOp::Add, a.clone(), Box::new(konst(const_val(k).unwrap(), &a.ty))), ty: a.ty.clone(), line: x.line }
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, line) => {
                let line = *line;
                let mut cands: Vec<((VKey, i64), Expr)> = vec![];
                crate::ast::walk_expr(c, &mut |x| if let Some(k) = key(x) { if !cands.iter().any(|y| y.0 == k) { cands.push((k, x.clone())); } });
                for (k, m) in cands {
                    let mut n = 0;
                    let mut w = false;
                    each_expr(a, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                        if key(x) == Some(k) { n += 1; }
                        if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { if matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == k.0) { w = true; } }
                    }));
                    if n == 0 || w { continue; }
                    // (read wherever the test holds, else set ahead of it)
                    let unsure = sure_first(c, &|x| key(x) == Some(k), Some(true)) != Some(true);
                    let ix = idx(&m);
                    let mut t = atemp(&ix.ty);
                    if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".cp".into(); }
                    t.line = m.line;
                    let mut first = true;
                    let mut pre: Option<Expr> = None;
                    walk_mut(c, &mut |x| {
                        if first && key(x) == Some(k) {
                            first = false;
                            let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(idx(x))), ty: ix.ty.clone(), line: x.line };
                            // (a plain local's index: set ahead of the test,
                            // the element read through the temporary)
                            if unsure || inner(x).is_some() && std::env::var("NOIFPPRE").is_err() {
                                *x = split(x, &t);
                                pre = Some(set);
                            } else {
                                *x = split(x, &set);
                            }
                            return true;
                        }
                        false
                    });
                    if let Some(set) = pre {
                        let ty = c.ty.clone();
                        let l = c.line;
                        let old = std::mem::replace(c, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line: l });
                        *c = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(old)), ty, line: l };
                    }
                    stmt_exprs_mut(a, &mut |e| walk_mut(e, &mut |x| {
                        if key(x) == Some(k) { *x = split(x, &t); return true; }
                        false
                    }));
                    if let ExprKind::Var(x) = &t.kind { out.push(x.clone()); }
                    let mut cl = &*c;
                    while let ExprKind::Comma(_, r) = &cl.kind { cl = r; }
                    if matches!(&cl.kind, ExprKind::Bin(BinOp::LAnd, ..)) && std::env::var("NOIFPLAB").is_err() {
                        IFP_SPLIT.with(|m| m.borrow_mut().insert(line));
                    }
                }
                go(a, out);
                if let Some(b) = b { go(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => {
                IFP_DEPTH.with(|d| d.set(d.get() + 1));
                go(b, out);
                IFP_DEPTH.with(|d| d.set(d.get() - 1));
            }
            Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    IFP_DEPTH.with(|d| d.set(0));
    go(body, &mut out);
    out
}

thread_local! {
    static IFP_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Optimized: a kept row's member at a nonzero offset (`*(p + .csb).m`)
/// read where an if's test always reads, and again in its arms or the
/// statements after it (the row not set again): the row plus the offset
/// kept in a temporary set in the test (NOIFPMEM; rds_station_get).
thread_local! {
    /// (cse_ifpmem's temporaries)
    pub static IFPM_T: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
pub fn cse_ifpmem(body: &mut Stmt) -> Vec<VarRef> {
    IFPM_T.with(|m| m.borrow_mut().clear());
    let mut out = vec![];
    if std::env::var("NOIFPMEM").is_ok() {
        return out;
    }
    fn key(x: &Expr) -> Option<(VKey, u32)> {
        let ExprKind::Member(b, _, off, None) = &x.kind else { return None };
        if *off == 0 || x.ty.size(&Default::default()) != 1 { return None; }
        let ExprKind::Deref(p) = &b.kind else { return None };
        let ExprKind::Bin(BinOp::Add, pp, r) = &p.kind else { return None };
        if !pp.ty.is_ptr() || !matches!(strip_casts(pp).kind, ExprKind::Addr(_)) { return None; }
        let ExprKind::Var(v) = &r.kind else { return None };
        if !matches!(&*v.borrow().name, ".csb" | ".cset") { return None; }
        Some((vkey(v), *off))
    }
    fn writes(e: &Expr, k: VKey) -> bool {
        let mut w = false;
        crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { if matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == k) { w = true; } });
        w
    }
    fn rep(x: &mut Expr, t: Expr) {
        let ExprKind::Member(b, _, off, None) = &mut x.kind else { return };
        *off = 0;
        let ExprKind::Deref(p) = &mut b.kind else { return };
        let ExprKind::Bin(BinOp::Add, _, r) = &mut p.kind else { return };
        let line = r.line;
        **r = t;
        r.line = line;
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        for i in 0..v.len() {
            let Stmt::If(c, ..) = &v[i] else { continue };
            let mut cands: Vec<((VKey, u32), Expr)> = vec![];
            crate::ast::walk_expr(c, &mut |x| if let Some(k) = key(x) { if !cands.iter().any(|y| y.0 == k) { cands.push((k, x.clone())); } });
            for (k, m) in cands {
                let Stmt::If(c, a, b, _) = &v[i] else { unreachable!() };
                if sure_first(c, &|x| key(x) == Some(k), None) != Some(true) || writes(c, k.0) { continue; }
                let mut n = 0;
                let mut w = false;
                let mut cnt = |s: &Stmt, n: &mut usize, w: &mut bool| each_expr(s, &mut |e| { *w |= writes(e, k.0); crate::ast::walk_expr(e, &mut |x| *n += (key(x) == Some(k)) as usize); });
                cnt(a, &mut n, &mut w);
                if let Some(b) = b { cnt(b, &mut n, &mut w); }
                if w { continue; }
                let mut end = i + 1;
                while end < v.len() && matches!(v[end], Stmt::Expr(_)) {
                    let (mut n2, mut w2) = (0, false);
                    cnt(&v[end], &mut n2, &mut w2);
                    if w2 { break; }
                    n += n2;
                    end += 1;
                }
                if n == 0 { continue; }
                let ExprKind::Var(cv) = &{ let ExprKind::Member(b, ..) = &m.kind else { unreachable!() }; let ExprKind::Deref(p) = &b.kind else { unreachable!() }; let ExprKind::Bin(_, _, r) = &p.kind else { unreachable!() }; (**r).clone() }.kind else { unreachable!() };
                let cty = cv.borrow().ty.clone();
                let mut t = atemp(&cty);
                if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".cp".into(); }
                t.line = m.line;
                let cvar = Expr { kind: ExprKind::Var(cv.clone()), ty: cty.clone(), line: m.line };
                let sum = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(cvar), Box::new(konst(k.1 as i64, &cty))), ty: cty.clone(), line: m.line };
                let set = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(sum)), ty: cty.clone(), line: m.line };
                let mut first = true;
                if let Stmt::If(c, ..) = &mut v[i] {
                    walk_mut(c, &mut |x| { if key(x) == Some(k) { rep(x, if first { set.clone() } else { t.clone() }); first = false; return true; } false });
                }
                let mut f = |e: &mut Expr| walk_mut(e, &mut |x| { if key(x) == Some(k) { rep(x, t.clone()); return true; } false });
                if let Stmt::If(_, a, b, _) = &mut v[i] {
                    stmt_exprs_mut(a, &mut f);
                    if let Some(b) = b { stmt_exprs_mut(b, &mut f); }
                }
                for j in i + 1..end { stmt_exprs_mut(&mut v[j], &mut f); }
                if let ExprKind::Var(x) = &t.kind { IFPM_T.with(|m| m.borrow_mut().insert(vkey(x))); out.push(x.clone()); }
            }
        }
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                run(v, out);
                v.iter_mut().for_each(|x| go(x, out));
            }
            Stmt::If(_, a, b, _) => {
                go(a, out);
                if let Some(b) = b { go(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// Optimized: `*p op= c ? a : b` (a long through a pointer): the pointer,
/// the old value and the conditional's value each made into a temporary of
/// its own, then combined and stored.
pub fn cse_crmw(body: &mut Stmt, keep_ptr: bool) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOCRMW").is_ok() {
        return out;
    }
    fn named(ty: &Ty, n: &str, line: u32) -> Expr {
        let mut t = atemp(ty);
        if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = n.into(); }
        t.line = line;
        t
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>, kp: bool) {
        match s {
            Stmt::Block(v, ..) => {
                let mut nv = Vec::with_capacity(v.len());
                for mut x in std::mem::take(v) {
                    let mut done = false;
                    if let Stmt::Expr(e) = &x {
                        if let ExprKind::Assign(Some(op), l, r) = &e.kind {
                            let c = strip_casts(r);
                            if matches!(op, BinOp::Or | BinOp::And | BinOp::Xor) && matches!(c.kind, ExprKind::Cond(..)) && l.ty.size(&Default::default()) == 4 && !l.ty.is_float() {
                                if let ExprKind::Deref(p) = &l.kind {
                                    let (bp, _) = crate::codegen::split_disp(p);
                                    if bp.ty.is_ptr() && !matches!(&bp.kind, ExprKind::Var(v) if !v.borrow().global) && bp.ty.size(&Default::default()) == 2 && crate::codegen::expr_pure(bp) {
                                        let line = e.line;
                                        let t1 = named(&bp.ty, ".ra", line);
                                        let t2 = named(&l.ty, ".rb", line);
                                        let t3 = named(&c.ty, ".rc", line);
                                        let key = sx(bp);
                                        let mut l2 = (**l).clone();
                                        // (-K SIZE: the pointer read again for the store)
                                        let mut hit = !kp;
                                        walk_mut(&mut l2, &mut |y| {
                                            if !hit && sx(y) == key { hit = true; let ln = y.line; *y = t1.clone(); y.line = ln; return true; }
                                            false
                                        });
                                        if hit {
                                            let asg = |a: &Expr, b: Expr, ty: &Ty| Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(a.clone()), Box::new(b)), ty: ty.clone(), line });
                                            let a1 = Expr { kind: ExprKind::Assign(None, Box::new(t1.clone()), Box::new(bp.clone())), ty: bp.ty.clone(), line };
                                            let a2 = Expr { kind: ExprKind::Assign(None, Box::new(t2.clone()), Box::new((**l).clone())), ty: l.ty.clone(), line };
                                            let a3 = Expr { kind: ExprKind::Assign(None, Box::new(t3.clone()), Box::new(c.clone())), ty: c.ty.clone(), line };
                                            let widen = c.ty.size(&Default::default()) < l.ty.size(&Default::default());
                                            let t3c = if widen { Expr { kind: ExprKind::Cast(Box::new(t3.clone()), true), ty: l.ty.clone(), line } } else { t3.clone() };
                                            let (xa, xb) = if widen { (t3c, t2.clone()) } else { (t2.clone(), t3c) };
                                            let val = Expr { kind: ExprKind::Bin(*op, Box::new(xa), Box::new(xb)), ty: l.ty.clone(), line };
                                            let a4 = Expr { kind: ExprKind::Assign(None, Box::new(l2), Box::new(val)), ty: l.ty.clone(), line };
                                            // (one line: the later parts unmarked)
                                            let mut first = true;
                                            for mut a in if kp { vec![a1, a2, a3, a4] } else { vec![a2, a3, a4] } {
                                                if !first { a.line = 0; }
                                                first = false;
                                                nv.push(Stmt::Expr(a));
                                            }
                                            for t in [&t1, &t2, &t3] { if !kp && std::ptr::eq(t, &t1) { continue; } if let ExprKind::Var(x) = &t.kind { out.push(x.clone()); } }
                                            done = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !done {
                        go(&mut x, out, kp);
                        nv.push(x);
                    }
                }
                *v = nv;
            }
            Stmt::If(_, a, b, _) => { go(a, out, kp); if let Some(b) = b { go(b, out, kp); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out, kp),
            _ => {}
        }
    }
    go(body, &mut out, keep_ptr);
    out
}

/// Optimized: `*p op= k` (a long through a parameter pointer) followed in
/// its block by a statement holding the only other `*p |= c` (or `&=`), with
/// no call, no other read of p and no store other than to a local between:
/// the first's value kept in a temporary, the second made from it.
pub fn cse_lfwd(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOLFWD").is_ok() {
        return out;
    }
    fn target(e: &Expr) -> Option<(VKey, BinOp)> {
        let ExprKind::Assign(Some(op), l, r) = &e.kind else { return None };
        if l.ty.size(&Default::default()) != 4 || l.ty.is_float() || const_val(strip_casts(r)).is_none() { return None; }
        let ExprKind::Deref(p) = &l.kind else { return None };
        let ExprKind::Var(v) = &strip_casts(p).kind else { return None };
        let b = v.borrow();
        if b.global || !b.param || b.addr_taken { return None; }
        Some((vkey(v), *op))
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                for x in v.iter_mut() { go(x, out); }
                for i in 0..v.len() {
                    let Stmt::Expr(e1) = &v[i] else { continue };
                    let Some((pk, _)) = target(e1) else { continue };
                    // (the later statements: one `*p |= c`, nothing else of p)
                    let mut n2 = 0;
                    let mut other = false;
                    for y in &v[i + 1..] {
                        each_expr(y, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                            match &x.kind {
                                ExprKind::Call(..) => other = true,
                                ExprKind::Assign(op, l, _) => {
                                    if let Some((k, o)) = target(x) {
                                        if k == pk && matches!(o, BinOp::Or | BinOp::And) && op.is_some() { n2 += 1; return; }
                                    }
                                    if !matches!(&strip_casts(l).kind, ExprKind::Var(w) if { let b = w.borrow(); !b.global && !b.addr_taken && !b.ty.is_array() && !b.ty.is_struct() }) { other = true; }
                                }
                                ExprKind::IncDec(_, _, l) => {
                                    if !matches!(&strip_casts(l).kind, ExprKind::Var(w) if { let b = w.borrow(); !b.global && !b.addr_taken }) { other = true; }
                                }
                                _ => {}
                            }
                        }));
                    }
                    let mut reads = 0;
                    for y in &v[i + 1..] { each_expr(y, &mut |e| crate::ast::walk_expr(e, &mut |x| reads += matches!(&x.kind, ExprKind::Var(w) if vkey(w) == pk) as usize)); }
                    if other || n2 != 1 || reads != 1 { continue; }
                    let Stmt::Expr(e1) = &v[i] else { continue };
                    let ExprKind::Assign(Some(op1), l1, r1) = &e1.kind else { continue };
                    let line = e1.line;
                    let mut t = atemp(&l1.ty);
                    if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".lf".into(); }
                    t.line = line;
                    let val = Expr { kind: ExprKind::Bin(*op1, l1.clone(), r1.clone()), ty: l1.ty.clone(), line };
                    let a1 = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(val)), ty: l1.ty.clone(), line };
                    let a2 = Expr { kind: ExprKind::Assign(None, l1.clone(), Box::new(t.clone())), ty: l1.ty.clone(), line: 0 };
                    let tt = t.clone();
                    for y in v[i + 1..].iter_mut() {
                        stmt_exprs_mut(y, &mut |e| walk_mut(e, &mut |x| {
                            if let Some((k, o)) = target(x) {
                                if k == pk && matches!(o, BinOp::Or | BinOp::And) {
                                    let ExprKind::Assign(Some(op2), l2, r2) = &x.kind else { return false };
                                    let ln = x.line;
                                    let val = Expr { kind: ExprKind::Bin(*op2, Box::new(tt.clone()), r2.clone()), ty: l2.ty.clone(), line: ln };
                                    *x = Expr { kind: ExprKind::Assign(None, l2.clone(), Box::new(val)), ty: l2.ty.clone(), line: ln };
                                    return true;
                                }
                            }
                            false
                        }));
                    }
                    v[i] = Stmt::Expr(a1);
                    v.insert(i + 1, Stmt::Expr(a2));
                    if let ExprKind::Var(x) = &t.kind { out.push(x.clone()); }
                    break;
                }
            }
            Stmt::If(_, a, b, _) => { go(a, out); if let Some(b) = b { go(b, out); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// -K SIZE / -O 4: a statement setting a kept scaled index first and a kept
/// long row within: the row set first (NOLCF4)
pub fn lc_hoist(body: &mut Stmt) {
    LCH4.with(|m| m.borrow_mut().clear());
    let lvl = OPT_LEVEL.with(|l| l.get());
    if std::env::var("NOLCF4").is_ok() || std::env::var("NOLCRL3").is_ok() || lvl < 1 || lvl < 4 && std::env::var("NOLCF1").is_ok() {
        return;
    }
    fn go(s: &mut Stmt) {
        match s {
            Stmt::Expr(e) => {
                let ExprKind::Comma(a, b) = &mut e.kind else { return };
                let csb = match &strip_casts(a).kind { ExprKind::Assign(None, l, _) => match &strip_casts(l).kind { ExprKind::Var(v) if &*v.borrow().name == ".csb" => Some(vkey(v)), _ => None }, _ => None };
                let Some(ck) = csb else { return };
                let mut found: Option<Expr> = None;
                let mut n = 0;
                crate::ast::walk_expr(b, &mut |x| if let ExprKind::Assign(None, l, r) = &x.kind { if let ExprKind::Var(v) = &strip_casts(l).kind { if &*v.borrow().name == ".lc" && LROW_T.with(|m| m.borrow().contains(&vkey(v))) && !mentions(r, ck) { n += 1; found = Some(x.clone()); } } });
                let Some(def) = found.filter(|_| n == 1) else { return };
                let ExprKind::Assign(_, lv, _) = &def.kind else { return };
                let lv = (**lv).clone();
                if let ExprKind::Var(v) = &strip_casts(&lv).kind { LCH4.with(|m| m.borrow_mut().insert(vkey(v))); }
                walk_mut(b, &mut |x| {
                    if matches!(&x.kind, ExprKind::Assign(None, l, _) if crate::codegen::same_lvalue(l, &lv)) {
                        let line = x.line;
                        *x = lv.clone();
                        x.line = line;
                        return true;
                    }
                    false
                });
                let line = e.line;
                let ty = e.ty.clone();
                if OPT_LEVEL.with(|l| l.get()) >= 4 {
                    let inner = Expr { kind: ExprKind::Comma(a.clone(), b.clone()), ty: ty.clone(), line };
                    *e = Expr { kind: ExprKind::Comma(Box::new(def), Box::new(inner)), ty, line };
                } else {
                    let inner = Expr { kind: ExprKind::Comma(Box::new(def), b.clone()), ty: ty.clone(), line };
                    *e = Expr { kind: ExprKind::Comma(a.clone(), Box::new(inner)), ty, line };
                }
            }
            Stmt::Block(v, ..) => v.iter_mut().for_each(go),
            Stmt::If(_, a, b, _) => { go(a); if let Some(b) = b { go(b); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b),
            _ => {}
        }
    }
    go(body);
}

pub fn cse_ldiv(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOLCSE").is_ok() {
        return out;
    }
    fn key(x: &Expr) -> bool {
        let ExprKind::Bin(BinOp::Div | BinOp::Mod, a, c) = &x.kind else { return false };
        x.ty.size(&Default::default()) == 4 && !x.ty.is_float() && const_val(strip_casts(c)).is_some()
            && matches!(&strip_casts(a).kind, ExprKind::Var(v) if { let b = v.borrow(); b.ty.q & Q_VOLATILE == 0 && !b.addr_taken })
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                for i in 0..v.len() {
                    walk(&mut v[i], out);
                }
                for i in 0..v.len().saturating_sub(1) {
                    let (Stmt::Expr(e1), Stmt::Expr(e2)) = (&v[i], &v[i + 1]) else { continue };
                    let mut c1: Vec<Expr> = vec![];
                    crate::ast::walk_expr(e1, &mut |x| if key(x) { c1.push(x.clone()) });
                    let mut hit: Option<Expr> = None;
                    for c in &c1 {
                        let mut f = false;
                        crate::ast::walk_expr(e2, &mut |x| f |= key(x) && crate::codegen::same_lvalue(x, c) == false && sx(x) == sx(c));
                        if f { hit = Some(c.clone()); break; }
                    }
                    let Some(c) = hit else { continue };
                    let ExprKind::Bin(_, a, _) = &c.kind else { continue };
                    let ExprKind::Var(av) = &strip_casts(a).kind else { continue };
                    let ak = vkey(av);
                    let mut wr = false;
                    crate::ast::walk_expr(e1, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { wr |= matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == ak) });
                    if wr { continue; }
                    let mut t = atemp(&c.ty);
                    if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".lc".into(); }
                    t.line = c.line;
                    let key_s = sx(&c);
                    let mut first = true;
                    let tt = t.clone();
                    let mut rep = |e: &mut Expr, first: &mut bool| {
                        walk_mut(e, &mut |x| {
                            if key(x) && sx(x) == key_s {
                                let line = x.line;
                                if *first {
                                    *first = false;
                                    let old = x.clone();
                                    *x = Expr { kind: ExprKind::Assign(None, Box::new(tt.clone()), Box::new(old)), ty: tt.ty.clone(), line };
                                } else {
                                    *x = tt.clone();
                                    x.line = line;
                                }
                                return true;
                            }
                            false
                        })
                    };
                    let (s0, s1) = (v[i].clone(), v[i + 1].clone());
                    if let Stmt::Expr(e) = &mut v[i] { rep(e, &mut first); }
                    if let Stmt::Expr(e) = &mut v[i + 1] { rep(e, &mut first); }
                    // (a read reached around the set: as it was)
                    if let (Stmt::Expr(e1), Stmt::Expr(e2), ExprKind::Var(x), true) = (&v[i], &v[i + 1], &t.kind, std::env::var("NOCSELAB2").is_err()) {
                        let tk = vkey(x);
                        let mut bad = false;
                        let (a, b) = set_flow(e1, tk, false, &mut bad);
                        set_flow(e2, tk, a && b, &mut bad);
                        if bad {
                            v[i] = s0;
                            v[i + 1] = s1;
                            continue;
                        }
                    }
                    if let ExprKind::Var(x) = &t.kind { out.push(x.clone()); }
                }
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b { walk(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

thread_local! {
    /// (cse_block's keys that are globals)
    static CSB_GLOB: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
/// A global's product by a constant read in an if's test (where the then
/// arm is reached only through it) and again by the then arm's first
/// statement, nothing called or the global written between: kept in a
/// temporary set in the test (NOIFGPROD; rds_group_0).
thread_local! {
    /// (cse_ifgprod's temporaries for a local's product)
    pub static IFL_T: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
pub fn cse_ifgprod(body: &mut Stmt) -> Vec<VarRef> {
    IFL_T.with(|m| m.borrow_mut().clear());
    let mut out = vec![];
    if std::env::var("NOIFGPROD").is_ok() {
        return out;
    }
    fn key_of(x: &Expr, loc: bool) -> Option<(VKey, i64)> {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let k = const_val(c)?;
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        let g = vb.global || vb.storage == Storage::Static;
        if loc && (g || vb.name.starts_with('.')) || !loc && !g || vb.addr_taken || vb.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) != 0 || !vb.ty.is_integer() {
            return None;
        }
        Some((vkey(v), k))
    }
    // (the product's first read on the way to the then arm, in order;
    // false: a call or store before it)
    fn find(c: &Expr, loc: bool) -> Option<Expr> {
        match &c.kind {
            ExprKind::Bin(BinOp::LAnd, a, b) => find(a, loc).or_else(|| find(b, loc)),
            // (a local's: the first operand of an or, always worked out)
            ExprKind::Bin(BinOp::LOr, a, _) if loc => find(a, loc),
            ExprKind::Bin(BinOp::LOr, ..) | ExprKind::Cond(..) => None,
            _ => {
                let mut bad = false;
                let mut hit = None;
                crate::ast::walk_expr(c, &mut |x| {
                    bad |= matches!(x.kind, ExprKind::Assign(..) | ExprKind::IncDec(..)) || !loc && matches!(x.kind, ExprKind::Call(..));
                    if hit.is_none() && key_of(x, loc).is_some() { hit = Some(x.clone()); }
                });
                if bad { None } else { hit }
            }
        }
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, _) => {
                // (a local's product, calls allowed: NOIFLPROD)
                let lp = std::env::var("NOIFLPROD").is_err();
                let fx = find(c, false).map(|x| (x, false)).or_else(|| if lp { find(c, true).map(|x| (x, true)) } else { None });
                if let Some((x, loc)) = fx {
                    let k = key_of(&x, loc);
                    let mut bad = false;
                    crate::ast::walk_expr(c, &mut |y| bad |= matches!(y.kind, ExprKind::Assign(..) | ExprKind::IncDec(..)) || !loc && matches!(y.kind, ExprKind::Call(..)));
                    let first: Option<&mut Expr> = match &mut **a {
                        Stmt::Block(v, ..) => v.iter_mut().find(|y| !matches!(y, Stmt::Empty(_))).and_then(|y| if let Stmt::Expr(e) = y { Some(e) } else { None }),
                        Stmt::Expr(e) => Some(e),
                        _ => None,
                    };
                    if let (false, Some(e)) = (bad, first) {
                        let mut n = 0;
                        crate::ast::walk_expr(e, &mut |y| n += (key_of(y, loc) == k) as usize);
                        // (any call the statement's own, made after its arguments; the global not set)
                        let mut calls = 0;
                        let mut set_g = false;
                        // (the statement's own store made last, to a place not using the
                        // product (NOIFGPST))
                        let own: *const Expr = if std::env::var("NOIFGPST").is_err() && matches!(&e.kind, ExprKind::Assign(None, l, _) if { let mut h = false; crate::ast::walk_expr(l, &mut |y| h |= key_of(y, loc) == k); !h }) { &*e as *const Expr } else { std::ptr::null() };
                        crate::ast::walk_expr(e, &mut |y| match &y.kind {
                            ExprKind::Call(..) => calls += 1,
                            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) if y as *const Expr != own => set_g |= !matches!(&strip_casts(l).kind, ExprKind::Var(q) if !q.borrow().global && q.borrow().storage != Storage::Static && !(loc && k.is_some_and(|k| vkey(q) == k.0))),
                            _ => {}
                        });
                        let top_call = match &e.kind { ExprKind::Call(..) => true, ExprKind::Assign(None, _, r) => matches!(strip_casts(r).kind, ExprKind::Call(..)), _ => false };
                        // (a local's: no element of the test read again by the statement, a kept value's)
                        if loc && n > 0 {
                            let mut els: std::collections::HashSet<String> = Default::default();
                            crate::ast::walk_expr(c, &mut |y| if matches!(y.kind, ExprKind::Member(..) | ExprKind::Deref(..)) && (y.ty.is_integer() || y.ty.is_ptr()) { let mut h = false; crate::ast::walk_expr(y, &mut |z| h |= key_of(z, true) == k); if h { els.insert(sx(y)); } });
                            crate::ast::walk_expr(e, &mut |y| if els.contains(&sx(y)) { set_g = true; });
                        }
                        if n > 0 && !set_g && (calls == 0 || calls == 1 && top_call || loc) {
                            let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".csb".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7900 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
                            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
                            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
                            // (reads in the arm's statement before any call it makes: arguments are)
                            walk_mut(e, &mut |y| { if key_of(y, loc) == k { let l = y.line; *y = tvar.clone(); y.line = l; return true; } false });
                            let mut first = true;
                            if loc { IFL_T.with(|m| m.borrow_mut().insert(vkey(&tv))); }
                            walk_mut(c, &mut |y| { if key_of(y, loc) == k { let l = y.line; *y = if first { set.clone() } else { tvar.clone() }; y.line = l; first = false; return true; } false });
                            out.push(tv);
                        }
                    }
                }
                let Stmt::If(_, a, b, _) = s else { unreachable!() };
                go(a, out);
                if let Some(b) = b { go(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// A far row's offset (a local's long product by a constant) read in an
/// if's test and again in the test of an if among its then arm's plain
/// statements, the local not set nor anything called between: kept in a
/// temporary set in the test (NOIFLROW; src_key).
pub fn cse_iflrow(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOIFLROW").is_ok() {
        return out;
    }
    fn key_of(x: &Expr) -> Option<String> {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let k = const_val(c)?;
        if k < 2 || x.ty.size(&Default::default()) != 4 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        if vb.global || vb.storage == Storage::Static || vb.name.starts_with('.') || vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || !vb.ty.is_integer() {
            return None;
        }
        Some(sx(x))
    }
    fn bad(e: &Expr) -> bool {
        let mut b = false;
        crate::ast::walk_expr(e, &mut |y| b |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Cond(..)));
        b
    }
    fn writes_any(e: &Expr) -> bool {
        let mut w = false;
        crate::ast::walk_expr(e, &mut |y| w |= matches!(y.kind, ExprKind::IncDec(..)) || matches!(&y.kind, ExprKind::Assign(_, l, _) if !matches!(&strip_casts(l).kind, ExprKind::Var(q) if !q.borrow().global && !q.borrow().name.starts_with('.') && q.borrow().storage != Storage::Static)));
        w
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, _) => {
                let mut key = None;
                if !bad(c) {
                    crate::ast::walk_expr(c, &mut |y| if key.is_none() { key = key_of(y).map(|k| (k, y.clone())); });
                }
                if let Some((k, x)) = key {
                    let mut wr = false;
                    crate::ast::walk_expr(c, &mut |y| wr |= matches!(y.kind, ExprKind::Assign(..) | ExprKind::IncDec(..)));
                    let at: Option<usize> = match &**a {
                        Stmt::Block(v, ..) if !wr => {
                            let mut r = None;
                            for (i, st) in v.iter().enumerate() {
                                match st {
                                    Stmt::Empty(_) => {}
                                    Stmt::Expr(e) => {
                                        let mut n = 0;
                                        crate::ast::walk_expr(e, &mut |y| n += (key_of(y).as_deref() == Some(&*k)) as usize);
                                        if n > 0 || bad(e) || writes_any(e) { break; }
                                    }
                                    Stmt::If(c2, ..) => {
                                        let mut n = 0;
                                        crate::ast::walk_expr(c2, &mut |y| n += (key_of(y).as_deref() == Some(&*k)) as usize);
                                        if n > 0 && !bad(c2) {
                                            let mut w2 = false;
                                            crate::ast::walk_expr(c2, &mut |y| w2 |= matches!(y.kind, ExprKind::Assign(..) | ExprKind::IncDec(..)));
                                            if !w2 { r = Some(i); }
                                        }
                                        break;
                                    }
                                    _ => break,
                                }
                            }
                            r
                        }
                        _ => None,
                    };
                    if let Some(i) = at {
                        let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".ilr".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 9300 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
                        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
                        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
                        let mut first = true;
                        walk_mut(c, &mut |y| { if key_of(y).as_deref() == Some(&*k) { let l = y.line; *y = if first { set.clone() } else { tvar.clone() }; y.line = l; first = false; return true; } false });
                        if let Stmt::Block(v, ..) = &mut **a {
                            if let Stmt::If(c2, ..) = &mut v[i] {
                                walk_mut(c2, &mut |y| { if key_of(y).as_deref() == Some(&*k) { let l = y.line; *y = tvar.clone(); y.line = l; return true; } false });
                            }
                        }
                        out.push(tv);
                    }
                }
                let Stmt::If(_, a, b, _) = s else { unreachable!() };
                go(a, out);
                if let Some(b) = b { go(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

pub fn cse_block(body: &mut Stmt) -> Vec<VarRef> {
    CSB_GLOB.with(|m| m.borrow_mut().clear());
    CSEB_USES.with(|m| m.borrow_mut().clear());
    CSB_ELSE.with(|m| m.borrow_mut().clear());
    CSB_IDX.with(|m| m.borrow_mut().clear());
    CSEB_LAST.with(|m| m.borrow_mut().clear());
    CSB_DERIV.with(|m| m.borrow_mut().clear());
    CSB_ORD.with(|m| m.borrow_mut().clear());
    CSB_COPY.with(|m| m.borrow_mut().clear());
    CSB_HI.with(|m| m.borrow_mut().clear());
    LC3_CSB.with(|m| m.borrow_mut().clear());
    LCF4.with(|m| m.borrow_mut().clear());
    CSB_LOFF.with(|m| m.borrow_mut().clear());
    CSB_LOFFP.with(|m| m.borrow_mut().clear());
    let mut out = vec![];
    if std::env::var("NOCSEB").is_ok() {
        return out;
    }
    // (an index plus or less a constant, scaled: the same row, the
    // constant scaled apart)
    fn key_off(x: &Expr) -> Option<((VKey, i64), i64)> {
        if let Some(k) = key_of(x) {
            return Some((k, 0));
        }
        if std::env::var("NOCSBOFF").is_ok() {
            return None;
        }
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub), y, d) = &strip_casts(a).kind else { return None };
        let d = const_val(d)?;
        let d = if *op == BinOp::Sub { -d } else { d };
        let ExprKind::Var(v) = &strip_casts(y).kind else { return None };
        let vb = v.borrow();
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || vb.global || vb.storage == Storage::Static || !vb.ty.is_integer() || vb.name.starts_with('.') {
            return None;
        }
        Some(((vkey(v), k), d * k))
    }
    // (two locals' sum, scaled (NOCSB2V; lcd_send_seg_a): keyed by both)
    fn key3_off(x: &Expr) -> Option<((VKey, VKey, i64), i64)> {
        if let Some(((v, k), off)) = key_off(x) {
            return Some(((v, std::ptr::null(), k), off));
        }
        if std::env::var("NOCSB2V").is_ok() {
            return None;
        }
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Bin(BinOp::Add, y, z) = &strip_casts(a).kind else { return None };
        let ok = |e: &Expr| -> Option<VKey> {
            let ExprKind::Var(v) = &strip_casts(e).kind else { return None };
            let vb = v.borrow();
            if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || vb.global || vb.storage == Storage::Static || !vb.ty.is_integer() || vb.name.starts_with('.') {
                return None;
            }
            Some(vkey(v))
        };
        let (p, q) = (ok(y)?, ok(z)?);
        if p == q {
            return None;
        }
        Some(((p, q, k), 0))
    }
    fn key3(x: &Expr) -> Option<(VKey, VKey, i64)> {
        if let Some((v, k)) = key_of(x) {
            return Some((v, std::ptr::null(), k));
        }
        key3_off(x).map(|z| z.0)
    }
    fn writes3(e: &Expr, k: (VKey, VKey, i64)) -> bool {
        writes(e, k.0) || !k.1.is_null() && writes(e, k.1)
    }
    fn key_of(x: &Expr) -> Option<(VKey, i64)> {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        // (a global too, opt-in: nothing called while kept)
        let g = (vb.global || vb.storage == Storage::Static) && gl_ok() && vb.ty.q & (Q_IO | Q_FAR) == 0;
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || (vb.global || vb.storage == Storage::Static) && !g || !vb.ty.is_integer() || vb.name.starts_with('.') {
            return None;
        }
        if g {
            CSB_GLOB.with(|m| m.borrow_mut().insert(vkey(v)));
        }
        Some((vkey(v), k))
    }
    fn gl_ok() -> bool {
        std::env::var("CSBG").is_ok()
    }
    fn writes(e: &Expr, k: VKey) -> bool {
        let mut w = false;
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                if matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == k) {
                    w = true;
                }
            }
            if matches!(&x.kind, ExprKind::Call(..)) {
                // (a call: a local's value kept; a global's not)
                w |= CSB_GLOB.with(|m| m.borrow().contains(&k));
            }
        });
        w
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        let mut i = 0;
        while i < v.len() {
            if sx_ref(&v[i]).is_none() {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < v.len() && sx_ref(&v[j]).is_some() {
                j += 1;
            }
            // the run v[i..j]: each key's statements, up to a write of its variable
            let mut done: Vec<(VKey, VKey, i64)> = vec![];
            for a in i..j {
                let Some(e) = sx_ref(&v[a]) else { continue };
                let mut keys: Vec<((VKey, VKey, i64), Expr)> = vec![];
                crate::ast::walk_expr(e, &mut |x| {
                    if let Some(k) = key3(x) {
                        if !keys.iter().any(|y| y.0 == k) {
                            keys.push((k, x.clone()));
                        }
                    }
                });
                for (k, x) in keys {
                    if done.contains(&k) {
                        continue;
                    }
                    done.push(k);
                    // later statements using it, before a write
                    let mut n = 0;
                    let mut last = a;
                    let mut wrote = false;
                    for b in a..j {
                        let Some(e) = sx_ref(&v[b]) else { break };
                        let mut c = 0;
                        crate::ast::walk_expr(e, &mut |y| c += (key3_off(y).map(|z| z.0) == Some(k)) as usize);
                        n += c;
                        if c > 0 {
                            last = b;
                        }
                        if writes3(e, k) {
                            wrote = true;
                            break;
                        }
                    }
                    // (an if right after the run, the index not written in
                    // it: its test and arms too)
                    let mut ext = false;
                    if !wrote && j < v.len() && std::env::var("NOCSBXIF").is_err() && matches!(v[j], Stmt::If(..)) {
                        let mut w = false;
                        let mut c = 0;
                        each_expr(&v[j], &mut |e| { w |= writes3(e, k); crate::ast::walk_expr(e, &mut |y| c += (key3_off(y).map(|z| z.0) == Some(k)) as usize); });
                        if !w && c > 0 {
                            n += c;
                            ext = true;
                        }
                    }
                    if n < 2 || last == a && n < 2 {
                        continue;
                    }
                    if CSB_SKIP.with(|m| m.borrow().contains(&x.line)) {
                        continue;
                    }
                    let t = Var {
                        name: ".csb".into(),
                        ty: x.ty.clone(),
                        storage: Storage::Auto,
                        global: false,
                        defined: true,
                        has_init: false,
                        offset: 0,
                        param: false,
                        id: u32::MAX - 5000 - out.len() as u32,
                        used: true,
                        label: None,
                        line: x.line,
                        file: 0,
                        init: None,
                        addr_taken: false,
                        ord: 0,
                        referenced: true,
                        implicit: false,
                        implicit_read: 0,
                    };
                    let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(t));
                    let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
                    for b in a..=last {
                        if let Some(e) = sx_mut(&mut v[b]) {
                            walk_mut(e, &mut |y| {
                                if let Some((kk, off)) = key3_off(y) {
                                    if kk == k {
                                        let line = y.line;
                                        let ty = y.ty.clone();
                                        *y = tvar.clone();
                                        y.line = line;
                                        if off != 0 {
                                            *y = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(y.clone()), Box::new(konst(off, &ty))), ty, line };
                                        }
                                        return true;
                                    }
                                }
                                false
                            });
                        }
                    }
                    if ext {
                        stmt_exprs_mut(&mut v[j], &mut |e| walk_mut(e, &mut |y| {
                            if let Some((kk, off)) = key3_off(y) {
                                if kk == k {
                                    let line = y.line;
                                    let ty = y.ty.clone();
                                    *y = tvar.clone();
                                    y.line = line;
                                    if off != 0 {
                                        *y = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(y.clone()), Box::new(konst(off, &ty))), ty, line };
                                    }
                                    return true;
                                }
                            }
                            false
                        }));
                    }
                    // (the row read plain, then at one constant offset at
                    // least twice: the offset row made from it in its place
                    // once its plain reads are done, those read through a
                    // copy when more than one (NOCSBOFFROW))
                    let mut extra: Vec<VarRef> = vec![];
                    if !ext && std::env::var("NOCSBOFFROW").is_err() {
                        let tk0 = vkey(&tv);
                        let is_t = |y: &Expr| matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk0);
                        let offk = |y: &Expr| -> Option<i64> { if let ExprKind::Bin(BinOp::Add, p, q) = &y.kind { if matches!(&p.kind, ExprKind::Var(w) if vkey(w) == tk0) { return const_val(q); } } None };
                        // per statement: (plain reads, offset reads with their offsets)
                        let mut per: Vec<(usize, usize, Vec<i64>)> = vec![];
                        for b in a..=last {
                            let Some(e) = sx_ref(&v[b]) else { continue };
                            let (mut n0, mut ks) = (0usize, vec![]);
                            fn go(e: &Expr, is_t: &dyn Fn(&Expr) -> bool, offk: &dyn Fn(&Expr) -> Option<i64>, n0: &mut usize, ks: &mut Vec<i64>) {
                                if let Some(k) = offk(e) { ks.push(k); return; }
                                if is_t(e) { *n0 += 1; return; }
                                crate::ast::walk_children(e, &mut |c| go(c, is_t, offk, n0, ks));
                            }
                            go(e, &is_t, &offk, &mut n0, &mut ks);
                            per.push((b, n0, ks));
                        }
                        let n0: usize = per.iter().map(|p| p.1).sum();
                        let mut kk: Vec<i64> = per.iter().flat_map(|p| p.2.iter().copied()).collect();
                        let nk = kk.len();
                        kk.dedup();
                        let first_k = per.iter().position(|p| !p.2.is_empty());
                        let last_0 = per.iter().rposition(|p| p.1 > 0);
                        if kk.len() == 1 && nk >= 2 && n0 >= 1 && matches!((first_k, last_0), (Some(f), Some(l)) if l < f) && per.iter().all(|p| p.1 == 0 || p.2.is_empty())
                            // (each a store through it, nothing read through it)
                            && per.iter().all(|p| p.1 == 0 && p.2.is_empty() || matches!(sx_ref(&v[p.0]).map(|e| &e.kind), Some(ExprKind::Assign(None, _, r)) if { let mut m = false; crate::ast::walk_expr(r, &mut |y| m |= is_t(y)); !m })) {
                            let kv = kk[0];
                            let mk = |nm: &str, id: u32| -> VarRef { let b = tv.borrow(); std::rc::Rc::new(std::cell::RefCell::new(Var { name: nm.into(), ty: b.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id, used: true, label: None, line: b.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 })) };
                            let t2 = mk(".csb", u32::MAX - 5500 - out.len() as u32);
                            let t2e = Expr { kind: ExprKind::Var(t2.clone()), ty: x.ty.clone(), line: x.line };
                            let fk = per[first_k.unwrap()].0;
                            let mut t2last = 0u32;
                            for p in per.iter().filter(|p| !p.2.is_empty()) {
                                if let Some(e) = sx_mut(&mut v[p.0]) {
                                    walk_mut(e, &mut |y| { if offk(y).is_some() { let l = y.line; *y = t2e.clone(); y.line = l; t2last = l; return true; } false });
                                }
                            }
                            if let Some(e) = sx_mut(&mut v[fk]) {
                                let line = e.line;
                                let ty = e.ty.clone();
                                let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
                                let sum = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(tvar.clone()), Box::new(konst(kv, &x.ty))), ty: x.ty.clone(), line };
                                let set = Expr { kind: ExprKind::Assign(None, Box::new(t2e.clone()), Box::new(sum)), ty: x.ty.clone(), line };
                                *e = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(old)), ty, line };
                            }
                            CSEB_USES.with(|m| m.borrow_mut().insert(vkey(&t2), nk));
                            CSEB_LAST.with(|m| m.borrow_mut().insert((vkey(&t2), t2last)));
                            CSB_DERIV.with(|m| m.borrow_mut().push((tk0, vkey(&t2))));
                            CSB_ORD.with(|m| m.borrow_mut().push((tk0, vkey(&t2))));
                            extra.push(t2);
                            if n0 >= 2 {
                                let u = mk(".csb", u32::MAX - 5600 - out.len() as u32);
                                let ue = Expr { kind: ExprKind::Var(u.clone()), ty: x.ty.clone(), line: x.line };
                                let f0 = per.iter().find(|p| p.1 > 0).unwrap().0;
                                let mut ulast = 0u32;
                                for p in per.iter().filter(|p| p.1 > 0) {
                                    if let Some(e) = sx_mut(&mut v[p.0]) {
                                        walk_mut(e, &mut |y| { if is_t(y) { let l = y.line; *y = ue.clone(); y.line = l; ulast = l; return true; } false });
                                    }
                                }
                                if let Some(e) = sx_mut(&mut v[f0]) {
                                    let line = e.line;
                                    let ty = e.ty.clone();
                                    let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
                                    let set = Expr { kind: ExprKind::Assign(None, Box::new(ue.clone()), Box::new(tvar.clone())), ty: x.ty.clone(), line };
                                    *e = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(old)), ty, line };
                                }
                                CSEB_USES.with(|m| m.borrow_mut().insert(vkey(&u), n0));
                                CSEB_LAST.with(|m| m.borrow_mut().insert((vkey(&u), ulast)));
                                CSB_ORD.with(|m| m.borrow_mut().push((tk0, vkey(&u))));
                                CSB_COPY.with(|m| m.borrow_mut().push(vkey(&u)));
                                extra.push(u);
                            }
                        }
                    }
                    if let Some(e) = sx_mut(&mut v[a]) {
                        let line = e.line;
                        let ty = e.ty.clone();
                        let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
                        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
                        *e = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(old)), ty, line };
                    }
                    CSEB_USES.with(|m| m.borrow_mut().insert(vkey(&tv), n));
                    let tk = vkey(&tv);
                    let mut lastp: Option<(VKey, u32)> = None;
                    for b in a..=last {
                        if let Some(e) = sx_ref(&v[b]) {
                            crate::ast::walk_expr(e, &mut |y| {
                                if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk) {
                                    // (not the set's own target)
                                    lastp = Some((tk, y.line as u32));
                                }
                            });
                        }
                    }
                    if std::env::var("NOCSBIFEF").is_err() && (a..=last).any(|b| matches!(&v[b], Stmt::If(_, _, Some(_), _))) {
                        CSB_ELSE.with(|m| m.borrow_mut().insert(tk));
                    }
                    if ext {
                        CSB_ELSE.with(|m| m.borrow_mut().insert(tk));
                        each_expr(&v[j], &mut |e| crate::ast::walk_expr(e, &mut |y| {
                            if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk) {
                                lastp = Some((tk, y.line as u32));
                            }
                        }));
                    }
                    // (more than one access through it on the last use's
                    // line: which is emitted last not known, none changed in
                    // place)
                    if let (Some(p), true) = (lastp, std::env::var("NOCSBLAST1").is_err()) {
                        fn mentions_at(e: &Expr, tk: VKey, line: u32) -> bool {
                            let mut h = false;
                            fn go(e: &Expr, tk: VKey, line: u32, h: &mut bool) {
                                match &e.kind {
                                    ExprKind::Deref(_) => {}
                                    ExprKind::Var(w) => *h |= vkey(w) == tk && e.line as u32 == line,
                                    _ => crate::ast::walk_children(e, &mut |c| go(c, tk, line, h)),
                                }
                            }
                            go(e, tk, line, &mut h);
                            h
                        }
                        fn mentions_any(e: &Expr, tk: VKey, line: u32) -> bool {
                            let mut h = false;
                            crate::ast::walk_expr(e, &mut |y| h |= matches!(&y.kind, ExprKind::Var(w) if vkey(w) == tk) && y.line as u32 == line);
                            h
                        }
                        // (in more than one statement, or one inside
                        // another's address)
                        let mut n = 0;
                        let mut cnt = |e: &Expr| {
                            let mut h = false;
                            crate::ast::walk_expr(e, &mut |y| {
                                if let ExprKind::Deref(q) = &y.kind {
                                    if mentions_at(q, tk, p.1) { h = true; }
                                    let mut inner = false;
                                    crate::ast::walk_expr(q, &mut |z| if let ExprKind::Deref(q2) = &z.kind { inner |= mentions_at(q2, tk, p.1); });
                                    if inner && mentions_any(q, tk, p.1) { n += 2; }
                                }
                            });
                            n += h as u32;
                        };
                        for b in a..=last {
                            if let Some(e) = sx_ref(&v[b]) { cnt(e); }
                        }
                        if ext {
                            each_expr(&v[j], &mut |e| cnt(e));
                        }
                        if n > 1 { lastp = None; }
                    }
                    if let Some(p) = lastp {
                        if std::env::var("DBGCSB").is_ok() {
                            eprintln!("csb last {:?}", p);
                        }
                        CSEB_LAST.with(|m| m.borrow_mut().insert(p));
                    }
                    out.push(tv);
                    out.extend(extra);
                }
            }
            i = j;
        }
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                run(v, out);
                for x in v.iter_mut() {
                    walk(x, out);
                }
            }
            Stmt::If(c, a, b, _) => {
                if std::env::var("NOCSBIF").is_err() {
                    let done = match b.as_deref_mut() {
                        Some(b) => if_row(c, b, out, false),
                        None => false,
                    };
                    // (else the then arm's leading statements)
                    let mut chain = false;
                    crate::ast::walk_expr(c, &mut |y| chain |= matches!(y.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) | ExprKind::Cond(..)));
                    if !done && !chain && std::env::var("NOCSBIFT").is_err() {
                        if if_row(c, a, out, true) {
                            // (both arms left by a jump, the index read in
                            // neither: dead from the test on)
                            // (a break: the index read nowhere outside the loop)
                            let in_loop = |i: VKey| {
                                let lp = CSB_LOOPS.with(|l| l.borrow().last().copied());
                                let root = CSB_ROOT.with(|r| r.get());
                                match lp {
                                    Some(lp) if !root.is_null() => unsafe { count_var(&*lp, i) == count_var(&*root, i) },
                                    _ => false,
                                }
                            };
                            let ends = |s: &Stmt, i: VKey| match s {
                                Stmt::Block(v, ..) => match v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))) {
                                    Some(Stmt::Return(..)) => true,
                                    Some(Stmt::Break(_)) => in_loop(i),
                                    _ => false,
                                },
                                Stmt::Return(..) => true,
                                Stmt::Break(_) => in_loop(i),
                                _ => false,
                            };
                            let tv = out.last().cloned().unwrap();
                            let idx = CSB_IDX.with(|m| m.borrow().get(&vkey(&tv)).copied());
                            let dead = match (idx, b.as_deref()) {
                                (Some(i), Some(bb)) => ends(a, i) && ends(bb, i) && {
                                    let mut hit = false;
                                    each_expr(a, &mut |e| hit |= mentions(e, i));
                                    each_expr(bb, &mut |e| hit |= mentions(e, i));
                                    !hit
                                },
                                _ => false,
                            };
                            if !dead {
                                CSB_IDX.with(|m| m.borrow_mut().remove(&vkey(&tv)));
                            }
                        }
                    }
                }
                walk(a, out);
                if let Some(b) = b {
                    walk(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => {
                let me = s as *const Stmt;
                CSB_LOOPS.with(|l| l.borrow_mut().push(me));
                let (Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..)) = s else { unreachable!() };
                walk(b, out);
                CSB_LOOPS.with(|l| l.borrow_mut().pop());
            }
            Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    // (a row read in an if's test and again by the else arm's first
    // statement: kept from the test)
    fn if_row(c: &mut Expr, b: &mut Stmt, out: &mut Vec<VarRef>, multi: bool) -> bool {
        let mut keys: Vec<((VKey, i64), Expr)> = vec![];
        crate::ast::walk_expr(c, &mut |x| {
            if let Some(k) = key_of(x) {
                if !keys.iter().any(|y| y.0 == k) {
                    keys.push((k, x.clone()));
                }
            }
        });
        let Some((k, x)) = keys.into_iter().next() else { return false };
        if writes(c, k.0) {
            return false;
        }
        let mut arms: Vec<&mut Expr> = vec![];
        {
            let stmts: Vec<&mut Stmt> = match &mut *b {
                Stmt::Block(v, ..) => v.iter_mut().filter(|x| !matches!(x, Stmt::Empty(_))).collect(),
                s => vec![s],
            };
            for st in stmts {
                let Stmt::Expr(e1) = st else { break };
                let mut n1 = 0;
                crate::ast::walk_expr(e1, &mut |y| n1 += (key_of(y) == Some(k)) as usize);
                if n1 == 0 || writes(e1, k.0) && multi {
                    break;
                }
                arms.push(e1);
                if !multi {
                    break;
                }
            }
        }
        if arms.is_empty() || multi && arms.len() < 2 && std::env::var("NOCSBIFT1").is_err() {
            return false;
        }
        let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var {
            name: ".csb".into(),
            ty: x.ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: u32::MAX - 6000 - out.len() as u32,
            used: true,
            label: None,
            line: x.line,
            file: 0,
            init: None,
            addr_taken: false,
            ord: 0,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        }));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
        let mut n = 0;
        let mut all: Vec<&mut Expr> = vec![&mut *c];
        all.extend(arms);
        for e in all {
            walk_mut(e, &mut |y| {
                if key_of(y) == Some(k) {
                    let line = y.line;
                    *y = tvar.clone();
                    y.line = line;
                    n += 1;
                    return true;
                }
                false
            });
        }
        // (-O 3 and up: a long member at an offset of the row read or
        // written twice or more: its address kept apart, row + offset)
        let mut sub: Option<(VarRef, i64)> = None;
        if multi && std::env::var("NOCSBLOFF").is_err() && OPT_LEVEL.with(|l| l.get()) >= 3 {
            let tk0 = vkey(&tv);
            fn hit(y: &Expr, tk0: VKey) -> Option<(u32, bool)> {
                let ExprKind::Member(d, _, off, None) = &y.kind else { return None };
                let ExprKind::Deref(p) = &d.kind else { return None };
                let ExprKind::Bin(BinOp::Add, _, q) = &strip_casts(p).kind else { return None };
                matches!(&strip_casts(q).kind, ExprKind::Var(w) if vkey(w) == tk0).then(|| (*off, y.ty.size(&Default::default()) == 4))
            }
            let mut offs: Vec<(u32, usize, bool)> = vec![];
            {
                let mut f = |e: &Expr| crate::ast::walk_expr(e, &mut |y| {
                    if let Some((off, long)) = hit(y, tk0) {
                        match offs.iter_mut().find(|o| o.0 == off) { Some(o) => { o.1 += 1; o.2 &= long; } None => offs.push((off, 1, long)) }
                    }
                });
                f(c);
                each_expr(b, &mut f);
            }
            if let Some(&(off, _, _)) = offs.iter().find(|o| o.0 != 0 && o.1 >= 2 && o.2) {
                let t2v: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".csb".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 6500 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
                let t2e = Expr { kind: ExprKind::Var(t2v.clone()), ty: x.ty.clone(), line: x.line };
                let mut rep = |e: &mut Expr| { walk_mut(e, &mut |y| {
                    if matches!(hit(y, tk0), Some((o, _)) if o == off) {
                        let ExprKind::Member(d, ..) = &y.kind else { unreachable!() };
                        let ExprKind::Deref(p) = &d.kind else { unreachable!() };
                        let ExprKind::Bin(BinOp::Add, base, _) = &strip_casts(p).kind else { unreachable!() };
                        let line = y.line;
                        let ty = y.ty.clone();
                        let mut t = t2e.clone();
                        t.line = line;
                        let addr = Expr { kind: ExprKind::Bin(BinOp::Add, base.clone(), Box::new(t)), ty: p.ty.clone(), line };
                        *y = Expr { kind: ExprKind::Deref(Box::new(addr)), ty, line };
                        return true;
                    }
                    false
                }); };
                rep(c);
                stmt_exprs_mut(b, &mut rep);
                sub = Some((t2v, off as i64));
            }
        }
        let line = c.line;
        let ty = c.ty.clone();
        let old = std::mem::replace(c, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
        let old = match &sub {
            Some((t2v, off)) => {
                let t2e = Expr { kind: ExprKind::Var(t2v.clone()), ty: x.ty.clone(), line: x.line };
                let val = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(tvar.clone()), Box::new(konst(*off, &x.ty))), ty: x.ty.clone(), line: x.line };
                let set2 = Expr { kind: ExprKind::Assign(None, Box::new(t2e), Box::new(val)), ty: x.ty.clone(), line: x.line };
                Expr { kind: ExprKind::Comma(Box::new(set2), Box::new(old)), ty: ty.clone(), line }
            }
            None => old,
        };
        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
        *c = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(old)), ty, line };
        if let Some((t2v, _)) = &sub {
            CSB_LOFF.with(|m| { m.borrow_mut().insert(vkey(t2v)); m.borrow_mut().insert(vkey(&tv)); });
            CSB_LOFFP.with(|m| m.borrow_mut().push((vkey(t2v), vkey(&tv))));
            CSEB_USES.with(|m| m.borrow_mut().insert(vkey(t2v), 2));
            out.push(t2v.clone());
        }
        CSEB_USES.with(|m| m.borrow_mut().insert(vkey(&tv), n));
        if multi {
            // (with the address kept apart, that one may share the index's register)
            let key = sub.as_ref().map_or(vkey(&tv), |(t2v, _)| vkey(t2v));
            CSB_IDX.with(|m| m.borrow_mut().insert(key, k.0));
        } else {
            CSB_ELSE.with(|m| m.borrow_mut().insert(vkey(&tv)));
        }
        out.push(tv);
        true
    }
    CSB_ROOT.with(|r| r.set(body as *const Stmt));
    walk(body, &mut out);
    CSB_ROOT.with(|r| r.set(std::ptr::null()));
    out
}

thread_local! {
    /// the function body cse_block works on, and its loops entered
    static CSB_ROOT: std::cell::Cell<*const Stmt> = std::cell::Cell::new(std::ptr::null());
    static CSB_LOOPS: std::cell::RefCell<Vec<*const Stmt>> = Default::default();
    /// a row's long member address kept apart (CSBLOFF)
    pub static CSB_LOFF: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    pub static CSB_LOFFP: std::cell::RefCell<Vec<(VKey, VKey)>> = Default::default();
}

/// the reads and writes of a variable in a statement
fn count_var(s: &Stmt, k: VKey) -> usize {
    let mut n = 0;
    each_expr(s, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Var(v) = &x.kind {
                n += (vkey(v) == k) as usize;
            }
        })
    });
    n
}

/// As insert_first, an if's or a switch's test also taking the set.
fn insert_first_cond(s: &mut Stmt, tv: &VarRef, set: &Expr) -> bool {
    let k = vkey(tv);
    let wrap = |e: &mut Expr| {
        // (another common value's setting there already: this one after
        // it (CSEORD))
        let mut e = e;
        if std::env::var("NOCSEORD").is_err() {
            while matches!(&e.kind, ExprKind::Comma(a, _) if matches!(&a.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if v.borrow().name.starts_with(".cse")))) {
                let ExprKind::Comma(_, b) = &mut e.kind else { unreachable!() };
                e = b;
            }
        }
        let line = e.line;
        let ty = e.ty.clone();
        let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
        *e = Expr { kind: ExprKind::Comma(Box::new(set.clone()), Box::new(old)), ty, line };
    };
    match s {
        Stmt::Block(v, ..) => {
            for i in 0..v.len() {
                let mut hit = false;
                each_expr(&v[i], &mut |e| hit |= mentions(e, k));
                if hit {
                    return !entry_after(v, i) && insert_first_cond(&mut v[i], tv, set);
                }
            }
            false
        }
        Stmt::Expr(e) | Stmt::Return(Some(e), _) => {
            wrap(e);
            true
        }
        // (first used in a loop's start: set where first read)
        Stmt::For(Some(i), ..) if std::env::var("NOSCSEFOR").is_err() && mentions(i, k) => {
            let mut done = false;
            walk_mut(i, &mut |x| {
                if !done && matches!(&x.kind, ExprKind::Var(v) if vkey(v) == k) {
                    let line = x.line;
                    *x = set.clone();
                    x.line = line;
                    done = true;
                    return true;
                }
                done
            });
            done
        }
        Stmt::If(c, ..) | Stmt::Switch(c, ..) if std::env::var("NOSCSEIF").is_err() => {
            if mentions(c, k) {
                wrap(c);
                true
            } else if let Stmt::If(_, a, b, _) = s {
                // (first used in one arm only: not kept)
                let _ = (a, b);
                false
            } else {
                false
            }
        }
        _ => false,
    }
}

/// The array whose address the new local `t` keeps.
pub fn cse_source(body: &Stmt, t: &VarRef) -> Option<VKey> {
    let k = vkey(t);
    let mut out = None;
    each_expr(body, &mut |e| {
        let mut b = e.clone();
        walk_mut(&mut b, &mut |x| {
            if let ExprKind::Assign(None, l, r) = &x.kind {
                if matches!(&l.kind, ExprKind::Var(v) if vkey(v) == k) {
                    out = frame_addr(r);
                }
            }
            false
        });
    });
    out
}

thread_local! {
    /// parameters' stand-ins
    pub static PSTAND: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
/// A parameter read three times or more (never written): kept in a new
/// local, loaded on entry; read each time through the same narrowing
/// cast, that value kept instead, loaded at the first read. Returns the
/// new locals, with the parameter each promoted one stands for.
pub fn cse_params(body: &mut Stmt, params: &[VarRef]) -> (Vec<VarRef>, Vec<(VKey, VKey)>) {
    let mut out = vec![];
    let mut promoted = vec![];
    for p in params {
        let k = vkey(p);
        {
            let b = p.borrow();
            let long_ok = std::env::var("NOLONGRV").is_err() && b.ty.size(&Default::default()) == 4 && b.ty.is_integer();
            if b.addr_taken || b.ty.q & Q_VOLATILE != 0 || b.ty.is_float() || !(b.ty.is_scalar() || b.ty.is_ptr()) || b.ty.size(&Default::default()) > 2 && !long_ok {
                continue;
            }
            // (a pointer to a long: left in the frame)
            if std::env::var("NOPLPTR").is_err() && b.ty.is_ptr() && b.ty.pointee().map_or(false, |t| t.size(&Default::default()) == 4) {
                continue;
            }
        }
        let psz = p.borrow().ty.size(&Default::default());
        let mut written = false;
        let mut plain = 0;
        let mut casts: Vec<Ty> = vec![];
        let mut b0 = body.clone();
        stmt_exprs_mut(&mut b0, &mut |e| {
            walk_mut(e, &mut |x| {
                match &x.kind {
                    ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) if matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == k) => written = true,
                    ExprKind::Cast(y, _) if matches!(&y.kind, ExprKind::Var(v) if vkey(v) == k) && x.ty.size(&Default::default()) < psz => {
                        casts.push(x.ty.clone());
                        return true;
                    }
                    ExprKind::Var(v) if vkey(v) == k => plain += 1,
                    _ => {}
                }
                false
            })
        });
        // (a switch on it compares in turn, reading it for each case)
        if std::env::var("NOSWP").is_err() {
            let extra = switch_reads_of(body, k);
            if let Some(t) = casts.first().cloned() {
                if casts.len() == 1 && plain == 0 {
                    for _ in 0..extra {
                        casts.push(t.clone());
                    }
                }
            } else {
                plain += extra;
            }
        }
        // (a far table's rows indexed by it: the row kept, it read once)
        if std::env::var("NOFBPARAM").is_err() && RESV01.with(|c| c.get()) {
            let mut occ = 0usize;
            let is_far = |x: &Expr| matches!(&x.kind, ExprKind::Var(v) if { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.is_array() && b.ty.q & Q_FAR != 0 });
            each_expr(body, &mut |e| {
                let mut best = 0usize;
                crate::ast::walk_expr(e, &mut |x| {
                    if matches!(x.kind, ExprKind::Bin(BinOp::Add, ..)) && x.ty.is_ptr() {
                        let mut far = false;
                        let mut n = 0usize;
                        crate::ast::walk_expr(x, &mut |y| {
                            far |= is_far(y);
                            if matches!(&y.kind, ExprKind::Var(v) if vkey(v) == k) {
                                n += 1;
                            }
                        });
                        if far {
                            best = best.max(n);
                        }
                    }
                });
                occ += best;
            });
            if occ > 0 && occ <= plain {
                plain = plain - occ + 1;
            }
        }
        if std::env::var("DBGP").is_ok() {
            eprintln!("PARAM {} written={} plain={} casts={}", p.borrow().name, written, plain, casts.len());
        }
        let narrow = plain == 0 && casts.len() >= 3 && casts.iter().all(|t| t.size(&Default::default()) == casts[0].size(&Default::default()) && t.is_signed() == casts[0].is_signed());
        let wmin = std::env::var("PWMIN").ok().and_then(|x| x.parse::<usize>().ok()).unwrap_or(1);
        if written && !(casts.is_empty() && plain >= wmin) || !written && !(narrow || casts.is_empty() && plain >= 3) {
            continue;
        }
        let narrow = narrow && !written;
        let ty = if narrow { casts[0].clone() } else { p.borrow().ty.clone() };
        let b = p.borrow();
        let t = Var {
            name: ".cse".into(),
            ty: ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: b.id,
            used: true,
            label: None,
            line: b.line,
            file: b.file,
            init: None,
            addr_taken: false,
            ord: b.ord,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        };
        let pe = Expr { kind: ExprKind::Var(p.clone()), ty: b.ty.clone(), line: 0 };
        drop(b);
        let src = if narrow { Expr { kind: ExprKind::Cast(Box::new(pe), true), ty: ty.clone(), line: 0 } } else { pe };
        let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(t));
        PSTAND.with(|m| m.borrow_mut().insert(vkey(&tv)));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line: 0 };
        let mut b2 = body.clone();
        stmt_exprs_mut(&mut b2, &mut |e| {
            walk_mut(e, &mut |x| {
                let hit = match &x.kind {
                    ExprKind::Cast(y, _) if narrow => matches!(&y.kind, ExprKind::Var(v) if vkey(v) == k),
                    ExprKind::Var(v) if !narrow => vkey(v) == k,
                    _ => false,
                };
                if hit {
                    let line = x.line;
                    *x = tvar.clone();
                    x.line = line;
                }
                hit
            })
        });
        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(src)), ty: ty.clone(), line: 0 };
        if let Stmt::Block(v, ..) = &mut b2 {
            if !narrow {
                // on entry, ahead of the first line (in the parameters' order)
                let at = if std::env::var("NOPARAMORD").is_err() { promoted.len().min(v.len()) } else { 0 };
                v.insert(at, Stmt::Expr(set));
                *body = b2;
                promoted.push((vkey(&tv), k));
                out.push(tv);
                continue;
            }
            // (the first read in a statement of the body itself)
            let kt = vkey(&tv);
            let first = v.iter().position(|x| {
                let mut hit = false;
                each_expr(x, &mut |e| hit |= mentions(e, kt));
                hit
            });
            if let Some(i) = first {
                if !entry_after(v, i) && insert_first(&mut v[i], &tv, &set) {
                    *body = b2;
                    out.push(tv);
                }
            }
        }
    }
    (out, promoted)
}

/// A global scalar read or written often: its address kept in a register
/// (set on entry), the references made through it. Returns the
/// stand-ins, each with its global's key.
thread_local! {
    /// (-O 1) the globals whose kept address is set late, where the block
    /// holding every use begins: no register free for it from entry
    pub static GLATE: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    /// the globals whose uses lie in one nested block
    pub static GLATE_OK: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
    pub static GLATE_TOP: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}

/// The tree whose global references are counted: arms dead by a known test
/// and ifs with nothing to do taken out.
fn gcount_prune(s: &Stmt) -> Stmt {
    fn known(c: &Expr) -> Option<bool> {
        let c = strip_casts(c);
        match &c.kind {
            ExprKind::Const(v) => Some(*v != 0),
            ExprKind::Bin(op, x, y) => {
                let (a, b) = (const_val(strip_casts(x))?, const_val(strip_casts(y))?);
                match op {
                    BinOp::Eq => Some(a == b),
                    BinOp::Ne => Some(a != b),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    fn empty(s: &Stmt) -> bool {
        match s {
            Stmt::Block(v, ..) => v.iter().all(empty),
            Stmt::Empty(_) => true,
            Stmt::If(c, a, b, _) => {
                let mut bf = false;
                crate::ast::walk_expr(c, &mut |x| bf |= is_bitfield(x));
                let chain = matches!(c.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                crate::codegen::expr_pure(c) && !(chain && bf) && empty(a) && b.as_ref().map_or(true, |b| empty(b))
            }
            _ => false,
        }
    }
    match s {
        Stmt::If(c, a, b, l) => {
            if std::env::var("NOGDEADARM").is_err() {
                if let Some(k) = known(c) {
                    return if k { gcount_prune(a) } else { b.as_ref().map_or(Stmt::Empty(*l), |b| gcount_prune(b)) };
                }
            }
            if std::env::var("NOGEMPTYIF").is_err() && empty(s) {
                return Stmt::Empty(*l);
            }
            let mut b2 = b.as_ref().map(|b| Box::new(gcount_prune(b)));
            let mut a2 = gcount_prune(a);
            // (a global compared in the test, read again first thing in the
            // else arm: the test's load used, not counted)
            if std::env::var("NOGELSEREAD").is_err() {
                let mut gs: Vec<VarRef> = vec![];
                if let ExprKind::Bin(op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge), x, y) = &strip_casts(c).kind {
                    if std::env::var("NOGELSEALL").is_ok() && !matches!(op, BinOp::Eq | BinOp::Ne) { gs.clear(); } else {
                    for o in [x, y] {
                        if let ExprKind::Var(v) = &strip_casts(o).kind {
                            let bv = v.borrow();
                            if !bv.ty.is_func() && (bv.global || matches!(bv.storage, Storage::Extern | Storage::Static)) && bv.ty.is_scalar() && bv.ty.q & Q_VOLATILE == 0 {
                                gs.push(v.clone());
                            }
                        }
                    }
                    }
                }
                fn lead(s: &mut Stmt, g: &VarRef) -> bool {
                    match s {
                        Stmt::Block(v, ..) => v.iter_mut().all(|x| lead(x, g)),
                        Stmt::Empty(_) => true,
                        Stmt::Expr(e) => {
                            let mut stop = false;
                            crate::ast::walk_expr(e, &mut |x| match &x.kind {
                                ExprKind::Call(..) => stop = true,
                                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => {
                                    if matches!(&strip_casts(l).kind, ExprKind::Var(v) if Rc::ptr_eq(v, g)) { stop = true; }
                                }
                                _ => {}
                            });
                            if stop { return false; }
                            let isg = |v: &VarRef| { let b = v.borrow(); b.global || matches!(b.storage, Storage::Extern | Storage::Static) };
                            if std::env::var("GELSECOPY").is_ok() && matches!(&e.kind, ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(v) if isg(v)) && matches!(&strip_casts(r).kind, ExprKind::Var(v) if Rc::ptr_eq(v, g))) {
                                return true;
                            }
                            if std::env::var("NOGELSELOC").is_err() && !matches!(&e.kind, ExprKind::Assign(None, l, _) if matches!(&strip_casts(l).kind, ExprKind::Var(v) if !isg(v))) {
                                return true;
                            }
                            walk_mut(e, &mut |x| {
                                if matches!(&x.kind, ExprKind::Var(v) if Rc::ptr_eq(v, g)) {
                                    x.kind = ExprKind::Const(0);
                                    return true;
                                }
                                false
                            });
                            true
                        }
                        _ => false,
                    }
                }
                for g in &gs {
                    if let Some(b2) = b2.as_mut() { lead(b2, g); }
                    if std::env::var("NOGELSETHEN").is_err() {
                        lead(&mut a2, g);
                    }
                }
            }
            Stmt::If(c.clone(), Box::new(a2), b2, *l)
        }
        Stmt::Block(v, x, y) => Stmt::Block(v.iter().map(gcount_prune).collect(), *x, *y),
        Stmt::While(c, b, x, y, z) => Stmt::While(c.clone(), Box::new(gcount_prune(b)), *x, *y, *z),
        Stmt::DoWhile(b, c, x, y) => Stmt::DoWhile(Box::new(gcount_prune(b)), c.clone(), *x, *y),
        Stmt::For(i, c, st, b, x, y, z) => Stmt::For(i.clone(), c.clone(), st.clone(), Box::new(gcount_prune(b)), *x, *y, *z),
        Stmt::Switch(c, b, x) => Stmt::Switch(c.clone(), Box::new(gcount_prune(b)), *x),
        _ => s.clone(),
    }
}

pub fn cse_globals(body: &mut Stmt, pre: &Stmt, skip: &std::collections::HashSet<VKey>) -> Vec<(VarRef, VKey, u64)> {
    // (not where a block of memory is copied: RW0 counts it)
    let mut copies = false;
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| {
            match &x.kind {
                ExprKind::Assign(_, l, _) if l.ty.is_struct() => copies = true,
                ExprKind::Call(_, args) if args.iter().any(|a| a.ty.is_struct()) => copies = true,
                _ => {}
            }
        })
    });
    if copies && std::env::var("GCOPY").is_ok() {
        return vec![];
    }
    // (counted as written: before stores are merged)
    let pruned;
    let pre = if std::env::var("NOGDEADARM").is_err() || std::env::var("NOGEMPTYIF").is_err() || std::env::var("NOGELSEREAD").is_err() { pruned = gcount_prune(pre); &pruned } else { pre };
    let fl = flow(pre);
    let mut w: Vec<(VarRef, u64, bool)> = vec![];
    // (each global's references at a computed index)
    let mut ixcnt: std::collections::HashMap<VKey, u64> = Default::default();
    // (and those at an index plus or less a constant)
    let mut ixoff: std::collections::HashMap<VKey, u64> = Default::default();
    let is_g = |v: &VarRef| {
        let b = v.borrow();
        !b.ty.is_func() && (b.global || matches!(b.storage, Storage::Extern | Storage::Static))
    };
    for n in &fl.nodes {
        let Some(e) = n.expr else { continue };
        let e = unsafe { &*e };
        let f = std::env::var("GWB").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(1).pow(n.depth.min(6));
        let mut inside: std::collections::HashSet<*const Expr> = Default::default();
        let dbgv = std::env::var("DBGGV").ok();
        let mut rec = |w: &mut Vec<(VarRef, u64, bool)>, v: &VarRef, k: u64, bad: bool| {
            if dbgv.as_deref() == Some(&*v.borrow().name) { eprintln!("GV {} +{} in {}", v.borrow().name, k, sx(e)); }
            match w.iter_mut().find(|q| Rc::ptr_eq(&q.0, v)) {
                Some(q) => {
                    q.1 += k;
                    q.2 |= bad;
                }
                None => w.push((v.clone(), k, bad)),
            }
        };
        // (element addresses stored to: still counted)
        let mut stored_at: std::collections::HashSet<*const Expr> = Default::default();
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(None, l, _) = &x.kind {
                if let ExprKind::Deref(p) = &strip_casts(l).kind { stored_at.insert(strip_casts(p) as *const Expr); }
            }
        });
        crate::ast::walk_expr(e, &mut |x| {
            if inside.contains(&(x as *const Expr)) {
                return;
            }
            // (two globals' elements at constants compared: the right one
            // read directly, not counted)
            if std::env::var("NOGCMPR").is_err() {
                if let ExprKind::Bin(BinOp::Eq | BinOp::Ne, l, r) = &x.kind {
                    let gel = |e: &Expr| -> Option<String> {
                        let e = strip_casts(e);
                        if let ExprKind::Deref(p) = &e.kind {
                            if let ExprKind::Bin(BinOp::Add, a, k) = &strip_casts(p).kind {
                                if const_val(strip_casts(k)).is_some() {
                                    if let ExprKind::Addr(av) = &strip_casts(a).kind {
                                        if let ExprKind::Var(v) = &av.kind { if is_g(v) && v.borrow().ty.is_array() { return Some(v.borrow().name.to_string()); } }
                                    }
                                    if let ExprKind::Var(v) = &strip_casts(a).kind { if is_g(v) && v.borrow().ty.is_array() { return Some(v.borrow().name.to_string()); } }
                                }
                            }
                            if let ExprKind::Var(v) = &strip_casts(p).kind { if is_g(v) && v.borrow().ty.is_array() { return Some(v.borrow().name.to_string()); } }
                            if let ExprKind::Addr(av) = &strip_casts(p).kind { if let ExprKind::Var(v) = &av.kind { if is_g(v) && v.borrow().ty.is_array() { return Some(v.borrow().name.to_string()); } } }
                        }
                        None
                    };
                    if let (Some(a), Some(b)) = (gel(l), gel(r)) {
                        if a != b {
                            crate::ast::walk_expr(r, &mut |y| { inside.insert(y as *const Expr); });
                        }
                    }
                }
            }
            // (a global's element at a constant index passed to a call:
            // counted twice)
            if let (true, ExprKind::Call(_, args)) = (std::env::var("NOGCARGE").is_err(), &x.kind) {
                for a in args {
                    let g = match &strip_casts(a).kind {
                        ExprKind::Deref(p) => match &strip_casts(p).kind {
                            ExprKind::Bin(BinOp::Add, b, k) if const_val(strip_casts(k)).is_some() => match &strip_casts(b).kind { ExprKind::Addr(y) => if let ExprKind::Var(v) = &y.kind { Some(v) } else { None }, _ => None },
                            ExprKind::Addr(y) => if let ExprKind::Var(v) = &y.kind { Some(v) } else { None },
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(v) = g { if is_g(v) { rec(&mut w, v, f, false); } }
                }
            }
            if is_bitfield(x) {
                // (a scalar index inside the field's address: counted)
                let bfidx = std::env::var("NOBFIDX").is_err();
                crate::ast::walk_expr(x, &mut |y| {
                    // (a pointer global loaded inside the field's address: counted too)
                    if !(bfidx && matches!(&y.kind, ExprKind::Var(v) if { let b = v.borrow(); b.ty.is_scalar() && (!b.ty.is_ptr() || std::env::var("NOGBFPTR").is_err()) })) {
                        inside.insert(y as *const Expr);
                    }
                });
                return;
            }
            // an element at a computed index: addressed by the index
            if let ExprKind::Bin(BinOp::Add, a, b) = &x.kind {
                if std::env::var("NOGIXNOREG").is_err() && !stored_at.contains(&(x as *const Expr)) {
                    for (p, i) in [(a, b), (b, a)] {
                        let mut ii = strip_casts(i);
                        if let ExprKind::Bin(BinOp::Add | BinOp::Sub, a2, k2) = &ii.kind {
                            if const_val(strip_casts(k2)).is_some() { ii = strip_casts(a2); }
                        }
                        let sp = strip_casts(p);
                        let base = match &sp.kind { ExprKind::Addr(y) => Some(&**y), ExprKind::Var(_) => Some(sp), _ => None };
                        if let Some(bv) = base {
                            if matches!(&bv.kind, ExprKind::Var(v) if is_g(v) && v.borrow().ty.is_array()) && matches!(&ii.kind, ExprKind::Var(x) if !is_g(x)) {
                                inside.insert(bv as *const Expr);
                                inside.insert(sp as *const Expr);
                                inside.insert(&**p as *const Expr);
                            }
                        }
                    }
                }
                for (p, i) in [(a, b), (b, a)] {
                    if let ExprKind::Addr(y) = &strip_casts(p).kind {
                        if let ExprKind::Var(v) = &y.kind {
                            if is_g(v) && const_val(strip_casts(i)).is_none() && !p.ty.is_ptr() == false {
                                if std::env::var("GVIX").is_ok() { rec(&mut w, v, 0, true); }
                                // (by a local: @RWn+sym)
                                let mut ii = strip_casts(i);
                                let mut offk = false;
                                if let ExprKind::Bin(BinOp::Add | BinOp::Sub, a2, k2) = &ii.kind {
                                    if const_val(strip_casts(k2)).is_some() {
                                        offk = const_val(strip_casts(k2)) != Some(0);
                                        ii = strip_casts(a2);
                                    }
                                }
                                if matches!(&ii.kind, ExprKind::Var(x) if !is_g(x)) {
                                    *ixcnt.entry(vkey(v)).or_insert(0) += f;
                                    if offk { *ixoff.entry(vkey(v)).or_insert(0) += 1; }
                                    if std::env::var("NOGIXNOREG").is_err() {
                                        inside.insert(&**y as *const Expr);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let ExprKind::Addr(y) = &x.kind {
                if let ExprKind::Var(v) = &y.kind {
                    if is_g(v) {
                        rec(&mut w, v, f, false);
                    }
                }
                crate::ast::walk_expr(x, &mut |y| {
                    inside.insert(y as *const Expr);
                });
                return;
            }
            if let ExprKind::IncDec(_, _, y) | ExprKind::Assign(Some(_), y, _) = &x.kind {
                if let ExprKind::Var(v) = &strip_casts(y).kind {
                    if is_g(v) {
                        rec(&mut w, v, f, false);
                    }
                }
                // (an element at an index not in a register: its address
                // made twice, for the read and for the write)
                if std::env::var("NOGCMP2").is_err() {
                    if let ExprKind::Deref(p) = &strip_casts(y).kind {
                        if let ExprKind::Bin(BinOp::Add, a, i) = &strip_casts(p).kind {
                            if let ExprKind::Addr(av) = &strip_casts(a).kind {
                                if let ExprKind::Var(v) = &av.kind {
                                    let mut ii = strip_casts(i);
                                    if let ExprKind::Bin(BinOp::Add | BinOp::Sub, a2, k2) = &ii.kind {
                                        if const_val(strip_casts(k2)).is_some() {
                                            ii = strip_casts(a2);
                                        }
                                    }
                                    if is_g(v) && const_val(strip_casts(i)).is_none() && !matches!(&ii.kind, ExprKind::Var(x) if !is_g(x)) {
                                        rec(&mut w, v, f, false);
                                        // (a global index: read twice too)
                                        if std::env::var("NOGCIX2").is_err() && matches!(&x.kind, ExprKind::Assign(Some(_), _, r) if const_val(strip_casts(r)).is_none()) {
                                            if let ExprKind::Var(gi) = &ii.kind {
                                                if is_g(gi) { rec(&mut w, gi, f, false); }
                                                // (and a global on the right: once more)
                                                if std::env::var("NOGCIXR").is_err() {
                                                    if let ExprKind::Assign(_, _, r) = &x.kind {
                                                        if let ExprKind::Var(gr) = &strip_casts(r).kind { if is_g(gr) { rec(&mut w, gr, f, false); } }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let ExprKind::Var(v) = &x.kind {
                if is_g(v) {
                    rec(&mut w, v, f, false);
                }
            }
            if std::env::var("NOGARR3").is_err() {
                if let ExprKind::Cast(y, _) = &x.kind {
                    let mut y = &**y;
                    if let ExprKind::Addr(z) = &y.kind { y = z; }
                    if let ExprKind::Var(v) = &y.kind {
                        if is_g(v) && v.borrow().ty.is_array() && x.ty.is_ptr() && x.ty.pointee().map_or(false, |t| t.size(&Default::default()) != v.borrow().ty.pointee().map_or(0, |e| e.size(&Default::default()))) {
                            rec(&mut w, v, f, false);
                        }
                    }
                }
            }
        });
    }
    // (a switch on a global compares in turn, reading it for each case)
    let mut sw: Vec<(VarRef, u64)> = vec![];
    switch_reads(pre, &mut sw);
    for (g, k) in sw {
        if let Some(q) = w.iter_mut().find(|q| Rc::ptr_eq(&q.0, &g)) {
            q.1 += k;
        }
    }
    // (an array read at an index plus or less a constant twice or more:
    // each element's address made, its reads at computed indexes counted)
    let ixo_n: u64 = if std::env::var("NOGIXOFF").is_ok() { 0 } else { std::env::var("GIXOFF").ok().and_then(|x| x.parse().ok()).unwrap_or(2) };
    let mut ixo_set: std::collections::HashSet<VKey> = Default::default();
    if ixo_n > 0 {
        for (k, n) in &ixoff {
            if *n < ixo_n { continue; }
            let c = ixcnt.get(k).copied().unwrap_or(0);
            ixo_set.insert(*k);
            match w.iter_mut().find(|q| vkey(&q.0) == *k) {
                Some(q) => q.1 += c,
                None => {
                    // (the global itself: found among the expressions)
                    let mut gv: Option<VarRef> = None;
                    each_expr(pre, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Var(v) = &x.kind { if vkey(v) == *k { gv = Some(v.clone()); } }));
                    if let Some(g) = gv { w.push((g, c, false)); }
                }
            }
        }
    }
    if std::env::var("DBGIXC").is_ok() {
        for (k, n) in &ixcnt {
            let wt = w.iter().find(|q| vkey(&q.0) == *k).map_or(0, |q| q.1);
            eprintln!("IXC {} {} {}", unsafe { &**k }.borrow().name, n, wt);
        }
    }
    if std::env::var("DBGG").is_ok() {
        for (g, wt, bad) in &w {
            eprintln!("GC {} {} bad={} copies={}", g.borrow().name, wt, bad, copies);
        }
    }
    // (a pointer never written has its value kept instead)
    let mut written: std::collections::HashSet<VKey> = Default::default();
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => {
                if let ExprKind::Var(v) = &strip_casts(l).kind {
                    written.insert(vkey(v));
                }
            }
            _ => {}
        })
    });
    // (a store through some pointer: an unwritten pointer's value not
    // kept (cse_gptrs), its address kept instead)
    let pstore = std::env::var("NOGPSTA").is_err() && has_ptr_store(body);
    let mut out = vec![];
    for (g, wt, bad) in w {
        let gk = vkey(&g);
        let b = g.borrow();
        let elem = if b.ty.is_array() { b.ty.pointee().cloned() } else { Some(b.ty.clone()) };
        let ptr_ok = b.ty.is_ptr() && (written.contains(&gk) || pstore) && std::env::var("NOGPTR").is_err();
        let g2d = std::env::var("NOG2D").is_err();
        let plain = elem.as_ref().map_or(false, |t| !t.is_struct() && (!t.is_array() || g2d && t.pointee().map_or(false, |e| e.is_integer() && e.size(&Default::default()) == 1)) && (!t.is_ptr() || ptr_ok) && !t.is_float() && t.size(&Default::default()) <= 4)
            && !b.ty.is_struct() && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0;
        // (an array reached only at computed indexes: by the index register)
        let only_ix = std::env::var("NOGIXALL").is_err() && ixcnt.get(&gk).copied() == Some(wt) && !ixo_set.contains(&gk);
        if bad || only_ix || !plain || wt < std::env::var("GWT").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(5) || skip.contains(&gk) {
            continue;
        }
        let pty = Ty::ptr(b.ty.clone());
        let t = Var {
            name: ".g".into(),
            ty: pty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: 0,
            used: true,
            label: None,
            line: 0,
            file: 0,
            init: None,
            addr_taken: false,
            ord: 0,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        };
        let gty = b.ty.clone();
        drop(b);
        let tv: VarRef = Rc::new(std::cell::RefCell::new(t));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: pty.clone(), line: 0 };
        let deref = Expr { kind: ExprKind::Deref(Box::new(tvar.clone())), ty: gty.clone(), line: 0 };
        // (a scalar index inside a field's address: replaced too)
        let bfidx = std::env::var("NOBFIDX").is_err() && { let b = g.borrow(); b.ty.is_scalar() && (!b.ty.is_ptr() || std::env::var("NOGBFPTR").is_err()) };
        stmt_exprs_mut(body, &mut |e| {
            walk_mut(e, &mut |x| {
                if is_bitfield(x) && !bfidx {
                    return true;
                }
                if is_bitfield(x) && matches!(&x.kind, ExprKind::Member(b, ..) if matches!(&strip_casts(b).kind, ExprKind::Var(v) if Rc::ptr_eq(v, &g))) {
                    return true;
                }
                // (an array cast to another pointer: the kept address cast)
                if std::env::var("NOGARR3").is_err() {
                    if let ExprKind::Cast(y, _) = &mut x.kind {
                        if matches!(&y.kind, ExprKind::Var(v) if Rc::ptr_eq(v, &g) && v.borrow().ty.is_array()) {
                            let line = y.line;
                            let ty = y.ty.clone();
                            **y = tvar.clone();
                            y.line = line;
                            y.ty = ty;
                            return true;
                        }
                    }
                }
                if let ExprKind::Addr(y) = &x.kind {
                    if matches!(&y.kind, ExprKind::Var(v) if Rc::ptr_eq(v, &g)) {
                        let line = x.line;
                        let ty = x.ty.clone();
                        *x = tvar.clone();
                        x.line = line;
                        x.ty = ty;
                        return true;
                    }
                }
                if let ExprKind::Var(v) = &x.kind {
                    if Rc::ptr_eq(v, &g) {
                        let line = x.line;
                        let ty = x.ty.clone();
                        *x = deref.clone();
                        x.line = line;
                        x.ty = ty;
                        return true;
                    }
                }
                false
            })
        });
        let gv = Expr { kind: ExprKind::Var(g.clone()), ty: gty.clone(), line: 0 };
        let set = Expr {
            kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(Expr { kind: ExprKind::Addr(Box::new(gv)), ty: pty.clone(), line: 0 })),
            ty: pty.clone(),
            line: 0,
        };
        let tk = vkey(&tv);
        fn mentions_s(s: &Stmt, k: VKey) -> bool {
            let mut hit = false;
            each_expr(s, &mut |e| hit |= mentions(e, k));
            hit
        }
        // (the path to the innermost block holding every use: each step an
        // index and an arm, 0 the block or then arm, 1 the else arm)
        fn path(s: &Stmt, k: VKey, top: bool, out: &mut Vec<(usize, u8)>) -> bool {
            let Stmt::Block(v, ..) = s else { return false };
            let n = v.iter().filter(|x| mentions_s(x, k)).count();
            if n == 1 {
                let i = v.iter().position(|x| mentions_s(x, k)).unwrap();
                let next: Option<(&Stmt, u8)> = match &v[i] {
                    Stmt::If(c, a, b, _) => {
                        let mut hc = false;
                        crate::ast::walk_expr(c, &mut |x| hc |= matches!(&x.kind, ExprKind::Var(t) if vkey(t) == k));
                        let ia = mentions_s(a, k);
                        let ib = b.as_ref().map_or(false, |b| mentions_s(b, k));
                        if hc || ia && ib { None } else if ia { Some((&**a, 0)) } else { b.as_ref().map(|b| (&**b, 1)) }
                    }
                    x @ Stmt::Block(..) => Some((x, 0)),
                    _ => None,
                };
                if let Some((t, arm)) = next {
                    out.push((i, arm));
                    if path(t, k, false, out) {
                        return true;
                    }
                    out.pop();
                }
            }
            !top && n > 0
        }
        fn walk_path<'a>(s: &'a mut Stmt, p: &[(usize, u8)]) -> Option<&'a mut Vec<Stmt>> {
            let Stmt::Block(v, ..) = s else { return None };
            let Some(&(i, arm)) = p.first() else { return Some(v) };
            let t: &'a mut Stmt = match &mut v[i] {
                Stmt::If(_, a, b, _) => if arm == 0 { &mut **a } else { &mut **b.as_mut()? },
                x => x,
            };
            walk_path(t, &p[1..])
        }
        let mut pth = vec![];
        // (a goto label anywhere: a late set may be jumped around)
        let golab = std::env::var("NOCSELAB2").is_err() && has_entry(body, false);
        let has_path = !golab && std::env::var("NOLATEG2").is_err() && (OPT_LEVEL.with(|l| l.get()) == 1 || ks("lateg") || std::env::var("NOLATEGALL").is_err()) && path(body, tk, true, &mut pth) && !pth.is_empty();
        // (experiment: its uses all in the function's own statements, past
        // some first: set late there)
        // (statements before it reaching it only at a local index: the
        // global's own address there)
        fn ix_only(s: &Stmt, tk: VKey) -> bool {
            let mut ok = true;
            each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                if matches!(&x.kind, ExprKind::Var(t) if vkey(t) == tk) { ok = false; }
            }));
            if ok { return true }
            // (every mention: tv + a local)
            let mut good = 0usize;
            let mut all = 0usize;
            each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                if matches!(&x.kind, ExprKind::Var(t) if vkey(t) == tk) { all += 1; }
                if let ExprKind::Bin(BinOp::Add, a, i) = &x.kind {
                    if matches!(&strip_casts(a).kind, ExprKind::Var(t) if vkey(t) == tk) && matches!(&strip_casts(i).kind, ExprKind::Var(l) if { let b = l.borrow(); !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) }) { good += 1; }
                }
            }));
            good == all
        }
        let top_at = if !golab && !has_path && std::env::var("NOGLATETOP").is_err() && (OPT_LEVEL.with(|l| l.get()) == 1 || ks("glt") || std::env::var("NOGLTALL").is_err()) {
            if let Stmt::Block(v, ..) = &*body { v.iter().position(|x| mentions_s(x, tk) && !ix_only(x, tk)).filter(|&i| i > 0 && v[..i].iter().any(|x| mentions_s(x, tk))) } else { None }
        } else { None };
        if has_path || top_at.is_some() {
            GLATE_OK.with(|m| m.borrow_mut().insert(gk));
        }
        if top_at.is_some() {
            GLATE_TOP.with(|m| m.borrow_mut().insert(gk));
        }
        let late = has_path && GLATE.with(|m| m.borrow().contains(&gk));
        let mut placed = false;
        // (its uses in the two arms of an if, the tests between
        // reading it at most twice: the global read there, set in each arm)
        if late && std::env::var("NOGSPLIT").is_err() {
            fn uses_s(s: &Stmt, k: VKey) -> usize {
                let mut n = 0;
                each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if matches!(&x.kind, ExprKind::Var(v) if vkey(v) == k) { n += 1 }));
                n
            }
            fn ce(e: &Expr, k: VKey) -> usize {
                let mut n = 0;
                crate::ast::walk_expr(e, &mut |x| if matches!(&x.kind, ExprKind::Var(v) if vkey(v) == k) { n += 1 });
                n
            }
            // (plan: the arms to set it in, the tests to read the global in)
            fn plan(s: &Stmt, k: VKey, arms: &mut Vec<Vec<(usize, u8)>>, tests: &mut usize, at: &mut Vec<(usize, u8)>) -> bool {
                let Stmt::Block(v, ..) = s else { return false };
                let m: Vec<usize> = (0..v.len()).filter(|&i| mentions_s(&v[i], k)).collect();
                if m.len() != 1 { return false }
                let i = m[0];
                let Stmt::If(c, a, b, _) = &v[i] else { return false };
                let nc = ce(c, k);
                *tests += nc;
                if *tests > 2 { return false }
                for (arm, x) in [(0u8, Some(&**a)), (1u8, b.as_deref())] {
                    let Some(x) = x else { continue };
                    if !mentions_s(x, k) { continue }
                    at.push((i, arm));
                    let mut a2 = vec![];
                    let mut t2 = *tests;
                    if matches!(x, Stmt::Block(..)) && plan(x, k, &mut a2, &mut t2, at) {
                        *tests = t2;
                        arms.extend(a2);
                    } else if matches!(x, Stmt::Block(..)) && uses_s(x, k) >= 2 {
                        arms.push(at.clone());
                    } else {
                        at.pop();
                        return false;
                    }
                    at.pop();
                }
                nc > 0 || arms.len() >= 2
            }
            let mut arms = vec![];
            let mut tests = 0usize;
            let mut at = pth.clone();
            let root = { let mut b: &Stmt = body; let mut ok = true; for &(i, arm) in &pth { let Stmt::Block(v, ..) = b else { ok = false; break }; b = match &v[i] { Stmt::If(_, a, bb, _) => if arm == 0 { &**a } else { match bb { Some(x) => &**x, None => { ok = false; break } } }, x => x }; } if ok { Some(b) } else { None } };
            if let Some(root) = root {
                if plan(root, tk, &mut arms, &mut tests, &mut at) && arms.len() >= 2 {
                    // (the tests: the global itself)
                    fn fix_expr(e: &mut Expr, k: VKey, g: &VarRef, pty: &Ty) {
                        walk_mut(e, &mut |x| {
                            if let ExprKind::Deref(p) = &x.kind {
                                if matches!(&p.kind, ExprKind::Var(t) if vkey(t) == k) {
                                    let ty = x.ty.clone();
                                    x.kind = ExprKind::Var(g.clone());
                                    x.ty = ty;
                                    return true;
                                }
                            }
                            if matches!(&x.kind, ExprKind::Var(t) if vkey(t) == k) {
                                let gv = Expr { kind: ExprKind::Var(g.clone()), ty: g.borrow().ty.clone(), line: x.line };
                                x.kind = ExprKind::Addr(Box::new(gv));
                                x.ty = pty.clone();
                                return true;
                            }
                            false
                        });
                    }
                    // (tests outside the arms: reverted; walk from the root)
                    fn revert_tests(s: &mut Stmt, k: VKey, g: &VarRef, pty: &Ty, arms: &[Vec<(usize, u8)>], at: &mut Vec<(usize, u8)>) {
                        let Stmt::Block(v, ..) = s else { return };
                        for i in 0..v.len() {
                            if let Stmt::If(c, a, b, _) = &mut v[i] {
                                fix_expr(c, k, g, pty);
                                for (arm, x) in [(0u8, Some(&mut **a)), (1u8, b.as_deref_mut())] {
                                    let Some(x) = x else { continue };
                                    at.push((i, arm));
                                    if !arms.iter().any(|p| p == at) {
                                        revert_tests(x, k, g, pty, arms, at);
                                    }
                                    at.pop();
                                }
                            }
                        }
                    }
                    let base = pth.clone();
                    if let Some(rv) = walk_path(body, &pth) {
                        let mut tmp = Stmt::Block(std::mem::take(rv), Default::default(), 0);
                        let mut at2 = base.clone();
                        let rel: Vec<Vec<(usize, u8)>> = arms.iter().map(|p| p[base.len()..].to_vec()).collect();
                        let mut at3 = vec![];
                        let _ = &mut at2;
                        revert_tests(&mut tmp, tk, &g, &pty, &rel, &mut at3);
                        for p in &rel {
                            if let Some(v) = walk_path(&mut tmp, p) {
                                v.insert(0, Stmt::Expr(set.clone()));
                            }
                        }
                        if let (Stmt::Block(v, ..), Some(rv)) = (tmp, walk_path(body, &pth)) {
                            *rv = v;
                        }
                        placed = true;
                    }
                }
            }
        }
        if top_at.is_some() && GLATE.with(|m| m.borrow().contains(&gk)) {
            if let Stmt::Block(v, ..) = body {
                let mut at = top_at.unwrap();
                // (at the start of the straight run of statements it is in)
                if std::env::var("NOLTBB").is_err() {
                    while at > 0 && matches!(&v[at - 1], Stmt::Expr(_)) && !mentions_s(&v[at - 1], tk) {
                        at -= 1;
                    }
                }
                for x in v[..at].iter_mut() {
                    stmt_exprs_mut(x, &mut |e| walk_mut(e, &mut |y| {
                        if let ExprKind::Deref(p) = &y.kind {
                            if matches!(&p.kind, ExprKind::Var(t) if vkey(t) == tk) {
                                let ty = y.ty.clone();
                                y.kind = ExprKind::Var(g.clone());
                                y.ty = ty;
                                return true;
                            }
                        }
                        if matches!(&y.kind, ExprKind::Var(t) if vkey(t) == tk) {
                            let gv = Expr { kind: ExprKind::Var(g.clone()), ty: g.borrow().ty.clone(), line: y.line };
                            y.kind = ExprKind::Addr(Box::new(gv));
                            y.ty = pty.clone();
                            return true;
                        }
                        false
                    }));
                }
                v.insert(at, Stmt::Expr(set.clone()));
                placed = true;
            }
        }
        if late && !placed {
            if let Some(v) = walk_path(body, &pth) {
                v.insert(0, Stmt::Expr(set.clone()));
                placed = true;
            }
        }
        if placed {
        } else if let Stmt::Block(v, ..) = body {
            // (after any parameter loaded on entry)
            let at = v.iter().position(|x| !matches!(x, Stmt::Expr(e) if e.line == 0 && matches!(&e.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(t) if t.borrow().name.starts_with('.'))))).unwrap_or(v.len());
            v.insert(at, Stmt::Expr(set));
        } else {
            continue;
        }
        out.push((tv, gk, wt.saturating_sub(std::env::var("GPEN").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(4))));
    }
    out
}

fn has_ptr_store(body: &Stmt) -> bool {
    let mut ptr_store = false;
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                let mut b = strip_casts(l);
                while let ExprKind::Member(y, ..) = &b.kind {
                    b = strip_casts(y);
                }
                if let ExprKind::Deref(a) = &b.kind {
                    let (base, _) = crate::codegen::split_disp(a);
                    if !matches!(strip_casts(base).kind, ExprKind::Addr(_)) {
                        ptr_store = true;
                    }
                }
            }
        })
    });
    ptr_store
}

/// A global pointer read often and never written in the function: its
/// value loaded once on entry into a register. Returns the stand-ins.
pub fn cse_gptrs(body: &mut Stmt, skip: &std::collections::HashSet<VKey>) -> Vec<(VarRef, VKey, u64)> {
    let mut w: Vec<(VarRef, u64, bool)> = vec![];
    let is_gp = |v: &VarRef| {
        let b = v.borrow();
        b.ty.is_ptr() && (b.global || matches!(b.storage, Storage::Extern | Storage::Static))
            && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0 && b.ty.size(&Default::default()) == 2
    };
    let mut rec = |w: &mut Vec<(VarRef, u64, bool)>, v: &VarRef, k: u64, bad: bool| match w.iter_mut().find(|q| Rc::ptr_eq(&q.0, v)) {
        Some(q) => {
            q.1 += k;
            q.2 |= bad;
        }
        None => w.push((v.clone(), k, bad)),
    };
    each_expr(body, &mut |e| {
        crate::ast::walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) => {
                if let ExprKind::Var(v) = &strip_casts(l).kind {
                    if is_gp(v) {
                        rec(&mut w, v, 0, true);
                    }
                }
            }
            ExprKind::Var(v) if is_gp(v) => rec(&mut w, v, 1, false),
            _ => {}
        })
    });
    if std::env::var("DBGG").is_ok() {
        for (g, wt, bad) in &w {
            eprintln!("GP {} {} bad={}", g.borrow().name, wt, bad);
        }
    }
    let min = std::env::var("GPT").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(3);
    // (a store through a pointer: the pointer itself may be what changes)
    let mut ptr_store = false;
    if std::env::var("NOGPSTORE").is_err() {
        each_expr(body, &mut |e| {
            crate::ast::walk_expr(e, &mut |x| {
                if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                    let mut b = strip_casts(l);
                    while let ExprKind::Member(y, ..) = &b.kind {
                        b = strip_casts(y);
                    }
                    if let ExprKind::Deref(a) = &b.kind {
                        let (base, _) = crate::codegen::split_disp(a);
                        if !matches!(strip_casts(base).kind, ExprKind::Addr(_)) {
                            ptr_store = true;
                        }
                    }
                }
            })
        });
    }
    let mut out = vec![];
    for (g, wt, bad) in w {
        let gk = vkey(&g);
        if bad || ptr_store || wt < min || skip.contains(&gk) {
            continue;
        }
        let gty = g.borrow().ty.clone();
        let t = Var {
            name: ".p".into(),
            ty: gty.unqual(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: 0,
            used: true,
            label: None,
            line: 0,
            file: 0,
            init: None,
            addr_taken: false,
            ord: 0,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        };
        let tv: VarRef = Rc::new(std::cell::RefCell::new(t));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: gty.unqual(), line: 0 };
        stmt_exprs_mut(body, &mut |e| {
            walk_mut(e, &mut |x| {
                if let ExprKind::Var(v) = &x.kind {
                    if Rc::ptr_eq(v, &g) {
                        let line = x.line;
                        let ty = x.ty.clone();
                        *x = tvar.clone();
                        x.line = line;
                        x.ty = ty;
                        return true;
                    }
                }
                false
            })
        });
        let gv = Expr { kind: ExprKind::Var(g.clone()), ty: gty.clone(), line: 0 };
        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(gv)), ty: gty.unqual(), line: 0 };
        if let Stmt::Block(v, ..) = body {
            let at = v.iter().position(|x| !matches!(x, Stmt::Expr(e) if e.line == 0 && matches!(&e.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(t) if t.borrow().name.starts_with('.'))))).unwrap_or(v.len());
            v.insert(at, Stmt::Expr(set));
        } else {
            continue;
        }
        out.push((tv, gk, wt));
    }
    out
}

/// The extra reads of a variable a switch on it makes: one per case
/// compared after the first (none for a jump table).
fn switch_reads_of(s: &Stmt, k: VKey) -> usize {
    switch_reads_d(s, k, 1, false)
}

/// The same, each switch's reads scaled by ten for each loop around it
/// (when `scale`).
fn switch_reads_d(s: &Stmt, k: VKey, f: usize, scale: bool) -> usize {
    match s {
        Stmt::Switch(e, b, sl) => {
            let sl = *sl;
            let mut own = 0;
            if matches!(&strip_casts(e).kind, ExprKind::Var(v) if vkey(v) == k) {
                let mut v = vec![];
                fn cases(s: &Stmt, out: &mut Vec<i64>) {
                    match s {
                        Stmt::Case(k, _) => out.push(*k),
                        Stmt::Block(v, ..) => v.iter().for_each(|x| cases(x, out)),
                        Stmt::If(_, a, b, _) => {
                            cases(a, out);
                            if let Some(b) = b {
                                cases(b, out);
                            }
                        }
                        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => cases(b, out),
                        _ => {}
                    }
                }
                cases(b, &mut v);
                v.retain(|x| !KC_DEADCASE.with(|m| m.borrow().contains(&(sl, *x))));
                v.sort();
                v.dedup();
                let n = v.len() as i64;
                if n >= 2 {
                    let table = n >= 6 && v[v.len() - 1] - v[0] + 1 < 2 * n;
                    if !table {
                        let drop = if std::env::var("NOUNTR").is_err() { untested_values(b) } else { vec![] };
                        let m = v.iter().filter(|x| !drop.contains(x)).count() as i64;
                        own = (m - 1).max(0) as usize;
                    }
                }
            }
            own * f + switch_reads_d(b, k, f, scale)
        }
        Stmt::Block(v, ..) => v.iter().map(|x| switch_reads_d(x, k, f, scale)).sum(),
        Stmt::If(_, a, b, _) => switch_reads_d(a, k, f, scale) + b.as_ref().map_or(0, |b| switch_reads_d(b, k, f, scale)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => switch_reads_d(b, k, if scale { f * 10 } else { f }, scale),
        _ => 0,
    }
}

/// A switch on the variable itself somewhere.
fn switched_on(s: &Stmt, k: VKey) -> bool {
    match s {
        Stmt::Switch(e, b, _) => matches!(&strip_casts(e).kind, ExprKind::Var(v) if vkey(v) == k) || switched_on(b, k),
        Stmt::Block(v, ..) => v.iter().any(|x| switched_on(x, k)),
        Stmt::If(_, a, b, _) => switched_on(a, k) || b.as_ref().map_or(false, |b| switched_on(b, k)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => switched_on(b, k),
        _ => false,
    }
}

/// Every loop sits inside a switch's arm (and there is one).
fn loops_in_switch_only(s: &Stmt) -> bool {
    fn walk(s: &Stmt, insw: bool, inn: &mut bool, out: &mut bool) {
        match s {
            Stmt::Switch(_, b, _) => walk(b, true, inn, out),
            Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, insw, inn, out)),
            Stmt::If(_, a, b, _) => { walk(a, insw, inn, out); if let Some(b) = b { walk(b, insw, inn, out); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => { if insw { *inn = true } else { *out = true } walk(b, insw, inn, out) }
            _ => {}
        }
    }
    let (mut i, mut o) = (false, false);
    walk(s, false, &mut i, &mut o);
    i && !o
}

/// A switch on a computed value (held in a temporary of the code's own).
fn temp_switch(s: &Stmt) -> bool {
    match s {
        Stmt::Switch(e, b, _) => !(matches!(&strip_casts(e).kind, ExprKind::Var(_)) || std::env::var("NOLSWTG").is_err() && matches!(&strip_casts(e).kind, ExprKind::Deref(x) if matches!(&x.kind, ExprKind::Var(t) if &*t.borrow().name == ".g"))) || temp_switch(b),
        Stmt::Block(v, ..) => v.iter().any(temp_switch),
        Stmt::If(_, a, b, _) => temp_switch(a) || b.as_ref().map_or(false, |b| temp_switch(b)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => temp_switch(b),
        _ => false,
    }
}

fn count_cases(s: &Stmt) -> u64 {
    match s {
        Stmt::Case(..) => 1,
        Stmt::Block(v, ..) => v.iter().map(count_cases).sum(),
        Stmt::If(_, a, b, _) => count_cases(a) + b.as_ref().map_or(0, |b| count_cases(b)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => count_cases(b),
        _ => 0,
    }
}

fn switch_reads(s: &Stmt, out: &mut Vec<(VarRef, u64)>) {
    match s {
        Stmt::Switch(e, b, sl) => {
            let mut n = count_cases(b);
            if (2..6).contains(&n) && std::env::var("NOUNTR").is_err() {
                n -= untested_cases(b).len() as u64;
            }
            // (cases known not reached: not compared)
            n = n.saturating_sub(KC_DEADCASE.with(|m| m.borrow().iter().filter(|x| x.0 == *sl).count()) as u64);
            let mut x = strip_casts(e);
            if let ExprKind::IncDec(_, _, y) = &x.kind {
                x = strip_casts(y);
            }
            if let ExprKind::Var(v) = &x.kind {
                if (1..6).contains(&n) && n >= 2 {
                    out.push((v.clone(), n - 1));
                }
            }
            switch_reads(b, out);
        }
        Stmt::Block(v, ..) => v.iter().for_each(|x| switch_reads(x, out)),
        Stmt::If(_, a, b, _) => {
            switch_reads(a, out);
            if let Some(b) = b {
                switch_reads(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => switch_reads(b, out),
        _ => {}
    }
}

/// (debugging) each global's references in a function, weighted by loops
pub fn dump_globals(fname: &str, body: &Stmt) {
    if std::env::var("DUMPG").as_deref() == Ok("3") {
        // per global: kind, plain refs, bit-field refs, rmw, deepest loop, weight
        let fl = flow(body);
        let mut w: Vec<(String, String, u32, u32, u32, u32, u64)> = vec![];
        let mut first: std::collections::HashMap<String, (usize, usize)> = Default::default();
        for (ni, n) in fl.nodes.iter().enumerate() {
            if let Some(e) = n.expr {
                let e = unsafe { &*e };
                let f = 10u64.pow(n.depth.min(6));
                let mut seen_bf: std::collections::HashSet<*const Expr> = Default::default();
                crate::ast::walk_expr(e, &mut |x| {
                    let mut rec = |v: &VarRef, kind: u8| {
                        let b = v.borrow();
                        if b.ty.is_func() || !(b.global || matches!(b.storage, Storage::Extern | Storage::Static)) {
                            return;
                        }
                        let name = b.name.to_string();
                        let fe = first.entry(name.clone()).or_insert((ni, ni));
                        fe.1 = ni;
                        let k = if b.ty.is_struct() { "S" } else if b.ty.is_array() { "A" } else if b.ty.is_ptr() { "P" } else { "V" };
                        let i = match w.iter().position(|q| q.0 == name) {
                            Some(i) => i,
                            None => { w.push((name, k.to_string(), 0, 0, 0, 0, 0)); w.len() - 1 }
                        };
                        let q = &mut w[i];
                        match kind { 0 => q.2 += 1, 1 => q.3 += 1, _ => q.4 += 1 }
                        q.5 = q.5.max(n.depth);
                        q.6 += f;
                    };
                    if is_bitfield(x) {
                        let mut b = x;
                        while let ExprKind::Member(y, ..) = &b.kind { b = y; }
                        if let ExprKind::Var(v) = &strip_casts(b).kind { rec(v, 1); }
                        crate::ast::walk_expr(x, &mut |y| { seen_bf.insert(y as *const Expr); });
                    }
                    if let ExprKind::IncDec(_, _, y) | ExprKind::Assign(Some(_), y, _) = &x.kind {
                        if let ExprKind::Var(v) = &strip_casts(y).kind { rec(v, 2); }
                    }
                    if let ExprKind::Var(v) = &x.kind {
                        if !seen_bf.contains(&(x as *const Expr)) { rec(v, 0); }
                    }
                });
            }
        }
        for (n, k, a, b, c, d, x) in w {
            let (f0, f1) = first[&n];
            eprintln!("GX {} _{} {} {} {} {} {} {} {} {} {}", fname, n, k, a, b, c, d, x, f0, f1, fl.nodes.len());
        }
        return;
    }
    let fl = flow(body);
    let mut w: Vec<(String, u64, u32)> = vec![];
    for n in &fl.nodes {
        if let Some(e) = n.expr {
            let mut e = unsafe { &*e }.clone();
            let f = 10u64.pow(n.depth.min(6));
            walk_mut(&mut e, &mut |x| {
                if std::env::var("DUMPG").as_deref() == Ok("2") && is_bitfield(x) {
                    return true;
                }
                // (read-modify-write: twice)
                if let ExprKind::IncDec(_, _, y) | ExprKind::Assign(Some(_), y, _) = &x.kind {
                    if let ExprKind::Var(v) = &strip_casts(y).kind {
                        let b = v.borrow();
                        if b.global || matches!(b.storage, Storage::Extern | Storage::Static) {
                            let name = b.name.to_string();
                            match w.iter_mut().find(|q| q.0 == name) {
                                Some(q) => { q.1 += f; q.2 += 1; }
                                None => w.push((name, f, 1)),
                            }
                        }
                    }
                }
                if let ExprKind::Var(v) = &x.kind {
                    let b = v.borrow();
                    if !b.ty.is_func() && matches!(b.storage, Storage::Extern | Storage::Static) || b.global && !b.ty.is_func() {
                        let name = b.name.to_string();
                        match w.iter_mut().find(|y| y.0 == name) {
                            Some(y) => { y.1 += f; y.2 += 1; }
                            None => w.push((name, f, 1)),
                        }
                    }
                }
                false
            });
        }
    }
    for (n, x, c) in w {
        eprintln!("GW {} _{} {} {}", fname, n, x, c);
    }
}

thread_local! {
    /// the optimization level the function is made at
    pub static OPT_LEVEL: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// -K SIZE in effect
    pub static KSIZE_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// a function made in the -O 3 late pass
    pub static IN_LATE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A test's variable and the constants it passes for (inclusive bounds;
/// `ne`: all but one).
struct Range {
    key: VKey,
    lo: i64,
    hi: i64,
    ne: Option<i64>,
}

thread_local! {
    /// the lines of ifs whose chain of tests known conditions decided whole
    pub static KC_FOLDED: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
    /// switch cases (switch line, value) known not reached
    pub static KC_DEADCASE: std::cell::RefCell<std::collections::HashSet<(u32, i64)>> = Default::default();
}

thread_local! {
    /// (known conditions: a global whose address is taken tested too, any
    /// write through memory forgetting all)
    static KC_ADDR: std::cell::Cell<bool> = std::cell::Cell::new(false);
}
fn test_range(e: &Expr, negate: bool) -> Option<Range> {
    let e = strip_casts(e);
    let (op, x, k) = match &e.kind {
        ExprKind::Bin(op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne), a, b) => {
            if let Some(k) = const_val(b) {
                (*op, a.as_ref(), k)
            } else if let Some(k) = const_val(a) {
                let f = match op {
                    BinOp::Lt => BinOp::Gt,
                    BinOp::Le => BinOp::Ge,
                    BinOp::Gt => BinOp::Lt,
                    BinOp::Ge => BinOp::Le,
                    o => *o,
                };
                (f, b.as_ref(), k)
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let ExprKind::Var(v) = &strip_casts(x).kind else { return None };
    {
        let vb = v.borrow();
        if vb.ty.q & Q_VOLATILE != 0 || vb.addr_taken && !KC_ADDR.with(|c| c.get()) || !vb.ty.is_integer() {
            return None;
        }
    }
    let op = if negate {
        match op {
            BinOp::Lt => BinOp::Ge,
            BinOp::Le => BinOp::Gt,
            BinOp::Gt => BinOp::Le,
            BinOp::Ge => BinOp::Lt,
            BinOp::Eq => BinOp::Ne,
            _ => BinOp::Eq,
        }
    } else {
        op
    };
    let (lo, hi, ne) = match op {
        BinOp::Lt => (i64::MIN, k - 1, None),
        BinOp::Le => (i64::MIN, k, None),
        BinOp::Gt => (k + 1, i64::MAX, None),
        BinOp::Ge => (k, i64::MAX, None),
        BinOp::Eq => (k, k, None),
        _ => (i64::MIN, i64::MAX, Some(k)),
    };
    Some(Range { key: vkey(v), lo, hi, ne })
}

/// A global's test and the values it holds when the test is `truth`.
fn fact_of(e: &Expr, truth: bool) -> Option<Range> {
    let e = strip_casts(e);
    let gv = |x: &Expr| -> Option<VKey> {
        let ExprKind::Var(v) = &strip_casts(x).kind else { return None };
        let b = v.borrow();
        if !(b.global || matches!(b.storage, Storage::Extern | Storage::Static)) || b.ty.q & (Q_VOLATILE | Q_IO) != 0 || b.addr_taken && !KC_ADDR.with(|c| c.get()) || !b.ty.is_integer() {
            return None;
        }
        Some(vkey(v))
    };
    match &e.kind {
        ExprKind::Var(_) => {
            let key = gv(e)?;
            Some(if truth { Range { key, lo: i64::MIN, hi: i64::MAX, ne: Some(0) } } else { Range { key, lo: 0, hi: 0, ne: None } })
        }
        ExprKind::Un(UnOp::LNot, x) => fact_of(x, !truth),
        _ => {
            let r = test_range(e, !truth)?;
            let ExprKind::Bin(_, a, b) = &e.kind else { return None };
            let x = if const_val(b).is_some() { a } else { b };
            gv(x)?;
            Some(r)
        }
    }
}

/// Every value `f` allows also allowed by `r`.
fn range_in(f: &Range, r: &Range) -> bool {
    match (f.ne, r.ne) {
        (_, Some(k)) => f.ne == Some(k) || f.ne.is_none() && (k < f.lo || k > f.hi),
        (None, None) => r.lo <= f.lo && f.hi <= r.hi,
        (Some(_), None) => false,
    }
}

#[derive(Clone, Default)]
struct Facts {
    /// the globals just learned: nothing run since
    fresh: Vec<VKey>,
    /// a global's values where known
    ranges: Vec<Range>,
    /// tests known as they are: (text, value, globals read)
    exact: Vec<(String, bool, Vec<VKey>)>,
}

impl Clone for Range {
    fn clone(&self) -> Self {
        Range { key: self.key, lo: self.lo, hi: self.hi, ne: self.ne }
    }
}

impl Facts {
    fn known(&self, c: &Expr) -> Option<bool> {
        if let (Some(rt), Some(rf)) = (fact_of(c, true), fact_of(c, false)) {
            for f in self.ranges.iter().filter(|f| f.key == rt.key) {
                if range_in(f, &rt) {
                    return Some(true);
                }
                if range_in(f, &rf) {
                    return Some(false);
                }
            }
        }
        let t = sx(strip_casts(c));
        self.exact.iter().find(|x| x.0 == t).map(|x| x.1)
    }
    fn learn(&mut self, c: &Expr, truth: bool) {
        let c = strip_casts(c);
        crate::ast::walk_expr(c, &mut |x| {
            if let ExprKind::Var(v) = &x.kind {
                self.fresh.push(vkey(v));
            }
        });
        match &c.kind {
            ExprKind::Un(UnOp::LNot, x) if std::env::var("NOKCSUB").is_err() && matches!(strip_casts(x).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => {
                let x = (**x).clone();
                self.learn(&x, !truth);
            }
            ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b) if {
                // (a constant side not deciding: the other's fact)
                let neutral = if *op == BinOp::LAnd { 1 } else { 0 };
                std::env::var("NOKCSUB").is_err() && (const_val(strip_casts(a)).map(|k| (k != 0) as i64) == Some(neutral) || const_val(strip_casts(b)).map(|k| (k != 0) as i64) == Some(neutral))
            } => {
                let neutral = if *op == BinOp::LAnd { 1 } else { 0 };
                let other = if const_val(strip_casts(a)).map(|k| (k != 0) as i64) == Some(neutral) { b } else { a };
                let other = (**other).clone();
                self.learn(&other, truth);
            }
            ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b) => {
                // (every part of a chain decided its way: each as it is)
                if (*op == BinOp::LAnd) == truth {
                    for x in [a, b] {
                        if std::env::var("KCNORM").is_ok() {
                            self.learn(x, truth);
                        } else {
                            self.learn_exact(x, truth);
                        }
                    }
                }
            }
            _ => {
                if let Some(r) = fact_of(c, truth) {
                    // (each fact holding together: all kept)
                    if std::env::var("NOKCMULTI").is_ok() {
                        self.ranges.retain(|f| f.key != r.key);
                    }
                    self.ranges.push(r);
                }
            }
        }
    }
    fn learn_exact(&mut self, c: &Expr, truth: bool) {
        let c = strip_casts(c);
        if let ExprKind::Bin(op @ (BinOp::LAnd | BinOp::LOr), a, b) = &c.kind {
            if (*op == BinOp::LAnd) == truth {
                self.learn_exact(a, truth);
                self.learn_exact(b, truth);
            }
            return;
        }
        if fact_of(c, truth).is_none() {
            return;
        }
        let mut g = vec![];
        crate::ast::walk_expr(c, &mut |x| {
            if let ExprKind::Var(v) = &x.kind {
                g.push(vkey(v));
            }
        });
        self.exact.push((sx(c), truth, g));
    }
    fn kill(&mut self, k: VKey) {
        self.ranges.retain(|f| f.key != k);
        self.exact.retain(|x| !x.2.contains(&k));
    }
    fn clear(&mut self) {
        self.ranges.clear();
        self.exact.clear();
    }
    /// what a piece of code writes forgotten
    fn kill_stmt(&mut self, s: &Stmt) {
        let mut vars = vec![];
        let mut mem = false;
        each_expr(s, &mut |e| kc_writes(e, &mut vars, &mut mem));
        if mem {
            self.clear();
        }
        for v in vars {
            self.kill(v);
        }
    }
}

/// What an expression writes, a member of a named variable as that variable.
fn kc_writes(e: &Expr, vars: &mut Vec<VKey>, mem: &mut bool) {
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
            let mut b = strip_casts(l);
            while let ExprKind::Member(y, _, _, _) = &b.kind {
                b = strip_casts(y);
            }
            match &b.kind {
                ExprKind::Var(v) if !v.borrow().ty.is_ptr() => vars.push(vkey(v)),
                _ => *mem = true,
            }
        }
        ExprKind::Addr(_) | ExprKind::Call(..) | ExprKind::Builtin(..) => *mem = true,
        _ => {}
    });
}

/// Optimized (-O 3): a global's test whose outcome earlier tests decide
/// (nothing written between): made a constant.
/// Within a condition: a test decided by the operands of && and || before
/// it made a constant (the condition's facts as each operand is reached).
fn kc_sub(e: &mut Expr, f: &Facts, top: bool) -> usize {
    let mut n = 0;
    match &mut e.kind {
        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b) => {
            let and = matches!(e.kind, ExprKind::Bin(BinOp::LAnd, ..));
            let ExprKind::Bin(_, a, b) = &mut e.kind else { unreachable!() };
            n += kc_sub(a, f, false);
            let mut f2 = f.clone();
            f2.fresh.clear();
            f2.learn(a, and);
            n += kc_sub(b, &f2, false);
            // (the second part decided against: the whole, the first part
            // having no effect)
            if std::env::var("NOKCAND0").is_err() && const_val(strip_casts(b)).map(|k| (k != 0) != and) == Some(true) {
                let pure = { let mut v = vec![]; let mut m = false; kc_writes(a, &mut v, &mut m); !m && v.is_empty() };
                if pure {
                    let line = e.line;
                    *e = Expr { kind: ExprKind::Const((!and) as i64), ty: Ty::int(), line };
                }
            }
        }
        ExprKind::Un(UnOp::LNot, x) => n += kc_sub(x, f, false),
        _ if !top => {
            let pure = { let mut v = vec![]; let mut m = false; kc_writes(e, &mut v, &mut m); !m && v.is_empty() };
            if pure && (test_range(e, false).is_some() || std::env::var("KCSUBVAR").is_ok() && matches!(strip_casts(e).kind, ExprKind::Var(_))) {
                if let Some(t) = f.known(e) {
                    if std::env::var("DBGKC").is_ok() {
                        eprintln!("KCS {} {} line {}", sx(e), t, e.line);
                    }
                    let line = e.line;
                    *e = Expr { kind: ExprKind::Const(t as i64), ty: Ty::int(), line };
                    n += 1;
                }
            }
        }
        _ => {}
    }
    n
}

thread_local! {
    /// else-if chains whose first test's leading part fails to the end
    pub static LEAD_END: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
    /// the later arms of such a chain: their test's line twice
    pub static LEAD_DUP: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
    /// ifs whose test's later part shares a value with the then arm: a
    /// label numbered for the split test
    /// the last allocation's order of trial
    pub static ALLOC_ORDER: std::cell::RefCell<Vec<VKey>> = Default::default();
    pub static IFP_SPLIT: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default();
}

/// A chain of && without its leftmost operand.
fn drop_lead(e: &mut Expr) {
    let ExprKind::Bin(BinOp::LAnd, a, b) = &mut e.kind else { return };
    if matches!(a.kind, ExprKind::Bin(BinOp::LAnd, ..)) {
        drop_lead(a);
    } else {
        let r = (**b).clone();
        *e = r;
    }
}

/// The leftmost operand of a chain of &&.
fn lead_of(e: &mut Expr) -> &mut Expr {
    match e.kind {
        ExprKind::Bin(BinOp::LAnd, ..) => match &mut e.kind {
            ExprKind::Bin(BinOp::LAnd, a, _) => lead_of(a),
            _ => unreachable!(),
        },
        _ => e,
    }
}

/// Optimized (-O 3): an else-if chain, no last else, each test led by the
/// same pure test `a && ...`: a tested once, its failure to the chain's
/// end; the later arms' copies made true (their lines kept).
fn lead_conj(s: &mut Stmt) {
    match s {
        Stmt::Block(v, ..) => {
            for x in v.iter_mut() {
                lead_conj(x);
            }
            return;
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => {
            lead_conj(b);
            return;
        }
        Stmt::If(..) => {}
        _ => return,
    }
    // (the chain's tests)
    let mut keys = vec![];
    let mut ok = true;
    {
        let mut cur: &Stmt = s;
        loop {
            let Stmt::If(c, _, b, _) = cur else { break };
            if !matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd, ..)) {
                ok = false;
                break;
            }
            let mut x: &Expr = c;
            while let ExprKind::Bin(BinOp::LAnd, a, _) = &strip_casts(x).kind {
                x = a;
            }
            keys.push(sx(x));
            match b {
                None => break,
                Some(b) if matches!(**b, Stmt::If(..)) => cur = b,
                Some(_) => {
                    ok = false;
                    break;
                }
            }
        }
    }
    let pure_lead = |s: &mut Stmt| {
        let Stmt::If(c, ..) = s else { return false };
        let a = lead_of(c);
        let mut v = vec![];
        let mut m = false;
        kc_writes(a, &mut v, &mut m);
        !m && v.is_empty() && !matches!(a.kind, ExprKind::Call(..)) && !matches!(strip_casts(a).kind, ExprKind::Bin(BinOp::LOr | BinOp::LAnd, ..) | ExprKind::Un(UnOp::LNot, _))
    };
    if ok && keys.len() >= 2 && keys.iter().all(|k| *k == keys[0]) && pure_lead(s) {
        if let Stmt::If(_, _, _, l) = s {
            LEAD_END.with(|m| m.borrow_mut().insert(*l));
        }
        let Stmt::If(_, a, b, _) = s else { unreachable!() };
        lead_conj(a);
        let mut cur = b.as_deref_mut();
        while let Some(Stmt::If(c, a, b, l)) = cur {
            drop_lead(c);
            LEAD_DUP.with(|m| m.borrow_mut().insert(*l));
            lead_conj(a);
            cur = b.as_deref_mut();
        }
        return;
    }
    if let Stmt::If(_, a, b, _) = s {
        lead_conj(a);
        if let Some(b) = b {
            lead_conj(b);
        }
    }
}

fn known_conds(s: &mut Stmt, f: &mut Facts) {
    match s {
        Stmt::Block(v, ..) => {
            for x in v.iter_mut() {
                known_conds(x, f);
                if !matches!(x, Stmt::Empty(_)) {
                    f.fresh.clear();
                }
            }
        }
        Stmt::If(c, a, b, l) => {
            let was_and = matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
            let mut cvars = vec![];
            crate::ast::walk_expr(c, &mut |x| {
                if let ExprKind::Var(v) = &x.kind {
                    cvars.push(vkey(v));
                }
            });
            if std::env::var("NOKCSUB").is_err() {
                kc_sub(c, f, true);
            }
            // (a chain decided whole: what was known of its variables
            // forgotten)
            if was_and && matches!(c.kind, ExprKind::Const(_)) && std::env::var("NOKCANDK").is_err() {
                for v in &cvars {
                    f.kill(*v);
                }
                KC_FOLDED.with(|m| m.borrow_mut().insert(*l));
            }
            let mut vars = vec![];
            let mut mem = false;
            kc_writes(c, &mut vars, &mut mem);
            if !mem && vars.is_empty() {
                // (a variable's own truth known, no else: tested still)
                let bare = matches!(strip_casts(c).kind, ExprKind::Var(_));
                // (one right after the test that told: left to the jumps,
                // or a compare always passing made as an implied else-if)
                let mut fresh = false;
                crate::ast::walk_expr(c, &mut |x| {
                    if let ExprKind::Var(v) = &x.kind {
                        fresh |= f.fresh.contains(&vkey(v));
                    }
                });
                let fresh = fresh && std::env::var("NOKCFRESH").is_err();
                let cmp = test_range(c, false).is_some();
                if fresh && cmp && f.known(c) == Some(true) && std::env::var("NOKCIMPL").is_err() {
                    let line = c.line;
                    if std::env::var("NOKNOWNC").is_err() {
                        *c = Expr { kind: ExprKind::Const(1), ty: Ty::int(), line };
                        *b = None;
                        *l = NOLINE;
                    }
                }
                if let Some(t) = f.known(c).filter(|t| !(*t && bare && b.is_none()) && !fresh) {
                    if std::env::var("DBGKC").is_ok() {
                        eprintln!("KC {} {} line {}", sx(c), t, c.line);
                    }
                    if std::env::var("NOKNOWNC").is_err() {
                        let line = c.line;
                        let orig = c.clone();
                        *c = Expr { kind: ExprKind::Const(t as i64), ty: Ty::int(), line };
                        let _ = orig;
                    }
                }
            }
            let orig = c.clone();
            if mem {
                f.clear();
            }
            for v in vars {
                f.kill(v);
            }
            let mut ft = f.clone();
            ft.fresh.clear();
            ft.learn(&orig, true);
            known_conds(a, &mut ft);
            if let Some(b) = b {
                let mut fe = f.clone();
                fe.fresh.clear();
                fe.learn(&orig, false);
                known_conds(b, &mut fe);
            }
            f.kill_stmt(a);
            if let Some(b) = b {
                f.kill_stmt(b);
            }
        }
        Stmt::Switch(e, b, line) if std::env::var("NOKCCASE").is_err() && {
            let mut v = vec![];
            let mut m = false;
            kc_writes(e, &mut v, &mut m);
            !m && v.is_empty()
        } => {
            // (a case its value cannot reach: not tested)
            let mut cs = vec![];
            fn cases(s: &Stmt, out: &mut Vec<i64>) {
                match s {
                    Stmt::Case(v, _) => out.push(*v),
                    Stmt::Block(v, ..) => v.iter().for_each(|x| cases(x, out)),
                    Stmt::If(_, a, b, _) => {
                        cases(a, out);
                        if let Some(b) = b {
                            cases(b, out);
                        }
                    }
                    _ => {}
                }
            }
            cases(b, &mut cs);
            for k in cs {
                let t = Expr { kind: ExprKind::Bin(BinOp::Eq, Box::new(e.clone()), Box::new(Expr { kind: ExprKind::Const(k), ty: Ty::int(), line: e.line })), ty: Ty::int(), line: e.line };
                if f.known(&t) == Some(false) {
                    KC_DEADCASE.with(|m| m.borrow_mut().insert((*line, k)));
                }
            }
            f.kill_stmt(s);
            let mut fi = f.clone();
            if let Stmt::Switch(_, b, _) = s {
                known_conds(b, &mut fi);
            }
        }
        Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) => {
            // (entered again: what it writes forgotten first)
            f.kill_stmt(s);
            let mut fi = f.clone();
            match s {
                Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => known_conds(b, &mut fi),
                _ => {}
            }
        }
        Stmt::Goto(..) | Stmt::Label(..) => f.clear(),
        _ => f.kill_stmt(s),
    }
}

/// Optimized (-O 3): `if (a) X else if (b) Y` where a's failing makes b
/// pass: `if (a) X else Y`.
fn implied_elif(s: &mut Stmt) {
    let Stmt::If(c1, _, Some(b), _) = s else { return };
    let Some(r1) = test_range(c1, true) else { return };
    if r1.ne.is_some() {
        return;
    }
    let inner = match b.as_mut() {
        Stmt::If(..) => b.as_mut(),
        _ => return,
    };
    let Stmt::If(c2, y, e2, l2) = inner else { return };
    let Some(r2) = test_range(c2, false) else { return };
    if r2.key != r1.key {
        return;
    }
    let holds = match r2.ne {
        Some(k) => k < r1.lo || k > r1.hi,
        None => r2.lo <= r1.lo && r1.hi <= r2.hi,
    };
    if holds {
        if std::env::var("IMPLDROP").is_ok() {
            let y = std::mem::replace(y.as_mut(), Stmt::Empty(0));
            **b = y;
            return;
        }
        // (its labels still given: the test always passing)
        let line = c2.line;
        *c2 = Expr { kind: ExprKind::Const(1), ty: Ty::int(), line };
        *e2 = None;
        *l2 = NOLINE;
        let _ = y;
    }
}

/// The `{` line of an else made by sink_to_else (its label given late).
pub const LATE_ELSE: u32 = u32::MAX - 9;

/// Optimized (-O 3): `x = k; ...; if (c) { ..x = e.. }` with the then
/// arm setting x before any read of it: the first store moved to an else
/// of its own.
fn sink_to_else(s: &mut Stmt) {
    let Stmt::Block(v, ..) = s else { return };
    // (`if ((x = e) op k) { x = f; }`: e kept in a temporary, x set from it
    // in an else of its own)
    if std::env::var("NOSINKCOND").is_err() {
        for st in v.iter_mut() {
            let Stmt::If(c, a, b @ None, _) = st else { continue };
            let cl = c.line;
            let ExprKind::Bin(op, lhs, _) = &mut strip_casts_mut(c).kind else { continue };
            if !matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne) {
                continue;
            }
            let lhs = strip_casts_mut(lhs);
            // (`++x` and `x op= e` as `x = x op e`)
            let mut compound = false;
            if std::env::var("NOSINKCOMP").is_err() {
                let conv = match &lhs.kind {
                    ExprKind::IncDec(inc, true, l) => Some((if *inc { BinOp::Add } else { BinOp::Sub }, l.clone(), Box::new(Expr { kind: ExprKind::Const(1), ty: Ty::int(), line: lhs.line }))),
                    ExprKind::Assign(Some(op @ (BinOp::Add | BinOp::Sub)), l, r) => Some((*op, l.clone(), r.clone())),
                    _ => None,
                };
                // (only when the then arm sets x first)
                let sets_first = |l: &Expr| {
                    let ExprKind::Var(x) = &strip_casts(l).kind else { return false };
                    let k = vkey(x);
                    let first = match a.as_ref() {
                        Stmt::Block(xs, ..) => xs.iter().find(|y| !matches!(y, Stmt::Empty(_))),
                        y => Some(y),
                    };
                    matches!(first, Some(Stmt::Expr(e)) if matches!(&e.kind, ExprKind::Assign(None, l2, r2) if matches!(&strip_casts(l2).kind, ExprKind::Var(y) if vkey(y) == k) && !mentions(r2, k)))
                };
                if let Some((op, l, r)) = conv {
                    // (a word: incremented in place)
                    let word = std::env::var("NOSINKCB").is_err() && l.ty.size(&Model::default()) >= 2;
                    if sets_first(&l) && const_val(&r).is_some() && !word {
                        let lt = l.ty.clone();
                        let wide = if lt.size(&Model::default()) < 2 { Expr { kind: ExprKind::Cast(l.clone(), true), ty: Ty::int(), line: l.line } } else { (*l).clone() };
                        let ty = lt.clone();
                        let rv = Expr { kind: ExprKind::Bin(op, Box::new(wide), r), ty, line: lhs.line };
                        lhs.kind = ExprKind::Assign(None, l, Box::new(rv));
                        lhs.ty = lt;
                        compound = true;
                    }
                }
            }
            let ExprKind::Assign(None, l, r) = &mut lhs.kind else { continue };
            let ExprKind::Var(x) = &strip_casts(&**l).kind else { continue };
            let k = vkey(x);
            {
                let xb = x.borrow();
                if xb.ty.q & Q_VOLATILE != 0 || xb.addr_taken || !xb.ty.is_integer() || mentions(r, k) && !compound {
                    continue;
                }
            }
            let first = match a.as_ref() {
                Stmt::Block(xs, ..) => xs.iter().find(|y| !matches!(y, Stmt::Empty(_))),
                y => Some(y),
            };
            let sets = matches!(first, Some(Stmt::Expr(e)) if matches!(&e.kind, ExprKind::Assign(None, l2, r2) if matches!(&strip_casts(l2).kind, ExprKind::Var(y) if vkey(y) == k) && !mentions(r2, k)));
            if !sets {
                continue;
            }
            let mut t = atemp(&l.ty);
            if let ExprKind::Var(tv) = &t.kind {
                tv.borrow_mut().name = ".ct".into();
            }
            t.line = lhs.line;
            let store = Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(t.clone())), ty: l.ty.clone(), line: cl };
            *l = Box::new(t);
            *b = Some(Box::new(Stmt::Block(vec![Stmt::Expr(store)], cl, LATE_ELSE)));
            SINK_ORDER.with(|m| m.borrow_mut().push(cl));
        }
    }
    let mut i = 0;
    while i < v.len() {
        let key = match &v[i] {
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign(None, l, r) if const_val(r).is_some() || std::env::var("NOSINKPURE").is_err() && pure_read(r) && (matches!(v.get(i + 1), Some(Stmt::If(..))) || std::env::var("NOSINKRUN").is_err() && sink_run(v, i)) => match &strip_casts(l).kind {
                    ExprKind::Var(x) if x.borrow().ty.q & Q_VOLATILE == 0 && !x.borrow().addr_taken && x.borrow().ty.is_integer() => Some((vkey(x), x.borrow().global || x.borrow().storage == Storage::Static)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        let Some((k, global)) = key else {
            i += 1;
            continue;
        };
        // (constants stored to others between)
        let mut j = i + 1;
        while j < v.len() {
            let ok = match &v[j] {
                Stmt::Expr(e) => match &e.kind {
                    ExprKind::Assign(None, l, r) => {
                        let mut bad = false;
                        crate::ast::walk_expr(e, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::IncDec(..) | ExprKind::Assign(..)) && !std::ptr::eq(y, e));
                        crate::ast::walk_expr(l, &mut |y| bad |= matches!(y.kind, ExprKind::Deref(_)));
                        !bad && !mentions(l, k) && !mentions(r, k)
                    }
                    // (a local's constant past a call that leaves
                    // it alone (NOSINKCALL))
                    _ => std::env::var("NOSINKCALL").is_err() && !global && !stmt_mentions(&v[j], k) && matches!(&v[i], Stmt::Expr(e0) if matches!(&e0.kind, ExprKind::Assign(None, _, r0) if const_val(r0).is_some())),
                },
                // (any statement leaving a local alone)
                x if std::env::var("NOSINKOVER").is_err() && !global && !stmt_mentions(x, k) && !has_label_stmt(x) => true,
                _ => false,
            };
            if !ok {
                break;
            }
            j += 1;
        }
        if std::env::var("DBGSINK").is_ok() {
            eprintln!("SINK i={} j={} n={} all={:?}", i, j, v.len(), v.iter().map(|x| format!("{:?}", std::mem::discriminant(x))).collect::<Vec<_>>());
        }
        // (the then arm's first use `x op= k` with x's constant known:
        // folded to a store)
        let mut cand = v.get(j).cloned();
        if std::env::var("NOSINKCMPD").is_err() && !global {
            let c0 = match &v[i] {
                Stmt::Expr(e) => match &e.kind {
                    ExprKind::Assign(None, _, r) => const_val(r),
                    _ => None,
                },
                _ => None,
            };
            if let (Some(c0), Some(Stmt::If(_, a, None, _))) = (c0, cand.as_mut()) {
                let list: Vec<&mut Stmt> = match a.as_mut() {
                    Stmt::Block(xs, ..) => xs.iter_mut().collect(),
                    x => vec![x],
                };
                for st in list {
                    let Stmt::Expr(e) = st else { break };
                    if !stmt_mentions(&Stmt::Expr(e.clone()), k) {
                        let mut call = false;
                        crate::ast::walk_expr(e, &mut |y| call |= matches!(y.kind, ExprKind::Call(..)));
                        if call {
                            break;
                        }
                        continue;
                    }
                    if let ExprKind::Assign(Some(op), l, r) = &e.kind {
                        if let (ExprKind::Var(x), Some(kk)) = (&strip_casts(l).kind, const_val(r)) {
                            if vkey(x) == k && x.borrow().ty.is_integer() {
                                let val = match op {
                                    BinOp::Or => Some(c0 | kk),
                                    BinOp::And => Some(c0 & kk),
                                    BinOp::Xor => Some(c0 ^ kk),
                                    BinOp::Add => Some(c0 + kk),
                                    BinOp::Sub => Some(c0 - kk),
                                    _ => None,
                                };
                                if let Some(val) = val {
                                    let sz = l.ty.size(&Default::default());
                                    let val = if sz < 8 { let m = (1i64 << (8 * sz)) - 1; let u = val & m; if l.ty.is_signed() && u >> (8 * sz - 1) & 1 == 1 { u - (m + 1) } else { u } } else { val };
                                    let line = r.line;
                                    let nl = (**l).clone();
                                    let ty = e.ty.clone();
                                    let lt = l.ty.clone();
                                    e.kind = ExprKind::Assign(None, Box::new(nl), Box::new(Expr { kind: ExprKind::Const(val), ty: lt, line }));
                                    e.ty = ty;
                                }
                            }
                        }
                    }
                    break;
                }
            }
        }
        // (-K SIZE: a local's constant read in the test and in the then
        // arm before the arm sets it: the constant put there; NOSINKSUB;
        // SINKSUB=1: at -O 3 and up too, where it moves af's label chain)
        let sinksub = std::env::var("NOSINKSUB").is_err() && (KSIZE_ON.with(|c| c.get()) || std::env::var("SINKSUB").is_ok());
        if sinksub && !global {
            let c0 = match &v[i] {
                Stmt::Expr(e) => match &e.kind {
                    ExprKind::Assign(None, _, r) => const_val(r),
                    _ => None,
                },
                _ => None,
            };
            if let (Some(c0), Some(Stmt::If(c, a, None, _))) = (c0, cand.as_ref()) {
                let mut c2 = c.clone();
                let mut a2 = (**a).clone();
                let mut ok = !matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                let sub = |e: &mut Expr| {
                    walk_mut(e, &mut |x| {
                        if matches!(&x.kind, ExprKind::Var(y) if vkey(y) == k) {
                            let (ty, line) = (x.ty.clone(), x.line);
                            *x = Expr { kind: ExprKind::Const(c0), ty, line };
                            return true;
                        }
                        false
                    });
                    // (a zero added: dropped)
                    if c0 == 0 {
                        fn fold0(x: &mut Expr) {
                            walk_mut(x, &mut |y| {
                                if let ExprKind::Bin(BinOp::Add, a, b) = &mut y.kind {
                                    if const_val(strip_casts(b)) == Some(0) && a.ty.size(&Model::default()) == y.ty.size(&Model::default()) {
                                        let ty = y.ty.clone();
                                        let mut na = (**a).clone();
                                        fold0(&mut na);
                                        na.ty = ty;
                                        *y = na;
                                        return true;
                                    }
                                }
                                false
                            });
                        }
                        fold0(e);
                    }
                };
                let mut set = false;
                if ok {
                    sub(&mut c2);
                    let list: Vec<&mut Stmt> = match &mut a2 {
                        Stmt::Block(xs, ..) => xs.iter_mut().collect(),
                        x => vec![x],
                    };
                    for st in list {
                        match st {
                            Stmt::Empty(_) => {}
                            Stmt::Expr(e) => {
                                if let ExprKind::Assign(None, l, r) = &e.kind {
                                    if matches!(&strip_casts(l).kind, ExprKind::Var(y) if vkey(y) == k) && !mentions(r, k) {
                                        set = true;
                                        break;
                                    }
                                }
                                // (x changed in it: not)
                                let mut chg = false;
                                crate::ast::walk_expr(e, &mut |y| chg |= matches!(&y.kind, ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) if mentions(l, k)) || matches!(y.kind, ExprKind::Call(..)));
                                if chg {
                                    ok = false;
                                    break;
                                }
                                sub(e);
                            }
                            _ => {
                                ok = false;
                                break;
                            }
                        }
                    }
                }
                if ok && set && (mentions(c, k) || stmt_mentions(a, k)) {
                    cand = Some(Stmt::If(c2, Box::new(a2), None, match cand.as_ref() { Some(Stmt::If(_, _, _, l)) => *l, _ => 0 }));
                }
            }
        }
        let fits = match cand.as_ref() {
            Some(Stmt::If(c, a, b0, _)) if (b0.is_none() || std::env::var("NOSINKRUN").is_err() && matches!(b0.as_deref(), Some(Stmt::Block(_, _, st)) if *st == LATE_ELSE)) && !mentions(c, k) && !matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => {
                // (the then arm: x set at its top level before any read, or
                // a call when x is not a local)
                let list: Vec<&Stmt> = match a.as_ref() {
                    Stmt::Block(xs, ..) => xs.iter().collect(),
                    x => vec![x],
                };
                // (nothing but plain statements in it)
                if std::env::var("SINKANY").is_err() && list.iter().any(|x| !matches!(x, Stmt::Expr(_) | Stmt::Empty(_))) {
                    i += 1;
                    continue;
                }
                let mut set = false;
                for st in list {
                    let Stmt::Expr(e) = st else { break };
                    let lhs_x = matches!(&e.kind, ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(x) if vkey(x) == k) && !mentions(r, k));
                    if lhs_x {
                        set = true;
                        break;
                    }
                    if mentions(e, k) {
                        break;
                    }
                    let mut call = false;
                    crate::ast::walk_expr(e, &mut |y| call |= matches!(y.kind, ExprKind::Call(..)));
                    if call && global {
                        break;
                    }
                }
                set
            }
            _ => false,
        };
        if !fits {
            i += 1;
            continue;
        }
        let line = match &v[i] {
            Stmt::Expr(e) => e.line,
            _ => 0,
        };
        let st = std::mem::replace(&mut v[i], Stmt::Expr(Expr { kind: ExprKind::Const(0), ty: Ty::int(), line }));
        if let Some(c) = cand {
            v[j] = c;
        }
        if let Stmt::If(c, ..) = &v[j] {
            SINK_ORDER.with(|m| m.borrow_mut().push(c.line));
        }
        if let Stmt::If(_, _, b, _) = &mut v[j] {
            else_add(b, st, line);
        }
        i = if std::env::var("NOSINKCMPD").is_err() { i + 1 } else { j + 1 };
    }
    sink_cast(v);
}

/// Optimized: the cases of a switch body not compared (when no jump table
/// is made): one sharing the default's label, or a break just before the
/// default's break.
pub fn untested_cases(body: &Stmt) -> std::collections::HashSet<*const Stmt> {
    let mut with_def: std::collections::HashSet<*const Stmt> = Default::default();
    if std::env::var("NOCASEDEF").is_ok() {
        return with_def;
    }
    // (a label is parsed with its statement: `case a: default: s` nested;
    // the labels of a run, and whether its statement is a break)
    fn run<'a>(s: &'a Stmt, out: &mut Vec<&'a Stmt>) -> bool {
        if let Stmt::Block(v, u32::MAX, _) = s {
            if let Some(l @ (Stmt::Case(..) | Stmt::Default(_))) = v.first() {
                out.push(l);
                return match v.get(1) {
                    Some(n) => run(n, out),
                    None => false,
                };
            }
        }
        matches!(s, Stmt::Break(..))
    }
    if let Stmt::Block(v, ..) = body {
        let runs: Vec<(Vec<&Stmt>, bool)> = v
            .iter()
            .map(|x| {
                let mut r = vec![];
                let b = run(x, &mut r);
                (r, b)
            })
            .filter(|(r, _)| !r.is_empty())
            .collect();
        let is_def = |r: &Vec<&Stmt>| r.iter().any(|y| matches!(y, Stmt::Default(_)));
        for (i, (r, b)) in runs.iter().enumerate() {
            let with = r.len() > 1 && is_def(r);
            let to_end = *b && matches!(runs.get(i + 1), Some((n, true)) if is_def(n)) && std::env::var("NOCASEBRK").is_err();
            if with || to_end {
                for y in r {
                    if matches!(y, Stmt::Case(..)) {
                        with_def.insert(*y as *const Stmt);
                    }
                }
            }
        }
    }
    with_def
}

/// The cases that only break when the default also only breaks (or there
/// is none): they go where no case does.
pub fn break_cases(body: &Stmt) -> std::collections::HashSet<i64> {
    let mut out: std::collections::HashSet<i64> = Default::default();
    fn run<'a>(s: &'a Stmt, out: &mut Vec<&'a Stmt>) -> bool {
        if let Stmt::Block(v, u32::MAX, _) = s {
            if let Some(l @ (Stmt::Case(..) | Stmt::Default(_))) = v.first() {
                out.push(l);
                return match v.get(1) {
                    Some(n) => run(n, out),
                    None => false,
                };
            }
        }
        matches!(s, Stmt::Break(..))
    }
    if let Stmt::Block(v, ..) = body {
        let runs: Vec<(Vec<&Stmt>, bool)> = v.iter().map(|x| { let mut r = vec![]; let b = run(x, &mut r); (r, b) }).filter(|(r, _)| !r.is_empty()).collect();
        let is_def = |r: &Vec<&Stmt>| r.iter().any(|y| matches!(y, Stmt::Default(_)));
        if runs.iter().all(|(r, b)| !is_def(r) || *b) {
            for (r, b) in &runs {
                if *b {
                    for y in r {
                        if let Stmt::Case(k, _) = y {
                            out.insert(*k);
                        }
                    }
                }
            }
        }
    }
    out
}

/// The values of the cases a switch body compares (when no jump table).
fn untested_values(body: &Stmt) -> Vec<i64> {
    untested_cases(body).iter().map(|p| match unsafe { &**p } {
        Stmt::Case(k, _) => *k,
        _ => 0,
    }).collect()
}

/// (-O 4: a loop stepping a named local down by one, its body's one
/// statement indexing a cast pointer at the local less one: that
/// difference kept (`.sti`), set before the statement, the step the local
/// set from it)
pub fn cse_stepidx(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOSTEPIX").is_ok() || OPT_LEVEL.with(|l| l.get()) < 4 {
        return out;
    }
    // (`(cast)&sym + (i - 1)`: i's key)
    fn hit(x: &Expr, k: VKey) -> bool {
        let ExprKind::Bin(BinOp::Add, a, d) = &x.kind else { return false };
        if !x.ty.is_ptr() || !matches!(&a.kind, ExprKind::Cast(y, _) if matches!(&y.kind, ExprKind::Addr(_))) {
            return false;
        }
        matches!(&d.kind, ExprKind::Bin(BinOp::Sub, v, c) if const_val(c) == Some(1) && matches!(&strip_casts(v).kind, ExprKind::Var(w) if vkey(w) == k))
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| walk(x, out)),
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b {
                    walk(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            Stmt::For(_, _, step, b, ..) => {
                walk(b, out);
                let Some(st) = step else { return };
                let ExprKind::IncDec(false, _, iv) = &st.kind else { return };
                let ExprKind::Var(i) = &iv.kind else { return };
                let i = i.clone();
                let k = vkey(&i);
                {
                    let ib = i.borrow();
                    if ib.global || ib.addr_taken || ib.name.starts_with('.') || matches!(ib.storage, Storage::Extern | Storage::Static) || !ib.ty.is_integer() || ib.ty.size(&Default::default()) != 1 || ib.ty.is_signed() {
                        return;
                    }
                }
                let Stmt::Block(v, ..) = &mut **b else { return };
                let w: Vec<usize> = (0..v.len()).filter(|&j| !matches!(v[j], Stmt::Empty(_))).collect();
                if w.len() != 1 {
                    return;
                }
                let Stmt::Expr(e) = &mut v[w[0]] else { return };
                // (the local not written in it)
                let mut wr = false;
                let mut n = 0usize;
                let mut d: Option<Expr> = None;
                crate::ast::walk_expr(e, &mut |x| {
                    if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                        if matches!(&strip_casts(l).kind, ExprKind::Var(w) if vkey(w) == k) { wr = true; }
                    }
                    if hit(x, k) {
                        n += 1;
                        if let ExprKind::Bin(_, _, dd) = &x.kind { d = Some((**dd).clone()); }
                    }
                });
                let Some(d) = d else { return };
                if wr || n == 0 {
                    return;
                }
                let line = e.line;
                let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".sti".into(), ty: d.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7500 - out.len() as u32, used: true, label: None, line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
                let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: d.ty.clone(), line };
                walk_mut(e, &mut |x| {
                    if hit(x, k) {
                        if let ExprKind::Bin(_, _, dd) = &mut x.kind {
                            **dd = tvar.clone();
                        }
                        return true;
                    }
                    false
                });
                let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(d)), ty: tvar.ty.clone(), line };
                // (a statement of its own: the local still live past it)
                v.insert(w[0], Stmt::Expr(set));
                let ity = i.borrow().ty.clone();
                let sline = st.line;
                *st = Expr { kind: ExprKind::Assign(None, Box::new(Expr { kind: ExprKind::Var(i.clone()), ty: ity.clone(), line: sline }), Box::new(Expr { kind: ExprKind::Cast(Box::new(tvar.clone()), true), ty: ity.clone(), line: sline })), ty: ity, line: sline };
                out.push(tv);
            }
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

/// (debugging) an expression in short.
/// A hoisted row plus an index (`.lh + j`) read in the tests of a chain of
/// ifs (each but the last left by a jump): the sum kept in a temporary
/// (`.csr`), the reads `@RWt+_sym`.
pub fn cse_rowidx(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOCSROW").is_ok() {
        return out;
    }
    fn idx_ok(e: &Expr) -> Option<VKey> {
        let ExprKind::Var(v) = &strip_casts(e).kind else { return None };
        let vb = v.borrow();
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || vb.global || vb.storage == Storage::Static || !vb.ty.is_integer() || vb.name.starts_with('.') {
            return None;
        }
        Some(vkey(v))
    }
    fn lh_of(e: &Expr) -> Option<&VarRef> {
        match &strip_casts(e).kind { ExprKind::Var(l) if &*l.borrow().name == ".lh" => Some(l), _ => None }
    }
    // (`((&sym + .lh) + idx) + k`, a byte's address: the row's .lh, the
    // index, the constant)
    fn row_flat(x: &Expr) -> Option<(&Expr, &Expr, &Expr, &Expr)> {
        if std::env::var("NOCSROWC").is_ok() || !x.ty.is_ptr() || x.ty.pointee().map_or(true, |t| t.size(&Default::default()) != 1) {
            return None;
        }
        let ExprKind::Bin(BinOp::Add, a, k) = &x.kind else { return None };
        const_val(k)?;
        let ExprKind::Bin(BinOp::Add, b, idx) = &a.kind else { return None };
        let ExprKind::Bin(BinOp::Add, s, l) = &b.kind else { return None };
        if !matches!(&strip_casts(s).kind, ExprKind::Addr(_)) {
            return None;
        }
        let l = strip_casts(l);
        match &l.kind {
            ExprKind::Var(v) if &*v.borrow().name == ".lh" || v.borrow().name.starts_with(".cse") => {}
            // (-O 4, rows not hoisted: a named local times a constant)
            ExprKind::Bin(BinOp::Mul, ..) if std::env::var("NOCSROWL").is_err() && grow(l).is_some() => {}
            _ => return None,
        }
        Some((l, &**idx, &**k, &**s))
    }
    // (`&(*(&sym + .lh)).m`: the row's .lh)
    fn row_lh(x: &Expr) -> Option<&VarRef> {
        let ExprKind::Addr(m) = &x.kind else { return None };
        let ExprKind::Member(d, _, _, None) = &m.kind else { return None };
        let ExprKind::Deref(p) = &d.kind else { return None };
        let ExprKind::Bin(BinOp::Add, s, l) = &p.kind else { return None };
        if !matches!(&strip_casts(s).kind, ExprKind::Addr(_)) {
            return None;
        }
        lh_of(l)
    }
    // (-O 4, rows not hoisted: a global times a constant as the row)
    fn grow(e: &Expr) -> Option<(VKey, i64)> {
        if std::env::var("NOCSROWG").is_ok() || OPT_LEVEL.with(|l| l.get()) < 4 {
            return None;
        }
        let ExprKind::Bin(BinOp::Mul, g, k) = &strip_casts(e).kind else { return None };
        let ExprKind::Var(v) = &strip_casts(g).kind else { return None };
        let vb = v.borrow();
        // (or a named local or parameter's, not written in the tests)
        let loc = std::env::var("NOCSROWL").is_err() && !vb.global && !matches!(vb.storage, Storage::Extern | Storage::Static) && !vb.addr_taken && !vb.name.starts_with('.');
        if !vb.global && !loc || vb.ty.q & Q_VOLATILE != 0 || !vb.ty.is_integer() {
            return None;
        }
        Some((vkey(v), const_val(k)?))
    }
    fn key(x: &Expr) -> Option<(VKey, VKey, i64)> {
        if let Some((l, idx, _, _)) = row_flat(x) {
            if let ExprKind::Var(l) = &l.kind { return Some((vkey(l), idx_ok(idx)?, 0)); }
            let (g, m) = grow(l)?;
            return Some((g, idx_ok(idx)?, m));
        }
        let ExprKind::Bin(BinOp::Add, a, b) = &x.kind else { return None };
        if let Some(l) = lh_of(a) {
            if x.ty.size(&Default::default()) != 2 || !x.ty.is_integer() {
                return None;
            }
            return Some((vkey(l), idx_ok(b)?, 0));
        }
        if let Some((g, m)) = grow(a) {
            if x.ty.size(&Default::default()) != 2 || !x.ty.is_integer() {
                return None;
            }
            return Some((g, idx_ok(b)?, m));
        }
        if std::env::var("NOCSROWM").is_ok() || !x.ty.is_ptr() || x.ty.pointee().map_or(true, |t| t.size(&Default::default()) != 1) {
            return None;
        }
        let l = row_lh(a)?;
        Some((vkey(l), idx_ok(b)?, 0))
    }
    // (the sum kept, and what a use becomes)
    fn parts(x: &Expr, t: &Expr) -> (Expr, Expr) {
        if let Some((l, idx, k, s)) = row_flat(x) {
            // (the index plus the constant, then the row: `@RWt+_sym`)
            let (lt, lv) = match &l.kind {
                ExprKind::Var(l) => { let lt = l.borrow().ty.clone(); (lt.clone(), Expr { kind: ExprKind::Var(l.clone()), ty: lt, line: x.line }) }
                _ => (l.ty.clone(), l.clone()),
            };
            let ik = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(idx.clone()), Box::new(k.clone())), ty: lt.clone(), line: x.line };
            // (a product: made first)
            let sum = if matches!(&lv.kind, ExprKind::Var(_)) { Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(ik), Box::new(lv)), ty: lt, line: x.line } } else { Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(lv), Box::new(ik)), ty: lt, line: x.line } };
            let r = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(s.clone()), Box::new(t.clone())), ty: x.ty.clone(), line: x.line };
            return (sum, r);
        }
        let ExprKind::Bin(BinOp::Add, a, b) = &x.kind else { unreachable!() };
        if lh_of(a).is_some() || grow(a).is_some() {
            return (x.clone(), t.clone());
        }
        let l = row_lh(a).unwrap();
        let lk = vkey(l);
        let lt = l.borrow().ty.clone();
        let lv = Expr { kind: ExprKind::Var(l.clone()), ty: lt.clone(), line: x.line };
        let sum = Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(lv), b.clone()), ty: lt, line: x.line };
        let mut r = (**a).clone();
        walk_mut(&mut r, &mut |y| {
            if matches!(&y.kind, ExprKind::Var(w) if vkey(w) == lk) {
                let line = y.line;
                *y = t.clone();
                y.line = line;
                return true;
            }
            false
        });
        (sum, r)
    }
    fn writes(e: &Expr, k: (VKey, VKey, i64)) -> bool {
        let mut w = false;
        crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
                if matches!(&strip_casts(l).kind, ExprKind::Var(v) if vkey(v) == k.0 || vkey(v) == k.1) {
                    w = true;
                }
            }
            w |= matches!(x.kind, ExprKind::Call(..));
        });
        w
    }
    fn count(e: &Expr, k: (VKey, VKey, i64)) -> usize {
        let mut n = 0;
        crate::ast::walk_expr(e, &mut |y| n += (key(y) == Some(k)) as usize);
        n
    }
    fn jmp(s: &Stmt) -> bool {
        let Stmt::If(_, a, None, _) = s else { return false };
        let w: Vec<&Stmt> = match &**a { Stmt::Block(v, ..) => v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect(), s => vec![s] };
        w.len() == 1 && matches!(w[0], Stmt::Break(_) | Stmt::Continue(_) | Stmt::Return(None, _))
            // (or stores of constants to named locals before the jump)
            || std::env::var("NOCSRJMP").is_err() && w.len() >= 2 && matches!(w[w.len() - 1], Stmt::Break(_) | Stmt::Continue(_)) && w[..w.len() - 1].iter().all(|x| matches!(x, Stmt::Expr(e) if matches!(&e.kind, ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.') && !v.borrow().global) && const_val(r).is_some())))
    }
    fn test_mut(s: &mut Stmt) -> Option<&mut Expr> {
        match s { Stmt::If(c, ..) => Some(c), _ => None }
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        let mut i = 0;
        while i < v.len() {
            let (k, x) = match &v[i] {
                Stmt::If(c, ..) if jmp(&v[i]) => {
                    let mut f = None;
                    crate::ast::walk_expr(c, &mut |y| if f.is_none() { if let Some(k) = key(y) { f = Some((k, y.clone())); } });
                    match f { Some(f) if !writes(c, f.0) => f, _ => { i += 1; continue; } }
                }
                _ => { i += 1; continue; }
            };
            let Stmt::If(c0, ..) = &v[i] else { unreachable!() };
            let mut n = count(c0, k);
            let mut last = i;
            let mut b = i + 1;
            while b < v.len() {
                let Stmt::If(c, ..) = &v[b] else { break };
                let m = count(c, k);
                if m == 0 || writes(c, k) {
                    break;
                }
                n += m;
                last = b;
                if !jmp(&v[b]) {
                    break;
                }
                b += 1;
            }
            if n < 2 || last == i {
                i += 1;
                continue;
            }
            let lt = if let Some((l, ..)) = row_flat(&x) { match &l.kind { ExprKind::Var(l) => l.borrow().ty.clone(), _ => l.ty.clone() } } else { match &x.kind { ExprKind::Bin(_, a, _) => match lh_of(a).or_else(|| row_lh(a)) { Some(l) => l.borrow().ty.clone(), None => x.ty.clone() }, _ => x.ty.clone() } };
            let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".csr".into(), ty: lt.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7000 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: lt.clone(), line: x.line };
            let (sum, _) = parts(&x, &tvar);
            for b in i..=last {
                if let Some(e) = test_mut(&mut v[b]) {
                    walk_mut(e, &mut |y| {
                        if key(y) == Some(k) {
                            let line = y.line;
                            *y = parts(y, &tvar).1;
                            y.line = line;
                            return true;
                        }
                        false
                    });
                }
            }
            let e = test_mut(&mut v[i]).unwrap();
            let line = e.line;
            let ty = e.ty.clone();
            let old = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: ty.clone(), line });
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(sum)), ty: lt.clone(), line: x.line };
            *e = Expr { kind: ExprKind::Comma(Box::new(set), Box::new(old)), ty, line };
            out.push(tv);
            i = last + 1;
        }
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                run(v, out);
                v.iter_mut().for_each(|x| walk(x, out));
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b {
                    walk(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

/// A local's scaled index read in the tests of two ifs in a row, the first
/// one's arm calling a function: kept in a frame temporary (`.csf`) set
/// where first read.
pub fn cse_iftests(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOCSIFT").is_ok() {
        return out;
    }
    fn key_of(x: &Expr) -> Option<(VKey, i64)> {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return None };
        let ExprKind::Const(k) = c.kind else { return None };
        if k < 2 || x.ty.size(&Default::default()) != 2 {
            return None;
        }
        let ExprKind::Var(v) = &strip_casts(a).kind else { return None };
        let vb = v.borrow();
        if vb.addr_taken || vb.ty.q & Q_VOLATILE != 0 || vb.global || vb.storage == Storage::Static || !vb.ty.is_integer() || vb.name.starts_with('.') {
            return None;
        }
        Some((vkey(v), k))
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        let mut i = 0;
        while i + 1 < v.len() {
            let (Stmt::If(c0, a0, None, _), Stmt::If(c1, _, _, _)) = (&v[i], &v[i + 1]) else { i += 1; continue };
            let mut call = false;
            each_expr(a0, &mut |e| crate::ast::walk_expr(e, &mut |x| call |= matches!(x.kind, ExprKind::Call(..))));
            let mut k0: Option<((VKey, i64), Expr)> = None;
            crate::ast::walk_expr(c0, &mut |x| if k0.is_none() { if let Some(k) = key_of(x) { k0 = Some((k, x.clone())); } });
            let Some((k, x)) = k0 else { i += 1; continue };
            let mut n1 = 0;
            crate::ast::walk_expr(c1, &mut |y| n1 += (key_of(y) == Some(k)) as usize);
            let mut w = false;
            each_expr(&v[i], &mut |e| crate::ast::walk_expr(e, &mut |y| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &y.kind { w |= matches!(&strip_casts(l).kind, ExprKind::Var(q) if vkey(q) == k.0); }));
            // (the first test's read always made)
            if !call || n1 == 0 || w || sure_first(c0, &|y| key_of(y) == Some(k), None) != Some(true) {
                i += 1;
                continue;
            }
            let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".csf".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7500 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
            let mut first = true;
            for b in [i, i + 1] {
                let Stmt::If(c, ..) = &mut v[b] else { unreachable!() };
                walk_mut(c, &mut |y| {
                    if key_of(y) == Some(k) {
                        let line = y.line;
                        *y = if first { set.clone() } else { tvar.clone() };
                        y.line = line;
                        first = false;
                        return true;
                    }
                    false
                });
            }
            out.push(tv);
            i += 2;
        }
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                run(v, out);
                v.iter_mut().for_each(|x| walk(x, out));
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b {
                    walk(b, out);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

/// debug: the statement tree, one line a statement
pub fn st_dump(s: &Stmt, d: usize) {
    let p = "  ".repeat(d);
    match s {
        Stmt::Expr(e) => eprintln!("{}E {}", p, sx(e)),
        Stmt::Block(v, ..) => { eprintln!("{}{{", p); v.iter().for_each(|x| st_dump(x, d + 1)); eprintln!("{}}}", p); }
        Stmt::If(c, a, b, _) => { eprintln!("{}IF {}", p, sx(c)); st_dump(a, d + 1); if let Some(b) = b { eprintln!("{}ELSE", p); st_dump(b, d + 1); } }
        Stmt::While(c, b, ..) => { eprintln!("{}WHILE {}", p, sx(c)); st_dump(b, d + 1); }
        Stmt::DoWhile(b, c, ..) => { eprintln!("{}DO", p); st_dump(b, d + 1); eprintln!("{}DOWHILE {}", p, sx(c)); }
        Stmt::For(i, c, st, b, ..) => { eprintln!("{}FOR {} ; {} ; {}", p, i.as_ref().map_or(String::new(), sx), c.as_ref().map_or(String::new(), sx), st.as_ref().map_or(String::new(), sx)); st_dump(b, d + 1); }
        Stmt::Return(e, _) => eprintln!("{}RET {}", p, e.as_ref().map_or(String::new(), sx)),
        Stmt::Break(_) => eprintln!("{}BREAK", p),
        Stmt::Empty(_) => {}
        x => eprintln!("{}{:?}", p, std::mem::discriminant(x)),
    }
}

pub fn sx(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Var(v) => v.borrow().name.to_string(),
        ExprKind::Const(c) => format!("{}", c),
        ExprKind::Cast(x, _) => format!("({}){}", e.ty.size(&Default::default()), sx(x)),
        ExprKind::Bin(op, a, b) => format!("({:?} {} {})", op, sx(a), sx(b)),
        ExprKind::Un(op, a) => format!("({:?} {})", op, sx(a)),
        ExprKind::Assign(op, a, b) => format!("(= {:?} {} {})", op, sx(a), sx(b)),
        ExprKind::Deref(a) => format!("*{}", sx(a)),
        ExprKind::Addr(a) => format!("&{}", sx(a)),
        ExprKind::Member(a, n, _, _) => format!("{}.{}", sx(a), n),
        ExprKind::Call(f, args) => format!("{}({})", sx(f), args.iter().map(sx).collect::<Vec<_>>().join(", ")),
        ExprKind::Comma(a, b) => format!("({}, {})", sx(a), sx(b)),
        ExprKind::IncDec(a, b, x) => format!("(incdec {:?} {:?} {})", a, b, sx(x)),
        _ => format!("{:?}", std::mem::discriminant(&e.kind)),
    }
}

fn stmt_mentions(s: &Stmt, k: VKey) -> bool {
    let mut c = s.clone();
    let mut m = false;
    stmt_exprs_mut(&mut c, &mut |e| crate::ast::walk_expr(e, &mut |x| m |= matches!(&x.kind, ExprKind::Var(v) if vkey(v) == k)));
    m
}

fn has_label_stmt(s: &Stmt) -> bool {
    match s {
        Stmt::Label(..) | Stmt::Case(..) | Stmt::Default(..) => true,
        Stmt::Block(v, ..) => v.iter().any(has_label_stmt),
        Stmt::If(_, a, b, _) => has_label_stmt(a) || b.as_ref().map_or(false, |b| has_label_stmt(b)),
        Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) | Stmt::Switch(..) => true,
        _ => false,
    }
}

/// No calls, stores or volatile reads.
/// (a pure read set to a local, then only such settings of other locals
/// up to an if: all sunk to its else in order (NOSINKRUN))
/// (a statement sunk to an if's late else: after those there, joined
/// with them in one statement marked at its own line)
fn else_add(b: &mut Option<Box<Stmt>>, st: Stmt, line: u32) {
    match b.as_deref_mut() {
        Some(Stmt::Block(w, bl, _)) => {
            *bl = line;
            match (w.pop(), st) {
                (Some(Stmt::Expr(mut p)), Stmt::Expr(mut e)) => {
                    set_lines(&mut p, line);
                    set_lines(&mut e, line);
                    let ty = e.ty.clone();
                    w.push(Stmt::Expr(Expr { kind: ExprKind::Comma(Box::new(p), Box::new(e)), ty, line }));
                }
                (p, st) => {
                    w.extend(p);
                    w.push(st);
                }
            }
        }
        _ => *b = Some(Box::new(Stmt::Block(vec![st], line, LATE_ELSE))),
    }
}

/// (`x = (char)e; ..; if (c) { x = f; }`, x a byte local, e a word read
/// that statements between may change: e kept in a word temporary, x
/// set from it in the if's late else (NOSINKCAST))
fn sink_cast(v: &mut Vec<Stmt>) {
    if std::env::var("NOSINKCAST").is_ok() {
        return;
    }
    let mut i = 0;
    while i < v.len() {
        let hit = (|| {
            let Stmt::Expr(e) = &v[i] else { return None };
            let ExprKind::Assign(None, l, r) = &e.kind else { return None };
            let ExprKind::Var(x) = &strip_casts(l).kind else { return None };
            {
                let b = x.borrow();
                if b.global || b.storage == Storage::Static || b.addr_taken || b.ty.q & Q_VOLATILE != 0 || !b.ty.is_integer() || b.ty.size(&Model::default()) != 1 {
                    return None;
                }
            }
            let ExprKind::Cast(inner, _) = &r.kind else { return None };
            if inner.ty.size(&Model::default()) != 2 || !inner.ty.is_integer() || !pure_read(inner) || const_val(inner).is_some() {
                return None;
            }
            let k = vkey(x);
            let mut j = i + 1;
            while j < v.len() && !matches!(v[j], Stmt::If(..)) {
                if !matches!(v[j], Stmt::Expr(_) | Stmt::Empty(_)) || stmt_mentions(&v[j], k) {
                    return None;
                }
                j += 1;
            }
            if j == i + 1 {
                return None;
            }
            let Some(Stmt::If(c, a, b0, _)) = v.get(j) else { return None };
            if mentions(c, k) || matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) || !(b0.is_none() || matches!(b0.as_deref(), Some(Stmt::Block(_, _, st)) if *st == LATE_ELSE)) {
                return None;
            }
            let list: Vec<&Stmt> = match a.as_ref() {
                Stmt::Block(xs, ..) => xs.iter().collect(),
                y => vec![y],
            };
            for st in list {
                match st {
                    Stmt::Empty(_) => {}
                    Stmt::Expr(e) => {
                        if matches!(&e.kind, ExprKind::Assign(None, l2, r2) if matches!(&strip_casts(l2).kind, ExprKind::Var(y) if vkey(y) == k) && !mentions(r2, k)) {
                            return Some(j);
                        }
                        if mentions(e, k) {
                            return None;
                        }
                    }
                    _ => return None,
                }
            }
            None
        })();
        let Some(j) = hit else {
            i += 1;
            continue;
        };
        let Stmt::Expr(e) = &mut v[i] else { unreachable!() };
        let line = e.line;
        let ExprKind::Assign(None, l, r) = &mut e.kind else { unreachable!() };
        let ExprKind::Cast(inner, _) = &mut r.kind else { unreachable!() };
        let mut t = atemp(&inner.ty);
        if let ExprKind::Var(tv) = &t.kind {
            tv.borrow_mut().name = ".ct".into();
        }
        t.line = line;
        let lv = (**l).clone();
        let lty = lv.ty.clone();
        let rty = r.ty.clone();
        let inner_e = std::mem::replace(&mut **inner, t.clone());
        // (the statement now sets the temporary)
        let ety = inner_e.ty.clone();
        *e = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(inner_e)), ty: ety, line };
        let st = Stmt::Expr(Expr { kind: ExprKind::Assign(None, Box::new(lv), Box::new(Expr { kind: ExprKind::Cast(Box::new(t), false), ty: rty, line })), ty: lty, line });
        if let Stmt::If(_, _, b, _) = &mut v[j] {
            else_add(b, st, line);
        }
        i += 1;
    }
}

fn set_lines(e: &mut Expr, line: u32) {
    e.line = line;
    walk_mut(e, &mut |x| {
        x.line = line;
        false
    });
}

fn sink_run(v: &[Stmt], i: usize) -> bool {
    let mut j = i + 1;
    while j < v.len() {
        match &v[j] {
            Stmt::If(..) => return j > i + 1,
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign(None, l, r) if const_val(r).is_some() || pure_read(r) => match &strip_casts(l).kind {
                    ExprKind::Var(x) if { let b = x.borrow(); !b.global && b.storage != Storage::Static && !b.addr_taken && b.ty.q & Q_VOLATILE == 0 } => {}
                    _ => return false,
                },
                _ => return false,
            },
            _ => return false,
        }
        j += 1;
    }
    false
}

fn pure_read(e: &Expr) -> bool {
    let mut ok = true;
    crate::ast::walk_expr(e, &mut |x| {
        ok &= !matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) && x.ty.q & Q_VOLATILE == 0;
        if let ExprKind::Var(v) = &x.kind {
            ok &= v.borrow().ty.q & Q_VOLATILE == 0;
        }
    });
    ok
}

thread_local! {
    /// The tests of ifs given an else by sink_to_else, in the order made
    /// (their late labels numbered so).
    pub static SINK_ORDER: std::cell::RefCell<Vec<u32>> = Default::default();
    /// Labels a known test's branch was sent on to (same_test_k, early):
    /// not passed on again to a label falling after them.
    pub static ST_KEEP: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
    pub static R0145: std::cell::Cell<bool> = std::cell::Cell::new(std::env::var("NOR0145").is_err());
}

/// An else arm ending in a jump, jumped over to code that also ends in a
/// jump: that code first, falling in from the then arm, the else after it.
fn else_sink(mut body: Vec<Line>) -> Vec<Line> {
    let refs = |b: &[Line], n: &str| b.iter().filter(|l| matches!(l, Line::Br(_, _, t) if t == n) || matches!(l, Line::Ins(o, a) if o == ".DATA.H" && a == n)).count();
    let is_jump = |l: &Line| matches!(l, Line::Br(o, a, _) if (o == "BRA" || o == "BRA16") && a.is_empty());
    let mut i = 0;
    while i < body.len() {
        let Line::Br(o, a, lj) = &body[i] else { i += 1; continue };
        if !((o == "BRA" || o == "BRA16") && a.is_empty()) {
            i += 1;
            continue;
        }
        let lj = lj.clone();
        // (the else: right after, one label, to its jump)
        let Some(b0) = (i + 1..body.len()).find(|&k| !matches!(body[k], Line::Dbg(_))) else { break };
        let Line::Label(lb) = &body[b0] else { i += 1; continue };
        let lb = lb.clone();
        let Some(b1) = (b0 + 1..body.len()).find(|&k| matches!(body[k], Line::Label(_)) || is_jump(&body[k])) else { break };
        if !is_jump(&body[b1]) {
            i += 1;
            continue;
        }
        // (the code jumped to: right after, its label only the jump's, to
        // its own jump)
        let Some(c0) = (b1 + 1..body.len()).find(|&k| !matches!(body[k], Line::Dbg(_))) else { break };
        // (not a switch's case reached from its dispatch)
        let sw = body.iter().any(|l| matches!(l, Line::Br(o, _, t) if *t == lb && (o.starts_with("CB") || o.starts_with("CW"))) || matches!(l, Line::Ins(o, a) if o == ".DATA.H" && *a == lb));
        if sw || !matches!(&body[c0], Line::Label(n) if *n == lj) || refs(&body, &lj) != 1 || refs(&body, &lb) == 0 {
            i += 1;
            continue;
        }
        let Some(c1) = (c0 + 1..body.len()).find(|&k| matches!(body[k], Line::Label(_)) || is_jump(&body[k]) || matches!(&body[k], Line::Ins(o, _) if o.starts_with("RET"))) else { break };
        if !is_jump(&body[c1]) {
            i += 1;
            continue;
        }
        // (then; the code (its label gone); the else)
        let else_part: Vec<Line> = body[b1 + 1 - (b1 + 1 - b0)..=b1].to_vec();
        let mid: Vec<Line> = body[b1 + 1..c0].to_vec();
        let code: Vec<Line> = body[c0 + 1..=c1].to_vec();
        let pre: Vec<Line> = body[i + 1..b0].to_vec();
        let mut out: Vec<Line> = body[..i].to_vec();
        out.extend(pre);
        out.extend(mid);
        out.extend(code);
        out.extend(else_part);
        let at = out.len();
        out.extend(body[c1 + 1..].iter().cloned());
        body = out;
        i = at;
    }
    body
}

/// Optimized (-O 3): a test right after a label, every way in having just
/// made the same test and branched the same way on it (no store, call or
/// other label since): never taken, dropped (its line kept).
fn passed_test(body: Vec<Line>) -> Vec<Line> {
    let is_test_ins = |l: &Line| matches!(l, Line::Ins(o, a) if (matches!(o.as_str(), "MOV" | "MOVW" | "MOVN" | "MOVX") && a.starts_with("A, ")) || ((o == "CMP" || o == "CMPW") && (a == "A" || a.starts_with("A, "))));
    let mut drop = vec![false; body.len()];
    for t in 0..body.len() {
        let Line::Label(n0) = &body[t] else { continue };
        if !n0.starts_with("L_") || (t > 0 && matches!(body[t - 1], Line::Label(_))) {
            continue;
        }
        // (the run of labels and markers, then the test)
        let mut j = t;
        let mut labs = vec![];
        while j < body.len() {
            match &body[j] {
                Line::Label(n) => labs.push(n.clone()),
                Line::Dbg(_) => {}
                _ => break,
            }
            j += 1;
        }
        let mut seq: Vec<usize> = vec![];
        let mut k = j;
        while k < body.len() && seq.len() < 4 {
            match &body[k] {
                l if is_test_ins(l) => seq.push(k),
                Line::Dbg(_) => {}
                _ => break,
            }
            k += 1;
        }
        while k < body.len() && matches!(body[k], Line::Dbg(_)) {
            k += 1;
        }
        let Some(Line::Br(bop, bpre, bx)) = body.get(k) else { continue };
        if seq.is_empty() || !bpre.is_empty() || bop == "BRA" || bop.starts_with("BB") || !matches!(body[seq[0]], Line::Ins(_, ref a) if a.starts_with("A, ") && !a.starts_with("A, #")) {
            continue;
        }
        let want: Vec<&Line> = seq.iter().map(|&q| &body[q]).collect();
        // (every way in)
        let mut ins: Vec<usize> = (0..body.len()).filter(|&p| matches!(&body[p], Line::Br(_, _, x) if labs.contains(x))).collect();
        let prev = (0..t).rev().find(|&q| !matches!(body[q], Line::Dbg(_)));
        match prev.map(|q| &body[q]) {
            Some(Line::Br(o, a, _)) if (o == "BRA" || o == "BRA16") && a.is_empty() => {}
            Some(Line::Ins(o, _)) if o.starts_with("RET") || o == "JMP" => {}
            Some(_) => ins.push(prev.unwrap() + 1),
            None => continue,
        }
        if ins.is_empty() {
            continue;
        }
        let ok = ins.iter().all(|&p| {
            if p > t {
                return false;
            }
            // (back from the way in: loads, compares and branches only, to
            // the same test and branch)
            let mut q = p;
            while q > 0 {
                q -= 1;
                match &body[q] {
                    Line::Dbg(_) => {}
                    Line::Br(o, a, x) if o == bop && a.is_empty() && x == bx => {
                        let mut r = q;
                        let mut got: Vec<&Line> = vec![];
                        while r > 0 && got.len() < want.len() {
                            r -= 1;
                            match &body[r] {
                                Line::Dbg(_) => {}
                                l => got.push(l),
                            }
                        }
                        got.reverse();
                        if got == want {
                            return true;
                        }
                    }
                    Line::Br(o, a, _) if a.is_empty() && o != "BRA" && o != "BRA16" => {}
                    l if is_test_ins(l) => {}
                    _ => return false,
                }
            }
            false
        });
        if ok {
            for &q in &seq {
                drop[q] = true;
            }
            drop[k] = true;
        }
    }
    body.into_iter().zip(drop).filter(|(_, d)| !d).map(|(l, _)| l).collect()
}

/// A conditional branch to a label whose code makes the same test again
/// and branches the same way: straight to that branch's target.
/// Optimized (-O 3): a register's compare and branch, the same again later
/// in straight code with the register unchanged: the second never taken,
/// dropped.
fn red_test(body: Vec<Line>) -> Vec<Line> {
    let reg_of = |a: &str| -> Option<String> { a.strip_prefix("A, ").filter(|r| (r.starts_with("RW") || r.starts_with("VW")) && r.len() == 3).map(|r| r.to_string()) };
    let is_cond = |op: &str, pre: &str| pre.is_empty() && op != "BRA" && op != "BRA16" && !op.starts_with("BB") && !op.starts_with("CB") && !op.starts_with("CW") && !op.starts_with("DB");
    let mut drop = vec![false; body.len()];
    let used = used_labels(&body);
    for i in 0..body.len() {
        let Line::Br(op, pre, x) = &body[i] else { continue };
        if !is_cond(op, pre) {
            continue;
        }
        // (the test: MOVW A, RWn; MOVN A, #k (or MOV A, #k); CMPW A)
        let ins: Vec<usize> = (0..i).rev().filter(|&k| !matches!(body[k], Line::Dbg(_))).take(3).collect();
        // (or a register's zero test: MOVW A, RWn)
        let zt = std::env::var("NORTZ").is_err() && matches!(op.as_str(), "BEQ" | "BNE") && matches!(ins.first().map(|&k| &body[k]), Some(Line::Ins(o, a)) if o == "MOVW" && reg_of(a).is_some());
        let seq: Vec<(String, String)> = if zt {
            let Line::Ins(o0, a0) = &body[ins[0]] else { continue };
            vec![(o0.clone(), a0.clone())]
        } else {
            if ins.len() < 3 || ins.iter().any(|&k| !matches!(body[k], Line::Ins(..))) {
                continue;
            }
            let (Line::Ins(o0, a0), Line::Ins(o1, a1), Line::Ins(o2, a2)) = (&body[ins[2]], &body[ins[1]], &body[ins[0]]) else { continue };
            if !(o0 == "MOVW" && reg_of(a0).is_some() && matches!(o1.as_str(), "MOVN" | "MOV" | "MOVW") && a1.starts_with("A, #") && o2 == "CMPW" && a2 == "A") {
                continue;
            }
            vec![(o0.clone(), a0.clone()), (o1.clone(), a1.clone()), (o2.clone(), a2.clone())]
        };
        let r = reg_of(&seq[0].1).unwrap();
        let n = seq.len();
        // (straight code after: no label, no call, the register not written)
        let mut j = i + 1;
        let mut got: Vec<usize> = vec![];
        while j < body.len() {
            match &body[j] {
                Line::Label(n) if !used.contains(n) => {}
                Line::Label(_) | Line::Raw(_) => break,
                Line::Dbg(_) => {}
                Line::Br(o, p, t) => {
                    if got.len() == n && o == op && p == pre && t == x {
                        for &g in &got {
                            drop[g] = true;
                        }
                        drop[j] = true;
                        break;
                    }
                    if !is_cond(o, p) {
                        break;
                    }
                    got.clear();
                }
                Line::Ins(o, a) => {
                    if o.starts_with("CALL") || o.starts_with("RET") || o == "JMP" {
                        break;
                    }
                    let first = a.split(',').next().unwrap_or("").trim();
                    let writes = first == r || first.starts_with("RL") || first.starts_with('(') || a.contains(&format!("@{}", r)) && o != "MOV" && o != "MOVW";
                    if writes && !(o == "MOVW" && a.starts_with("A, ")) {
                        break;
                    }
                    if got.len() < n && seq[got.len()] == (o.clone(), a.clone()) {
                        got.push(j);
                    } else if seq[0] == (o.clone(), a.clone()) {
                        got = vec![j];
                    } else {
                        got.clear();
                    }
                }
            }
            j += 1;
        }
    }
    body.into_iter().zip(drop).filter(|(_, d)| !d).map(|(l, _)| l).collect()
}

fn same_test(body: Vec<Line>) -> Vec<Line> {
    same_test_k(body, false)
}

fn same_test_k(mut body: Vec<Line>, opp_only: bool) -> Vec<Line> {
    let pos: std::collections::HashMap<String, usize> = body.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.clone(), i)) } else { None }).collect();
    // (followed to the end: each branch again until none changes)
    let rounds = if std::env::var("NOSTFIX").is_err() { 8 } else { 1 };
    for _round in 0..rounds {
    let before = body.clone();
    for i in 0..body.len() {
        let Line::Br(op, pre, x) = &body[i] else { continue };
        if !pre.is_empty() || op == "BRA" || op.starts_with("BB") || op.starts_with("CB") || op.starts_with("CW") || op.starts_with("DB") {
            continue;
        }
        // (the test: the instructions back to a label, branch or line)
        let mut seq: Vec<&Line> = vec![];
        let mut k = i;
        while k > 0 {
            k -= 1;
            match &body[k] {
                Line::Ins(..) => seq.push(&body[k]),
                Line::Dbg(_) => {}
                _ => break,
            }
            if seq.len() == 3 {
                break;
            }
        }
        // (or a value loaded and tested for zero)
        let zt = std::env::var("NOSTZERO").is_err() && (op == "BNE" || op == "BEQ") && matches!(seq.first(), Some(Line::Ins(o, a)) if matches!(o.as_str(), "MOV" | "MOVW") && (a.starts_with("A, _") || a.starts_with("A, S:_") || std::env::var("NOSTZREG").is_err() && (a.starts_with("A, VW") || a.starts_with("A, RW"))));
        if zt {
            seq.truncate(1);
        } else if !matches!(seq.first(), Some(Line::Ins(o, _)) if o.starts_with("CMP")) {
            continue;
        }
        seq.reverse();
        let Some(&t) = pos.get(x) else { continue };
        // (a register's: only within the statement)
        if zt && matches!(seq.first(), Some(Line::Ins(_, a)) if a.starts_with("A, VW") || a.starts_with("A, RW")) {
            let cur = body[..i].iter().rev().find(|l| is_line(l));
            let mut jj = t;
            let mut same = true;
            while jj < body.len() && matches!(body[jj], Line::Label(_) | Line::Dbg(_)) {
                if is_line(&body[jj]) && Some(&body[jj]) != cur {
                    same = false;
                }
                jj += 1;
            }
            if !same {
                continue;
            }
        }
        let mut j = t;
        while j < body.len() && matches!(body[j], Line::Label(_) | Line::Dbg(_)) {
            j += 1;
        }
        let mut ok = true;
        for q in &seq {
            while j < body.len() && matches!(body[j], Line::Dbg(_)) {
                j += 1;
            }
            if body.get(j) != Some(*q) {
                ok = false;
                break;
            }
            j += 1;
        }
        while j < body.len() && matches!(body[j], Line::Dbg(_)) {
            j += 1;
        }
        if !ok {
            continue;
        }
        if let Some(Line::Br(op2, pre2, y)) = body.get(j) {
            if op2 == op && pre2.is_empty() && y != x && (!opp_only || zt) {
                let y = y.clone();
                if opp_only {
                    ST_KEEP.with(|m| m.borrow_mut().insert(y.clone()));
                }
                let op = op.clone();
                body[i] = Line::Br(op, String::new(), y);
            } else if opp_only && pre2.is_empty() && zt && op2.trim_end_matches("16") == if op == "BEQ" { "BNE" } else { "BEQ" } {
                // (the opposite test: never taken there; on to a label
                // straight after it, if one is there)
                let mut k = j + 1;
                while k < body.len() && matches!(body[k], Line::Dbg(_)) {
                    k += 1;
                }
                if let Some(Line::Label(z)) = body.get(k) {
                    if z != x {
                        let z = z.clone();
                        ST_KEEP.with(|m| m.borrow_mut().insert(z.clone()));
                        let op = op.clone();
                        body[i] = Line::Br(op, String::new(), z);
                    }
                }
            }
        }
    }
    if body == before {
        break;
    }
    }
    if std::env::var("NOSTDEAD").is_err() {
        body = drop_unreached(body);
    }
    body
}

/// Labels no longer jumped to after an unconditional jump: their code
/// to the next label dropped.
fn drop_unreached(mut body: Vec<Line>) -> Vec<Line> {
    loop {
        let used = used_labels(&body);
        let mut out: Vec<Line> = Vec::with_capacity(body.len());
        let mut i = 0;
        let mut changed = false;
        while i < body.len() {
            if let Line::Label(n) = &body[i] {
                let after_jump = matches!(out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Br(o, a, _)) if o == "BRA" && a.is_empty());
                if n.starts_with("L_") && !used.contains(n) && after_jump {
                    i += 1;
                    while i < body.len() && !matches!(body[i], Line::Label(_)) {
                        i += 1;
                    }
                    changed = true;
                    continue;
                }
            }
            out.push(body[i].clone());
            i += 1;
        }
        body = out;
        if !changed {
            return body;
        }
    }
}

/// Optimized: `switch (++g)` on a global: `++g; switch (g)`.
fn switch_pre(s: &mut Stmt) {
    let Stmt::Block(v, ..) = s else { return };
    let mut i = 0;
    while i < v.len() {
        if let Stmt::Switch(e, _, line) = &mut v[i] {
            if let ExprKind::IncDec(_, true, x) = &strip_casts(e).kind {
                if let ExprKind::Var(g) = &x.kind {
                    let ok = { let b = g.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & Q_VOLATILE == 0 };
                    if ok {
                        let mut step = strip_casts(e).clone();
                        step.line = e.line;
                        let gx = (**x).clone();
                        let ty = e.ty.clone();
                        let line = *line;
                        *e = if ty.size(&Default::default()) == gx.ty.size(&Default::default()) { gx } else { Expr { kind: ExprKind::Cast(Box::new(gx), true), ty, line: e.line } };
                        let _ = line;
                        v.insert(i, Stmt::Expr(step));
                        i += 1;
                    }
                }
            }
        }
        i += 1;
    }
}

/// Optimized: a value read in an if's test (a global scalar, or what a
/// local pointer points at) read again by the first statement of its then
/// arm: kept in a temporary set in the test.
/// An element of a constant far table read in the test of an if whose arm
/// only leaves (continue, break), read again by a later statement of the
/// block, nothing called or stored to memory between: kept in a frame
/// temporary (`.cx`) set in the test (NOEXITLD; key_read).
pub fn cse_exitload(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOEXITLD").is_ok() {
        return out;
    }
    fn cand(x: &Expr) -> bool {
        if x.ty.q & (Q_VOLATILE | Q_IO) != 0 || !x.ty.is_integer() || x.ty.size(&Default::default()) != 2 {
            return false;
        }
        let ExprKind::Deref(p) = &x.kind else { return false };
        let mut b = strip_casts(p);
        while let ExprKind::Bin(BinOp::Add, a, _) = &b.kind { b = strip_casts(a); }
        let ExprKind::Addr(v) = &b.kind else { return false };
        let ExprKind::Var(v) = &v.kind else { return false };
        let vb = v.borrow();
        vb.global && vb.ty.q & Q_VOLATILE == 0 && x.ty.q & Q_CONST != 0 && {
            // (indexed by plain locals only)
            let mut ok = true;
            crate::ast::walk_expr(p, &mut |y| match &y.kind {
                ExprKind::Var(w) if !std::rc::Rc::ptr_eq(w, v) => { let b = w.borrow(); ok &= !b.global && !b.addr_taken && b.ty.q & Q_VOLATILE == 0; }
                ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Deref(..) => ok = false,
                _ => {}
            });
            ok
        }
    }
    fn exits(s: &Stmt) -> bool {
        match s {
            Stmt::Continue(_) | Stmt::Break(_) => true,
            Stmt::Block(v, ..) => { let w: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect(); w.len() == 1 && exits(w[0]) }
            _ => false,
        }
    }
    // (a store to memory, a call, or a store to a local the read uses)
    fn kills(s: &Stmt, vars: &[VKey]) -> bool {
        let mut k = has_label_stmt(s);
        each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| match &x.kind {
            ExprKind::Call(..) => k = true,
            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => match &strip_casts(l).kind {
                ExprKind::Var(w) => { let b = w.borrow(); k |= b.global || b.addr_taken || vars.contains(&vkey(w)); }
                _ => k = true,
            },
            _ => {}
        }));
        k || !matches!(s, Stmt::Expr(_))
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        let mut i = 0;
        while i < v.len() {
            let Stmt::If(c, a, None, _) = &v[i] else { i += 1; continue };
            if !exits(a) { i += 1; continue; }
            let mut x0: Option<Expr> = None;
            crate::ast::walk_expr(c, &mut |x| if x0.is_none() && cand(x) { x0 = Some(x.clone()); });
            let Some(x) = x0 else { i += 1; continue };
            let key = sx(&x);
            if sure_first(c, &|y| sx(y) == key, None) != Some(true) { i += 1; continue; }
            let mut vars = vec![];
            crate::ast::walk_expr(&x, &mut |y| if let ExprKind::Var(w) = &y.kind { vars.push(vkey(w)); });
            let mut last = None;
            for j in i + 1..v.len() {
                let mut n = 0;
                if let Stmt::Expr(e) = &v[j] {
                    // (read before anything it stores)
                    if let ExprKind::Assign(None, l, r) = &e.kind {
                        crate::ast::walk_expr(r, &mut |y| n += (sx(y) == key) as usize);
                        let _ = l;
                    }
                }
                if n > 0 { last = Some(j); }
                if kills(&v[j], &vars) { break; }
            }
            let Some(last) = last else { i += 1; continue };
            let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".cx".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7700 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
            let mut first = true;
            if let Stmt::If(c, ..) = &mut v[i] {
                walk_mut(c, &mut |y| {
                    if first && sx(y) == key { let line = y.line; *y = set.clone(); y.line = line; first = false; return true; }
                    false
                });
            }
            for j in i + 1..=last {
                if let Stmt::Expr(e) = &mut v[j] {
                    if let ExprKind::Assign(None, _, r) = &mut e.kind {
                        walk_mut(r, &mut |y| {
                            if sx(y) == key { let line = y.line; *y = tvar.clone(); y.line = line; return true; }
                            false
                        });
                    }
                }
            }
            // (a local set from it, read by the next if's test: the test
            // reads the temporary (NOEXITCP))
            if std::env::var("NOEXITCP").is_err() && last + 1 < v.len() {
                let src = if let Stmt::Expr(e) = &v[last] { if let ExprKind::Assign(None, l, r) = &e.kind { match (&strip_casts(l).kind, &r.kind) { (ExprKind::Var(x), ExprKind::Var(t)) if std::rc::Rc::ptr_eq(t, &tv) && !x.borrow().global && !x.borrow().addr_taken && l.ty.size(&Default::default()) == 2 => Some(vkey(x)), _ => None } } else { None } } else { None };
                if let (Some(xk), Stmt::If(c, ..)) = (src, &mut v[last + 1]) {
                    let mut w = false;
                    crate::ast::walk_expr(c, &mut |y| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &y.kind { w |= matches!(&strip_casts(l).kind, ExprKind::Var(q) if vkey(q) == xk); });
                    if !w {
                        walk_mut(c, &mut |y| {
                            if matches!(&y.kind, ExprKind::Var(q) if vkey(q) == xk) { let line = y.line; *y = tvar.clone(); y.line = line; return true; }
                            false
                        });
                    }
                }
            }
            out.push(tv);
            i = last + 1;
        }
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                run(v, out);
                v.iter_mut().for_each(|x| walk(x, out));
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b { walk(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

/// Optimized: a global element read in an if's test, the if's arm never
/// falling through, read again by the next statement's test (an if): kept
/// in a temporary set in the first test (NOIFEXV; rds_station_get).
pub fn cse_ifexitval(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOIFEXV").is_ok() {
        return out;
    }
    fn cand(x: &Expr) -> bool {
        if x.ty.q & (Q_VOLATILE | Q_IO) != 0 || !x.ty.is_integer() || x.ty.size(&Default::default()) != 2 {
            return false;
        }
        let p: &Expr = match &x.kind { ExprKind::Deref(p) => p, ExprKind::Member(b, _, _, None) => match &b.kind { ExprKind::Deref(p) => p, _ => b }, _ => return false };
        let mut gl = false;
        let mut ok = true;
        crate::ast::walk_expr(p, &mut |y| match &y.kind {
            ExprKind::Var(w) => { let b = w.borrow(); if b.global { gl = true; ok &= b.ty.q & Q_VOLATILE == 0; } else { ok &= !b.addr_taken && b.ty.q & Q_VOLATILE == 0 && !b.name.starts_with('.'); } }
            ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Deref(..) => ok = false,
            _ => {}
        });
        ok && gl
    }
    fn nofall(s: &Stmt) -> bool {
        match s {
            Stmt::Continue(_) | Stmt::Break(_) | Stmt::Return(..) => true,
            Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, nofall),
            Stmt::If(_, a, Some(b), _) => nofall(a) && nofall(b),
            _ => false,
        }
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        let mut i = 0;
        while i + 1 < v.len() {
            if std::env::var("DBGIFEXV").is_ok() { if let Stmt::If(c, ..) = &v[i] { eprintln!("IFX0 {} next={}", sx(c), matches!(v[i + 1], Stmt::If(..))); } }
            let (Stmt::If(c, a, None, _), Stmt::If(c1, ..)) = (&v[i], &v[i + 1]) else { i += 1; continue };
            if !nofall(a) { i += 1; continue; }
            let mut x0: Option<Expr> = None;
            crate::ast::walk_expr(c, &mut |x| if x0.is_none() && cand(x) { x0 = Some(x.clone()); });
            if std::env::var("DBGIFEXV").is_ok() { eprintln!("IFEXV c={} x0={:?}", sx(c), x0.as_ref().map(sx)); }
            let Some(x) = x0 else { i += 1; continue };
            let key = sx(&x);
            if sure_first(c, &|y| sx(y) == key, None) != Some(true) { i += 1; continue; }
            let mut n1 = 0;
            crate::ast::walk_expr(c1, &mut |y| n1 += (sx(y) == key) as usize);
            if n1 == 0 || sure_first(c1, &|y| sx(y) == key, None) != Some(true) { i += 1; continue; }
            // (nothing in the first test stored or called)
            let mut bad = false;
            crate::ast::walk_expr(c, &mut |y| bad |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)));
            if bad { i += 1; continue; }
            let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".cv".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7800 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
            let mut first = true;
            if let Stmt::If(c, ..) = &mut v[i] {
                walk_mut(c, &mut |y| {
                    if first && sx(y) == key { let line = y.line; *y = set.clone(); y.line = line; first = false; return true; }
                    false
                });
            }
            if let Stmt::If(c1, ..) = &mut v[i + 1] {
                walk_mut(c1, &mut |y| {
                    if sx(y) == key { let line = y.line; *y = tvar.clone(); y.line = line; return true; }
                    false
                });
            }
            out.push(tv);
            i += 2;
        }
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                run(v, out);
                v.iter_mut().for_each(|x| walk(x, out));
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b { walk(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

thread_local! {
    /// cse_iftest run early for its compared elements alone (IFMK)
    static IFMK_ONLY: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

/// An element at a computed index compared with a constant, the then arm
/// storing it first: kept from the test, before any scaled index is made
/// of it (NOIFMKEARLY).
pub fn cse_iftest_mk(body: &mut Stmt) -> Vec<VarRef> {
    if std::env::var("NOIFMKEARLY").is_ok() || std::env::var("NOCSEIFMK").is_ok() {
        return vec![];
    }
    IFMK_ONLY.with(|c| c.set(true));
    let r = cse_iftest(body);
    IFMK_ONLY.with(|c| c.set(false));
    r
}

pub fn cse_iftest(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOCSEIF").is_ok() {
        return out;
    }
    fn cand(x: &Expr) -> bool {
        if x.ty.q & (Q_VOLATILE | Q_IO) != 0 || !x.ty.is_integer() || x.ty.size(&Default::default()) > 2 {
            return false;
        }
        match &x.kind {
            ExprKind::Var(v) => {
                let b = v.borrow();
                (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0 && !b.ty.is_array()
            }
            ExprKind::Deref(p) => matches!(&strip_casts(p).kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) && b.ty.is_ptr() && b.ty.size(&Default::default()) == 2 }),
            // (a global's bit field)
            ExprKind::Member(y, _, _, Some(_)) if std::env::var("NOCSEIFBF").is_err() => matches!(&{ let mut y = strip_casts(y); while std::env::var("NOCSEIFLATE").is_err() && matches!(y.kind, ExprKind::Member(_, _, _, None)) { if let ExprKind::Member(z, ..) = &y.kind { y = strip_casts(z); } } y }.kind, ExprKind::Var(v) if { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0 }),
            _ => false,
        }
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        if IFMK_ONLY.with(|c| c.get()) {
            match s {
                Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
                Stmt::If(c, a, b, _) => {
                    try_if(c, a, out);
                    go(a, out);
                    if let Some(b) = b {
                        go(b, out);
                    }
                }
                Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => go(b, out),
                _ => {}
            }
            return;
        }
        if let Stmt::Block(v, ..) = s {
            if std::env::var("NOPINCT").is_err() {
                pinc_then_test(v, out);
            }
            if std::env::var("NOCSEIF2").is_err() {
                if2(v, out);
            }
            if std::env::var("NOCSEBF2").is_err() {
                bf2(v, out);
            }
        }
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, l) => {
                if b.is_some() && std::env::var("NOLEADCSE").is_err() && LEAD_END.with(|m| m.borrow().contains(l)) {
                    lead_cse(s, out);
                }
                let Stmt::If(c, a, b, _) = s else { unreachable!() };
                if let (Some(b), true) = (b.as_mut(), std::env::var("NOBFELSEIF").is_err()) {
                    bf_elseif(c, b, out);
                }
                if let Some(b) = b {
                    try_else_step(c, b, out);
                } else if std::env::var("NOCSEIFT").is_err() {
                    // (the then arm: x = x + k, no else)
                    let first = match &**a {
                        Stmt::Block(v, ..) => v.iter().find(|x| !matches!(x, Stmt::Empty(_))),
                        s => Some(s),
                    };
                    if matches!(first, Some(Stmt::Expr(e)) if matches!(&e.kind, ExprKind::Assign(None, ..)) || std::env::var("NOCSEIFTINC").is_err() && matches!(&e.kind, ExprKind::IncDec(..))) {
                        let n = out.len();
                        try_else_step(c, a, out);
                        if out.len() > n {
                            go(a, out);
                            return;
                        }
                    }
                }
                try_if(c, a, out);
                go(a, out);
                if let Some(b) = b {
                    go(b, out);
                }
            }
            Stmt::For(_, _, st, b, ..) => {
                if let Some(st) = st {
                    try_for_step(st, b, out);
                }
                go(b, out)
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    // (`if (..b..) ... else if (t) { l = ..b..; }`, b a global's bit field,
    // t reading nothing written: b's value kept from the first test)
    fn bf_elseif(c: &mut Expr, b: &mut Stmt, out: &mut Vec<VarRef>) {
        fn bfield(x: &Expr) -> Option<String> {
            let ExprKind::Member(b, _, _, Some(_)) = &x.kind else { return None };
            let mut y = strip_casts(b);
            while let ExprKind::Member(z, ..) = &y.kind {
                y = strip_casts(z);
            }
            match &y.kind {
                ExprKind::Var(g) => {
                    let g = g.borrow();
                    ((g.global || matches!(g.storage, Storage::Extern | Storage::Static)) && g.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0).then(|| g.name.to_string())
                }
                _ => None,
            }
        }
        fn impure(e: &Expr) -> bool {
            let mut bad = false;
            crate::ast::walk_expr(e, &mut |y| if matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) { bad = true; });
            bad
        }
        if impure(c) || !matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::Eq | BinOp::Ne, ..)) {
            return;
        }
        let ExprKind::Bin(_, cl, cr) = &strip_casts(c).kind else { return };
        // (the field compared against another value: the right side)
        let x = match (bfield(strip_casts(cl)), bfield(strip_casts(cr))) {
            (_, Some(g)) => (strip_casts(cr).clone(), g),
            _ => return,
        };
        let (x, g) = x;
        let key = sx(&x);
        let b = match b {
            Stmt::Block(v, ..) if v.len() == 1 => &mut v[0],
            s => s,
        };
        let Stmt::If(c2, a2, _, _) = b else { return };
        if impure(c2) {
            return;
        }
        let first = match &mut **a2 {
            Stmt::Block(v, ..) => v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_))),
            s => Some(s),
        };
        let Some(Stmt::Expr(e2)) = first else { return };
        let ExprKind::Assign(None, d2, r2) = &mut e2.kind else { return };
        if impure(r2) || impure(d2) {
            return;
        }
        let mut in2 = false;
        crate::ast::walk_expr(r2, &mut |y| if sx(y) == key { in2 = true; });
        let mut base = strip_casts(d2);
        while let ExprKind::Member(z, ..) = &base.kind { base = strip_casts(z); }
        if !in2 || matches!(&base.kind, ExprKind::Var(v) if *v.borrow().name == *g) {
            return;
        }
        let ty = Ty { kind: TyKind::Base(crate::ast::Base::Int), q: 0, tdef: None };
        let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
            name: ".cse2".into(),
            ty: ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: 0,
            used: true,
            label: None,
            line: 0,
            file: 0,
            init: None,
            addr_taken: false,
            ord: 0,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        }));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line: x.line };
        let mut set = false;
        walk_mut(c, &mut |y| {
            if !set && sx(y) == key {
                let line = y.line;
                let xc = Expr { kind: ExprKind::Cast(Box::new(y.clone()), true), ty: ty.clone(), line };
                *y = Expr { kind: ExprKind::Cast(Box::new(Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(xc)), ty: ty.clone(), line }), true), ty: y.ty.clone(), line };
                set = true;
                return true;
            }
            false
        });
        walk_mut(r2, &mut |y| {
            if sx(y) == key {
                *y = Expr { kind: ExprKind::Cast(Box::new(tvar.clone()), true), ty: y.ty.clone(), line: y.line };
                return true;
            }
            false
        });
        out.push(tv);
    }
    // (`l = ..b..; m = ..b..;`, b a global's bit field read in both values
    // and l not b's variable: b's value kept from the first)
    fn bf2(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        fn bfield(x: &Expr) -> Option<String> {
            let ExprKind::Member(b, _, _, Some(_)) = &x.kind else { return None };
            let mut y = strip_casts(b);
            while let ExprKind::Member(z, ..) = &y.kind {
                y = strip_casts(z);
            }
            match &y.kind {
                ExprKind::Var(g) => {
                    let g = g.borrow();
                    ((g.global || matches!(g.storage, Storage::Extern | Storage::Static)) && g.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0).then(|| g.name.to_string())
                }
                _ => None,
            }
        }
        fn base_of(l: &Expr) -> Option<String> {
            let mut y = strip_casts(l);
            while let ExprKind::Member(z, ..) = &y.kind {
                y = strip_casts(z);
            }
            match &y.kind {
                ExprKind::Var(g) => Some(g.borrow().name.to_string()),
                _ => None,
            }
        }
        let vn = v.len();
        for k in 0..v.len().saturating_sub(1) {
            let (l1, l2) = v.split_at_mut(k + 1);
            let (Stmt::Expr(e1), Stmt::Expr(e2)) = (&mut l1[k], &mut l2[0]) else { continue };
            let (ExprKind::Assign(None, d1, r1), ExprKind::Assign(None, d2, r2)) = (&mut e1.kind, &mut e2.kind) else { continue };
            let mut cand: Option<(Expr, String)> = None;
            crate::ast::walk_expr(r1, &mut |x| {
                if cand.is_none() {
                    if let Some(g) = bfield(x) {
                        cand = Some((x.clone(), g));
                    }
                }
            });
            let Some((x, g)) = cand else { continue };
            if base_of(d1).as_deref() == Some(g.as_str()) {
                continue;
            }
            let key = sx(&x);
            // (the second a store to the field itself)
            if sx(strip_casts(d2)) != key || std::env::var("NOBF2END").is_err() && vn != k + 2 {
                continue;
            }
            let mut in2 = false;
            let mut bad = false;
            crate::ast::walk_expr(r2, &mut |y| {
                if sx(y) == key {
                    in2 = true;
                }
                if matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) {
                    bad = true;
                }
            });
            crate::ast::walk_expr(r1, &mut |y| {
                if matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) {
                    bad = true;
                }
            });
            if !in2 || bad {
                continue;
            }
            let ty = Ty { kind: TyKind::Base(crate::ast::Base::Int), q: 0, tdef: None };
            let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
                name: ".cse2".into(),
                ty: ty.clone(),
                storage: Storage::Auto,
                global: false,
                defined: true,
                has_init: false,
                offset: 0,
                param: false,
                id: 0,
                used: true,
                label: None,
                line: 0,
                file: 0,
                init: None,
                addr_taken: false,
                ord: 0,
                referenced: true,
                implicit: false,
                implicit_read: 0,
            }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line: x.line };
            let mut set = false;
            walk_mut(r1, &mut |y| {
                if !set && sx(y) == key {
                    let line = y.line;
                    let xc = Expr { kind: ExprKind::Cast(Box::new(y.clone()), true), ty: ty.clone(), line };
                    *y = Expr { kind: ExprKind::Cast(Box::new(Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(xc)), ty: ty.clone(), line }), true), ty: y.ty.clone(), line };
                    set = true;
                    return true;
                }
                false
            });
            walk_mut(r2, &mut |y| {
                if sx(y) == key {
                    *y = Expr { kind: ExprKind::Cast(Box::new(tvar.clone()), true), ty: y.ty.clone(), line: y.line };
                    return true;
                }
                false
            });
            out.push(tv);
        }
    }
    // (`if (..E..) X; if (..E..)`, E a global masked by a constant, read
    // where each test always reads, X not writing it: E kept from the first)
    fn if2(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        fn always<'a>(e: &'a Expr, acc: &mut Vec<&'a Expr>) {
            match &e.kind {
                ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, _) => always(a, acc),
                ExprKind::Un(UnOp::LNot, a) => always(a, acc),
                ExprKind::Cond(c, _, _) => always(c, acc),
                ExprKind::Bin(_, a, b) => {
                    acc.push(e);
                    always(a, acc);
                    always(b, acc);
                }
                ExprKind::Cast(a, _) | ExprKind::Un(_, a) => {
                    acc.push(e);
                    always(a, acc);
                }
                _ => {}
            }
        }
        fn gvar(x: &Expr) -> Option<String> {
            match &strip_casts(x).kind {
                ExprKind::Var(g) => {
                    let b = g.borrow();
                    ((b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0 && !b.ty.is_array() && b.ty.is_integer()).then(|| b.name.to_string())
                }
                _ => None,
            }
        }
        let is_e = |x: &Expr| matches!(&x.kind, ExprKind::Bin(BinOp::And, a, c) if gvar(a).is_some() && const_val(strip_casts(c)).is_some());
        // (what an arm writes: globals by name; None for a call or a store through memory)
        fn arm_writes(s: &Stmt) -> Option<Vec<String>> {
            let mut w = vec![];
            let mut bad = false;
            let mut f = |e: &Expr| crate::ast::walk_expr(e, &mut |x| match &x.kind {
                ExprKind::Call(..) | ExprKind::Builtin(..) => bad = true,
                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
                    let mut y = strip_casts(l);
                    while let ExprKind::Member(z, ..) = &y.kind {
                        y = strip_casts(z);
                    }
                    match &y.kind {
                        ExprKind::Var(g) => w.push(g.borrow().name.to_string()),
                        _ => bad = true,
                    }
                }
                _ => {}
            });
            fn each(s: &Stmt, f: &mut dyn FnMut(&Expr), bad: &mut bool) {
                match s {
                    Stmt::Block(v, ..) => v.iter().for_each(|x| each(x, f, bad)),
                    Stmt::Expr(e) => f(e),
                    Stmt::Empty(_) => {}
                    Stmt::If(c, a, b, _) => {
                        f(c);
                        each(a, f, bad);
                        if let Some(b) = b {
                            each(b, f, bad);
                        }
                    }
                    _ => *bad = true,
                }
            }
            let mut bad2 = false;
            each(s, &mut f, &mut bad2);
            (!bad && !bad2).then_some(w)
        }
        for k in 0..v.len().saturating_sub(1) {
            let (l1, l2) = v.split_at_mut(k + 1);
            let (Stmt::If(c1, a1, None, _), Stmt::If(c2, ..)) = (&mut l1[k], &mut l2[0]) else { continue };
            let mut acc1 = vec![];
            always(c1, &mut acc1);
            let mut acc2 = vec![];
            always(c2, &mut acc2);
            let Some(e) = acc1.iter().find(|x| is_e(x) && acc2.iter().any(|y| sx(y) == sx(x))).map(|x| (*x).clone()) else { continue };
            let g = gvar(match &e.kind { ExprKind::Bin(_, a, _) => a, _ => unreachable!() }).unwrap();
            match arm_writes(a1) {
                Some(w) if !w.contains(&g) => {}
                _ => continue,
            }
            let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
                name: ".cse2".into(),
                ty: e.ty.clone(),
                storage: Storage::Auto,
                global: false,
                defined: true,
                has_init: false,
                offset: 0,
                param: false,
                id: 0,
                used: true,
                label: None,
                line: 0,
                file: 0,
                init: None,
                addr_taken: false,
                ord: 0,
                referenced: true,
                implicit: false,
                implicit_read: 0,
            }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: e.ty.clone(), line: e.line };
            let key = sx(&e);
            let mut set = false;
            walk_mut(c1, &mut |y| {
                if !set && sx(y) == key {
                    let line = y.line;
                    *y = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(y.clone())), ty: y.ty.clone(), line };
                    set = true;
                    return true;
                }
                false
            });
            // (set wherever the first test ends: else not kept)
            if std::env::var("NOCSELAB2").is_err() {
                let mut bad = false;
                if set_flow(c1, vkey(&tv), false, &mut bad) != (true, true) {
                    walk_mut(c1, &mut |y| {
                        if let ExprKind::Assign(None, l, r) = &y.kind {
                            if matches!(&l.kind, ExprKind::Var(w) if Rc::ptr_eq(w, &tv)) {
                                *y = (**r).clone();
                                return true;
                            }
                        }
                        false
                    });
                    continue;
                }
            }
            // (in the second test: only where it always reads)
            fn first_part(e: &mut Expr) -> &mut Expr {
                match e.kind {
                    ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) => {
                        let ExprKind::Bin(_, a, _) = &mut e.kind else { unreachable!() };
                        first_part(a)
                    }
                    _ => e,
                }
            }
            walk_mut(first_part(c2), &mut |y| {
                if sx(y) == key {
                    let line = y.line;
                    *y = tvar.clone();
                    y.line = line;
                    return true;
                }
                false
            });
            out.push(tv);
        }
    }
    // (`g = *p++;` with g and p globals, then an if testing g: the value
    // kept, as an int, for the test)
    fn pinc_then_test(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        let is_g = |x: &Expr| matches!(&strip_casts(x).kind, ExprKind::Var(g) if { let b = g.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0 && !b.ty.is_array() });
        let mut k = 0;
        while k + 1 < v.len() {
            let hit = match (&v[k], &v[k + 1]) {
                (Stmt::Expr(e), Stmt::If(c, ..)) => match &e.kind {
                    ExprKind::Assign(None, l, r) if is_g(l) && l.ty.size(&Default::default()) == 1 && l.ty.is_integer() => {
                        let gk = sx(l);
                        matches!(&strip_casts(r).kind, ExprKind::Deref(p) if matches!(&p.kind, ExprKind::IncDec(_, false, q) if is_g(q)))
                            // (the byte read as stored: no narrowing nor change of sign)
                            && (std::env::var("NOCSELAB2").is_ok() || { let rt = &strip_casts(r).ty; rt.size(&Default::default()) == 1 && rt.is_signed() == l.ty.is_signed() })
                            && { let mut n = 0; crate::ast::walk_expr(c, &mut |y| if sx(y) == gk { n += 1 }); n == 1 }
                    }
                    _ => false,
                },
                _ => false,
            };
            if !hit {
                k += 1;
                continue;
            }
            let Stmt::Expr(e) = &v[k] else { unreachable!() };
            let ExprKind::Assign(None, l, r) = &e.kind else { unreachable!() };
            let (l, r, line, ety) = ((**l).clone(), (**r).clone(), e.line, e.ty.clone());
            let ty = Ty::int();
            let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
                name: ".ct".into(),
                ty: ty.clone(),
                storage: Storage::Auto,
                global: false,
                defined: true,
                has_init: false,
                offset: 0,
                param: false,
                id: 0,
                used: true,
                label: None,
                line: 0,
                file: 0,
                init: None,
                addr_taken: false,
                ord: 0,
                referenced: true,
                implicit: false,
                implicit_read: 0,
            }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line };
            // (*p read, p stepped after)
            let ExprKind::Deref(pp) = &strip_casts(&r).kind else { unreachable!() };
            let ExprKind::IncDec(inc, false, q) = &pp.kind else { unreachable!() };
            let rd = Expr { kind: ExprKind::Deref(q.clone()), ty: strip_casts(&r).ty.clone(), line };
            let rr = Expr { kind: ExprKind::Cast(Box::new(rd), true), ty: ty.clone(), line };
            let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(rr)), ty: ty.clone(), line };
            let step = Expr { kind: ExprKind::IncDec(*inc, true, q.clone()), ty: q.ty.clone(), line: 0 };
            let back = Expr { kind: ExprKind::Cast(Box::new(tvar.clone()), true), ty: l.ty.unqual(), line: 0 };
            let st = Expr { kind: ExprKind::Assign(None, Box::new(l.clone()), Box::new(back)), ty: ety, line: 0 };
            let gk = sx(&l);
            if let Stmt::If(c, ..) = &mut v[k + 1] {
                walk_mut(c, &mut |x| {
                    // (read as the int itself where promoted)
                    let promoted = matches!(&x.kind, ExprKind::Cast(y, _) if sx(y) == gk && x.ty.size(&Default::default()) == 2);
                    if promoted || sx(x) == gk {
                        let line = x.line;
                        *x = if promoted { Expr { line, ..tvar.clone() } } else { Expr { kind: ExprKind::Cast(Box::new(tvar.clone()), true), ty: x.ty.clone(), line } };
                        return true;
                    }
                    false
                });
            }
            v[k] = Stmt::Expr(st);
            v.insert(k, Stmt::Expr(step));
            v.insert(k, Stmt::Expr(set));
            out.push(tv);
            k += 4;
        }
    }
    // (a loop whose body is an if reading a local's member the step then
    // shifts or steps: its value kept from the test)
    fn try_for_step(st: &mut Expr, body: &mut Stmt, out: &mut Vec<VarRef>) {
        if std::env::var("NOCSEFSTEP").is_ok() {
            return;
        }
        let ifs = match body {
            Stmt::Block(v, ..) => {
                let w: Vec<&mut Stmt> = v.iter_mut().filter(|x| !matches!(x, Stmt::Empty(_))).collect();
                if w.len() != 1 {
                    return;
                }
                w.into_iter().next().unwrap()
            }
            s => s,
        };
        let Stmt::If(c, a, None, _) = ifs else { return };
        // (the step's compound assignment to a member of a local)
        let mut target: Option<String> = None;
        let mut root: Option<VKey> = None;
        walk_mut(st, &mut |x| {
            if target.is_none() {
                if let ExprKind::Assign(Some(_), l, r) = &x.kind {
                    let ls = strip_casts(l);
                    if matches!(ls.kind, ExprKind::Member(_, _, _, None)) && const_val(strip_casts(r)).is_some() && ls.ty.q & (Q_VOLATILE | Q_IO) == 0 && ls.ty.is_integer() {
                        let mut b = ls;
                        while let ExprKind::Member(y, ..) = &b.kind {
                            b = strip_casts(y);
                        }
                        if let ExprKind::Var(v) = &b.kind {
                            let vb = v.borrow();
                            if !vb.global && !matches!(vb.storage, Storage::Extern | Storage::Static) && !vb.addr_taken {
                                target = Some(sx(ls));
                                root = Some(vkey(v));
                            }
                        }
                    }
                }
            }
            false
        });
        let (Some(key), Some(rk)) = (target, root) else { return };
        // (the arm not writing it)
        let mut wr = false;
        each_expr(a, &mut |e| crate::ast::walk_expr(e, &mut |x| {
            if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) | ExprKind::Addr(l) = &x.kind {
                let mut b = strip_casts(l);
                while let ExprKind::Member(y, ..) = &b.kind {
                    b = strip_casts(y);
                }
                wr |= matches!(&b.kind, ExprKind::Var(v) if vkey(v) == rk) || !matches!(b.kind, ExprKind::Var(_));
            }
        }));
        if wr {
            return;
        }
        let mut f: Option<Expr> = None;
        crate::ast::walk_expr(c, &mut |x| {
            if f.is_none() && sx(x) == key && !matches!(x.kind, ExprKind::Cast(..)) {
                f = Some(x.clone());
            }
        });
        let Some(f) = f else { return };
        // (read on every pass through the test)
        if sure_first(c, &|x| sx(x) == key && !matches!(x.kind, ExprKind::Cast(..)), None) != Some(true) {
            return;
        }
        let ty = f.ty.unqual();
        let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
            name: ".ct".into(),
            ty: ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: 0,
            used: true,
            label: None,
            line: 0,
            file: 0,
            init: None,
            addr_taken: false,
            ord: 0,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        }));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line: f.line };
        let mut done = false;
        walk_mut(c, &mut |x| {
            if !done && sx(x) == key && !matches!(x.kind, ExprKind::Cast(..)) {
                let line = x.line;
                *x = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line };
                done = true;
                return true;
            }
            false
        });
        if !done {
            return;
        }
        walk_mut(st, &mut |x| {
            if let ExprKind::Assign(Some(op), l, r) = &x.kind {
                if sx(strip_casts(l)) == key {
                    let line = x.line;
                    let lt = l.ty.clone();
                    let rhs = Expr { kind: ExprKind::Bin(*op, Box::new(Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line }), r.clone()), ty: lt.clone(), line };
                    *x = Expr { kind: ExprKind::Assign(None, l.clone(), Box::new(rhs)), ty: x.ty.clone(), line };
                    return true;
                }
            }
            false
        });
        out.push(tv);
    }
    // (a global's field compared with a constant, the else arm stepping it
    // first: its value kept from the test)
    fn try_else_step(c: &mut Expr, b: &mut Stmt, out: &mut Vec<VarRef>) {
        if std::env::var("NOCSEIFF").is_ok() {
            return;
        }
        let ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne, l, r) = &strip_casts(c).kind else { return };
        if const_val(strip_casts(r)).is_none() {
            return;
        }
        let f = strip_casts(l).clone();
        if !is_bitfield(&f) || f.ty.q & (Q_VOLATILE | Q_IO) != 0 {
            return;
        }
        let mut gl = false;
        crate::ast::walk_expr(&f, &mut |x| gl |= matches!(&x.kind, ExprKind::Var(v) if { let vb = v.borrow(); (vb.global || matches!(vb.storage, Storage::Extern | Storage::Static)) && vb.ty.q & (Q_VOLATILE | Q_IO) == 0 }));
        if !gl {
            return;
        }
        let key = sx(&f);
        let first = match b {
            Stmt::Block(v, ..) => v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_))),
            s => Some(s),
        };
        // (an else-if testing it again: that test reads the value kept)
        let rel = matches!(&strip_casts(c).kind, ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, ..) | ExprKind::Assign(..));
        if let (Some(Stmt::If(c2, ..)), true) = (&first, std::env::var("NOCSEIFF2").is_err()) {
            // (an == chain on the field: not)
            // (after ==: only an ordering of the field next)
            let ord2 = matches!(&strip_casts(c2).kind, ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a2, b2) if sx(strip_casts(a2)) == key && const_val(strip_casts(b2)).is_some());
            if !rel && (std::env::var("CSEIFF2EQ").is_err() || !ord2) {
                return;
            }
            let mut bad = false;
            let mut hit = false;
            crate::ast::walk_expr(c2, &mut |x| {
                bad |= matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..));
                hit |= sx(x) == key;
            });
            if bad || !hit {
                return;
            }
        }
        if let Some(Stmt::If(c2, _, e2, _)) = first {
            if std::env::var("NOCSEIFF2").is_ok() {
                return;
            }
            let ty = f.ty.unqual();
            let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
                name: ".ct".into(),
                ty: ty.clone(),
                storage: Storage::Auto,
                global: false,
                defined: true,
                has_init: false,
                offset: 0,
                param: false,
                id: 0,
                used: true,
                label: None,
                line: 0,
                file: 0,
                init: None,
                addr_taken: false,
                ord: 0,
                referenced: true,
                implicit: false,
                implicit_read: 0,
            }));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line: f.line };
            let mut done = false;
            walk_mut(c, &mut |x| {
                if !done && sx(strip_casts(x)) == key && !matches!(x.kind, ExprKind::Cast(..)) {
                    let line = x.line;
                    *x = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line };
                    done = true;
                    return true;
                }
                false
            });
            if !done {
                return;
            }
            walk_mut(c2, &mut |x| {
                if sx(x) == key {
                    let line = x.line;
                    let t = x.ty.clone();
                    *x = tvar.clone();
                    x.line = line;
                    x.ty = t;
                    return true;
                }
                false
            });
            // (the chain's later else-ifs ordering the field: the value kept too)
            let mut nxt = e2.as_deref_mut();
            while let (Some(st), true) = (nxt, std::env::var("NOCSEIFFN").is_err()) {
                let first = match st {
                    Stmt::Block(v, ..) => v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_))),
                    s => Some(s),
                };
                let Some(Stmt::If(c3, _, e3, _)) = first else { break };
                if !matches!(&strip_casts(c3).kind, ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a3, b3) if sx(strip_casts(a3)) == key && const_val(strip_casts(b3)).is_some()) {
                    break;
                }
                walk_mut(c3, &mut |x| {
                    if sx(x) == key {
                        let line = x.line;
                        let t = x.ty.clone();
                        *x = tvar.clone();
                        x.line = line;
                        x.ty = t;
                        return true;
                    }
                    false
                });
                nxt = e3.as_deref_mut();
            }
            out.push(tv);
            return;
        }
        let Some(Stmt::Expr(e1)) = first else { return };
        let step: i64 = match &e1.kind {
            ExprKind::IncDec(inc, _, x) if sx(strip_casts(x)) == key => if *inc { 1 } else { -1 },
            ExprKind::Assign(None, x, r) if sx(strip_casts(x)) == key => match &strip_casts(r).kind {
                ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub), y, k) if sx(strip_casts(y)) == key => match const_val(strip_casts(k)) {
                    Some(k) => if *op == BinOp::Add { k } else { -k },
                    None => return,
                },
                _ => return,
            },
            _ => return,
        };
        let ty = f.ty.unqual();
        let t = Var {
            name: ".ct".into(),
            ty: ty.clone(),
            storage: Storage::Auto,
            global: false,
            defined: true,
            has_init: false,
            offset: 0,
            param: false,
            id: 0,
            used: true,
            label: None,
            line: 0,
            file: 0,
            init: None,
            addr_taken: false,
            ord: 0,
            referenced: true,
            implicit: false,
            implicit_read: 0,
        };
        let tv: VarRef = Rc::new(std::cell::RefCell::new(t));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line: f.line };
        let mut done = false;
        walk_mut(c, &mut |x| {
            if !done && sx(strip_casts(x)) == key && !matches!(x.kind, ExprKind::Cast(..)) {
                let line = x.line;
                *x = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line };
                done = true;
                return true;
            }
            false
        });
        if !done {
            return;
        }
        let line = e1.line;
        let it = Ty::int();
        let tv_int = Expr { kind: ExprKind::Cast(Box::new(Expr { kind: ExprKind::Var(tv.clone()), ty: ty.clone(), line }), true), ty: it.clone(), line };
        let k = Expr { kind: ExprKind::Const(step.abs()), ty: it.clone(), line };
        let sum = Expr { kind: ExprKind::Bin(if step > 0 { BinOp::Add } else { BinOp::Sub }, Box::new(tv_int), Box::new(k)), ty: it.clone(), line };
        let rhs = Expr { kind: ExprKind::Cast(Box::new(sum), true), ty: f.ty.clone(), line };
        *e1 = Expr { kind: ExprKind::Assign(None, Box::new(f.clone()), Box::new(rhs)), ty: f.ty.clone(), line };
        out.push(tv);
    }
    fn try_if(c: &mut Expr, a: &mut Stmt, out: &mut Vec<VarRef>) {
        // (a plain test: no calls, no stores)
        let mut bad = false;
        crate::ast::walk_expr(c, &mut |x| bad |= matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)));
        if bad {
            return;
        }
        let mut cands: Vec<Expr> = vec![];
        crate::ast::walk_expr(c, &mut |x| {
            if cand(x) && !cands.iter().any(|y| sx(y) == sx(x)) {
                cands.push(x.clone());
            }
        });
        // (an element at a computed index compared with a local the arm
        // then sets to it)
        let mut elem: Option<Expr> = None;
        let mut elem_k = false;
        if std::env::var("NOCSEIFM").is_err() {
            if let ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, l, r) = &strip_casts(c).kind {
                for (lv, x) in [(l, r), (r, l)] {
                    let lv = strip_casts(lv);
                    let x = strip_casts(x);
                    let is_local = matches!(&lv.kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && !matches!(b.storage, Storage::Extern | Storage::Static) });
                    let mut ix = false;
                    crate::ast::walk_expr(x, &mut |y| ix |= matches!(&y.kind, ExprKind::Bin(BinOp::Add, p, q) if matches!(strip_casts(p).kind, ExprKind::Addr(_)) && const_val(strip_casts(q)).is_none()));
                    // (or with a constant, the arm then storing it anywhere
                    // (NOCSEIFMK))
                    let konst = std::env::var("NOCSEIFMK").is_err() && const_val(lv).is_some();
                    if (is_local || konst) && ix && x.ty.is_integer() && x.ty.q & (Q_VOLATILE | Q_IO) == 0 && matches!(x.kind, ExprKind::Member(..) | ExprKind::Deref(_)) {
                        let first = match &*a {
                            Stmt::Block(v, ..) => v.iter().find(|y| !matches!(y, Stmt::Empty(_))),
                            s => Some(s),
                        };
                        if matches!(first, Some(Stmt::Expr(e)) if matches!(&e.kind, ExprKind::Assign(None, ll, rr) if (konst || sx(strip_casts(ll)) == sx(lv)) && sx(strip_casts(rr)) == sx(x))) {
                            elem = Some(x.clone());
                            elem_k = konst && !is_local;
                        }
                    }
                }
            }
        }
        if let Some(x) = elem {
            cands = vec![x];
        }
        if IFMK_ONLY.with(|c| c.get()) && !elem_k {
            return;
        }
        // (or, a bit field of a global, the first statement reading it
        // after statements that neither mention its variable nor call)
        let late_at: Option<usize> = if std::env::var("NOCSEIFLATE").is_err() && cands.len() == 1 && matches!(&cands[0].kind, ExprKind::Member(_, _, _, Some(_))) {
            let ExprKind::Member(y, ..) = &cands[0].kind else { unreachable!() };
            let mut y = strip_casts(y);
            while let ExprKind::Member(z, _, _, None) = &y.kind { y = strip_casts(z); }
            let root = match &y.kind { ExprKind::Var(v) => Some(vkey(v)), _ => None };
            let key = sx(&cands[0]);
            match (&*a, root) {
                (Stmt::Block(v, ..), Some(rk)) => {
                    let mut at = None;
                    for (i, x) in v.iter().enumerate() {
                        let mut hit = false;
                        let mut ment = false;
                        let mut call = false;
                        each_expr(x, &mut |e| crate::ast::walk_expr(e, &mut |z| {
                            hit |= sx(z) == key;
                            ment |= matches!(&z.kind, ExprKind::Var(q) if vkey(q) == rk);
                            call |= matches!(z.kind, ExprKind::Call(..));
                            // (a store to another global scalar: as a call)
                            if std::env::var("NOCSEIFLST").is_err() {
                                if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &z.kind {
                                    call |= matches!(&strip_casts(l).kind, ExprKind::Var(q) if { let b = q.borrow(); b.global || matches!(b.storage, Storage::Extern | Storage::Static) });
                                }
                            }
                        }));
                        if hit && matches!(x, Stmt::Expr(_)) && i > 0 {
                            at = Some(i);
                            break;
                        }
                        if ment || call || has_label_stmt(x) {
                            break;
                        }
                    }
                    at
                }
                _ => None,
            }
        } else {
            None
        };
        let e1 = match (a, late_at) {
            (Stmt::Block(v, ..), Some(i)) => match &mut v[i] {
                Stmt::Expr(e) => e,
                _ => return,
            },
            (Stmt::Block(v, ..), None) => match v.iter_mut().find(|x| !matches!(x, Stmt::Empty(_))) {
                Some(Stmt::Expr(e)) => e,
                _ => return,
            },
            (Stmt::Expr(e), _) => e,
            _ => return,
        };
        // (a late statement storing the field from itself: read on the
        // right only)
        let e1: &mut Expr = if late_at.is_some() && cands.len() == 1 {
            let key = sx(&cands[0]);
            match &mut e1.kind {
                ExprKind::Assign(None, l, r) if sx(strip_casts(l)) == key => &mut **r,
                _ => e1,
            }
        } else {
            e1
        };
        for k in cands {
            let key = sx(&k);
            // (read there, never written there)
            let mut reads = 0;
            let mut writes = false;
            crate::ast::walk_expr(e1, &mut |x| {
                match &x.kind {
                    ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) if sx(strip_casts(l)) == key => writes = true,
                    _ => {}
                }
                if sx(x) == key {
                    reads += 1;
                }
            });
            if writes || reads == 0 {
                continue;
            }
            // (a global: only where the arm computes with it)
            if matches!(k.kind, ExprKind::Var(_)) {
                if std::env::var("NOCSEIFG").is_ok() || k.ty.size(&Default::default()) != 2 {
                    continue;
                }
                // (compared as it is)
                let mut cmp = false;
                crate::ast::walk_expr(c, &mut |x| {
                    if let ExprKind::Bin(BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne, a, b) = &x.kind {
                        cmp |= sx(strip_casts(a)) == key && const_val(strip_casts(b)).is_some() || sx(strip_casts(b)) == key && const_val(strip_casts(a)).is_some();
                    }
                });
                if !cmp {
                    continue;
                }
                let mut arith = false;
                crate::ast::walk_expr(e1, &mut |x| {
                    if let ExprKind::Bin(op, a, b) = &x.kind {
                        if !matches!(op, BinOp::LAnd | BinOp::LOr) && (sx(strip_casts(a)) == key || sx(strip_casts(b)) == key) {
                            arith = true;
                        }
                    }
                });
                if !arith {
                    continue;
                }
            }
            // (read wherever the test holds)
            let ksz = k.ty.size(&Default::default());
            if sure_first(c, &|x| sx(strip_casts(x)) == key && x.ty.size(&Default::default()) == ksz, Some(true)) != Some(true) {
                continue;
            }
            let t = Var {
                name: ".ct".into(),
                ty: k.ty.unqual(),
                storage: Storage::Auto,
                global: false,
                defined: true,
                has_init: false,
                offset: 0,
                param: false,
                id: 0,
                used: true,
                label: None,
                line: 0,
                file: 0,
                init: None,
                addr_taken: false,
                ord: 0,
                referenced: true,
                implicit: false,
                implicit_read: 0,
            };
            let tv: VarRef = Rc::new(std::cell::RefCell::new(t));
            let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: k.ty.unqual(), line: k.line };
            let mut done = false;
            walk_mut(c, &mut |x| {
                if !done && sx(strip_casts(x)) == key && x.ty.size(&Default::default()) == k.ty.size(&Default::default()) {
                    let line = x.line;
                    *x = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line };
                    done = true;
                    return true;
                }
                false
            });
            walk_mut(e1, &mut |x| {
                if sx(x) == key {
                    let line = x.line;
                    let ty = x.ty.clone();
                    *x = tvar.clone();
                    x.line = line;
                    x.ty = ty;
                    return true;
                }
                false
            });
            out.push(tv);
            break;
        }
    }
    go(body, &mut out);
    out
}

/// A chain sharing a lead test: a value the first arm's second test
/// computes, computed again by later arms' tests: kept from the first.
fn lead_cse(s: &mut Stmt, out: &mut Vec<VarRef>) {
    let Stmt::If(c, _, b, _) = s else { return };
    // (the test right after the lead)
    let mut x: &Expr = c;
    loop {
        match &strip_casts(x).kind {
            ExprKind::Bin(BinOp::LAnd, l, r) => {
                if matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd, ..)) {
                    x = l;
                } else {
                    x = r;
                    break;
                }
            }
            _ => return,
        }
    }
    let mut x: &Expr = x;
    while let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) = &strip_casts(x).kind {
        x = l;
    }
    // (its operation: one arithmetic on a variable and a constant)
    let mut cand: Option<Expr> = None;
    crate::ast::walk_expr(x, &mut |y| {
        if cand.is_none() {
            if let ExprKind::Bin(op, p, q) = &y.kind {
                if matches!(op, BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr | BinOp::Add | BinOp::Sub) && matches!(strip_casts(p).kind, ExprKind::Var(_)) && const_val(strip_casts(q)).is_some() && y.ty.is_integer() && y.ty.size(&Default::default()) == 2 {
                    cand = Some(y.clone());
                }
            }
        }
    });
    let Some(k) = cand else { return };
    let key = sx(&k);
    // (read again by a later arm's test)
    let mut again = false;
    {
        let mut cur = b.as_deref();
        while let Some(Stmt::If(c2, _, b2, _)) = cur {
            crate::ast::walk_expr(c2, &mut |y| again |= sx(y) == key);
            cur = b2.as_deref();
        }
    }
    if !again {
        return;
    }
    let tv: VarRef = Rc::new(std::cell::RefCell::new(Var {
        name: ".lt".into(),
        ty: k.ty.unqual(),
        storage: Storage::Auto,
        global: false,
        defined: true,
        has_init: false,
        offset: 0,
        param: false,
        id: 0,
        used: true,
        label: None,
        line: 0,
        file: 0,
        init: None,
        addr_taken: false,
        ord: 0,
        referenced: true,
        implicit: false,
        implicit_read: 0,
    }));
    let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: k.ty.unqual(), line: k.line };
    let mut done = false;
    walk_mut(c, &mut |y| {
        if !done && sx(y) == key {
            let line = y.line;
            *y = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(y.clone())), ty: y.ty.clone(), line };
            done = true;
            return true;
        }
        false
    });
    let mut cur = b.as_deref_mut();
    while let Some(Stmt::If(c2, _, b2, _)) = cur {
        walk_mut(c2, &mut |y| {
            if sx(y) == key {
                let line = y.line;
                *y = Expr { line, ..tvar.clone() };
                return true;
            }
            false
        });
        cur = b2.as_deref_mut();
    }
    out.push(tv);
}

/// An if leaving by a jump only (no else): its test as a plain statement.
fn jump_if(s: &Stmt) -> bool {
    // (an if whose else arm returns, its then arm only stores to globals:
    // its test as one of the run)
    if let Stmt::If(_, a, Some(b), _) = s {
        if std::env::var("NOCSBIFE").is_ok() {
            return false;
        }
        let ret = match &**b {
            Stmt::Block(v, ..) => { let w: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect(); w.len() == 1 && matches!(w[0], Stmt::Return(None, _)) || w.len() == 1 && matches!(w[0], Stmt::Return(Some(e), _) if matches!(strip_casts(e).kind, ExprKind::Const(_))) }
            Stmt::Return(None, _) => true,
            _ => false,
        };
        let gonly = |x: &Stmt| matches!(x, Stmt::Empty(_)) || matches!(x, Stmt::Expr(e) if matches!(&e.kind, ExprKind::Assign(None, l, r) if matches!(&strip_casts(l).kind, ExprKind::Var(g) if g.borrow().global) && matches!(strip_casts(r).kind, ExprKind::Var(_) | ExprKind::Const(_))));
        let then_ok = match &**a { Stmt::Block(v, ..) => !v.is_empty() && v.iter().all(gonly), x => gonly(x) };
        return ret && then_ok;
    }
    let Stmt::If(_, a, None, _) = s else { return false };
    if std::env::var("NOCSBIF").is_ok() {
        return false;
    }
    let one = match &**a {
        Stmt::Block(v, ..) => {
            let w: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect();
            if w.len() == 1 { Some(w[0]) } else { None }
        }
        s => Some(s),
    };
    if std::env::var("NOJIFCONT").is_err() && matches!(one, Some(Stmt::Continue(_))) || std::env::var("JIFBRK").is_ok() && matches!(one, Some(Stmt::Break(_))) {
        return true;
    }
    matches!(one, Some(Stmt::Return(None, _) | Stmt::Return(Some(_), _))) && !matches!(one, Some(Stmt::Return(Some(e), _)) if !matches!(strip_casts(e).kind, ExprKind::Const(_) | ExprKind::Var(_)))
}

fn sx_ref(s: &Stmt) -> Option<&Expr> {
    match s {
        Stmt::Expr(e) => Some(e),
        Stmt::If(c, ..) if jump_if(s) => Some(c),
        _ => None,
    }
}

fn sx_mut(s: &mut Stmt) -> Option<&mut Expr> {
    if jump_if(s) {
        if let Stmt::If(c, ..) = s {
            return Some(c);
        }
    }
    match s {
        Stmt::Expr(e) => Some(e),
        _ => None,
    }
}

/// The then arm of an if/else given the arms of the same test right after
/// it (its labels still taken, before the end's).
pub const DUP_ARMS: u32 = u32::MAX - 13;

/// Optimized (-O 3): `if (c) A else B; if (c) C else D;` with c a test of
/// locals that neither A nor B writes: C and D moved into the first arms.
fn dup_arms(s: &mut Stmt) {
    let Stmt::Block(v, ..) = s else { return };
    let mut i = 0;
    while i < v.len() {
        let Some(j) = (i + 1..v.len()).find(|&j| !matches!(v[j], Stmt::Empty(_))) else { break };
        let ok = match (&v[i], &v[j]) {
            (Stmt::If(c1, a, Some(b), _), Stmt::If(c2, c, Some(d), _)) => {
                let mut vars = vec![];
                let mut bad = sx(c1) != sx(c2) || !expr_simple_test(c1);
                walk_expr(c1, &mut |x| {
                    if let ExprKind::Var(x) = &x.kind {
                        let xb = x.borrow();
                        bad |= xb.global || xb.addr_taken || xb.ty.q & Q_VOLATILE != 0 || matches!(xb.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern);
                        vars.push(vkey(x));
                    }
                });
                fn plain(s: &Stmt, deep: bool) -> bool {
                    match s {
                        Stmt::Expr(_) | Stmt::Empty(_) => true,
                        Stmt::Block(v, ..) => v.iter().all(|x| plain(x, deep)),
                        Stmt::If(_, a, b, _) if deep => plain(a, deep) && b.as_ref().map_or(true, |b| plain(b, deep)),
                        _ => false,
                    }
                }
                let writes = |s: &Stmt| {
                    let mut w = false;
                    crate::ast::walk_stmt(s, &mut |e| {
                        if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &e.kind {
                            let mut b = strip_casts(l);
                            while let ExprKind::Member(y, _, _, _) = &b.kind {
                                b = strip_casts(y);
                            }
                            if let ExprKind::Var(x) = &b.kind {
                                w |= vars.contains(&vkey(x));
                            }
                        }
                    });
                    w
                };
                !bad && plain(a, true) && plain(b, false) && plain(c, false) && plain(d, false) && !writes(a) && !writes(b)
            }
            _ => false,
        };
        if ok {
            let second = std::mem::replace(&mut v[j], Stmt::Empty(0));
            let Stmt::If(_, c, Some(d), _) = second else { unreachable!() };
            let Stmt::If(_, a, Some(b), _) = &mut v[i] else { unreachable!() };
            let a0 = std::mem::replace(a.as_mut(), Stmt::Empty(0));
            **a = Stmt::Block(vec![a0, *c], u32::MAX, DUP_ARMS);
            let b0 = std::mem::replace(b.as_mut(), Stmt::Empty(0));
            **b = Stmt::Block(vec![b0, *d], u32::MAX, u32::MAX);
        }
        i += 1;
    }
}

fn expr_simple_test(e: &Expr) -> bool {
    let mut ok = true;
    walk_expr(e, &mut |x| ok &= !matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Builtin(..)));
    ok
}

/// Optimized: `switch (k) { default: break; }` on a constant: only the
/// break's line; a block left with nothing else: its locals not listed.
fn switch_default_only(s: &mut Stmt) {
    let Stmt::Block(v, ..) = s else { return };
    let mut hit = false;
    for st in v.iter_mut() {
        let Stmt::Switch(e, b, _) = st else { continue };
        if const_val(e).is_none() {
            continue;
        }
        let Stmt::Block(w, ..) = b.as_ref() else { continue };
        fn flat<'a>(v: &'a [Stmt], out: &mut Vec<&'a Stmt>) {
            for x in v {
                match x {
                    Stmt::Block(w, ..) => flat(w, out),
                    Stmt::Empty(_) => {}
                    x => out.push(x),
                }
            }
        }
        let mut f = vec![];
        flat(w, &mut f);
        let w = f;
        if let [Stmt::Default(_), Stmt::Break(l)] = w.as_slice() {
            let l = *l;
            // (the switch's two labels still taken)
            *st = Stmt::Block(vec![Stmt::Label("\u{0}take2".into(), l), Stmt::Expr(Expr { kind: ExprKind::Const(0), ty: Ty::int(), line: l })], u32::MAX, u32::MAX);
            hit = true;
        }
    }
    if hit && v.iter().all(|x| matches!(x, Stmt::Empty(_) | Stmt::Decl(..)) || matches!(x, Stmt::Block(w, ..) if matches!(w.first(), Some(Stmt::Label(n, _)) if &**n == "\u{0}take2"))) {
        v.retain(|x| !matches!(x, Stmt::Decl(d, _) if !d.borrow().has_init && d.borrow().init.is_none()));
    }
}

/// -K SIZE, with the named -O 1 rule widened to it (WIDEK=tag,tag)
pub fn ks(tag: &str) -> bool {
    KSIZE_ON.with(|c| c.get()) && std::env::var("WIDEK").map_or(false, |v| v.split(',').any(|t| t == tag))
}

/// (optimized: two global words compared, the else arm testing them again
/// in an else-if: both values kept from the first test, read from the
/// registers in the arms until a call or a store)
pub fn cse_gpair(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOGPAIR").is_ok() {
        return out;
    }
    fn gword(x: &Expr) -> bool {
        if x.ty.q & (Q_VOLATILE | Q_IO) != 0 || !x.ty.is_integer() || x.ty.size(&Default::default()) != 2 {
            return false;
        }
        let mut y = x;
        while let ExprKind::Member(z, _, _, None) = &y.kind {
            y = strip_casts(z);
        }
        matches!(&y.kind, ExprKind::Var(v) if { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO | Q_FAR) == 0 && !b.ty.is_array() })
    }
    fn mk(ty: &Ty) -> VarRef {
        Rc::new(std::cell::RefCell::new(Var {
            name: ".cv".into(), ty: ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: 0, used: true, label: None, line: 0, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0,
        }))
    }
    // (reads of the keyed values replaced; false once a call or store
    // makes them stale)
    fn subst_e(e: &mut Expr, keys: &[(String, Expr)], live: &mut [bool]) -> bool {
        let mut bad = false;
        crate::ast::walk_expr(e, &mut |x| bad |= matches!(x.kind, ExprKind::Call(..)) || matches!(&x.kind, ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) if !matches!(strip_casts(l).kind, ExprKind::Var(ref v) if !v.borrow().global && !matches!(v.borrow().storage, Storage::Extern | Storage::Static))));
        // (stores: the value stored read first)
        let mut stores: Vec<String> = vec![];
        crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind { stores.push(sx(strip_casts(l))); });
        let calls = { let mut c = false; crate::ast::walk_expr(e, &mut |x| c |= matches!(x.kind, ExprKind::Call(..))); c };
        if !calls {
            fn rep(x: &mut Expr, keys: &[(String, Expr)], live: &[bool], lhs: bool) {
                if !lhs {
                    let k = sx(x);
                    if let Some(i) = keys.iter().position(|(s, _)| *s == k) {
                        if live[i] {
                            let line = x.line;
                            let ty = x.ty.clone();
                            *x = keys[i].1.clone();
                            x.line = line;
                            x.ty = ty;
                            return;
                        }
                    }
                }
                match &mut x.kind {
                    ExprKind::Assign(_, l, r) => { rep_lv(l, keys, live); rep(r, keys, live, false); }
                    ExprKind::Bin(_, a, b) => { rep(a, keys, live, false); rep(b, keys, live, false); }
                    ExprKind::Un(_, a) | ExprKind::Cast(a, _) => rep(a, keys, live, false),
                    _ => {}
                }
            }
            fn rep_lv(_l: &mut Expr, _keys: &[(String, Expr)], _live: &[bool]) {}
            rep(e, keys, live, false);
        }
        if calls || bad && stores.iter().any(|s| !keys.iter().any(|(k, _)| k == s)) {
            return false;
        }
        for (i, (k, _)) in keys.iter().enumerate() {
            if stores.iter().any(|s| s == k) {
                live[i] = false;
            }
        }
        true
    }
    fn subst_s(s: &mut Stmt, keys: &[(String, Expr)], live: &mut Vec<bool>) -> bool {
        match s {
            Stmt::Empty(_) => true,
            Stmt::Expr(e) => subst_e(e, keys, live),
            Stmt::Block(v, ..) => {
                for x in v.iter_mut() {
                    if !subst_s(x, keys, live) {
                        return false;
                    }
                }
                true
            }
            Stmt::If(c, a, b, _) => {
                if !subst_e(c, keys, live) {
                    return false;
                }
                let mut l1 = live.clone();
                let ok1 = subst_s(a, keys, &mut l1);
                let mut l2 = live.clone();
                let ok2 = b.as_mut().map_or(true, |b| subst_s(b, keys, &mut l2));
                for i in 0..live.len() {
                    live[i] = l1[i] && l2[i];
                }
                ok1 && ok2
            }
            _ => false,
        }
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::If(c, a, b, _) => {
                let mut done = false;
                if let (ExprKind::Bin(op @ (BinOp::Eq | BinOp::Ne), x, y), Some(bb)) = (&strip_casts(c).kind, b.as_mut()) {
                    let (x, y, op) = (strip_casts(x).clone(), strip_casts(y).clone(), *op);
                    let first = match &**bb {
                        Stmt::Block(v, ..) => v.iter().find(|z| !matches!(z, Stmt::Empty(_))),
                        z => Some(z),
                    };
                    let (kx, ky) = (sx(&x), sx(&y));
                    let again = matches!(first, Some(Stmt::If(c2, ..)) if { let (mut hx, mut hy) = (false, false); crate::ast::walk_expr(c2, &mut |z| { let k = sx(z); hx |= k == kx; hy |= k == ky; }); hx && hy });
                    if gword(&x) && gword(&y) && kx != ky && again {
                        let (t1, t2) = (mk(&x.ty.unqual()), mk(&y.ty.unqual()));
                        let e1 = Expr { kind: ExprKind::Var(t1.clone()), ty: x.ty.unqual(), line: c.line };
                        let e2 = Expr { kind: ExprKind::Var(t2.clone()), ty: y.ty.unqual(), line: c.line };
                        let a1 = Expr { kind: ExprKind::Assign(None, Box::new(e1.clone()), Box::new(x.clone())), ty: x.ty.unqual(), line: c.line };
                        let a2 = Expr { kind: ExprKind::Assign(None, Box::new(e2.clone()), Box::new(y.clone())), ty: y.ty.unqual(), line: c.line };
                        let cmp = Expr { kind: ExprKind::Bin(op, Box::new(e1.clone()), Box::new(e2.clone())), ty: c.ty.clone(), line: c.line };
                        let inner = Expr { kind: ExprKind::Comma(Box::new(a2), Box::new(cmp)), ty: c.ty.clone(), line: c.line };
                        *c = Expr { kind: ExprKind::Comma(Box::new(a1), Box::new(inner)), ty: c.ty.clone(), line: c.line };
                        let keys = vec![(kx, e1), (ky, e2)];
                        let mut l = vec![true, true];
                        subst_s(a, &keys, &mut l);
                        let mut l = vec![true, true];
                        subst_s(bb, &keys, &mut l);
                        out.push(t1);
                        out.push(t2);
                        done = true;
                    }
                }
                let Stmt::If(_, a, b, _) = s else { unreachable!() };
                if !done {
                    go(a, out);
                    if let Some(b) = b {
                        go(b, out);
                    }
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// (`x = g; x op= k;`, x and g plain globals, k a constant: one store of
/// `g op k`)
fn store_op_merge(s: &mut Stmt) {
    fn plain_g(e: &Expr) -> bool {
        matches!(&strip_casts(e).kind, ExprKind::Var(v) if { let b = v.borrow(); (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && b.ty.q & (Q_VOLATILE | Q_IO) == 0 && b.ty.is_integer() })
    }
    match s {
        Stmt::Block(v, ..) => {
            let mut i = 0;
            while i + 1 < v.len() {
                let hit = match (&v[i], &v[i + 1]) {
                    (Stmt::Expr(e1), Stmt::Expr(e2)) => match (&e1.kind, &e2.kind) {
                        (ExprKind::Assign(None, x1, y), ExprKind::Assign(Some(op), x2, k)) => plain_g(x1) && sx(x1) == sx(x2) && plain_g(y) && strip_casts(y).ty.size(&Default::default()) == x1.ty.size(&Default::default()) && const_val(strip_casts(k)).is_some() && matches!(op, BinOp::And | BinOp::Or | BinOp::Xor) && x1.ty.size(&Default::default()) == 4,
                        _ => false,
                    },
                    _ => false,
                };
                if hit {
                    let Stmt::Expr(e2) = v.remove(i + 1) else { unreachable!() };
                    let l2 = e2.line;
                    let ExprKind::Assign(Some(op), _, k) = e2.kind else { unreachable!() };
                    // (both lines marked, the second at the code)
                    let l1 = if let Stmt::Expr(e1) = &v[i] { e1.line } else { 0 };
                    if l1 != 0 && l2 != 0 && l1 != l2 {
                        if let Stmt::Expr(e1) = &mut v[i] { e1.line = l2; }
                        v.insert(i, Stmt::Empty(l1 | 0x4000_0000));
                        i += 1;
                    }
                    if let Stmt::Expr(e1) = &mut v[i] {
                        if let ExprKind::Assign(None, x1, y) = &mut e1.kind {
                            let ty = x1.ty.clone();
                            let line = y.line;
                            let yy = std::mem::replace(&mut **y, konst(0, &ty));
                            **y = Expr { kind: ExprKind::Bin(op, Box::new(yy), k), ty, line };
                        }
                    }
                    continue;
                }
                i += 1;
            }
            v.iter_mut().for_each(store_op_merge);
        }
        Stmt::If(_, a, b, _) => { store_op_merge(a); if let Some(b) = b { store_op_merge(b); } }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => store_op_merge(b),
        _ => {}
    }
}

/// A loop's only hoisted value set from a common value's own first setting
/// (`.lh = (.cse = x)`): the common value read in its place (NOLHCSE).
thread_local! {
    /// common values standing for a loop's hoisted value (lh_cse_merge)
    pub static LH_MERGED: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
/// A loop's hoisted value, or a common value standing for one.
pub fn is_lh(v: &VarRef) -> bool {
    &*v.borrow().name == ".lh" || LH_MERGED.with(|m| m.borrow().contains(&vkey(v)))
}
pub fn lh_cse_merge(body: &mut Stmt) {
    LH_MERGED.with(|m| m.borrow_mut().clear());
    if std::env::var("NOLHCSE").is_ok() || OPT_LEVEL.with(|l| l.get()) >= 3 {
        return;
    }
    fn go(s: &mut Stmt) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(go),
            Stmt::If(_, a, b, _) => {
                go(a);
                if let Some(b) = b { go(b); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => go(b),
            Stmt::For(init, c, st, b, ..) => {
                go(b);
                let Some(init) = init else { return };
                // (the .lh read in the loop: one only)
                let mut lhs: Vec<VKey> = vec![];
                let mut see = |e: &Expr| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Var(v) = &x.kind { if &*v.borrow().name == ".lh" && !lhs.contains(&vkey(v)) { lhs.push(vkey(v)); } });
                for e in [&*c, &*st].into_iter().flatten() { see(e); }
                each_expr(b, &mut see);
                if lhs.len() != 1 { return; }
                let lk = lhs[0];
                let mut cse: Option<Expr> = None;
                walk_mut(init, &mut |x| {
                    if cse.is_some() { return true; }
                    if let ExprKind::Assign(None, l, r) = &x.kind {
                        if matches!(&l.kind, ExprKind::Var(v) if vkey(v) == lk) {
                            if let ExprKind::Assign(None, l2, _) = &r.kind {
                                if matches!(&l2.kind, ExprKind::Var(v) if v.borrow().name.starts_with(".cse")) {
                                    cse = Some((**l2).clone());
                                    let r = (**r).clone();
                                    *x = r;
                                    return true;
                                }
                            }
                        }
                    }
                    false
                });
                let Some(cv) = cse else { return };
                if let ExprKind::Var(x) = &cv.kind { LH_MERGED.with(|m| m.borrow_mut().insert(vkey(x))); }
                let mut sub = |e: &mut Expr| walk_mut(e, &mut |y| {
                    if matches!(&y.kind, ExprKind::Var(v) if vkey(v) == lk) { let l = y.line; *y = cv.clone(); y.line = l; return true; }
                    false
                });
                for e in [&mut *c, &mut *st].into_iter().flatten() { sub(e); }
                stmt_exprs_mut(b, &mut sub);
            }
            _ => {}
        }
    }
    go(body);
}

/// -O 1: a ?: whose value a statement stores: kept in a temporary (a
/// register when one is free), as is what it is combined with when
/// computed first, and a stored element's index local (NOCVT).
fn cond_value_temps(s: &mut Stmt) {
    fn tmp(ty: &Ty, line: u32) -> Expr {
        let mut t = atemp(ty);
        if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".ct".into(); }
        t.line = line;
        t
    }
    fn set(t: &Expr, v: Expr, line: u32) -> Expr {
        Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(v)), ty: t.ty.clone(), line }
    }
    fn comma(a: Expr, b: Expr) -> Expr {
        let (ty, line) = (b.ty.clone(), b.line);
        Expr { kind: ExprKind::Comma(Box::new(a), Box::new(b)), ty, line }
    }
    let is_cond = |e: &Expr| matches!(strip_casts(e).kind, ExprKind::Cond(..)) && e.ty.is_integer() && e.ty.size(&Default::default()) <= 2;
    stmts(s, &mut |st| {
        let Stmt::Expr(e) = st else { return };
        let line = e.line;
        let ExprKind::Assign(op, lhs, rhs) = &mut e.kind else { return };
        // (`x = L op (c ? a : b)`, L computed)
        if op.is_none() && std::env::var("NOCVTL").is_err() {
            if let ExprKind::Bin(bop, l, c) = &mut strip_casts_mut(rhs).kind {
                let computed = !matches!(strip_casts(l).kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Member(_, _, _, None) | ExprKind::Cond(..));
                if !matches!(bop, BinOp::LAnd | BinOp::LOr) && is_cond(c) && computed && l.ty.is_integer() && l.ty.size(&Default::default()) <= 2 {
                    let t1 = tmp(&l.ty, line);
                    let t2 = tmp(&c.ty, line);
                    let lv = std::mem::replace(&mut **l, t1.clone());
                    let cv = std::mem::replace(&mut **c, t2.clone());
                    let whole = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: Ty::int(), line });
                    *e = comma(set(&t1, lv, line), comma(set(&t2, cv, line), whole));
                    return;
                }
            }
        }
        // (`*(p + i) = c ? a : b`, i a local: i first)
        if op.is_none() && is_cond(rhs) && std::env::var("NOCVTI").is_err() {
            if let ExprKind::Deref(p) = &mut strip_casts_mut(lhs).kind {
                if let ExprKind::Bin(BinOp::Add, _, i) = &mut strip_casts_mut(p).kind {
                    let iv = strip_casts(i);
                    if matches!(&iv.kind, ExprKind::Var(v) if { let b = v.borrow(); !b.global && !b.name.starts_with('.') && !b.addr_taken && b.ty.is_integer() }) {
                        let t0 = tmp(&i.ty, line);
                        let old = std::mem::replace(&mut **i, t0.clone());
                        let t2 = tmp(&rhs.ty, line);
                        let cv = std::mem::replace(&mut **rhs, t2.clone());
                        let whole = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: Ty::int(), line });
                        *e = comma(set(&t0, old, line), comma(set(&t2, cv, line), whole));
                        return;
                    }
                }
            }
        }
        // (`x op= c ? a : b`)
        if op.is_some() && is_cond(rhs) && std::env::var("NOCVTO").is_err() {
            let t2 = tmp(&rhs.ty, line);
            let cv = std::mem::replace(&mut **rhs, t2.clone());
            let whole = std::mem::replace(e, Expr { kind: ExprKind::Const(0), ty: Ty::int(), line });
            *e = comma(set(&t2, cv, line), whole);
        }
    });
}

/// Optimized: `v = (X op k) | (X op2 m ? a : b)`, X an array element read
/// (a non-volatile byte or word through a pure index): the read is kept
/// in a temporary for the test, both in one block before the branch
/// (NOXLOAD; lcd_send_seg_a).
pub fn cse_xload(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOXLOAD").is_ok() {
        return out;
    }
    fn cand(x: &Expr) -> bool {
        if x.ty.q & (Q_VOLATILE | Q_IO) != 0 || !x.ty.is_integer() || x.ty.size(&Default::default()) > 2 {
            return false;
        }
        let ExprKind::Deref(p) = &x.kind else { return false };
        let mut ok = true;
        let mut has_g = false;
        crate::ast::walk_expr(p, &mut |y| match &y.kind {
            ExprKind::Var(w) => { let b = w.borrow(); if b.global { has_g |= b.ty.is_array(); ok &= b.ty.q & Q_VOLATILE == 0; } else { ok &= !b.addr_taken && b.ty.q & Q_VOLATILE == 0; } }
            ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Deref(..) => ok = false,
            _ => {}
        });
        ok && (has_g || std::env::var("NOXLPTR").is_err())
    }
    fn bad(e: &Expr) -> bool {
        let mut b = false;
        crate::ast::walk_expr(e, &mut |y| b |= matches!(y.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..) | ExprKind::Cond(..) | ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)));
        b
    }
    // (the test's operands split into temporaries: `.ct = L, .ct = C ? a : b, ...`)
    fn one(e: &mut Expr, out: &mut Vec<VarRef>) {
        let ExprKind::Comma(p, q) = &mut e.kind else { return };
        let ExprKind::Comma(p2, _) = &mut q.kind else { return };
        let ExprKind::Assign(None, l1, a) = &mut p.kind else { return };
        let ExprKind::Assign(None, l2, b) = &mut p2.kind else { return };
        if !matches!(&l1.kind, ExprKind::Var(v) if &*v.borrow().name == ".ct") || !matches!(&l2.kind, ExprKind::Var(v) if &*v.borrow().name == ".ct") { return; }
        fn sc(e: &mut Expr) -> &mut Expr { if matches!(e.kind, ExprKind::Cast(..)) { let ExprKind::Cast(x, _) = &mut e.kind else { unreachable!() }; sc(x) } else { e } }
        let b = sc(b);
        let ExprKind::Cond(c, ..) = &mut b.kind else { return };
        if bad(a) || bad(c) { return; }
        let mut x0: Option<Expr> = None;
        crate::ast::walk_expr(a, &mut |y| if x0.is_none() && cand(y) { x0 = Some(y.clone()); });
        let Some(x) = x0 else { return };
        let key = sx(&x);
        let (mut na, mut nc) = (0, 0);
        crate::ast::walk_expr(a, &mut |y| na += (sx(y) == key) as usize);
        crate::ast::walk_expr(c, &mut |y| nc += (sx(y) == key) as usize);
        if na != 1 || nc != 1 { return; }
        let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".xl".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7600 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
        let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
        let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
        walk_mut(a, &mut |y| { if sx(y) == key { let l = y.line; *y = set.clone(); y.line = l; return true; } false });
        walk_mut(c, &mut |y| { if sx(y) == key { let l = y.line; *y = tvar.clone(); y.line = l; return true; } false });
        out.push(tv);
    }
    fn go(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => v.iter_mut().for_each(|x| go(x, out)),
            Stmt::Expr(e) => one(e, out),
            Stmt::If(_, a, b, _) => { go(a, out); if let Some(b) = b { go(b, out); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => go(b, out),
            _ => {}
        }
    }
    go(body, &mut out);
    out
}

/// Optimized: a bit-field set from a far table's element at a computed
/// index scaled by a power of two (the row made first, kept while the
/// field's unit is cleared), the same row read again in the plain
/// statements after it, nothing called or written there: the row kept
/// (`.lc`) for them (NOBFROW; gold probe lrowmem f1, key_event).
thread_local! {
    pub static BFROW_T: std::cell::RefCell<std::collections::HashSet<VKey>> = Default::default();
}
pub fn cse_bfrow(body: &mut Stmt) -> Vec<VarRef> {
    BFROW_T.with(|m| m.borrow_mut().clear());
    let mut out = vec![];
    if std::env::var("NOBFROW").is_ok() {
        return out;
    }
    fn row(r: &Expr) -> Option<&Expr> {
        let m = crate::ast::Model::default();
        let (_, idx, _) = crate::codegen::far_indexed(strip_casts(r), &m)?;
        let ExprKind::Bin(BinOp::Mul, x, c) = &strip_casts(idx).kind else { return None };
        if idx.ty.size(&m) != 4 || !const_val(strip_casts(c)).is_some_and(|k| k > 0 && k & (k - 1) == 0) || matches!(strip_casts(x).kind, ExprKind::Var(_)) {
            return None;
        }
        Some(idx)
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => {
                for i in 0..v.len() {
                    walk(&mut v[i], out);
                }
                let mut i = 0;
                while i < v.len() {
                    let Stmt::Expr(e) = &v[i] else { i += 1; continue };
                    let ExprKind::Assign(None, l, r) = &e.kind else { i += 1; continue };
                    // (a field of two bits or more: its unit cleared, not a
                    // single bit moved)
                    if !matches!(&strip_casts(l).kind, ExprKind::Member(_, _, _, Some((_, w))) if *w >= 2) {
                        i += 1;
                        continue;
                    }
                    let Some(idx) = row(r) else { i += 1; continue };
                    let key = sx(idx);
                    let ity = idx.ty.clone();
                    // (the variables the row reads)
                    let mut ks: Vec<VKey> = vec![];
                    crate::ast::walk_expr(idx, &mut |x| if let ExprKind::Var(v) = &x.kind { ks.push(vkey(v)); });
                    let mut glob = false;
                    crate::ast::walk_expr(idx, &mut |x| if let ExprKind::Var(v) = &x.kind { let b = v.borrow(); glob |= b.global || b.storage == Storage::Static || b.addr_taken; });
                    let mut last = i;
                    for b in i + 1..v.len() {
                        let Stmt::Expr(e2) = &v[b] else { break };
                        let mut bad = false;
                        let mut n = 0;
                        crate::ast::walk_expr(e2, &mut |x| {
                            match &x.kind {
                                ExprKind::Call(..) => bad = true,
                                ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
                                    let mut y: &Expr = strip_casts(l);
                                    while let ExprKind::Member(a, ..) = &y.kind { y = strip_casts(a); }
                                    match &y.kind {
                                        ExprKind::Var(w) => bad |= ks.contains(&vkey(w)),
                                        _ => bad |= glob,
                                    }
                                }
                                _ => {}
                            }
                            if sx(x) == key { n += 1; }
                        });
                        if n > 0 {
                            last = b;
                        }
                        if bad {
                            if n > 0 { last = b - 1; }
                            break;
                        }
                    }
                    if last == i {
                        i += 1;
                        continue;
                    }
                    let mut t = atemp(&ity);
                    if let ExprKind::Var(x) = &t.kind { x.borrow_mut().name = ".lc".into(); out.push(x.clone()); BFROW_T.with(|m| m.borrow_mut().insert(vkey(x))); }
                    for b in i..=last {
                        let Stmt::Expr(e) = &mut v[b] else { continue };
                        let mut first = b == i;
                        walk_mut(e, &mut |x| {
                            if x.ty.size(&Default::default()) != 4 || sx(x) != key {
                                return false;
                            }
                            let line = x.line;
                            t.line = line;
                            if first {
                                first = false;
                                *x = Expr { kind: ExprKind::Assign(None, Box::new(t.clone()), Box::new(x.clone())), ty: ity.clone(), line };
                            } else {
                                *x = t.clone();
                            }
                            true
                        });
                    }
                    i = last + 1;
                }
            }
            Stmt::If(_, a, b, _) => {
                walk(a, out);
                if let Some(b) = b { walk(b, out); }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

/// -O 1: a loop's hoisted value (`.lh = X` in its for's init) whose X the
/// plain statements just before the loop in its block already compute,
/// nothing between writing what X reads nor calling: X kept from there in
/// a temporary, the hoisted value copied from it (NOLHPREV; af_merge_heard).
pub fn cse_lhprev(body: &mut Stmt) -> Vec<VarRef> {
    let mut out = vec![];
    if std::env::var("NOLHPREV").is_ok() {
        return out;
    }
    fn pure_x(x: &Expr) -> bool {
        let ExprKind::Bin(BinOp::Mul, a, c) = &x.kind else { return false };
        if const_val(c).is_none() { return false; }
        matches!(&strip_casts(a).kind, ExprKind::Var(v) if { let b = v.borrow(); b.ty.q & (Q_VOLATILE | Q_IO) == 0 && !b.ty.is_array() })
    }
    fn reads_of(x: &Expr) -> Vec<VKey> {
        let mut r = vec![];
        crate::ast::walk_expr(x, &mut |y| if let ExprKind::Var(v) = &y.kind { r.push(vkey(v)); });
        r
    }
    fn kills(e: &Expr, rd: &[VKey]) -> bool {
        let mut k = false;
        crate::ast::walk_expr(e, &mut |y| match &y.kind {
            ExprKind::Call(..) => k = true,
            ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => match &strip_casts(l).kind {
                ExprKind::Var(w) => k |= rd.contains(&vkey(w)) || w.borrow().addr_taken,
                _ => k = true,
            },
            _ => {}
        });
        k
    }
    fn run(v: &mut Vec<Stmt>, out: &mut Vec<VarRef>) {
        for s in 0..v.len() {
            let mut xs: Vec<Expr> = vec![];
            if let Stmt::For(Some(init), ..) = &v[s] {
                crate::ast::walk_expr(init, &mut |y| if let ExprKind::Assign(None, l, r) = &y.kind { if matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".lh") && pure_x(strip_casts(r)) { xs.push(strip_casts(r).clone()); } });
            }
            for x in xs {
                let key = sx(&x);
                let rd = reads_of(&x);
                let mut found = None;
                let mut p = s;
                while p > 0 {
                    p -= 1;
                    let mut stop = false;
                    let mut hit = false;
                    match &v[p] {
                        Stmt::Expr(e) => {
                            crate::ast::walk_expr(e, &mut |y| hit |= sx(y) == key);
                            stop = kills(e, &rd);
                        }
                        Stmt::If(c, a, b, _) => {
                            stop = kills(c, &rd) || b.is_some() || !matches!(&**a, Stmt::Break(_) | Stmt::Continue(_)) && !matches!(&**a, Stmt::Block(w, ..) if w.len() == 1 && matches!(w[0], Stmt::Break(_) | Stmt::Continue(_)));
                        }
                        Stmt::Empty(_) => {}
                        _ => stop = true,
                    }
                    if stop { break; }
                    if hit { found = Some(p); break; }
                }
                let Some(p) = found else { continue };
                let tv: VarRef = std::rc::Rc::new(std::cell::RefCell::new(Var { name: ".lp".into(), ty: x.ty.clone(), storage: Storage::Auto, global: false, defined: true, has_init: false, offset: 0, param: false, id: u32::MAX - 7400 - out.len() as u32, used: true, label: None, line: x.line, file: 0, init: None, addr_taken: false, ord: 0, referenced: true, implicit: false, implicit_read: 0 }));
                let tvar = Expr { kind: ExprKind::Var(tv.clone()), ty: x.ty.clone(), line: x.line };
                let set = Expr { kind: ExprKind::Assign(None, Box::new(tvar.clone()), Box::new(x.clone())), ty: x.ty.clone(), line: x.line };
                let mut first = true;
                if let Stmt::Expr(e) = &mut v[p] {
                    walk_mut(e, &mut |y| { if first && sx(y) == key { let l = y.line; *y = set.clone(); y.line = l; first = false; return true; } false });
                }
                if let Stmt::For(Some(init), ..) = &mut v[s] {
                    walk_mut(init, &mut |y| {
                        if let ExprKind::Assign(None, l, r) = &mut y.kind {
                            if matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".lh") && sx(strip_casts(r)) == key { let ln = r.line; **r = tvar.clone(); r.line = ln; return true; }
                        }
                        false
                    });
                }
                out.push(tv);
            }
        }
    }
    fn walk(s: &mut Stmt, out: &mut Vec<VarRef>) {
        match s {
            Stmt::Block(v, ..) => { run(v, out); v.iter_mut().for_each(|x| walk(x, out)); }
            Stmt::If(_, a, b, _) => { walk(a, out); if let Some(b) = b { walk(b, out); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, out),
            _ => {}
        }
    }
    walk(body, &mut out);
    out
}

/// A statement making a call anywhere in it.
fn stmt_has_call(s: &Stmt) -> bool {
    let mut c = false;
    each_expr(s, &mut |e| c |= crate::codegen::has_call(e));
    c
}

/// A statement storing to anything but a plain local.
/// A store to memory other than to a named scalar global (or a local).
fn stmt_stores_mem_ind(s: &Stmt) -> bool {
    let mut c = false;
    each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
        c |= !matches!(&strip_casts(l).kind, ExprKind::Var(w) if { let b = w.borrow(); !b.addr_taken && !b.ty.is_array() && !b.ty.is_struct() && b.ty.q & (Q_VOLATILE | Q_IO) == 0 });
    }));
    c
}

fn stmt_stores_mem(s: &Stmt) -> bool {
    let mut c = false;
    each_expr(s, &mut |e| crate::ast::walk_expr(e, &mut |x| if let ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) = &x.kind {
        c |= !matches!(&strip_casts(l).kind, ExprKind::Var(w) if { let b = w.borrow(); !b.global && !b.addr_taken && !b.ty.is_array() && !b.ty.is_struct() });
    }));
    c
}
