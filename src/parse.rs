//! Parser and semantic analysis: tokens -> typed tree.

use crate::ast::*;
use crate::pp::{TK, Tok};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub struct Opts {
    /// -J c: strict ANSI (an implicit declaration is local to its block)
    pub strict: bool,
    pub uchar: bool,
    /// -K FCONST: a real constant with no suffix is a float (doc: the
    /// option's help text; run: c01_data at KFCONST)
    pub fconst: bool,
    pub ubit: bool,
    pub model: Model,
    /// -O 1 and up: a file-level const integer variable with a constant
    /// initializer, not volatile, read as its value (NOCONSTG; probe pf_cint)
    pub fold_const: bool,
    /// -O 0: a global's member array decays to its constant address, the
    /// member offset folded into the symbol (NOO0MEMARR; ext probe fc2)
    pub o0_memarr: bool,
    /// -O 1 and up: a multi-dimensional or member array element's address
    /// summed as gold does (NOGADDR; see ga_index)
    pub gaddr: bool,
    /// -O 0: a pointer compared with an explicit null pointer constant
    /// (`(void *)0`) keeps the null as a value of its own (NONULLCMP)
    pub o0_null: bool,
    /// -O 0: a signed int constant made a far pointer kept a conversion
    /// (NOFPKSIGN)
    pub o0_fpk: bool,
    /// -O 0: a near pointer constant made an int kept a conversion
    /// (NOKPTRINT)
    pub o0_kpint: bool,
    /// The library's functions known (-K LIB, -K SPEED, -O 4 without -K
    /// SIZE; gold u80 b1): a function defined as `strlen` returns an
    /// unsigned int (NOSTRLENRET)
    pub lib: bool,
}

#[derive(Clone)]
enum Sym {
    Var(VarRef),
    Typedef(Ty),
    EnumConst(i64, Ty),
}

struct Scope {
    syms: HashMap<Rc<str>, Sym>,
    tags: HashMap<Rc<str>, TagRef>,
}

pub struct Unit {
    pub items: Vec<TopItem>,
    pub strings: Vec<Vec<u8>>,
    /// declaration counter at the first and the last string literal
    pub str_ord: (u32, u32),
    /// the declaration counter at each string literal
    pub str_ords: Vec<u32>,
    /// all tags in creation order
    pub tags: Vec<TagRef>,
    /// typedefs in declaration order (name, type, file scope?)
    pub typedefs: Vec<(Rc<str>, Ty)>,
    /// tags and typedefs in declaration order (for debug output)
    pub decls: Vec<DeclEv>,
    /// Every file-scope variable/function in first-declaration order.
    pub globals: Vec<VarRef>,
    pub errors: usize,
    pub intvects: Vec<(String, u32, u32)>,
    /// `#pragma intvect f n b`: the bank byte of vector n (.DATA.E/.DATA.B)
    pub intbanks: std::collections::HashMap<u32, u32>,
    /// `#pragma defvect f`: every vector no intvect sets
    pub defvect: Option<String>,
    pub pragmas: Vec<(u32, Vec<String>)>,
    /// lines of the main file holding tokens (-INF)
    pub tok_lines: std::collections::BTreeSet<u32>,
}

pub enum DeclEv {
    Tag(TagRef),
    Typedef(Rc<str>, Ty),
}

pub struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
    o: Opts,
    scopes: Vec<Scope>,
    pub unit: Unit,
    files: Vec<String>,
    /// parsing the operand of a unary `&`
    in_addr: bool,
    // current function state
    locals: Vec<VarRef>,
    params: Vec<VarRef>,
    cur_ret: Option<Ty>,
    var_id: u32,
    tag_id: u32,
    ord: u32,
    static_n: u32,
    pending_items: Vec<TopItem>,
    pending_impl: Vec<VarRef>,
    /// (the loop bodies being parsed, NOGAPTR)
    loop_depth: u32,
}

#[derive(Default, Clone)]
struct Specs {
    storage: Option<Storage>,
    ty: Option<Ty>,
    q: u8,
    interrupt: bool,
    nosavereg: bool,
    inline: bool,
    /// (no specifier written at all)
    bare: bool,
}

fn is_type_kw(s: &str) -> bool {
    matches!(
        s,
        "void" | "char" | "short" | "int" | "long" | "float" | "double" | "signed" | "unsigned"
            | "struct" | "union" | "enum" | "const" | "volatile" | "__far" | "__near" | "__io"
            | "__direct" | "_far" | "_near" | "_io" | "__interrupt" | "__nosavereg" | "_interrupt"
            | "__inline" | "extern" | "static" | "auto" | "register" | "typedef"
    )
}

impl<'a> Parser<'a> {
    pub fn new(t: &'a [Tok], o: Opts, files: Vec<String>) -> Self {
        Parser {
            t,
            i: 0,
            o,
            scopes: vec![Scope { syms: HashMap::new(), tags: HashMap::new() }],
            unit: Unit {
                items: vec![],
                strings: vec![],
                str_ord: (0, 0),
                str_ords: vec![],
                tags: vec![],
                typedefs: vec![],
                decls: vec![],
                globals: vec![],
                errors: 0,
                intvects: vec![],
                intbanks: Default::default(),
                defvect: None,
                pragmas: vec![],
                tok_lines: Default::default(),
            },
            files,
            in_addr: false,
            loop_depth: 0,
            locals: vec![],
            params: vec![],
            cur_ret: None,
            var_id: 0,
            tag_id: 0,
            ord: 0,
            static_n: 0,
            pending_items: vec![],
            pending_impl: vec![],
        }
    }

    // ---- token helpers ----
    fn peek(&self) -> &Tok {
        static EOF: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        let _ = &EOF;
        self.t.get(self.i).unwrap_or_else(|| self.t.last().unwrap())
    }
    fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.t.get(self.i + n)
    }
    fn at_end(&self) -> bool {
        self.i >= self.t.len()
    }
    fn is(&self, s: &str) -> bool {
        !self.at_end() && self.peek().is(s)
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.is(s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn line(&self) -> u32 {
        if self.at_end() {
            self.t.last().map(|t| t.line).unwrap_or(0)
        } else {
            self.peek().line
        }
    }
    fn file(&self) -> u32 {
        if self.at_end() {
            self.t.last().map(|t| t.file).unwrap_or(0)
        } else {
            self.peek().file
        }
    }
    /// Line of the last token consumed.
    fn prev_line(&self) -> u32 {
        if self.i == 0 { 0 } else { self.t[self.i - 1].line }
    }
    fn err(&mut self, msg: &str) {
        let f = self.files.get(self.file() as usize).cloned().unwrap_or_default();
        eprintln!("*** {}({}) E4xxxC: {}", f, self.line(), msg);
        self.unit.errors += 1;
    }
    fn expect(&mut self, s: &str) {
        if !self.eat(s) {
            let got = if self.at_end() { "EOF".to_string() } else { self.peek().text.to_string() };
            self.err(&format!("syntax error: `{}' expected, got `{}'", s, got));
            // recovery: skip a token
            if !self.at_end() {
                self.i += 1;
            }
        }
    }
    fn ident(&mut self) -> Option<Rc<str>> {
        if !self.at_end() && self.peek().kind == TK::Ident {
            let s = self.peek().text.clone();
            self.i += 1;
            Some(s)
        } else {
            None
        }
    }

    fn lookup(&self, name: &str) -> Option<Sym> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.syms.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
    fn lookup_tag(&self, name: &str) -> Option<TagRef> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.tags.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
    fn is_typedef_name(&self, name: &str) -> bool {
        matches!(self.lookup(name), Some(Sym::Typedef(_)))
    }
    fn starts_decl(&self) -> bool {
        if self.at_end() {
            return false;
        }
        let t = self.peek();
        t.kind == TK::Ident && (is_type_kw(&t.text) || self.is_typedef_name(&t.text))
    }

    // ---- top level ----
    pub fn parse(mut self) -> Unit {
        while !self.at_end() {
            if self.is("#pragma") {
                self.pragma(true);
                continue;
            }
            if self.eat(";") {
                continue;
            }
            self.external_decl();
        }
        // (a vector's function defined or declared, not __interrupt: a
        // warning at the file's end, the vector dropped (NOW1338C; vect
        // probe plainfn))
        if std::env::var("NOW1338C").is_err() && !self.unit.intvects.is_empty() {
            let end = self.t.last().map_or(1, |t| t.line + 1);
            let f = self.files.first().cloned().unwrap_or_default();
            let globals = self.unit.globals.clone();
            let mut bad = vec![];
            for (name, _, _) in &self.unit.intvects {
                let plain = globals.iter().any(|v| {
                    let b = v.borrow();
                    &*b.name == name.as_str() && matches!(&b.ty.kind, TyKind::Func(ft) if !ft.interrupt)
                });
                if plain && !bad.contains(name) {
                    eprintln!("*** {}({}) W1338C: #pragma intvect: invalid type of interrupt function `{}'", f, end, name);
                    bad.push(name.clone());
                }
            }
            self.unit.intvects.retain(|(n, _, _)| !bad.contains(n));
        }
        self.unit
    }

    fn pragma(&mut self, top: bool) {
        let line = self.line();
        self.i += 1; // #pragma
        let mut words: Vec<String> = Vec::new();
        while !self.at_end() && self.peek().kind != TK::Newline {
            words.push(self.peek().text.to_string());
            self.i += 1;
        }
        self.i += 1; // newline
        if words.first().map(|w| w == "asm").unwrap_or(false) {
            let mut body = String::new();
            let mut lines = vec![];
            while self.is("#asmline") {
                self.i += 1;
                lines.push((self.peek().file, self.peek().line));
                body.push_str(&self.peek().text);
                body.push('\n');
                self.i += 1;
            }
            // #pragma endasm
            if self.is("#pragma") {
                self.i += 1;
                while !self.at_end() && self.peek().kind != TK::Newline {
                    self.i += 1;
                }
                self.i += 1;
            }
            if top {
                self.unit.items.push(TopItem::Asm(body, lines));
            } else {
                self.pending_items.push(TopItem::Asm(body, lines));
            }
            return;
        }
        if words.first().map(|w| w == "intvect").unwrap_or(false) && words.len() >= 3 {
            let f = self.files.get(self.file() as usize).cloned().unwrap_or_default();
            // (not an unsigned number (H'0C, -1): a warning, no vector
            // (NOW1376C; vect probe hexnum))
            let num = crate::pp::parse_int(&words[2]).filter(|_| words[2].as_bytes()[0].is_ascii_digit());
            let bank = words.get(3).and_then(|w| crate::pp::parse_int(w));
            if num.is_none() && std::env::var("NOW1376C").is_err() {
                eprintln!("*** {}({}) W1376C: #pragma intvect: vector number should be an integer value without sign", f, line);
            } else {
                let n = num.unwrap_or(0) as u32;
                // (a second function on one vector: an error (NOE4224C;
                // vect probe dup))
                if self.unit.intvects.iter().any(|(g, m, _)| *m == n && *g != words[1]) && std::env::var("NOE4224C").is_err() {
                    eprintln!("*** {}({}) E4224C: #pragma intvect: the same vectornumber is expected", f, line);
                    self.unit.errors += 1;
                } else {
                    self.unit.intvects.push((words[1].clone(), n, line));
                    // (a third argument: the bank byte (NOINTBANK; vect probe bank))
                    if let (Some(b), true) = (bank, std::env::var("NOINTBANK").is_err()) {
                        self.unit.intbanks.insert(n, b as u32);
                    }
                }
            }
        }
        if words.first().map(|w| w == "defvect").unwrap_or(false) && words.len() >= 2 && std::env::var("NODEFVECT").is_err() {
            self.unit.defvect = Some(words[1].clone());
        }
        self.unit.pragmas.push((line, words.clone()));
        if top {
            self.unit.items.push(TopItem::Pragma(words));
        }
    }

    fn external_decl(&mut self) {
        let specs = self.decl_specs();
        let base = specs.ty.clone().unwrap_or_else(Ty::int);
        if self.eat(";") {
            return;
        }
        let (first_line, first_file) = (self.line(), self.file());
        loop {
            let line = self.line();
            let file = self.file();
            let (name, ty, pnames) = self.declarator(base.clone(), specs.q);
            let name = match name {
                Some(n) => n,
                None => {
                    self.err("identifier expected");
                    self.skip_to(";");
                    return;
                }
            };
            if specs.storage == Some(Storage::Typedef) {
                let mut t = ty.clone();
                t.tdef = Some(name.clone());
                self.unit.typedefs.push((name.clone(), ty.clone()));
                self.unit.decls.push(DeclEv::Typedef(name.clone(), ty.clone()));
                self.scopes[0].syms.insert(name, Sym::Typedef(t));
            } else if ty.is_func() && (self.is("{") || self.starts_decl() && specs.storage != Some(Storage::Typedef) && !self.is(",") && !self.is(";")) {
                let ty = self.apply_func_specs(ty, &specs);
                self.function_def(name, ty, specs.storage.unwrap_or(Storage::None), pnames, line, file);
                return;
            } else {
                let ty = if ty.is_func() { self.apply_func_specs(ty, &specs) } else { ty };
                let v = self.declare_global(name, ty, specs.storage.unwrap_or(Storage::None), line, file);
                if self.eat("=") {
                    // (the type taken first: the initializer may name the
                    // variable itself, `int x = x;` (mrc-rtl
                    // filescope-neg-assign-panic))
                    let vty = v.borrow().ty.clone();
                    let init = self.initializer(&vty);
                    self.check_const_init(&v, &init);
                    self.fix_array_size(&v, &init);
                    let mut vb = v.borrow_mut();
                    vb.init = Some(init);
                    vb.has_init = true;
                    vb.defined = true;
                }
            }
            if !self.eat(",") {
                break;
            }
        }
        // (no declaration specifier at all, not a function's definition: a
        // warning once, after the declaration's own (NOW1077C; mrc-rtl
        // filescope-neg-assign-panic, b2/msg))
        if specs.bare && std::env::var("NOW1077C").is_err() {
            let f = self.files.get(first_file as usize).cloned().unwrap_or_default();
            eprintln!("*** {}({}) W1077C: external declaration has no declaration specifier", f, first_line);
        }
        self.expect(";");
    }

    fn apply_func_specs(&self, ty: Ty, specs: &Specs) -> Ty {
        if let TyKind::Func(f) = &ty.kind {
            let nf = FuncTy {
                ret: f.ret.clone(),
                params: f.params.clone(),
                proto: f.proto,
                variadic: f.variadic,
                interrupt: f.interrupt || specs.interrupt,
                far: f.far || specs.q & Q_FAR != 0,
                nosavereg: f.nosavereg || specs.nosavereg,
            };
            return Ty { kind: TyKind::Func(Rc::new(nf)), q: ty.q, tdef: ty.tdef.clone() };
        }
        ty
    }

    /// A static initializer, or an aggregate one, must be constant.
    fn check_const_init(&mut self, v: &VarRef, init: &Init) {
        fn ok(i: &Init) -> bool {
            match i {
                Init::List(l) => l.iter().all(ok),
                Init::Str(_) => true,
                Init::Expr(e) => const_expr(e, false),
            }
        }
        if !ok(init) {
            let name = v.borrow().name.clone();
            let f = self.files.get(self.file() as usize).cloned().unwrap_or_default();
            // (the kind named as FCC907S does: a file scope or a static
            // variable (NOE4032KIND; mrc-rtl filescope-neg-assign-panic))
            let kind = {
                let b = v.borrow();
                if std::env::var("NOE4032KIND").is_ok() { "variable" } else if b.storage == Storage::Static { "static variable" } else if b.global { "file scope variable" } else { "variable" }
            };
            eprintln!("*** {}({}) E4032C: initialization: constant expression is expected for {}: `{}'", f, self.prev_line(), kind, name);
            self.unit.errors += 1;
        }
    }

    fn fix_array_size(&self, v: &VarRef, init: &Init) {
        let mut vb = v.borrow_mut();
        if let TyKind::Array(el, None) = &vb.ty.kind {
            let n = match init {
                Init::List(l) => l.len() as u32,
                Init::Str(s) => s.len() as u32 + 1,
                Init::Expr(_) => 1,
            };
            let el = el.clone();
            vb.ty = Ty { kind: TyKind::Array(el, Some(n)), q: vb.ty.q, tdef: None };
        }
    }

    fn skip_to(&mut self, s: &str) {
        while !self.at_end() && !self.is(s) {
            self.i += 1;
        }
        self.eat(s);
    }

    fn new_var(&mut self, name: Rc<str>, ty: Ty, storage: Storage, global: bool, line: u32, file: u32) -> VarRef {
        self.var_id += 1;
        self.ord += 1;
        crate::ast::newvar(Var {
            name,
            ty,
            storage,
            global,
            defined: false,
            has_init: false,
            offset: 0,
            param: false,
            id: self.var_id,
            used: false,
            label: None,
            line,
            file,
            init: None,
            addr_taken: false,
            ord: self.ord,
            referenced: false,
            implicit: false,
            implicit_read: 0,
        })
    }

    /// COMPACT/LARGE: an object with no memory qualifier is far.
    fn model_space(&self, mut ty: Ty) -> Ty {
        const MQ: u8 = Q_FAR | Q_NEAR | Q_IO | Q_DIRECT;
        if !self.o.model.far_data || ty.is_func() || ty.q & MQ != 0 {
            return ty;
        }
        fn mark(t: &mut Ty) {
            if let TyKind::Array(e, n) = &t.kind {
                let mut e = (**e).clone();
                mark(&mut e);
                t.kind = TyKind::Array(Box::new(e), *n);
            }
            t.q |= Q_FAR;
        }
        mark(&mut ty);
        ty
    }

    fn declare_global(&mut self, name: Rc<str>, ty: Ty, storage: Storage, line: u32, file: u32) -> VarRef {
        let ty = self.model_space(ty);
        if let Some(Sym::Var(v)) = self.scopes[0].syms.get(&name).cloned() {
            {
                let mut vb = v.borrow_mut();
                // complete an incomplete array type / prototype
                if let (TyKind::Array(_, None), TyKind::Array(_, Some(_))) = (&vb.ty.kind, &ty.kind) {
                    vb.ty = ty.clone();
                }
                if let (TyKind::Func(a), TyKind::Func(b)) = (&vb.ty.kind, &ty.kind) {
                    if !a.proto && b.proto {
                        vb.ty = ty.clone();
                    }
                }
                if self.o.strict && vb.implicit && ty.is_func() {
                    // the implicit declaration was local to its block
                    vb.implicit = false;
                    vb.ty = ty.clone();
                }
                if storage != Storage::Extern && !ty.is_func() {
                    vb.defined = true;
                    if storage == Storage::Static {
                        vb.storage = Storage::Static;
                    } else if vb.storage == Storage::Extern {
                        vb.storage = storage;
                    }
                }
            }
            if !self.unit.items.iter().any(|it| matches!(it, TopItem::Var(x) if Rc::ptr_eq(x, &v))) && storage != Storage::Extern && !ty.is_func() {
                self.unit.items.push(TopItem::Var(v.clone()));
            }
            return v;
        }
        let v = self.new_var(name.clone(), ty.clone(), storage, true, line, file);
        if storage != Storage::Extern && !ty.is_func() {
            v.borrow_mut().defined = true;
            self.unit.items.push(TopItem::Var(v.clone()));
        }
        self.unit.globals.push(v.clone());
        self.scopes[0].syms.insert(name, Sym::Var(v.clone()));
        v
    }

    // ---- declaration specifiers ----
    fn decl_specs(&mut self) -> Specs {
        let mut s = Specs::default();
        let mut signed: Option<bool> = None;
        let mut nshort = 0;
        let mut nlong = 0;
        let mut basic: Option<&'static str> = None;
        let mut seen_any = false;
        loop {
            if self.at_end() {
                break;
            }
            let t = self.peek().clone();
            if t.kind != TK::Ident {
                break;
            }
            match &*t.text {
                "typedef" => s.storage = Some(Storage::Typedef),
                "extern" => s.storage = Some(Storage::Extern),
                "static" => s.storage = Some(Storage::Static),
                "auto" => s.storage = Some(Storage::Auto),
                "register" => s.storage = Some(Storage::Register),
                "const" => s.q |= Q_CONST,
                "volatile" => s.q |= Q_VOLATILE,
                "__far" | "_far" => s.q |= Q_FAR,
                "__near" | "_near" => s.q |= Q_NEAR,
                "__io" | "_io" => s.q |= Q_IO,
                "__direct" => s.q |= Q_DIRECT,
                "__interrupt" | "_interrupt" => s.interrupt = true,
                "__nosavereg" => s.nosavereg = true,
                "__inline" => s.inline = true,
                "signed" => signed = Some(true),
                "unsigned" => signed = Some(false),
                "short" => nshort += 1,
                "long" => nlong += 1,
                "void" => basic = Some("void"),
                "char" => basic = Some("char"),
                "int" => basic = Some("int"),
                "float" => basic = Some("float"),
                "double" => basic = Some("double"),
                "struct" | "union" => {
                    self.i += 1;
                    let k = if &*t.text == "struct" { TagKind::Struct } else { TagKind::Union };
                    s.ty = Some(self.struct_spec(k));
                    seen_any = true;
                    continue;
                }
                "enum" => {
                    self.i += 1;
                    s.ty = Some(self.enum_spec());
                    seen_any = true;
                    continue;
                }
                name => {
                    if s.ty.is_none() && basic.is_none() && signed.is_none() && nshort == 0 && nlong == 0 {
                        if let Some(Sym::Typedef(ty)) = self.lookup(name) {
                            s.ty = Some(ty);
                            self.i += 1;
                            seen_any = true;
                            continue;
                        }
                    }
                    break;
                }
            }
            seen_any = true;
            self.i += 1;
        }
        s.bare = !seen_any;
        if s.ty.is_none() {
            let b = match basic {
                Some("void") => Base::Void,
                Some("float") => Base::Float,
                Some("double") => {
                    if nlong > 0 {
                        Base::LDouble
                    } else {
                        Base::Double
                    }
                }
                Some("char") => match signed {
                    Some(true) => Base::SChar,
                    Some(false) => Base::UChar,
                    None => {
                        if self.o.uchar {
                            Base::UChar
                        } else {
                            Base::SChar
                        }
                    }
                },
                _ => {
                    let sg = signed.unwrap_or(true);
                    if nshort > 0 {
                        if sg { Base::Short } else { Base::UShort }
                    } else if nlong > 0 {
                        if sg { Base::Long } else { Base::ULong }
                    } else if sg {
                        Base::Int
                    } else {
                        Base::UInt
                    }
                }
            };
            s.ty = Some(Ty::base(b));
            if basic == Some("char") && signed.is_none() {
                s.ty.as_mut().unwrap().q |= Q_PLAIN;
            }
            // remember that plain char/int were written (for bitfields)
            if basic == Some("int") && signed.is_none() && nshort == 0 && nlong == 0 {
                s.ty.as_mut().unwrap().tdef = Some(Rc::from("$plainint"));
            }
        }
        // qualifiers (and memory qualifiers) apply to the base type
        let q = s.q & (Q_CONST | Q_VOLATILE | Q_FAR | Q_NEAR | Q_IO | Q_DIRECT);
        if let Some(t) = s.ty.as_mut() {
            t.q |= q;
        }
        s
    }

    fn struct_spec(&mut self, kind: TagKind) -> Ty {
        let name = self.ident();
        let tag: TagRef = if self.is("{") {
            // definition: in current scope
            let existing = name.as_ref().and_then(|n| self.scopes.last().unwrap().tags.get(n).cloned());
            match existing {
                Some(t) if !t.borrow().complete => t,
                _ => self.new_tag(name.clone(), kind),
            }
        } else if let Some(n) = &name {
            if self.is(";") {
                // forward declaration in this scope
                match self.scopes.last().unwrap().tags.get(n).cloned() {
                    Some(t) => t,
                    None => self.new_tag(name.clone(), kind),
                }
            } else {
                match self.lookup_tag(n) {
                    Some(t) => t,
                    None => self.new_tag(name.clone(), kind),
                }
            }
        } else {
            self.err("tag name or `{' expected");
            self.new_tag(None, kind)
        };
        if self.eat("{") {
            let mut members: Vec<Member> = Vec::new();
            let mut off: u32 = 0;
            let mut align: u32 = 1;
            let mut size: u32 = 0;
            // bitfield state: (unit offset, unit size, bits used)
            let mut bf: Option<(u32, u32, u32)> = None;
            while !self.is("}") && !self.at_end() {
                let specs = self.decl_specs();
                let base = specs.ty.clone().unwrap_or_else(Ty::int);
                loop {
                    let (mname, mut mty, _) = if self.is(":") {
                        (None, base.clone(), vec![])
                    } else {
                        self.declarator(base.clone(), specs.q)
                    };
                    let width = if self.eat(":") { Some(self.const_expr() as u32) } else { None };
                    let ma = mty.align(&self.o.model);
                    let msz = mty.size(&self.o.model);
                    if let Some(w) = width {
                        let plain_int = mty.tdef.as_deref() == Some("$plainint");
                        if plain_int && self.o.ubit {
                            mty = Ty::base(Base::UInt).with_q(Q_PLAIN | (mty.q & (Q_CONST | Q_VOLATILE)));
                        } else if plain_int {
                            mty.tdef = None;
                        }
                        let usz = msz.max(1);
                        if w == 0 {
                            bf = None;
                            if kind == TagKind::Struct {
                                off = round_up(off, usz);
                            }
                            if !self.eat(",") {
                                break;
                            }
                            continue;
                        }
                        // the field goes at the current bit position unless it
                        // would cross a boundary of its own type's size
                        let ub = usz * 8;
                        let mut pos = match bf {
                            Some((_, _, p)) if kind == TagKind::Struct => p,
                            _ if kind == TagKind::Struct => off * 8,
                            _ => 0,
                        };
                        if pos / ub != (pos + w - 1) / ub {
                            pos = round_up(pos, ub);
                        }
                        let uoff = (pos / ub) * usz;
                        let ubits = pos - uoff * 8;
                        bf = Some((uoff, usz, pos + w));
                        if kind == TagKind::Struct {
                            off = (pos + w + 7) / 8;
                        }
                        size = size.max(uoff + usz).max((pos + w + 7) / 8);
                        if kind == TagKind::Struct {
                            size = size.min(round_up((pos + w + 7) / 8, 1)).max((pos + w + 7) / 8);
                        }
                        align = align.max(ma);
                        // an unnamed field is kept (for the debug records), named ""
                        members.push(Member { name: mname.unwrap_or_default(), ty: mty, offset: uoff, bits: Some((ubits, w)) });
                    } else {
                        bf = None;
                        if mty.tdef.as_deref() == Some("$plainint") {
                            mty.tdef = None;
                        }
                        let mo = if kind == TagKind::Struct { round_up(off, ma) } else { 0 };
                        if kind == TagKind::Struct {
                            off = mo + msz;
                        }
                        size = size.max(mo + msz);
                        align = align.max(ma);
                        if let Some(n) = mname {
                            members.push(Member { name: n, ty: mty, offset: mo, bits: None });
                        }
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(";");
            }
            self.expect("}");
            let mut tb = tag.borrow_mut();
            tb.members = members;
            tb.size = round_up(size, align);
            tb.align = align;
            tb.complete = true;
        }
        Ty { kind: TyKind::Tag(tag), q: 0, tdef: None }
    }

    fn new_tag(&mut self, name: Option<Rc<str>>, kind: TagKind) -> TagRef {
        self.tag_id += 1;
        let t = Rc::new(RefCell::new(Tag {
            name: name.clone(),
            kind,
            members: vec![],
            size: 0,
            align: 1,
            complete: false,
            enumerators: vec![],
            dbg: None,
            id: self.tag_id,
            line: self.line(),
        }));
        if let Some(n) = name {
            self.scopes.last_mut().unwrap().tags.insert(n, t.clone());
        }
        self.unit.tags.push(t.clone());
        if self.scopes.len() == 1 {
            self.unit.decls.push(DeclEv::Tag(t.clone()));
        }
        t
    }

    fn enum_spec(&mut self) -> Ty {
        let name = self.ident();
        let tag = match &name {
            Some(n) if !self.is("{") => self.lookup_tag(n).unwrap_or_else(|| self.new_tag(name.clone(), TagKind::Enum)),
            _ => self.new_tag(name.clone(), TagKind::Enum),
        };
        if self.eat("{") {
            let mut v: i64 = 0;
            let ety = Ty::int();
            let mut list = vec![];
            while !self.is("}") && !self.at_end() {
                let n = match self.ident() {
                    Some(n) => n,
                    None => {
                        self.err("identifier expected");
                        break;
                    }
                };
                if self.eat("=") {
                    v = self.const_expr();
                }
                list.push((n.clone(), v));
                self.scopes.last_mut().unwrap().syms.insert(n, Sym::EnumConst(v, ety.clone()));
                v += 1;
                if !self.eat(",") {
                    break;
                }
            }
            self.expect("}");
            let mut tb = tag.borrow_mut();
            tb.enumerators = list;
            tb.complete = true;
            tb.size = 2;
            tb.align = 2;
        }
        Ty { kind: TyKind::Tag(tag), q: 0, tdef: None }
    }

    // ---- declarators ----
    /// Returns (name, type, parameter list if this is a function declarator).
    fn declarator(&mut self, base: Ty, spec_q: u8) -> (Option<Rc<str>>, Ty, Vec<(Option<Rc<str>>, Ty, u32)>) {
        // Collect the declarator as a list of type constructors applied
        // inside-out.
        enum D {
            Ptr(u8),
            Arr(Option<u32>),
            Func(Vec<(Option<Rc<str>>, Ty, u32)>, bool, bool),
        }
        fn parse_d(p: &mut Parser, out: &mut Vec<D>, name: &mut Option<Rc<str>>) {
            // pointers
            let mut ptrs: Vec<u8> = vec![];
            let mut pending_q: u8 = 0;
            loop {
                if p.eat("*") {
                    ptrs.push(pending_q);
                    pending_q = 0;
                    continue;
                }
                if p.is("const") {
                    p.i += 1;
                    if let Some(l) = ptrs.last_mut() {
                        *l |= Q_CONST;
                    }
                    continue;
                }
                if p.is("volatile") {
                    p.i += 1;
                    if let Some(l) = ptrs.last_mut() {
                        *l |= Q_VOLATILE;
                    }
                    continue;
                }
                // memory qualifiers before '*' qualify the pointee
                let mq = if p.is("__far") || p.is("_far") {
                    Q_FAR
                } else if p.is("__near") || p.is("_near") {
                    Q_NEAR
                } else if p.is("__io") {
                    Q_IO
                } else if p.is("__direct") {
                    Q_DIRECT
                } else {
                    0
                };
                if mq != 0 {
                    p.i += 1;
                    pending_q |= mq;
                    continue;
                }
                break;
            }
            // direct declarator
            let mut inner: Vec<D> = vec![];
            if p.is("(") && {
                // grouping parens vs function params
                let n = p.peek_at(1);
                match n {
                    Some(t) => t.is("*") || t.is("(") || t.is("__far") || t.is("__near") || (t.kind == TK::Ident && !is_type_kw(&t.text) && !p.is_typedef_name(&t.text)),
                    None => false,
                }
            } {
                p.i += 1;
                parse_d(p, &mut inner, name);
                p.expect(")");
            } else if !p.at_end() && p.peek().kind == TK::Ident && !is_type_kw(&p.peek().text) {
                *name = p.ident();
            }
            // suffixes
            let mut suf: Vec<D> = vec![];
            loop {
                if p.eat("[") {
                    let n = if p.is("]") { None } else { Some(p.const_expr() as u32) };
                    p.expect("]");
                    suf.push(D::Arr(n));
                } else if p.is("(") {
                    p.i += 1;
                    let (params, variadic, proto) = p.param_list();
                    suf.push(D::Func(params, variadic, proto));
                } else {
                    break;
                }
            }
            // order: inner first (outermost binding), then suffixes, then pointers
            out.extend(inner);
            out.extend(suf);
            if pending_q != 0 && !ptrs.is_empty() && std::env::var_os("NOPTRFARQ").is_none() {
                // a memory qualifier after the last '*' qualifies that pointer
                // object itself (`T *const __far a[]`: a far array of pointers)
                if let Some(q) = ptrs.last_mut() {
                    *q |= pending_q | 0x40;
                }
                pending_q = 0;
            }
            for q in ptrs.into_iter().rev() {
                out.push(D::Ptr(q));
            }
            if pending_q != 0 {
                // qualifier after last '*' or without '*': applies to object
                out.push(D::Ptr(pending_q | 0x80));
            }
        }
        let mut ds: Vec<D> = vec![];
        let mut name = None;
        parse_d(self, &mut ds, &mut name);
        // apply in reverse: last in list binds tightest to base
        let mut ty = base;
        let mut pnames = vec![];
        let mut obj_q = 0u8;
        for d in ds.into_iter().rev() {
            match d {
                D::Ptr(q) if q & 0x80 != 0 => {
                    obj_q |= q & 0x7f;
                }
                D::Ptr(q) => {
                    // memory qualifiers written before '*' qualify the pointee
                    let mut pointee = ty;
                    pointee.q |= obj_q;
                    obj_q = 0;
                    let _ = q;
                    let own = if q & 0x40 != 0 { q & (Q_CONST | Q_VOLATILE | Q_FAR | Q_NEAR | Q_IO | Q_DIRECT) } else { q & (Q_CONST | Q_VOLATILE) };
                    ty = Ty { kind: TyKind::Ptr(Box::new(pointee)), q: own, tdef: None };
                    // Fujitsu: a memory qualifier after '*' qualifies the pointer object
                }
                D::Arr(n) => {
                    ty = Ty { kind: TyKind::Array(Box::new(ty), n), q: 0, tdef: None };
                }
                D::Func(params, variadic, proto) => {
                    let ptys: Vec<Ty> = params.iter().map(|p| p.1.clone()).collect();
                    pnames = params;
                    ty = Ty {
                        kind: TyKind::Func(Rc::new(FuncTy {
                            ret: ty,
                            params: ptys,
                            proto,
                            variadic,
                            interrupt: false,
                            far: false,
                            nosavereg: false,
                        })),
                        q: 0,
                        tdef: None,
                    };
                }
            }
        }
        let _ = obj_q;
        // an array lives where its elements do
        if let TyKind::Array(..) = ty.kind {
            let mut e = &ty;
            while let TyKind::Array(x, _) = &e.kind {
                e = x;
            }
            let mq = e.q & (Q_FAR | Q_NEAR | Q_IO | Q_DIRECT);
            ty.q |= mq;
        }
        let _ = spec_q;
        (name, ty, pnames)
    }

    fn param_list(&mut self) -> (Vec<(Option<Rc<str>>, Ty, u32)>, bool, bool) {
        let mut v = vec![];
        let mut variadic = false;
        if self.eat(")") {
            return (v, false, false);
        }
        if self.is("void") && self.peek_at(1).map(|t| t.is(")")).unwrap_or(false) {
            self.i += 2;
            return (v, false, true);
        }
        // (a typedef name for void alone: no parameters too)
        if self.peek_at(1).map(|t| t.is(")")).unwrap_or(false) && std::env::var("NOTDVOID").is_err() {
            let t = self.peek().text.clone();
            if let Some(Sym::Typedef(ty)) = self.lookup(&t) {
                if ty.is_void() && ty.q == 0 {
                    self.i += 2;
                    return (v, false, true);
                }
            }
        }
        // K&R identifier list
        if !self.starts_decl() && !self.is("...") {
            while let Some(n) = self.ident() {
                v.push((Some(n), Ty::int(), self.line()));
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")");
            return (v, false, false);
        }
        loop {
            if self.eat("...") {
                variadic = true;
                break;
            }
            let line = self.line();
            let specs = self.decl_specs();
            let base = specs.ty.clone().unwrap_or_else(Ty::int);
            let (n, mut t, _) = self.declarator(base, specs.q);
            if t.tdef.as_deref() == Some("$plainint") {
                t.tdef = None;
            }
            t = adjust_param(t);
            v.push((n, t, line));
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")");
        // (a lone unnamed void through a typedef: no parameters, as (void)
        // (NOTDVOID; ext MXenZen T_void))
        if !variadic && v.len() == 1 && v[0].0.is_none() && matches!(v[0].1.as_base(), Some(Base::Void)) && std::env::var("NOTDVOID").is_err() {
            v.clear();
        }
        (v, variadic, true)
    }

    // ---- functions ----
    fn function_def(&mut self, name: Rc<str>, mut ty: Ty, storage: Storage, pnames: Vec<(Option<Rc<str>>, Ty, u32)>, line: u32, file: u32) {
        // K&R parameter declarations
        let mut pnames = pnames;
        let knr = ty.func().map(|f| !f.proto).unwrap_or(false) && !pnames.is_empty();
        if knr {
            while self.starts_decl() {
                let specs = self.decl_specs();
                let base = specs.ty.clone().unwrap_or_else(Ty::int);
                loop {
                    let (n, t, _) = self.declarator(base.clone(), specs.q);
                    if let Some(n) = n {
                        for p in pnames.iter_mut() {
                            if p.0.as_ref() == Some(&n) {
                                p.1 = adjust_param(t.clone());
                            }
                        }
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(";");
            }
            if let TyKind::Func(f) = &ty.kind {
                let nf = FuncTy {
                    ret: f.ret.clone(),
                    params: pnames.iter().map(|p| p.1.clone()).collect(),
                    proto: false,
                    variadic: f.variadic,
                    interrupt: f.interrupt,
                    far: f.far,
                    nosavereg: f.nosavereg,
                };
                ty = Ty { kind: TyKind::Func(Rc::new(nf)), q: ty.q, tdef: None };
            }
        }
        // (a function defined as `strlen`: of the library's type, returning
        // an unsigned int, whatever it is declared to return (NOSTRLENRET;
        // ext system.c strlen: `return(-1)` is `MOVW A, #65535`, its symbol
        // type 6; gold u80 b1-b5: no other library name does it))
        if &*name == "strlen" && self.o.lib && std::env::var("NOSTRLENRET").is_err() && ty.func().map_or(false, |f| f.ret.is_integer() && f.ret.size(&Default::default()) == 2) {
            let f = ty.func().unwrap();
            let nf = FuncTy { ret: Ty::base(Base::UInt), params: f.params.clone(), proto: f.proto, variadic: f.variadic, interrupt: f.interrupt, far: f.far, nosavereg: f.nosavereg };
            ty = Ty { kind: TyKind::Func(Rc::new(nf)), q: ty.q, tdef: None };
        }
        let v = self.declare_global(name, ty.clone(), storage, line, file);
        {
            let mut vb = v.borrow_mut();
            vb.defined = true;
            if storage == Storage::Static {
                vb.storage = Storage::Static;
            }
            // keep the definition's type (parameter names/proto)
            vb.ty = ty.clone();
        }
        let f = ty.func().unwrap().clone();
        self.cur_ret = Some(f.ret.clone());
        self.locals.clear();
        self.params.clear();
        self.scopes.push(Scope { syms: HashMap::new(), tags: HashMap::new() });
        for (n, t, pl) in pnames.iter() {
            let n = n.clone().unwrap_or_else(|| Rc::from(""));
            let pv = self.new_var(n.clone(), t.clone(), Storage::Auto, false, *pl, file);
            pv.borrow_mut().param = true;
            self.params.push(pv.clone());
            if !n.is_empty() {
                self.scopes.last_mut().unwrap().syms.insert(n, Sym::Var(pv));
            }
        }
        let open_line = self.line();
        self.expect("{");
        let body = self.block_body();
        let close_line = self.line();
        self.expect("}");
        self.scopes.pop();
        // (a goto to a label the function does not have: an error at its
        // closing brace, as FCC907S (NOE4016C))
        if std::env::var("NOE4016C").is_err() {
            fn labels(s: &Stmt, gotos: &mut Vec<Rc<str>>, defs: &mut Vec<Rc<str>>) {
                match s {
                    Stmt::Goto(n, _) => gotos.push(n.clone()),
                    Stmt::Label(n, _) => defs.push(n.clone()),
                    Stmt::Block(v, ..) => v.iter().for_each(|x| labels(x, gotos, defs)),
                    Stmt::If(_, a, b, _) => {
                        labels(a, gotos, defs);
                        if let Some(b) = b { labels(b, gotos, defs); }
                    }
                    Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => labels(b, gotos, defs),
                    _ => {}
                }
            }
            let (mut gotos, mut defs) = (Vec::new(), Vec::new());
            labels(&body, &mut gotos, &mut defs);
            let mut told: Vec<Rc<str>> = Vec::new();
            for g in gotos {
                if !defs.contains(&g) && !told.contains(&g) {
                    let f = self.files.get(self.file() as usize).cloned().unwrap_or_default();
                    eprintln!("*** {}({}) E4016C: undefined label `{}' is used as destination", f, close_line, g);
                    self.unit.errors += 1;
                    told.push(g);
                }
            }
        }
        let func = Func {
            var: v,
            params: std::mem::take(&mut self.params),
            locals: std::mem::take(&mut self.locals),
            body,
            line,
            open_line,
            close_line,
            file,
        };
        self.unit.items.push(TopItem::Func(func));
        let pend = std::mem::take(&mut self.pending_items);
        self.unit.items.extend(pend);
        self.cur_ret = None;
    }

    /// Parses declarations and statements up to (not including) `}`.
    fn block_body(&mut self) -> Stmt {
        let mut stmts = vec![];
        while !self.is("}") && !self.at_end() {
            if self.is("#pragma") {
                let line = self.line();
                self.pragma(false);
                if let Some(TopItem::Asm(s, _)) = self.pending_items.last() {
                    let s = s.clone();
                    self.pending_items.pop();
                    stmts.push(Stmt::Asm(s, line));
                }
                continue;
            }
            if self.starts_decl() && !self.is_label_ahead() {
                self.local_decl(&mut stmts);
            } else {
                stmts.push(self.stmt());
            }
        }
        Stmt::Block(stmts, self.line(), 0)
    }

    fn is_label_ahead(&self) -> bool {
        self.peek().kind == TK::Ident && self.peek_at(1).map(|t| t.is(":")).unwrap_or(false) && !is_type_kw(&self.peek().text) && !self.peek().is("default")
    }

    fn local_decl(&mut self, stmts: &mut Vec<Stmt>) {
        let specs = self.decl_specs();
        let base = specs.ty.clone().unwrap_or_else(Ty::int);
        if self.eat(";") {
            return;
        }
        loop {
            let line = self.line();
            let file = self.file();
            let (name, mut ty, _) = self.declarator(base.clone(), specs.q);
            if ty.tdef.as_deref() == Some("$plainint") {
                ty.tdef = None;
            }
            let name = match name {
                Some(n) => n,
                None => {
                    self.err("identifier expected");
                    self.skip_to(";");
                    return;
                }
            };
            let st = specs.storage.unwrap_or(Storage::Auto);
            if st == Storage::Typedef {
                let mut t = ty.clone();
                t.tdef = Some(name.clone());
                self.unit.typedefs.push((name.clone(), ty.clone()));
                self.unit.decls.push(DeclEv::Typedef(name.clone(), ty.clone()));
                self.scopes.last_mut().unwrap().syms.insert(name, Sym::Typedef(t));
            } else if st == Storage::Extern || ty.is_func() {
                let v = self.declare_global(name.clone(), ty, Storage::Extern, line, file);
                self.scopes.last_mut().unwrap().syms.insert(name, Sym::Var(v));
            } else {
                let ty = if st == Storage::Static { self.model_space(ty) } else { ty };
                let v = self.new_var(name.clone(), ty.clone(), st, false, line, file);
                self.scopes.last_mut().unwrap().syms.insert(name.clone(), Sym::Var(v.clone()));
                if st == Storage::Static {
                    v.borrow_mut().defined = true;
                    self.locals.push(v.clone());
                    if self.eat("=") {
                        let init = self.initializer(&ty);
                        self.check_const_init(&v, &init);
                        self.fix_array_size(&v, &init);
                        let mut vb = v.borrow_mut();
                        vb.init = Some(init);
                        vb.has_init = true;
                    }
                    self.pending_items.push(TopItem::Var(v.clone()));
                    stmts.push(Stmt::Decl(v, line));
                } else {
                    self.locals.push(v.clone());
                    if self.eat("=") {
                        let init = self.initializer(&ty);
                        if !matches!(init, Init::Expr(_)) {
                            self.check_const_init(&v, &init);
                        }
                        self.fix_array_size(&v, &init);
                        // (a scalar's initializer: an assignment after the
                        // declaration, so the optimizer sees its store; the
                        // corpus has none, and left as an initializer the
                        // store went to a frame slot the register
                        // allocation never gave it (NODECLASG))
                        let scalar = matches!(&init, Init::Expr(_)) && (ty.is_integer() || ty.is_ptr() || ty.is_float());
                        if scalar && std::env::var("NODECLASG").is_err() {
                            let Init::Expr(e) = init else { unreachable!() };
                            v.borrow_mut().has_init = true;
                            stmts.push(Stmt::Decl(v.clone(), line));
                            let lv = self.mk(ExprKind::Var(v.clone()), ty.clone(), line);
                            let r = self.convert(e, &ty);
                            let a = self.mk(ExprKind::Assign(None, Box::new(lv), Box::new(r)), ty.unqual(), line);
                            stmts.push(Stmt::Expr(a));
                            if !self.eat(",") {
                                break;
                            }
                            continue;
                        }
                        v.borrow_mut().init = Some(init);
                        v.borrow_mut().has_init = true;
                    }
                    stmts.push(Stmt::Decl(v, line));
                }
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect(";");
    }

    fn initializer(&mut self, ty: &Ty) -> Init {
        // (a byte array's string in braces: the string itself)
        if self.is("{") && self.peek_at(1).map_or(false, |t| t.kind == TK::Str) && matches!(&ty.kind, TyKind::Array(e, _) if e.size(&self.o.model) == 1) {
            self.i += 1;
            let s = self.string_lit_bytes();
            self.eat(",");
            self.expect("}");
            return Init::Str(s);
        }
        if self.is("{") {
            self.i += 1;
            let mut list = vec![];
            let (elem, n_members): (Option<Ty>, Vec<Ty>) = match &ty.kind {
                TyKind::Array(e, _) => (Some((**e).clone()), vec![]),
                TyKind::Tag(t) => (None, t.borrow().members.iter().filter(|m| !m.name.is_empty()).map(|m| m.ty.clone()).collect()),
                _ => (Some(ty.clone()), vec![]),
            };
            let mut k = 0;
            while !self.is("}") && !self.at_end() {
                let et = match &elem {
                    Some(e) => e.clone(),
                    None => n_members.get(k).cloned().unwrap_or_else(Ty::int),
                };
                list.push(self.initializer(&et));
                k += 1;
                if !self.eat(",") {
                    break;
                }
            }
            self.expect("}");
            return Init::List(list);
        }
        if !self.at_end() && self.peek().kind == TK::Str {
            if let TyKind::Array(e, _) = &ty.kind {
                if e.size(&self.o.model) == 1 {
                    let s = self.string_lit_bytes();
                    return Init::Str(s);
                }
            }
        }
        let e = self.assign_expr();
        let e = self.convert(e, ty);
        Init::Expr(e)
    }

    // ---- statements ----
    fn stmt(&mut self) -> Stmt {
        let line = self.line();
        if self.is("#pragma") {
            self.pragma(false);
            if let Some(TopItem::Asm(s, _)) = self.pending_items.last() {
                let s = s.clone();
                self.pending_items.pop();
                return Stmt::Asm(s, line);
            }
            return Stmt::Empty(line);
        }
        if self.is_label_ahead() {
            let n = self.ident().unwrap();
            self.expect(":");
            return Stmt::Block(vec![Stmt::Label(n, line), self.stmt()], line, line);
        }
        let t = self.peek().clone();
        if t.kind == TK::Ident {
            match &*t.text {
                "if" => {
                    self.i += 1;
                    self.expect("(");
                    let c = self.expr();
                    let c = self.to_cond(c);
                    self.expect(")");
                    let a = self.stmt();
                    let b = if self.eat("else") { Some(Box::new(self.stmt())) } else { None };
                    return Stmt::If(c, Box::new(a), b, line);
                }
                "while" => {
                    self.i += 1;
                    self.expect("(");
                    let c = self.expr();
                    let c = self.to_cond(c);
                    let cl = self.line();
                    self.expect(")");
                    self.loop_depth += 1;
                    let b = self.stmt();
                    self.loop_depth -= 1;
                    // (NOFORIFEND, as for a for)
                    let bend = if std::env::var("NOFORIFEND").is_err() && open_tail(&b) { self.line() } else { self.prev_line() };
                    return Stmt::While(c, Box::new(b), line, cl, bend);
                }
                "do" => {
                    self.i += 1;
                    self.loop_depth += 1;
                    let b = self.stmt();
                    self.loop_depth -= 1;
                    let wl = self.line();
                    self.expect("while");
                    self.expect("(");
                    let c = self.expr();
                    let c = self.to_cond(c);
                    self.expect(")");
                    self.expect(";");
                    return Stmt::DoWhile(Box::new(b), c, line, wl);
                }
                "for" => {
                    self.i += 1;
                    self.expect("(");
                    let a = if self.is(";") { None } else { Some(self.expr()) };
                    self.expect(";");
                    let b = if self.is(";") { None } else { let c = self.expr(); Some(self.to_cond(c)) };
                    self.expect(";");
                    let cl0 = self.line();
                    let c = if self.is(")") { None } else { Some(self.expr()) };
                    // (the step's line: the closing parenthesis's, as the
                    // original marks it (NOFORCPLINE; gold u32 r.c a, the
                    // step and `)` on lines of their own))
                    let cl = if std::env::var("NOFORCPLINE").is_err() { self.line() } else { cl0 };
                    self.expect(")");
                    self.loop_depth += 1;
                    let s = self.stmt();
                    self.loop_depth -= 1;
                    // (a body an if without an else: the next token read for one, its
                    // line the end's (NOFORIFEND; gold probe w7 b2, b3, b5))
                    let bend = if std::env::var("NOFORIFEND").is_err() && open_tail(&s) { self.line() } else { self.prev_line() };
                    return Stmt::For(a, b, c, Box::new(s), line, cl, bend);
                }
                "switch" => {
                    self.i += 1;
                    self.expect("(");
                    let c = self.expr();
                    let c = self.promote(c);
                    self.expect(")");
                    let s = self.stmt();
                    return Stmt::Switch(c, Box::new(s), line);
                }
                "case" => {
                    self.i += 1;
                    let v = self.const_expr();
                    self.expect(":");
                    let s = self.stmt();
                    return Stmt::Block(vec![Stmt::Case(v, line), s], u32::MAX, 0);
                }
                "default" => {
                    self.i += 1;
                    self.expect(":");
                    let s = self.stmt();
                    return Stmt::Block(vec![Stmt::Default(line), s], u32::MAX, 0);
                }
                "break" => {
                    self.i += 1;
                    self.expect(";");
                    return Stmt::Break(line);
                }
                "continue" => {
                    self.i += 1;
                    self.expect(";");
                    return Stmt::Continue(line);
                }
                "return" => {
                    self.i += 1;
                    if self.eat(";") {
                        return Stmt::Return(None, line);
                    }
                    let e = self.expr();
                    let rt = self.cur_ret.clone().unwrap_or_else(Ty::int);
                    let e = self.convert(e, &rt);
                    self.expect(";");
                    return Stmt::Return(Some(e), line);
                }
                "goto" => {
                    self.i += 1;
                    let n = self.ident().unwrap_or_else(|| Rc::from(""));
                    self.expect(";");
                    return Stmt::Goto(n, line);
                }
                _ => {}
            }
        }
        let start = self.line();
        if self.eat("{") {
            self.scopes.push(Scope { syms: HashMap::new(), tags: HashMap::new() });
            let b = self.block_body();
            let end = self.line();
            self.expect("}");
            self.scopes.pop();
            if let Stmt::Block(v, _, _) = b {
                return Stmt::Block(v, end, start);
            }
            return b;
        }
        if self.eat(";") {
            // (a written empty statement: flagged, its line kept in a block)
            return Stmt::Empty(line | crate::ast::EMPTY_STMT);
        }
        let mut e = self.expr();
        // (an assignment over several lines: the statement's first line
        // (NOSTLINE; ext sdo.c proceedSDO, gold probe ml))
        if matches!(e.kind, ExprKind::Assign(..)) && e.line > line && line != 0 && std::env::var_os("NOSTLINE").is_none() {
            e.line = line;
        }
        self.expect(";");
        let rd = self.line();
        for v in std::mem::take(&mut self.pending_impl) {
            v.borrow_mut().implicit_read = rd;
        }
        Stmt::Expr(e)
    }

    // ---- expressions ----
    fn mk(&self, kind: ExprKind, ty: Ty, line: u32) -> Expr {
        Expr { kind, ty, line }
    }

    pub fn expr(&mut self) -> Expr {
        let mut e = self.assign_expr();
        while self.eat(",") {
            let r = self.assign_expr();
            let ty = r.ty.clone();
            let line = e.line;
            e = self.mk(ExprKind::Comma(Box::new(e), Box::new(r)), ty, line);
        }
        e
    }

    fn const_expr(&mut self) -> i64 {
        let e = self.cond_expr();
        match fold(&e) {
            Some(v) => v,
            None => {
                self.err("constant expression required");
                0
            }
        }
    }

    fn assign_expr(&mut self) -> Expr {
        let l = self.cond_expr();
        let op = if self.at_end() { None } else {
            match &*self.peek().text {
                "=" => Some(None),
                "+=" => Some(Some(BinOp::Add)),
                "-=" => Some(Some(BinOp::Sub)),
                "*=" => Some(Some(BinOp::Mul)),
                "/=" => Some(Some(BinOp::Div)),
                "%=" => Some(Some(BinOp::Mod)),
                "<<=" => Some(Some(BinOp::Shl)),
                ">>=" => Some(Some(BinOp::Shr)),
                "&=" => Some(Some(BinOp::And)),
                "|=" => Some(Some(BinOp::Or)),
                "^=" => Some(Some(BinOp::Xor)),
                _ => None,
            }
        };
        let op = match op {
            Some(o) if self.peek().kind == TK::Punct => o,
            _ => return l,
        };
        let line = self.line();
        self.i += 1;
        let r = self.assign_expr();
        let lt = l.ty.clone();
        // (a byte stored from a byte widened to a word, `*pu = (int)a`:
        // the byte converted at once (NOBWBFOLD; wrong code before: the
        // signed byte loaded with MOVX, so the assignment's unsigned byte
        // value in `m = *pu = (int)a` kept the sign's high byte, every
        // level; narrowgen n21715, gold probe zz_m1 f, g at -O 0))
        let r = if op.is_none() && std::env::var_os("NOBWBFOLD").is_none() && lt.is_integer() && !lt.is_ptr() && lt.size(&self.o.model) == 1 {
            match r.kind {
                // (the word kept, the byte read as the stored type: gold
                // keeps the word in RW0, r955 kernel `t = kind = (int)uv`)
                ExprKind::Cast(y, f) if y.ty.is_integer() && !y.ty.is_ptr() && y.ty.size(&self.o.model) == 1 && r.ty.is_integer() && r.ty.size(&self.o.model) == 2 => {
                    let inner = self.convert(*y, &lt);
                    Expr { kind: ExprKind::Cast(Box::new(inner), f), ..r }
                }
                _ => r,
            }
        } else { r };
        let r = match op {
            None => self.convert(r, &lt),
            Some(BinOp::Shl) | Some(BinOp::Shr) => self.promote(r),
            Some(o) => {
                if lt.is_ptr() && (o == BinOp::Add || o == BinOp::Sub) {
                    // (a far pointer: stepped as a long, the step widened as
                    // in p + i (NOFPCOMP))
                    let r = if lt.is_far_ptr(&self.o.model) && std::env::var("NOFPCOMP").is_err() {
                        let r = self.promote(r);
                        let it = if r.ty.is_signed() { Ty::base(Base::Long) } else { Ty::base(Base::ULong) };
                        self.convert(r, &it)
                    } else {
                        self.convert(r, &Ty::int())
                    };
                    self.scale(r, &lt)
                } else {
                    // operand converted to the common type of l and r (a
                    // char promoted to int before it is widened to long
                    // (NOCHARL2))
                    let ct = self.common_type(&self.promote_ty(&lt), &self.promote_ty(&r.ty));
                    let r = if ct.size(&self.o.model) == 4 && ct.is_integer() && r.ty.is_integer() && r.ty.size(&self.o.model) == 1 && std::env::var_os("NOCHARL2").is_none() { self.promote(r) } else { r };
                    self.convert(r, &ct)
                }
            }
        };
        self.mark_assigned(&l);
        self.mk(ExprKind::Assign(op, Box::new(l), Box::new(r)), lt.unqual(), line)
    }

    fn mark_assigned(&self, _l: &Expr) {}

    fn scale(&self, r: Expr, pty: &Ty) -> Expr {
        let sz = pty.pointee().map(|t| t.size(&self.o.model)).unwrap_or(1);
        if sz == 1 {
            return r;
        }
        let line = r.line;
        // far pointer arithmetic scales in unsigned long (MULUL)
        let ty = if r.ty.size(&self.o.model) == 4 { Ty::base(Base::ULong) } else { r.ty.clone() };
        let r = fold_expr(r);
        if let ExprKind::Const(k) = r.kind {
            return self.mk(ExprKind::Const(k * sz as i64), r.ty.clone(), line);
        }
        // marked: a long index from a signed int scaled by 2 is shifted as a word
        let mut cty = ty.clone();
        if matches!(&r.kind, ExprKind::Cast(x, _) if x.ty.is_signed()) {
            cty.tdef = Some("$scale".into());
        } else if ty.size(&self.o.model) == 4 {
            cty.tdef = Some("$scalu".into());
        }
        let c = self.mk(ExprKind::Const(sz as i64), cty, line);
        self.mk(ExprKind::Bin(BinOp::Mul, Box::new(r), Box::new(c)), ty, line)
    }

    fn cond_expr(&mut self) -> Expr {
        let c = self.bin_expr(0);
        if self.is("?") {
            let line = self.line();
            self.i += 1;
            let c = self.to_cond(c);
            let a = self.expr();
            self.expect(":");
            let b = self.cond_expr();
            let a = self.decay(a);
            let b = self.decay(b);
            let ty = if a.ty.is_arith() && b.ty.is_arith() {
                self.common_type(&self.promote_ty(&a.ty), &self.promote_ty(&b.ty))
            } else if a.ty.is_ptr() {
                a.ty.clone()
            } else if b.ty.is_ptr() {
                b.ty.clone()
            } else {
                a.ty.clone()
            };
            // (-O 0, far data: an int 0 arm of a pointer ?: widened as
            // unsigned (NOCNULLZ; gold probe farform2 f5))
            let znull = |p: &Self, x: &Expr| p.o.o0_null && p.o.model.far_data && ty.is_ptr() && x.ty.is_integer() && matches!(x.kind, ExprKind::Const(0)) && std::env::var("NOCNULLZ").is_err();
            let zb = znull(self, &b);
            let a = if ty.is_arith() { self.convert(a, &ty) } else { a };
            let b = if zb {
                let k = self.mk(ExprKind::Const(0), Ty::base(Base::UInt), line);
                self.mk(ExprKind::Cast(Box::new(k), true), ty.clone(), line)
            } else if ty.is_arith() || ty.is_ptr() { self.convert(b, &ty) } else { b };
            // (a constant condition choosing between constants: the chosen
            // one (NOCONDFOLD; rtl far-cond-add-crash))
            if let (ExprKind::Const(k), ExprKind::Const(_), ExprKind::Const(_), true) = (&c.kind, &a.kind, &b.kind, std::env::var("NOCONDFOLD").is_err()) {
                let mut r = if *k != 0 { a } else { b };
                r.ty = ty;
                return r;
            }
            // (or between anything: no branch, no label (NOCONDFOLD2; gold
            // probes w3a a2, w4a c4, c5, w4b))
            if let (ExprKind::Const(k), true) = (&c.kind, std::env::var("NOCONDFOLD2").is_err()) {
                let mut r = if *k != 0 { a } else { b };
                if ty.is_ptr() && !r.ty.is_ptr() {
                    r = self.convert(r, &ty);
                }
                r.ty = ty;
                return r;
            }
            let e = self.mk(ExprKind::Cond(Box::new(c), Box::new(a), Box::new(b)), ty, line);
            return crate::codegen::fold_float(&e).unwrap_or(e);
        }
        c
    }

    fn bin_prec(s: &str) -> Option<(u8, BinOp)> {
        Some(match s {
            "||" => (1, BinOp::LOr),
            "&&" => (2, BinOp::LAnd),
            "|" => (3, BinOp::Or),
            "^" => (4, BinOp::Xor),
            "&" => (5, BinOp::And),
            "==" => (6, BinOp::Eq),
            "!=" => (6, BinOp::Ne),
            "<" => (7, BinOp::Lt),
            ">" => (7, BinOp::Gt),
            "<=" => (7, BinOp::Le),
            ">=" => (7, BinOp::Ge),
            "<<" => (8, BinOp::Shl),
            ">>" => (8, BinOp::Shr),
            "+" => (9, BinOp::Add),
            "-" => (9, BinOp::Sub),
            "*" => (10, BinOp::Mul),
            "/" => (10, BinOp::Div),
            "%" => (10, BinOp::Mod),
            _ => return None,
        })
    }

    fn bin_expr(&mut self, min: u8) -> Expr {
        let mut l = self.unary_expr();
        loop {
            if self.at_end() || self.peek().kind != TK::Punct {
                break;
            }
            let (p, op) = match Self::bin_prec(&self.peek().text) {
                Some((p, op)) if p > min => (p, op),
                _ => break,
            };
            let line = self.line();
            self.i += 1;
            let r = self.bin_expr(p);
            l = self.binary(op, l, r, line);
        }
        l
    }

    pub fn binary(&mut self, op: BinOp, l: Expr, r: Expr, line: u32) -> Expr {
        let l = self.decay(l);
        let r = self.decay(r);
        use BinOp::*;
        match op {
            LAnd | LOr => {
                let l = self.to_cond(l);
                let r = self.to_cond(r);
                self.mk(ExprKind::Bin(op, Box::new(l), Box::new(r)), Ty::int(), line)
            }
            Add | Sub if l.ty.is_ptr() || r.ty.is_ptr() => {
                if op == Sub && l.ty.is_ptr() && r.ty.is_ptr() {
                    let sz = l.ty.pointee().map(|t| t.size(&self.o.model)).unwrap_or(1);
                    // (far pointers: a long difference (NOFPDIFF; gold rb_far pd2))
                    let dt = if (l.ty.is_far_ptr(&self.o.model) || r.ty.is_far_ptr(&self.o.model)) && std::env::var("NOFPDIFF").is_err() { Ty::base(Base::Long) } else { Ty::int() };
                    let d = self.mk(ExprKind::Bin(Sub, Box::new(l), Box::new(r)), dt.clone(), line);
                    if sz == 1 {
                        return d;
                    }
                    let c = self.mk(ExprKind::Const(sz as i64), dt.clone(), line);
                    return self.mk(ExprKind::Bin(Div, Box::new(d), Box::new(c)), dt, line);
                }
                let (p, i, swapped) = if l.ty.is_ptr() { (l, r, false) } else { (r, l, true) };
                let pty = p.ty.clone();
                let i = self.promote(i);
                let i = if p.ty.is_far_ptr(&self.o.model) {
                    let it = if i.ty.is_signed() { Ty::base(Base::Long) } else { Ty::base(Base::ULong) };
                    self.convert(i, &it)
                } else {
                    self.convert(i, &Ty::int())
                };
                let i = self.scale(i, &pty);
                if op == Add && !swapped && self.o.gaddr {
                    if let Some(e) = self.ga_index(&p, &i, &pty, line) {
                        return e;
                    }
                }
                if op == Add && !swapped && pty.pointee().map(|t| t.size(&self.o.model)) == Some(1) && !pty.is_far_ptr(&self.o.model) {
                    // (s.m[x + k], the member's address `&s + d`: x + (&s +
                    // (d + k)) the same (NOMEMKFOLD; gold probes p8 q6 e3,
                    // e6, e8, q2 b2, b6; rx8 9.55 af.c rds_group_0; not `x - k`: rx8 9.55
                    // tuner.c tuner_am_show))
                    if let ExprKind::Bin(Add, q, d) = &p.kind {
                        if let (ExprKind::Addr(av), ExprKind::Const(d0), None) = (&q.kind, &d.kind, std::env::var_os("NOMEMKFOLD")) {
                            let static_var = matches!(&av.kind, ExprKind::Var(v) if { let vb = v.borrow(); vb.global || vb.storage == Storage::Static });
                            if let (true, ExprKind::Bin(Add, x, c)) = (static_var, &i.kind) {
                                if let ExprKind::Const(k) = c.kind {
                                    // (-O 0: the member's offset left a displacement,
                                    // (x + (&s + k)) + d (NOMEMKFOLD0))
                                    if self.o.o0_memarr && std::env::var_os("NOMEMKFOLD0").is_none() {
                                        let kc = self.mk(ExprKind::Const(k), Ty::int(), line);
                                        let sym = self.mk(ExprKind::Bin(Add, q.clone(), Box::new(kc)), pty.clone(), line);
                                        let s1 = self.mk(ExprKind::Bin(Add, x.clone(), Box::new(sym)), pty.clone(), line);
                                        let dc = self.mk(ExprKind::Const(*d0), Ty::int(), line);
                                        return self.mk(ExprKind::Bin(Add, Box::new(s1), Box::new(dc)), pty, line);
                                    }
                                    let kc = self.mk(ExprKind::Const(*d0 + k), Ty::int(), line);
                                    let sym = self.mk(ExprKind::Bin(Add, q.clone(), Box::new(kc)), pty.clone(), line);
                                    return self.mk(ExprKind::Bin(Add, x.clone(), Box::new(sym)), pty, line);
                                }
                            }
                        }
                    }
                    // (-O 0, s.m[x + k] with s static, its address `&s.m`: x +
                    // (&s.m + k), the member's offset left a displacement
                    // (NOMEMKFOLD0; gold probes p8 q6 e3, e6, e8 at -O 0; rx8
                    // 9.55 af.c rds_group_0))
                    if self.o.o0_memarr && std::env::var_os("NOMEMKFOLD0").is_none() {
                        if let ExprKind::Addr(av) = &p.kind {
                            let mut y: &Expr = av;
                            let mut total = 0i64;
                            while let ExprKind::Member(bb, _, o2, None) = &y.kind { total += *o2 as i64; y = bb; }
                            let static_var = !std::ptr::eq(y, &**av) && total > 0 && matches!(&y.kind, ExprKind::Var(v) if { let vb = v.borrow(); vb.global || vb.storage == Storage::Static });
                            if let (true, ExprKind::Bin(Add, x, c)) = (static_var, &i.kind) {
                                if let ExprKind::Const(k) = c.kind {
                                    let root = self.mk(ExprKind::Addr(Box::new(y.clone())), pty.clone(), line);
                                    let kc = self.mk(ExprKind::Const(k), Ty::int(), line);
                                    let sym = self.mk(ExprKind::Bin(Add, Box::new(root), Box::new(kc)), pty.clone(), line);
                                    let s1 = self.mk(ExprKind::Bin(Add, x.clone(), Box::new(sym)), pty.clone(), line);
                                    let dc = self.mk(ExprKind::Const(total), Ty::int(), line);
                                    return self.mk(ExprKind::Bin(Add, Box::new(s1), Box::new(dc)), pty, line);
                                }
                            }
                        }
                    }
                    // sym[x + k] -> x + (&sym + k): the constant joins the symbol
                    if let ExprKind::Addr(av) = &p.kind {
                        let static_var = matches!(&av.kind, ExprKind::Var(v) if { let vb = v.borrow(); vb.global || vb.storage == Storage::Static });
                        // (an unsigned word's sum under its conversion to int
                        // too (NOUKFOLD; gold probe ki; ext tcp_client_demo.c
                        // tcpc_demo_send `net_buf[20 + i]`))
                        let ik = match &i.kind {
                            ExprKind::Cast(y, true) if std::env::var_os("NOUKFOLD").is_none() && y.ty.is_integer() && !y.ty.is_signed() && y.ty.size(&self.o.model) == 2 && matches!(&y.kind, ExprKind::Bin(Add, _, c) if matches!(c.kind, ExprKind::Const(_))) => {
                                let ExprKind::Bin(_, x, c) = &y.kind else { unreachable!() };
                                let xi = self.convert((**x).clone(), &Ty::int());
                                self.mk(ExprKind::Bin(Add, Box::new(xi), c.clone()), i.ty.clone(), line)
                            }
                            _ => i.clone(),
                        };
                        if static_var {
                            if let ExprKind::Bin(bop @ Add, x, c) = &ik.kind {
                                if let ExprKind::Const(k) = c.kind {
                                    let k = if *bop == Sub { -k } else { k };
                                    let kc = self.mk(ExprKind::Const(k), Ty::int(), line);
                                    let sym = self.mk(ExprKind::Bin(Add, Box::new(p.clone()), Box::new(kc)), pty.clone(), line);
                                    return self.mk(ExprKind::Bin(Add, x.clone(), Box::new(sym)), pty, line);
                                }
                            }
                        }
                    }
                }
                // a member array of sym[x][y] indexed by a variable: the
                // element's address with the symbol added last
                let p = if op == Add && !swapped && const_of_expr(&i).is_none() { self.sym_last_in(p) } else { p };
                if op == Add && !swapped {
                    // p + 0 -> p;  (q + c) + i -> (q + i) + c
                    if let ExprKind::Const(0) = i.kind {
                        return p;
                    }
                    if let (ExprKind::Const(k), ExprKind::Bin(Add, q, c)) = (&i.kind, &p.kind) {
                        if let ExprKind::Const(c0) = c.kind {
                            let c = self.mk(ExprKind::Const(c0 + k), c.ty.clone(), line);
                            return self.mk(ExprKind::Bin(Add, q.clone(), Box::new(c)), pty, line);
                        }
                    }
                    if !matches!(i.kind, ExprKind::Const(_)) {
                        // (&sym + e) + i -> &sym + (e + i): the symbol is added last
                        if let ExprKind::Bin(Add, q, e1) = &p.kind {
                            let sym = gsym_addr(q, self.o.o0_memarr);
                            if sym && !matches!(e1.kind, ExprKind::Const(_)) && !e1.ty.is_ptr() && pty.pointee().map_or(false, |t| t.is_scalar()) {
                                let mut ity = i.ty.clone();
                                ity.q |= Q_ROWSUM;
                                let sum = self.mk(ExprKind::Bin(Add, e1.clone(), Box::new(i)), ity, line);
                                return self.mk(ExprKind::Bin(Add, q.clone(), Box::new(sum)), pty, line);
                            }
                        }
                        // (near pointer variable + e) + i -> p + (e + i): the
                        // offsets summed in order, the pointer added last
                        // (NOPNROWSUM; ext PakUart, gold probe pa q1/q2/q7)
                        if let ExprKind::Bin(Add, q, e1) = &p.kind {
                            let pv = matches!(&q.kind, ExprKind::Var(_)) && q.ty.is_ptr() && !q.ty.is_far_ptr(&self.o.model);
                            if pv && const_of_expr(e1).is_none() && !e1.ty.is_ptr() && pty.pointee().map_or(false, |t| t.is_scalar()) && std::env::var_os("NOPNROWSUM").is_none() {
                                let mut ity = i.ty.clone();
                                ity.q |= Q_ROWSUM;
                                let sum = self.mk(ExprKind::Bin(Add, e1.clone(), Box::new(i)), ity, line);
                                return self.mk(ExprKind::Bin(Add, q.clone(), Box::new(sum)), pty, line);
                            }
                        }
                        // (far pointer variable + e) + i -> p + (i + e): the
                        // column first, the pointer added last (NOPROWSUM)
                        if let ExprKind::Bin(Add, q, e1) = &p.kind {
                            let pv = matches!(&q.kind, ExprKind::Var(_)) && q.ty.is_far_ptr(&self.o.model);
                            if pv && const_of_expr(e1).is_none() && !e1.ty.is_ptr() && pty.pointee().map_or(false, |t| t.is_scalar()) && std::env::var_os("NOPROWSUM").is_none() {
                                let mut ity = i.ty.clone();
                                ity.q |= Q_ROWSUM;
                                let sum = self.mk(ExprKind::Bin(Add, Box::new(i), e1.clone()), ity, line);
                                return self.mk(ExprKind::Bin(Add, q.clone(), Box::new(sum)), pty, line);
                            }
                        }
                        if let ExprKind::Bin(Add, q, c) = &p.kind {
                            if let ExprKind::Const(_) = c.kind {
                                let inner = self.mk(ExprKind::Bin(Add, q.clone(), Box::new(i)), pty.clone(), line);
                                return self.mk(ExprKind::Bin(Add, Box::new(inner), c.clone()), pty, line);
                            }
                        }
                    }
                }
                if swapped {
                    self.mk(ExprKind::Bin(op, Box::new(i), Box::new(p)), pty, line)
                } else {
                    self.mk(ExprKind::Bin(op, Box::new(p), Box::new(i)), pty, line)
                }
            }
            Shl | Shr => {
                let l = self.promote(l);
                let r = self.promote(r);
                let ty = l.ty.clone();
                let e = self.mk(ExprKind::Bin(op, Box::new(l), Box::new(r)), ty, line);
                fold_expr(e)
            }
            Lt | Gt | Le | Ge | Eq | Ne => {
                let (l, r) = if l.ty.is_arith() && r.ty.is_arith() {
                    let ct = self.common_type(&self.promote_ty(&l.ty), &self.promote_ty(&r.ty));
                    // (a char promoted to int before it is widened to long (NOCHARL2))
                    let (l, r) = if ct.size(&self.o.model) == 4 && ct.is_integer() && std::env::var_os("NOCHARL2").is_none() {
                        let p = |g: &Self, x: Expr| if x.ty.is_integer() && x.ty.size(&g.o.model) == 1 { g.promote(x) } else { x };
                        (p(self, l), p(self, r))
                    } else {
                        (l, r)
                    };
                    (self.convert(l, &ct), self.convert(r, &ct))
                } else if l.ty.is_ptr() && !r.ty.is_ptr() {
                    let t = l.ty.clone();
                    (l, self.convert(r, &t))
                } else if r.ty.is_ptr() && !l.ty.is_ptr() {
                    let t = r.ty.clone();
                    (self.convert(l, &t), r)
                } else if l.ty.is_ptr() && r.ty.is_ptr() && l.ty.is_far_ptr(&self.o.model) != r.ty.is_far_ptr(&self.o.model) && std::env::var_os("NOFARNULL").is_none() && [&l, &r].iter().any(|x| matches!(x.kind, ExprKind::Const(0))) {
                    // (a far pointer against `(void *)0`: the null made far
                    // as a near pointer is (NOFARNULL))
                    if l.ty.is_far_ptr(&self.o.model) {
                        let t = l.ty.clone();
                        (l, self.convert(r, &t))
                    } else {
                        let t = r.ty.clone();
                        (self.convert(l, &t), r)
                    }
                } else if self.o.o0_null && l.ty.is_ptr() && r.ty.is_ptr() {
                    // (-O 0: `p == (void *)0`: the null loaded, then compared
                    // with the pointer (NONULLCMP; gold probe nullc, rtl
                    // fputc); `p == 0` is a test of p)
                    let wrap = |g: &mut Self, x: Expr| -> Expr {
                        if matches!(x.kind, ExprKind::Const(0)) {
                            let (t, ln) = (x.ty.unqual(), x.line);
                            g.mk(ExprKind::Cast(Box::new(x), true), t, ln)
                        } else {
                            x
                        }
                    };
                    let l = wrap(self, l);
                    (l, wrap(self, r))
                } else {
                    (l, r)
                };
                let e = self.mk(ExprKind::Bin(op, Box::new(l), Box::new(r)), Ty::int(), line);
                fold_expr(e)
            }
            _ => {
                let ct = self.common_type(&self.promote_ty(&l.ty), &self.promote_ty(&r.ty));
                // a char is promoted to int before it is widened to long
                let (l, r) = if ct.size(&self.o.model) == 4 && ct.is_integer() {
                    let l = if l.ty.is_integer() && l.ty.size(&self.o.model) == 1 { self.promote(l) } else { l };
                    let r = if r.ty.is_integer() && r.ty.size(&self.o.model) == 1 { self.promote(r) } else { r };
                    (l, r)
                } else {
                    (l, r)
                };
                let l = self.convert(l, &ct);
                let r = self.convert(r, &ct);
                // (x / 1: x (NODIV1; ext global.c msDelay))
                if op == Div && ct.is_integer() && const_of_expr(&r) == Some(1) && std::env::var_os("NODIV1").is_none() {
                    return l;
                }
                // (unsigned x / 2^k: x >> k; x % 2^k: x & (2^k - 1)
                // (NOUDIV2; gold probe misc1, rtl bsearch))
                if matches!(op, Div | Mod) && ct.is_integer() && !ct.is_signed() && std::env::var_os("NOUDIV2").is_none() {
                    if let Some(k) = const_of_expr(&r).filter(|&k| k > 1 && k & (k - 1) == 0) {
                        let (nop, nk) = if op == Div { (Shr, k.trailing_zeros() as i64) } else { (And, k - 1) };
                        let rk = self.mk(ExprKind::Const(nk), if op == Div { Ty::int() } else { ct.clone() }, line);
                        return fold_expr(self.mk(ExprKind::Bin(nop, Box::new(l), Box::new(rk)), ct, line));
                    }
                }
                // k + x: made as x + k (NOKADD)
                let (l, r) = if matches!(op, Add | And | Or | Xor) && const_of_expr(&l).is_some() && const_of_expr(&r).is_none() && ct.is_integer() && std::env::var_os("NOKADD").is_none() { (r, l) } else { (l, r) };
                // (an unsigned byte & 0xff: the byte (NOUBFF; ext sdo.c
                // proceedSDO, gold probe af m1-m4))
                if op == And && ct.is_integer() && ct.size(&self.o.model) == 2 && const_of_expr(&r) == Some(0xff) && std::env::var_os("NOUBFF").is_none() {
                    if let ExprKind::Cast(x, _) = &l.kind {
                        if x.ty.is_integer() && !x.ty.is_signed() && x.ty.size(&self.o.model) == 1 {
                            return l;
                        }
                    }
                }
                // (x + k1) + k2: x + (k1 + k2), so for | & ^ (NOKREASSOC; ext
                // tcp.c `blen + MIN_TCP_HLEN + 1`)
                if let (ExprKind::Bin(op2, x, k1), Some(k2)) = (&l.kind, const_of_expr(&r)) {
                    if *op2 == op && matches!(op, Add | And | Or | Xor) && ct.is_integer() && [&l.ty, &x.ty].iter().all(|t| t.is_integer() && t.size(&self.o.model) == ct.size(&self.o.model) && t.is_signed() == ct.is_signed()) && matches!(k1.kind, ExprKind::Const(_)) && std::env::var_os("NOKREASSOC").is_none() {
                        let k = fold_expr(self.mk(ExprKind::Bin(op, k1.clone(), Box::new(r.clone())), ct.clone(), line));
                        if const_of_expr(&k).is_some() {
                            let _ = k2;
                            return self.mk(ExprKind::Bin(op, x.clone(), Box::new(k)), ct, line);
                        }
                    }
                }
                // (x +- k1) +- k2: x +- (k1 -+ k2), the first operator kept
                // (NOKADDSUB; rtl tolower `c - 'A' + 'a'`, gold probe misc0)
                if let (ExprKind::Bin(op2, x, k1), Some(_)) = (&l.kind, const_of_expr(&r)) {
                    if matches!(op, Add | Sub) && matches!(op2, Add | Sub) && (op == Sub || *op2 == Sub) && ct.is_integer() && [&l.ty, &x.ty].iter().all(|t| t.is_integer() && t.size(&self.o.model) == ct.size(&self.o.model) && t.is_signed() == ct.is_signed()) && matches!(k1.kind, ExprKind::Const(_)) && std::env::var_os("NOKADDSUB").is_none() {
                        let kop = if op == *op2 { Add } else { Sub };
                        let k = fold_expr(self.mk(ExprKind::Bin(kop, k1.clone(), Box::new(r.clone())), ct.clone(), line));
                        if const_of_expr(&k).is_some() {
                            return self.mk(ExprKind::Bin(*op2, x.clone(), Box::new(k)), ct, line);
                        }
                    }
                }
                let e = self.mk(ExprKind::Bin(op, Box::new(l), Box::new(r)), ct, line);
                fold_expr(e)
            }
        }
    }

    fn unary_expr(&mut self) -> Expr {
        let line = self.line();
        if self.at_end() {
            self.err("unexpected end of input");
            return self.mk(ExprKind::Const(0), Ty::int(), line);
        }
        let t = self.peek().clone();
        if t.kind == TK::Punct {
            match &*t.text {
                "++" | "--" => {
                    self.i += 1;
                    let e = self.unary_expr();
                    let ty = e.ty.unqual();
                    return self.mk(ExprKind::IncDec(&*t.text == "++", true, Box::new(e)), ty, line);
                }
                "&" => {
                    self.i += 1;
                    self.in_addr = true;
                    let e = self.cast_expr();
                    self.in_addr = false;
                    return self.addr_of(e, line);
                }
                "*" => {
                    self.i += 1;
                    let e = self.cast_expr();
                    return self.deref(e, line);
                }
                "-" | "+" | "~" | "!" => {
                    self.i += 1;
                    let e = self.cast_expr();
                    let e = self.decay(e);
                    if &*t.text == "!" {
                        let e = self.to_cond(e);
                        return fold_expr(self.mk(ExprKind::Un(UnOp::LNot, Box::new(e)), Ty::int(), line));
                    }
                    let e = self.promote(e);
                    let ty = e.ty.clone();
                    let op = match &*t.text {
                        "-" => UnOp::Neg,
                        "+" => UnOp::Plus,
                        _ => UnOp::Not,
                    };
                    if op == UnOp::Plus {
                        return e;
                    }
                    return fold_expr(self.mk(ExprKind::Un(op, Box::new(e)), ty, line));
                }
                "(" => {
                    // cast?
                    if let Some(n) = self.peek_at(1) {
                        if n.kind == TK::Ident && (is_type_kw(&n.text) || self.is_typedef_name(&n.text)) {
                            return self.cast_expr();
                        }
                    }
                }
                _ => {}
            }
        }
        if t.is("sizeof") {
            self.i += 1;
            let ty = if self.is("(") && self.peek_at(1).map(|n| n.kind == TK::Ident && (is_type_kw(&n.text) || self.is_typedef_name(&n.text))).unwrap_or(false) {
                self.i += 1;
                let t = self.type_name();
                self.expect(")");
                t
            } else {
                let e = self.unary_expr();
                e.ty.clone()
            };
            let sz = ty.size(&self.o.model);
            return self.mk(ExprKind::Const(sz as i64), Ty::base(Base::UInt), line);
        }
        let e = self.postfix_expr();
        e
    }

    fn type_name(&mut self) -> Ty {
        let specs = self.decl_specs();
        let base = specs.ty.clone().unwrap_or_else(Ty::int);
        let (_, mut t, _) = self.declarator(base, specs.q);
        if t.tdef.as_deref() == Some("$plainint") {
            t.tdef = None;
        }
        t
    }

    fn cast_expr(&mut self) -> Expr {
        if self.is("(") {
            if let Some(n) = self.peek_at(1) {
                if n.kind == TK::Ident && (is_type_kw(&n.text) || self.is_typedef_name(&n.text)) {
                    let line = self.line();
                    self.i += 1;
                    let ty = self.type_name();
                    self.expect(")");
                    let e = self.cast_expr();
                    let e = self.decay(e);
                    if ty.is_void() {
                        return self.mk(ExprKind::Cast(Box::new(e), false), ty, line);
                    }
                    // (-O 0: a signed int constant made a far pointer kept a
                    // conversion (NOFPKSIGN; gold probe fp g1, g5))
                    if self.o.o0_fpk && matches!(e.kind, ExprKind::Const(k) if k > 255 && k <= 32767) && e.ty.is_integer() && e.ty.is_signed() && e.ty.size(&self.o.model) == 2 && ty.is_ptr() && ty.is_far_ptr(&self.o.model) {
                        return self.mk(ExprKind::Cast(Box::new(e), false), ty.unqual(), line);
                    }
                    // (-O 0: a near pointer constant made an int kept a
                    // conversion (NOKPTRINT; gold probe p8 qfb e7; corpus
                    // 9.67 candrv.c isr_v11))
                    if self.o.o0_kpint && matches!(e.kind, ExprKind::Const(_)) && e.ty.is_ptr() && !e.ty.is_far_ptr(&self.o.model) && ty.is_integer() && ty.size(&self.o.model) == 2 {
                        return self.mk(ExprKind::Cast(Box::new(e), false), ty.unqual(), line);
                    }
                    if crate::codegen::fid_cast(&ty, &e, &self.o.model) {
                        return e;
                    }
                    let uk = match e.kind { ExprKind::Const(k) if ty.is_ptr() && e.ty.is_integer() && !e.ty.is_signed() && e.ty.size(&self.o.model) == ty.size(&self.o.model) => Some(k), _ => None };
                    let c = self.mk(ExprKind::Cast(Box::new(e), false), ty.unqual(), line);
                    let c = fold_expr(c);
                    if let (Some(k), ExprKind::Const(k2)) = (uk, &c.kind) {
                        if *k2 == k { UPTRK.with(|m| m.borrow_mut().insert((c.line, k))); }
                    }
                    return c;
                }
            }
        }
        self.unary_expr()
    }

    fn postfix_expr(&mut self) -> Expr {
        let mut e = self.primary();
        loop {
            let line = self.line();
            if self.eat("[") {
                let idx = self.expr();
                self.expect("]");
                // (a non-constant index into a row of an aggregate element
                // selected by a variable index, `gb[i][j]`: noted by line
                // with the row's variables (NOAGGROWBRA))
                if e.ty.is_array() && const_of_expr(&idx).is_none() {
                    agg_row_note(&e, line);
                }
                let (a, b) = (self.decay(e), self.decay(idx));
                let sum = if a.ty.is_ptr() { self.binary(BinOp::Add, a, b, line) } else { self.binary(BinOp::Add, b, a, line) };
                e = self.deref(sum, line);
            } else if self.is("(") {
                self.i += 1;
                let mut args = vec![];
                if !self.is(")") {
                    loop {
                        args.push(self.assign_expr());
                        if !self.eat(",") {
                            break;
                        }
                    }
                }
                self.expect(")");
                e = self.call(e, args, line);
            } else if self.is(".") || self.is("->") {
                let arrow = self.is("->");
                self.i += 1;
                let name = self.ident().unwrap_or_else(|| Rc::from(""));
                let base = if arrow {
                    let p = self.decay(e);
                    self.deref(p, line)
                } else {
                    // (a member of an aggregate element selected by a
                    // variable index, `gs[i].m` (NOAGGROWBRA))
                    agg_row_note(&e, line);
                    e
                };
                e = self.member(base, &name, line);
            } else if self.is("++") || self.is("--") {
                let inc = self.is("++");
                self.i += 1;
                let ty = e.ty.unqual();
                e = self.mk(ExprKind::IncDec(inc, false, Box::new(e)), ty, line);
            } else {
                break;
            }
        }
        e
    }

    fn member(&mut self, base: Expr, name: &str, line: u32) -> Expr {
        let tag = match base.ty.tag() {
            Some(t) => t.clone(),
            None => {
                self.err("struct or union required");
                return base;
            }
        };
        let tb = tag.borrow();
        for m in tb.members.iter() {
            if &*m.name == name {
                let mut ty = m.ty.clone();
                ty.q |= base.ty.q & (Q_CONST | Q_VOLATILE | Q_FAR | Q_IO | Q_DIRECT | Q_NEAR);
                let (off, bits) = (m.offset, m.bits);
                drop(tb);
                return self.mk(ExprKind::Member(Box::new(base), Rc::from(name), off, bits), ty, line);
            }
        }
        drop(tb);
        self.err(&format!("undefined member `{}'", name));
        base
    }

    fn call(&mut self, f: Expr, args: Vec<Expr>, line: u32) -> Expr {
        let f = self.decay(f);
        let fty = match f.ty.func() {
            Some(ft) => ft.clone(),
            None => {
                self.err("function required");
                return f;
            }
        };
        let mut cargs = vec![];
        for (k, a) in args.into_iter().enumerate() {
            let a = self.decay_top(a);
            if fty.proto && k < fty.params.len() {
                let pt = fty.params[k].clone();
                cargs.push(self.convert(a, &pt));
            } else {
                // default argument promotions
                let a = self.promote(a);
                let a = if a.ty.as_base() == Some(Base::Float) { self.convert(a, &Ty::base(Base::Double)) } else { a };
                cargs.push(a);
            }
        }
        let rt = fty.ret.clone();
        self.mk(ExprKind::Call(Box::new(f), cargs), rt.unqual(), line)
    }

    fn primary(&mut self) -> Expr {
        let line = self.line();
        let t = self.peek().clone();
        match t.kind {
            TK::Number => {
                self.i += 1;
                return self.number(&t.text, line);
            }
            TK::Char => {
                self.i += 1;
                let v = crate::lex::char_value(&t.text);
                // char constants: value of the char as int (UCHAR default)
                let v = if t.text.len() <= 4 || !t.text.starts_with('L') {
                    let raw = v;
                    if !self.o.uchar && raw < 0x100 && raw >= 0x80 { raw - 0x100 } else { raw }
                } else {
                    v
                };
                return self.mk(ExprKind::Const(v), Ty::int(), line);
            }
            TK::Str => {
                let s = self.string_lit_bytes();
                let id = self.unit.strings.len() as u32;
                let n = s.len() as u32 + 1;
                if self.unit.strings.is_empty() {
                    self.unit.str_ord.0 = self.ord;
                }
                self.unit.str_ord.1 = self.ord;
                self.unit.str_ords.push(self.ord);
                self.unit.strings.push(s);
                let cty = Ty::base(if self.o.uchar { Base::UChar } else { Base::SChar });
                return self.mk(ExprKind::Str(id), Ty { kind: TyKind::Array(Box::new(cty), Some(n)), q: 0, tdef: None }, line);
            }
            TK::Ident => {
                self.i += 1;
                match self.lookup(&t.text) {
                    Some(Sym::Var(v)) => {
                        v.borrow_mut().referenced = true;
                        REF_COUNT.with(|m| *m.borrow_mut().entry(Rc::as_ptr(&v) as usize).or_insert(0) += 1);
                        let ty = v.borrow().ty.clone();
                        // (not as the operand of `&`)
                        let in_addr = std::mem::take(&mut self.in_addr);
                        if self.o.fold_const && !in_addr && (v.borrow().global || v.borrow().storage == Storage::Static) && !ty.is_func() && ty.is_integer() && ty.q & crate::ast::Q_CONST != 0 && ty.q & (crate::ast::Q_VOLATILE | crate::ast::Q_IO) == 0 {
                            if let Some(Init::Expr(e)) = &v.borrow().init {
                                if let Some(k) = const_of_expr(e) {
                                    let bits = 8 * ty.size(&self.o.model) as u32;
                                    let k = if bits >= 64 { k } else if ty.is_signed() { (k << (64 - bits)) >> (64 - bits) } else { k & ((1i64 << bits) - 1) };
                                    let mut cty = ty.clone();
                                    cty.q &= !crate::ast::Q_CONST;
                                    return self.mk(ExprKind::Const(k), cty, line);
                                }
                            }
                        }
                        // (a floating one too (NOFCONSTFOLD; ext appLED.c
                        // getNoteFrequency, gold probe sc))
                        if self.o.fold_const && !in_addr && std::env::var("NOFCONSTFOLD").is_err() && (v.borrow().global || v.borrow().storage == Storage::Static) && ty.is_float() && ty.q & crate::ast::Q_CONST != 0 && ty.q & (crate::ast::Q_VOLATILE | crate::ast::Q_IO) == 0 {
                            let f = match &v.borrow().init {
                                Some(Init::Expr(e)) => {
                                    let mut x = e;
                                    while let ExprKind::Cast(y, _) = &x.kind { x = y; }
                                    match &x.kind {
                                        ExprKind::FConst(f) => Some(*f),
                                        ExprKind::Const(k) if !x.ty.is_float() => Some(*k as f64),
                                        _ => None,
                                    }
                                }
                                _ => None,
                            };
                            if let Some(f) = f {
                                let f = if ty.size(&self.o.model) == 4 { f as f32 as f64 } else { f };
                                let mut cty = ty.clone();
                                cty.q &= !crate::ast::Q_CONST;
                                return self.mk(ExprKind::FConst(f), cty, line);
                            }
                        }
                        return self.mk(ExprKind::Var(v), ty, line);
                    }
                    Some(Sym::EnumConst(val, ty)) => {
                        return self.mk(ExprKind::Const(val), ty, line);
                    }
                    Some(Sym::Typedef(_)) => {
                        self.err("unexpected type name");
                        return self.mk(ExprKind::Const(0), Ty::int(), line);
                    }
                    None => {
                        // builtins
                        if t.text.starts_with("__") && self.is("(") {
                            let name = t.text.to_string();
                            self.i += 1;
                            // __asm("text"): the text as it is (NOASMSTR; ext
                            // bootloader.c)
                            if name == "__asm" && !self.at_end() && self.peek().kind == TK::Str && std::env::var_os("NOASMSTR").is_none() {
                                let b = self.string_lit_bytes();
                                self.expect(")");
                                let txt: String = b.iter().map(|&c| c as char).collect();
                                return self.mk(ExprKind::Builtin(format!("__asm\u{0}{}", txt), vec![]), Ty::base(Base::Void), line);
                            }
                            let mut args = vec![];
                            if !self.is(")") {
                                loop {
                                    let a = self.assign_expr();
                                    args.push(self.decay(a));
                                    if !self.eat(",") {
                                        break;
                                    }
                                }
                            }
                            self.expect(")");
                            return self.mk(ExprKind::Builtin(name, args), Ty::base(Base::Void), line);
                        }
                        if self.is("(") {
                            // implicit declaration: extern int f()
                            let fty = Ty {
                                kind: TyKind::Func(Rc::new(FuncTy {
                                    ret: Ty::int(),
                                    params: vec![],
                                    proto: false,
                                    variadic: false,
                                    interrupt: false,
                                    far: false,
                                    nosavereg: false,
                                })),
                                q: 0,
                                tdef: None,
                            };
                            let file = self.file();
                            let v = self.declare_global(t.text.clone(), fty.clone(), Storage::Extern, line, file);
                            v.borrow_mut().referenced = true;
                            v.borrow_mut().implicit = true;
                            self.pending_impl.push(v.clone());
                            return self.mk(ExprKind::Var(v), fty, line);
                        }
                        self.err(&format!("undefined symbol `{}'", t.text));
                        return self.mk(ExprKind::Const(0), Ty::int(), line);
                    }
                }
            }
            _ => {}
        }
        if self.eat("(") {
            let e = self.expr();
            self.expect(")");
            return e;
        }
        self.err(&format!("syntax error near `{}'", t.text));
        self.i += 1;
        self.mk(ExprKind::Const(0), Ty::int(), line)
    }

    fn string_lit_bytes(&mut self) -> Vec<u8> {
        let mut s = vec![];
        while !self.at_end() && self.peek().kind == TK::Str {
            let txt = self.peek().text.clone();
            let body = txt.trim_start_matches('L');
            s.extend(crate::lex::unescape(&body[1..body.len() - 1]));
            self.i += 1;
        }
        s
    }

    fn number(&mut self, s: &str, line: u32) -> Expr {
        let lower = s.to_ascii_lowercase();
        let is_hex = lower.starts_with("0x");
        if !is_hex && (lower.contains('.') || lower.contains('e')) {
            let fl = lower.ends_with('f') || self.o.fconst && !lower.ends_with('l');
            let body = lower.trim_end_matches(|c| c == 'f' || c == 'l');
            // (a float literal holds its single value: promoted to double,
            // that value (gold probe c02_misc: 0.1f is 3FB99999A0000000))
            let v: f64 = if fl && std::env::var("NOFLIT32").is_err() { body.parse::<f32>().map(|x| x as f64).unwrap_or(0.0) } else { body.parse().unwrap_or(0.0) };
            let ty = Ty::base(if fl { Base::Float } else { Base::Double });
            return self.mk(ExprKind::FConst(v), ty, line);
        }
        let v = crate::pp::parse_int(s).unwrap_or_else(|| {
            self.err("invalid integer constant");
            0
        });
        let uns = lower.contains('u');
        let lng = lower.contains('l');
        let dec = !lower.starts_with('0') || lower == "0";
        let b = if lng {
            if uns || (!dec && v > 0x7fff_ffff) || v > 0x7fff_ffff { if uns || !dec { Base::ULong } else { Base::Long } } else { Base::Long }
        } else if uns {
            if v <= 0xffff { Base::UInt } else { Base::ULong }
        } else if v <= 0x7fff {
            Base::Int
        } else if !dec && v <= 0xffff {
            Base::UInt
        } else if v <= 0x7fff_ffff {
            Base::Long
        } else {
            Base::ULong
        };
        self.mk(ExprKind::Const(v as i64), Ty::base(b), line)
    }

    // ---- conversions ----
    /// A value decayed as a whole (an argument or a value assigned):
    /// -O 0, a variable row of a global's member array, `&g.m + x`, made
    /// `(&g + x) + offset`, the offset added last, apart (NOROWTOP; ext
    /// Uart.c GetPak_Uart memmove(program.Pack_IN_[ch], ...), gold probe rw
    /// r1, r2, r4); in a subscript or a sum the offset is the symbol's
    pub fn decay_top(&self, e: Expr) -> Expr {
        if self.o.o0_memarr && std::env::var_os("NOROWTOP").is_none() {
            if let (TyKind::Array(el, _), ExprKind::Deref(inner)) = (&e.ty.kind, &e.kind) {
                if el.is_scalar() && e.ty.q & (Q_FAR | Q_IO | Q_DIRECT | Q_NEAR) == 0 {
                    if let ExprKind::Bin(BinOp::Add, q, x) = &inner.kind {
                        if let (ExprKind::Addr(m), None) = (&q.kind, const_of_expr(x)) {
                            let mut y: &Expr = m;
                            let mut total = 0i64;
                            while let ExprKind::Member(bb, _, o2, None) = &y.kind {
                                total += *o2 as i64;
                                y = bb;
                            }
                            if !std::ptr::eq(y, &**m) && total > 0 && matches!(&y.kind, ExprKind::Var(v) if v.borrow().global) {
                                let ty = Ty::ptr((**el).clone());
                                let line = e.line;
                                let base = self.mk(ExprKind::Addr(Box::new(y.clone())), ty.clone(), line);
                                let s = self.mk(ExprKind::Bin(BinOp::Add, Box::new(base), x.clone()), ty.clone(), line);
                                let c = self.mk(ExprKind::Const(total), Ty::int(), line);
                                return self.mk(ExprKind::Bin(BinOp::Add, Box::new(s), Box::new(c)), ty, line);
                            }
                        }
                    }
                }
            }
        }
        self.decay(e)
    }

    pub fn decay(&self, e: Expr) -> Expr {
        match &e.ty.kind {
            TyKind::Array(el, _) => {
                let mut pt = el.clone();
                // a far object's address is a far pointer
                pt.q |= e.ty.q & (Q_FAR | Q_IO | Q_DIRECT | Q_NEAR);
                let ty = Ty::ptr(*pt);
                let line = e.line;
                if let ExprKind::Deref(inner) = e.kind {
                    // the row of a multi-dimensional array: &*(p + k) == p + k
                    let mut i = *inner;
                    // (-O 0: a row of scalars of a global's member array,
                    // &g.m + k: &g + (m + k), the offset a displacement
                    // (NOROWDISP; ext Terminal.c program.Pack_IN_[0][j],
                    // gold probe ad2 a1, a3-a5))
                    if self.o.o0_memarr && el.is_scalar() && std::env::var_os("NOROWDISP").is_none() {
                        let (am, k) = match &i.kind {
                            ExprKind::Bin(BinOp::Add, q, c) => match (&q.kind, const_of_expr(c)) { (ExprKind::Addr(_), Some(k)) => (Some(&**q), k), _ => (None, 0) },
                            ExprKind::Addr(_) => (Some(&i), 0),
                            _ => (None, 0),
                        };
                        if let Some(ExprKind::Addr(m)) = am.map(|x| &x.kind) {
                            let mut x: &Expr = m;
                            let mut total = 0i64;
                            while let ExprKind::Member(bb, _, o2, None) = &x.kind {
                                total += *o2 as i64;
                                x = bb;
                            }
                            if !std::ptr::eq(x, &**m) && total + k > 0 && matches!(&x.kind, ExprKind::Var(v) if v.borrow().global) {
                                let mut base = self.mk(ExprKind::Addr(Box::new(x.clone())), ty.clone(), line);
                                base.ty = ty.clone();
                                let c = self.mk(ExprKind::Const(total + k), Ty::int(), line);
                                return self.mk(ExprKind::Bin(BinOp::Add, Box::new(base), Box::new(c)), ty, line);
                            }
                        }
                    }
                    i.ty = ty;
                    return i;
                }
                if let ExprKind::Member(..) = &e.kind {
                    // p->a.b.m: the offsets of the whole chain from the pointer
                    let mut x = &e;
                    let mut total = 0u32;
                    while let ExprKind::Member(b, _, off, None) = &x.kind {
                        total += *off;
                        x = b;
                    }
                    if let (ExprKind::Deref(p), true) = (&x.kind, total > 0 && !std::ptr::eq(x, &e)) {
                        let mut base = (**p).clone();
                        base.ty = ty.clone();
                        let c = self.mk(ExprKind::Const(total as i64), self.moff_ty(), line);
                        return self.mk(ExprKind::Bin(BinOp::Add, Box::new(base), Box::new(c)), ty, line);
                    }
                    // (an element's member at offset 0, the element reached by
                    // a pointer sum ending in a member's offset: the sum
                    // itself (NOELEMM0; gold probe pa87 ag87_i i1, i5,
                    // ag87_h; ext CAN.c GetCan0Data `_canm0.dtr[box].bytes[pos]`;
                    // not a plain array's element, corpus af.c; not at -O 0))
                    if let (ExprKind::Deref(p), true) = (&x.kind, total == 0 && !self.o.o0_memarr && !std::ptr::eq(x, &e) && std::env::var_os("NOELEMM0").is_none() && matches!(&x.kind, ExprKind::Deref(p) if p.ty.is_ptr() && matches!(&p.kind, ExprKind::Bin(BinOp::Add, _, c) if matches!(c.kind, ExprKind::Const(_))))) {
                        let mut base = (**p).clone();
                        base.ty = ty.clone();
                        return base;
                    }
                    // p->m at offset 0: the pointer itself (NOMEMB0)
                    if let (ExprKind::Deref(p), true) = (&x.kind, total == 0 && !std::ptr::eq(x, &e) && std::env::var_os("NOMEMB0").is_none() && matches!(&x.kind, ExprKind::Deref(p) if matches!(p.kind, ExprKind::Var(_)))) {
                        let mut base = (**p).clone();
                        base.ty = ty.clone();
                        return base;
                    }
                }
                // (s.u.m, m at offset 0 in a member at a further offset, s a
                // variable: the whole chain's offset from s, as for s.m
                // (NOMEMB0U; gold probes p8 q2 b1, b3, b5, b6, q1 a5; rx8
                // 9.55 af.c rds_group_0))
                if let ExprKind::Member(b, _, 0, None) = &e.kind {
                    if !(self.o.o0_memarr && gsym_member(&e) && !el.is_scalar()) && matches!(b.kind, ExprKind::Member(_, _, _, None)) && std::env::var_os("NOMEMB0U").is_none() {
                        let mut x: &Expr = b;
                        let mut total = 0u32;
                        while let ExprKind::Member(bb, _, o2, None) = &x.kind {
                            total += *o2;
                            x = bb;
                        }
                        if total > 0 && matches!(x.kind, ExprKind::Var(_)) {
                            let mut base = self.mk(ExprKind::Addr(Box::new(x.clone())), ty.clone(), line);
                            base.ty = ty.clone();
                            let c = self.mk(ExprKind::Const(total as i64), self.moff_ty(), line);
                            return self.mk(ExprKind::Bin(BinOp::Add, Box::new(base), Box::new(c)), ty, line);
                        }
                    }
                }
                if let ExprKind::Member(b, _, off, None) = &e.kind {
                    if *off > 0 && !(self.o.o0_memarr && gsym_member(&e) && !el.is_scalar()) {
                        // (-O 0, s.a.m with s a local or parameter struct:
                        // the offsets of the whole chain from s (NONESTMB;
                        // ext sdo.c sdo.body.data[i - 1])
                        if self.o.o0_memarr && matches!(b.kind, ExprKind::Member(_, _, _, None)) && std::env::var_os("NONESTMB").is_none() {
                            let mut x: &Expr = b;
                            let mut total = *off;
                            while let ExprKind::Member(bb, _, o2, None) = &x.kind {
                                total += *o2;
                                x = bb;
                            }
                            if matches!(&x.kind, ExprKind::Var(v) if !v.borrow().global) {
                                let mut base = self.mk(ExprKind::Addr(Box::new(x.clone())), ty.clone(), line);
                                base.ty = ty.clone();
                                let c = self.mk(ExprKind::Const(total as i64), Ty::int(), line);
                                return self.mk(ExprKind::Bin(BinOp::Add, Box::new(base), Box::new(c)), ty, line);
                            }
                        }
                        // &s.m == (char *)&s + off, the offset kept as a displacement
                        let mut base = match &b.kind {
                            ExprKind::Deref(p) => (**p).clone(),
                            _ => self.mk(ExprKind::Addr(b.clone()), ty.clone(), line),
                        };
                        base.ty = ty.clone();
                        let c = self.mk(ExprKind::Const(*off as i64), self.moff_ty(), line);
                        return self.mk(ExprKind::Bin(BinOp::Add, Box::new(base), Box::new(c)), ty, line);
                    }
                }
                self.mk(ExprKind::Addr(Box::new(e)), ty, line)
            }
            TyKind::Func(_) => {
                let ty = Ty::ptr(e.ty.clone());
                let line = e.line;
                self.mk(ExprKind::Addr(Box::new(e)), ty, line)
            }
            _ => e,
        }
    }

    /// A member offset's constant, marked when NOGADDR's sums are made.
    fn moff_ty(&self) -> Ty {
        let mut t = Ty::int();
        if self.o.gaddr {
            t.tdef = Some(Rc::from("$moff"));
        }
        t
    }

    /// (-O 1 and up: an element of a multi-dimensional array or of a member
    /// array of a static object, `p + i`, its address summed as gold does
    /// (NOGADDR; gold probes pa15 ag15_a-e, ag15_p, pa12 ag12_gd, ag12_ix;
    /// ext D1Ware.c GetDataWare at -K SIZE, -O 4): the subscripts before
    /// the first member summed in order (T0), each `(x + k) * n` made `x *
    /// n + k * n`; a member's offset kept apart until the next subscript
    /// not constant, which it joins (`j + off`), and from there on the
    /// subscripts summed apart (M); the address `&sym + (T0 + M)`.
    /// Constants fold: `(x + k1) + k2`, `k1 + (x + k2)`; a constant T0
    /// meeting a member joins its offset.)
    fn ga_index(&self, p: &Expr, i: &Expr, pty: &Ty, line: u32) -> Option<Expr> {
        let el = pty.pointee()?;
        if pty.is_far_ptr(&self.o.model) || !(el.is_scalar() || el.is_array() || el.is_struct()) || i.ty.size(&self.o.model) != 2 || !i.ty.is_integer() {
            return None;
        }
        let mut g = self.ga_split(p)?;
        if el.is_scalar() && g.t0.is_none() && g.m.is_none() && g.pend.is_none() {
            // (one subscript of a symbol: as before)
            return None;
        }
        if g.m.is_none() && g.pend == Some(0) {
            // (a member at offset 0 subscripted: as before (corpus af.c
            // af_merge_heard at -K SIZE))
            return None;
        }
        if el.is_struct() && g.m.is_none() && g.pend.is_none() {
            // (a struct element outside a member: as before)
            return None;
        }
        self.ga_step(&mut g, i, line);
        Some(self.ga_build(g, el.is_scalar(), pty, line))
    }

    fn ga_kind(e: &Expr) -> Option<i64> {
        match &e.kind {
            ExprKind::Const(k) => Some(*k),
            _ => None,
        }
    }

    /// x + k as x and k (x - k: k negative)
    fn ga_xk(e: &Expr) -> Option<(&Expr, i64)> {
        match &e.kind {
            ExprKind::Bin(BinOp::Add, x, c) if Self::ga_kind(x).is_none() => Self::ga_kind(c).map(|k| (&**x, k)),
            ExprKind::Bin(BinOp::Sub, x, c) if Self::ga_kind(x).is_none() => Self::ga_kind(c).map(|k| (&**x, -k)),
            _ => None,
        }
    }

    fn ga_plus(&self, x: Expr, k: i64, ty: Ty, line: u32) -> Expr {
        if k == 0 {
            return x;
        }
        let (op, k) = if k < 0 { (BinOp::Sub, -k) } else { (BinOp::Add, k) };
        let c = self.mk(ExprKind::Const(k), Ty::int(), line);
        self.mk(ExprKind::Bin(op, Box::new(x), Box::new(c)), ty, line)
    }

    /// a + b, constants folded
    fn ga_add(&self, a: Option<Expr>, b: Expr, line: u32) -> Expr {
        let Some(a) = a else { return b };
        match (Self::ga_kind(&a), Self::ga_kind(&b)) {
            (Some(x), Some(y)) => self.mk(ExprKind::Const(x + y), Ty::int(), line),
            (None, Some(y)) => match Self::ga_xk(&a) {
                Some((x, k)) => { let ty = a.ty.clone(); self.ga_plus(x.clone(), k + y, ty, line) }
                None => { let ty = a.ty.clone(); self.ga_plus(a, y, ty, line) }
            },
            (Some(x), None) => match Self::ga_xk(&b) {
                Some((y, k)) => { let ty = b.ty.clone(); self.ga_plus(y.clone(), k + x, ty, line) }
                None => { let ty = b.ty.clone(); self.ga_plus(b, x, ty, line) }
            },
            (None, None) => {
                let mut ty = b.ty.clone();
                ty.tdef = None;
                ty.q |= Q_ROWSUM;
                self.mk(ExprKind::Bin(BinOp::Add, Box::new(a), Box::new(b)), ty, line)
            }
        }
    }

    /// (x + k) * n -> x * n + k * n
    fn ga_dist(&self, s: &Expr, line: u32) -> Expr {
        if let ExprKind::Bin(BinOp::Mul, a, n) = &s.kind {
            if let (Some((x, k)), Some(nv)) = (Self::ga_xk(a), Self::ga_kind(n)) {
                let m = self.mk(ExprKind::Bin(BinOp::Mul, Box::new(x.clone()), n.clone()), s.ty.clone(), line);
                return self.ga_plus(m, k * nv, s.ty.clone(), line);
            }
        }
        s.clone()
    }

    fn ga_member(g: &mut GaAddr, off: i64) {
        if g.m.is_none() {
            let t = match g.t0.as_ref().map(Self::ga_kind) {
                None => Some(0),
                Some(Some(k)) => Some(k),
                Some(None) => None,
            };
            if let Some(t) = t {
                g.t0 = None;
                g.pend = Some(g.pend.unwrap_or(0) + t + off);
                return;
            }
        }
        g.pend = Some(g.pend.unwrap_or(0) + off);
    }

    fn ga_step(&self, g: &mut GaAddr, s: &Expr, line: u32) {
        let s = self.ga_dist(s, line);
        if let Some(k) = Self::ga_kind(&s) {
            if let Some(c) = g.pend.as_mut() {
                *c += k;
            } else if g.m.is_some() {
                g.m = Some(self.ga_add(g.m.take(), s, line));
            } else {
                g.t0 = Some(self.ga_add(g.t0.take(), s, line));
            }
            return;
        }
        let member = g.pend.is_some() || g.m.is_some();
        let seg = match g.pend.take() {
            Some(c) => self.ga_add(Some(s), self.mk(ExprKind::Const(c), Ty::int(), line), line),
            None => s,
        };
        if member {
            g.m = Some(self.ga_add(g.m.take(), seg, line));
        } else {
            g.t0 = Some(self.ga_add(g.t0.take(), seg, line));
        }
    }

    fn ga_build(&self, mut g: GaAddr, scalar: bool, pty: &Ty, line: u32) -> Expr {
        if scalar {
            if let Some(c) = g.pend.take() {
                if g.m.is_some() {
                    g.m = Some(self.ga_add(g.m.take(), self.mk(ExprKind::Const(c), Ty::int(), line), line));
                } else {
                    g.t0 = Some(self.ga_add(g.t0.take(), self.mk(ExprKind::Const(c), Ty::int(), line), line));
                }
            }
        }
        // (a constant last joins the symbol: `(&sym + x) + k`)
        let stat = matches!(&g.base.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(w) if { let wb = w.borrow(); wb.global || wb.storage == Storage::Static }));
        let ptr = matches!(&g.base.kind, ExprKind::Var(_));
        let alone = (g.t0.is_none() || g.m.is_none()) && (stat || ptr && self.loop_depth > 0);
        let m = g.m.map(|mut m| {
            if !scalar && g.t0.is_some() {
                m.ty.tdef = Some(Rc::from("$mseg"));
            }
            m
        });
        let t = match (g.t0, m) {
            (None, None) => None,
            (Some(t), None) => Some(t),
            (None, Some(m)) => Some(m),
            (Some(t), Some(m)) => {
                let mut ty = m.ty.clone();
                ty.tdef = None;
                ty.q |= Q_ROWSUM;
                Some(self.mk(ExprKind::Bin(BinOp::Add, Box::new(t), Box::new(m)), ty, line))
            }
        };
        let mut e = g.base;
        e.ty = pty.clone();
        if let Some(t) = t {
            match &t.kind {
                ExprKind::Bin(BinOp::Add, x, k) if alone && g.pend.is_none() && Self::ga_kind(x).is_none() && Self::ga_kind(k).map_or(false, |k| k > 0) => {
                    e = self.mk(ExprKind::Bin(BinOp::Add, Box::new(e), x.clone()), pty.clone(), line);
                    e = self.mk(ExprKind::Bin(BinOp::Add, Box::new(e), k.clone()), pty.clone(), line);
                }
                _ => e = self.mk(ExprKind::Bin(BinOp::Add, Box::new(e), Box::new(t)), pty.clone(), line),
            }
        }
        if let Some(c) = g.pend {
            let c = self.mk(ExprKind::Const(c), self.moff_ty(), line);
            e = self.mk(ExprKind::Bin(BinOp::Add, Box::new(e), Box::new(c)), pty.clone(), line);
        }
        e
    }

    /// (-O 1 up, outside loops: a frame array of structs' (NOGALOC; gold
    /// probe pa15 ag15_c d18))
    fn ga_local(&self, v: &VarRef) -> bool {
        let vb = v.borrow();
        self.loop_depth == 0 && std::env::var("NOGALOC").is_err() && !vb.global && !matches!(vb.storage, Storage::Static | Storage::Extern) && !vb.param && vb.ty.is_array() && vb.ty.q & (Q_VOLATILE | Q_FAR | Q_IO | Q_DIRECT | Q_NEAR) == 0
    }

    /// The parts of an address ga_index sums, a static object's.
    fn ga_split(&self, e: &Expr) -> Option<GaAddr> {
        let stat = |v: &VarRef| {
            let vb = v.borrow();
            // (an I/O object's too (NOGAIO; gold probe pa87 ag87_h h1, h4;
            // ext CAN.c GetCan0Data `_canm0.dtr[box].bytes[pos]`))
            let io = if std::env::var_os("NOGAIO").is_none() { 0 } else { Q_IO };
            (vb.global || vb.storage == Storage::Static) && vb.ty.q & (Q_FAR | io | Q_DIRECT | Q_NEAR) == 0
        };
        match &e.kind {
            ExprKind::Addr(x) => {
                let mut offs = Vec::new();
                let mut y: &Expr = x;
                while let ExprKind::Member(b, _, off, None) = &y.kind {
                    offs.push(*off as i64);
                    y = b;
                }
                let mut g = match &y.kind {
                    ExprKind::Var(v) if stat(v) || self.ga_local(v) => GaAddr { base: self.mk(ExprKind::Addr(Box::new(y.clone())), e.ty.clone(), e.line), t0: None, m: None, pend: None },
                    ExprKind::Deref(q) if !offs.is_empty() => self.ga_split(q)?,
                    _ => return None,
                };
                for off in offs.into_iter().rev() {
                    Self::ga_member(&mut g, off);
                }
                Some(g)
            }
            // (-O 1 up: a near pointer variable's too (NOGAPTR; gold probes
            // pa15 ag15_p, ag15_q); in a loop body a constant last is kept
            // a displacement, `(p + x) + k`, ag15_r, ag15_q q4, q7)
            ExprKind::Var(v) if std::env::var("NOGAPTR").is_err() && e.ty.is_ptr() && !e.ty.is_far_ptr(&self.o.model) && { let vb = v.borrow(); vb.ty.q & (Q_VOLATILE | Q_IO | Q_DIRECT) == 0 } => {
                Some(GaAddr { base: e.clone(), t0: None, m: None, pend: None })
            }
            ExprKind::Bin(BinOp::Add, x, y) if x.ty.is_ptr() && !y.ty.is_ptr() && !x.ty.is_far_ptr(&self.o.model) => {
                let mut g = self.ga_split(x)?;
                if y.ty.tdef.as_deref() == Some("$moff") {
                    Self::ga_member(&mut g, Self::ga_kind(y)?);
                    return Some(g);
                }
                if g.t0.is_none() && g.m.is_none() && g.pend.is_none() {
                    // (a sum ga_build made: T0 + M, or M)
                    if y.ty.tdef.as_deref() == Some("$mseg") {
                        let mut m = (**y).clone();
                        m.ty.tdef = None;
                        g.m = Some(m);
                                        return Some(g);
                    }
                    if let ExprKind::Bin(BinOp::Add, t, m) = &y.kind {
                        if m.ty.tdef.as_deref() == Some("$mseg") {
                            let mut m = (**m).clone();
                            m.ty.tdef = None;
                            g.t0 = Some((**t).clone());
                            g.m = Some(m);
                                                return Some(g);
                        }
                    }
                }
                if y.ty.size(&self.o.model) != 2 || !y.ty.is_integer() {
                    return None;
                }
                self.ga_step(&mut g, y, e.line);
                Some(g)
            }
            _ => None,
        }
    }

    /// (&sym + e1) + e2 -> &sym + (e1 + e2) inside the address of a
    /// member array.
    fn sym_last_in(&mut self, p: Expr) -> Expr {
        let rewrite = |g: &mut Self, ptr: &Expr| -> Option<Expr> {
            if let ExprKind::Bin(BinOp::Add, q0, e2) = &ptr.kind {
                if let ExprKind::Bin(BinOp::Add, q, e1) = &q0.kind {
                    let sym = gsym_addr(q, g.o.o0_memarr);
                    if sym && const_of_expr(e1).is_none() && const_of_expr(e2).is_none() && !e1.ty.is_ptr() && !e2.ty.is_ptr() {
                        let mut ity = e2.ty.clone();
                        ity.q |= Q_ROWSUM;
                        let sum = g.mk(ExprKind::Bin(BinOp::Add, e1.clone(), e2.clone()), ity, ptr.line);
                        return Some(g.mk(ExprKind::Bin(BinOp::Add, q.clone(), Box::new(sum)), ptr.ty.clone(), ptr.line));
                    }
                }
            }
            None
        };
        match &p.kind {
            ExprKind::Addr(m) => {
                if let ExprKind::Member(b, name, off, None) = &m.kind {
                    if let ExprKind::Deref(ptr) = &b.kind {
                        if let Some(np) = rewrite(self, ptr) {
                            let d = Expr { kind: ExprKind::Deref(Box::new(np)), ty: b.ty.clone(), line: b.line };
                            let mm = Expr { kind: ExprKind::Member(Box::new(d), name.clone(), *off, None), ty: m.ty.clone(), line: m.line };
                            return Expr { kind: ExprKind::Addr(Box::new(mm)), ty: p.ty.clone(), line: p.line };
                        }
                    }
                }
                p
            }
            ExprKind::Bin(BinOp::Add, ptr, c) if const_of_expr(c).is_some() => {
                if let Some(np) = rewrite(self, ptr) {
                    let mut np = np;
                    np.ty = ptr.ty.clone();
                    return Expr { kind: ExprKind::Bin(BinOp::Add, Box::new(np), c.clone()), ty: p.ty.clone(), line: p.line };
                }
                p
            }
            _ => p,
        }
    }

    fn addr_of(&mut self, e: Expr, line: u32) -> Expr {
        if let ExprKind::Deref(inner) = e.kind {
            // &*p == p
            let mut i = *inner;
            i.ty = Ty::ptr(e.ty.clone());
            // &sym[x][i] (an aggregate element): the symbol added last
            if let ExprKind::Bin(BinOp::Add, p, ix) = &i.kind {
                if let ExprKind::Bin(BinOp::Add, q, e1) = &p.kind {
                    let sym = gsym_addr(q, self.o.o0_memarr);
                    if sym && const_of_expr(e1).is_none() && const_of_expr(ix).is_none() && !e1.ty.is_ptr() && !ix.ty.is_ptr() {
                        let ity = ix.ty.clone();
                        let sum = self.mk(ExprKind::Bin(BinOp::Add, e1.clone(), ix.clone()), ity, line);
                        let ty = i.ty.clone();
                        return self.mk(ExprKind::Bin(BinOp::Add, q.clone(), Box::new(sum)), ty, line);
                    }
                }
            }
            return i;
        }
        if let ExprKind::Var(v) = &e.kind {
            v.borrow_mut().addr_taken = true;
        }
        let mut pt = e.ty.clone();
        pt.tdef = e.ty.tdef.clone();
        let ty = Ty::ptr(pt);
        self.mk(ExprKind::Addr(Box::new(e)), ty, line)
    }

    fn deref(&mut self, e: Expr, line: u32) -> Expr {
        let e = self.decay(e);
        let ty = match e.ty.pointee() {
            Some(t) => t.clone(),
            None => {
                self.err("pointer required");
                Ty::int()
            }
        };
        self.mk(ExprKind::Deref(Box::new(e)), ty, line)
    }

    fn promote_ty(&self, t: &Ty) -> Ty {
        match t.as_base() {
            Some(Base::SChar) | Some(Base::UChar) | Some(Base::Short) => Ty::int(),
            Some(Base::UShort) => Ty::base(Base::UInt),
            Some(b) => Ty::base(b),
            None => t.unqual(),
        }
    }

    pub fn promote(&self, e: Expr) -> Expr {
        let e = self.decay(e);
        if !e.ty.is_arith() {
            return e;
        }
        let t = self.promote_ty(&e.ty);
        if t.as_base() == e.ty.as_base() && !e.ty.is_enum() {
            return e;
        }
        self.convert(e, &t)
    }

    fn common_type(&self, a: &Ty, b: &Ty) -> Ty {
        let (x, y) = match (a.as_base(), b.as_base()) {
            (Some(x), Some(y)) => (x, y),
            _ => return a.unqual(),
        };
        use Base::*;
        let rank = |b: Base| match b {
            LDouble => 9,
            Double => 8,
            Float => 7,
            ULong => 6,
            Long => 5,
            UInt => 4,
            Int => 3,
            _ => 3,
        };
        let r = if rank(x) >= rank(y) { x } else { y };
        // long vs unsigned int: long holds all unsigned int values
        Ty::base(r)
    }

    pub fn convert(&self, e: Expr, to: &Ty) -> Expr {
        let mut e = self.decay_top(e);
        // a far row's address taken as a value, `&sym + e1 + e2`: the
        // subscripts summed, the symbol added last (NOFARROWSUM)
        if e.ty.is_ptr() && std::env::var_os("NOFARROWSUM").is_none() {
            if let ExprKind::Bin(BinOp::Add, q0, e2) = &e.kind {
                if let ExprKind::Bin(BinOp::Add, q, e1) = &q0.kind {
                    let sym = gsym_addr(q, self.o.o0_memarr);
                    if sym && const_of_expr(e1).is_none() && const_of_expr(e2).is_none() && !e1.ty.is_ptr() && !e2.ty.is_ptr() {
                        let mut ity = e2.ty.clone();
                        ity.q |= Q_ROWSUM;
                        let sum = self.mk(ExprKind::Bin(BinOp::Add, e1.clone(), e2.clone()), ity, e.line);
                        e = self.mk(ExprKind::Bin(BinOp::Add, q.clone(), Box::new(sum)), e.ty.clone(), e.line);
                    }
                }
            }
        }
        if to.is_struct() || to.is_void() {
            return e;
        }
        let same = match (e.ty.as_base(), to.as_base()) {
            (Some(a), Some(b)) => a == b && e.ty.is_enum() == to.is_enum(),
            _ => {
                // pointers: same representation size
                e.ty.is_ptr() && to.is_ptr() && e.ty.is_far_ptr(&self.o.model) == to.is_far_ptr(&self.o.model)
            }
        };
        if same {
            if e.ty.is_ptr() {
                // retype the pointer silently
                let mut e = e;
                if let ExprKind::Const(_) = e.kind {
                    e.ty = to.unqual();
                }
                return e;
            }
            return e;
        }
        let line = e.line;
        // (a near null pointer, `(void *)0`, made far: widened with DTB,
        // DTB:0000, not folded to the far null (NOFARNULL; an original
        // compiler bug, gold probe nl1))
        if matches!(e.kind, ExprKind::Const(0)) && e.ty.is_ptr() && !e.ty.is_far_ptr(&self.o.model) && to.is_ptr() && to.is_far_ptr(&self.o.model) && std::env::var_os("NOFARNULL").is_none() {
            return self.mk(ExprKind::Cast(Box::new(e), true), to.unqual(), line);
        }
        // (a signed int constant past a byte made a far pointer: kept a
        // conversion, extended with its sign (NOFPKSIGN; gold probe fp g1,
        // g5; not an unsigned one, g4))
        if matches!(e.kind, ExprKind::Const(k) if k > 255 && k <= 32767) && e.ty.is_integer() && e.ty.is_signed() && e.ty.size(&self.o.model) == 2 && to.is_ptr() && to.is_far_ptr(&self.o.model) && self.o.o0_fpk {
            return self.mk(ExprKind::Cast(Box::new(e), true), to.unqual(), line);
        }
        fold_expr(self.mk(ExprKind::Cast(Box::new(e), true), to.unqual(), line))
    }

    /// Condition context: keep as is (codegen tests against zero).
    fn to_cond(&self, e: Expr) -> Expr {
        self.decay(e)
    }
}

/// ga_index's parts of an address: the base, the subscripts before the
/// first member, those after it, and the member offset not yet joined
struct GaAddr {
    base: Expr,
    t0: Option<Expr>,
    m: Option<Expr>,
    pend: Option<i64>,
}

fn spec_mem_q(q: u8) -> u8 {
    q & (Q_FAR | Q_NEAR | Q_IO | Q_DIRECT)
}

fn adjust_param(t: Ty) -> Ty {
    match &t.kind {
        TyKind::Array(e, _) => {
            let mut p = Ty::ptr((**e).clone());
            p.q = t.q & (Q_CONST | Q_VOLATILE);
            p
        }
        TyKind::Func(_) => Ty::ptr(t.clone()),
        _ => t,
    }
}

pub fn round_up(v: u32, a: u32) -> u32 {
    if a <= 1 { v } else { v.div_ceil(a) * a }
}

/// Truncate/extend a constant to a type.
pub fn wrap(v: i64, t: &Ty) -> i64 {
    match t.as_base() {
        Some(Base::SChar) => v as i8 as i64,
        Some(Base::UChar) => v as u8 as i64,
        Some(Base::Short) | Some(Base::Int) => v as i16 as i64,
        Some(Base::UShort) | Some(Base::UInt) => v as u16 as i64,
        Some(Base::Long) => v as i32 as i64,
        Some(Base::ULong) => v as u32 as i64,
        _ => {
            if t.is_ptr() {
                v as u32 as i64
            } else {
                v
            }
        }
    }
}

pub fn fold(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Const(v) => Some(*v),
        _ => None,
    }
}

/// Constant folding of a node whose operands are constants.
pub fn fold_expr(e: Expr) -> Expr {
    if let Some(x) = crate::codegen::fold_float(&e) {
        return x;
    }
    let ty = e.ty.clone();
    let line = e.line;
    let v = match &e.kind {
        ExprKind::Cast(x, _) => {
            if let ExprKind::Const(v) = x.kind {
                if ty.is_integer() || ty.is_ptr() {
                    Some(wrap(v, &ty))
                } else {
                    None
                }
            } else {
                None
            }
        }
        ExprKind::Un(op, x) => match (op, &x.kind) {
            (UnOp::Neg, ExprKind::Const(v)) => Some(wrap(v.wrapping_neg(), &ty)),
            (UnOp::Not, ExprKind::Const(v)) => Some(wrap(!v, &ty)),
            (UnOp::LNot, ExprKind::Const(v)) => Some((*v == 0) as i64),
            _ => None,
        },
        ExprKind::Bin(op, a, b) => match (&a.kind, &b.kind) {
            (ExprKind::Const(x), ExprKind::Const(y)) => {
                let (x, y) = (*x, *y);
                let uns = !a.ty.is_signed();
                use BinOp::*;
                let r = match op {
                    Add => Some(x.wrapping_add(y)),
                    Sub => Some(x.wrapping_sub(y)),
                    Mul => Some(x.wrapping_mul(y)),
                    Div => {
                        if y == 0 {
                            None
                        } else if uns {
                            Some(((x as u64 & 0xffff_ffff) / (y as u64 & 0xffff_ffff)) as i64)
                        } else {
                            Some(x / y)
                        }
                    }
                    Mod => {
                        if y == 0 {
                            None
                        } else if uns {
                            Some(((x as u64 & 0xffff_ffff) % (y as u64 & 0xffff_ffff)) as i64)
                        } else {
                            Some(x % y)
                        }
                    }
                    Shl => Some(x.wrapping_shl(y as u32)),
                    Shr => {
                        if uns {
                            Some(((x as u64 & 0xffff_ffff) >> (y as u32 & 63)) as i64)
                        } else {
                            Some(x >> (y as u32 & 63))
                        }
                    }
                    And => Some(x & y),
                    Or => Some(x | y),
                    Xor => Some(x ^ y),
                    Lt => Some(cmpu(x, y, uns, |a, b| a < b)),
                    Gt => Some(cmpu(x, y, uns, |a, b| a > b)),
                    Le => Some(cmpu(x, y, uns, |a, b| a <= b)),
                    Ge => Some(cmpu(x, y, uns, |a, b| a >= b)),
                    Eq => Some((x == y) as i64),
                    Ne => Some((x != y) as i64),
                    LAnd => Some((x != 0 && y != 0) as i64),
                    LOr => Some((x != 0 || y != 0) as i64),
                };
                r.map(|r| if ty.is_integer() { wrap(r, &ty) } else { r })
            }
            _ => None,
        },
        _ => None,
    };
    match v {
        Some(v) => Expr { kind: ExprKind::Const(v), ty, line },
        None => e,
    }
}

fn cmpu(x: i64, y: i64, uns: bool, f: fn(i64, i64) -> bool) -> i64 {
    if uns {
        f(x & 0xffff_ffff, y & 0xffff_ffff) as i64
    } else {
        f(x, y) as i64
    }
}

/// s.a.m of a global s (a chain of members, no pointer)
fn gsym_member(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Member(b, _, _, None) => gsym_member(b),
        ExprKind::Var(v) => v.borrow().global,
        _ => false,
    }
}

/// &sym, or (at -O 0, o0) &sym.m: a global's constant address
fn gsym_addr(q: &Expr, o0: bool) -> bool {
    matches!(&q.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global) || o0 && matches!(v.kind, ExprKind::Member(..)) && gsym_member(v))
}

fn const_of_expr(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Const(k) => Some(*k),
        ExprKind::Cast(x, _) => const_of_expr(x),
        _ => None,
    }
}

/// A constant expression or the address of a static object (`addr`: as an
/// lvalue whose address is taken).
fn const_expr(e: &Expr, addr: bool) -> bool {
    let static_var = |v: &VarRef| {
        let vb = v.borrow();
        !vb.param && matches!(vb.storage, Storage::None | Storage::Extern | Storage::Static)
    };
    match &e.kind {
        ExprKind::Const(_) | ExprKind::FConst(_) | ExprKind::Str(_) | ExprKind::SizeofVal(_) => true,
        ExprKind::Var(v) => (addr || v.borrow().ty.is_array() || v.borrow().ty.is_func()) && static_var(v),
        ExprKind::Cast(x, _) => const_expr(x, false),
        ExprKind::Addr(x) => const_expr(x, true),
        ExprKind::Member(b, _, _, None) if addr => const_expr(b, true),
        ExprKind::Deref(p) if addr => const_expr(p, false),
        ExprKind::Un(_, a) => const_expr(a, false),
        ExprKind::Bin(_, a, b) => const_expr(a, false) && const_expr(b, false),
        ExprKind::Cond(c, a, b) => const_expr(c, false) && const_expr(a, false) && const_expr(b, false),
        _ => false,
    }
}

/// (NOAGGROWBRA) `e` an aggregate element `*(base + k..)`: the variables of
/// its non-constant indexes, noted for the line when there are any.
fn agg_row_note(e: &Expr, line: u32) {
    fn spine(a: &Expr, out: &mut Vec<usize>) {
        let mut a = a;
        while let ExprKind::Cast(x, _) = &a.kind {
            a = x;
        }
        if let ExprKind::Bin(BinOp::Add, l, r) = &a.kind {
            let (p, k) = if l.ty.is_ptr() { (l, r) } else if r.ty.is_ptr() { (r, l) } else { return };
            if const_of_expr(k).is_none() {
                walk_expr(k, &mut |x| if let ExprKind::Var(v) = &x.kind { out.push(Rc::as_ptr(v) as usize); });
            }
            spine(p, out);
        }
    }
    let ExprKind::Deref(a) = &e.kind else { return };
    let mut vs = vec![];
    spine(a, &mut vs);
    if !vs.is_empty() {
        AGGROW.with(|m| m.borrow_mut().entry(line).or_default().extend(vs));
    }
}

thread_local! {
    /// (NOAGGROWBRA) per line, the variables of an aggregate element's
    /// variable indexes accessed inside it (agg_row_note)
    pub static AGGROW: RefCell<std::collections::HashMap<u32, Vec<usize>>> = Default::default();
    /// each variable's references in the whole file (by its cell's
    /// address): the original's count, never reset between functions
    pub static REF_COUNT: RefCell<std::collections::HashMap<usize, u32>> = Default::default();
    /// pointer constants cast from an unsigned constant of the pointer's
    /// own size, no conversion made (line, value; NOSINKUPTR)
    pub static UPTRK: RefCell<std::collections::HashSet<(u32, i64)>> = Default::default();
}

/// A statement whose parse ends by reading the token after it: an if
/// without an else (looked for), at the end of an else or a loop's body.
fn open_tail(s: &Stmt) -> bool {
    match s {
        Stmt::If(_, _, None, _) => true,
        Stmt::If(_, _, Some(b), _) => open_tail(b),
        Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) => open_tail(b),
        _ => false,
    }
}
