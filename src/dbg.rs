//! Softune debug directives (`._SYMBOL`, `._TYPED`, ...) for `-g`.

use crate::ast::*;
use std::fmt::Write;

pub struct Dbg {
    next_id: u32,
    /// numbered (as members' types) but not yet defined
    pending: Vec<TagRef>,
    /// past the file's type table: pending definitions follow their use
    pub local: bool,
    /// -INF: a marker (\u{3}O<line>) after each definition
    pub inf_mark: bool,
    /// a function typedef's own type being given: its parameters' records
    /// take the function's near or far (NOFTDPARAM; gold probe gl44)
    pub fn_typedef: bool,
}

impl Dbg {
    pub fn new() -> Self {
        Dbg { next_id: 16, pending: vec![], local: false, inf_mark: false, fn_typedef: false }
    }

    pub fn header(&mut self, out: &mut String) {
        for b in [1, 2, 3, 4, 5, 6, 7, 8, 11, 12, 13, 15] {
            let sz = match b {
                1 | 2 => 1,
                3..=6 => 2,
                7 | 8 | 11 => 4,
                12 | 13 => 8,
                _ => 0,
            };
            let _ = writeln!(out, "\t._BTYPE\t{}, {}", b, sz);
        }
    }

    pub fn assign_id(&mut self, t: &TagRef) -> u32 {
        if let Some(id) = t.borrow().dbg {
            return id;
        }
        let id = self.next_id;
        self.next_id += 1;
        t.borrow_mut().dbg = Some(id);
        id
    }

    /// Id of a tag type, assigning one (and emitting its definition) if it
    /// has none yet.
    pub fn tag_id(&mut self, out: &mut String, t: &TagRef, m: &Model) -> u32 {
        if let Some(id) = t.borrow().dbg {
            return id;
        }
        self.assign_id(t);
        self.tag_def(out, t, m)
    }

    /// Emits the definition of a tag type.
    pub fn tag_def(&mut self, out: &mut String, t: &TagRef, m: &Model) -> u32 {
        self.pending.retain(|p| !std::rc::Rc::ptr_eq(p, t));
        let id = self.assign_id(t);
        // members' tag types are numbered now (defined at their own place)
        let mts: Vec<TagRef> = t.borrow().members.iter().filter_map(|mm| {
            let mut ty = &mm.ty;
            while let TyKind::Array(e, _) = &ty.kind {
                ty = e;
            }
            match &ty.kind {
                TyKind::Tag(tg) if tg.borrow().complete => Some(tg.clone()),
                _ => None,
            }
        }).collect();
        for tg in &mts {
            if tg.borrow().dbg.is_none() {
                self.assign_id(tg);
                self.pending.push(tg.clone());
            }
        }
        let kind = t.borrow().kind;
        let size = if kind == TagKind::Enum { 2 } else { t.borrow().size };
        let mut body = String::new();
        match kind {
            TagKind::Enum => {
                let list = t.borrow().enumerators.clone();
                for (n, v) in list {
                    let _ = writeln!(body, "\t._SYMBOL\t\"{}\", E, 5, {}", n, v);
                    let _ = writeln!(body, "\t._TYPED\t{}", if m.far_data { "F" } else { "N" });
                }
            }
            _ => {
                let n = t.borrow().members.len();
                for k in 0..n {
                    let (name, ty, off, bits) = {
                        let tb = t.borrow();
                        let mm = &tb.members[k];
                        (mm.name.clone(), mm.ty.clone(), mm.offset, mm.bits)
                    };
                    let mut pre = String::new();
                    let mut typed = String::new();
                    let tid = self.chain(&mut pre, &mut typed, &ty, m, true);
                    body.push_str(&pre);
                    let sz = ty.size(m);
                    match bits {
                        Some((bo, w)) => {
                            let _ = writeln!(body, "\t._SYMBOL\t\"{}\", M, {}, B, {}, {}, {}", name, tid, off, w, bo);
                        }
                        None => {
                            let _ = writeln!(body, "\t._SYMBOL\t\"{}\", M, {}, {}, {}, {}", name, tid, su(kind), off, sz);
                        }
                    }
                    body.push_str(&typed);
                }
            }
        }
        let k = match kind {
            TagKind::Struct => "S",
            TagKind::Union => "U",
            TagKind::Enum => "E",
        };
        let _ = writeln!(out, "\t._MEMBER\tS, {}, {}, {}", id, size, k);
        out.push_str(&body);
        let _ = writeln!(out, "\t._MEMBER\tE");
        let name = t.borrow().name.clone().map(|s| s.to_string()).unwrap_or_default();
        let _ = writeln!(out, "\t._SYMBOL\t\"{}\", G, {}, {}", name, id, k);
        if self.inf_mark {
            let _ = writeln!(out, "\u{3}O{}", t.borrow().line);
        }
        id
    }

    /// Returns (base type id, chain lines `._TYPED` / `._POINTER` /
    /// `._ARRAY` / `._FPARAM` describing the object's type).
    pub fn type_ref(&mut self, pre: &mut String, ty: &Ty, m: &Model) -> (u32, String) {
        let mut tail = String::new();
        let id = self.chain(pre, &mut tail, ty, m, true);
        if self.local {
            while !self.pending.is_empty() {
                let t = self.pending[0].clone();
                self.tag_def(pre, &t, m);
            }
        }
        (id, tail)
    }

    /// A function type far: qualified so, or its return type (where a
    /// typedef's qualifier lands), else the code model (NOFPRETNEAR).
    fn fn_far(t: &Ty, m: &Model) -> bool {
        let rq = if std::env::var_os("NOFPRETNEAR").is_none() { t.func().map_or(0, |f| f.ret.q) } else { 0 };
        if (t.q | rq) & Q_NEAR != 0 {
            return false;
        }
        m.far_code || (t.q | rq) & Q_FAR != 0
    }

    fn quals(tail: &mut String, t: &Ty, m: &Model) {
        // (const before volatile (ext: volatile T const *))
        if t.q & Q_CONST != 0 {
            tail.push_str("\t._TYPED\tC\n");
        }
        if t.q & Q_VOLATILE != 0 {
            tail.push_str("\t._TYPED\tV\n");
        }
        if t.q & Q_IO != 0 {
            tail.push_str("\t._TYPED\tI\n");
        }
        let far = if t.is_func() {
            Self::fn_far(t, m)
        } else {
            // (data is far by default in COMPACT/LARGE)
            t.q & Q_FAR != 0 || m.far_data && t.q & Q_NEAR == 0
        };
        tail.push_str(if far { "\t._TYPED\tF\n" } else { "\t._TYPED\tN\n" });
    }

    /// Emits the chain for `t`; `level_quals`: emit this level's qualifier
    /// and space lines (not for a function's return value).
    pub fn chain(&mut self, pre: &mut String, tail: &mut String, t: &Ty, m: &Model, level_quals: bool) -> u32 {
        if level_quals && !t.is_func() {
            if t.is_array() {
                // an array level carries no io qualifier (its elements do)
                let mut a = t.clone();
                a.q &= !Q_IO;
                // (and is far when its elements are)
                if a.q & (Q_FAR | Q_NEAR) == 0 && std::env::var_os("NOARRPFAR").is_none() {
                    let mut e = t;
                    while let TyKind::Array(x, _) = &e.kind {
                        e = x;
                    }
                    a.q |= e.q & Q_FAR;
                }
                Self::quals(tail, &a, m);
            } else {
                Self::quals(tail, t, m);
            }
        }
        match &t.kind {
            TyKind::Base(b) => {
                if t.q & Q_PLAIN != 0 {
                    if *b == Base::UInt { 5 } else { 1 }
                } else {
                    b.dbg_id()
                }
            }
            TyKind::Tag(tg) => self.tag_id(pre, tg, m),
            TyKind::Ptr(p) => {
                tail.push_str("\t._POINTER\t1\n");
                self.chain(pre, tail, p, m, true)
            }
            TyKind::Array(..) => {
                // all dimensions in one record
                let mut dims = vec![];
                let mut el = t;
                while let TyKind::Array(e, n) = &el.kind {
                    let hi: u64 = match n {
                        Some(n) => (*n as u64).wrapping_sub(1) & 0xffff_ffff,
                        None => 4294967295,
                    };
                    dims.push(format!("{}, 0", hi));
                    el = e;
                }
                let _ = writeln!(tail, "\t._ARRAY\t{}, {}, {}", el.size(m), dims.len(), dims.join(", "));
                let el = el.clone();
                self.chain(pre, tail, &el, m, true)
            }
            TyKind::Func(f) => {
                let f = f.clone();
                // a (void) prototype lists one void parameter
                let params: Vec<Ty> = if f.proto && f.params.is_empty() { vec![Ty::base(Base::Void)] } else { f.params.clone() };
                let _ = writeln!(tail, "\t._FPARAM\tS, {}, {}", params.len(), if f.variadic { "V" } else { "F" });
                let ftd = std::mem::take(&mut self.fn_typedef);
                for p in &params {
                    let mut pt = String::new();
                    let id = self.chain(pre, &mut pt, p, m, true);
                    if ftd {
                        let fl = if Self::fn_far(t, m) { "\t._TYPED\tF\n" } else { "\t._TYPED\tN\n" };
                        let at = [pt.find("\t._TYPED\tN\n"), pt.find("\t._TYPED\tF\n")].into_iter().flatten().min();
                        if let Some(at) = at {
                            pt.replace_range(at..at + fl.len(), fl);
                        }
                    }
                    let _ = writeln!(tail, "\t._SYMBOL\t\"\", P, {}, A, 0", id);
                    tail.push_str(&pt);
                }
                tail.push_str("\t._FPARAM\tE\n");
                Self::quals(tail, t, m);
                self.chain(pre, tail, &f.ret, m, false)
            }
        }
    }
}

fn su(k: TagKind) -> &'static str {
    match k {
        TagKind::Union => "U",
        _ => "S",
    }
}
