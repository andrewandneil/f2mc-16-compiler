//! Types and the typed syntax tree.

use std::cell::RefCell;
use std::rc::Rc;

pub const Q_CONST: u8 = 1;
pub const Q_VOLATILE: u8 = 2;
pub const Q_FAR: u8 = 4;
pub const Q_NEAR: u8 = 8;
pub const Q_IO: u8 = 16;
pub const Q_DIRECT: u8 = 32;
/// plain `char` (debug info reports it as signed char)
pub const Q_PLAIN: u8 = 64;
/// an index sum the parser formed from two subscripts (a[i][j])
pub const Q_ROWSUM: u8 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Void,
    SChar,
    UChar,
    Short,
    UShort,
    Int,
    UInt,
    Long,
    ULong,
    Float,
    Double,
    LDouble,
}

impl Base {
    pub fn size(self) -> u32 {
        match self {
            Base::Void => 0,
            Base::SChar | Base::UChar => 1,
            Base::Short | Base::UShort | Base::Int | Base::UInt => 2,
            Base::Long | Base::ULong | Base::Float => 4,
            Base::Double | Base::LDouble => 8,
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, Base::SChar | Base::Short | Base::Int | Base::Long)
    }
    pub fn is_float(self) -> bool {
        matches!(self, Base::Float | Base::Double | Base::LDouble)
    }
    /// Basic type number in Softune debug info.
    pub fn dbg_id(self) -> u32 {
        match self {
            Base::SChar => 1,
            Base::UChar => 2,
            Base::Short => 3,
            Base::UShort => 4,
            Base::Int => 5,
            Base::UInt => 6,
            Base::Long => 7,
            Base::ULong => 8,
            Base::Float => 11,
            Base::Double => 12,
            Base::LDouble => 13,
            Base::Void => 15,
        }
    }
}

#[derive(Debug)]
pub struct Member {
    pub name: Rc<str>,
    pub ty: Ty,
    pub offset: u32,
    /// (bit offset within the storage unit, width)
    pub bits: Option<(u32, u32)>,
}

#[derive(Debug)]
pub struct Tag {
    pub name: Option<Rc<str>>,
    pub kind: TagKind,
    pub members: Vec<Member>,
    pub size: u32,
    pub align: u32,
    pub complete: bool,
    pub enumerators: Vec<(Rc<str>, i64)>,
    /// debug type id once emitted
    pub dbg: Option<u32>,
    pub id: u32,
    /// the line it was first named or opened on
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    Struct,
    Union,
    Enum,
}

pub type TagRef = Rc<RefCell<Tag>>;

#[derive(Clone, Debug)]
pub enum TyKind {
    Base(Base),
    Ptr(Box<Ty>),
    Array(Box<Ty>, Option<u32>),
    Func(Rc<FuncTy>),
    Tag(TagRef),
}

#[derive(Debug)]
pub struct FuncTy {
    pub ret: Ty,
    pub params: Vec<Ty>,
    pub proto: bool,
    pub variadic: bool,
    pub interrupt: bool,
    pub far: bool,
    pub nosavereg: bool,
}

#[derive(Clone, Debug)]
pub struct Ty {
    pub kind: TyKind,
    pub q: u8,
    /// typedef name this type was written as (for debug info)
    pub tdef: Option<Rc<str>>,
}

impl Ty {
    pub fn base(b: Base) -> Ty {
        Ty { kind: TyKind::Base(b), q: 0, tdef: None }
    }
    pub fn int() -> Ty {
        Ty::base(Base::Int)
    }
    pub fn ptr(t: Ty) -> Ty {
        Ty { kind: TyKind::Ptr(Box::new(t)), q: 0, tdef: None }
    }
    pub fn with_q(mut self, q: u8) -> Ty {
        self.q |= q;
        self
    }
    pub fn unqual(&self) -> Ty {
        let mut t = self.clone();
        t.q = 0;
        t.tdef = None;
        t
    }
    pub fn as_base(&self) -> Option<Base> {
        match &self.kind {
            TyKind::Base(b) => Some(*b),
            TyKind::Tag(t) if t.borrow().kind == TagKind::Enum => Some(Base::Int),
            _ => None,
        }
    }
    pub fn is_void(&self) -> bool {
        matches!(self.kind, TyKind::Base(Base::Void))
    }
    pub fn is_integer(&self) -> bool {
        match self.as_base() {
            Some(b) => !b.is_float() && b != Base::Void,
            None => false,
        }
    }
    pub fn is_float(&self) -> bool {
        self.as_base().map(|b| b.is_float()).unwrap_or(false)
    }
    pub fn is_arith(&self) -> bool {
        self.is_integer() || self.is_float()
    }
    pub fn is_ptr(&self) -> bool {
        matches!(self.kind, TyKind::Ptr(_))
    }
    pub fn is_scalar(&self) -> bool {
        self.is_arith() || self.is_ptr()
    }
    pub fn is_func(&self) -> bool {
        matches!(self.kind, TyKind::Func(_))
    }
    pub fn is_array(&self) -> bool {
        matches!(self.kind, TyKind::Array(..))
    }
    pub fn is_struct(&self) -> bool {
        match &self.kind {
            TyKind::Tag(t) => t.borrow().kind != TagKind::Enum,
            _ => false,
        }
    }
    pub fn is_enum(&self) -> bool {
        match &self.kind {
            TyKind::Tag(t) => t.borrow().kind == TagKind::Enum,
            _ => false,
        }
    }
    pub fn is_signed(&self) -> bool {
        self.as_base().map(|b| b.signed()).unwrap_or(false)
    }
    pub fn pointee(&self) -> Option<&Ty> {
        match &self.kind {
            TyKind::Ptr(t) => Some(t),
            TyKind::Array(t, _) => Some(t),
            _ => None,
        }
    }
    pub fn func(&self) -> Option<&Rc<FuncTy>> {
        match &self.kind {
            TyKind::Func(f) => Some(f),
            TyKind::Ptr(t) => match &t.kind {
                TyKind::Func(f) => Some(f),
                _ => None,
            },
            _ => None,
        }
    }
    /// Pointer that addresses far memory (4 bytes in memory).
    pub fn is_far_ptr(&self, m: &Model) -> bool {
        match &self.kind {
            TyKind::Ptr(t) => {
                if t.is_func() {
                    // function pointer: code model, unless the function is
                    // qualified (where the pointer is stored does not count)
                    // (or its return type, where a typedef's `__near` lands
                    // (NOFPRETNEAR; wrong code before: a near function called
                    // through a far pointer with CALLP, gold probe gl44))
                    let rq = if std::env::var_os("NOFPRETNEAR").is_none() { t.func().map_or(0, |f| f.ret.q) } else { 0 };
                    if (t.q | rq) & Q_NEAR != 0 {
                        return false;
                    }
                    if (t.q | rq) & Q_FAR != 0 {
                        return true;
                    }
                    return m.far_code;
                }
                // (a pointer to an array: the elements' memory qualifier)
                let mut q = t.q;
                if std::env::var_os("NOARRPFAR").is_none() {
                    let mut e: &Ty = t;
                    while let TyKind::Array(x, _) = &e.kind {
                        e = x;
                        q |= e.q;
                    }
                }
                if q & Q_FAR != 0 {
                    return true;
                }
                if q & (Q_NEAR | Q_IO) != 0 || q & Q_DIRECT != 0 && !m.far_data {
                    return false;
                }
                m.far_data
            }
            _ => false,
        }
    }
    pub fn size(&self, m: &Model) -> u32 {
        match &self.kind {
            TyKind::Base(b) => b.size(),
            TyKind::Ptr(_) => {
                if self.is_far_ptr(m) {
                    4
                } else {
                    2
                }
            }
            TyKind::Array(t, n) => t.size(m) * n.unwrap_or(0),
            TyKind::Func(_) => 0,
            TyKind::Tag(t) => {
                let t = t.borrow();
                if t.kind == TagKind::Enum { 2 } else { t.size }
            }
        }
    }
    pub fn align(&self, m: &Model) -> u32 {
        match &self.kind {
            TyKind::Base(b) => {
                if b.size() >= 2 {
                    2
                } else {
                    1
                }
            }
            TyKind::Ptr(_) => 2,
            TyKind::Array(t, _) => t.align(m),
            TyKind::Func(_) => 1,
            TyKind::Tag(t) => {
                let t = t.borrow();
                if t.kind == TagKind::Enum { 2 } else { t.align }
            }
        }
    }
    pub fn tag(&self) -> Option<&TagRef> {
        match &self.kind {
            TyKind::Tag(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub far_code: bool,
    pub far_data: bool,
}

thread_local! {
    /// The memory model being compiled (set by the generator), for sizes
    /// the optimizer takes.
    pub static CUR_MODEL: std::cell::RefCell<Model> = Default::default();
}

pub fn cur_model() -> Model {
    CUR_MODEL.with(|m| m.borrow().clone())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    None,
    Extern,
    Static,
    Auto,
    Register,
    Typedef,
}

#[derive(Clone, Debug)]
pub struct Var {
    pub name: Rc<str>,
    pub ty: Ty,
    pub storage: Storage,
    pub global: bool,
    pub defined: bool,
    pub has_init: bool,
    /// frame offset for locals/params (relative to RW3)
    pub offset: i32,
    pub param: bool,
    pub id: u32,
    pub used: bool,
    /// label for static locals
    pub label: Option<String>,
    pub line: u32,
    pub file: u32,
    pub init: Option<Init>,
    /// address taken
    pub addr_taken: bool,
    /// declaration ordinal (for output ordering)
    pub ord: u32,
    pub referenced: bool,
    /// first declared implicitly (`int f()` from a call)
    pub implicit: bool,
    /// -INF: the line the lexer had read when the statement declaring it
    /// implicitly ended
    pub implicit_read: u32,
}

pub type VarRef = Rc<RefCell<Var>>;

thread_local! {
    /// Every variable made while compiling the unit, kept alive to its end:
    /// many optimizer sets are keyed by a variable's address (opt::VKey) and
    /// not cleared when the variable is dropped, so a freed temporary's
    /// address given to a later variable made that one count as a member
    /// (CTW, 2026-12-31): output depended on the heap's reuse pattern.
    /// With no variable freed, an address names one variable for the whole
    /// unit (NOKEEPVARS: freed as before).
    pub static KEEPVARS: RefCell<Vec<VarRef>> = const { RefCell::new(Vec::new()) };
}

/// A new variable, kept alive in KEEPVARS until the unit ends (see there).
pub fn newvar(v: Var) -> VarRef {
    let r = Rc::new(RefCell::new(v));
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*OFF.get_or_init(|| std::env::var("NOKEEPVARS").is_ok()) { KEEPVARS.with(|k| k.borrow_mut().push(r.clone())); }
    r
}

#[derive(Debug, Clone)]
pub enum Init {
    Expr(Expr),
    List(Vec<Init>),
    Str(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Shl,
    Shr,
    And,
    Or,
    Xor,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    LAnd,
    LOr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    LNot,
    Plus,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Ty,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Const(i64),
    FConst(f64),
    Str(u32),
    Var(VarRef),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Un(UnOp, Box<Expr>),
    Assign(Option<BinOp>, Box<Expr>, Box<Expr>),
    /// ++/--: (is_inc, is_prefix)
    IncDec(bool, bool, Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Comma(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Cast(Box<Expr>, bool), // implicit?
    Deref(Box<Expr>),
    Addr(Box<Expr>),
    /// struct member: base (an lvalue of struct type), member index info
    Member(Box<Expr>, Rc<str>, u32, Option<(u32, u32)>),
    SizeofVal(u32),
    Builtin(String, Vec<Expr>),
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Expr(Expr),
    /// statements, line of `}`, line of `{`
    Block(Vec<Stmt>, u32, u32),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>, u32),
    /// cond, body, line of `while`, line of `)`, last line of the body
    While(Expr, Box<Stmt>, u32, u32, u32),
    /// body, cond, line of `do`, line of `while`
    DoWhile(Box<Stmt>, Expr, u32, u32),
    /// init, cond, step, body, line of `for`, line after the second `;`,
    /// last line of the body
    For(Option<Expr>, Option<Expr>, Option<Expr>, Box<Stmt>, u32, u32, u32),
    Switch(Expr, Box<Stmt>, u32),
    Case(i64, u32),
    Default(u32),
    Break(u32),
    Continue(u32),
    Return(Option<Expr>, u32),
    Goto(Rc<str>, u32),
    Label(Rc<str>, u32),
    Empty(u32),
    /// local declaration with initializer, evaluated at this point
    Decl(VarRef, u32),
    Asm(String, u32),
}

#[derive(Debug)]
pub struct Func {
    pub var: VarRef,
    pub params: Vec<VarRef>,
    pub locals: Vec<VarRef>,
    pub body: Stmt,
    pub line: u32,
    pub open_line: u32,
    pub close_line: u32,
    pub file: u32,
}

#[derive(Debug)]
pub enum TopItem {
    Func(Func),
    Var(VarRef),
    /// `#pragma asm` at file level: its text and each line's (file, line)
    Asm(String, Vec<(u32, u32)>),
    Pragma(Vec<String>),
}

/// Visits every expression (and subexpression) of a statement tree.
pub fn walk_stmt(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Expr(e) => walk_expr(e, f),
        Stmt::Block(v, _, _) => v.iter().for_each(|x| walk_stmt(x, f)),
        Stmt::If(c, a, b, _) => {
            walk_expr(c, f);
            walk_stmt(a, f);
            if let Some(b) = b {
                walk_stmt(b, f);
            }
        }
        Stmt::While(c, b, ..) => {
            walk_expr(c, f);
            walk_stmt(b, f);
        }
        Stmt::DoWhile(b, c, ..) => {
            walk_stmt(b, f);
            walk_expr(c, f);
        }
        Stmt::For(i, c, st, b, ..) => {
            for e in [i, c, st].into_iter().flatten() {
                walk_expr(e, f);
            }
            walk_stmt(b, f);
        }
        Stmt::Switch(e, b, _) => {
            walk_expr(e, f);
            walk_stmt(b, f);
        }
        Stmt::Return(Some(e), _) => walk_expr(e, f),
        _ => {}
    }
}

/// Calls `f` on each direct child of `e`.
pub fn walk_children(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Cond(a, b, c) => {
            f(a);
            f(b);
            f(c);
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Deref(x) | ExprKind::Addr(x) | ExprKind::Member(x, ..) => f(x),
        ExprKind::Call(g, args) => {
            f(g);
            args.iter().for_each(|a| f(a));
        }
        ExprKind::Builtin(_, args) => args.iter().for_each(|a| f(a)),
        _ => {}
    }
}

pub fn walk_expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            walk_expr(a, f);
            walk_expr(b, f);
        }
        ExprKind::Un(_, a) | ExprKind::IncDec(_, _, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) => walk_expr(a, f),
        ExprKind::Cond(a, b, c) => {
            walk_expr(a, f);
            walk_expr(b, f);
            walk_expr(c, f);
        }
        ExprKind::Call(g, args) => {
            walk_expr(g, f);
            args.iter().for_each(|x| walk_expr(x, f));
        }
        ExprKind::Builtin(_, args) => args.iter().for_each(|x| walk_expr(x, f)),
        _ => {}
    }
}

/// Like walk_expr, but each node after its children.
pub fn walk_expr_post(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Bin(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) => {
            walk_expr_post(a, f);
            walk_expr_post(b, f);
        }
        ExprKind::Un(_, a) | ExprKind::IncDec(_, _, a) | ExprKind::Cast(a, _) | ExprKind::Deref(a) | ExprKind::Addr(a) | ExprKind::Member(a, ..) => walk_expr_post(a, f),
        ExprKind::Cond(a, b, c) => {
            walk_expr_post(a, f);
            walk_expr_post(b, f);
            walk_expr_post(c, f);
        }
        ExprKind::Call(g, args) => {
            walk_expr_post(g, f);
            args.iter().for_each(|x| walk_expr_post(x, f));
        }
        ExprKind::Builtin(_, args) => args.iter().for_each(|x| walk_expr_post(x, f)),
        _ => {}
    }
    f(e);
}

/// Stmt::Empty from a written `;` (the line in the low bits)
pub const EMPTY_STMT: u32 = 0x2000_0000;
/// an inlined body's closing line (written past its loop's jump back)
pub const INLINE_END: u32 = 0x1000_0000;

/// (debug: a compact print of an expression, FCC907_TREE)
pub fn tree_str(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Const(k) => format!("{}", k),
        ExprKind::Var(v) => v.borrow().name.to_string(),
        ExprKind::Bin(op, a, b) => format!("({} {:?} {})", tree_str(a), op, tree_str(b)),
        ExprKind::Un(op, a) => format!("{:?}({})", op, tree_str(a)),
        ExprKind::Assign(op, a, b) => format!("({} ={:?} {})", tree_str(a), op, tree_str(b)),
        ExprKind::Cast(a, _) => format!("c[{}]", tree_str(a)),
        ExprKind::Deref(a) => format!("*{}", tree_str(a)),
        ExprKind::Addr(a) => format!("&{}", tree_str(a)),
        ExprKind::Member(a, n, o, _) => format!("{}.{}@{}", tree_str(a), n, o),
        _ => "?".into(),
    }
}
pub fn tree_stmt(s: &Stmt) {
    match s {
        Stmt::Expr(e) => eprintln!("  {}", tree_str(e)),
        Stmt::Return(Some(e), _) => eprintln!("  ret {}", tree_str(e)),
        Stmt::Block(v, _, _) => v.iter().for_each(tree_stmt),
        Stmt::For(_, _, _, b, ..) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) => tree_stmt(b),
        Stmt::If(c, a, b, _) => { eprintln!("  if {}", tree_str(c)); tree_stmt(a); if let Some(b) = b { tree_stmt(b); } }
        _ => {}
    }
}
