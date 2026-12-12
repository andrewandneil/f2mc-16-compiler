//! Code generation for F2MC-16LX in the style of CCOMS (V30L10, -g, no
//! optimisation).

use crate::ast::*;
use crate::dbg::Dbg;
use crate::parse::Unit;
use crate::Config;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

// ---------------------------------------------------------------- output

/// A mark for set_banks (removed there): a symbol added after a bank.
const SYM_LATE: &str = "\u{1}symlate";
/// A mark for set_banks (removed there): the next bank loaded here.
const BANK_HERE: &str = "\u{1}bankhere";

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Raw(String),
    Ins(String, String),
    Label(String),
    /// conditional or unconditional branch to a label: (mnemonic, prefix operands, label)
    Br(String, String, String),
    Dbg(String),
}

// ---------------------------------------------------------------- operands

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Near,
    Io,
    Dir,
    Far,
}

thread_local! { static NO_IXMEMB: std::cell::Cell<bool> = std::cell::Cell::new(false); }

/// A memory operand reachable by one instruction.
#[derive(Clone, Debug, PartialEq)]
pub enum Mem {
    Sym(String, i32, Space),
    Frame(i32),
    /// @RWn+disp
    Reg(u8, i32),
    /// @RLn+disp (far)
    RegL(u8, i32),
    /// @A
    AtA,
    /// @RWn+sym (an array element indexed by a register)
    Ix(u8, String),
    /// ADB:@RWn+disp (a far address, its bank in ADB)
    Adb(u8, i32),
    /// optimized: a local kept in RWn (a byte one too, as a word)
    Rv(u8),
    /// optimized: a long local kept in the pair RWn, RWn+1
    RvL(u8),
    /// optimized: a value left in A by the statement before
    InA,
    /// (the same, narrowed from a call's wider value)
    InAx,
    /// optimized: @RWn+disp through a global's address kept in register
    /// variable n
    Vp(u8, i32),
}

impl Mem {
    fn fmt(&self) -> String {
        match self {
            Mem::Sym(s, off, sp) => {
                // (far data: an I/O object without its I: prefix is in the
                // default space, ADB's, bank 0)
                let far_io = *sp == Space::Io && FAR_DATA.load(std::sync::atomic::Ordering::Relaxed);
                if far_io {
                    let mut v = IO_SYMS.lock().unwrap();
                    if !v.contains(s) {
                        v.push(s.clone());
                    }
                }
                let s = if *sp == Space::Far || far_io { format!("ADB:{}", s) } else { s.clone() };
                if *off == 0 {
                    s
                } else if *off > 0 {
                    format!("{}+{}", s, off)
                } else {
                    format!("{}{}", s, off)
                }
            }
            Mem::Frame(o) => format!("@RW3+{}", o),
            Mem::Reg(r, d) => {
                if *d == 0 {
                    format!("@RW{}", r)
                } else {
                    format!("@RW{}+{}", r, d)
                }
            }
            Mem::RegL(r, d) => {
                if *d == 0 {
                    format!("@RL{}", r)
                } else {
                    format!("@RL{}+{}", r, d)
                }
            }
            Mem::AtA => "@A".into(),
            Mem::Ix(r, sym) if *r >= 0x80 => format!("@VW{}+{}", r & 0x7f, fold_sym(sym)),
            Mem::Ix(r, sym) => format!("@RW{}+{}", r, fold_sym(sym)),
            Mem::Adb(r, d) => {
                if *d == 0 {
                    format!("ADB:@RW{}", r)
                } else {
                    format!("ADB:@RW{}+{}", r, d)
                }
            }
            Mem::Rv(r) => format!("VW{}", r),
            Mem::RvL(r) => format!("VL{}", r),
            Mem::InA | Mem::InAx => "A".to_string(),
            Mem::Vp(r, d) => {
                if *d == 0 {
                    format!("@VW{}", r)
                } else {
                    format!("@VW{}+{}", r, d)
                }
            }
        }
    }
    /// Operand text with the I:/S: prefix for instructions that have an
    /// io / direct-page form.
    fn fmt_pref(&self) -> String {
        match self {
            Mem::Sym(s, off, Space::Io) => format!("I:{}", Mem::Sym(s.clone(), *off, Space::Dir).fmt()),
            Mem::Sym(_, _, Space::Dir) => format!("S:{}", self.fmt()),
            _ => self.fmt(),
        }
    }
    fn offset(&self, d: i32) -> Mem {
        match self {
            Mem::Sym(s, o, sp) => Mem::Sym(s.clone(), o + d, *sp),
            Mem::Frame(o) => Mem::Frame(o + d),
            Mem::Reg(r, o) => Mem::Reg(*r, o + d),
            Mem::RegL(r, o) => Mem::RegL(*r, o + d),
            Mem::AtA => Mem::AtA,
            Mem::Ix(r, s) => Mem::Ix(*r, if d == 0 { s.clone() } else { format!("{}+{}", s, d) }),
            Mem::Adb(r, o) => Mem::Adb(*r, o + d),
            Mem::Rv(r) => Mem::Rv(*r),
            Mem::RvL(r) => Mem::RvL(*r),
            Mem::InA => Mem::InA,
            Mem::InAx => Mem::InAx,
            Mem::Vp(r, o) => Mem::Vp(*r, o + d),
        }
    }
}

// ---------------------------------------------------------------- state

struct Fn {
    /// a far bitfield element's spilled parts (word, long), past the frame
    fbf_slot: Option<(i32, i32)>,
    /// ?: temporaries: used so far, and their sizes
    temp_next: usize,
    temp_sizes: Vec<u32>,
    /// far copies through helper-computed addresses: the frame below
    /// which their long temporaries lie, and how many; their word
    /// temporary
    copy_temps: (i32, usize),
    copy_wtemp: i32,
    /// frame offsets of the discarded-struct temporaries, in source order
    stemp_offs: Vec<i32>,
    stemp_next: usize,
    /// the frame temporary of each call returning a struct
    ctemp_offs: HashMap<*const Expr, i32>,
    exit: String,
    /// case/default labels, by statement
    case_labels: HashMap<*const Stmt, String>,
    /// break/continue targets, allocated on first use
    breaks: Vec<Option<String>>,
    conts: Vec<Option<String>>,
    /// first `break` line of each enclosing break target
    break_lines: Vec<Option<u32>>,
    cont_used: Vec<bool>,
    used: [bool; 8],
    frame: i32,
    ret_struct: bool,
    labels: HashMap<Rc<str>, String>,
    switch_cases: Vec<Vec<(i64, String)>>,
    switch_default: Vec<Option<String>>,
    interrupt: bool,
}

pub struct Gen<'a> {
    /// a struct copy's destination address made before RW0's push
    pre_dst: Option<u8>,
    /// a chain's inner assignment being made
    chain_inner: bool,
    /// the last line each common value is read on
    cse_last: HashMap<*const std::cell::RefCell<crate::ast::Var>, u32>,
    extra_at: Vec<(*const Expr, *const Expr)>,
    cond_depth: u32,
    /// labels reserved for the nested operators of a && / || chain
    node_label: HashMap<*const Expr, String>,
    owner: Vec<(String, *const Expr)>,
    roots: Vec<*const Expr>,
    /// the condition being compiled is the left operand of a && / || chain
    spine_child: bool,
    /// label of the other outcome of the condition being compiled
    cond_other: Option<String>,
    /// comparing for a 0/1 value: no fused compare-branches
    value_cmp: bool,
    /// a long member is accessed: a far struct reached through ADB
    adb_long: bool,
    /// far data: an indexed operation done as near, to be made far
    far_ix: bool,
    /// calls returning a struct already made (their temporaries filled)
    ctemp_made: Vec<*const Expr>,
    /// the INIT section's lines (initialized variables)
    init_res: Vec<String>,
    /// far sections begun: 1 CONST, 2 DCONST, 4 DATA, 8 INIT
    far_secs: u8,
    cinit_res: Vec<String>,
    /// the exit label of the function last generated
    last_exit: String,
    /// a bit field read for a byte store (a signed bit is not widened)
    bit_narrow: bool,
    /// break targets of switches and continue targets: their last jump
    /// goes without -g
    switch_ends: std::collections::HashSet<String>,
    /// LS_ labels given so far; every label (LS_ and LI_) given so far
    nls: u32,
    nlab: u32,
    /// RW0 was passed over for a held value (free for a struct copy)
    rw0_skip: bool,
    /// a held register is knowingly replaced (by a value derived from it)
    reuse_ok: bool,
    /// registers below `rt` that hold nothing (bit n: RWn)
    free_mask: u8,
    /// indexed_rmw's address register (held once formed)
    ix_r1: Option<usize>,
    pend: u8,
    fork: u8,
    /// registers above `rt` holding a value across a call (bit n: RWn)
    taken_mask: u8,
    /// the LS_ number of each string literal
    str_ls: HashMap<u32, u32>,
    /// optimized: the register of each tree switch's temporary
    sw_regs: HashMap<*const Expr, u8>,
    sw_reg: String,
    sw_bf4: bool,
    /// and of the variable holding a value not a variable's
    swv_regs: HashMap<*const Expr, u8>,
    swv_reg: Option<String>,
    /// constant copies of local aggregate initializers (LS_ number, ord, type, init)
    templates: Vec<(u32, u32, Ty, Init)>,
    /// the LS_ count at each variable's declaration (data order of byte items)
    var_key: HashMap<u32, u32>,
    /// the statement being compiled is a prefix ++/--
    incdec_prefix: bool,
    /// a near pointer held in a register for the current statement
    ptr_reg: Option<(Expr, u8)>,
    /// a bit-field about to be written
    field_store: bool,
    /// a long bit-field read for a word: no extension
    narrow_field: bool,
    /// call arguments: narrowed words read as bytes
    narrow_loads: bool,
    /// bank class of far symbols used as direct operands
    far_keys: HashMap<String, String>,
    /// a call argument's index kept unscaled: its shift
    pre_shift: Option<u32>,
    /// next free temporary register (RW0, RW1, ...)
    rt: usize,
    /// optimized: the statement before (an expression), for a loop's
    /// first test
    prev_stmt: Option<Expr>,
    /// optimized: the line of the switch being dispatched
    switch_line: Option<u32>,
    /// A switch's cases that go where no case does (tests trimmed).
    sw_brk: std::collections::HashSet<i64>,
    /// an indexed element at a kept array address, its index in memory:
    /// the index's load, and the address register
    ix_gmem: Option<(String, String, String)>,
    /// Case labels no compare reaches.
    sw_dead: std::collections::HashSet<String>,
    /// optimized: stores moved past a join, made at the next line
    sunk: Vec<Expr>,
    /// optimized: parameters kept in registers (the local standing for
    /// each, the parameter)
    promoted: Vec<(*const std::cell::RefCell<crate::ast::Var>, *const std::cell::RefCell<crate::ast::Var>)>,
    /// optimized: locals whose one use reads the value the statement
    /// before left in A
    in_a: std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>>,
    /// where a byte kept in A was last extended (the output's length after)
    ina_ext: usize,
    /// a byte register local being set from a wider value
    rv_narrow: bool,
    /// (a far struct's member offset for the element address being made)
    far_member_off: Option<i32>,
    far_member_used: bool,
    /// bytes kept in A narrowed from a call's wider value
    in_a_wide: std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>>,
    /// the statement being made is an if's else branch (else if)
    else_if: u32,
    /// an else-if chain's last else block: its closing line, for the chain's end
    elb_pend: Option<u32>,
    /// the statement being made is the last of its block
    last_stmt: bool,
    /// a known-false test's line left at its arm's end (moved past the jump)
    kf_tail: Option<usize>,
    last_real: bool,
    /// An indexed element's index: a register variable used as it is.
    ix_var: Option<u8>,
    /// Optimized: each kept local's first setting line and last reading line.
    var_lines: std::collections::HashMap<*const std::cell::RefCell<crate::ast::Var>, (u32, u32)>,
    /// The locals set by the plain statements just before this one.
    block_defs: Vec<*const std::cell::RefCell<crate::ast::Var>>,
    loop_defs: Vec<*const std::cell::RefCell<crate::ast::Var>>,
    /// loops first in an if's arm, the locals its test sets
    cond_defs: HashMap<*const Stmt, Vec<*const std::cell::RefCell<crate::ast::Var>>>,
    /// where the last expression statement's code began
    expr_at: usize,
    /// where a loop's initializing statement's code began
    init_at: Option<usize>,
    /// file-level scalar variables' symbols
    scalars: std::collections::HashSet<String>,
    /// registers keeping a file-level scalar's address ("@RWn")
    gscalar_regs: Vec<String>,
    /// long temporaries kept in the frame
    frame_tmps: Vec<VarRef>,
    /// O1: the far table whose address RL0 holds
    far_base: Option<String>,
    /// optimized: the function calls nothing
    fn_leaf: bool,
    /// optimized: locals kept in registers
    reg_vars: HashMap<*const std::cell::RefCell<crate::ast::Var>, u8>,
    /// optimized: kept rows copied into RW4 for stores
    csb_copy: std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>>,
    /// optimized: locals with no place (every use replaced)
    dead_locals: std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>>,
    /// the F2MC-16F instruction set
    f16: bool,
    r0_k: Option<String>,
    load_only: bool,
    /// -INF: the source lines (SRCIN) and the last line commented
    inf_src: Option<Vec<String>>,
    inf_last: u32,
    inf_name: String,
    /// -INF: the parser's position (the last line read), lines with tokens
    inf_pos: u32,
    inf_lines: std::collections::BTreeSet<u32>,
    cfg: &'a Config,
    /// the optimization level in force (a first pass of -O 3's: 1)
    level_over: Option<u32>,
    /// -O 3: each loop's labels, given before the function's code
    loop_pre: std::collections::VecDeque<[String; 4]>,
    /// -O 3: ifs whose labels are being numbered after their contents
    if_post: std::collections::HashSet<*const Stmt>,
    /// ifs whose end is followed by a break (late pass)
    brk_next: HashMap<*const Stmt, u8>,
    brk_ph: u32,
    /// a loop's test being made (its bottom one): a signed variable
    /// compare of a variable stepped after it is read takes no label
    pd_loop: bool,
    /// an if's then arm starts with an if (while its test is made)
    orx_ctx: Option<bool>,
    orx_cond: *const Expr,
    sj_and: std::collections::HashSet<usize>,
    bab_skip: bool,
    ne_none: std::collections::HashSet<*const Stmt>,
    if_cond_end: std::collections::HashMap<*const Stmt, u32>,
    def_brk: std::collections::HashSet<*const Stmt>,
    /// the label count where an if's end label was taken
    if_mid: std::collections::HashMap<*const Stmt, u32>,
    /// arms of a chain that ends the then-block of an if without else
    noelse_tail: std::collections::HashSet<*const Stmt>,
    /// labels numbered in the late pass (placeholders), the count so far
    late_ph: u32,
    /// the last statement a `++g` (a switch on g may follow on its line)
    pre_step: Option<((*const std::cell::RefCell<Var>, bool), u32)>,
    /// a loop led by `if (c) break;`: its break label made by that if
    brk_mid: bool,
    brk_aft: bool,
    /// the switch being compiled (its line), for its unreached cases
    sw_cur: Option<u32>,
    /// the false target of the next leaf test (a chain's shared lead)
    lead_fail: Option<String>,
    /// a loop's break label placed at its end
    end_brk: Option<(*const Stmt, String)>,
    /// loops whose first test is made (by their bodies)
    tail_loops: std::collections::HashSet<*const Stmt>,
    ret_known: std::collections::HashMap<*const Stmt, i64>,
    /// every return gives the same local: loaded once, at the exit
    ret_same: bool,
    ret_same_e: Option<Expr>,
    loop_first: Option<*const Stmt>,
    this_loop: Option<*const Stmt>,
    /// the late labels' count before this function
    late_ph0: u32,
    /// generating a function in the late pass
    in_late: bool,
    /// loops made whose first test is known to pass
    known_loops: u32,
    loops_left: u32,
    fold_sz: u32,
    pre_at: Option<*const Stmt>,
    /// a loop body's last if, left by a break: its false branch to the step
    cont_tail: Option<*const Stmt>,
    empty_if: bool,
    /// (inside a chain decided whole by known conditions)
    kc_in: bool,
    /// placeholder labels of guarded loops so far
    guard_ph: u32,
    aw_pend: Vec<String>,
    m: Model,
    out: Vec<Line>,
    label_n: u32,
    local_n: u32,
    f: Option<Fn>,
    helpers: Vec<String>,
    strings: Vec<String>,
    /// (code put back past every line marker in a row)
    before_all: Option<u32>,
    /// (storing into a bit-field)
    in_bf_store: bool,
    static_labels: HashMap<u32, String>,
    dbg: Dbg,
    dbg_on: bool,
    code_section: String,
}

pub fn generate(cfg: &Config, unit: &Unit, files: &[String], stem: &str, m: &Model) -> String {
    let mut g = Gen {
        cfg,
        m: m.clone(),
        out: vec![],
        label_n: 20,
            extra_at: vec![],
            cond_depth: 0,
            pre_dst: None,
            chain_inner: false,
            cse_last: Default::default(),
            node_label: HashMap::new(),
            owner: vec![],
            roots: vec![],
            spine_child: false,
            cond_other: None,
            value_cmp: false,
            adb_long: false,
            far_ix: false,
            ctemp_made: vec![],
            incdec_prefix: false,
            init_res: vec![],
            far_secs: 0,
            cinit_res: vec![],
            last_exit: String::new(),
            bit_narrow: false,
            switch_ends: Default::default(),
            nls: 0,
            nlab: 0,
            level_over: None,
            loop_pre: Default::default(),
            if_post: Default::default(),
            brk_next: Default::default(),
            brk_ph: 0,
            pd_loop: false,
            orx_ctx: None,
            orx_cond: std::ptr::null(),
            sj_and: Default::default(),
            bab_skip: false,
            ne_none: Default::default(),
            if_cond_end: Default::default(),
            def_brk: Default::default(),
            if_mid: Default::default(),
            noelse_tail: Default::default(),
            late_ph: 0,
            pre_step: None,
            brk_mid: false,
            brk_aft: false,
            sw_cur: None,
            lead_fail: None,
            end_brk: None,
            tail_loops: Default::default(),
            ret_known: Default::default(),
            ret_same: false,
            ret_same_e: None,
            loop_first: None,
            this_loop: None,
            late_ph0: 0,
            in_late: false,
            known_loops: 0,
            loops_left: 0,
            fold_sz: 0,
            pre_at: None,
            cont_tail: None,
            empty_if: false,
            kc_in: false,
            guard_ph: 0,
            aw_pend: vec![],
            rw0_skip: false,
            reuse_ok: false,
            free_mask: 0,
            ix_r1: None,
            pend: 0,
            fork: 0,
            taken_mask: 0,
            str_ls: HashMap::new(),
            sw_regs: HashMap::new(),
            sw_reg: String::new(),
            sw_bf4: false,
            swv_regs: HashMap::new(),
            swv_reg: None,
            templates: vec![],
            var_key: HashMap::new(),
            ptr_reg: None,
            field_store: false,
            narrow_field: false,
            narrow_loads: false,
            far_keys: HashMap::new(),
            pre_shift: None,
            rt: 0,
            dead_locals: Default::default(),
            prev_stmt: None,
            switch_line: None,
            sw_brk: Default::default(),
            ix_gmem: None,
            sw_dead: Default::default(),
            sunk: vec![],
            promoted: vec![],
            in_a: Default::default(),
            ina_ext: usize::MAX,
            in_a_wide: Default::default(),
            else_if: 0,
            elb_pend: None,
            last_stmt: false,
            kf_tail: None,
            last_real: false,
            rv_narrow: false,
            far_member_off: None,
            far_member_used: false,
            ix_var: None,
            var_lines: Default::default(),
            block_defs: vec![],
            loop_defs: vec![],
            cond_defs: HashMap::new(),
            expr_at: 0,
            init_at: None,
            scalars: Default::default(),
            gscalar_regs: vec![],
            frame_tmps: vec![],
            far_base: None,
            fn_leaf: false,
            reg_vars: Default::default(),
            csb_copy: Default::default(),
        f16: crate::cpu_family(cfg).as_deref() == Some("FMC16F"),
        r0_k: None,
        load_only: false,
        inf_src: None,
        inf_last: 0,
        inf_name: files.first().cloned().unwrap_or_default(),
        inf_pos: 0,
        inf_lines: unit.tok_lines.clone(),
        local_n: 50000,
        f: None,
        helpers: vec![],
        strings: vec![],
            before_all: None,
            in_bf_store: false,
        static_labels: HashMap::new(),
        dbg: Dbg::new(),
        dbg_on: cfg.debug,
        code_section: format!("CODE_{}", stem),
    };
    if !m.far_code {
        g.code_section = "CODE".into();
    }
    F16.store(g.f16, std::sync::atomic::Ordering::Relaxed);
    FAR_DATA.store(g.m.far_data, std::sync::atomic::Ordering::Relaxed);
    if cfg.inf.as_deref() == Some("SRCIN") {
        let b = std::fs::read(&files[0]).unwrap_or_default();
        let t = String::from_utf8_lossy(&b).to_string();
        g.inf_src = Some(t.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect());
    }
    g.unit(unit, files, stem)
}

fn lib_name(cfg: &Config) -> String {
    let cpu = cfg.cpu.to_ascii_uppercase();
    let series = match crate::cpu_family(cfg).as_deref() {
        Some("FMC16LX") => "905",
        Some("FMC16F") => "902",
        Some(_) => "907",
        None if cpu.starts_with("MB902") => "902",
        None if cpu.starts_with("MB904") => "904",
        None if cpu.starts_with("MB907") || cpu.starts_with("MB90F7") => "907",
        None => "905",
    };
    let m = match cfg.model.as_str() {
        "MEDIUM" => "m",
        "COMPACT" => "c",
        "LARGE" => "l",
        _ => "s",
    };
    // -ramconst: the libraries built for it (small and medium)
    let r = if cfg.ramconst && matches!(m, "s" | "m") { "r" } else { "" };
    format!("lib{}{}{}.lib", series, m, r)
}

impl<'a> Gen<'a> {
    fn emit(&mut self, op: &str, args: &str) {
        if let Ok(w) = std::env::var("DBGEMITBT") {
            if format!("{} {}", op, args) == w {
                eprintln!("{}", std::backtrace::Backtrace::force_capture());
            }
        }
        if std::env::var("TRAPI").map_or(false, |t| t == format!("{} {}", op, args)) { eprintln!("{}", std::backtrace::Backtrace::force_capture()); }
        // F2MC-16F: a shift count as an immediate (the count held back)
        if self.f16 {
            if op == "MOV" && args.starts_with("R0, #") && self.r0_k.is_none() {
                self.r0_k = Some(args[5..].to_string());
                return;
            }
            if let Some(k) = self.r0_k.take() {
                if args == "A, R0" && matches!(op, "LSLW" | "LSRW" | "ASRW" | "LSLL" | "LSRL" | "ASRL") {
                    self.emit(op, &format!("A, #{}", k));
                    return;
                }
                self.emit("MOV", &format!("R0, #{}", k));
                self.r0_k = None;
            }
        }
        if std::env::var("DBGEMIT").is_ok() { eprintln!("EMIT {} {}", op, args); }
        if let Some(t) = std::env::var_os("FCC_TRACE") {
            if t.to_str() == Some(&format!("{} {}", op, args)) {
                eprintln!("{}", std::backtrace::Backtrace::force_capture());
            }
        }
        if self.f.is_some() && !self.reuse_ok {
            self.check_clobber(op, args);
        }
        if self.f.is_some() && matches!(op, "CALLP" | "CALL") && (args.starts_with('_') || args.starts_with('@')) {
            // RW4 and RW5 are not kept by a called function
            let live4 = self.rt > 4 && self.free_mask & (1 << 4) == 0;
            let live5 = self.rt > 5 && self.free_mask & (1 << 5) == 0;
            if live4 || live5 {
                if std::env::var_os("FCC_CLOBBER").is_some() {
                    eprintln!("CALL-CLOBBER rt={} {} {}", self.rt, op, args);
                }
                self.out.push(Line::Ins("???".into(), "RW4/RW5 held across a call".into()));
            }
        }
        self.out.push(Line::Ins(op.to_string(), args.to_string()));
    }
    /// A write to a register that holds a value (below `rt`): refused, as
    /// it would lose the value.
    fn check_clobber(&mut self, op: &str, args: &str) {
        self.check_rl2(op, args);
        let dst = args.split(',').next().unwrap_or("").trim();
        let regs: Vec<usize> = match op {
            "MOVW" => dst.strip_prefix("RW").and_then(|n| n.parse::<usize>().ok()).map(|n| vec![n]).unwrap_or_default(),
            "MOVL" => dst.strip_prefix("RL").and_then(|n| n.parse::<usize>().ok()).map(|n| vec![2 * n, 2 * n + 1]).unwrap_or_default(),
            // R0 is RW4's low byte
            "MOV" if dst == "R0" => vec![4],
            _ => vec![],
        };
        let rt = self.rt;
        let taken = self.taken_mask;
        let live = |r: usize| taken & (1 << r) != 0 || match r {
            0 => rt > 0,
            1 => rt > 1,
            4..=7 => rt > r,
            _ => false,
        };
        let skip0 = self.rw0_skip;
        let free = self.free_mask;
        if regs.iter().any(|r| live(*r) && !(skip0 && *r == 0) && free & (1 << r) == 0) {
            if std::env::var_os("FCC_CLOBBER").is_some() {
                let l = self.out.iter().rev().find_map(|l| if let Line::Dbg(l) = l { if l.starts_with("._LINE") { Some(l.clone()) } else { None } } else { None });
                eprintln!("CLOBBER? rt={} {} {} at {:?}", rt, op, args, l);
            }
            self.out.push(Line::Ins("???".into(), format!("{} {} overwrites a held register", op, args)));
        }
    }
    /// Values pending in RW4/RW5 (written, not yet read): a second write,
    /// or a call (which does not keep them), before the read is refused.
    fn check_rl2(&mut self, op: &str, args: &str) {
        fn bits(o: &str) -> u8 {
            let mut m = 0;
            for (k, b) in [("RL2", 0x30u8), ("RW4", 0x10), ("RW5", 0x20), ("R0", 0x10), ("R1", 0x10), ("R2", 0x20), ("R3", 0x20)] {
                let mut i = 0;
                while let Some(j) = o[i..].find(k) {
                    let at = i + j;
                    let before = o[..at].chars().last();
                    let after = o[at + k.len()..].chars().next();
                    if !before.map_or(false, |c| c.is_ascii_alphanumeric() || c == '_') && !after.map_or(false, |c| c.is_ascii_alphanumeric() || c == '_') {
                        m |= b;
                    }
                    i = at + k.len();
                }
            }
            m
        }
        if std::env::var_os("FCC_PEND").is_some() {
            eprintln!("pend={:#04x} fork={:#04x} | {} {}", self.pend, self.fork, op, args);
        }
        let mut parts = args.splitn(2, ',');
        let dst = parts.next().unwrap_or("").trim();
        let src = parts.next().unwrap_or("").trim();
        let helper = |t: &str| matches!(t, "MULL" | "MULUL" | "DIVL" | "DIVUL" | "MODL" | "MODUL");
        let call = matches!(op, "CALLP" | "CALL");
        let plain_mov = matches!(op, "MOV" | "MOVW" | "MOVL" | "MOVEA" | "MOVN" | "MOVX" | "POPW");
        // reads
        // (a bank-prefixed address is memory too)
        let dst_mem = dst.starts_with('@') || dst.contains(":@");
        let mut rd = bits(src);
        if !plain_mov || dst_mem {
            rd |= bits(dst);
        }
        if call && helper(dst) {
            rd |= 0x30;
        }
        if op == "PUSHW" {
            rd |= bits(dst);
        }
        self.pend &= !rd;
        // writes
        let wr = if call {
            if matches!(dst, "DIVW" | "MODW") { 0 } else { 0x30 }
        } else if dst_mem || op == "PUSHW" || matches!(op, "CMP" | "CMPW" | "CMPL" | "CBNE" | "CWBNE" | "CBEQ" | "CWBEQ") {
            0
        } else if op == "DIVUW" || op == "DIVU" {
            bits(src)
        } else {
            bits(dst)
        };
        if self.pend & wr != 0 {
            if std::env::var_os("FCC_CLOBBER").is_some() {
                eprintln!("CLOBBER? pending {:#x}: {} {}", self.pend, op, args);
            }
            self.out.push(Line::Ins("???".into(), format!("{} {} overwrites a pending RW4/RW5", op, args)));
            self.pend = 0;
            return;
        }
        if call && wr != 0 {
            self.pend = 0;
        } else {
            self.pend |= wr;
        }
        if op == "RETP" || op == "RET" {
            self.pend = 0;
        }
    }

    fn emit0(&mut self, op: &str) {
        self.out.push(Line::Ins(op.to_string(), String::new()));
    }
    /// -O 3, late: a label whose only code is a jump to placeholder `ph`:
    /// the placeholder takes that label's number (label and jump dropped).
    fn thread_ph(&mut self, ph: &str, from: usize) -> Option<String> {
        if !self.in_late || std::env::var("LTHR").is_err() {
            return None;
        }
        let mut found = None;
        for i in from..self.out.len() {
            if let Line::Label(x) = &self.out[i] {
                if !x[2..].parse::<u32>().map_or(false, |k| k < 50000) {
                    continue;
                }
                if !self.f.as_ref().map_or(false, |f| f.case_labels.values().any(|v| v == x)) {
                    continue;
                }
                let j = (i + 1..self.out.len()).find(|&j| !matches!(self.out[j], Line::Dbg(_)));
                if let Some(j) = j {
                    if matches!(&self.out[j], Line::Br(o, _, t) if o == "BRA" && t == ph) {
                        found = Some((i, j, x.clone()));
                        break;
                    }
                }
            }
        }
        let (i, j, x) = found?;
        if std::env::var("DBGL").is_ok() { eprintln!("thread {} -> {}", ph, x); }
        self.out.remove(j);
        self.out.remove(i);
        for l in self.out.iter_mut() {
            match l {
                Line::Label(t) | Line::Br(_, _, t) if *t == ph => *t = x.clone(),
                Line::Ins(o, a) if o == ".DATA.H" && *a == ph => *a = x.clone(),
                _ => {}
            }
        }
        Some(x)
    }
    fn label(&mut self, l: &str) {
        self.out.push(Line::Label(l.to_string()));
    }
    fn br(&mut self, op: &str, l: &str) {
        // the other arm starts from the state at the condition's branch
        if op == "BRA" {
            self.pend = self.fork;
        } else {
            self.fork = self.pend;
        }
        if op == "BRA" {
            // a jump that cannot be reached: the original numbers a label for it
            let prev = self.out.iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
            if let Some(Line::Br(p, _, t0)) = prev {
                if p == "BRA" && !(std::env::var("NOEXITLEND").is_err() && self.in_late && t0 == l && self.f.as_ref().map_or(false, |f| f.exit == l)) && !(std::env::var("NODEFBRK").is_err() && self.in_late && t0 == l && l == "L_69998") && !(l == "L_66998") && !(std::mem::take(&mut self.bab_skip) && (self.f.as_ref().map_or(false, |f| f.exit == *t0))) {
                    if std::env::var("DBGL").is_ok() { eprintln!("label {} BRA-after-BRA {}", self.label_n, l); }
                    self.label_n += 1;
                }
            }
        }
        self.out.push(Line::Br(op.to_string(), String::new(), l.to_string()));
    }
    /// -INF: the parser reads to line `t`: each new line with tokens
    /// printed, or `t` again (once a label intervened).
    /// The operand of a value only read (F2MC-16F: a far address may be
    /// left in A, as RegL(0xff, d)).
    fn read_operand(&mut self, e: &Expr) -> Mem {
        self.load_only = self.f16;
        let m = self.address_operand(e);
        self.load_only = false;
        m
    }
    fn read_mem(&mut self, m: &Mem, ty: &Ty) {
        match m {
            Mem::RegL(0xff, d) => self.far_read(*d, ty),
            m => self.load_mem(m, ty),
        }
    }

    /// A value read from the 32-bit address in A (plus `d`): on the
    /// F2MC-16F straight from A, otherwise through RL0.
    fn far_read(&mut self, d: i32, ty: &Ty) {
        if !self.f16 {
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.load_mem(&Mem::RegL(0, d), ty);
            return;
        }
        if d != 0 {
            self.emit("ADDL", &format!("A, #{}", d));
        }
        let ins = match (ty.size(&self.m), ty.is_signed()) {
            (1, true) => "MOVPX",
            (1, false) => "MOVP",
            (4, _) => "MOVPL",
            _ => "MOVPW",
        };
        self.emit(ins, "A, @A");
    }

    /// -INF: the lines up to `t` read (none printed again)
    fn inf_read(&mut self, t: u32) {
        if self.cfg.inf.is_some() && t != 0 {
            self.out.push(Line::Dbg(format!("\u{3}P{}", t)));
        }
    }
    fn inf_sync(&mut self, t: u32) {
        if self.cfg.inf.is_some() && t != u32::MAX && t != 0 {
            self.out.push(Line::Dbg(format!("\u{3}S{}", t)));
        }
    }

    /// -INF: the markers turned into comments (after unused labels went)
    fn inf_resolve(&mut self, lines: Vec<Line>) -> Vec<Line> {
        if self.cfg.inf.is_none() {
            return lines;
        }
        let mut out = Vec::with_capacity(lines.len());
        for l in lines {
            match &l {
                Line::Dbg(d) if d.starts_with('\u{3}') => {
                    let (kind, t) = (d.as_bytes()[1], d[2..].parse::<u32>().unwrap_or(0));
                    let ks: Vec<u32> = match kind {
                        b'F' => {
                            self.inf_pos = t;
                            self.inf_last = 0;
                            vec![t]
                        }
                        b'O' if t > self.inf_pos => vec![t],
                        b'O' => vec![],
                        _ if t > self.inf_pos => self.inf_lines.range(self.inf_pos + 1..=t).cloned().collect(),
                        b'P' => vec![],
                        _ => vec![t],
                    };
                    for k in ks {
                        if k != self.inf_last {
                            out.push(Line::Dbg(format!("\u{2};;;;\t {}", self.inf_text(k))));
                            self.inf_last = k;
                        }
                    }
                    self.inf_pos = self.inf_pos.max(t);
                }
                Line::Label(_) => {
                    self.inf_last = 0;
                    out.push(l);
                }
                _ => out.push(l),
            }
        }
        out
    }
    fn inf_text(&self, n: u32) -> String {
        match &self.inf_src {
            // (at most 69 characters of it)
            Some(src) => src.get(n as usize - 1).map(|l| l.chars().take(69).collect()).unwrap_or_default(),
            None => format!("{}, line {}", self.inf_name, n),
        }
    }
    fn new_label(&mut self) -> String {
        let n = self.label_n;
        if std::env::var("DBGL").is_ok() { eprintln!("label {} {}", n, std::backtrace::Backtrace::force_capture().to_string().lines().filter(|l| l.contains("codegen.rs")).skip(1).take(3).map(|l| l.trim().to_string()).collect::<Vec<_>>().join(" ")); }
        self.label_n += 1;
        format!("L_{}", n)
    }
    fn new_local_label(&mut self) -> String {
        self.local_n += 1;
        format!("L_{}", self.local_n)
    }
    /// optimized: the line a ?:'s arms repeat (the statement's)
    fn arm_line(&self) -> Option<u32> {
        if self.level() == 0 || std::env::var("NOARML").is_ok() {
            return None;
        }
        self.out.iter().rev().find_map(|l| match l {
            Line::Dbg(d) if d.trim_start_matches('\u{0}').starts_with("._LINE\t0, ") => d.trim_start_matches('\u{0}')[10..].parse::<u32>().ok(),
            _ => None,
        })
    }

    fn line(&mut self, n: u32) {
        if PA_LINE.with(|p| p.take()) == Some(n) {
            return;
        }
        if std::env::var("DBGL").ok().and_then(|x| x.parse::<u32>().ok()) == Some(n) {
            eprintln!("{}", std::backtrace::Backtrace::force_capture());
        }
        // -INF: the lines read before the statement's
        if self.cfg.inf.is_some() {
            self.out.push(Line::Dbg(format!("\u{3}P{}", n - 1)));
        }
        // kept without -g too (statement boundaries), but not printed
        let mark = if self.dbg_on { "" } else { "\u{0}" };
        self.out.push(Line::Dbg(format!("{}._LINE\t0, {}", mark, n)));
        self.inf_sync(n);
        if !self.sunk.is_empty() {
            for e in std::mem::take(&mut self.sunk) {
                self.effect(&e);
            }
        }
    }
    fn dbgl(&mut self, s: String) {
        if self.dbg_on {
            self.out.push(Line::Dbg(s));
        }
    }
    /// Moves A into the next free temporary register (not reserved).
    /// The next work register: RW2 and RW3 (the frame pointer) are
    /// skipped, RW1 is followed by RW4.
    fn bump(&mut self, n: usize) {
        self.rt += n;
        if (2..4).contains(&self.rt) {
            self.rt += 2;
        }
    }
    fn unbump(&mut self, n: usize) {
        self.rt -= n;
        if (2..4).contains(&self.rt) {
            self.rt -= 2;
        }
    }

    /// A into RWr (with the OPW A, RWr; MOVW RWr, A peephole).
    fn to_reg_at(&mut self, r: usize) {
        let saved = self.rt;
        self.rt = r;
        self.to_reg();
        self.rt = saved;
    }

    /// An element of a frame array with a computed index: the array's
    /// frame offset, the (scaled) index and a constant displacement.
    /// Far data: an element at a base (a far global's symbol, a local
    /// array, a far pointer variable) and a computed index.
    fn far_elem<'e>(&mut self, e: &'e Expr) -> Option<(FarBase, &'e Expr, i32)> {
        if let Some((s, i, d)) = far_indexed(e, &self.m) {
            return Some((FarBase::Sym(s), i, d));
        }
        if let Some((o, i, d)) = self.frame_index(e) {
            return Some((FarBase::Frame(o), i, d));
        }
        let ExprKind::Deref(p) = &e.kind else { return None };
        let (p0, d) = split_disp(p);
        let ExprKind::Bin(BinOp::Add, a, i) = &p0.kind else { return None };
        if !a.ty.is_far_ptr(&self.m) || const_of(i).is_some() {
            return None;
        }
        let m = self.mem_operand(a)?;
        Some((FarBase::Ptr(m), i, d))
    }

    fn far_base_add(&mut self, b: &FarBase, r: u32) {
        match b {
            FarBase::Sym(s) => {
                self.emit("MOVL", &format!("A, #{}", s));
                self.emit("ADDL", &format!("A, RL{}", r));
            }
            FarBase::Frame(o) => {
                self.emit("MOV", "A, USB");
                self.emit("MOVEA", &format!("A, {}", Mem::Frame(*o).fmt()));
                self.emit("ADDL", &format!("A, RL{}", r));
            }
            FarBase::Ptr(m) => {
                self.emit("MOVL", &format!("A, {}", m.fmt()));
                self.emit("ADDL", &format!("A, RL{}", r));
            }
        }
        self.emit("MOVL", &format!("RL{}, A", r));
    }

    fn frame_index<'e>(&mut self, l: &'e Expr) -> Option<(i32, &'e Expr, i32)> {
        let ExprKind::Deref(p) = &l.kind else { return None };
        let (p0, d) = split_disp(p);
        let ExprKind::Bin(BinOp::Add, a, idx) = &p0.kind else { return None };
        let ExprKind::Addr(x) = &strip_casts(a).kind else { return None };
        let Some(Mem::Frame(o)) = self.mem_operand(x) else { return None };
        let si = strip_casts(idx);
        if const_of(idx).is_some() || !self.m.far_data && self.mem_operand(si).is_some() && si.ty.size(&self.m) == 2 {
            return None;
        }
        Some((o, idx, d))
    }

    fn to_reg(&mut self) -> usize {
        let r = self.rt;
        self.use_reg(r);
        // OPW A, RWr; MOVW RWr, A  ->  OPW RWr, A
        if let Some(Line::Ins(op, args)) = self.out.last() {
            if matches!(op.as_str(), "ADDW" | "ANDW" | "ORW" | "XORW") && *args == format!("A, RW{}", r) {
                let op = op.clone();
                self.out.pop();
                self.emit(&op, &format!("RW{}, A", r));
                return r;
            }
        }
        self.emit("MOVW", &format!("RW{}, A", r));
        r
    }
    /// `a` into AH and `b` into AL: a computed `b` (more than one load,
    /// which would lose AH) with `a` held in a register meanwhile.
    fn pair(&mut self, a: &Expr, b: &Expr) {
        self.ev(a);
        if self.is_simple(b) {
            self.ev(b);
            return;
        }
        let r0 = self.to_reg();
        self.bump(1);
        self.ev(b);
        let r1 = self.to_reg();
        self.unbump(1);
        self.emit("MOVW", &format!("A, RW{}", r0));
        self.emit("MOVW", &format!("A, RW{}", r1));
    }

    /// `*p = f()` / `p[i] = f()` (p, i words in memory): the pointer and
    /// the index loaded into RW0, RW1 before the call.
    fn call_store(&mut self, l: &Expr, r: &Expr) -> bool {
        // (through narrowing casts)
        let mut c = r;
        while let ExprKind::Cast(x, _) = &c.kind {
            if x.ty.is_float() || c.ty.is_float() || c.ty.size(&self.m) > x.ty.size(&self.m) {
                break;
            }
            c = x;
        }
        let ExprKind::Call(..) = c.kind else { return false };
        if !matches!(r.ty.size(&self.m), 1 | 2) || l.ty.is_float() || l.ty.is_struct() || !matches!(l.ty.size(&self.m), 1 | 2) {
            return false;
        }
        if r.ty.size(&self.m) < l.ty.size(&self.m) {
            return false;
        }
        let ExprKind::Deref(p) = &l.kind else { return false };
        let word_mem = |g: &mut Self, x: &Expr| {
            x.ty.size(&g.m) == 2 && !x.ty.is_far_ptr(&g.m) && matches!(x.kind, ExprKind::Var(_)) && g.mem_operand(x).is_some()
        };
        let (pm, im) = match &p.kind {
            ExprKind::Var(_) if word_mem(self, p) => (self.mem_operand(p).unwrap(), None),
            ExprKind::Bin(BinOp::Add, b, i) if l.ty.size(&self.m) == 1 && word_mem(self, b) && word_mem(self, i) => {
                (self.mem_operand(b).unwrap(), Some(self.mem_operand(i).unwrap()))
            }
            _ => return false,
        };
        self.use_reg(0);
        self.emit("MOVW", &format!("RW0, {}", pm.fmt()));
        if let Some(im) = &im {
            self.use_reg(1);
            self.emit("MOVW", &format!("RW1, {}", im.fmt()));
        }
        self.rt = if im.is_some() { 4 } else { 1 };
        self.call(c);
        self.rt = 0;
        if im.is_some() {
            self.use_reg(4);
            self.emit("MOVW", "RW4, A");
            self.emit("MOVW", "A, RW0");
            self.emit("ADDW", "A, RW1");
            self.emit("MOVW", "RW0, A");
            self.emit("MOVW", "A, RW4");
        }
        let st = if l.ty.size(&self.m) == 1 { "MOV" } else { "MOVW" };
        self.emit(st, "@RW0, A");
        true
    }

    /// RW0 is about to count a struct copy: it must not hold a value.
    fn rw0_count(&mut self) {
        if self.rt > 0 && !self.rw0_skip {
            self.emit("???", "RW0 live across a struct copy");
        }
    }
    fn use_reg(&mut self, r: usize) {
        if let Some(f) = self.f.as_mut() {
            f.used[r] = true;
        }
    }
    fn helper(&mut self, h: &str) {
        if !self.helpers.iter().any(|x| x == h) {
            self.helpers.push(h.to_string());
        }
    }
    /// A library helper: always called far.
    fn call_op(&self) -> &'static str {
        "CALLP"
    }
    /// A user function: by the memory model.
    fn user_call_op(&self) -> &'static str {
        if self.m.far_code { "CALLP" } else { "CALL" }
    }

    // ------------------------------------------------------------ unit

    fn unit(&mut self, unit: &Unit, files: &[String], stem: &str) -> String {
        for v in &unit.globals {
            let vb = v.borrow();
            if !vb.ty.is_func() && !vb.ty.is_array() && (!vb.ty.is_struct() || std::env::var("NOSTRKILL").is_err()) {
                self.scalars.insert(format!("_{}", vb.name));
            }
        }
        let mut text = String::new();
        let mut head = String::new();
        if self.dbg_on {
            let model = match self.cfg.model.as_str() {
                "MEDIUM" => "M",
                "COMPACT" => "C",
                "LARGE" => "L",
                _ => "S",
            };
            let _ = writeln!(head, "\t._LANGUAGE\tC_FFMC-16, N, {}, {}", model, if self.m.far_data { "F" } else { "N" });
            // main file, then the others in reverse order of first inclusion
            let _ = writeln!(head, "\t._FILE\t\"{}\", 0", files[0]);
            let mut k = 1;
            for f in files[1..].iter().rev() {
                let _ = writeln!(head, "\t._FILE\t\"{}\", {}", f, k);
                k += 1;
            }
            let _ = writeln!(head, "\t._FILE\t\"{}\", {}", self.cfg.temp_i, k);
            self.dbg.header(&mut head);
            // tags and typedefs in declaration order; tag ids in that order
            let mut tdefs = String::new();
            for d in &unit.decls {
                match d {
                    crate::parse::DeclEv::Tag(t) => {
                        if t.borrow().complete {
                            self.dbg.tag_def(&mut tdefs, t, &self.m);
                        }
                    }
                    crate::parse::DeclEv::Typedef(name, ty) => {
                        let mut pre = String::new();
                        let (id, tail) = self.dbg.type_ref(&mut pre, ty, &self.m);
                        tdefs.push_str(&pre);
                        let _ = writeln!(tdefs, "\t._SYMBOL\t\"{}\", Y, {}", name, id);
                        tdefs.push_str(&tail);
                    }
                }
            }
            head.push_str(&tdefs);
            self.dbg.local = true;
        }
        let _ = writeln!(head, "\t.PROGRAM\t{}", stem);
        let _ = writeln!(head, "\t.LIBRARY\t\"{}\"", lib_name(self.cfg));
        if !unit.intvects.is_empty() {
            let mut tab: std::collections::BTreeMap<u32, String> = std::collections::BTreeMap::new();
            for (f, n, _) in &unit.intvects {
                tab.insert(0xFFFFFC - 4 * n, f.clone());
            }
            let lo = *tab.keys().next().unwrap();
            let _ = writeln!(head, "\n\t.SECTION\tINTVECT, CONST, LOCATE=H'{:06X}", lo);
            let mut next = None;
            for (a, f) in &tab {
                if next != Some(*a) && *a != 0xFFFC00 {
                    let _ = writeln!(head, "\t.ORG\tH'{:06X}", a);
                }
                let _ = writeln!(head, "\t.DATA.L\t_{}", f);
                next = Some(a + 4);
            }
        }
        text.push_str(&head);


        // functions
        let mut code = String::new();
        let mut first_code = true;
        // (-O 3 and up, not -K SIZE: a function with a loop is generated
        // again after the last one, that version kept)
        let late_on = self.level() >= 3 && !self.cfg.kopts.iter().any(|k| k == "SIZE") && std::env::var("NOLATE").is_err();
        let mut late: Vec<(usize, usize, &Func, u32, u32)> = vec![];
        self.late_ph = 0;
        for it in &unit.items {
            match it {
                TopItem::Func(f) => {
                    // labels given while the function is read
                    for l in &f.locals {
                        let st = l.borrow().storage;
                        if st == Storage::Static {
                            self.alloc_var(l);
                        } else if let Some(i @ Init::List(_)) = &l.borrow().init {
                            self.alloc_init_strs(i);
                        }
                    }
                    self.out.clear();
                    let ph0 = self.late_ph;
                    self.late_ph0 = ph0;
                    let ln0 = self.local_n;
                    // (a function generated again later: its first pass as
                    // -O 1's, a label fewer for each loop)
                    let first = late_on && late_loop(&f.body) && std::env::var("NOLATE1").is_err();
                    if first {
                        self.level_over = Some(1);
                    }
                    self.known_loops = 0;
                    self.func(f);
                    if first {
                        self.level_over = None;
                        if std::env::var("KNOWNONLY").is_err() {
                            self.label_n -= count_loops(&f.body);
                        } else {
                            // (a label fewer for each loop whose first test
                            // is known to pass)
                            self.label_n -= self.known_loops;
                        }
                    }
                    let mut lines = std::mem::take(&mut self.out);
                    if !self.dbg_on {
                        let mut ends = std::mem::take(&mut self.switch_ends);
                        ends.insert(self.last_exit.clone());
                        lines = drop_jumps_to_next(lines, &ends);
                    }
                    if first_code {
                        let _ = writeln!(code, "\n\t.SECTION\t{}, CODE, ALIGN=1", self.code_section);
                        first_code = false;
                    }
                    let lines = relax(lines, self.level() >= 1);
                    let lines = self.inf_resolve(lines);
                    let at = code.len();
                    let mut text = render(&lines);
                    // (a function's late labels numbered from its last back)
                    if std::env::var("NOSINKCMPD").is_err() && self.late_ph > ph0 + 1 {
                        let n = self.late_ph - ph0;
                        for i in 1..=n {
                            text = replace_label(&text, &format!("L_{}", LATE_BASE + ph0 + i), &format!("L_{}", LATE_BASE + 5000 + ph0 + n + 1 - i));
                        }
                        for i in 1..=n {
                            text = replace_label(&text, &format!("L_{}", LATE_BASE + 5000 + ph0 + i), &format!("L_{}", LATE_BASE + ph0 + i));
                        }
                    }
                    code.push_str(&text);
                    if late_on && late_loop(&f.body) {
                        late.push((at, code.len(), f, 0, ln0));
                    } else if self.late_ph > ph0 {
                        late.push((at, code.len(), f, self.late_ph - ph0, ln0));
                    }
                }
                TopItem::Asm(s) => {
                    code.push_str(s);
                }
                TopItem::Var(v) => self.alloc_var(v),
                _ => {}
            }
        }
        if !late.is_empty() {
            // each again, in order; its text replaced (or its late labels
            // numbered)
            let mut redo: Vec<(usize, usize, String)> = vec![];
            let mut ph = 0u32;
            for (at, end, f, nph, ln0) in &late {
                let (at, end) = (*at, *end);
                if *nph > 0 {
                    // (only its late labels numbered)
                    let mut t = code[at..end].to_string();
                    for _ in 0..*nph {
                        ph += 1;
                        let from = format!("L_{}", LATE_BASE + ph);
                        let to = format!("L_{}", self.label_n);
                        self.label_n += 1;
                        t = replace_label(&t, &from, &to);
                    }
                    redo.push((at, end, t));
                    continue;
                }
                self.out.clear();
                self.in_late = true;
                // (its tables' labels the first pass's again)
                let ln_save = self.local_n;
                if std::env::var("NOLATETAB").is_err() {
                    self.local_n = *ln0;
                }
                crate::opt::IN_LATE.with(|l| l.set(true));
                self.func(f);
                if std::env::var("NOLATETAB").is_err() {
                    
                    self.local_n = ln_save.max(self.local_n);
                }
                crate::opt::IN_LATE.with(|l| l.set(false));
                self.in_late = false;
                let mut lines = std::mem::take(&mut self.out);
                if !self.dbg_on {
                    let mut ends = std::mem::take(&mut self.switch_ends);
                    ends.insert(self.last_exit.clone());
                    lines = drop_jumps_to_next(lines, &ends);
                }
                let lines = relax(lines, self.level() >= 1);
                let lines = self.inf_resolve(lines);
                redo.push((at, end, render(&lines)));
            }
            for (a, b, t) in redo.into_iter().rev() {
                code.replace_range(a..b, &t);
            }
        }

        let hdr = self.header_walk(unit, stem);
        text.push_str(&hdr);
        text.push_str(&code);

        // debug symbols of external variables
        if self.dbg_on {
            let mut s = String::new();
            for v in unit.globals.iter() {
                let vb = v.borrow();
                if vb.ty.is_func() {
                    continue;
                }
                let mut pre = String::new();
                let (id, tail) = self.dbg.type_ref(&mut pre, &vb.ty, &self.m);
                s.push_str(&pre);
                if vb.storage == Storage::Static {
                    // a file-scope static: by its local label
                    let lab = self.static_labels.get(&vb.id).cloned().unwrap_or_else(|| format!("_{}", vb.name));
                    let _ = writeln!(s, "\t._SYMBOL\t\"{}\", V, {}, S, \"{}\"", vb.name, id, lab);
                    s.push_str(&tail);
                    continue;
                }
                let k = if vb.defined { "E" } else { "I" };
                let _ = writeln!(s, "\t._SYMBOL\t\"{}\", V, {}, {}, \"_{}\"", vb.name, id, k, vb.name);
                s.push_str(&tail);
            }
            text.push_str(&s);
        }
        text.push_str("\t.END\n");
        text
    }

    fn section_name(&self, def: &str) -> String {
        for (d, n, _, _) in &self.cfg.sections {
            if d == def {
                return n.clone();
            }
        }
        def.to_string()
    }

    /// The symbol-table walk the original does before the code: extern
    /// declarations and data definitions, in its order.
    fn header_walk(&mut self, unit: &Unit, stem: &str) -> String {
        let mut s = String::new();
        let mut cur_sec = String::new();
        let mut far_const_started = false;
        // all file-level variables plus static locals
        let mut vars: Vec<VarRef> = unit.globals.iter().filter(|v| !v.borrow().ty.is_func()).cloned().collect();
        for it in &unit.items {
            if let TopItem::Var(v) = it {
                if !vars.iter().any(|x| Rc::ptr_eq(x, v)) {
                    vars.push(v.clone());
                }
            }
            if let TopItem::Func(f) = it {
                for l in &f.locals {
                    if l.borrow().storage == Storage::Static && !vars.iter().any(|x| Rc::ptr_eq(x, l)) {
                        vars.push(l.clone());
                    }
                }
            }
        }
        vars.sort_by_key(|v| std::cmp::Reverse(v.borrow().ord));
        let is_io = |v: &VarRef| v.borrow().ty.q & Q_IO != 0 && !v.borrow().defined;
        // io externs first, in declaration order
        let mut io: Vec<&VarRef> = vars.iter().filter(|v| is_io(v)).collect();
        io.reverse();
        for v in io {
            let _ = writeln!(s, "\t.GLOBAL\t_{}", v.borrow().name);
        }
        let rest: Vec<&VarRef> = vars.iter().filter(|v| !is_io(v)).collect();
        let (big, small): (Vec<&VarRef>, Vec<&VarRef>) = rest.into_iter().partition(|v| v.borrow().ty.align(&self.m) >= 2);
        // word-aligned: with the aligned local initializer images, in
        // reverse declaration order
        enum W<'a> { V(&'a VarRef), T(usize), S(u32, u32) }
        let tmpls = std::mem::take(&mut self.templates);
        let mut words: Vec<(u32, W)> = big.into_iter().map(|v| (v.borrow().ord, W::V(v))).collect();
        for (i, t) in tmpls.iter().enumerate() {
            if t.2.align(&self.m) >= 2 {
                words.push((t.1, W::T(i)));
            }
        }
        words.sort_by_key(|w| std::cmp::Reverse(w.0));
        // bytes: variables, strings and byte images, latest label first
        let mut ls: Vec<(u32, W)> = vec![];
        for (i, t) in tmpls.iter().enumerate() {
            if t.2.align(&self.m) < 2 {
                ls.push((t.0, W::T(i)));
            }
        }
        for (id, k) in self.str_ls.clone() {
            ls.push((k, W::S(id, k)));
        }
        ls.sort_by_key(|w| std::cmp::Reverse(w.0));
        // a variable follows the labels given after its declaration
        let mut bytes: Vec<(u32, W)> = vec![];
        let mut ls = ls.into_iter().peekable();
        for v in small {
            let c = match self.var_key.get(&v.borrow().id) {
                Some(c) if v.borrow().defined => *c,
                _ => {
                    // after the label of the last string read before it
                    let o = v.borrow().ord;
                    let n = unit.str_ords.iter().filter(|x| **x < o).count();
                    if n == 0 { 0 } else { self.str_ls.get(&(n as u32 - 1)).map_or(0, |k| k + 1) }
                }
            };
            while ls.peek().map_or(false, |l| l.0 >= c) {
                bytes.push(ls.next().unwrap());
            }
            bytes.push((0, W::V(v)));
        }
        bytes.extend(ls);
        for (_, w) in words.iter().chain(bytes.iter()) {
            match w {
                W::V(v) => self.walk_var(&mut s, v, &mut cur_sec, &mut far_const_started, stem),
                W::T(i) => {
                    let (k, _, ty, init) = &tmpls[*i];
                    // (far data: in the module's far constants)
                    let sec = if self.m.far_data { format!("CONST_{}", stem) } else { self.section_name("CONST") };
                    if cur_sec != sec {
                        let _ = writeln!(s, "\n\t.SECTION\t{}, CONST, ALIGN=2", sec);
                        cur_sec = sec;
                        if self.m.far_data && self.far_secs & 1 == 0 {
                            self.far_secs |= 1;
                            let _ = writeln!(s, "FAR_CONST_S:");
                        }
                    }
                    if ty.align(&self.m) >= 2 {
                        let _ = writeln!(s, "\n\t.ALIGN\t2");
                    }
                    let _ = writeln!(s, "LS_{}:", k);
                    let mut items = vec![];
                    self.flatten_init(&mut items, ty, Some(init));
                    for it in items {
                        let _ = writeln!(s, "{}", it);
                    }
                }
                W::S(id, k) => {
                    // (far data: in the module's far constants)
                    let sec = if self.m.far_data { format!("CONST_{}", stem) } else { self.section_name("CONST") };
                    if cur_sec != sec {
                        let _ = writeln!(s, "\n\t.SECTION\t{}, CONST, ALIGN=2", sec);
                        cur_sec = sec;
                        if self.m.far_data && self.far_secs & 1 == 0 {
                            self.far_secs |= 1;
                            let _ = writeln!(s, "FAR_CONST_S:");
                        }
                    }
                    if self.cfg.ramconst {
                        // in RAM: the image here, the space in CINIT
                        let _ = writeln!(s);
                        self.cinit_res.push(format!("LS_{}:", k));
                        self.cinit_res.push(format!("\t.RES.B\t{}", unit.strings[*id as usize].len() + 1));
                    } else {
                        let _ = writeln!(s, "LS_{}:\n", k);
                    }
                    let _ = writeln!(s, "\t.SDATA\t\"{}\"", sdata(&unit.strings[*id as usize], true));
                }
            }
        }
        // far data: its extent, for clearing at startup
        if self.far_secs & 4 != 0 {
            if cur_sec != format!("DATA_{}", stem) {
                let _ = writeln!(s, "\n\t.SECTION\tDATA_{}, DATA, ALIGN=2", stem);
            }
            let _ = writeln!(s, "FAR_DATA_E:");
            let _ = writeln!(s, "\n\t.SECTION\tDCLEAR, CONST, ALIGN=2\n\t.DATA.L\tFAR_DATA_S\n\t.DATA.H\tFAR_DATA_E - FAR_DATA_S");
        }
        // initialized variables: their space (the values are in DCONST)
        let mut cur_init = None;
        for l in std::mem::take(&mut self.init_res) {
            if let Some(m) = l.strip_prefix('\u{1}') {
                let far = m == "1";
                if cur_init != Some(far) {
                    cur_init = Some(far);
                    if far {
                        let _ = writeln!(s, "\n\t.SECTION\tINIT_{}, DATA, ALIGN=2", stem);
                        if self.far_secs & 8 == 0 {
                            self.far_secs |= 8;
                            let _ = writeln!(s, "FAR_INIT_S:");
                        }
                    } else {
                        let _ = writeln!(s, "\n\t.SECTION\t{}, DATA, ALIGN=2", self.section_name("INIT"));
                    }
                }
                continue;
            }
            let _ = writeln!(s, "{}", l);
        }
        if self.far_secs & 8 != 0 {
            let _ = writeln!(s, "\n\t.SECTION\tINIT_{}, DATA, ALIGN=2\nFAR_INIT_E:", stem);
            let _ = writeln!(s, "\n\t.SECTION\tDTRANS, CONST, ALIGN=2\n\t.DATA.L\tFAR_DCONST_S\n\t.DATA.L\tFAR_INIT_S\n\t.DATA.H\tFAR_INIT_E - FAR_INIT_S");
        }
        if !self.cinit_res.is_empty() {
            let _ = writeln!(s, "\n\t.SECTION\t{}, DATA, ALIGN=2", self.section_name("CINIT"));
            for l in std::mem::take(&mut self.cinit_res) {
                let _ = writeln!(s, "{}", l);
            }
        }
        // referenced extern functions, reverse declaration order
        let mut funcs: Vec<&VarRef> = unit.globals.iter().filter(|v| {
            let vb = v.borrow();
            vb.ty.is_func() && (vb.referenced || unit.intvects.iter().any(|(n, _, _)| **n == *vb.name)) && !vb.defined
        }).collect();
        funcs.sort_by_key(|v| std::cmp::Reverse(v.borrow().ord));
        for v in funcs {
            let _ = writeln!(s, "\t.GLOBAL\t_{}", v.borrow().name);
        }
        const ORDER: &[&str] = &[
            "DIVW", "MODW", "MULL", "DIVL", "MODL", "MULUL", "DIVUL", "MODUL", "FADD", "FSUB", "FMUL", "FDIV",
            "FADDL", "FSUBL", "FMULL", "FDIVL", "FCMP", "FCMPL", "FTEST", "FTESTL", "ITOF", "UITOF", "ITOD", "UITOD",
            "FTOI", "FTOUI", "DTOI", "DTOUI", "LTOF", "ULTOF", "LTOD", "ULTOD", "FTOL", "FTOUL", "DTOL", "DTOUL",
            "FTOD", "DTOF",
        ];
        let mut hs = self.helpers.clone();
        hs.sort_by_key(|h| ORDER.iter().position(|o| o == h).unwrap_or(999));
        for h in &hs {
            let name = match h.as_str() {
                "FSUB" => "FADD",
                "FSUBL" => "FADDL",
                h => h,
            };
            let _ = writeln!(s, "\t.GLOBAL\t{}", name);
        }
        s
    }

    /// A local's debug symbol, given at its declaration.
    fn local_symbol(&mut self, l: &VarRef) {
        if !self.dbg_on {
            self.inf_read(l.borrow().line);
            return;
        }
        let lb = l.borrow();
        let mut pre = String::new();
        self.dbg.inf_mark = self.cfg.inf.is_some() && std::env::var("NOTAGMARK").is_err();
        let (id, tail) = self.dbg.type_ref(&mut pre, &lb.ty, &self.m);
        self.dbg.inf_mark = false;
        // a type defined in the function: its definition first
        // (-INF: each followed by its own line)
        let mut marked = false;
        for t in pre.lines() {
            if t.starts_with('\u{3}') {
                self.out.push(Line::Dbg(t.to_string()));
                marked = true;
                continue;
            }
            self.dbgl(t.trim_start().to_string());
        }
        if !pre.is_empty() && !marked {
            // (-INF: the type read, the line printed before the symbol)
            self.inf_read(lb.line);
        }
        if lb.storage == Storage::Static {
            let lab = self.static_labels.get(&lb.id).cloned().unwrap_or_default();
            self.dbgl(format!("._SYMBOL\t\"{}\", V, {}, S, \"{}\"", lb.name, id, lab));
        } else if let Some(r) = self.reg_vars.get(&std::rc::Rc::as_ptr(l)) {
            self.dbgl(format!("._SYMBOL\t\"{}\", V, {}, R, \"VW{}\"", lb.name, id, r));
        } else {
            // (-O 1: a register candidate left in the frame, given as 0)
            let cand = std::env::var("NOSPILL0").is_err() && self.level() >= 1 && !lb.addr_taken && lb.ty.q & Q_VOLATILE == 0 && !lb.ty.is_float() && (lb.ty.is_integer() || lb.ty.is_ptr()) && lb.ty.size(&self.m) <= 4;
            self.dbgl(format!("._SYMBOL\t\"{}\", V, {}, A, {}", lb.name, id, if cand { 0 } else { lb.offset }));
        }
        for t in tail.lines() {
            self.dbgl(t.trim_start().to_string());
        }
        let line = lb.line;
        drop(lb);
        // -INF: its declaration's line after it
        self.inf_read(line);
    }

    fn alloc_ls(&mut self) -> u32 {
        let k = self.nls;
        self.nls += 1;
        self.nlab += 1;
        k
    }
    /// A string literal's label, given when first needed.
    fn ls_of(&mut self, id: u32) -> u32 {
        if let Some(k) = self.str_ls.get(&id) {
            return *k;
        }
        let k = self.alloc_ls();
        self.str_ls.insert(id, k);
        k
    }
    /// A variable's declaration: its LI_ label if static, then the
    /// strings of its initializer.
    fn alloc_var(&mut self, v: &VarRef) {
        let vb = v.borrow();
        if self.var_key.contains_key(&vb.id) {
            return;
        }
        self.var_key.insert(vb.id, self.nls);
        if vb.storage == Storage::Static && !vb.ty.is_func() {
            self.nlab += 1;
            self.static_labels.insert(vb.id, format!("LI_{}", self.nlab));
        }
        if let Some(i) = vb.init.clone() {
            drop(vb);
            self.alloc_init_strs(&i);
        }
    }
    fn alloc_init_strs(&mut self, i: &Init) {
        match i {
            Init::List(l) => {
                for x in l {
                    self.alloc_init_strs(x);
                }
            }
            Init::Expr(e) => {
                let mut ids = vec![];
                crate::ast::walk_expr(e, &mut |x| {
                    if let ExprKind::Str(id) = x.kind {
                        ids.push(id);
                    }
                });
                for id in ids {
                    self.ls_of(id);
                }
            }
            Init::Str(_) => {}
        }
    }

    fn walk_var(&mut self, s: &mut String, v: &VarRef, cur_sec: &mut String, far_started: &mut bool, stem: &str) {
        let vb = v.borrow();
        let label = match self.static_labels.get(&vb.id) {
            Some(l) => l.clone(),
            None => format!("_{}", vb.name),
        };
        if !vb.defined {
            let _ = writeln!(s, "\t.GLOBAL\t{}", label);
            return;
        }
        let ty = vb.ty.clone();
        let is_const = elem_q(&ty) & Q_CONST != 0;
        let far = ty.q & Q_FAR != 0;
        let (sec, kind) = if ty.q & Q_IO != 0 {
            ("IO".to_string(), "IO")
        } else if ty.q & Q_DIRECT != 0 {
            ("DIR".to_string(), "DIR")
        } else if is_const && vb.has_init {
            if far {
                (format!("CONST_{}", stem), "CONST")
            } else {
                (self.section_name("CONST"), "CONST")
            }
        } else if vb.init.is_some() {
            // initialized: the values in DCONST, the space in INIT
            if far {
                (format!("DCONST_{}", stem), "CONST")
            } else {
                (self.section_name("DCONST"), "CONST")
            }
        } else if far {
            (format!("DATA_{}", stem), "DATA")
        } else {
            (self.section_name("DATA"), "DATA")
        };
        if *cur_sec != sec {
            let _ = writeln!(s, "\n\t.SECTION\t{}, {}, ALIGN=2", sec, kind);
            *cur_sec = sec.clone();
            if far {
                let (bit, lab) = if is_const && vb.has_init {
                    (1, "FAR_CONST_S")
                } else if vb.init.is_some() {
                    (2, "FAR_DCONST_S")
                } else {
                    (4, "FAR_DATA_S")
                };
                if self.far_secs & bit == 0 {
                    self.far_secs |= bit;
                    let _ = writeln!(s, "{}:", lab);
                }
            }
        }
        let _ = far_started;
        if ty.align(&self.m) >= 2 {
            let _ = writeln!(s, "\n\t.ALIGN\t2");
        }
        // -ramconst: a const object lives in RAM too (its image in CONST,
        // its space in CINIT)
        let ram_const = is_const && vb.has_init && self.cfg.ramconst && !far && kind == "CONST";
        if kind == "CONST" && (!is_const || ram_const) {
            let res = if ram_const { std::mem::take(&mut self.cinit_res) } else { std::mem::take(&mut self.init_res) };
            let saved = std::mem::replace(&mut self.init_res, res);
            let mut items = vec![];
            self.flatten_init(&mut items, &ty, vb.init.as_ref());
            for it in &items {
                let _ = writeln!(s, "{}", it);
            }
            if !ram_const {
                // (which INIT section: a marker for the header walk)
                self.init_res.push(format!("\u{1}{}", if far { 1 } else { 0 }));
            }
            if ty.align(&self.m) >= 2 {
                self.init_res.push("\t.ALIGN\t2".into());
            }
            if !self.static_labels.contains_key(&vb.id) {
                self.init_res.push(format!("\t.GLOBAL\t{}", label));
            }
            self.init_res.push(format!("{}:", label));
            for it in items_res(&items) {
                self.init_res.push(it);
            }
            let res = std::mem::replace(&mut self.init_res, saved);
            if ram_const { self.cinit_res = res } else { self.init_res = res }
            return;
        }
        if !self.static_labels.contains_key(&vb.id) {
            let _ = writeln!(s, "\t.GLOBAL\t{}", label);
        }
        let _ = writeln!(s, "{}:", label);
        match &vb.init {
            Some(init) if is_const => {
                let mut items = vec![];
                self.flatten_init(&mut items, &ty, Some(init));
                for it in items {
                    let _ = writeln!(s, "{}", it);
                }
            }
            _ => {
                let _ = writeln!(s, "\t.RES.B\t{}", ty.size(&self.m));
            }
        }
    }

    /// The space of an initialized variable: one directive per scalar.
    fn flatten_res(&mut self, out: &mut Vec<String>, ty: &Ty) {
        match &ty.kind {
            TyKind::Array(e, n) => {
                for _ in 0..n.unwrap_or(0) {
                    self.flatten_res(out, e);
                }
            }
            TyKind::Tag(t) if t.borrow().kind != TagKind::Enum => {
                let members: Vec<(Ty, u32)> = t.borrow().members.iter().filter(|m| !m.name.is_empty()).map(|m| (m.ty.clone(), m.offset)).collect();
                let size = t.borrow().size;
                let union = t.borrow().kind == TagKind::Union;
                let mut pos = 0u32;
                for (mty, off) in members {
                    if off > pos {
                        for _ in pos..off {
                            out.push("\t.RES.B\t1".into());
                        }
                        pos = off;
                    }
                    if off < pos {
                        continue;
                    }
                    self.flatten_res(out, &mty);
                    pos = off + mty.size(&self.m);
                    if union {
                        break;
                    }
                }
                for _ in pos..size {
                    out.push("\t.RES.B\t1".into());
                }
            }
            _ => {
                let d = match (ty.size(&self.m), ty.is_float()) {
                    (4, true) => ".FRES.S",
                    (8, true) => ".FRES.D",
                    (1, _) => ".RES.B",
                    (2, _) => ".RES.H",
                    _ => ".RES.L",
                };
                out.push(format!("\t{}\t1", d));
            }
        }
    }

    /// Data directives for an initializer of type `ty`.
    fn flatten_init(&mut self, out: &mut Vec<String>, ty: &Ty, init: Option<&Init>) {
        match &ty.kind {
            TyKind::Array(e, n) => {
                let n = n.unwrap_or(0) as usize;
                match init {
                    Some(Init::Str(bytes)) if e.size(&self.m) == 1 => {
                        let take = bytes.len().min(n);
                        out.push(String::new());
                        out.push(format!("\t.SDATA\t\"{}\"", sdata(&bytes[..take], n > bytes.len())));
                        if n > bytes.len() + 1 {
                            out.push(zero_fill((n - bytes.len() - 1) as u32));
                        }
                    }
                    Some(Init::List(l)) => {
                        for k in 0..n.min(l.len()) {
                            self.flatten_init(out, e, l.get(k));
                        }
                        if l.len() < n {
                            // the rest: zero bytes
                            out.push(zero_fill((n - l.len()) as u32 * e.size(&self.m)));
                        }
                    }
                    _ => {
                        for _ in 0..n {
                            self.flatten_init(out, e, None);
                        }
                    }
                }
            }
            TyKind::Tag(t) if t.borrow().kind != TagKind::Enum => {
                let members: Vec<(Ty, u32, Option<(u32, u32)>)> =
                    t.borrow().members.iter().filter(|m| !m.name.is_empty()).map(|m| (m.ty.clone(), m.offset, m.bits)).collect();
                let size = t.borrow().size;
                let list = match init {
                    Some(Init::List(l)) => l.clone(),
                    Some(other) => vec![other.clone()],
                    None => vec![],
                };
                let mut pos = 0u32;
                for (k, (mty, off, _bits)) in members.iter().enumerate() {
                    if *off > pos {
                        for _ in pos..*off {
                            out.push("\t.DATA.B\t0".into());
                        }
                        pos = *off;
                    }
                    if *off < pos {
                        continue; // bitfield sharing a unit
                    }
                    if k >= list.len() && init.is_some() && pos < size {
                        // the members not given: zero bytes
                        out.push(zero_fill(size - pos));
                        pos = size;
                        break;
                    }
                    self.flatten_init(out, mty, list.get(k));
                    pos = off + mty.size(&self.m);
                    if t.borrow().kind == TagKind::Union {
                        break;
                    }
                }
                for _ in pos..size {
                    out.push("\t.DATA.B\t0".into());
                }
            }
            _ if ty.is_float() => {
                let v = match init {
                    Some(Init::Expr(e)) => float_value(e),
                    _ => Some(0.0),
                };
                match (v, ty.size(&self.m)) {
                    (Some(v), 4) => out.push(format!("\t.FDATA.S\tH'{:08X}", (v as f32).to_bits())),
                    (Some(v), _) => out.push(format!("\t.FDATA.D\tH'{:016X}", v.to_bits())),
                    (None, _) => out.push("\t???\tfloat initializer".into()),
                }
            }
            _ => {
                let sz = ty.size(&self.m);
                let d = match sz {
                    1 => ".DATA.B",
                    2 => ".DATA.H",
                    _ => ".DATA.L",
                };
                let val = match init {
                    Some(Init::Expr(e)) => self.const_init_text(e, ty),
                    _ => "0".into(),
                };
                out.push(format!("\t{}\t{}", d, val));
            }
        }
    }

    fn const_init_text(&mut self, e: &Expr, ty: &Ty) -> String {
        match self.const_addr(e) {
            Some((None, k)) => {
                let sz = ty.size(&self.m);
                match sz {
                    1 => format!("{}", if ty.is_signed() { k as i8 as i64 } else { k as u8 as i64 }),
                    2 => format!("{}", if ty.is_signed() { k as i16 as i64 } else { k as u16 as i64 }),
                    _ => format!("{}", if ty.is_signed() { k as i32 as i64 } else { k as u32 as i64 }),
                }
            }
            Some((Some(l), k)) => format!("{}+{}", l, k),
            None => "???".into(),
        }
    }

    /// A constant initializer: a label (if an address) and an offset.
    fn const_addr(&mut self, e: &Expr) -> Option<(Option<String>, i64)> {
        match &e.kind {
            ExprKind::Const(k) => Some((None, *k)),
            ExprKind::Cast(x, _) => self.const_addr(x),
            ExprKind::Str(id) => Some((Some(format!("LS_{}", self.ls_of(*id))), 0)),
            ExprKind::Var(v) if v.borrow().ty.is_array() || v.borrow().ty.is_func() => self.const_lvalue(e),
            ExprKind::Addr(x) => self.const_lvalue(x),
            ExprKind::Bin(BinOp::Add, a, b) => {
                let (la, ka) = self.const_addr(a)?;
                let (lb, kb) = self.const_addr(b)?;
                match (la, lb) {
                    (Some(l), None) | (None, Some(l)) => Some((Some(l), ka + kb)),
                    (None, None) => Some((None, ka + kb)),
                    _ => None,
                }
            }
            ExprKind::Bin(BinOp::Sub, a, b) => {
                let (la, ka) = self.const_addr(a)?;
                match self.const_addr(b)? {
                    (None, kb) => Some((la, ka - kb)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The address of a static lvalue.
    fn const_lvalue(&mut self, e: &Expr) -> Option<(Option<String>, i64)> {
        match &e.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.param || !matches!(vb.storage, Storage::None | Storage::Extern | Storage::Static) {
                    return None;
                }
                let l = match self.static_labels.get(&vb.id) {
                    Some(l) => l.clone(),
                    None => format!("_{}", vb.name),
                };
                Some((Some(l), 0))
            }
            ExprKind::Str(id) => Some((Some(format!("LS_{}", self.ls_of(*id))), 0)),
            ExprKind::Member(b, _, off, None) => {
                let (l, k) = self.const_lvalue(b)?;
                Some((l, k + *off as i64))
            }
            ExprKind::Deref(p) => self.const_addr(p),
            _ => None,
        }
    }

    // ------------------------------------------------------------ functions

    fn func(&mut self, f: &Func) {
        // (a local put off RW4/RW5 by the code with only kept globals'
        // registers below RW2: the last of those globals dropped, the
        // function made again)
        if self.level() < 1 || std::env::var("NOGEVICT").is_ok() {
            self.func_once(f);
            return;
        }
        let snap = (self.label_n, self.local_n, self.nls, self.nlab, self.late_ph, self.guard_ph, self.known_loops, self.out.len(), self.strings.len(), self.templates.len(), self.init_res.len(), self.cinit_res.len());
        crate::opt::EVICT_NEED.with(|c| c.set(None));
        self.func_once(f);
        for _ in 0..4 {
            let Some(k) = crate::opt::EVICT_NEED.with(|c| c.take()) else { break };
            (self.label_n, self.local_n, self.nls, self.nlab, self.late_ph, self.guard_ph, self.known_loops) = (snap.0, snap.1, snap.2, snap.3, snap.4, snap.5, snap.6);
            self.out.truncate(snap.7);
            self.strings.truncate(snap.8);
            self.templates.truncate(snap.9);
            self.init_res.truncate(snap.10);
            self.cinit_res.truncate(snap.11);
            crate::opt::EVICT.with(|m| m.borrow_mut().insert(k));
            self.func_once(f);
        }
        crate::opt::EVICT.with(|m| m.borrow_mut().clear());
        crate::opt::EVICT_NEED.with(|c| c.set(None));
    }

    fn func_once(&mut self, f: &Func) {
        if std::env::var("DBGL").is_ok() { eprintln!("FUNC {} label_n={} late={}", f.var.borrow().name, self.label_n, self.in_late); }
        self.loops_left = { let mut v = vec![]; collect_loops(&f.body, &mut v); v.len() as u32 };
        // (statements are keyed by address: none kept from another body)
        self.if_mid.clear();
        self.if_post.clear();
        self.if_cond_end.clear();
        self.tail_loops.clear();
        self.ret_known.clear();
        self.gscalar_regs.clear();
        self.csb_copy.clear();
        self.frame_tmps.clear();
        self.sw_regs.clear();
        let mut calls = false;
        crate::opt::each_expr(&f.body, &mut |e| calls |= has_call(e));
        self.fn_leaf = !calls;
        if self.level() >= 1 {
            if std::env::var("DBGA").is_ok() {
                eprintln!("FUNC {}", f.var.borrow().name);
            }
            crate::opt::OPT_LEVEL.with(|l| l.set(self.level()));
            crate::opt::KSIZE_ON.with(|c| c.set(self.cfg.kopts.iter().any(|k| k == "SIZE")));
            let mut b0 = f.body.clone();
            if std::env::var("NOFOLDCOMMA").is_err() {
                crate::opt::fold_commas(&mut b0);
            }
            if std::env::var("NOZSWAP").is_err() {
                crate::opt::zero_left(&mut b0);
            }
            let mut body = crate::opt::optimize(b0);
            if std::env::var("DUMPG").is_ok() {
                crate::opt::dump_globals(&f.var.borrow().name, &body);
            }
            let mut flocals = f.locals.clone();
            flocals.extend(crate::opt::synth_locals(&body));
            crate::opt::SWONE_VARS.with(|x| x.borrow_mut().clear());
            let pre_lines = crate::opt::def_use_lines(&body, &flocals, &Default::default());
            let (dead, in_a, wide) = crate::opt::locals(&mut body, &flocals);
            self.in_a_wide = wide;
            self.var_lines = crate::opt::def_use_lines(&body, &flocals, &dead);
            // (a local whose constant was carried past a one-exit switch:
            // still read where the source reads it)
            for k in crate::opt::SWONE_VARS.with(|x| x.borrow().clone()) {
                if let (Some(p), Some(e)) = (pre_lines.get(&k), self.var_lines.get_mut(&k)) {
                    e.1 = e.1.max(p.1);
                }
            }
            self.dead_locals = dead;
            self.in_a = in_a;
            // a frame array's address kept in a register when used again
            let mut skip = std::collections::HashSet::new();
            let mut gskip: std::collections::HashSet<_> = crate::opt::EVICT.with(|m| m.borrow().clone());
            crate::opt::GLATE.with(|m| m.borrow_mut().clear());
            crate::opt::GLATE_OK.with(|m| m.borrow_mut().clear());
            crate::opt::GLATE_TOP.with(|m| m.borrow_mut().clear());
            let mut no_scse = false;
            let mut pskip: std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>> = Default::default();
            let mut no_ct = false;
            let mut fb = if !self.m.far_data && std::env::var("NOFARBASE").is_err() { crate::opt::far_base_pick(&body) } else { None };
            // (not where a kept global is read more than the table)
            if fb.is_some() && std::env::var("NOFBG").is_err() {
                let n = crate::opt::FB_N.with(|c| c.get()) as u64;
                let mut b3 = body.clone();
                let gs = crate::opt::cse_globals(&mut b3, if std::env::var("NOGPREOPT").is_err() { &body } else { &f.body }, &gskip);
                crate::opt::GLATE.with(|m| m.borrow_mut().clear());
                crate::opt::GLATE_OK.with(|m| m.borrow_mut().clear());
                crate::opt::GLATE_TOP.with(|m| m.borrow_mut().clear());
                if gs.iter().any(|g| g.2 >= n) {
                    fb = None;
                }
            }
            self.far_base = fb.map(|v| v.borrow().label.clone().unwrap_or_else(|| format!("_{}", v.borrow().name)));
            crate::opt::RESV01.with(|c| c.set(self.far_base.is_some()));
            loop {
                let mut b2 = body.clone();
                let mut tmps = crate::opt::cse_addrs(&mut b2, &skip);
                if !no_scse {
                    tmps.extend(crate::opt::cse_scaled(&mut b2));
                    tmps.extend(crate::opt::cse_scaled_tail(&mut b2));
                    tmps.extend(crate::opt::cse_gcond(&mut b2));
                    tmps.extend(crate::opt::cse_block(&mut b2));
                    tmps.extend(crate::opt::cse_rowidx(&mut b2));
                    tmps.extend(crate::opt::cse_iftests(&mut b2));
                    tmps.extend(crate::opt::cse_ldiv(&mut b2));
                    tmps.extend(crate::opt::cse_lrow(&mut b2));
                    tmps.extend(crate::opt::cse_lbf(&mut b2));
                    tmps.extend(crate::opt::cse_ifrow(&mut b2));
                    if std::env::var("DBGB2").as_deref() == Ok("tree") {
                        crate::opt::st_dump(&b2, 0);
                    } else if std::env::var("DBGB2").is_ok() {
                        if let Stmt::Block(v, ..) = &b2 {
                            for x in v.iter().take(if std::env::var("DBGB2").as_deref() == Ok("all") { 999 } else { 4 }) {
                                if let Stmt::Expr(e) = x {
                                    eprintln!("B2 {}", crate::opt::sx(e));
                                }
                            }
                        }
                    }
                } else {
                    crate::opt::CSEB_USES.with(|m| m.borrow_mut().clear());
                    crate::opt::CSB_ELSE.with(|m| m.borrow_mut().clear());
                    crate::opt::CSB_HI.with(|m| m.borrow_mut().clear());
                }
                if !no_ct {
                    tmps.extend(crate::opt::cse_iftest(&mut b2));
                    tmps.extend(crate::opt::cse_ifplus(&mut b2));
                    tmps.extend(crate::opt::cse_gpair(&mut b2));
                    tmps.extend(crate::opt::cse_crmw(&mut b2, !self.cfg.kopts.iter().any(|k| k == "SIZE")));
                }
                crate::opt::PSTAND.with(|m| m.borrow_mut().clear());
                let pparams: Vec<_> = f.params.iter().filter(|p| !pskip.contains(&crate::opt::vkey(p))).cloned().collect();
                let (pt, promoted) = crate::opt::cse_params(&mut b2, &pparams);
                tmps.extend(pt);
                self.promoted = promoted;
                let mut gs = if std::env::var("NOGCSE").is_ok() { vec![] } else { crate::opt::cse_globals(&mut b2, if std::env::var("NOGPREOPT").is_err() { &body } else { &f.body }, &gskip) };
                if std::env::var("NOGPTR").is_err() {
                    gs.extend(crate::opt::cse_gptrs(&mut b2, &gskip));
                }
                // (in a tie: the global referenced least in the whole
                // file, then the one declared first, takes the lower
                // register)
                let mut all = flocals.clone();
                all.extend(tmps.iter().cloned());
                all.extend(gs.iter().map(|(t, _, _)| t.clone()));
                let given: std::collections::HashMap<_, _> = gs.iter().map(|(t, _, w)| (std::rc::Rc::as_ptr(t), *w)).collect();
                let swt = if std::env::var("NOSWTEMP").is_err() { crate::opt::switch_temps(&b2) } else {
                    crate::opt::SW_TMP.with(|m| m.borrow_mut().clear());
                    vec![]
                };
                all.extend(swt.iter().map(|(t, _)| t.clone()));
                let hold = swt.is_empty() && std::env::var("NOSW0").is_err() && crate::opt::switch_holds_rw0(&b2);
                // (a kept global's address and a bitfield's switch: the
                // address in RW0, the value in RW4)
                self.sw_bf4 = hold && std::env::var("NOSWBF").is_err() && !gs.is_empty() && {
                    crate::opt::SWBF_ON.with(|c| c.set(true));
                    let h2 = crate::opt::switch_holds_rw0(&b2);
                    crate::opt::SWBF_ON.with(|c| c.set(false));
                    !h2
                };
                let gregs: &[u8] = if hold && !self.sw_bf4 { &[1] } else { &[0, 1] };
                // (the lines a common value is read on)
                if std::env::var("NOIXLLAST").is_err() {
                    let vl = &mut self.cse_last;
                    vl.clear();
                    crate::opt::each_expr(&b2, &mut |e| crate::ast::walk_expr(e, &mut |x| {
                        if let ExprKind::Var(v) = &x.kind {
                            if v.borrow().name.starts_with(".cse") {
                                let en = vl.entry(std::rc::Rc::as_ptr(v)).or_insert(x.line);
                                *en = (*en).max(x.line);
                            }
                        }
                    }));
                }
                let mut rv = crate::opt::allocate_w(&b2, &all, &self.dead_locals, &given, gregs);
                // (kept global addresses of one weight: the lower registers
                // to those referenced least in the whole file, then to
                // those declared first; the same ones kept)
                if std::env::var("NOGREFS").is_err() && gs.len() >= 2 {
                    let key = |k: &*const std::cell::RefCell<crate::ast::Var>| {
                        let n = crate::parse::REF_COUNT.with(|m| m.borrow().get(&(*k as usize)).copied().unwrap_or(0));
                        let o = unsafe { (**k).borrow().ord };
                        (std::cmp::Reverse(n), std::cmp::Reverse(o))
                    };
                    let mut order: Vec<usize> = (0..gs.len()).collect();
                    // (scalars before arrays, words before bytes: a byte's
                    // address the lower register)
                    let gz = std::env::var("NOGSIZE").is_err();
                    let gsz = |k: &*const std::cell::RefCell<crate::ast::Var>| unsafe { let t = &(**k).borrow().ty; if t.is_array() || t.is_struct() { u32::MAX } else { t.size(&Default::default()) } };
                    order.sort_by_key(|&i| (std::cmp::Reverse(if gz { gsz(&gs[i].1) } else { 0 }), key(&gs[i].1)));
                    if order.iter().enumerate().any(|(a, &b)| a != b) {
                        let mut all2 = flocals.clone();
                        all2.extend(tmps.iter().cloned());
                        all2.extend(order.iter().map(|&i| gs[i].0.clone()));
                        all2.extend(swt.iter().map(|(t, _)| t.clone()));
                        let rv2 = crate::opt::allocate_w(&b2, &all2, &self.dead_locals, &given, gregs);
                        let held = |r: &std::collections::HashMap<_, u8>| gs.iter().map(|(t, _, _)| r.contains_key(&std::rc::Rc::as_ptr(t))).collect::<Vec<bool>>();
                        if held(&rv2) == held(&rv) || std::env::var("NOGHELDN").is_err() && held(&rv2).iter().filter(|x| **x).count() == held(&rv).iter().filter(|x| **x).count() && {
                            // (only between ones the whole file reads alike)
                            let (h1, h2) = (held(&rv), held(&rv2));
                            let rc = |k: &*const std::cell::RefCell<crate::ast::Var>| crate::parse::REF_COUNT.with(|m| m.borrow().get(&(*k as usize)).copied().unwrap_or(0));
                            let ch: Vec<u32> = (0..gs.len()).filter(|&i| h1[i] != h2[i]).map(|i| rc(&gs[i].1)).collect();
                            ch.windows(2).all(|w| w[0] == w[1])
                        } {
                            rv = rv2;
                        }
                    }
                }
                // (a kept global at the threshold while another variable is
                // pushed to RW6 or up: not kept, of several the one the
                // whole file references most)
                if std::env::var("NOGHI6").is_err() && self.level() >= 1 {
                    let mx: u64 = 1;
                    let hi = all.iter().any(|v| &*v.borrow().name != ".g" && rv.get(&std::rc::Rc::as_ptr(v)).map_or(false, |r| *r >= 6));
                    if hi {
                        let drop: Vec<_> = gs.iter().filter(|(t, k, w)| *w <= mx && rv.contains_key(&std::rc::Rc::as_ptr(t)) && !gskip.contains(k)).map(|(_, k, w)| (*k, *w)).collect();
                        let rc = |k: &*const std::cell::RefCell<crate::ast::Var>| crate::parse::REF_COUNT.with(|m| m.borrow().get(&(*k as usize)).copied().unwrap_or(0));
                        if let Some((k, _)) = drop.iter().min_by_key(|x| (x.1, std::cmp::Reverse(rc(&x.0)))) {
                            gskip.insert(*k);
                            continue;
                        }
                    }
                }
                let miss: Vec<_> = tmps.iter().filter(|t| !rv.contains_key(&std::rc::Rc::as_ptr(t)) && !matches!(&*t.borrow().name, ".lc" | ".ra" | ".rb" | ".rc" | ".csf")).collect();
                let gmiss: Vec<_> = gs.iter().filter(|(t, _, _)| !rv.contains_key(&std::rc::Rc::as_ptr(t))).map(|(_, k, _)| *k).collect();
                if std::env::var("DBGG").is_ok() {
                    for (t, k, w) in &gs {
                        eprintln!("GA {} {:?} w={} reg={:?}", f.var.borrow().name, unsafe { &**k }.borrow().name, w, rv.get(&std::rc::Rc::as_ptr(t)));
                    }
                }
                // (a late one sharing its register with a named local: not)
                if std::env::var("NOLATENAMED").is_err() {
                    let bad: Vec<_> = gs.iter().filter(|(t, k, _)| crate::opt::GLATE.with(|m| m.borrow().contains(k)) && !(std::env::var("NOGLTONLY").is_err() && crate::opt::GLATE_TOP.with(|m| m.borrow().contains(k))) && !(std::env::var("NOLATELEAF").is_err() && self.fn_leaf) && rv.get(&std::rc::Rc::as_ptr(t)).map_or(false, |r| all.iter().any(|v| (!v.borrow().name.starts_with('.') || std::env::var("NOLATEGG").is_err() && &*v.borrow().name == ".g" && !std::rc::Rc::ptr_eq(v, t) && {
                        // (another kept global read past where this one is set)
                        let (tk, vk) = (crate::opt::vkey(t), crate::opt::vkey(v));
                        let (mut i, mut first_t, mut last_v) = (0usize, usize::MAX, 0usize);
                        crate::opt::each_expr(&b2, &mut |e| {
                            i += 1;
                            let (mut ht, mut hv) = (false, false);
                            crate::ast::walk_expr(e, &mut |x| if let ExprKind::Var(y) = &x.kind { let k = crate::opt::vkey(y); ht |= k == tk; hv |= k == vk; });
                            if ht && first_t == usize::MAX { first_t = i; }
                            if hv { last_v = i; }
                        });
                        last_v > first_t
                    }) && rv.get(&std::rc::Rc::as_ptr(v)) == Some(r)))).map(|(_, k, _)| *k).collect();
                    let mut bad = bad;
                    // (a top-level late one: not in another kept global's register)
                    let ltcopy = std::env::var("NOLTCOPY").is_err();
                    let copies = ltcopy && {
                        let mut cp = false;
                        crate::opt::each_expr(&b2, &mut |e| crate::ast::walk_expr(e, &mut |x| match &x.kind {
                            ExprKind::Assign(_, l, _) if l.ty.is_struct() => cp = true,
                            ExprKind::Call(_, args) if args.iter().any(|a| a.ty.is_struct()) => cp = true,
                            _ => {}
                        }));
                        cp
                    };
                    if ltcopy {
                        for (t, k, _) in &gs {
                            if copies && crate::opt::GLATE_TOP.with(|m| m.borrow().contains(k)) && crate::opt::GLATE.with(|m| m.borrow().contains(k)) && rv.get(&std::rc::Rc::as_ptr(t)) == Some(&0) && !bad.contains(k) {
                                bad.push(*k);
                            }
                        }
                    } else if std::env::var("NOLTNOG").is_err() {
                        for (t, k, _) in &gs {
                            if crate::opt::GLATE_TOP.with(|m| m.borrow().contains(k)) && crate::opt::GLATE.with(|m| m.borrow().contains(k)) {
                                if let Some(r) = rv.get(&std::rc::Rc::as_ptr(t)) {
                                    if gs.iter().any(|(t2, _, _)| !std::rc::Rc::ptr_eq(t2, t) && rv.get(&std::rc::Rc::as_ptr(t2)) == Some(r)) && !bad.contains(k) {
                                        bad.push(*k);
                                    }
                                }
                            }
                        }
                    }
                    if !bad.is_empty() {
                        gskip.extend(bad);
                        continue;
                    }
                }
                if !gmiss.is_empty() {
                    // (a test's value holding the register: read again
                    // instead, the global's address kept)
                    if std::env::var("NOGCTFIRST").is_err() && !no_ct && tmps.iter().any(|t| &*t.borrow().name == ".ct" && rv.contains_key(&std::rc::Rc::as_ptr(t)) && t.borrow().ty.size(&Default::default()) == 2) {
                        no_ct = true;
                        continue;
                    }
                    // (-O 1: one with no register from entry, its uses in one
                    // block: set late, where that block begins)
                    let gto = std::env::var("NOGLTONLY").is_err() && (gmiss.iter().any(|k| crate::opt::GLATE_TOP.with(|m| m.borrow().contains(k))) || crate::opt::GLATE.with(|m| m.borrow().iter().any(|k| crate::opt::GLATE_TOP.with(|t| t.borrow().contains(k)))));
                    let fresh: Vec<_> = gmiss.iter().copied().filter(|k| crate::opt::GLATE_OK.with(|m| m.borrow().contains(k)) && !crate::opt::GLATE.with(|m| m.borrow().contains(k)) && (!gto || crate::opt::GLATE_TOP.with(|m| m.borrow().contains(k)))).collect();
                    if std::env::var("DBGG").is_ok() { eprintln!("FRESH {:?} gto={}", fresh.iter().map(|k| unsafe { &**k }.borrow().name.clone()).collect::<Vec<_>>(), gto); }
                    if !fresh.is_empty() {
                        crate::opt::GLATE.with(|m| m.borrow_mut().extend(fresh));
                        continue;
                    }
                    // (a global's address with no register: used directly)
                    gskip.extend(gmiss);
                    continue;
                }
                if miss.is_empty() {
                    let mut shared: std::collections::HashSet<u8> = Default::default();
                    if std::env::var("NOSETSHARE").is_err() {
                        let ext = |t: &crate::ast::VarRef| -> Option<(usize, usize)> {
                            let tk = crate::opt::vkey(t);
                            let (mut i, mut a, mut b) = (0usize, None, 0usize);
                            crate::opt::each_expr(&b2, &mut |e| {
                                i += 1;
                                let mut hit = false;
                                crate::ast::walk_expr(e, &mut |x| hit |= matches!(&x.kind, ExprKind::Var(y) if crate::opt::vkey(y) == tk));
                                if hit { if a.is_none() { a = Some(i); } b = i; }
                            });
                            a.map(|a| (a, b))
                        };
                        for (t, _, _) in &gs {
                            let Some(&r) = rv.get(&std::rc::Rc::as_ptr(t)) else { continue };
                            let Some((ga, gb)) = ext(t) else { continue };
                            if all.iter().any(|x| !x.borrow().name.starts_with('.') && rv.get(&std::rc::Rc::as_ptr(x)) == Some(&r) && ext(x).map_or(false, |(xa, xb)| xa > ga && xb < gb)) {
                                shared.insert(r);
                            }
                        }
                    }
                    // (the kept globals set in register order)
                    if let Stmt::Block(v, ..) = &mut b2 {
                        let reg_of = |x: &Stmt| -> Option<u8> {
                            if let Stmt::Expr(e) = x {
                                if e.line == 0 {
                                    if let ExprKind::Assign(None, l, _) = &e.kind {
                                        if let ExprKind::Var(t) = &l.kind {
                                            if matches!(&*t.borrow().name, ".g" | ".p") {
                                                return rv.get(&std::rc::Rc::as_ptr(t)).copied();
                                            }
                                        }
                                    }
                                }
                            }
                            None
                        };
                        let i = v.iter().position(|x| reg_of(x).is_some());
                        if let Some(i) = i {
                            let mut j = i;
                            while j < v.len() && reg_of(&v[j]).is_some() {
                                j += 1;
                            }
                            // (one whose register a local takes within its extent: set last)
                            // (heavier first, then by register)
                            let wt_of = |x: &Stmt| -> u64 {
                                if let Stmt::Expr(e) = x { if let ExprKind::Assign(None, l, _) = &e.kind { if let ExprKind::Var(t) = &l.kind { return gs.iter().find(|q| std::rc::Rc::ptr_eq(&q.0, t)).map_or(0, |q| q.2); } } }
                                0
                            };
                            let gw = std::env::var("NOGSETW").is_err();
                            v[i..j].sort_by_key(|x| (reg_of(x).map_or(false, |r| shared.contains(&r)), std::cmp::Reverse(if gw { wt_of(x) } else { 0 }), reg_of(x)));
                        }
                    }
                    self.gscalar_regs = gs.iter().filter_map(|(t, k, _)| {
                        let g = unsafe { &**k }.borrow();
                        if g.ty.is_array() || g.ty.is_struct() {
                            return None;
                        }
                        rv.get(&std::rc::Rc::as_ptr(t)).map(|r| format!("{}", r))
                    }).collect();
                    self.sw_regs.clear();
                    self.swv_regs.clear();
                    for (t, e) in &swt {
                        if let Some(r) = rv.get(&std::rc::Rc::as_ptr(t)) {
                            if &*t.borrow().name == ".swv" {
                                self.swv_regs.insert(*e, *r);
                            } else {
                                self.sw_regs.insert(*e, *r);
                            }
                        }
                    }
                    body = b2;
                    crate::opt::CSB_HI.with(|m| {
                        let mut m = m.borrow_mut();
                        m.clear();
                        for t in &tmps {
                            if &*t.borrow().name == ".csb" {
                                if let Some(r) = rv.get(&std::rc::Rc::as_ptr(t)).filter(|r| **r >= 4) {
                                    m.insert(*r);
                                }
                            }
                        }
                    });
                    crate::opt::G_REGKEYS.with(|m| *m.borrow_mut() = gs.iter().filter_map(|(t, k, _)| rv.get(&std::rc::Rc::as_ptr(t)).map(|r| (*r, *k))).collect());
                    self.frame_tmps = tmps.iter().filter(|t| matches!(&*t.borrow().name, ".lc" | ".csf") && !rv.contains_key(&std::rc::Rc::as_ptr(t))).cloned().collect();
                    // (a conditional's read-modify-write temporaries with no
                    // register: per statement, the value, the old value, then
                    // the pointer)
                    let mut rf: Vec<VarRef> = vec![];
                    let mut grp: Vec<VarRef> = vec![];
                    for t in tmps.iter().filter(|t| matches!(&*t.borrow().name, ".ra" | ".rb" | ".rc")) {
                        grp.push(t.clone());
                        if &*t.borrow().name == ".rc" {
                            for x in grp.drain(..).rev() {
                                if !rv.contains_key(&std::rc::Rc::as_ptr(&x)) {
                                    rf.push(x);
                                }
                            }
                        }
                    }
                    self.frame_tmps.extend(rf);
                    self.reg_vars = rv;
                    break;
                }
                // (a parameter's stand-in with no register: the parameter
                // left in the frame)
                if std::env::var("NOPSKIP").is_err() {
                    let pm: Vec<_> = miss.iter().filter_map(|t| self.promoted.iter().find(|(a, _)| *a == crate::opt::vkey(t)).map(|(_, p)| *p)).collect();
                    if !pm.is_empty() {
                        pskip.extend(pm);
                        continue;
                    }
                }
                // (a test's value with no register: read again)
                if !no_ct && miss.iter().any(|t| &*t.borrow().name == ".ct" || &*t.borrow().name == ".cv") {
                    no_ct = true;
                    continue;
                }
                // (a scaled index with no register: formed at each use)
                if !no_scse && miss.iter().any(|t| t.borrow().ty.is_integer()) {
                    no_scse = true;
                    continue;
                }
                // (no register for it: the address formed at each use)
                let before = skip.len();
                for t in miss {
                    if let Some(k) = crate::opt::cse_source(&b2, t) {
                        skip.insert(k);
                    }
                }
                if skip.len() == before {
                    self.promoted.clear();
                    self.reg_vars = crate::opt::allocate(&body, &flocals, &self.dead_locals);
                    break;
                }
            }
            let g = Func {
                var: f.var.clone(),
                params: f.params.clone(),
                locals: flocals,
                body,
                line: f.line,
                open_line: f.open_line,
                close_line: f.close_line,
                file: f.file,
            };
            self.func_inner(&g)
        } else {
            self.dead_locals.clear();
            self.promoted.clear();
            self.reg_vars.clear();
            self.func_inner(f)
        }
    }

    fn func_inner(&mut self, f: &Func) {
        self.pend = 0;
        self.fork = 0;
        let v = f.var.borrow();
        let fty = v.ty.func().unwrap().clone();
        let name = v.name.clone();
        let is_static = v.storage == Storage::Static;
        drop(v);
        // frame layout: params from +6 (far call) or +4
        let mut off = if self.m.far_code { 6 } else { 4 };
        for p in &f.params {
            let mut pb = p.borrow_mut();
            pb.offset = off;
            let sz = pb.ty.size(&self.m).max(2);
            off += ((sz + 1) & !1) as i32;
        }
        // locals: word-aligned first, then bytes, each in reverse order
        let mut locs: Vec<VarRef> = f
            .locals
            .iter()
            .filter(|l| l.borrow().storage != Storage::Static && !self.dead_locals.contains(&std::rc::Rc::as_ptr(l)) && !self.reg_vars.contains_key(&std::rc::Rc::as_ptr(l)))
            .cloned()
            .collect();
        locs.splice(0..0, self.frame_tmps.iter().cloned());
        for l in &f.locals {
            if self.dead_locals.contains(&std::rc::Rc::as_ptr(l)) {
                l.borrow_mut().offset = 0;
            }
        }
        locs.reverse();
        // (locals tried for a register and given none: the last tried first;
        // named locals in declaration order, the first nearest (NOSPILLDECL))
        if std::env::var("NOSPILLORD").is_err() && self.level() >= 1 {
            let ord = crate::opt::ALLOC_ORDER.with(|m| m.borrow().clone());
            let pos: Vec<usize> = (0..locs.len()).filter(|&i| ord.contains(&crate::opt::vkey(&locs[i]))).collect();
            let mut vs: Vec<VarRef> = pos.iter().map(|&i| locs[i].clone()).collect();
            vs.sort_by_key(|v| std::cmp::Reverse(ord.iter().position(|k| *k == crate::opt::vkey(v)).unwrap()));
            if std::env::var("NOSPILLDECL").is_err() {
                vs.sort_by_key(|v| f.locals.iter().position(|l| std::rc::Rc::ptr_eq(l, v)).unwrap_or(usize::MAX));
            }
            for (i, v) in pos.into_iter().zip(vs) {
                locs[i] = v;
            }
        }
        // a ?: value is kept in a word temporary ahead of the locals
        let temps = cond_temps(&f.body);
        // a ?: temporary takes a label number
        for _ in &temps {
            self.alloc_ls();
        }

        let mut frame: i32 = temps.iter().sum::<u32>() as i32;
        // (kept rows over the ?: temporaries' space)
        if std::env::var("NOLCOVER").is_err() && !self.frame_tmps.is_empty() {
            let mut f0 = 0i32;
            for t in &self.frame_tmps {
                f0 += t.borrow().ty.size(&self.m) as i32;
                t.borrow_mut().offset = -f0;
            }
            frame = frame.max(f0);
            locs.retain(|l| !self.frame_tmps.iter().any(|t| std::rc::Rc::ptr_eq(t, l)));
        }
        // word scalars, byte scalars, structs and unions of words, of bytes,
        // then arrays
        // a discarded struct value (`*p;`) is copied into a temporary laid
        // out like a struct local declared last
        let stys = struct_discards(&f.body);
        let mut stemp_all = vec![0i32; stys.len()];
        enum Slot { V(VarRef), T(usize, Ty) }
        let mut slots: Vec<Slot> = stys.iter().enumerate().rev().map(|(i, t)| Slot::T(i, t.1.clone())).collect();
        slots.extend(locs.into_iter().map(Slot::V));
        let ty_of = |s: &Slot| match s { Slot::V(l) => l.borrow().ty.clone(), Slot::T(_, t) => t.clone() };
        let m = self.m.clone();
        let (arrays, locs): (Vec<Slot>, Vec<Slot>) = slots.into_iter().partition(|l| ty_of(l).is_array());
        let (agg, locs): (Vec<Slot>, Vec<Slot>) = locs.into_iter().partition(|l| ty_of(l).is_struct());
        let (agg, agg1): (Vec<Slot>, Vec<Slot>) = agg.into_iter().partition(|l| ty_of(l).align(&m) >= 2);
        let (big, small): (Vec<Slot>, Vec<Slot>) = locs.into_iter().partition(|l| ty_of(l).align(&m) >= 2);
        let (arrays, arrays1): (Vec<Slot>, Vec<Slot>) = arrays.into_iter().partition(|l| ty_of(l).align(&m) >= 2);
        for l in big.iter().chain(small.iter()).chain(agg.iter()).chain(agg1.iter()).chain(arrays.iter()).chain(arrays1.iter()) {
            let t = ty_of(l);
            let sz = t.size(&self.m) as i32;
            let al = t.align(&self.m) as i32;
            frame += sz;
            if al >= 2 && frame % 2 != 0 {
                frame += 1;
            }
            match l {
                Slot::V(v) => v.borrow_mut().offset = -frame,
                Slot::T(i, _) => stemp_all[*i] = -frame,
            }
        }
        if frame % 2 != 0 {
            frame += 1;
        }
        // far copies through helper-computed addresses: long temporaries
        // after the locals, shared by all of them
        let (wcopy, ncopy) = if self.m.far_data { copy_temp_count(&f.body, &self.m) } else { (0, 0) };
        frame += 2 * wcopy as i32;
        let copy_wtemp = if wcopy > 0 { -frame } else { 0 };
        let copy_temps = (frame, ncopy);
        frame += 4 * ncopy as i32;
        let mut stemp_offs = vec![];
        let mut ctemp_offs: HashMap<*const Expr, i32> = HashMap::new();
        for (i, (c, _)) in stys.iter().enumerate() {
            match c {
                Some(c) => {
                    ctemp_offs.insert(*c, stemp_all[i]);
                }
                None => stemp_offs.push(stemp_all[i]),
            }
        }
        // static locals get labels
        for l in &f.locals {
            let lb = l.borrow();
            if lb.storage == Storage::Static && !self.static_labels.contains_key(&lb.id) {
                let n = self.static_labels.len() + 1;
                self.static_labels.insert(lb.id, format!("LI_{}", n));
            }
        }
        self.loop_pre.clear();
        self.brk_next.clear();
        self.ne_none.clear();
        if self.in_late {
            brk_next_walk(&f.body, 5, &mut self.brk_next);
        }
        let pre_loops = self.loops_late() && std::env::var("O3PRE").is_ok();
        let mut pre_n = vec![];
        if pre_loops {
            collect_loops(&f.body, &mut pre_n);
        }
        if pre_loops && std::env::var("O3PREBEFORE").is_ok() {
            for _ in &pre_n {
                let l = [self.new_label(), self.new_label(), self.new_label(), self.new_label()];
                self.loop_pre.push_back(l);
            }
        }
        // case labels are numbered first, in source order; then two per function
        let mut case_labels = HashMap::new();
        let mut cs = vec![];
        all_case_stmts(&f.body, &mut cs);
        // goto labels are numbered with them, in source order
        let mut user_labels: HashMap<Rc<str>, String> = HashMap::new();
        let mut ncase = 0u32;
        for c in cs {
            // (-O 3, numbered again late: a case's label where it is)
            if self.in_late && std::env::var("NOLATECASE").is_err() && matches!(unsafe { &*c }, Stmt::Case(..) | Stmt::Default(..)) {
                ncase += 1;
                case_labels.insert(c, format!("L_{}", CASE_BASE + ncase));
                continue;
            }
            // (-O 3, late: a dropped case's label numbered where it was)
            if self.in_late && std::env::var("DCASEL").is_ok() && matches!(unsafe { &*c }, Stmt::Label(n, _) if n.starts_with("\u{0}case")) {
                continue;
            }
            let l = self.new_label();
            if let Stmt::Label(n, _) = unsafe { &*c } {
                user_labels.entry(n.clone()).or_insert(l);
            } else {
                case_labels.insert(c, l);
            }
        }
        self.label_n += 2;
        if pre_loops && std::env::var("O3PREBEFORE").is_err() {
            for _ in &pre_n {
                let l = [self.new_label(), self.new_label(), self.new_label(), self.new_label()];
                self.loop_pre.push_back(l);
            }
        }
        let exit = String::new();
        self.f = Some(Fn {
            fbf_slot: None,
            case_labels,
            temp_next: 0,
            copy_temps,
            copy_wtemp,
            temp_sizes: temps.clone(),
            stemp_offs,
            stemp_next: 0,
            ctemp_offs,
            exit: exit.clone(),
            breaks: vec![],
            conts: vec![],
            break_lines: vec![],
            cont_used: vec![],
            used: [false; 8],
            frame,
            ret_struct: fty.ret.is_struct(),
            labels: user_labels,
            switch_cases: vec![],
            switch_default: vec![],
            interrupt: fty.interrupt,
        });
        // body
        let body_start = self.out.len();
        self.noelse_tail.clear();
        {
            fn arms(s: &Stmt, set: &mut std::collections::HashSet<*const Stmt>) {
                if let Stmt::If(_, _, b, _) = s {
                    set.insert(s as *const Stmt);
                    if let Some(b) = b {
                        arms(b, set);
                    }
                }
            }
            fn walk(s: &Stmt, set: &mut std::collections::HashSet<*const Stmt>) {
                match s {
                    Stmt::Block(v, ..) => v.iter().for_each(|x| walk(x, set)),
                    Stmt::If(_, a, b, _) => {
                        if b.is_none() {
                            if let Stmt::Block(v, ..) = &**a {
                                if let Some(l @ Stmt::If(_, _, Some(_), _)) = v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))) {
                                    arms(l, set);
                                }
                            }
                        }
                        walk(a, set);
                        if let Some(b) = b {
                            walk(b, set);
                        }
                    }
                    Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => walk(b, set),
                    _ => {}
                }
            }
            walk(&f.body, &mut self.noelse_tail);
        }
        if self.level() >= 1 && std::env::var("NORETK").is_err() {
            self.ret_known = ret_known_consts(&f.body);
        }
        self.ret_same_e = None;
        self.ret_same = self.level() >= 1 && std::env::var("NORETSAME").is_err() && ret_same_local(&f.body);
        self.stmt_t(&f.body, true);
        // the closing line only when control can reach the end
        let ends_with_return = !stmt_falls(&f.body);
        // (implicitly declared, the body ending at a label: the exit label
        // there, then the closing line)
        let mut exit_done = false;
        if std::env::var("NOIMPLEXIT").is_err() && self.level() >= 1 && fty.ret.is_void() && f.var.borrow().implicit && !ends_with_return && !self.in_late && matches!(self.out.last(), Some(Line::Label(_))) {
            let l = self.exit_label();
            let Some(Line::Label(j)) = self.out.last().cloned() else { unreachable!() };
            for x in self.out[body_start..].iter_mut() {
                match x {
                    Line::Label(n) | Line::Br(_, _, n) if *n == j => *n = l.clone(),
                    _ => {}
                }
            }
            exit_done = true;
        }
        if (!fty.ret.is_void() || f.var.borrow().implicit) && !ends_with_return {
            self.line(f.close_line);
        }
        if !fty.ret.is_void() || f.var.borrow().implicit {
            // a function first declared implicitly keeps `int` for this
            self.exit_label();
        }
        let mut exit = self.f.as_ref().unwrap().exit.clone();
        // (a loop's end placeholder: the label placed next, else none)
        for ph in std::mem::take(&mut self.aw_pend) {
            let Some(i) = self.out.iter().position(|l| matches!(l, Line::Label(t) if *t == ph)) else { continue };
            let used = self.out.iter().any(|l| matches!(l, Line::Br(_, _, t) if *t == ph));
            let next = self.out[i + 1..].iter().find(|l| !matches!(l, Line::Dbg(_))).and_then(|l| if let Line::Label(n) = l { Some(n.clone()) } else { None });
            let to = match (used, next) {
                (false, _) => None,
                (true, Some(n)) => Some(n),
                (true, None) => Some(self.new_label()),
            };
            match to {
                Some(n) => {
                    let keep = !self.out[i + 1..].iter().find(|l| !matches!(l, Line::Dbg(_))).map_or(false, |l| matches!(l, Line::Label(_)));
                    for x in self.out.iter_mut() {
                        match x {
                            Line::Label(t) | Line::Br(_, _, t) if *t == ph => *t = n.clone(),
                            _ => {}
                        }
                    }
                    if !keep {
                        self.out.remove(i);
                    }
                }
                None => {
                    self.out.remove(i);
                }
            }
        }
        if exit == format!("L_{}", EXIT_PH) {
            let l = match if std::env::var("LTHRX").is_ok() { self.thread_ph(&exit.clone(), body_start) } else { None } { Some(l) => l, None => self.new_label() };
            for x in self.out[body_start..].iter_mut() {
                match x {
                    Line::Label(n) | Line::Br(_, _, n) if *n == exit => *n = l.clone(),
                    _ => {}
                }
            }
            if self.last_exit == exit {
                self.last_exit = l.clone();
            }
            self.f.as_mut().unwrap().exit = l.clone();
            exit = l;
        }
        if !exit.is_empty() && !exit_done {
            self.label(&exit);
        }
        // (every return the same local: loaded here)
        if let Some(e) = self.ret_same_e.take() {
            self.line(f.close_line);
            self.ret_value(&e);
        }
        // (-O 3: the labels an unrolled loop takes after the function's)
        if self.in_late && std::env::var("NOUNRES").is_err() && has_unrollable(&f.body) {
            let n = std::env::var("UNRES").ok().and_then(|x| x.parse::<u32>().ok()).unwrap_or(46);
            for _ in 0..n {
                let _ = self.new_label();
            }
        }
        let mut body: Vec<Line> = self.out.drain(body_start..).collect();
        // (O1: the far table read through RL0)
        let mut fb_done = false;
        if let (Some(fsym), true) = (self.far_base.take(), self.level() >= 1) {
            let adb = format!("ADB:{}", fsym);
            let imm = format!("A, #{}", fsym);
            for l in body.iter_mut() {
                if let Line::Ins(o, a) = l {
                    if o == "ADDL" && *a == imm {
                        *a = "A, \u{1}".into();
                        fb_done = true;
                    } else if let Some(p) = a.find(&adb) {
                        let rest = &a[p + adb.len()..];
                        let (disp, tail) = match rest.strip_prefix('+') {
                            Some(r) => {
                                let n: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                                (n.parse::<i64>().ok(), r[n.len()..].to_string())
                            }
                            None if rest.is_empty() || rest.starts_with(',') || rest.starts_with(':') => (Some(0), rest.to_string()),
                            None => (None, String::new()),
                        };
                        if let Some(d) = disp.filter(|d| *d <= 127) {
                            let m = if d == 0 { "@\u{1}".to_string() } else { format!("@\u{1}+{}", d) };
                            *a = format!("{}{}{}", &a[..p], m, tail);
                            fb_done = true;
                        } else if let (Some(d), true) = (disp, a.starts_with("A, ") && std::env::var("NOFBWIDE").is_err()) {
                            // (past a byte's displacement: the bank from RW1,
                            // the offset from RW0)
                            *a = format!("{}ADB:@\u{11}+{}{}", &a[..p], d, tail);
                            fb_done = true;
                        }
                    }
                }
            }
            // (an element past the table's start: the offset, then RL0)
            if std::env::var("NOFBK").is_err() {
                let pre = format!("A, #{}+", fsym);
                let mut i = 0;
                while i < body.len() {
                    let k = match &body[i] {
                        Line::Ins(o, a) if o == "ADDL" && a.starts_with(&pre) => a[pre.len()..].parse::<i64>().ok(),
                        _ => None,
                    };
                    if let Some(k) = k {
                        body[i] = Line::Ins("ADDL".into(), format!("A, #{}", k));
                        body.insert(i + 1, Line::Ins("ADDL".into(), "A, \u{1}".into()));
                        fb_done = true;
                        i += 1;
                    }
                    i += 1;
                }
            }
            // (a row computed again: kept in RL2 from its first use)
            if std::env::var("NOFBROW").is_err() {
                let is_rl0 = |l: &Line| matches!(l, Line::Ins(o, a) if o == "ADDL" && a == "A, \u{1}");
                let mut kept: Option<(Vec<Line>, usize)> = None;
                let mut i = 0;
                while i < body.len() {
                    if !is_rl0(&body[i]) {
                        i += 1;
                        continue;
                    }
                    // the offset added before it, if any
                    let (k, end) = match &body[i - 1] {
                        Line::Ins(o, a) if o == "ADDL" && a.starts_with("A, #") && a[4..].parse::<i64>().is_ok() => (a[4..].parse::<i64>().unwrap(), i - 1),
                        _ => (0, i),
                    };
                    let start = (0..end).rev().find(|&j| matches!(&body[j], Line::Dbg(d) if d.contains("._LINE")) || matches!(&body[j], Line::Label(_))).map_or(0, |j| j + 1);
                    let seq: Vec<Line> = body[start..end].to_vec();
                    let reuse = match &kept {
                        Some((ks, kend)) if *ks == seq && seq.iter().any(|l| matches!(l, Line::Ins(o, _) if o == "CALLP" || o == "CALL")) => {
                            body[*kend..start].iter().all(|l| match l {
                                Line::Dbg(_) => true,
                                Line::Ins(o, a) => {
                                    let dest = a.split(", ").next().unwrap_or("");
                                    !matches!(o.as_str(), "CALL" | "CALLP" | "MULU" | "MULUW" | "DIVU" | "DIVUW")
                                        && (matches!(dest, "A" | "RL0" | "RL1" | "RL3" | "RW0" | "RW1" | "RW2" | "RW6" | "RW7" | "R4" | "R5" | "R6" | "R7")
                                            || dest.starts_with("VW") && !seq.iter().any(|q| matches!(q, Line::Ins(_, x) if x.contains(dest)))
                                            || dest.starts_with('_') && !seq.iter().any(|q| matches!(q, Line::Ins(_, x) if x.contains(dest.split(':').next().unwrap_or(dest)))))
                                }
                                _ => false,
                            })
                        }
                        _ => false,
                    };
                    if std::env::var("DBGFBROW").is_ok() {
                        eprintln!("FBROW k={} reuse={} seq={:?} kept={:?} mid={:?}", k, reuse, seq, kept.as_ref().map(|x| &x.0), kept.as_ref().map(|x| body[x.1..start].to_vec()));
                    }
                    if reuse {
                        let mut rep = vec![];
                        if k == 0 {
                            rep.push(Line::Ins("MOVL".into(), "A, RL2".into()));
                        } else {
                            rep.push(Line::Ins(if (0..=15).contains(&k) { "MOVN" } else { "MOV" }.into(), format!("A, #{}", k)));
                            rep.push(Line::Ins("ZEXTW".into(), String::new()));
                            rep.push(Line::Ins("ADDL".into(), "A, RL2".into()));
                        }
                        let n = rep.len();
                        body.splice(start..i, rep);
                        i = start + n + 1;
                        kept = Some((seq, i));
                        continue;
                    }
                    if k == 0 && seq.iter().any(|l| matches!(l, Line::Ins(o, _) if o == "CALLP" || o == "CALL")) {
                        body.insert(i, Line::Ins("MOVL".into(), "RL2, A".into()));
                        i += 2;
                        kept = Some((seq, i));
                        continue;
                    }
                    kept = None;
                    i += 1;
                }
            }
            let mut i = 0;
            while i < body.len() {
                if matches!(&body[i], Line::Ins(_, a) if a.contains("ADB:@\u{11}")) {
                    body.insert(i, Line::Ins("MOV".into(), "ADB, A".into()));
                    body.insert(i, Line::Ins("MOVW".into(), "A, \u{12}".into()));
                    i += 2;
                }
                i += 1;
            }
            if fb_done {
                // (after the parameters' copies into registers)
                let mut at = 0;
                if std::env::var("NOFBAFTERP").is_err() {
                    while at + 1 < body.len()
                        && matches!(&body[at], Line::Ins(o, a) if o == "MOVW" && a.starts_with("A, @RW3+"))
                        && matches!(&body[at + 1], Line::Ins(o, a) if o == "MOVW" && a.starts_with("VW") && a.ends_with(", A"))
                    {
                        at += 2;
                    }
                }
                body.insert(at, Line::Ins("MOVL".into(), format!("A, #{}", fsym)));
                body.insert(at + 1, Line::Ins("MOVL".into(), "\u{1}, A".into()));
            }
        }
        crate::opt::RESV01.with(|c| c.set(false));
        let body = self.set_banks(body);
        let mut body = if self.level() >= 1 { crate::opt::peephole(body) } else { body };
        if !self.reg_vars.is_empty() || fb_done {
            let mut vars: std::collections::HashSet<u8> = self.reg_vars.values().copied().collect();
            // (a long local's pair: both words)
            for n in [0u8, 2, 4, 6] {
                let t = format!("VL{}", n);
                if body.iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&t))) {
                    vars.insert(n);
                    vars.insert(n + 1);
                }
            }
            if fb_done {
                vars.insert(0);
                vars.insert(1);
            }
            if self.level() >= 1 {
                crate::opt::split_copy(&mut body);
            }
            crate::opt::CV_REGS.with(|m| *m.borrow_mut() = self.reg_vars.iter().filter(|(k, _)| unsafe { &***k }.borrow().name.as_ref() == ".cv").map(|(_, r)| *r).collect());
            let (used, vmap) = crate::opt::finalize_regs(&mut body, &vars);
            // (not where something other than a kept global holds RW0 or RW1)
            let evl = std::env::var("NOGEVLOC").is_err() && self.reg_vars.iter().any(|(k, r)| *r <= 1 && &*unsafe { &**k }.borrow().name != ".g");
            if !evl && (std::env::var("NOGEVICTN").is_err() || crate::opt::EVICT.with(|m| m.borrow().is_empty())) && vmap.iter().any(|(a, b)| *a >= 4 && *a <= 5 && *b >= 2) {
                let gk = crate::opt::G_REGKEYS.with(|m| m.borrow().iter().filter(|(r, _)| *r <= 1).max_by_key(|(r, _)| *r).map(|(_, k)| *k));
                if let Some(k) = gk {
                    crate::opt::EVICT_NEED.with(|c| c.set(Some(k)));
                }
            }
            if std::env::var("NOHIIX").is_err() {
                body = crate::opt::high_index(body);
            }
            for r in self.reg_vars.values_mut() {
                if let Some(n) = vmap.get(r) {
                    *r = *n;
                }
            }
            // (RW0 or RW1 holding a variable: a far address read through RL2,
            // or RL3 when RW4 or RW5 holds a value)
            if self.level() >= 1 && std::env::var("NOFBF3").is_err() && self.reg_vars.values().any(|r| *r <= 1) {
                fn mentions(a: &str, ks: &[&str]) -> bool {
                    ks.iter().any(|k| {
                        let mut i = 0;
                        while let Some(j) = a[i..].find(k) {
                            let at = i + j;
                            let after = a[at + k.len()..].chars().next();
                            let before = a[..at].chars().last();
                            if !after.map_or(false, |c| c.is_ascii_alphanumeric()) && !before.map_or(false, |c| c.is_ascii_alphanumeric() || c == '_') {
                                return true;
                            }
                            i = at + k.len();
                        }
                        false
                    })
                }
                let k45 = ["RW4", "RW5", "RL2", "R0", "R1", "R2", "R3"];
                for i in 0..body.len().saturating_sub(1) {
                    let ok = matches!(&body[i], Line::Ins(o, a) if o == "MOVL" && a == "RL0, A") && matches!(&body[i + 1], Line::Ins(_, a) if a.contains("@RL0") && !a.starts_with("RL0") );
                    if !ok { continue; }
                    // (RW4/RW5 read before written, past the read: held)
                    let mut held = false;
                    for l in &body[i + 2..] {
                        match l {
                            Line::Ins(o, a) => {
                                if !mentions(a, &k45) { if o == "CALLP" || o == "CALL" { break; } continue; }
                                let mut p = a.splitn(2, ',');
                                let dst = p.next().unwrap_or("").trim();
                                let src = p.next().unwrap_or("");
                                let plain = matches!(o.as_str(), "MOV" | "MOVW" | "MOVL" | "MOVN" | "MOVX");
                                held = mentions(src, &k45) || !(plain && mentions(dst, &k45));
                                break;
                            }
                            Line::Label(_) | Line::Br(..) => break,
                            _ => {}
                        }
                    }
                    let r = if held { "RL3" } else { "RL2" };
                    body[i] = Line::Ins("MOVL".into(), format!("{}, A", r));
                    if let Line::Ins(_, a) = &mut body[i + 1] {
                        *a = a.replace("@RL0", &format!("@{}", r));
                    }
                }
            }
            if let Some(f) = self.f.as_mut() {
                f.used = [false; 8];
                for w in used {
                    if (w as usize) < 8 && w != 3 {
                        f.used[w as usize] = true;
                    }
                }
                if fb_done {
                    f.used[0] = true;
                    f.used[1] = true;
                }
            }
            if fb_done {
                for l in body.iter_mut() {
                    if let Line::Ins(_, a) = l {
                        if a.contains(['\u{1}', '\u{11}', '\u{12}']) {
                            *a = a.replace('\u{1}', "RL0").replace('\u{11}', "RW0").replace('\u{12}', "RW1");
                        }
                    }
                }
            }
        }
        // (a global's address set late at the top level: after the line
        // of the statement it is set for)
        if std::env::var("NOGLTLINE").is_err() {
            let names: Vec<String> = crate::opt::GLATE_TOP.with(|m| m.borrow().iter().map(|k| format!(", #_{}", unsafe { &**k }.borrow().name)).collect());
            if !names.is_empty() {
                let mut i = 0;
                while i + 1 < body.len() {
                    if matches!(&body[i], Line::Ins(o, a) if o == "MOVW" && names.iter().any(|n| a.ends_with(n.as_str())) && (a.starts_with("RW") || a.starts_with("VW")))
                        && matches!(&body[i + 1], Line::Dbg(d) if d.trim_start_matches('\u{0}').starts_with("._LINE")) {
                        body.swap(i, i + 1);
                        i += 1;
                    }
                    i += 1;
                }
            }
        }
        // (a parameter's address taken unused: RW4, or RW5 when RW4 is in use)
        if body.iter().any(|l| matches!(l, Line::Dbg(d) if d.starts_with("\u{0}pmovea"))) {
            let first_line = body.iter().position(|l| matches!(l, Line::Dbg(d) if d.contains("._LINE"))).unwrap_or(0);
            let r4 = body.iter().any(|l| matches!(l, Line::Dbg(d) if d.contains("R, \"RW4\"")))
                || body[..first_line].iter().any(|l| matches!(l, Line::Ins(o, a) if o == "MOVW" && a.starts_with("RW4, ")));
            for l in body.iter_mut() {
                if let Line::Dbg(d) = l {
                    if let Some(m) = d.strip_prefix("\u{0}pmovea") {
                        *l = Line::Ins("MOVEA".into(), format!("RW{}, {}", if r4 { 5 } else { 4 }, m));
                    }
                }
            }
        }
        // (a register plus a symbol's address, pushed or stored: MOVEA)
        if std::env::var("NOADDRMOVEA").is_err() && self.level() >= 1 {
            body = crate::opt::addr_movea(body);
        }
        if std::env::var("NOIXKD").is_err() && self.level() >= 1 {
            body = crate::opt::movea_twice(body);
        }
        // (a field's other bits kept in RW4 in a function using RW0 anyway:
        // RW0, when free there)
        if std::env::var("NOBF4R0").is_err() && body.iter().any(|l| matches!(l, Line::Dbg(d) if d == "\u{0}bf4")) {
            let uses_rw0 = |l: &Line| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains("RW0") || a.contains("R0,") || a.ends_with("R0") || a.contains("RL0"));
            let marks: Vec<usize> = body.iter().enumerate().filter(|(_, l)| matches!(l, Line::Dbg(d) if d == "\u{0}bf4")).map(|(i, _)| i).collect();
            let mut spans = vec![];
            for &m in &marks {
                let a = (m + 1..body.len()).find(|&i| matches!(&body[i], Line::Ins(o, x) if o == "MOVW" && x == "RW4, A"));
                let b = a.and_then(|a| (a + 1..body.len()).find(|&i| matches!(&body[i], Line::Ins(o, x) if o == "ORW" && x == "A, RW4")));
                if let (Some(a), Some(b)) = (a, b) {
                    spans.push((a, b));
                }
            }
            let outside = body.iter().enumerate().any(|(i, l)| !spans.iter().any(|&(a, b)| a <= i && i <= b) && uses_rw0(l));
            if outside {
                for (a, b) in spans {
                    if !body[a..=b].iter().any(|l| uses_rw0(l)) && !body[a..=b].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..))) {
                        body[a] = Line::Ins("MOVW".into(), "RW0, A".into());
                        body[b] = Line::Ins("ORW".into(), "A, RW0".into());
                    }
                }
            }
        }
        // (optimized: memory reached through RW2 named in DTB)
        if self.level() >= 1 && std::env::var("NODTBRW2").is_err() {
            for l in body.iter_mut() {
                if let Line::Ins(o, a) = l {
                    let r6 = std::env::var("NODTBRW6").is_err();
                    if o != "MOVEA" && (a.contains("@RW2") || r6 && a.contains("@RW6")) {
                        let b = a.as_bytes();
                        let mut out = String::new();
                        let mut i = 0;
                        while i < a.len() {
                            if (a[i..].starts_with("@RW2") || r6 && a[i..].starts_with("@RW6")) && !a[i + 4..].starts_with(|c: char| c.is_ascii_digit()) {
                                let pre = i >= 4 && &a[i - 4..i] == "ADB:" || i >= 4 && &a[i - 4..i] == "DTB:" || i >= 4 && &a[i - 4..i] == "PCB:" || i >= 4 && &a[i - 4..i] == "SPB:" || i >= 4 && &a[i - 4..i] == "USB:";
                                if !pre {
                                    out.push_str("DTB:");
                                }
                            }
                            out.push(b[i] as char);
                            i += 1;
                        }
                        *a = out;
                    }
                }
            }
        }
        // (optimized: an element's field compared with a frame operand:
        // the element's address in a register, the field at its
        // displacement)
        if self.level() >= 1 && std::env::var("NOCMPREG").is_err() {
            let var_regs: std::collections::HashSet<u8> = body.iter().filter_map(|l| match l {
                Line::Dbg(d) if d.contains("._SYMBOL") && d.contains(", R, \"RW") => d.rsplit("\"RW").next().and_then(|x| x.trim_end_matches('"').parse::<u8>().ok()),
                _ => None,
            }).collect();
            let refd = |body: &[Line], r: u8| body.iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains(&format!("RW{}", r)) || r <= 1 && (a.contains("RL0") || a.contains(&format!("R{}", 2 * r)) || a.contains(&format!("R{}", 2 * r + 1))) || (r == 4 || r == 5) && a.contains("RL2")));
            let mut k = 0;
            while k + 3 < body.len() {
                let hit = matches!(&body[k], Line::Ins(o, _) if o.starts_with("MULU"))
                    && matches!(&body[k + 1], Line::Ins(o, a) if o == "ADDW" && a.starts_with("A, #_") && a[5..].contains('+'))
                    && matches!(&body[k + 2], Line::Ins(o, a) if (o == "MOVW" || o == "MOV") && a == "A, @A")
                    && (matches!(&body[k + 3], Line::Ins(o, a) if (o == "CMPW" || o == "MOV" || o == "MOVW" || o == "CMP") && a.starts_with("A, @RW3+") || matches!(o.as_str(), "CBNE" | "CWBNE" | "CBEQ" | "CWBEQ"))
                        || std::env::var("CMPREG").as_deref() == Ok("2") && match &body[k + 3] {
                            Line::Ins(o, a) => matches!(o.as_str(), "CMPW" | "CMP") && !a.starts_with("A, @RW3+") || matches!(o.as_str(), "CBNE" | "CWBNE" | "CBEQ" | "CWBEQ"),
                            Line::Br(o, _, _) => o != "BRA",
                            _ => false,
                        } || std::env::var("CMPREG").as_deref() == Ok("2") && matches!(&body[k + 3], Line::Ins(o, a) if (o == "MOVN" || o == "MOV" || o == "MOVW") && a.starts_with("A, ")) && matches!(body.get(k + 4), Some(Line::Ins(o, _)) if o == "CMPW" || o == "CMP"));
                if hit {
                    let Line::Ins(_, a1) = &body[k + 1] else { unreachable!() };
                    let (sym, d) = a1[4..].split_once('+').unwrap();
                    let (sym, d) = (sym.to_string(), d.to_string());
                    let pick = [0u8, 1, 4, 5].into_iter().find(|&r| !var_regs.contains(&r) && (r >= 4 || !refd(&body, r)) && !body[k..(k + 6).min(body.len())].iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains(&format!("RW{}", r)))));
                    if let Some(r) = pick {
                        let Line::Ins(o2, _) = &body[k + 2] else { unreachable!() };
                        let o2 = o2.clone();
                        body[k + 1] = Line::Ins("ADDW".into(), format!("A, #{}", sym));
                        body[k + 2] = Line::Ins("MOVW".into(), format!("RW{}, A", r));
                        body.insert(k + 3, Line::Ins(o2, format!("A, @RW{}+{}", r, d)));
                        if let Some(f) = self.f.as_mut() {
                            f.used[r as usize] = true;
                        }
                    }
                }
                k += 1;
            }
        }
        let fs = self.f.take().unwrap();
        self.last_exit = fs.exit.clone();

        // prologue
        let mut pro: Vec<Line> = vec![];
        let mut ret_chain = String::new();
        let ret_id = {
            let mut pre = String::new();
            // a function first declared implicitly is recorded as `int`
            let rt = if f.var.borrow().implicit { Ty::int() } else { fty.ret.clone() };
            self.dbg.chain(&mut pre, &mut ret_chain, &rt, &self.m, false)
        };
        let dl = |s: String| Line::Dbg(s);
        if self.dbg_on {
            pro.push(dl(format!(
                "._SYMBOL\t\"{}\", F, {}, {}, \"_{}\", {}",
                name,
                ret_id,
                if is_static { "S" } else { "E" },
                name,
                if fty.interrupt { "I" } else { "F" }
            )));
            pro.push(dl(format!("._FPARAM\tS, {}, {}", f.params.len(), if fty.variadic { "V" } else { "F" })));
            for p in &f.params {
                let pb = p.borrow();
                let mut pre = String::new();
                let (id, tail) = self.dbg.type_ref(&mut pre, &pb.ty, &self.m);
                let reg = self.promoted.iter().find(|x| x.1 == std::rc::Rc::as_ptr(p)).and_then(|x| self.reg_vars.get(&x.0));
                if let Some(r) = reg {
                    pro.push(dl(format!("._SYMBOL\t\"{}\", P, {}, R, \"RW{}\"", pb.name, id, r)));
                } else {
                    pro.push(dl(format!("._SYMBOL\t\"{}\", P, {}, A, {}", pb.name, id, pb.offset)));
                }
                for t in tail.lines() {
                    pro.push(dl(t.trim_start().to_string()));
                }
            }
            pro.push(dl("._FPARAM\tE".into()));
            pro.push(dl(if self.m.far_code { "._TYPED\tF".into() } else { "._TYPED\tN".into() }));
            for t in ret_chain.lines() {
                pro.push(dl(t.trim_start().to_string()));
            }
            pro.push(dl("._CONFIG\tS, F, 1".into()));
            pro.push(dl(format!("._LINE\t0, {}", f.open_line)));
        }
        pro.push(Line::Raw(";-------begin_of_function".into()));
        if !is_static {
            pro.push(Line::Ins(".GLOBAL".into(), format!("_{}", name)));
        }
        pro.push(Line::Label(format!("_{}", name)));
        if let Some(n) = self.cfg.ilm {
            pro.push(Line::Ins("MOV".into(), format!("ILM, #{}", n)));
        }
        if let Some(n) = self.cfg.regbank {
            pro.push(Line::Ins("MOV".into(), format!("RP, #{}", n)));
        }
        // (optimized: no frame link when nothing is in a frame)
        // (or a frame holding only locals never referenced)
        let no_link = self.level() >= 1 && (fs.frame == 0 || std::env::var("NOUNREFLINK").is_err()) && !fs.ret_struct
            && !body.iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains("RW3")));
        if !no_link {
            pro.push(Line::Ins("LINK".into(), format!("#{}", fs.frame)));
        }
        let mut saved: Vec<usize> = (0..3).filter(|r| fs.used[*r]).collect();
        if !fs.interrupt {
            // RW6 and RW7 are kept for the caller too
            saved.extend((6..8).filter(|r| fs.used[*r]));
        }
        if fs.interrupt {
            let calls = body.iter().any(|l| matches!(l, Line::Ins(op, _) if op == "CALLP" || op == "CALL"));
            for r in 4..8 {
                if fs.used[r] || (calls && r < 6) {
                    saved.push(r);
                }
            }
        }
        let save_list = saved.iter().map(|r| format!("RW{}", r)).collect::<Vec<_>>().join(",");
        if !saved.is_empty() {
            pro.push(Line::Ins("PUSHW".into(), format!("({})", save_list)));
        }
        // a struct result: the caller's buffer address (in A) is kept
        if fs.ret_struct {
            pro.push(Line::Ins("PUSHW".into(), "A".into()));
        }
        if self.dbg_on {
            let hw = if fs.interrupt { 12 } else { 0 };
            let rs = if fs.ret_struct { 2 } else { 0 };
            pro.push(dl(format!("._FUNCTION\t\"RW3\", \"RW3\", {}", if no_link { 0 } else { 2 + hw + rs + fs.frame + 2 * saved.len() as i32 })));
            pro.push(dl("._CONFIG\tS, B".into()));
        }
        if self.cfg.inf.is_some() {
            pro.push(Line::Dbg(format!("\u{3}F{}", f.open_line)));
        }
        self.out.extend(pro);
        let mut body = body;
        // (optimized: code merged at the end, after the closing line)
        let tail: Vec<Line> = match body.iter().position(|l| matches!(l, Line::Dbg(d) if d == "\u{5}")) {
            Some(k) => body.split_off(k).into_iter().skip(1).collect(),
            None => vec![],
        };
        // (the body ending in code already under the closing line: not again)
        let dup = std::env::var("NOXJDUP").is_err() && tail.is_empty() && {
            let mut r = false;
            for (i, l) in body.iter().enumerate().rev() {
                match l {
                    Line::Ins(..) => continue,
                    Line::Dbg(d) if d.starts_with("._LINE") => {
                        r = d.ends_with(&format!(", {}", f.close_line)) && !matches!(body.last(), Some(Line::Dbg(_))) && i > 0 && matches!(body[i - 1], Line::Label(_));
                        break;
                    }
                    _ => break,
                }
            }
            r
        };
        self.out.extend(body);
        if !dup {
            self.line(f.close_line);
        }
        self.out.extend(tail);
        self.dbgl("._CONFIG\tE".into());
        self.line(f.close_line);
        if fs.ret_struct {
            self.emit("POPW", "A");
        }
        if !saved.is_empty() {
            self.emit("POPW", &format!("({})", save_list));
        }
        if !no_link {
            self.emit0("UNLINK");
        }
        if fs.interrupt {
            self.emit0(if self.f16 { "RETIQ" } else { "RETI" });
        } else if self.m.far_code {
            self.emit0("RETP");
        } else {
            self.emit0("RET");
        }
        self.dbgl("._CONFIG\tE".into());
    }

    // ------------------------------------------------------------ statements

    fn stmt(&mut self, s: &Stmt) {
        self.stmt_t(s, false)
    }

    /// `tail`: the statement is the last thing before the function's exit.
    fn stmt_t(&mut self, s: &Stmt, tail: bool) {
        // (a chain of tests decided whole by known conditions: one label
        // more taken after, as for its tests)
        if let Stmt::If(c, _, _, line) = s {
            if matches!(c.kind, ExprKind::Const(_)) && !self.kc_in && crate::opt::KC_FOLDED.with(|m| m.borrow().contains(line)) {
                let n: usize = std::env::var("KCFL").ok().and_then(|x| x.parse().ok()).unwrap_or(1);
                let pre = std::env::var("KCFPRE").is_ok();
                if pre {
                    for _ in 0..n {
                        self.new_label();
                    }
                }
                self.kc_in = true;
                self.stmt_t(s, tail);
                self.kc_in = false;
                if !pre {
                    for _ in 0..n {
                        self.new_label();
                    }
                }
                return;
            }
        }
        if self.pre_at == Some(s as *const Stmt) {
            self.pre_at = None;
            if matches!(self.f.as_ref().unwrap().conts.last(), Some(None)) {
                let l = self.new_label();
                *self.f.as_mut().unwrap().conts.last_mut().unwrap() = Some(l);
            }
        }
        // (-O 3: an if holding a loop: its own two labels numbered after
        // everything inside it)
        if let Stmt::If(_, a, b, _) = s {
            let p = s as *const Stmt;
            if self.loops_late() && std::env::var("NOIFPOST").is_err() && !self.if_post.contains(&p)
                && (stmt_has_loop(a) || b.as_ref().map_or(false, |b| stmt_has_loop(b)) || std::env::var("NOIFPOSTALL").is_err() && self.in_late)
            {
                self.if_post.insert(p);
                self.if_mid.remove(&p);
                // (-O 3, late: an or-test if, no else, a loop in its then arm: one label more first)
                if std::env::var("NOLOREX").is_err() && self.in_late && b.is_none() && stmt_has_loop(a) && matches!(s, Stmt::If(c, ..) if matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LOr, ..))) {
                    self.label_n += 1;
                }
                let n0 = self.label_n;
                let start = self.out.len();
                self.stmt_t(s, tail);
                self.if_post.remove(&p);
                let n1 = self.label_n;
                let mid = self.if_mid.remove(&p).filter(|_| std::env::var("NOIFMID").is_err());
                let ce = self.if_cond_end.remove(&p);
                // (an or's test, no else: the then label after the test's)
                let lor = std::env::var("NOLORTHEN").is_err() && b.is_none() && matches!(s, Stmt::If(c, ..) if matches!(&strip_casts(c).kind, ExprKind::Bin(BinOp::LOr, ..)) || self.in_late && match std::env::var("LANDOR").as_deref() { Ok("1") => matches!(&strip_casts(c).kind, ExprKind::Un(UnOp::LNot, x) if matches!(strip_casts(x).kind, ExprKind::Bin(BinOp::LOr, ..))), Ok("2") => matches!(&strip_casts(c).kind, ExprKind::Un(UnOp::LNot, x) if matches!(&strip_casts(x).kind, ExprKind::Bin(BinOp::LOr, l, r) if matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) || matches!(strip_casts(r).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)))), _ => false }) && ce.map_or(false, |ce| ce > n0 + 2 && ce <= n1);
                // (no else label of its own: in place)
                let ne_none = std::env::var("NONENOMAP").is_err() && self.ne_none.remove(&p);
                let elast = std::env::var("NOELAST").is_err() && mid.is_some() && self.brk_next.get(&p) != Some(&5) && self.in_late && stmt_falls(a) && b.as_ref().map_or(false, |b| !stmt_falls(b));
                if n1 >= n0 + 2 && !ne_none {
                    let map0 = |k: u32| -> u32 {
                        if k < n0 || k >= n1 {
                            return k;
                        }
                        if lor {
                            let ce = ce.unwrap();
                            return if k == n0 {
                                ce - 2
                            } else if k == n0 + 1 {
                                n1 - 1
                            } else if k < ce {
                                k - 2
                            } else {
                                k - 1
                            };
                        }
                        // (with an else: the then arm's, the if's two, the
                        // else arm's, the end)
                        // (H4: the then label first, the else label after
                        // the then arm's, the end after the else arm's)
                        // (the else arm leaving, the then arm falling: the
                        // end numbered before the else)
                        if elast {
                            let m = mid.unwrap();
                            return if k == n0 {
                                k
                            } else if k == n0 + 1 {
                                m
                            } else if k < m {
                                k - 1
                            } else if k == m {
                                m - 1
                            } else {
                                k
                            };
                        }
                        if std::env::var("NOIFH4").is_err() {
                            return if k == n0 {
                                k
                            } else if k == n0 + 1 {
                                match mid {
                                    Some(m) => m - 1,
                                    None => n1 - 1,
                                }
                            } else if mid.map_or(true, |m| k < m) {
                                k - 1
                            } else if Some(k) == mid {
                                n1 - 1
                            } else {
                                k - 1
                            };
                        }
                        if let Some(m) = mid {
                            return if k < n0 + 2 {
                                k - n0 + m - 2
                            } else if k < m {
                                k - 2
                            } else if k == m {
                                n1 - 1
                            } else {
                                k - 1
                            };
                        }
                        if k < n0 + 2 {
                            k - n0 + n1 - 2
                        } else {
                            k - 2
                        }
                    };
                    // (-O 3, late: an or's test with an else: the then arm
                    // reached at the or's own label, numbered after the then label)
                    let lore = std::env::var("LORE").is_ok() && b.is_some() && (std::env::var("LORE2").is_err() || stmt_falls(a)) && matches!(s, Stmt::If(c, ..) if matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LOr, ..))) && ce.map_or(false, |ce| ce > n0 + 2 && ce <= n1);
                    let map = |k: u32| -> u32 {
                        if lore {
                            let o = ce.unwrap() - 1;
                            if k == n0 {
                                return map0(o);
                            }
                            if k == o {
                                return map0(n0);
                            }
                        }
                        map0(k)
                    };
                    let fix = |t: &str| -> String {
                        let mut out = String::new();
                        let mut rest = t;
                        while let Some(i) = rest.find("L_") {
                            let ok = i == 0 || !rest.as_bytes()[i - 1].is_ascii_alphanumeric() && rest.as_bytes()[i - 1] != b'_';
                            out.push_str(&rest[..i + 2]);
                            rest = &rest[i + 2..];
                            let d = rest.bytes().take_while(|c| c.is_ascii_digit()).count();
                            if ok && d > 0 {
                                let k: u32 = rest[..d].parse().unwrap();
                                out.push_str(&map(k).to_string());
                                rest = &rest[d..];
                            }
                        }
                        out.push_str(rest);
                        out
                    };
                    if let Some(f) = self.f.as_mut() {
                        f.exit = fix(&f.exit);
                        // (the labels open loops and switches took inside)
                        for b in f.breaks.iter_mut().chain(f.conts.iter_mut()).flatten() {
                            *b = fix(b);
                        }
                    }
                    self.last_exit = fix(&self.last_exit);
                    self.switch_ends = self.switch_ends.iter().map(|x| fix(x)).collect();
                    for l in self.out[start..].iter_mut() {
                        match l {
                            Line::Label(n) => *n = fix(n),
                            Line::Br(_, a, t) => {
                                *t = fix(t);
                                *a = fix(a);
                            }
                            Line::Ins(_, a) => *a = fix(a),
                            _ => {}
                        }
                    }
                }
                return;
            }
        }
        let is_last = std::mem::take(&mut self.last_stmt);
        let prev_stmt = self.prev_stmt.take();
        let block_defs = std::mem::take(&mut self.block_defs);
        match s {
            Stmt::Block(v, e, st) if tail => {
                self.inf_sync(*st);
                if std::env::var("NOTAILLOOP").is_err() {
                    // (a loop just before a break: entered at its test)
                    for k in 1..v.len() {
                        if matches!(v[k], Stmt::Break(..)) {
                            if let Stmt::For(_, _, _, b, ..) = &v[k - 1] {
                                self.tail_loops.insert(&**b as *const Stmt);
                            }
                        }
                    }
                }
                for (k, s) in v.iter().enumerate() {
                    self.prev_stmt = if k > 0 { if let Stmt::Expr(e) = &v[k - 1] { Some(e.clone()) } else { None } } else { None };
                    self.block_defs = defs_before(v, k);
                    self.last_stmt = k + 1 == v.len();
                    self.stmt_t(s, k + 1 == v.len());
                }
                if *st != 0 {
                    self.inf_sync(*e);
                }
                return;
            }
            Stmt::Return(Some(e), line) if tail && self.ret_same => {
                self.exit_label();
                self.line(*line);
                self.ret_same_e = Some(e.clone());
                return;
            }
            Stmt::Return(e, line) if tail => {
                // the exit label is numbered after a ?: value's labels
                if !e.as_ref().map_or(false, |e| matches!(strip_casts(e).kind, ExprKind::Cond(..))) {
                    self.exit_label();
                }
                self.line(*line);
                if let Some(e) = e {
                    self.ret_value(e);
                }
                self.exit_label();
                return;
            }
            _ => {}
        }
        match s {
            Stmt::Expr(e) if e.line == crate::opt::SUNK && self.level() >= 1 => {
                // optimized: a store after a join, made at the next line
                self.sunk.push(e.clone());
            }
            Stmt::Expr(e) if self.level() >= 1 && matches!(&e.kind, ExprKind::Assign(None, l, _) if is_atemp(l)) => {
                // optimized: an arm's value left in A
                self.line(e.line);
                if let ExprKind::Assign(None, _, r) = &e.kind {
                    if !is_atemp(strip_casts(r)) {
                        self.ev(r);
                    }
                }
            }
            Stmt::Expr(e) => {
                self.expr_at = self.out.len();
                self.pre_step = match &e.kind {
                    ExprKind::IncDec(_, true, x) => step_key(x).map(|k| (k, e.line)),
                    _ => None,
                };
                // (optimized: a parameter loaded on entry has no line)
                if e.line != 0 || self.level() == 0 {
                    self.line(e.line);
                }
                if is_struct_discard(e) {
                    self.struct_discard(e);
                } else {
                    let at = self.out.len();
                    self.effect(e);
                    // -K SIZE: p->m = (x = v): the pointer loaded after the
                    // inner assignment, just before the value stored
                    let chain = matches!(&e.kind, ExprKind::Assign(None, l, r) if matches!(strip_casts(l).kind, ExprKind::Member(..) | ExprKind::Deref(_)) && matches!(strip_casts(r).kind, ExprKind::Assign(None, ..)));
                    if chain && std::env::var("NOKSPTR").is_err() && self.cfg.kopts.iter().any(|k| k == "SIZE") {
                        let ins: Vec<usize> = (at..self.out.len()).filter(|&k| matches!(self.out[k], Line::Ins(..))).collect();
                        if let (Some(&f), Some(&last)) = (ins.first(), ins.last()) {
                            if let (Line::Ins(o, a), Line::Ins(_, sa)) = (self.out[f].clone(), self.out[last].clone()) {
                                let r = a.split(',').next().unwrap_or("").trim().to_string();
                                let src = a.splitn(2, ", ").nth(1).unwrap_or("").to_string();
                                let ptr_load = o == "MOVW" && (r.starts_with("RW") || r.starts_with("VW")) && r.len() == 3 && !src.starts_with('#') && !src.starts_with("RW") && !src.starts_with("VW") && src != "A";
                                let stores = sa.starts_with(&format!("@{}", r)) && sa.ends_with(", A");
                                let k = ins.len();
                                let used_between = ins[1..k - 1].iter().any(|&j| matches!(&self.out[j], Line::Ins(_, x) if x.contains(&r)));
                                if ptr_load && stores && k >= 3 && !used_between {
                                    let before = ins[k - 2];
                                    let l = self.out.remove(f);
                                    self.out.insert(before - 1, l);
                                    // (the value's register given out first)
                                    let tmp = self.out[at..].iter().find_map(|x| match x {
                                        Line::Ins(o, a) if o == "MOVW" && a.ends_with(", A") && a.len() == 6 && (a.starts_with("RW") || a.starts_with("VW")) => Some(a[..3].to_string()),
                                        _ => None,
                                    });
                                    if let Some(t) = tmp.filter(|t| *t != r && t[..2] == r[..2] && std::env::var("NOKSPSWAP").is_err()) {
                                        for x in self.out[at..].iter_mut() {
                                            if let Line::Ins(_, a) = x {
                                                *a = a.replace(&r, "\u{1}").replace(&t, &r).replace('\u{1}', &t);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // (an address put aside: the statement it was taken for on the same line)
                if matches!(&e.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if &*v.borrow().name == ".pa")) {
                    PA_LINE.with(|p| p.set(Some(e.line)));
                }
                // -INF: a function declared implicitly here: the line read
                // past the statement
                if self.cfg.inf.is_some() && std::env::var("NOIMPLRD").is_err() {
                    let mut rd = 0;
                    walk_expr(e, &mut |x| if let ExprKind::Var(v) = &x.kind {
                        let vb = v.borrow();
                        if vb.implicit_read != 0 && vb.line == x.line {
                            rd = vb.implicit_read;
                        }
                    });
                    if rd != 0 {
                        self.inf_read(rd);
                    }
                }
            }
            Stmt::Block(v, e, st) => {
                // (-INF: its braces read)
                self.inf_sync(*st);
                if std::env::var("NOTAILLOOP").is_err() {
                    // (a loop just before a break: entered at its test)
                    for k in 1..v.len() {
                        if matches!(v[k], Stmt::Break(..)) {
                            if let Stmt::For(_, _, _, b, ..) = &v[k - 1] {
                                self.tail_loops.insert(&**b as *const Stmt);
                            }
                        }
                    }
                }
                for (k, s) in v.iter().enumerate() {
                    self.prev_stmt = if k > 0 { if let Stmt::Expr(e) = &v[k - 1] { Some(e.clone()) } else { None } } else { None };
                    self.block_defs = defs_before(v, k);
                    self.last_stmt = k + 1 == v.len();
                    self.last_real = v[k + 1..].iter().all(|x| matches!(x, Stmt::Empty(_)));
                    self.stmt(s);
                }
                if *st != 0 {
                    self.inf_sync(*e);
                }
            }
            Stmt::Empty(l) if *l & 0x4000_0000 != 0 && *l != u32::MAX => self.line(*l & !0x4000_0000),
            Stmt::Empty(_) => {}
            Stmt::Decl(v, line) => {
                self.local_symbol(v);
                let vb = v.borrow();
                if vb.storage == Storage::Static || vb.init.is_none() {
                    return;
                }
                self.line(*line);
                match vb.init.clone() {
                    Some(Init::Expr(e)) => {
                        let dst = Mem::Frame(vb.offset);
                        let ty = vb.ty.clone();
                        drop(vb);
                        self.store_to(&dst, &ty, &e);
                    }
                    Some(init) => {
                        // an aggregate: copied from a constant image
                        let k = self.alloc_ls();
                        self.templates.push((k, vb.ord, vb.ty.clone(), init));
                        let (off, size) = (vb.offset, vb.ty.size(&self.m));
                        drop(vb);
                        self.emit("MOVEA", &format!("A, @RW3+{}", off));
                        self.emit("MOVW", &format!("A, #LS_{}", k));
                        self.rw0_count();
                        self.emit("MOVW", &format!("RW0, #{}", size));
                        self.use_reg(0);
                        self.emit("MOVSI", "DTB, DTB");
                    }
                    None => {}
                }
            }
            Stmt::If(c, a, b, line) if b.is_none() && stmt_empty(a) && !matches!(c.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && (expr_pure(c) || matches!(c.kind, ExprKind::Call(..))) => {
                // if (c) {}: nothing but the line (a call made for its effect)
                self.line(*line);
                // (its two labels numbered all the same)
                if std::env::var("NOEMPTYL").is_err() {
                    self.label_n += 2;
                }
                if !expr_pure(c) {
                    self.effect(c);
                }
                // (-INF: its `}` read)
                if let (Stmt::Block(_, e, _), true) = (&**a, std::env::var("NOEMPTYIFE").is_err()) {
                    self.inf_read(*e);
                }
            }
            Stmt::If(c, a, b, line) if std::env::var("NOIFKFOLD").is_err() && self.level() >= 1 && b.is_some() && matches!(&c.kind, ExprKind::Bin(BinOp::Eq | BinOp::Ne, x, y) if const_of(strip_casts(x)).is_some() && const_of(strip_casts(y)).is_some() && ((const_of(strip_casts(x)) == const_of(strip_casts(y))) == matches!(c.kind, ExprKind::Bin(BinOp::Ne, ..)))) => {
                // (a test known false: the else arm only, the test's line after)
                let nl: usize = std::env::var("IFKL").ok().and_then(|x| x.parse().ok()).unwrap_or(if self.in_late && std::env::var("IFKLATE").is_ok() { 2 } else { 3 });
                for _ in 0..nl {
                    self.new_label();
                }
                let pos = std::env::var("NOIFKPOS").is_err() && matches!(b.as_deref(), Some(Stmt::If(..)));
                // (first in an arm: no line; last: after the arm's jump;
                // else before)
                let first = pos && matches!(self.out.iter().rev().find(|l| !matches!(l, Line::Dbg(_) | Line::Label(_))), Some(Line::Br(o, ..)) if o != "BRA");
                let last = pos && self.last_real;
                let bef = pos && !first && !last;
                if bef && *line != crate::opt::NOLINE {
                    self.line(*line);
                }
                self.stmt(b.as_ref().unwrap());
                if !bef && !first && *line != crate::opt::NOLINE {
                    self.line(*line);
                    if last && matches!(self.out.last(), Some(Line::Dbg(_))) {
                        self.kf_tail = Some(self.out.len() - 1);
                    }
                }
                let _ = a;
            }
            Stmt::If(..) if std::env::var("NOEMPTYIF").is_err() && !self.empty_if && self.level() >= 1 && {
                fn empty(s: &Stmt) -> bool {
                    match s {
                        Stmt::Block(v, ..) => v.iter().all(empty),
                        Stmt::Empty(_) => true,
                        Stmt::If(c, a, b, _) => {
                            // (a chain over a bit field kept)
                            let mut bf = false;
                            crate::ast::walk_expr(c, &mut |x| bf |= is_bitfield(x));
                            let chain = matches!(c.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                            expr_pure(c) && !(chain && (bf || std::env::var("EMPTYNOCHAIN").is_ok())) && empty(a) && b.as_ref().map_or(true, |b| empty(b))
                        }
                        // (a variable stored to itself)
                        Stmt::Expr(e) if std::env::var("NOEMPTYSELF").is_err() => matches!(&e.kind, ExprKind::Assign(None, l, r)
                            if expr_pure(r) && matches!((&l.kind, &r.kind), (ExprKind::Var(x), ExprKind::Var(y)) if Rc::ptr_eq(x, y))),
                        _ => false,
                    }
                }
                empty(s)
            } => {
                // (an if with nothing to do: its labels taken, no code)
                let at = self.out.len();
                let was = std::mem::replace(&mut self.empty_if, true);
                self.stmt(s);
                self.empty_if = was;
                self.out.truncate(at);
                if let Stmt::If(_, _, _, line) = s {
                    if *line != crate::opt::NOLINE && std::env::var("NOEMPTYLINE").is_err() {
                        self.line(*line);
                    }
                }
            }
            Stmt::If(c, a, b, line) if std::env::var("NOLITIF").is_err() && self.level() >= 1 && matches!(c.kind, ExprKind::Const(_)) && *line != crate::opt::NOLINE && !crate::opt::KC_FOLDED.with(|m| m.borrow().contains(line)) => {
                // (a constant test: the live arm only, the test's line after
                // the arm's first branch, or after the arm)
                let ExprKind::Const(v) = c.kind else { unreachable!() };
                let n: usize = std::env::var("LITN").ok().and_then(|x| x.parse().ok()).unwrap_or(2);
                for _ in 0..n {
                    self.new_label();
                }
                let (live, dead) = if v != 0 { (Some(&**a), b.as_deref()) } else { (b.as_deref(), Some(&**a)) };
                if let (Some(d), true) = (dead, std::env::var("LITDEADF").is_ok()) {
                    let at = self.out.len();
                    self.stmt(d);
                    self.out.truncate(at);
                }
                // (an else-if live: the else's label first)
                let elif_live = b.is_some() && matches!(live, Some(Stmt::If(..)));
                let lend = if elif_live { Some(self.new_label()) } else { None };
                let at = self.out.len();
                if let Some(l) = live {
                    self.stmt(l);
                }
                if let (Some(d), true) = (dead, std::env::var("LITDEAD").is_ok()) {
                    let at = self.out.len();
                    self.stmt(d);
                    self.out.truncate(at);
                }
                // (an else's label after)
                if b.is_some() && !elif_live {
                    self.new_label();
                }
                if let Some(l) = &lend {
                    // (the else-if's own end: the chain's)
                    let last = self.out.iter().rposition(|x| !matches!(x, Line::Dbg(_)));
                    if let Some(Line::Label(x)) = last.filter(|&p| p >= at).map(|p| self.out[p].clone()) {
                        for y in self.out[at..].iter_mut() {
                            match y {
                                Line::Label(n) | Line::Br(_, _, n) if *n == x => *n = l.clone(),
                                _ => {}
                            }
                        }
                    } else {
                        self.label(l);
                    }
                }
                // (not the line already current)
                let cur = self.out.iter().rev().find_map(|l| if let Line::Dbg(d) = l { d.trim_start_matches(|c: char| c < ' ').strip_prefix("._LINE\t0, ").and_then(|x| x.parse::<u32>().ok()) } else { None });
                if *line != crate::opt::NOLINE && (cur != Some(*line) || std::env::var("LITCUR").is_err()) {
                    let k = self.out.len();
                    self.line(*line);
                    if let Some(p) = self.out[at..k].iter().position(|l| matches!(l, Line::Br(..))) {
                        let ln: Vec<Line> = self.out.drain(k..).collect();
                        let p = at + p + 1;
                        for (j, l) in ln.into_iter().enumerate() {
                            self.out.insert(p + j, l);
                        }
                    }
                }
            }
            Stmt::If(c, a, _b, _line) if std::env::var("NOIFKLIT").is_err() && self.level() >= 1 && {
                // (a test constant as written, or by a local's constant: not a
                // global's value read as one)
                let k = |x: &Expr| matches!(x.kind, ExprKind::Const(_));
                let gc = match &c.kind {
                    ExprKind::Bin(BinOp::Eq | BinOp::Ne, x, y) => k(x) && k(y),
                    ExprKind::Un(UnOp::LNot, x) => k(x),
                    _ => false,
                };
                fn kv(e: &Expr) -> Option<i64> {
                    match &e.kind {
                        ExprKind::Const(v) => Some(*v),
                        ExprKind::Cast(x, _) => {
                            if !matches!(x.kind, ExprKind::Const(_)) || x.ty.q & 64 == 0 {
                                return None;
                            }
                            let v = kv(x)?;
                            let sz = e.ty.size(&Model::default());
                            Some(if sz >= 8 { v } else if e.ty.is_signed() { let b = 64 - 8 * sz as u32; (v << b) >> b } else { v & ((1i64 << (8 * sz)) - 1) })
                        }
                        ExprKind::Bin(o, a, b) => {
                            let (a, b) = (kv(a)?, kv(b)?);
                            Some(match o {
                                BinOp::And => a & b,
                                BinOp::Or => a | b,
                                BinOp::Xor => a ^ b,
                                BinOp::Add => a + b,
                                BinOp::Sub => a - b,
                                BinOp::Eq => (a == b) as i64,
                                BinOp::Ne => (a != b) as i64,
                                BinOp::Lt => (a < b) as i64,
                                BinOp::Gt => (a > b) as i64,
                                BinOp::Le => (a <= b) as i64,
                                BinOp::Ge => (a >= b) as i64,
                                _ => return None,
                            })
                        }
                        ExprKind::Un(UnOp::LNot, x) => Some((kv(x)? == 0) as i64),
                        _ => None,
                    }
                }
                !gc && matches!(kv(c), Some(v) if v != 0)
            } => {
                // (the then arm only; the test and its line gone)
                let n: usize = 2;
                let mut kl = vec![];
                for _ in 0..n {
                    kl.push(self.new_label());
                }
                // (right after a label: that label named as this test's own)
                if std::env::var("NOKTLAB").is_err() {
                    if let Some(Line::Label(p)) = self.out.iter().rev().find(|l| !matches!(l, Line::Dbg(d) if !crate::opt::is_line(&Line::Dbg(d.clone())))).cloned() {
                        if p.starts_with("L_") {
                            for x in self.out.iter_mut() {
                                match x {
                                    Line::Label(t) | Line::Br(_, _, t) if *t == p => *t = kl[0].clone(),
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                let at = self.out.len();
                self.stmt(a);
                // (the test's line after the arm's first branch)
                if std::env::var("NOKLITLINE").is_err() && _b.as_deref().map_or(true, |x| matches!(x, Stmt::If(..))) && *_line != crate::opt::NOLINE {
                    if let Some(p) = self.out[at..].iter().position(|l| matches!(l, Line::Br(..))) {
                        let mark = if self.dbg_on { "" } else { "\u{0}" };
                        self.out.insert(at + p + 1, Line::Dbg(format!("{}._LINE\t0, {}", mark, _line)));
                    }
                }
                // (the dead arm's labels still taken)
                if _b.is_some() {
                    let l = self.new_label();
                    if std::env::var("NOIFKLEND").is_err() {
                        self.br("BRA", &l);
                        self.label(&l);
                    }
                }
                if let (Some(b), true) = (_b, std::env::var("NOIFKLDEAD").is_err()) {
                    let at = self.out.len();
                    self.stmt(b);
                    self.out.truncate(at);
                }
            }
            Stmt::If(c, a, b, line) if std::env::var("NOIFKTRUE").is_err() && self.level() >= 1 && b.is_some() && {
                // (a test known true: two constants compared, or a constant's negation)
                // (bare constants: a const local's own test is not folded here)
                let k = |x: &Expr| match x.kind { ExprKind::Const(v) => Some(v), _ => None };
                match &c.kind {
                    ExprKind::Bin(BinOp::Eq, x, y) => matches!((k(x), k(y)), (Some(p), Some(q)) if p == q),
                    ExprKind::Bin(BinOp::Ne, x, y) => matches!((k(x), k(y)), (Some(p), Some(q)) if p != q),
                    ExprKind::Un(UnOp::LNot, x) => k(x) == Some(0),
                    _ => false,
                }
            } => {
                // (a test known true: the then arm only, the test's line after)
                let nl: usize = std::env::var("IFKTL").ok().and_then(|x| x.parse().ok()).unwrap_or(3);
                for _ in 0..nl {
                    self.new_label();
                }
                self.stmt(a);
                if *line != crate::opt::NOLINE {
                    self.line(*line);
                }
                // (its join still a block's start)
                self.out.push(Line::Dbg("\u{0}blk".into()));
            }
            Stmt::If(c, a, b, line) => {
                // (a loop first in the then arm, the test setting a local)
                if std::env::var("NOIFDEFLOOP").is_err() {
                    let first = match &**a { Stmt::Block(v, ..) => v.iter().find(|x| !matches!(x, Stmt::Empty(_))), s => Some(s) };
                    if let Some(Stmt::For(_, _, _, fb, ..)) = first {
                        let mut d = vec![];
                        crate::ast::walk_expr(c, &mut |y| if let ExprKind::Assign(None, l, _) = &y.kind { if let ExprKind::Var(x) = &strip_casts(l).kind { d.push(std::rc::Rc::as_ptr(x)); } });
                        if !d.is_empty() {
                            self.cond_defs.insert(&**fb as *const Stmt, d);
                        }
                    }
                }
                if std::env::var("NOTAILLOOP").is_err() && b.is_some() {
                    // (a loop ending a then arm: entered at its test)
                    let last = match &**a { Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))), s => Some(s) };
                    if let Some(Stmt::For(_, _, _, b, ..)) = last {
                        self.tail_loops.insert(&**b as *const Stmt);
                    }
                }
                if std::env::var("DBGIF").is_ok() {
                    eprintln!("IF line {} cond={} late={} label_n={} else={:?} then={:?}", line, match &strip_casts(c).kind { ExprKind::Bin(op, l, r) => format!("{:?}({},{})", op, matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd|BinOp::LOr, ..)), matches!(strip_casts(r).kind, ExprKind::Bin(BinOp::LAnd|BinOp::LOr, ..))), ExprKind::Un(op, _) => format!("{:?}", op), _ => "other".into() }, self.in_late, self.label_n, b.as_deref().map(|b| match b { Stmt::Block(v, _, st) => format!("blk st={} n={} {:?}", st, v.len(), v.first().map(|x| std::mem::discriminant(x))), _ => "stmt".into() }), match &**a { Stmt::Block(v, _, st) => format!("blk st={} n={}", st, v.len()), Stmt::Return(..) => "ret".into(), _ => "stmt".into() });
                }
                let was_else = std::mem::take(&mut self.else_if);
                if *line != crate::opt::NOLINE {
                    self.line(*line);
                    // (a shared lead test dropped: its line kept)
                    if crate::opt::LEAD_DUP.with(|m| m.borrow().contains(line)) {
                        self.out.push(Line::Dbg(format!("._LINE\t0, {}", line)));
                    }
                }
                // (a then arm made only to jump over the else: no label of
                // its own)
                let keepj = matches!(&**a, Stmt::Block(_, _, st) if *st == crate::opt::KEEP_JUMP);
                let lthen = if keepj { "L_99999".to_string() } else { self.new_label() };
                // (an else made by moving a store into it: its label given
                // in the late pass, the if's own the end's)
                let late_else = !self.in_late && matches!(b.as_deref(), Some(Stmt::Block(_, _, st)) if *st == crate::opt::LATE_ELSE);
                // (-O 3, late: such an else: a label more first)
                if std::env::var("LELX").as_deref() == Ok("1") && self.in_late && matches!(b.as_deref(), Some(Stmt::Block(_, _, st)) if *st == crate::opt::LATE_ELSE) {
                    self.label_n += 1;
                }
                let baft = std::mem::take(&mut self.brk_aft) && self.brk_mid && b.is_none();
                if std::mem::take(&mut self.brk_mid) && b.is_none() && !baft {
                    let l = self.new_label();
                    *self.f.as_mut().unwrap().breaks.last_mut().unwrap() = Some(l);
                }
                let ne_code = if self.in_late && b.is_none() { self.brk_next.get(&(s as *const Stmt)).copied().unwrap_or(0) } else { 0 };
                // (-O 3, late: no else, followed by a return: no end label of its own)
                let ne_skip = std::env::var("NONERET").is_err() && matches!(ne_code, 3 | 4) && !(std::env::var("NONERF").is_err() && ne_code == 3 && stmt_falls(a));
                let (lelse, lend_pre) = if ne_skip && !late_else {
                    self.ne_none.insert(s as *const Stmt);
                    self.brk_ph += 1;
                    (format!("L_Q{}", self.brk_ph), None)
                } else if late_else {
                    let e = self.new_label();
                    self.late_ph += 1;
                    (format!("L_{}", LATE_BASE + self.late_ph), Some(e))
                } else {
                    (self.new_label(), None)
                };
                // (-O 3, late: both arms leaving, outside loops, loops in
                // it, not in a switch: its end numbered first)
                let lend_pre = if lend_pre.is_none() && std::env::var("NOLENDEARLY").is_err() && self.in_late && b.as_ref().map_or(false, |b| !stmt_falls(a) && !stmt_falls(b))
                    && self.f.as_ref().unwrap().conts.is_empty() && self.loops_left > 0
                    && !(std::env::var("NOLESW").is_err() && !self.f.as_ref().unwrap().breaks.is_empty()) {
                    Some(self.new_label())
                } else {
                    lend_pre
                };
                if baft {
                    let l = self.new_label();
                    *self.f.as_mut().unwrap().breaks.last_mut().unwrap() = Some(l);
                }
                // (a loop body's last if left by a break: false to the step)
                let tailc = b.is_none() && self.cont_tail == Some(s as *const Stmt);
                let lelse = if tailc {
                    self.cont_tail = None;
                    let f = self.f.as_mut().unwrap();
                    if matches!(f.conts.last(), Some(None)) {
                        *f.conts.last_mut().unwrap() = Some("L_CONTPH".to_string());
                    }
                    f.conts.last().cloned().flatten().unwrap_or(lelse)
                } else {
                    lelse
                };
                let lead = b.is_some() && crate::opt::LEAD_END.with(|m| m.borrow().contains(line));
                if lead {
                    self.lead_fail = Some("L_LEADPH".to_string());
                }
                if self.m.far_data && !self.f16 && std::env::var("NOADB0").is_err() {
                    if let Some(m) = adb0_mode(c, a) {
                        self.out.push(Line::Dbg(format!("\u{0}adb0{}", m)));
                    }
                }
                let cat = self.out.len();
                self.orx_cond = strip_casts(c) as *const Expr;
                self.orx_ctx = Some((std::env::var("ORXL").is_ok() && !stmt_has_loop(a) && !(std::env::var("ORXL3").is_ok() && matches!(b.as_deref(), Some(Stmt::If(..)))) && (std::env::var("ORXL2").is_err() || !matches!(&strip_casts(c).kind, ExprKind::Bin(BinOp::LOr, l, r) if matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd, ..)) || matches!(strip_casts(r).kind, ExprKind::Bin(BinOp::LAnd, ..))))) || (std::env::var("ORXRET").is_ok() && !stmt_falls(a)) || (std::env::var("ORXELSE").is_ok() && b.is_some()) || matches!(&**a, Stmt::Block(v, ..) if matches!(v.iter().find(|x| !matches!(x, Stmt::Empty(_))), Some(Stmt::If(..)))) || matches!(&**a, Stmt::If(..)));
                self.cond_with(c, false, &lelse, &lthen);
                self.orx_ctx = None;
                self.orx_cond = std::ptr::null();
                self.if_cond_end.insert(s as *const Stmt, self.label_n);
                if std::env::var("NOCONDROW").is_err() && self.level() >= 1 && matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LOr | BinOp::LAnd, ..)) {
                    self.cond_row(cat, c.line);
                }
                self.lead_fail = None;
                if crate::opt::IFP_SPLIT.with(|m| m.borrow().contains(line)) {
                    self.new_label();
                }
                // (the dropped lead test's label still taken)
                if crate::opt::LEAD_DUP.with(|m| m.borrow().contains(line)) {
                    self.new_label();
                }
                if !keepj {
                    self.label(&lthen);
                }
                // optimized: a test reading a bit field: its branch over a
                // jump never inverted
                if self.level() >= 1 && (b.is_none() || std::env::var("NOBFNOINVE").is_err() && stmt_empty(a)) && std::env::var("NOBFNOINV").is_err() {
                    // (the last test of the condition: a bit field's truth
                    // or equality)
                    let mut last = strip_casts(c);
                    loop {
                        match &last.kind {
                            ExprKind::Bin(BinOp::LAnd | BinOp::LOr, _, r) => last = strip_casts(r),
                            ExprKind::Un(UnOp::Not, x) => last = strip_casts(x),
                            _ => break,
                        }
                    }
                    let rel = matches!(last.kind, ExprKind::Bin(BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge, ..));
                    let mut bfc = false;
                    crate::ast::walk_expr(last, &mut |x| bfc |= is_bitfield(x) && !(std::env::var("NOINVWIDE").is_err() && !matches!(last.kind, ExprKind::Bin(BinOp::Eq | BinOp::Ne, ..)) && matches!(x.kind, ExprKind::Member(_, _, _, Some((_, w))) if w > 16)));
                    if bfc && !rel {
                        self.out.push(Line::Dbg("\u{0}noinv".into()));
                    }
                }
                // (-INF: a block's `{` read after the label)
                if let Stmt::Block(_, _, st) = **a {
                    if st == crate::opt::KEEP_JUMP {
                        self.out.push(Line::Dbg("\u{0}noinv".into()));
                    } else if st == crate::opt::DUP_ARMS {
                    } else {
                        self.inf_sync(st);
                    }
                }
                if std::env::var("LELX").as_deref() == Ok("2") && self.in_late && matches!(b.as_deref(), Some(Stmt::Block(v, _, st)) if *st == crate::opt::LATE_ELSE && (std::env::var("LELX3").is_ok() || !matches!(v.first(), Some(Stmt::Expr(Expr { kind: ExprKind::Assign(None, _, r), .. })) if matches!(&strip_casts(r).kind, ExprKind::Var(t) if t.borrow().name.starts_with('.'))))) {
                    self.label_n += 1;
                }
                self.stmt_t(a, tail && matches!(**a, Stmt::Return(..)));
                if let Stmt::Block(_, e, _) = **a {
                    self.inf_sync(e);
                }
                if let Some(b) = b {
                    self.if_mid.insert(s as *const Stmt, self.label_n);
                    // (the arms of the same test moved in: its labels taken)
                    if matches!(**a, Stmt::Block(_, _, st) if st == crate::opt::DUP_ARMS) {
                        for _ in 0..3 {
                            self.new_label();
                        }
                    }
                    // (-O 3, numbered again late, past every loop: both arms
                    // leaving the function: their end the function's exit)
                    let ex_ph = format!("L_{}", EXIT_PH);
                    let as_exit = std::env::var("NOEXITLEND").is_err() && self.in_late && lend_pre.is_none() && !stmt_falls(a) && !stmt_falls(b)
                        && self.loops_left == 0 && self.f.as_ref().unwrap().conts.is_empty() && self.f.as_ref().unwrap().exit == ex_ph;
                    let lend = match lend_pre.clone() {
                        Some(l) => l,
                        None if as_exit => {
                            let n = self.new_label();
                            for x in self.out.iter_mut() {
                                match x {
                                    Line::Label(t) | Line::Br(_, _, t) if *t == ex_ph => *t = n.clone(),
                                    _ => {}
                                }
                            }
                            self.f.as_mut().unwrap().exit = n.clone();
                            n
                        }
                        // (-O 3, late: both arms leaving: no end of its own)
                        None if std::env::var("NONFLEND").is_err() && self.in_late && !stmt_falls(a) && !stmt_falls(b) && !lead && !(std::env::var("NONFLLOOP").is_err() && self.f.as_ref().unwrap().conts.is_empty() && !(std::env::var("NOLESW2").is_err() && !self.f.as_ref().unwrap().breaks.is_empty()))
                            => {
                            if std::env::var("NONFLCB").is_err() && stmt_has_cont(a) { "L_66997".to_string() } else { "L_66998".to_string() }
                        }
                        // (-O 3, late: an if ending an arm of one followed by a break: no end of its own)
                        None if std::env::var("NOBRKEND").is_err() && self.in_late && self.brk_next.get(&(s as *const Stmt)) == Some(&2) => {
                            self.brk_ph += 1;
                            format!("L_Q{}", self.brk_ph)
                        }
                        None => self.new_label(),
                    };
                    if lead {
                        for x in self.out.iter_mut() {
                            if let Line::Br(_, _, t) = x {
                                if t == "L_LEADPH" {
                                    *t = lend.clone();
                                }
                            }
                        }
                    }
                    // (the conditional's third label: after the others)
                    if keepj {
                        self.new_label();
                    }
                    // (-O 3, late: the else arm falling: a jump after the
                    // then arm's return not numbered)
                    self.bab_skip = std::env::var("NOBABX").is_err() && self.in_late && stmt_falls(b);
                    self.br("BRA", &lend);
                    self.bab_skip = false;
                    if let Some(i) = self.kf_tail.take() {
                        let n = self.out.len();
                        if i + 2 == n && matches!(self.out[i], Line::Dbg(_)) && matches!(self.out[n - 1], Line::Br(..)) {
                            self.out.swap(i, n - 1);
                        }
                    }
                    self.label(&lelse);
                    if let Stmt::Block(_, _, st) = **b {
                        if st != crate::opt::LATE_ELSE {
                            self.inf_sync(st);
                        }
                    }
                    self.else_if = if matches!(**b, Stmt::If(..)) { was_else + 1 } else { 0 };
                    // (an else-if whose test always passes: the else reached
                    // at its own first label)
                    let imp = |x: &Stmt| matches!(x, Stmt::If(c2, _, None, l2) if *l2 == crate::opt::NOLINE && matches!(c2.kind, ExprKind::Const(1)));
                    let implied = imp(b) || std::env::var("NOIMPLBLK").is_err() && matches!(&**b, Stmt::Block(v, ..) if { let w: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect(); w.len() == 1 && imp(w[0]) });
                    let n_in = self.label_n;
                    self.stmt_t(b, tail && matches!(**b, Stmt::Return(..)));
                    if implied && std::env::var("NOIMPLLAB").is_err() {
                        let to = format!("L_{}", n_in);
                        let has = self.out.iter().any(|l| matches!(l, Line::Label(n) if *n == to));
                        let mut out = std::mem::take(&mut self.out);
                        out.retain(|l| !(has && matches!(l, Line::Label(n) if *n == lelse)));
                        for l in out.iter_mut() {
                            match l {
                                Line::Label(n) if *n == lelse => *n = to.clone(),
                                Line::Br(_, _, t) if *t == lelse => *t = to.clone(),
                                _ => {}
                            }
                        }
                        self.out = out;
                    }
                    self.else_if = 0;
                    if let Stmt::Block(_, e, _) = **b {
                        self.inf_sync(e);
                    }
                    self.label(&lend);
                    // (the last of an else-if chain, with an else block: that
                    // block's closing line after its end)
                    if was_else == 0 {
                        if let Some(e) = self.elb_pend.take() {
                            self.line(e);
                        }
                    }
                    if let (Ok(m), true) = (std::env::var("ELB").or_else(|_| if std::env::var("NOELB").is_err() { Ok("1".to_string()) } else { Err(std::env::VarError::NotPresent) }), was_else >= 1 && self.level() >= 1) {
                        if let Stmt::Block(v, e, _) = &**b {
                            let last = v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_)));
                            let ok = match m.as_str() {
                                "1" => true,
                                "2" => matches!(last, Some(Stmt::If(..))),
                                "3" => !matches!(last, Some(Stmt::If(..))),
                                _ => false,
                            };
                            if ok {
                                if std::env::var("ELBFAR").is_err() {
                                    self.out.push(Line::Dbg(if was_else == 1 { "\u{0}elb".into() } else { "\u{0}elbn".into() }));
                                    self.line(*e);
                                } else {
                                    self.elb_pend = Some(*e);
                                }
                            }
                        }
                    }
                    // (an else-if whose arm ends in an if of its own: the
                    // chain's closing line after its end too)
                    // (or the first of the chain, its arm's last if over a bit field)
                    let a_bf = std::env::var("NOELIFBF").is_err() && was_else == 0 && matches!(**b, Stmt::If(..)) && matches!(&**a, Stmt::Block(v, ..) if matches!(v.last(), Some(Stmt::If(c2, _, None, _)) if matches!(c2.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && { let mut bf = false; crate::ast::walk_expr(c2, &mut |x| bf |= if std::env::var("NOABF1").is_err() { matches!(x.kind, ExprKind::Member(_, _, _, Some((_, 1)))) } else { is_bitfield(x) }); bf }));
                    if std::env::var("NOELIFEND").is_err() && (was_else >= 1 || a_bf) && self.level() >= 1 && matches!(&**a, Stmt::Block(v, ..) if matches!(v.last(), Some(Stmt::If(_, _, None, _)))) {
                        fn close(s: &Stmt) -> Option<(u32, bool)> {
                            match s {
                                Stmt::If(c, _, Some(b), _) => {
                                    let _ = c;
                                    close(b)
                                }
                                Stmt::If(c, a, None, _) => {
                                    let mut bf = false;
                                    crate::ast::walk_expr(c, &mut |x| bf |= is_bitfield(x));
                                    if let Stmt::Block(_, e, _) = **a { Some((e, bf)) } else { None }
                                }
                                _ => None,
                            }
                        }
                        // (not when the chain's last arm has just given it)
                        let b_ifelse = matches!(&**b, Stmt::If(_, a2, None, _) if matches!(&**a2, Stmt::Block(v, ..) if matches!(v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))), Some(Stmt::If(_, _, Some(_), _)))));
                        let given = |out: &[Line], e: u32| std::env::var("NOELIFDUP").is_err() && was_else == 0 && b_ifelse && matches!(out.iter().rev().find(|l| !matches!(l, Line::Label(_))), Some(Line::Dbg(d)) if d.contains('\u{7}') && d.ends_with(&format!(", {}", e)));
                        if let Some((e, true)) = close(b).map(|(e, bf)| (e, bf || a_bf)).filter(|(e, _)| !given(&self.out, *e)) {
                            let k = self.out.len();
                            self.line(e);
                            for l in self.out[k..].iter_mut() {
                                if let Line::Dbg(d) = l {
                                    if d.trim_start_matches('\u{0}').starts_with("._LINE") {
                                        let p = d.find('.').unwrap();
                                        d.insert(p, '\u{7}');
                                    }
                                }
                            }
                        }
                    }
                } else {
                    if !tailc {
                        self.label(&lelse);
                    }
                    if std::env::var("DBGCL").is_ok() {
                        if let Stmt::Block(_, e, _) = **a {
                            let k = match &strip_casts(c).kind {
                                ExprKind::Bin(BinOp::LAnd, ..) => "and".to_string(),
                                ExprKind::Bin(BinOp::LOr, ..) => "or".to_string(),
                                ExprKind::Bin(o, ..) => format!("{:?}", o),
                                ExprKind::Un(o, _) => format!("u{:?}", o),
                                _ => "x".to_string(),
                            };
                            let bit = is_bitfield(strip_casts(c)) || matches!(&strip_casts(c).kind, ExprKind::Un(_, x) if is_bitfield(strip_casts(x)));
                            let ops: Vec<String> = self.out.iter().filter_map(|l| if let Line::Br(o, _, t) = l { if *t == lelse { Some(o.clone()) } else { None } } else { None }).collect();
                            let last_stmt = match &**a { Stmt::Block(v, ..) => v.last().map(|x| format!("{:?}", std::mem::discriminant(x))).unwrap_or_default(), _ => String::new() };
                            let lastk = match &**a { Stmt::Block(v, ..) => match v.last() { Some(Stmt::If(_, _, None, _)) => "ifne", Some(Stmt::If(..)) => "ifel", Some(Stmt::Expr(_)) => "expr", Some(_) => "other", None => "empty" }, _ => "" };
                            let _ = last_stmt;
                            let mut bf = false;
                            crate::ast::walk_expr(c, &mut |x| bf |= is_bitfield(x));
                            let ex = self.f.as_ref().unwrap().exit.clone();
                            let rany = self.out.iter().any(|l| matches!(l, Line::Br(_, _, t) if *t == ex));
                            eprintln!("CL {} bf={} ops={} last={} depth={} tail={} cond={} bit={} rany={}", e, bf, ops.join("+"), lastk, was_else, tail, k, bit, rany);
                        }
                    }
                    // optimized: the last of an else-if chain: its block's
                    // closing line after its label
                    // (one whose test reads a bit field)
                    let mut bf = false;
                    crate::ast::walk_expr(c, &mut |x| bf |= is_bitfield(x));
                    // (or the function's last, after a return has jumped
                    // to its exit)
                    let rany = tail && was_else == 0 && std::env::var("NOCLRET").is_err() && {
                        let ex = self.f.as_ref().unwrap().exit.clone();
                        self.out.iter().any(|l| matches!(l, Line::Br(_, _, t) if *t == ex))
                            // (a bit test's branch reaching the label)
                            && (std::env::var("NOCLANYBR").is_err() || self.out.iter().any(|l| matches!(l, Line::Br(o, _, t) if *t == lelse && o.starts_with("BB"))))
                    };
                    let rbb = self.out.iter().any(|l| matches!(l, Line::Br(o, _, t) if *t == lelse && o.starts_with("BB")));
                    // (otherwise, the last of a chain: its closing line
                    // only between labels kept apart)
                    if was_else >= 1 && !bf && self.level() >= 1 && std::env::var("NORUNLINE").is_err() && !self.noelse_tail.contains(&(s as *const Stmt)) {
                        if let Stmt::Block(_, e, _) = **a {
                            let k = self.out.len();
                            self.line(e);
                            for l in self.out[k..].iter_mut() {
                                if let Line::Dbg(d) = l {
                                    if d.trim_start_matches('\u{0}').starts_with("._LINE") {
                                        let p = d.find('.').unwrap();
                                        d.insert(p, '\u{f}');
                                    }
                                }
                            }
                        }
                    }
                    if (was_else >= 1 || rany) && bf && self.level() >= 1 && std::env::var("NOELIF").is_err() {
                        if let Stmt::Block(_, e, _) = **a {
                            let k = self.out.len();
                            self.line(e);
                            // (marked: a jump to its label not passed on)
                            if std::env::var("NOCLMARK").is_err() {
                                for l in self.out[k..].iter_mut() {
                                    if let Line::Dbg(d) = l {
                                        if d.trim_start_matches('\u{0}').starts_with("._LINE") {
                                            let p = d.find('.').unwrap();
                                            // (the function's last: its own mark)
                                            d.insert(p, if rany && was_else == 0 && (rbb || std::env::var("NOCLNB7").is_ok()) { '\u{6}' } else { '\u{7}' });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Stmt::While(c, body, line, cline, bend) if self.level() >= 1 => {
                self.line(*line);
                self.loop_defs = block_defs.clone();
                self.init_at = prev_stmt.as_ref().map(|_| self.expr_at);
                self.this_loop = Some(s as *const Stmt);
                self.rotated_loop(prev_stmt.as_ref(), Some(c), None, body, *cline, *bend);
            }
            Stmt::For(init, c, step, body, line, cline, bend) if self.level() >= 1 => {
                let at0 = self.out.len();
                self.line(*line);
                self.init_at = Some(self.out.len());
                if let Some(i) = init {
                    self.effect(i);
                }
                self.loop_defs = block_defs.clone();
                self.this_loop = Some(s as *const Stmt);
                self.rotated_loop(init.as_ref(), c.as_ref(), step.as_ref(), body, *cline, *bend);
                // (-O 3, numbered again late: `for (;;)` with nothing to set:
                // no line of its own ahead of its top)
                if std::env::var("NOFORINFL").is_err() && self.in_late && init.is_none() && c.is_none() && matches!(self.out[..at0].iter().rev().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Label(_))) {
                    let mut i = at0;
                    while i < self.out.len() {
                        match &self.out[i] {
                            Line::Dbg(d) if d.trim_start_matches('\u{0}') == format!("._LINE\t0, {}", line) || d.trim_start_matches('\u{0}') == format!("._LINE\t0, {}", cline) => {
                                self.out.remove(i);
                            }
                            Line::Dbg(_) => i += 1,
                            _ => break,
                        }
                    }
                }
            }
            Stmt::While(c, body, line, cline, bend) => {
                self.line(*line);
                let ltrue = self.new_label();
                let lend = self.new_label();
                let ltop = self.new_label();
                self.label(&ltop);
                self.line(*cline);
                self.cond_with(c, false, &lend, &ltrue);
                self.label(&ltrue);
                self.push_loop(None);
                if let Stmt::Empty(l) = **body {
                    // an empty body: its line
                    self.line(l);
                }
                self.stmt(body);
                let (lcont, cont_used, lbrk, brk) = self.pop_loop();
                self.line(*bend);
                if cont_used {
                    self.line(*cline);
                    if let Some(l) = lcont {
                        self.label(&l);
                    }
                    self.line(*cline);
                }
                self.br("BRA", &ltop);
                self.label(&lend);
                if let Some(l) = lbrk {
                    self.label(&l);
                }
                if let Some(bl) = brk {
                    self.line(bl);
                }
            }
            Stmt::DoWhile(body, c, line, wline) => {
                self.line(*line);
                let ltop = self.new_label();
                let lend = self.new_label();
                self.label(&ltop);
                self.push_loop(None);
                if let Stmt::Empty(l) = **body {
                    self.line(l);
                }
                self.stmt(body);
                let (lcont, _, lbrk, brk) = self.pop_loop();
                if let Some(l) = lcont {
                    // continue lands between the while line and the
                    // condition, marked with the do line
                    self.line(*wline);
                    self.label(&l);
                    self.line(*line);
                } else {
                    self.line(*wline);
                }
                self.cond_with(c, true, &ltop, &lend);
                self.label(&lend);
                if let Some(l) = lbrk {
                    self.label(&l);
                }
                if let Some(bl) = brk {
                    self.line(bl);
                }
            }
            Stmt::For(init, c, step, body, line, cline, bend) => {
                self.line(*line);
                if let Some(i) = init {
                    self.effect(i);
                }
                let ltrue = self.new_label();
                let lend = self.new_label();
                let ltop = self.new_label();
                self.label(&ltop);
                self.line(*cline);
                if let Some(c) = c {
                    self.cond_with(c, false, &lend, &ltrue);
                }
                self.label(&ltrue);
                self.push_loop(None);
                if let Stmt::Empty(l) = **body {
                    self.line(l);
                }
                self.stmt(body);
                let (lcont, cont_used, lbrk, brk) = self.pop_loop();
                let lcont = match lcont {
                    Some(l) => l,
                    None if step.is_some() => self.new_label(),
                    None => String::new(),
                };
                self.line(*bend);
                if step.is_some() || cont_used {
                    self.line(*cline);
                    self.label(&lcont);
                }
                if let Some(st) = step {
                    self.line(if cont_used { *cline } else { *bend });
                    self.effect(st);
                } else if cont_used {
                    self.line(*cline);
                }
                self.br("BRA", &ltop);
                self.label(&lend);
                if let Some(l) = lbrk {
                    self.label(&l);
                }
                if let Some(bl) = brk {
                    self.line(bl);
                }
            }
            Stmt::Switch(e, body, line) => {
                // (a `++g` split off before it: marked there already)
                let split = self.level() >= 1 && matches!(std::mem::take(&mut self.pre_step), Some((v, l)) if l == *line && step_key(strip_casts(e)) == Some(v));
                if !split {
                    self.line(*line);
                }
                let sw_start = self.out.len();
                let mut lthr = false;
                let mut cs = vec![];
                switch_case_stmts(body, &mut cs);
                // (-O 3, late: a default that only breaks)
                if self.in_late && std::env::var("NODEFBRK").is_err() {
                    fn flat<'a>(s: &'a Stmt, out: &mut Vec<&'a Stmt>) {
                        match s {
                            Stmt::Block(v, ..) => v.iter().for_each(|x| flat(x, out)),
                            Stmt::Empty(_) => {}
                            _ => out.push(s),
                        }
                    }
                    let mut v = vec![];
                    flat(body, &mut v);
                    for (i, x) in v.iter().enumerate() {
                        if matches!(x, Stmt::Default(_)) && matches!(v.get(i + 1), Some(Stmt::Break(_))) {
                            self.def_brk.insert(*x as *const Stmt);
                        }
                    }
                }
                // optimized: a case next to the default (no code between)
                // not tested
                let with_def: std::collections::HashSet<*const Stmt> = if self.level() >= 1 { crate::opt::untested_cases(body) } else { Default::default() };
                let f = self.f.as_ref().unwrap();
                let labels: Vec<(i64, String)> = cs
                    .iter()
                    .filter_map(|(p, v)| v.map(|v| (v, f.case_labels.get(p).cloned().unwrap_or_default())))
                    .collect();
                let labels: Vec<(i64, String)> = labels.into_iter().filter(|(v, _)| !crate::opt::KC_DEADCASE.with(|m| m.borrow().contains(&(*line, *v)))).collect();
                let with_def_v: Vec<i64> = cs.iter().filter(|(p, _)| with_def.contains(p)).filter_map(|(_, v)| *v).collect();
                let ldef: Option<String> = cs.iter().find(|(_, v)| v.is_none()).and_then(|(p, _)| f.case_labels.get(p).cloned());
                let late_nd = self.in_late && std::env::var("NOLATECASE").is_err() && std::env::var("NOLATEND").is_err();
                let lnodef = if late_nd { "L_69999".to_string() } else { self.new_label() };
                if let Some(k) = const_of(e) {
                    // a constant switch: straight to its case
                    let t = labels.iter().find(|x| x.0 == k).map(|x| x.1.clone()).or(ldef.clone()).unwrap_or(lnodef.clone());
                    self.br("BRA", &t);
                } else if e.ty.size(&self.m) == 4 && labels.len() > 1 && self.level() >= 1 && std::env::var("NOSWLMEM").is_err() && matches!(strip_casts(e).kind, ExprKind::Var(_) | ExprKind::Deref(_)) && self.mem_operand(strip_casts(e)).is_some() {
                    // optimized: a long in memory compared there
                    let m = self.mem_operand(strip_casts(e)).unwrap();
                    for (v, l) in labels.iter() {
                        self.load_const(*v, 4, e.ty.is_signed());
                        self.emit("CMPL", &format!("A, {}", m.fmt()));
                        self.br("BEQ", l);
                    }
                    match &ldef {
                        Some(d) => self.br("BRA", d),
                        None => self.br("BRA", &lnodef),
                    }
                } else if e.ty.size(&self.m) == 4 {
                    // a long: the value in RL0, each case loaded and compared
                    self.ev(e);
                    if labels.len() == 1 {
                        // one case: compared straight from A
                        self.emit("CMPL", &format!("A, #{}", labels[0].0 as i32));
                        self.br("BEQ", &labels[0].1);
                    } else {
                        let held = matches!(self.out.last(), Some(Line::Ins(o, a)) if o == "MOVL" && a == "A, RL0");
                        if held {
                            // (the value is already in RL0)
                            self.out.pop();
                        } else {
                            self.use_reg(0);
                            self.use_reg(1);
                            self.emit("MOVL", "RL0, A");
                        }
                        for (v, l) in labels.iter() {
                            if *v == 0 {
                                self.emit("MOVL", "A, RL0");
                            } else {
                                self.load_const(*v, 4, e.ty.is_signed());
                                self.emit("CMPL", "A, RL0");
                            }
                            self.br("BEQ", l);
                        }
                    }
                    match &ldef {
                        Some(d) => self.br("BRA", d),
                        None => self.br("BRA", &lnodef),
                    }
                } else if self.level() >= 1 {
                    let mut vals = labels.clone();
                    vals.sort_by_key(|x| x.0);
                    let dt = ldef.clone().unwrap_or(lnodef.clone());
                    self.switch_line = Some(*line);
                    self.sw_brk = if std::env::var("NOSWTRIM").is_err() { crate::opt::break_cases(body) } else { Default::default() };
                    // (compared in turn: in the source's order)
                    let n = vals.len() as i64;
                    let table = n >= 6 && vals[vals.len() - 1].0 - vals[0].0 + 1 < 2 * n;
                    if n < 6 && !table && std::env::var("SWSORT").is_err() {
                        vals = labels.clone();
                    }
                    if !table {
                        vals.retain(|x| !with_def_v.contains(&x.0));
                    }
                    self.switch_opt(e, &vals, &dt);
                    self.switch_line = None;
                } else {
                    // value into RW0, then compare chain
                    self.ev(e);
                    // one case: compared straight from A
                    let single = labels.len() == 1;
                    if !single {
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                    }
                    let word = single || strip_casts(e).ty.size(&self.m) == 2 && self.mem_operand(strip_casts(e)).is_some();
                    for (i, (v, l)) in labels.iter().enumerate() {
                        // a word value is still in A for the first case
                        if !(word && i == 0) {
                            self.emit("MOVW", "A, RW0");
                        }
                        if *v == 0 {
                            self.br("BEQ", l);
                            continue;
                        }
                        let in_reg = std::env::var("NOSWRV").is_err() && matches!(strip_casts(e).kind, ExprKind::Var(_)) && matches!(self.mem_operand(strip_casts(e)), Some(Mem::Rv(_)));
                        if single && !in_reg && strip_casts(e).ty.size(&self.m) == 1 && !(0..=15).contains(v) && (-128..=255).contains(v) {
                            // a byte operand compared as a byte
                            self.emit("CMP", &format!("A, #{}", v));
                        } else {
                            self.cmp_const_eq(*v, &e.ty);
                        }
                        self.br("BEQ", l);
                    }
                    match &ldef {
                        Some(d) => self.br("BRA", d),
                        None => self.br("BRA", &lnodef),
                    }
                }
                // (a case not reached dropped late: the jumps around it kept)
                let any_dead = crate::opt::KC_DEADCASE.with(|m| m.borrow().iter().any(|x| x.0 == *line));
                if any_dead {
                    self.out.push(Line::Dbg("\u{0}dead".into()));
                }
                let saved_sw = std::mem::replace(&mut self.sw_cur, Some(*line));
                let f = self.f.as_mut().unwrap();
                let late_bk = late_nd && std::env::var("NOLATEBRK").is_err();
                f.breaks.push(if late_bk { Some("L_69998".to_string()) } else { None });
                f.break_lines.push(None);
                self.stmt(body);
                self.sw_cur = saved_sw;
                let f = self.f.as_mut().unwrap();
                let lbrk = f.breaks.pop().flatten();
                let brk = f.break_lines.pop().flatten();
                // (the no-default label numbered before the break's)
                let nd_first = late_nd && ldef.is_none() && std::env::var("NONDFIRST").is_err();
                // (-O 3, late: a switch followed by a break: no label of its own
                // for none of its cases, nor for a break with none inside)
                let nd_brk = std::env::var("NONDBRK").is_err() && self.brk_next.get(&(s as *const Stmt)) == Some(&1);
                let lnodef = if nd_first {
                    let n = if nd_brk { self.brk_ph += 1; format!("L_Q{}", self.brk_ph) } else { self.new_label() };
                    for x in self.out.iter_mut() {
                        match x {
                            Line::Label(t) | Line::Br(_, _, t) if *t == lnodef => *t = n.clone(),
                            Line::Ins(o, a) if o == ".DATA.H" && *a == lnodef => *a = n.clone(),
                            _ => {}
                        }
                    }
                    n
                } else {
                    lnodef
                };
                let lbrk = match lbrk {
                    Some(ph) if ph == "L_69998" => {
                        if self.out.iter().any(|x| matches!(x, Line::Br(_, _, t) if *t == ph)) {
                            let n = if nd_brk && !has_break(body) { self.brk_ph += 1; format!("L_Q{}", self.brk_ph) } else if let Some(x) = self.thread_ph(&ph.clone(), sw_start) { lthr = true; x } else { self.new_label() };
                            for x in self.out.iter_mut() {
                                match x {
                                    Line::Label(t) | Line::Br(_, _, t) if *t == ph => *t = n.clone(),
                                    Line::Ins(o, a) if o == ".DATA.H" && *a == ph => *a = n.clone(),
                                    _ => {}
                                }
                            }
                            Some(n)
                        } else {
                            None
                        }
                    }
                    l => l,
                };
                // (a default of its own, the label for none never jumped to:
                // not numbered, not placed)
                let nd_unused = late_nd && !nd_first && std::env::var("NOLATENDU").is_err() && ldef.is_some() && {
                    fn flat<'a>(s: &'a Stmt, out: &mut Vec<&'a Stmt>) {
                        match s {
                            Stmt::Block(v, ..) => v.iter().for_each(|x| flat(x, out)),
                            Stmt::Empty(_) => {}
                            _ => out.push(s),
                        }
                    }
                    let mut v = vec![];
                    flat(body, &mut v);
                    v.iter().enumerate().any(|(i, x)| matches!(x, Stmt::Default(_)) && matches!(v.get(i + 1), Some(Stmt::Break(_)) | None))
                } && !self.out.iter().any(|x| matches!(x, Line::Br(_, _, t) if *t == lnodef) || matches!(x, Line::Ins(o, a) if o == ".DATA.H" && *a == lnodef));
                let lnodef = if nd_unused || lthr && std::env::var("LTHR").as_deref() == Ok("2") && !self.out.iter().any(|x| matches!(x, Line::Br(_, _, t) if *t == lnodef)) {
                    String::new()
                } else if late_nd && !nd_first {
                    let n = self.new_label();
                    for x in self.out.iter_mut() {
                        match x {
                            Line::Label(t) | Line::Br(_, _, t) if *t == lnodef => *t = n.clone(),
                            Line::Ins(o, a) if o == ".DATA.H" && *a == lnodef => *a = n.clone(),
                            _ => {}
                        }
                    }
                    n
                } else {
                    lnodef
                };
                // (-O 3, late: the label for none unused, numbered after the
                // break's: the break's that number)
                let (lnodef, lbrk) = match lbrk {
                    Some(b) if std::env::var("LNDSWAP").is_ok() && self.in_late && late_nd && !lnodef.is_empty()
                        && b[2..].parse::<u32>().ok().zip(lnodef[2..].parse::<u32>().ok()).map_or(false, |(x, y)| x < y && y < 50000)
                        && !self.out.iter().any(|x| matches!(x, Line::Br(_, _, t) if *t == lnodef) || matches!(x, Line::Ins(o, a) if o == ".DATA.H" && *a == lnodef)) => {
                        for x in self.out.iter_mut() {
                            match x {
                                Line::Label(t) | Line::Br(_, _, t) if *t == b => *t = lnodef.clone(),
                                Line::Ins(o, a) if o == ".DATA.H" && *a == b => *a = lnodef.clone(),
                                _ => {}
                            }
                        }
                        (String::new(), Some(lnodef))
                    }
                    l => (lnodef, l),
                };
                if !lnodef.is_empty() {
                    self.label(&lnodef);
                }
                if let Some(l) = lbrk {
                    self.switch_ends.insert(l.clone());
                    self.label(&l);
                }
                if let Some(bl) = brk {
                    if std::env::var("DBGCL").is_ok() {
                        eprintln!("CL {} kind=brk tail={} last={}", bl, tail, is_last);
                    }
                    let k = self.out.len();
                    self.line(bl);
                    // (the last of a block, not the function's: dropped if its
                    // label is merged into the next)
                    if is_last && !tail && self.level() >= 1 && std::env::var("NOBRKM").is_err() {
                        for l in self.out[k..].iter_mut() {
                            if let Line::Dbg(d) = l {
                                if d.trim_start_matches('\u{0}').starts_with("._LINE") {
                                    let p = d.find('.').unwrap();
                                    d.insert(p, '\u{8}');
                                }
                            }
                        }
                    }
                }
            }
            Stmt::Case(..) | Stmt::Default(..) => {
                if let (Stmt::Case(v, _), Some(sl)) = (s, self.sw_cur) {
                    if crate::opt::KC_DEADCASE.with(|m| m.borrow().contains(&(sl, *v))) {
                        self.out.push(Line::Dbg("\u{0}dead".into()));
                    }
                }
                let line = match s {
                    Stmt::Case(_, l) | Stmt::Default(l) => *l,
                    _ => 0,
                };
                let l = self.f.as_ref().unwrap().case_labels.get(&(s as *const Stmt)).cloned();
                // (-O 3, late: a default that only breaks: the break's label)
                let dbrk = self.def_brk.remove(&(s as *const Stmt)) && !(std::env::var("LTHRD").is_ok() && matches!(self.out.iter().rev().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Label(x)) if self.f.as_ref().map_or(false, |f| f.case_labels.values().any(|v| v == x)))) && matches!(self.f.as_ref().unwrap().breaks.last(), Some(Some(b)) if b == "L_69998");
                let l = match l {
                    Some(ph) if dbrk && ph[2..].parse::<u32>().map_or(false, |k| k > CASE_BASE && k < GUARD_BASE) => {
                        for x in self.out.iter_mut() {
                            match x {
                                Line::Label(t) | Line::Br(_, _, t) if *t == ph => *t = "L_69998".into(),
                                Line::Ins(o, a) if o == ".DATA.H" && *a == ph => *a = "L_69998".into(),
                                _ => {}
                            }
                        }
                        self.f.as_mut().unwrap().case_labels.insert(s as *const Stmt, "L_69998".into());
                        self.line(line);
                        None
                    }
                    Some(ph) if ph[2..].parse::<u32>().map_or(false, |k| k > CASE_BASE && k < GUARD_BASE) => {
                        let n = self.new_label();
                        for x in self.out.iter_mut() {
                            match x {
                                Line::Label(t) | Line::Br(_, _, t) if *t == ph => *t = n.clone(),
                                Line::Ins(o, a) if o == ".DATA.H" && *a == ph => *a = n.clone(),
                                _ => {}
                            }
                        }
                        self.f.as_mut().unwrap().case_labels.insert(s as *const Stmt, n.clone());
                        Some(n)
                    }
                    l => l,
                };
                if let Some(l) = l {
                    // optimized: a case right after another: its line not
                    // marked (the labels made one)
                    let after_case = self.level() >= 1 && std::env::var("NOCASEM").is_err()
                        && matches!(self.out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Label(p)) if self.f.as_ref().unwrap().case_labels.values().any(|c| c == p));
                    // (after a jump and a line of its own already: not marked)
                    let n = self.out.len();
                    let after_jl = self.level() >= 1 && std::env::var("NOCASEDBL").is_err() && n >= 3
                        && matches!(&self.out[n - 1], Line::Br(o, ..) if o == "BRA")
                        && matches!(&self.out[n - 2], Line::Dbg(d) if d.trim_start_matches('\u{0}').starts_with("._LINE"))
                        && matches!(&self.out[n - 3], Line::Br(o, ..) if o == "BRA");
                    if !after_case && !after_jl {
                        self.line(line);
                    }
                    self.label(&l);
                    // (a case no compare reaches: its block gone, lines too)
                    if self.sw_dead.contains(&l) {
                        self.out.push(Line::Dbg("\u{0}dcase".into()));
                    }
                }
            }
            Stmt::Break(line) => {
                self.line(*line);
                if let Some(bl) = self.f.as_mut().unwrap().break_lines.last_mut() {
                    if bl.is_none() {
                        *bl = Some(*line);
                    }
                }
                if !self.f.as_ref().unwrap().breaks.is_empty() {
                    let l = match self.f.as_ref().unwrap().breaks.last().cloned().flatten() {
                        Some(l) => l,
                        None => {
                            let l = self.new_label();
                            *self.f.as_mut().unwrap().breaks.last_mut().unwrap() = Some(l.clone());
                            l
                        }
                    };
                    self.br("BRA", &l);
                }
            }
            Stmt::Continue(line) => {
                self.line(*line);
                if let Some(c) = self.f.as_mut().unwrap().cont_used.last_mut() {
                    *c = true;
                }
                if !self.f.as_ref().unwrap().conts.is_empty() {
                    let l = match self.f.as_ref().unwrap().conts.last().cloned().flatten() {
                        Some(l) => l,
                        None => {
                            let l = self.new_label();
                            *self.f.as_mut().unwrap().conts.last_mut().unwrap() = Some(l.clone());
                            l
                        }
                    };
                    // (a last continue's jump goes without -g)
                    self.switch_ends.insert(l.clone());
                    self.br("BRA", &l);
                }
            }
            Stmt::Return(e, line) if self.ret_same && e.is_some() => {
                // (its jump not inverted over)
                if std::env::var("NORSNOINV").is_err() {
                    self.out.push(Line::Dbg("\u{0}noinv".into()));
                }
                self.line(*line);
                let l = self.exit_label();
                self.br("BRA", &l);
            }
            Stmt::Return(e, line) => {
                self.line(*line);
                if let Some(e) = e {
                    // (a local still holding the constant it was set to
                    // first: that constant)
                    if let Some(k) = self.ret_known.get(&(s as *const Stmt)).copied() {
                        let c = Expr { kind: ExprKind::Const(k), ty: e.ty.clone(), line: e.line };
                        self.ret_value(&c);
                    } else {
                        self.ret_value(e);
                    }
                }
                let l = self.exit_label();
                self.br("BRA", &l);
            }
            Stmt::Goto(n, line) => {
                self.line(*line);
                let l = self.user_label(n);
                self.br("BRA", &l);
            }
            // (a dropped case's place: its number taken, nothing made)
            Stmt::Label(n, _) if &**n == "\u{0}take2" => {
                for _ in 0..2 {
                    self.new_label();
                }
            }
            Stmt::Label(n, _) if &**n == "\u{0}take1" => {
                if self.in_late || std::env::var("DCASEL").as_deref() == Ok("2") {
                    self.new_label();
                }
            }
            Stmt::Label(n, _) if n.starts_with("\u{0}case") && std::env::var("DCASEL").is_ok() && (self.in_late || std::env::var("DCASEL").as_deref() == Ok("2")) => {
                self.new_label();
            }
            Stmt::Label(n, _) if n.starts_with('\u{0}') => {}
            Stmt::Label(n, line) => {
                let l = self.user_label(n);
                self.line(*line);
                self.dbgl(format!("._SYMBOL\t\"{}\", L, 0, S, \"{}\"", n, l));
                self.label(&l);
            }
            Stmt::Asm(s, _) => {
                for l in s.lines() {
                    self.out.push(Line::Raw(l.to_string()));
                }
            }
        }
    }

    fn user_label(&mut self, n: &Rc<str>) -> String {
        if let Some(l) = self.f.as_ref().unwrap().labels.get(n) {
            return l.clone();
        }
        let l = self.new_label();
        self.f.as_mut().unwrap().labels.insert(n.clone(), l.clone());
        l
    }

    fn exit_label(&mut self) -> String {
        if self.f.as_ref().unwrap().exit.is_empty() {
            // (-O 3, the late pass: numbered at the function's end)
            let l = if self.in_late && std::env::var("NOLATEEXIT").is_err() { format!("L_{}", EXIT_PH) } else { self.new_label() };
            self.f.as_mut().unwrap().exit = l;
        }
        self.f.as_ref().unwrap().exit.clone()
    }

    /// A loop; `cont`: the continue target if fixed (else made on first use).
    /// Optimized: a loop with its test at the bottom (entered through a
    /// branch to the test unless the first test is known to pass).
    fn rotated_loop(&mut self, init: Option<&Expr>, c: Option<&Expr>, step: Option<&Expr>, body: &Stmt, cline: u32, bend: u32) {
        self.loops_left = self.loops_left.saturating_sub(1);
        // (a hoisted value's set joined to the init: the loop's own init
        // looked at for its first test)
        let ginit: Option<&Expr> = match init {
            Some(Expr { kind: ExprKind::Comma(a, b), .. }) if std::env::var("NOGINIT").is_err() && matches!(&b.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".lh")) => {
                let mut a: &Expr = a;
                while let ExprKind::Comma(x, y) = &a.kind {
                    if !matches!(&y.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(t) if &*t.borrow().name == ".lh")) { break; }
                    a = x;
                }
                Some(a)
            }
            _ => init,
        };
        let me_stmt = self.this_loop;
        let always = match c {
            None => true,
            Some(c) => const_of(strip_casts(c)).map_or(false, |k| k != 0),
        };
        // (-O 3, a loop entered past a test of its own: two labels first,
        // the others after its body's)
        let known_pass = self.loops_late() && std::env::var("NOO3LOOP").is_err() && std::env::var("NOKNLAB").is_err() && !always && ginit.map_or(false, |i| first_test_passes(i, c.unwrap()));
        // (an empty while: guarded too)
        let empty_w = std::env::var("NOEMPTYWG").is_err() && self.loops_late() && !always && step.is_none() && stmt_empty(body);
        // (a test stepping a variable: guarded too)
        let se_test = std::env::var("NOSEGUARD").is_err() && self.loops_late() && !always && step.is_none() && { let mut x = false; crate::ast::walk_expr(c.unwrap(), &mut |e| x |= matches!(e.kind, ExprKind::IncDec(_, false, _))); x };
        let guarded = known_pass || empty_w || se_test || self.loops_late() && std::env::var("NOO3LOOP").is_err() && std::env::var("NOO3GUARD").is_err() && std::env::var("NOGLAB").is_err() && !always
            && !ginit.map_or(false, |i| first_test_passes(i, c.unwrap()))
            && ginit.map_or(false, |i| matches!(&strip_casts(i).kind, ExprKind::Assign(None, l, _) if matches!(&strip_casts(l).kind, ExprKind::Var(v) if {
                let mut hit = false;
                crate::ast::walk_expr(c.unwrap(), &mut |x| hit |= matches!(&x.kind, ExprKind::Var(w) if Rc::ptr_eq(v, w)));
                hit
            })));
        let [_ltrue, lend, ltop, lbody] = match self.loop_pre.pop_front() {
            Some(l) => l,
            None if guarded => {
                self.guard_ph += 2;
                let a = self.new_label();
                let b = self.new_label();
                [a, format!("L_{}", GUARD_BASE + self.guard_ph - 1), format!("L_{}", GUARD_BASE + self.guard_ph), b]
            }
            // (-O 3, a loop without a test: its top the second label, the
            // others numbered after the body)
            None if always && self.loops_late() && std::env::var("NOAWLATE").is_err() => {
                let a = self.new_label();
                let t = self.new_label();
                [a, "L_AWPH1".to_string(), "L_AWPH2".to_string(), t]
            }
            None => [self.new_label(), self.new_label(), self.new_label(), self.new_label()],
        };
        let aw_late = lend == "L_AWPH1";
        let guard_names = if guarded { Some((ltop.clone(), lend.clone())) } else { None };
        // (not when another local set before the loop is read in or after it)
        let lv = init.and_then(|i| match &i.kind {
            ExprKind::Assign(None, l, _) => match &strip_casts(l).kind {
                ExprKind::Var(v) => Some(std::rc::Rc::as_ptr(v)),
                _ => None,
            },
            _ => None,
        });
        let mut defs = std::mem::take(&mut self.loop_defs);
        if let Some(d) = self.cond_defs.get(&(body as *const Stmt)) {
            defs.extend(d.iter().copied());
        }
        // (a register set to a constant just before: its value known too)
        let kset = |k: &*const std::cell::RefCell<crate::ast::Var>| std::env::var("NOOLK").is_err() && self.reg_vars.get(k).map_or(false, |r| {
            let lim = self.init_at.unwrap_or(self.out.len()).min(self.out.len());
            let d = format!("VW{}, ", r);
            self.out[..lim].iter().rev().take_while(|x| !matches!(x, Line::Label(_) | Line::Br(..))).find(|x| matches!(x, Line::Ins(_, a) if a.starts_with(&d))).map_or(false, |x| matches!(x, Line::Ins(o, a) if o == "MOVW" && a[d.len()..].starts_with('#')))
        });
        let other_live = std::env::var("OLOFF").is_err() && defs.iter().any(|k| Some(*k) != lv && !kset(k) && self.var_lines.get(k).map_or(false, |(_, u)| *u >= if std::env::var("OLEND").is_ok() { bend.max(cline) + 1 } else { cline }));
        // (the init's constant stored to memory before it in the block: the
        // variable taken as a copy of that, its value not known)
        let copied = init.and_then(|i| match &i.kind {
            ExprKind::Assign(None, _, r) => const_of(r),
            _ => None,
        }).map_or(false, |k| {
            if std::env::var("COPYK").is_err() {
                return false;
            }
            let mut stored = false;
            let mut i = self.out.len();
            while i > 0 {
                i -= 1;
                match &self.out[i] {
                    Line::Label(_) | Line::Br(..) => break,
                    Line::Ins(o, a) if (o == "MOV" || o == "MOVW") && a.ends_with(", A") && !a.starts_with("RW") && !a.starts_with("VW") && !a.starts_with("A") => {
                        let prev = self.out[..i].iter().rev().find(|x| !matches!(x, Line::Dbg(_)));
                        // (only the last value stored)
                        stored = matches!(prev, Some(Line::Ins(po, pa)) if matches!(po.as_str(), "MOVN" | "MOV" | "MOVW" | "MOVX") && *pa == format!("A, #{}", k));
                        break;
                    }
                    _ => {}
                }
            }
            stored
        });
        // (the variable's value known only when its setting begins a block:
        // nothing but a label, a jump or a call before it)
        let init_at = self.init_at.take();
        let blk_first = std::env::var("NOBLKF").is_ok() || init_at.map_or(false, |k| {
            // (not after a store to memory other than the frame in the
            // same block)
            let mut p = k.min(self.out.len());
            let first_line = self.out.iter().position(|x| matches!(x, Line::Dbg(d) if d.contains("._LINE"))).unwrap_or(usize::MAX);
            while p > 0 {
                p -= 1;
                if p < first_line {
                    return true;
                }
                match &self.out[p] {
                    Line::Label(_) if std::env::var("BLKNOLAB").is_err() => return true,
                    Line::Dbg(d) if d == "\u{0}blk" => return true,
                    Line::Br(o, ..) if std::env::var("BLKNOBR").is_err() && (o == "BRA" || std::env::var("BLKNOCBR").is_err()) => return true,
                    Line::Ins(o, _) if (o == "CALLP" || o == "CALL") && std::env::var("BLKCALL").is_ok() => return true,
                    Line::Ins(o, a) if !o.starts_with("CMP") && !o.starts_with("PUSH") && !o.starts_with("POP") && !(std::env::var("NOBLKINC").is_err() && (o == "INCW" || o == "DECW")) => {
                        let dest = a.split(", ").next().unwrap_or("");
                        let dest = if std::env::var("NOBLKDIR").is_err() { dest.strip_prefix("S:").unwrap_or(dest) } else { dest };
                        let gmem = |x: &str| {
                            let x = x.strip_prefix("S:").unwrap_or(x);
                            self.scalars.contains(x) || self.gscalar_regs.iter().any(|r| x == format!("@RW{}", r) || x == format!("@VW{}", r))
                        };
                        // (any read of a global, or a store but of a call's
                        // result; NOBLKRD: stores only)
                        let rd = if std::env::var("NOBLKRD").is_ok() { None } else { Some(std::env::var("BLKRD").unwrap_or_else(|_| "3".into())) };
                        if let Some(rd) = rd {
                            // (a global read in the same block)
                            let src = a.split(", ").nth(1).unwrap_or("");
                            // (a call's result stored as it is: not)
                            let after_call = matches!(self.out[..p].iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o2, _)) if o2 == "CALLP" || o2 == "CALL" || o2 == "ADDSP");
                            if gmem(src) || (rd == "2" || rd == "3" && !after_call) && gmem(dest) {
                                return false;
                            }
                        } else if (self.scalars.contains(dest) || self.gscalar_regs.iter().any(|r| dest == format!("@RW{}", r) || dest == format!("@VW{}", r))) && std::env::var("NOBLKMEM").is_err() {
                            return false;
                        }
                        if std::env::var("BLKANY").is_ok() && !a.starts_with("CCR") {
                            return false;
                        }
                    }
                    _ => {}
                }
            }
            true
        });
        // (-O 3: the first test known to pass is enough)
        let o3 = self.loops_late() && std::env::var("NOO3LOOP").is_err();
        let known = !always && ginit.map_or(false, |i| first_test_passes(i, c.unwrap()));
        if known || always && std::env::var("KNOWNALWAYS").is_ok() {
            self.known_loops += 1;
        }
        // (-O 3, the first test not known: tested with the starting value
        // substituted, the loop entered at its body)
        let guard: Option<Expr> = if o3 && !always && !known && std::env::var("NOO3GUARD").is_err() {
            ginit.and_then(|i| match &strip_casts(i).kind {
                ExprKind::Assign(None, l, r) => match &strip_casts(l).kind {
                    ExprKind::Var(v) => {
                        let mut g = c.unwrap().clone();
                        let mut hit = false;
                        crate::opt::walk_mut(&mut g, &mut |x| {
                            if matches!(&x.kind, ExprKind::Var(w) if Rc::ptr_eq(v, w)) {
                                let ty = x.ty.clone();
                                *x = (**r).clone();
                                if x.ty.size(&Model::default()) != ty.size(&Model::default()) || x.ty.is_signed() != ty.is_signed() {
                                    *x = Expr { kind: ExprKind::Cast(Box::new(x.clone()), true), ty, line: x.line };
                                }
                                hit = true;
                                return true;
                            }
                            false
                        });
                        // (a constant converted: the constant itself)
                        if std::env::var("NOGUCONST").is_err() {
                            crate::opt::walk_mut(&mut g, &mut |x| {
                                if let ExprKind::Cast(y, _) = &x.kind {
                                    if let ExprKind::Const(k) = y.kind {
                                        if x.ty.is_integer() {
                                            let (ty, line) = (y.ty.clone(), x.line);
                                            *x = Expr { kind: ExprKind::Const(k), ty, line };
                                            return true;
                                        }
                                    }
                                }
                                false
                            });
                        }
                        // (an unsigned byte against a constant: compared as bytes)
                        if std::env::var("NOGUCONST").is_err() {
                            let kb = matches!(&g.kind, ExprKind::Bin(_, l, r) if [l, r].iter().any(|x| matches!(x.kind, ExprKind::Const(_)) && matches!(x.ty.as_base(), Some(Base::UChar))));
                            if let (true, ExprKind::Bin(_, l, r)) = (kb, &mut g.kind) {
                                for p in [l, r] {
                                    if let ExprKind::Cast(y, _) = &p.kind {
                                        if matches!(y.ty.as_base(), Some(Base::UChar)) && matches!(y.kind, ExprKind::Var(_)) {
                                            **p = (**y).clone();
                                        }
                                    }
                                }
                            }
                        }
                        // (a constant put on the right)
                        if let ExprKind::Bin(op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne), a, b) = &g.kind {
                            if const_of(strip_casts(a)).is_some() && const_of(strip_casts(b)).is_none() && std::env::var("NOGSWAP").is_err() {
                                let f = match op {
                                    BinOp::Lt => BinOp::Gt,
                                    BinOp::Le => BinOp::Ge,
                                    BinOp::Gt => BinOp::Lt,
                                    BinOp::Ge => BinOp::Le,
                                    o => *o,
                                };
                                g = Expr { kind: ExprKind::Bin(f, b.clone(), a.clone()), ty: g.ty.clone(), line: g.line };
                            }
                        }
                        if hit { Some(g) } else { None }
                    }
                    _ => None,
                },
                _ => None,
            })
        } else {
            None
        };
        let guard = if guard.is_none() && (empty_w || se_test) && o3 { Some(c.unwrap().clone()) } else { guard };
        let o3_skip = o3 && (known || guard.is_some());
        let tail = self.tail_loops.contains(&(body as *const Stmt));
        // (a loop holding another directly: entered at its test)
        let nested = std::env::var("NONESTBRA").is_err() && (self.level() == 1 || std::env::var("NONESTKS").is_err() && self.level() >= 1 && !self.loops_late()) && match body {
            Stmt::Block(v, ..) => v.iter().any(|s| matches!(s, Stmt::For(..) | Stmt::While(..) | Stmt::DoWhile(..))) && {
                // (not one left by a break of its own)
                fn brk(s: &Stmt) -> bool {
                    match s {
                        Stmt::Break(_) => true,
                        Stmt::Block(v, ..) => v.iter().any(brk),
                        Stmt::If(_, a, b, _) => brk(a) || b.as_ref().map_or(false, |b| brk(b)),
                        _ => false,
                    }
                }
                !brk(body)
            },
            _ => false,
        };
        // (the first statement of another loop's body: entered at its test)
        let inner_first = std::env::var("NOINNERFIRST").is_err() && self.this_loop.is_some() && self.this_loop == self.loop_first;
        let skip_first = always || o3_skip || !other_live && blk_first && !tail && !nested && !inner_first && ginit.map_or(false, |i| first_test_passes(i, c.unwrap()));
        // (-O 3, entered at the body: its label the loop's first)
        let (lend, lbody) = if o3_skip && guard_names.is_none() && std::env::var("NOO3LB").is_err() { (lbody, lend) } else { (lend, lbody) };
        if std::env::var("DBGLOOP").is_ok() {
            let last = match body { Stmt::Block(v, ..) => match v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))) { Some(Stmt::If(_, _, None, _)) => "if", Some(Stmt::If(..)) => "ifelse", Some(Stmt::Expr(_)) => "expr", Some(Stmt::For(..)) => "for", Some(Stmt::Switch(..)) => "switch", Some(_) => "other", None => "empty" }, Stmt::If(..) => "if1", _ => "single" };
            let pass = init.map_or(false, |i| c.map_or(false, |c| first_test_passes(i, c)));
            let alive = self.var_lines.iter().filter(|(k, (a, u))| Some(**k) != lv && *a < cline && *u >= cline).count();
            let synth: Vec<String> = self.reg_vars.keys().map(|k| unsafe { (**k).borrow().name.to_string() }).filter(|n| n.starts_with('.')).collect();
            eprintln!("LOOPX {} alive={} synth={}", cline, alive, synth.join(","));
            eprintln!("LOOP {} pass={} other_live={} always={} last={} defs={} copied={} inner={} blk_first={} tail={} nested={} skip={}", cline, pass, other_live, always, last, defs.len(), copied, inner_first, blk_first, tail, nested, skip_first);
        }
        // (made as entered past the test, the jump to it put back)
        let copied = copied && skip_first && !always;
        if !skip_first && std::env::var("NOENTRYKEEP").is_err() {
            self.out.push(Line::Dbg("\u{0}entry".into()));
        }
        let at_bra = self.out.len();
        if !skip_first {
            self.br("BRA", &ltop);
        }
        if let Some(g) = &guard {
            self.cond_with(g, false, &lend, &lbody);
        }
        if o3_skip {
            self.line(cline);
        }
        let at_body = self.out.len();
        // (-O 3, late: the body's last if, else-less and falling, joined to
        // the step: a two-test and of its own takes no label more)
        if std::env::var("ANDXL").is_ok() && self.in_late && step.is_some() {
            if let Stmt::Block(v, ..) = body {
                if let Some(Stmt::If(c, a, None, _)) = v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))) {
                    if stmt_falls(a) {
                        self.sj_and.insert(strip_casts(c) as *const Expr as usize);
                    }
                }
            }
        }
        self.label(&lbody);
        // (a step: its label taken before the body's)
        let o3_few = o3_skip && std::env::var("NOO3FEW").is_err();
        // (a body that is one if, its arm ending in a return: no step label)
        let ret_if = std::env::var("NORETIFPRE").is_err() && {
            let one = match body { Stmt::Block(v, ..) => { let w: Vec<&Stmt> = v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).collect(); if w.len() == 1 || std::env::var("NORETIFLAST").is_err() && !w.is_empty() { Some(w[w.len() - 1]) } else { None } } s => Some(s) };
            matches!(one, Some(Stmt::If(_, a, None, _)) if matches!(&**a, Stmt::Block(v, ..) if matches!(v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))), Some(Stmt::Return(..))) || std::env::var("NORETIFBRK").is_err() && matches!(v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))), Some(Stmt::Break(..))) && !v.iter().any(|x| matches!(x, Stmt::If(_, a2, b2, _) if {
                fn brk(s: &Stmt) -> bool {
                    match s {
                        Stmt::Break(_) => true,
                        Stmt::Block(v, ..) => v.iter().any(brk),
                        Stmt::If(_, a, b, _) => brk(a) || b.as_ref().map_or(false, |b| brk(b)),
                        _ => false,
                    }
                }
                brk(a2) || b2.as_ref().map_or(false, |b| brk(b))
            }))))
        };
        let pre = if step.is_some() && !o3_few && !ret_if && !(std::env::var("NOPREIF").is_err() && (self.level() == 1 || crate::opt::ks("preif") || std::env::var("NOPREIFALL").is_err() && !o3_skip) && !matches!(match body { Stmt::Block(v, ..) => v.iter().find(|x| !matches!(x, Stmt::Empty(_))), s => Some(s) }, Some(Stmt::If(_, a0, b0, _)) if (b0.is_none() || std::env::var("NOPREIFELSE").is_ok()) && !(std::env::var("NOCONTLAZY").is_err() && matches!(&**a0, Stmt::Block(w, ..) if w.iter().filter(|y| !matches!(y, Stmt::Empty(_))).count() == 1 && matches!(w.iter().rev().find(|y| !matches!(y, Stmt::Empty(_))), Some(Stmt::Continue(..))))) && !(std::env::var("NOPREIFX").is_err() && stmt_exits(a0) && !matches!(&**a0, Stmt::Break(..) | Stmt::Return(..)) && !matches!(&**a0, Stmt::Block(w, ..) if matches!(w.iter().rev().find(|y| !matches!(y, Stmt::Empty(_))), Some(Stmt::Break(..) | Stmt::Return(..))))) && !(std::env::var("NOPREBRK").is_err() && matches!(&**a0, Stmt::Block(w, ..) if w.len() >= 2 && matches!(w.iter().rev().find(|y| !matches!(y, Stmt::Empty(_))), Some(Stmt::Break(..))))))) { Some(self.new_label()) } else { None };
        // (otherwise taken just before the body's first if without an
        // else)
        let lazy_at: Option<*const Stmt> = if std::env::var("NOLAZYPRE").is_err() && pre.is_none() && step.is_some() && !o3_few && !ret_if && (self.level() == 1 || std::env::var("NOLAZYKS").is_err() && self.cfg.kopts.iter().any(|k| k == "SIZE")) {
            match body {
                Stmt::Block(v, ..) => {
                    fn exits(s: &Stmt) -> bool {
                        match s {
                            Stmt::Break(_) | Stmt::Return(..) => true,
                            Stmt::Block(v, ..) => v.iter().any(exits),
                            Stmt::If(_, a, b, _) => exits(a) || b.as_ref().map_or(false, |b| exits(b)),
                            _ => false,
                        }
                    }
                    if std::env::var("NOLAZYLAST").is_err() {
                        v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).filter(|x| matches!(x, Stmt::If(_, a, None, _) if !exits(a))).map(|x| x as *const Stmt)
                    } else {
                        v.iter().find(|x| matches!(x, Stmt::If(_, a, None, _) if !exits(a))).map(|x| x as *const Stmt)
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        let aw_cont = aw_late && step.is_none() && std::env::var("NOAWCONT").is_err();
        let pre = if aw_cont { Some(lbody.clone()) } else { pre };
        self.push_loop(pre);
        // (-O 3, numbered again late: a loop without a test whose body never
        // falls through: no labels of its own after the body; its end the
        // label placed next)
        let aw_nf = aw_late && std::env::var("NOAWNF").is_err() && !stmt_falls(body);
        let aw_ph = format!("L_{}", 68000 + self.aw_pend.len());
        if aw_nf {
            self.aw_pend.push(aw_ph.clone());
            *self.f.as_mut().unwrap().breaks.last_mut().unwrap() = Some(aw_ph.clone());
        }
        // (a body led by `if (c) break;`: the break's label numbered
        // between that if's own two)
        let brk_first = std::env::var("NOBRKFIRST").is_err() && self.level() >= 1 && {
            let first = match body { Stmt::Block(v, ..) => v.iter().find(|x| !matches!(x, Stmt::Empty(_))), s => Some(s) };
            let more = match body { Stmt::Block(v, ..) => v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).count() > 1, _ => false };
            (more || std::env::var("NOBRKALONE").is_ok()) && matches!(first, Some(Stmt::If(_, a, None, _)) if matches!(&**a, Stmt::Break(..)) || matches!(&**a, Stmt::Block(v, ..) if v.len() == 1 && matches!(v[0], Stmt::Break(..))))
        };
        // (-O 3, late, a break leaving for the loop's own end: none named mid-if)
        let brk_first = brk_first && !(std::env::var("NOLBRKMID").is_err() && self.in_late && guard_names.is_some());
        self.brk_mid = brk_first;
        // (the next if left by a break too: the label after that if's two)
        self.brk_aft = brk_first && std::env::var("NOBRKAFT").is_err() && match body {
            Stmt::Block(v, ..) => matches!(v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).nth(1), Some(Stmt::If(_, a, None, _)) if matches!(&**a, Stmt::Break(..)) || matches!(&**a, Stmt::Block(w, ..) if matches!(w.iter().rev().find(|y| !matches!(y, Stmt::Empty(_))), Some(Stmt::Break(..))))),
            _ => false,
        };
        // (-O 3: a break leaves for the loop's own end)
        if let Some((_, pe)) = &guard_names {
            if std::env::var("NOO3BRK").is_err() {
                *self.f.as_mut().unwrap().breaks.last_mut().unwrap() = Some(pe.clone());
            }
        }
        if let Stmt::Empty(l) = *body {
            self.line(l);
        }
        let ct = if std::env::var("NOCONTTAIL").is_err() && self.level() >= 1 && !self.loops_late() && step.is_some() && lazy_at.is_none() {
            fn exits(s: &Stmt) -> bool {
                match s {
                    Stmt::Break(_) => true,
                    Stmt::Block(v, ..) => v.iter().any(exits),
                    Stmt::If(_, a, b, _) => exits(a) || b.as_ref().map_or(false, |b| exits(b)),
                    _ => false,
                }
            }
            // (an arm never falling through: its last an if whose arms both jump)
            fn nofall(s: &Stmt) -> bool {
                match s {
                    Stmt::Break(_) | Stmt::Return(..) | Stmt::Continue(..) | Stmt::Goto(..) => true,
                    Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, nofall),
                    Stmt::If(_, a, Some(b), _) => nofall(a) && nofall(b),
                    _ => false,
                }
            }
            let tnf = std::env::var("NOTAILNF").is_err();
            match body {
                Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).filter(|x| matches!(x, Stmt::If(_, a, None, _) if exits(a) && !(tnf && nofall(a)) && !matches!(&**a, Stmt::Block(w, ..) if matches!(w.iter().rev().find(|y| !matches!(y, Stmt::Empty(_))), Some(Stmt::Break(..) | Stmt::Return(..) | Stmt::Continue(..) | Stmt::Goto(..)))))).map(|x| x as *const Stmt),
                _ => None,
            }
        } else {
            None
        };
        let saved_ct = std::mem::replace(&mut self.cont_tail, ct);
        let saved_pre = std::mem::replace(&mut self.pre_at, lazy_at);
        let saved_first = self.loop_first;
        self.loop_first = if step.is_some() && std::env::var("INNERANY").is_err() { None } else { match body { Stmt::Block(v, ..) => v.iter().find(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..))).map(|x| x as *const Stmt), s => Some(s as *const Stmt) } };
        let nb0 = self.label_n;
        self.stmt(body);
        // (-O 3, numbered again late: a counted loop the original unrolls:
        // the labels of its other copies)
        if std::env::var("NOUNRF").is_err() && self.in_late {
            if let Some(f) = unroll_factor(init, c, step).filter(|_| count_loops(body) == 0) {
                self.label_n += (f - 1) * (self.label_n - nb0 + if std::env::var("NOUNRP1").is_err() { 1 } else { 0 } + if std::env::var("UNRNC").is_ok() && self.label_n > nb0 && !stmt_has_cont(body) { 1 } else { 0 });
            }
        }
        self.cont_tail = saved_ct;
        let (lend, ltop) = if aw_nf {
            let used2 = self.out.iter().any(|x| matches!(x, Line::Br(_, _, t) if t == "L_AWPH2"));
            let n2 = if used2 {
                self.new_label()
            } else {
                let t = format!("L_{}", 67000 + self.aw_pend.len());
                self.aw_pend.push(t.clone());
                t
            };
            for x in self.out.iter_mut() {
                match x {
                    Line::Label(t) | Line::Br(_, _, t) if t == "L_AWPH1" => *t = aw_ph.clone(),
                    Line::Label(t) | Line::Br(_, _, t) if t == "L_AWPH2" => *t = n2.clone(),
                    _ => {}
                }
            }
            (aw_ph.clone(), n2)
        } else if aw_late {
            let n1 = self.new_label();
            let n2 = self.new_label();
            for x in self.out.iter_mut() {
                match x {
                    Line::Label(t) | Line::Br(_, _, t) if t == "L_AWPH1" => *t = n1.clone(),
                    Line::Label(t) | Line::Br(_, _, t) if t == "L_AWPH2" => *t = n2.clone(),
                    _ => {}
                }
            }
            (n1, n2)
        } else {
            (lend, ltop)
        };
        self.brk_aft = false;
        self.loop_first = saved_first;
        self.pre_at = saved_pre;
        let (lcont, cont_used, lbrk, brk) = self.pop_loop();
        let lcont = match lcont {
            Some(l) if l == "L_CONTPH" => {
                let n = self.new_label();
                for x in self.out.iter_mut() {
                    match x {
                        Line::Label(t) | Line::Br(_, _, t) if t == "L_CONTPH" => *t = n.clone(),
                        _ => {}
                    }
                }
                n
            }
            Some(l) => l,
            None if step.is_some() => {
                let n = self.new_label();
                // (the body ending in a loop whose break label is the last
                // line: that label named as this step's)
                if std::env::var("NOOUTSTEP").is_err() && !cont_used {
                    if let (Some((p, bl)), Stmt::Block(v, ..)) = (self.end_brk.take(), body) {
                        if v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, |x| std::ptr::eq(x, p)) && matches!(self.out.iter().rev().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Label(t)) if *t == bl) {
                            for x in self.out.iter_mut() {
                                match x {
                                    Line::Label(t) | Line::Br(_, _, t) if *t == bl => *t = n.clone(),
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                n
            }
            None => String::new(),
        };
        // (the body's last if joined right before the step: that label
        // named as the step's)
        let step_join = std::env::var("NOSTEPJOIN").is_err() && !cont_used && step.is_some() && matches!(body, Stmt::Block(v, ..) if matches!(v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))), Some(Stmt::If(_, a, e, _)) if e.is_some() || std::env::var("NOSJNE").is_err() && self.in_late && stmt_falls(a)));
        if step_join {
            if let Some(Line::Label(x)) = self.out.iter().rev().find(|l| !matches!(l, Line::Dbg(_))).cloned() {
                for l in self.out[at_body..].iter_mut() {
                    match l {
                        Line::Label(y) if *y == x => *y = lcont.clone(),
                        Line::Br(_, _, t) if *t == x => *t = lcont.clone(),
                        _ => {}
                    }
                }
            }
        }
        // (the body's last if's false branch led here)
        if !cont_used && !lcont.is_empty() && ct.is_some() && self.out[at_body..].iter().any(|l| matches!(l, Line::Br(_, _, t) if *t == lcont)) {
            // (not merged with a label just before it)
            if std::env::var("NOCTKEEP").is_err() {
                self.out.push(Line::Dbg("\u{0}keep".into()));
            }
            self.label(&lcont);
        }
        if aw_cont && cont_used {
            // (its continue's target the top: the test's line there too)
            if let Some(i) = self.out[at_body.saturating_sub(4)..].iter().position(|l| matches!(l, Line::Label(t) if *t == lbody)) {
                let i = i + at_body.saturating_sub(4);
                self.out.insert(i, Line::Dbg(format!("._LINE\t0, {}", cline)));
            }
        } else {
            self.line(bend);
        }
        let x = if cont_used {
            if !aw_cont {
                self.line(cline);
                self.label(&lcont);
            }
            if let Some(st) = step {
                self.line(cline);
                self.effect(st);
            }
            cline
        } else {
            if let Some(st) = step {
                if !self.step_plus1(st) {
                    self.effect(st);
                }
                // (entered at the test: no markers between, unless the
                // loop is left by a break)
                if !o3_skip && !(step_join && std::env::var("NOSTEPNOM").is_err()) && !(brk_first && std::env::var("NOBFM").is_err() && ends_open_if(body) && matches!(body, Stmt::Block(v, ..) if v.iter().filter(|x| !matches!(x, Stmt::Empty(_))).count() >= 2)) && (skip_first || std::env::var("NOENTM").is_err() && (std::env::var("NOENTMB").is_ok() || !ends_open_if(body))) {
                    self.line(bend);
                    self.line(cline);
                }
            }
            bend
        };
        // (a guarded loop's last labels numbered now)
        let (ltop, lend) = match &guard_names {
            Some((pt, pe)) => {
                let n = if known_pass {
                    std::env::var("KNOWNN").ok().and_then(|x| x.parse::<u32>().ok()).unwrap_or(2) + (brk.is_some() && std::env::var("NOKNBRK").is_err()) as u32
                } else {
                    std::env::var("GUARDN").ok().and_then(|x| x.parse::<u32>().ok()).unwrap_or(2)
                };
                let mut names = vec![];
                for _ in 0..n {
                    names.push(self.new_label());
                }
                let (nt, ne) = (names[0].clone(), names[names.len() - 1].clone());
                for l in self.out.iter_mut() {
                    match l {
                        Line::Label(x) | Line::Br(_, _, x) => {
                            if x == pt {
                                *x = nt.clone();
                            } else if x == pe {
                                *x = ne.clone();
                            }
                        }
                        _ => {}
                    }
                }
                (nt, ne)
            }
            None => (ltop, lend),
        };
        self.label(&ltop);
        if !o3_skip {
            self.line(x);
        }
        match c {
            Some(c) if !always => {
                self.pd_loop = std::env::var("NOPDLOOP").is_err();
                self.cond_with(c, true, &lbody, &lend);
                self.pd_loop = false;
            }
            _ => self.br("BRA", &lbody),
        }
        if o3_skip && step.is_some() && !cont_used {
            self.line(bend);
            self.line(cline);
        }
        // (no test at all: nothing after the jump back)
        if !(c.is_none() && std::env::var("NOFORNOLN").is_err()) {
            self.line(x);
        }
        // (an empty body's closing line once more)
        if std::env::var("NOEMPTYB").is_err() && self.level() >= 1 && !(empty_w && o3_skip) && matches!(body, Stmt::Block(v, ..) if v.iter().all(|x| matches!(x, Stmt::Empty(_)))) {
            self.line(x);
        }
        // the value the test loaded still in A for the body's first use
        // (the test entered first for it)
        if !always {
            let first_ins = |out: &[Line], from: usize| out[from..].iter().position(|l| matches!(l, Line::Ins(..) | Line::Br(..) | Line::Label(_)) && !matches!(l, Line::Label(_))).map(|k| k + from);
            let top = self.out.iter().rposition(|l| matches!(l, Line::Label(n) if *n == ltop));
            if let (Some(top), Some(b)) = (top, first_ins(&self.out, at_body + 1)) {
                let body_first = self.out[at_body + 1..b].iter().all(|l| matches!(l, Line::Dbg(_)));
                if let Some(t) = first_ins(&self.out, top + 1) {
                    let keeps_a = matches!(self.out.get(t + 1), Some(Line::Ins(o, a)) if (o == "CMPW" || o == "CMP") && (a.starts_with("A, #") || std::env::var("NOKEEPAVW").is_err() && self.level() >= 1 && (a.starts_with("A, VW") || a.starts_with("A, RW"))));
                    let load = matches!(&self.out[t], Line::Ins(o, a) if o.starts_with("MOV") && a.starts_with("A, ") && !a.starts_with("A, #") && !(std::env::var("NOKEEPAG").is_err() && (a.starts_with("A, @RW") || a.starts_with("A, @VW"))));
                    if body_first && load && keeps_a && self.out[b] == self.out[t] && b < top && !(o3_skip && std::env::var("O3RELOAD").is_err()) {
                        // (-O 3: A holding the variable from its setting)
                        let set_from_a = o3_skip && {
                            let src = match &self.out[t] {
                                Line::Ins(_, a) => a.trim_start_matches("A, ").to_string(),
                                _ => String::new(),
                            };
                            let prev = self.out[..at_bra].iter().rev().find(|l| matches!(l, Line::Ins(..) | Line::Br(..) | Line::Label(_)));
                            if std::env::var("DBGSFA").is_ok() {
                                eprintln!("sfa src={:?} prev={:?}", src, prev);
                            }
                            matches!(prev, Some(Line::Ins(o, a)) if o == "MOVW" && *a == format!("{}, A", src))
                        };
                        self.out.remove(b);
                        if skip_first && !set_from_a {
                            let p = at_bra;
                            self.out.insert(p, Line::Br("BRA".into(), String::new(), ltop.clone()));
                        }
                    }
                }
            }
        }
        if copied && !matches!(self.out.get(at_bra), Some(Line::Br(o, _, t)) if o == "BRA" && *t == ltop) {
            self.out.insert(at_bra, Line::Br("BRA".into(), String::new(), ltop.clone()));
        }
        if !o3_few && !aw_nf {
            let _ = self.new_label();
        }
        self.label(&lend);
        self.end_brk = None;
        if let Some(l) = lbrk {
            if !matches!(&guard_names, Some((_, pe)) if *pe == l) && l != lend {
                self.label(&l);
                if let Some(p) = me_stmt {
                    self.end_brk = Some((p, l.clone()));
                }
            }
        }
        if let Some(bl) = brk {
            let k = self.out.len();
            self.line(bl);
            // (marked: a jump to the loop's end not passed on)
            if std::env::var("BRKMARK").is_ok() {
                for l in self.out[k..].iter_mut() {
                    if let Line::Dbg(d) = l {
                        if d.trim_start_matches('\u{0}').starts_with("._LINE") {
                            let p = d.find('.').unwrap();
                            d.insert(p, '\u{7}');
                        }
                    }
                }
            }
        }
    }

    fn push_loop(&mut self, cont: Option<String>) {
        let f = self.f.as_mut().unwrap();
        f.breaks.push(None);
        f.break_lines.push(None);
        f.conts.push(cont);
        f.cont_used.push(false);
    }
    /// Returns (continue label, continue used, break label, line of the first break).
    fn pop_loop(&mut self) -> (Option<String>, bool, Option<String>, Option<u32>) {
        let f = self.f.as_mut().unwrap();
        let b = f.breaks.pop().flatten();
        let c = f.conts.pop().flatten();
        (c, f.cont_used.pop().unwrap_or(false), b, f.break_lines.pop().flatten())
    }

    /// Optimized switch dispatch: a table of addresses for a dense set of
    /// six cases or more, else a tree of compares split at the middle case
    /// (sets under six compared in turn).
    fn switch_opt(&mut self, e: &Expr, vals: &[(i64, String)], dt: &str) {
        let n = vals.len() as i64;
        let (lo, hi) = (vals[0].0, vals[vals.len() - 1].0);
        let se = strip_casts(e);
        let byte = se.ty.size(&self.m) == 1 && !matches!(se.kind, ExprKind::Member(_, _, _, Some(_)));
        let signed = e.ty.is_signed();
        // (a variable read again for each compare)
        let gref = std::env::var("NOSWG").is_err() && matches!(&se.kind, ExprKind::Deref(x) if matches!(&x.kind, ExprKind::Var(t) if &*t.borrow().name == ".g"));
        let simple = (matches!(se.kind, ExprKind::Var(_)) && self.mem_operand(se).is_some() || gref) && se.ty.q & Q_VOLATILE == 0;
        if n >= 6 && hi - lo + 1 < 2 * n {
            self.ev(e);
            let range = hi - lo + 1;
            if lo != 0 {
                if (1..=15).contains(&lo) {
                    self.emit("MOVN", &format!("A, #{}", lo));
                    self.emit("SUBW", "A");
                } else {
                    self.emit("SUBW", &format!("A, #{}", lo));
                }
                self.emit("CMPW", &format!("A, #{}", range));
            } else if byte && range <= 255 && !(std::env::var("NOSWFWDW").is_err() && self.level() >= 1 && matches!(&se.kind, ExprKind::Deref(x) if !matches!(strip_casts(x).kind, ExprKind::Var(_)))) && !(std::env::var("NOSWRVW").is_err() && matches!(&se.kind, ExprKind::Var(v) if self.reg_vars.contains_key(&std::rc::Rc::as_ptr(v)))) {
                // (a byte local in a register: held as a word)
                self.emit("CMP", &format!("A, #{}", range));
            } else {
                self.emit("CMPW", &format!("A, #{}", range));
            }
            self.br("BNC", dt);
            let t = self.new_local_label();
            self.emit("LSLW", "A");
            self.emit("ADDW", &format!("A, #{}", t));
            self.emit("MOVW", "A, PCB:@A");
            self.emit("JMP", "@A");
            self.label(&t);
            for v in lo..=hi {
                let l = vals.iter().find(|x| x.0 == v).map(|x| x.1.clone()).unwrap_or(dt.to_string());
                self.emit(".DATA.H", &l);
            }
            return;
        }
        // the value kept in RW0 when a tree reaches a label (a word
        // variable read itself)
        let word_var = simple && !byte;
        let tree = n >= 6;
        // (one value tested: compared straight from A)
        if n == 1 && !simple && std::env::var("NOSWT1").is_err() && se.ty.q & Q_VOLATILE == 0 {
            self.switch_tree(e, vals, dt, true, true, byte, signed, true);
            return;
        }
        if tree && !word_var || !simple {
            // (optimized: the value is a temporary variable, which takes
            // a number of the LS_ count)
            if self.level() >= 1 && std::env::var("NOSWLS").is_err() {
                self.alloc_ls();
            }
            self.ev(e);
            // (a variable's register: named as one)
            let r = self.sw_regs.get(&(e as *const Expr)).copied();
            let bf4 = r.is_none() && self.sw_bf4 && !tree && is_bitfield(se);
            self.sw_reg = if bf4 { "RW4".to_string() } else { r.map_or("RW0".to_string(), |r| format!("VW{}", r)) };
            if !bf4 { self.use_reg(r.unwrap_or(0) as usize); }
            self.swv_reg = None;
            if let (Some(v), true) = (self.swv_regs.get(&(e as *const Expr)).copied(), r.is_some()) {
                let vr = format!("VW{}", v);
                self.use_reg(v as usize);
                self.emit("MOVW", &format!("{}, A", vr));
                self.emit("MOVW", &format!("{}, {}", self.sw_reg, vr));
                self.swv_reg = Some(vr);
            } else {
                self.emit("MOVW", &format!("{}, A", self.sw_reg));
            }
        }
        self.switch_tree(e, vals, dt, simple, true, byte, signed, true);
    }

    fn switch_tree(&mut self, e: &Expr, vals: &[(i64, String)], dt: &str, simple: bool, first: bool, byte: bool, signed: bool, root: bool) {
        // the value: the variable itself on the first path, else RW0
        let load = |g: &mut Self, first: bool| {
            // (a switch's reload: kept)
            if g.cfg.level() >= 1 {
                g.out.push(Line::Dbg("\u{0}swld".into()));
            }
            if simple && (first || !byte) {
                if first && g.cfg.level() >= 1 {
                    g.out.push(Line::Dbg("\u{0}keep".into()));
                }
                g.ev(e);
            } else if let (true, Some(v)) = (first, g.swv_reg.clone()) {
                g.emit("MOVW", &format!("A, {}", v));
            } else {
                g.emit("MOVW", &format!("A, {}", g.sw_reg));
            }
        };
        let cmp = |g: &mut Self, v: i64, asbyte: bool| {
            if (1..=15).contains(&v) {
                g.emit("MOVN", &format!("A, #{}", v));
                g.emit("CMPW", "A");
            } else if asbyte {
                g.emit("CMP", &format!("A, #{}", v));
            } else {
                g.emit("CMPW", &format!("A, #{}", v));
            }
        };
        // (a local in a register: compared as the word it is kept as)
        let in_reg = std::env::var("NOSWRV").is_err() && matches!(strip_casts(e).kind, ExprKind::Var(_)) && matches!(self.mem_operand(strip_casts(e)), Some(Mem::Rv(_)));
        let asbyte = simple && byte && first && !in_reg;
        let lin = std::env::var("SWLIN").ok().and_then(|x| x.parse::<usize>().ok()).unwrap_or(5);
        let top = if std::env::var("NOSWROOT6").is_err() { root } else { first };
        if vals.len() < if top { 6 } else { lin } {
            // (the last ones going where no case does: not compared)
            let mut vals = vals;
            while vals.len() > 1 && vals.last().map_or(false, |x| self.sw_brk.contains(&x.0)) {
                self.sw_dead.insert(vals[vals.len() - 1].1.clone());
                vals = &vals[..vals.len() - 1];
            }
            for (i, (v, l)) in vals.iter().enumerate() {
                // (a value just put in RW4: A still holds it)
                if !(i == 0 && root && !simple && self.sw_bf4 && self.sw_reg == "RW4") {
                    load(self, first);
                }
                // (-O 1: the last a compare-branch, turned back into a
                // compare and BEQ unless inverted)
                if std::env::var("NOSWCWB").is_err() && self.level() >= 1 && i + 1 == vals.len() && *v != 0 && !(1..=15).contains(v) {
                    let op = if asbyte { "CBEQ" } else { "CWBEQ" };
                    self.out.push(Line::Br(op.into(), format!("A, #{}, ", v), l.clone()));
                    continue;
                }
                if *v != 0 {
                    cmp(self, *v, asbyte);
                }
                self.br("BEQ", l);
            }
            self.br("BRA", dt);
            return;
        }
        let m = (vals.len() - 1) / 2;
        let (p, lp) = (&vals[m].0, vals[m].1.clone());
        load(self, first);
        cmp(self, *p, asbyte);
        self.br("BEQ", &lp);
        load(self, first);
        cmp(self, *p, asbyte);
        let lhigh = self.new_label();
        // (a byte compare of an unsigned byte: unsigned; a word one by the
        // value's type)
        let bytecmp = asbyte && !(1..=15).contains(p);
        let uns = if bytecmp { !strip_casts(e).ty.is_signed() } else { !signed && !(simple && byte) };
        self.br(if uns { "BHI" } else { "BGT" }, &lhigh);
        self.switch_tree(e, &vals[..m], dt, simple, first, byte, signed, false);
        self.label(&lhigh);
        if let Some(l) = self.switch_line {
            self.line(l);
        }
        self.switch_tree(e, &vals[m + 1..], dt, simple, false, byte, signed, false);
    }

    /// A test of frame variables only (not in registers) against zero.
    fn frame_zero_test(&self, b: &Expr) -> bool {
        let mut fr = false;
        let mut other = false;
        crate::ast::walk_expr(b, &mut |x| {
            if let ExprKind::Var(v) = &x.kind {
                if self.in_frame(x) && !self.reg_vars.contains_key(&std::rc::Rc::as_ptr(v)) {
                    fr = true;
                } else {
                    other = true;
                }
            }
        });
        let zt = match &strip_casts(b).kind {
            ExprKind::Bin(BinOp::Eq | BinOp::Ne, _, z) => const_of(z) == Some(0),
            ExprKind::Var(_) => true,
            ExprKind::Un(UnOp::LNot, _) => true,
            _ => false,
        };
        fr && !other && zt
    }

    /// The original numbers a label when it reaches some right operands.
    fn reach(&mut self, b: &Expr) {
        let p = b as *const Expr;
        let mode = std::env::var("RLINE").ok().and_then(|x| x.parse::<u32>().ok()).unwrap_or(3);
        let lead_mem = {
            let mut lead: &Expr = b;
            loop {
                match &strip_casts(lead).kind {
                    ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) => lead = l,
                    // (a temporary set ahead of the test: the test)
                    ExprKind::Comma(a, r) if std::env::var("NORCOMMA").is_err() && matches!(&a.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if v.borrow().name.starts_with('.'))) => lead = r,
                    ExprKind::Un(UnOp::LNot, l) if matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => lead = l,
                    _ => break,
                }
            }
            let lead_own;
            if let Some(x) = strip_fd_assign(lead) {
                lead_own = x;
                lead = &lead_own;
            }
            let mut bit = false;
            crate::ast::walk_expr(lead, &mut |x| bit |= matches!(x.kind, ExprKind::Member(_, _, _, Some((_, 1)))));
            // (a chain of bit tests only: none)
            let mut nops = 0;
            let all_bits = self.roots.last().map_or(false, |&r| {
                fn ops<'e>(e: &'e Expr, v: &mut Vec<&'e Expr>) {
                    match &strip_casts(e).kind {
                        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, r) => {
                            ops(l, v);
                            ops(r, v);
                        }
                        ExprKind::Un(UnOp::LNot, l) if matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => ops(l, v),
                        _ => v.push(e),
                    }
                }
                let mut v = vec![];
                ops(unsafe { &*r }, &mut v);
                nops = v.len();
                let is_bit = |x: &&Expr| {
                    let mut y = strip_casts(x);
                    while let ExprKind::Un(UnOp::LNot, z) = &y.kind {
                        y = strip_casts(z);
                    }
                    matches!(y.kind, ExprKind::Member(_, _, _, Some((_, 1))))
                };
                if v.first().map_or(false, |x| is_bit(x)) {
                    return true;
                }
                v.iter().all(|x| {
                    let mut y = strip_casts(x);
                    while let ExprKind::Un(UnOp::LNot, z) = &y.kind {
                        y = strip_casts(z);
                    }
                    matches!(y.kind, ExprKind::Member(_, _, _, Some((_, 1))))
                })
            });
            // (a field compared, past the chain's first two operands)
            let bf3 = std::env::var("NORBF3").is_err() && nops >= 3 && {
                let mut f = false;
                crate::ast::walk_expr(lead, &mut |x| f |= is_bitfield(x));
                f
            } && self.roots.last().map_or(false, |&r| {
                // the operation b is the right operand of: its left one
                // itself an operation
                fn parent<'e>(e: &'e Expr, p: *const Expr) -> Option<&'e Expr> {
                    match &strip_casts(e).kind {
                        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, r) => {
                            if &**r as *const Expr == p || strip_casts(r) as *const Expr == p {
                                return Some(l);
                            }
                            parent(l, p).or_else(|| parent(r, p))
                        }
                        ExprKind::Un(UnOp::LNot, l) => parent(l, p),
                        _ => None,
                    }
                }
                parent(unsafe { &*r }, p).map_or(false, |l| matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)))
            });
            // (a bit test: only as the whole chain's last operand)
            let top_right = std::env::var("NOBITTOP").is_ok() || self.roots.last().map_or(false, |&r| match &strip_casts(unsafe { &*r }).kind {
                ExprKind::Bin(BinOp::LAnd | BinOp::LOr, _, rr) => std::ptr::eq(&**rr, b) || std::ptr::eq(strip_casts(rr), b),
                _ => false,
            });
            let var_last = std::env::var("NOVARLAST").is_err() && nops >= 3 && top_right && {
                let mut y = strip_casts(b);
                while let ExprKind::Un(UnOp::LNot, z) = &y.kind {
                    y = strip_casts(z);
                }
                matches!(y.kind, ExprKind::Var(_))
            };
            // (a chain led by a call's value: no)
            let call_first = std::env::var("NOBITCALL").is_err() && self.roots.last().map_or(false, |&r| {
                let mut x = strip_casts(unsafe { &*r });
                while let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) = &x.kind {
                    x = strip_casts(l);
                }
                let mut f = false;
                crate::ast::walk_expr(x, &mut |y| f |= matches!(y.kind, ExprKind::Call(..)));
                f
            });
            self.byte_op(lead) || mem_ref(lead) || bit && !all_bits && nops >= 3 && top_right && !call_first && std::env::var("BITL").is_ok() || bf3 || var_last
        };
        // (after a bit test's branch: the line again)
        let after_bb = std::env::var("NORLBB2").is_err() && matches!(strip_casts(b).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && matches!(self.out.iter().rev().find(|l| !matches!(l, Line::Dbg(_))), Some(Line::Br(o, _, _)) if o == "BBS" || o == "BBC")
            // (not when the group is led by a bit test itself)
            && !(std::env::var("NOBBLEADBIT").is_err() && {
                let mut x = strip_casts(b);
                while let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) = &x.kind {
                    x = strip_casts(l);
                }
                if let ExprKind::Un(UnOp::LNot, y) = &x.kind {
                    x = strip_casts(y);
                }
                is_bitfield(x)
            });
        // (any operand after an earlier bit test in the chain: the line again)
        let after_bit = std::env::var("NORLCHAIN").is_err() && self.roots.last().map_or(false, |&r| {
            fn leaves<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
                match &strip_casts(e).kind {
                    ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, r) => {
                        leaves(l, out);
                        leaves(r, out);
                    }
                    _ => out.push(e),
                }
            }
            let mut v = vec![];
            leaves(unsafe { &*r }, &mut v);
            let bi = v.iter().position(|x| std::ptr::eq(*x, b) || std::ptr::eq(strip_casts(x), strip_casts(b)));
            bi.map_or(false, |bi| bi >= 1 && RELINED.with(|m| m.borrow().contains(&(v[bi - 1] as *const Expr as usize)) || m.borrow().contains(&(strip_casts(v[bi - 1]) as *const Expr as usize))))
        });
        let lead_mem = lead_mem || after_bb || after_bit;
        // (the second operand of a chain: never)
        let pos2 = std::env::var("NOPOS2").is_err() && self.roots.last().map_or(false, |&r| {
            fn par<'e>(e: &'e Expr, p: *const Expr) -> Option<&'e Expr> {
                match &strip_casts(e).kind {
                    ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, r) => {
                        if &**r as *const Expr == p || strip_casts(r) as *const Expr == p {
                            return Some(e);
                        }
                        par(l, p).or_else(|| par(r, p))
                    }
                    ExprKind::Un(UnOp::LNot, l) => par(l, p),
                    _ => None,
                }
            }
            let pe = par(unsafe { &*r }, p);
            // (unless the chain is the whole test and ends with it)
            let r0 = if std::env::var("NOPOS2ROOT").is_err() { self.roots.first().copied().unwrap_or(r) } else { r };
            let whole = pe.map_or(false, |e| std::ptr::eq(strip_casts(e), strip_casts(unsafe { &*r0 })));
            match pe.map(|e| &strip_casts(e).kind) {
                Some(ExprKind::Bin(BinOp::LAnd, l, _)) => !whole && !matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) && !matches!(strip_casts(b).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)),
                _ => false,
            }
        }) && self.frame_zero_test(b);
        // (a group after || led by a frame variable's zero test: none)
        let head_fz = std::env::var("NOHEADFZ").is_err() && matches!(strip_casts(b).kind, ExprKind::Bin(BinOp::LAnd, ..)) && {
            let mut x = strip_casts(b);
            while let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) = &x.kind {
                x = strip_casts(l);
            }
            self.frame_zero_test(x)
        };
        let lead_mem = lead_mem && !pos2 && !head_fz;
        if self.level() >= 1 && (mode == 2 || mode == 1 && self.extra_at.iter().any(|&(q, _)| q == p) || mode == 3 && lead_mem) {
            RELINED.with(|m| {
                m.borrow_mut().insert(b as *const Expr as usize);
                m.borrow_mut().insert(strip_casts(b) as *const Expr as usize);
            });
            // optimized: the statement's line again at the second operand
            let last = self.out.iter().rev().find_map(|l| match l {
                Line::Dbg(d) if d.trim_start_matches('\u{0}').starts_with("._LINE\t0, ") => d.trim_start_matches('\u{0}')[10..].parse::<u32>().ok(),
                _ => None,
            });
            if let Some(n) = last {
                self.line(n);
            }
        }
        if let Some(i) = self.extra_at.iter().position(|&(q, _)| q == p) {
            let (_, root) = self.extra_at.remove(i);
            if let Some(k) = self.owner.iter().position(|x| x.1 == root && x.0 == "?") {
                // (-O 3, numbered again late: a plain || of two tests: none)
                let two = matches!(&strip_casts(unsafe { &*root }).kind, ExprKind::Bin(BinOp::LOr, l, r) if !matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LOr | BinOp::LAnd, ..)) && !matches!(strip_casts(r).kind, ExprKind::Bin(BinOp::LOr | BinOp::LAnd, ..)));
                // (not when its then arm starts with an if)
                let ctx_ok = !(std::env::var("NOORXIF").is_err() && self.orx_ctx == Some(true));
                let ctx_ok = ctx_ok && !(std::env::var("NOORXTOP").is_err() && !self.orx_cond.is_null() && strip_casts(unsafe { &*root }) as *const Expr != self.orx_cond);
                let and2 = self.sj_and.contains(&(strip_casts(unsafe { &*root }) as *const Expr as usize)) && matches!(&strip_casts(unsafe { &*root }).kind, ExprKind::Bin(BinOp::LAnd, l, r) if !matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LOr | BinOp::LAnd, ..)) && !matches!(strip_casts(r).kind, ExprKind::Bin(BinOp::LOr | BinOp::LAnd, ..)));
                if std::env::var("NOORXLATE").is_err() && self.in_late && two && ctx_ok || and2 {
                    self.owner[k].0.clear();
                } else {
                    self.owner[k].0 = self.new_label();
                }
            }
        }
    }

    /// An operation applied to a (promoted) byte value.
    fn byte_op(&self, e: &Expr) -> bool {
        if let Some(x) = strip_fd_assign(e).filter(|_| std::env::var("NOLTBYTE").is_err()) {
            return self.byte_op(&x);
        }
        match &strip_casts(e).kind {
            // (optimized: two unsigned bytes compared as they are)
            ExprKind::Bin(BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, y, z)
                if self.level() >= 1 && [y, z].iter().all(|x| matches!(&x.kind, ExprKind::Cast(w, _) if w.ty.size(&Model::default()) == 1 && !w.ty.is_signed()) && const_of(x).is_none())
                    && !(std::env::var("NOBFB").is_err() && (is_bitfield(y) || is_bitfield(z))) =>
            {
                false
            }
            ExprKind::Bin(op, y, z) if !matches!(op, BinOp::LAnd | BinOp::LOr) => {
                // (optimized: a byte local in a register is held as a word)
                let in_reg = self.level() >= 1 && matches!(op, BinOp::Eq | BinOp::Ne) && const_of(z) == Some(0) && std::env::var("NORVB").is_err() && matches!(&strip_casts(y).kind, ExprKind::Var(v) if self.reg_vars.contains_key(&std::rc::Rc::as_ptr(v)));
                (byte_source(y).1 && !in_reg)
                    || self.byte_op(y)
                    || ((is_bitfield(y) || is_bitfield(z))
                        && !(matches!(op, BinOp::Eq | BinOp::Ne) && const_of(z).is_some()))
            }
            ExprKind::Un(_, y) => {
                byte_source(y).1
                    || (strip_casts(y).ty.size(&self.m) == 1 && !matches!(strip_casts(y).kind, ExprKind::Member(_, _, _, Some(_))))
                    || self.byte_op(y)
            }
            _ => false,
        }
    }

    /// `cond` where the statement owns the label for the other outcome
    /// (placed right after the condition).
    fn cond_with(&mut self, e: &Expr, when: bool, target: &str, other: &str) {
        self.cond_other = Some(other.to_string());
        self.cond(e, when, target);
        self.cond_other = None;
    }

    // ------------------------------------------------------------ conditions

    /// Branch to `target` when `e` is `when` (true/false).
    fn cond(&mut self, e: &Expr, when: bool, target: &str) {
        self.cond_depth += 1;
        if self.cond_depth == 1 {
            self.node_label.clear();
            self.owner.clear();
            self.roots.clear();
            self.extra_at.clear();
            RELINED.with(|m| m.borrow_mut().clear());
        }
        let root = !self.spine_child && matches!(e.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
        let spare = self.reserve(e);
        let spared = spare.is_some();
        if let Some(l) = spare {
            self.owner.push((l, e as *const Expr));
        }
        if root {
            self.roots.push(e as *const Expr);
        }
        let owned = self.node_label.remove(&(e as *const Expr));
        let own = owned.is_some();
        if let Some(l) = owned {
            self.owner.push((l, std::ptr::null()));
        }
        // optimized: a computed byte put in a variable's place and tested:
        // extended at its own statement, negated to test
        let subst_byte = |x: &Expr| -> Option<Expr> {
            let mut y = x;
            loop {
                if y.line & crate::opt::SUBST_MARK != 0 && y.line != crate::opt::SUNK && y.ty.size(&Default::default()) == 1 {
                    // (a byte member read: as it is)
                    if std::env::var("NONEGTMEM").is_err() && matches!(y.kind, ExprKind::Member(_, _, _, None)) && y.ty.q & Q_VOLATILE == 0 {
                        return Some(y.clone());
                    }
                    if let ExprKind::Cast(z, _) = &y.kind {
                        if z.ty.size(&Default::default()) == 2 && !matches!(strip_casts(z).kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Member(..) | ExprKind::Deref(_) | ExprKind::Call(..)) {
                            return Some((**z).clone());
                        }
                    }
                    return None;
                }
                match &y.kind {
                    ExprKind::Cast(z, _) => y = z,
                    _ => return None,
                }
            }
        };
        let negt = if self.level() >= 1 && std::env::var("NONEGT").is_err() {
            match &e.kind {
                ExprKind::Bin(o @ (BinOp::Ne | BinOp::Eq), a, b) if const_of(b) == Some(0) => subst_byte(a).map(|z| (*o, z)),
                _ => subst_byte(e).map(|z| (BinOp::Ne, z)),
            }
        } else {
            None
        };
        if let Some((o, z)) = negt {
            let byte = z.ty.size(&self.m) == 1;
            self.before_line(|g| {
                g.ev_in(&z);
                if !byte {
                    g.emit0("ZEXT");
                }
            });
            self.emit("NEGW", "A");
            let nz = (o == BinOp::Ne) == when;
            self.br(if nz { "BNE" } else { "BEQ" }, target);
        } else {
        self.cond_inner(e, when, target);
        }
        if own {
            self.owner.pop();
        }
        if spared {
            self.owner.pop();
        }
        if root {
            self.roots.pop();
        }
        self.cond_depth -= 1;
    }

    /// Labels the original reserves for a chain of && / || it starts:
    /// one for each operator below the top, and one if the second operand
    /// operates on a byte or memory (returned: a nested chain may use it).
    fn reserve(&mut self, e: &Expr) -> Option<String> {
        let spine_child = std::mem::replace(&mut self.spine_child, false);
        if !spine_child && matches!(e.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) {
            let mut nodes = 0;
            let mut x = e;
            let mut second = e;
            while let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, r) = &x.kind {
                nodes += 1;
                second = r;
                x = l;
            }
            // the first operand of the second operand
            let mut lead: &Expr = second;
            loop {
                match &strip_casts(lead).kind {
                    ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) => lead = l,
                    // (a temporary set ahead of the test: the test)
                    ExprKind::Comma(a, r) if std::env::var("NORCOMMA").is_err() && matches!(&a.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if v.borrow().name.starts_with('.'))) => lead = r,
                    ExprKind::Un(UnOp::LNot, l) if matches!(strip_casts(l).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => lead = l,
                    _ => break,
                }
            }
            let lead_own;
            if let Some(x) = strip_fd_assign(lead) {
                lead_own = x;
                lead = &lead_own;
            }
            // (a frame variable tested against zero: no operation)
            let ztest = std::env::var("NORZT").is_err() && self.level() >= 1 && matches!(&strip_casts(lead).kind, ExprKind::Bin(BinOp::Eq | BinOp::Ne, y, z) if const_of(z) == Some(0) && matches!(strip_casts(y).kind, ExprKind::Var(_)) && matches!(self.mem_operand(strip_casts(y)), Some(Mem::Frame(..))));
            let byte_op = (self.byte_op(lead) || mem_ref(lead)) && !ztest;
            // each operator below the top owns a label
            let mut x = e;
            let mut d = 0;
            while let ExprKind::Bin(BinOp::LAnd | BinOp::LOr, l, _) = &x.kind {
                if d > 0 {
                    self.node_label.insert(x as *const Expr, format!("L_{}", self.label_n + d - 1));
                }
                d += 1;
                x = l;
            }
            self.label_n += nodes - 1;
            if byte_op {
                // one more, numbered when a nested chain needs it or the
                // second operand is reached
                self.extra_at.push((second as *const Expr, e as *const Expr));
                return Some("?".to_string());
            }
        }
        None
    }

    /// The label for an operator of a chain: the one reserved for the
    /// nearest operator that owns one, else a new one.
    fn chain_label(&mut self) -> String {
        // not the spare of the chain being compiled
        let me = self.roots.last().copied().unwrap_or(std::ptr::null());
        // the innermost operator's label, else the oldest spare
        let ok = |(l, by): &(String, *const Expr)| !l.is_empty() && !(*by == me && !me.is_null());
        let best = self
            .owner
            .iter()
            .rposition(|x| ok(x) && x.1.is_null())
            .or_else(|| self.owner.iter().position(|x| ok(x)));
        match best {
            Some(i) if self.owner[i].0 == "?" => {
                self.owner[i].0.clear();
                self.new_label()
            }
            Some(i) => std::mem::take(&mut self.owner[i].0),
            None => self.new_label(),
        }
    }

    fn cond_inner(&mut self, e: &Expr, when: bool, target: &str) {
        let lf;
        let target = if self.lead_fail.is_some() && !matches!(strip_casts(e).kind, ExprKind::Bin(BinOp::LAnd, ..)) {
            lf = self.lead_fail.take().unwrap();
            if when { target } else { lf.as_str() }
        } else {
            target
        };
        if self.float_cond(e, when, target) {
            return;
        }
        // (optimized: a temporary's set ahead of the test)
        if let ExprKind::Comma(a, b) = &e.kind {
            if self.level() >= 1 && std::env::var("NOCOMMACOND").is_err() && matches!(&a.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if v.borrow().name.starts_with('.'))) {
                self.effect(a);
                self.cond_inner(b, when, target);
                return;
            }
        }
        let other = self.cond_other.take();
        match &e.kind {
            ExprKind::Bin(BinOp::LAnd, a, b) => {
                if when {
                    let (skip, own) = match &other {
                        Some(o) => (o.clone(), false),
                        None => (self.chain_label(), true),
                    };
                    self.spine_child = matches!(a.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                    self.cond(a, false, &skip);
                    self.reach(b);
                    self.cond_other = Some(skip.clone());
                    self.cond(b, true, target);
                    if own {
                        self.label(&skip);
                    }
                } else {
                    self.spine_child = matches!(a.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                    self.cond(a, false, target);
                    self.reach(b);
                    self.cond_other = other.clone();
                    self.cond(b, false, target);
                }
                return;
            }
            ExprKind::Bin(BinOp::LOr, a, b) => {
                if when {
                    self.spine_child = matches!(a.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                    self.cond(a, true, target);
                    self.reach(b);
                    self.cond_other = other.clone();
                    self.cond(b, true, target);
                } else {
                    let (then, own) = match &other {
                        Some(o) => (o.clone(), false),
                        None => (self.chain_label(), true),
                    };
                    self.spine_child = matches!(a.kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..));
                    self.cond(a, true, &then);
                    self.reach(b);
                    self.cond_other = Some(then.clone());
                    self.cond(b, false, target);
                    if own {
                        self.label(&then);
                    }
                }
                return;
            }
            ExprKind::Un(UnOp::LNot, a) => {
                self.cond_other = other.clone();
                self.cond(a, !when, target);
                return;
            }
            ExprKind::Const(v) => {
                // (a test decided before it: its line only)
                if std::env::var("NOKCLINE").is_err() && self.level() >= 3 && e.line != 0 && !self.roots.is_empty() {
                    self.out.push(Line::Dbg(format!("._LINE\t0, {}", e.line)));
                    for _ in 0..std::env::var("KCLAB").ok().and_then(|x| x.parse::<usize>().ok()).unwrap_or(1) {
                        self.new_label();
                    }
                }
                if (*v != 0) == when {
                    self.br("BRA", target);
                }
                return;
            }
            ExprKind::Bin(op, a, b) if is_cmp(*op) => {
                self.compare(*op, a, b, when, target);
                return;
            }
            _ => {}
        }
        // bit test of a 1-bit field
        if let Some((mem, bit)) = self.bit_operand(e) {
            let op = if when { "BBS" } else { "BBC" };
            self.out.push(Line::Br(op.into(), format!("{}:{}, ", mem.fmt_pref(), bit), target.into()));
            return;
        }
        // a field of a long: tested as a long value
        if let ExprKind::Member(_, _, _, Some(_)) = &e.kind {
            if e.ty.size(&self.m) == 4 {
                if let Some(f) = self.field_access(e) {
                    self.load_unit(&f);
                    let mask = (((1u64 << f.w) - 1) << f.bo) as u32;
                    if f.bytes == 4 {
                        self.long_and_const(mask);
                    } else if mask != 0xff {
                        if mask <= 15 {
                            self.emit("MOVN", &format!("A, #{}", mask));
                            self.emit("ANDW", "A");
                        } else {
                            self.emit("AND", &format!("A, #{}", mask as u8));
                        }
                        self.emit0("ZEXTW");
                    } else {
                        self.emit0("ZEXTW");
                    }
                    self.emit("ORW", "A");
                    self.br(if when { "BNE" } else { "BEQ" }, target);
                    return;
                }
            }
        }
        // multi-bit field: mask it in place
        if let ExprKind::Member(_, _, _, Some(_)) = &e.kind {
            if let Some(f) = self.field_access(e) {
                self.load_unit(&f);
                let mask = ((1i64 << f.w) - 1) << f.bo;
                if mask <= 15 {
                    self.emit("MOVN", &format!("A, #{}", mask));
                    self.emit("ANDW", "A");
                } else if f.bytes == 1 {
                    self.emit("AND", &format!("A, #{}", mask as u8));
                } else {
                    self.emit("ANDW", &format!("A, #{}", mask as u16 as i16));
                }
                self.br(if when { "BNE" } else { "BEQ" }, target);
                return;
            }
        }
        // test against zero
        self.ev(e);
        let sz = e.ty.size(&self.m);
        if sz == 4 && matches!(&strip_casts(e).kind, ExprKind::Bin(BinOp::And, _, k) if const_of(k).is_some()) {
            // a long mask is done word by word: the flags from both words
            self.emit("ORW", "A");
        } else {
            self.flags_after_call(sz);
        }
        self.br(if when { "BNE" } else { "BEQ" }, target);
    }

    /// Loads ADB before far operands: it holds until a label or a call.
    fn set_banks(&mut self, body: Vec<Line>) -> Vec<Line> {
        if std::env::var("DBGPREBANK").is_ok() {
            for l in &body {
                eprintln!("PRE {:?}", l);
            }
        }
        let far = self.m.far_data;
        // (far data: an element's address before an I/O read: the symbol
        // added after the index is set aside)
        let body = if far && !self.f16 {
            let mut v: Vec<Line> = Vec::with_capacity(body.len());
            for l in body {
                if let Line::Ins(o, a) = &l {
                    if matches!(o.as_str(), "MOV" | "MOVW" | "MOVX") && a.starts_with("A, I:") && v.len() >= 2 {
                        let n = v.len();
                        let sym = match (&v[n - 2], &v[n - 1]) {
                            (Line::Ins(o1, a1), Line::Ins(o2, a2)) if o1 == "ADDL" && a1.starts_with("A, #_") && o2 == "MOVL" && a2.starts_with("RL") && a2.ends_with(", A") => Some((a1[3..].to_string(), a2[..3].to_string())),
                            _ => None,
                        };
                        if let Some((sym, rl)) = sym {
                            v.truncate(n - 2);
                            v.push(Line::Ins("MOVL".into(), format!("{}, A", rl)));
                            v.push(Line::Ins("MOVL".into(), format!("A, {}", sym)));
                            v.push(Line::Ins("ADDL".into(), format!("A, {}", rl)));
                            v.push(Line::Ins("MOVL".into(), format!("{}, A", rl)));
                        }
                    }
                }
                v.push(l);
            }
            v
        } else {
            body
        };
        let mut out: Vec<Line> = Vec::with_capacity(body.len());
        let mut cur: Option<String> = None;
        // where the statement's code begins (or a call's result is in A)
        let mut start = 0;
        // after the last point A was saved (a push or a register)
        let mut saved = 0;
        // A holds a value that cannot be loaded again (after a call, or
        // read from another bank)
        let mut keep_a = false;
        // far data: a bank loaded (or a call made) since `start`
        let mut later = false;
        let used: std::collections::HashSet<String> = body
            .iter()
            .flat_map(|l| match l {
                Line::Br(_, _, t) => vec![t.clone()],
                Line::Ins(_, a) | Line::Raw(a) => a
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .filter(|w| w.starts_with("L_"))
                    .map(|w| w.to_string())
                    .collect(),
                _ => vec![],
            })
            .collect();
        // far data: the value read becomes part of an address (an index):
        // its bank is loaded at the statement's start
        let feeds_address = |i: usize| -> bool {
            for l in body.iter().skip(i + 1).take(16) {
                match l {
                    Line::Ins(op, a) => {
                        let op = op.as_str();
                        if (op == "ADDL" || op == "ADDW") && (a.starts_with("A, #_") || a.starts_with("A, #L")) || op == "CALLP" && a == "MULUL" {
                            return true;
                        }
                        if op == "CALL" || op == "CALLP" || op == "PUSHW" || a.contains("ADB:") || a.starts_with("@") {
                            return false;
                        }
                        if (op == "MOVL" || op == "MOVW") && (a.starts_with("RL") || a.starts_with("RW")) && a.ends_with(", A") {
                            return false;
                        }
                    }
                    Line::Br(..) | Line::Label(_) => return false,
                    Line::Dbg(d) if d.trim_start_matches('\u{0}').starts_with("._LINE") => return false,
                    _ => {}
                }
            }
            false
        };
        // far data: RL2 set for a helper (the call comes before RL2 is read)
        let helper_operand = |i: usize| -> bool {
            for l in body.iter().skip(i + 1) {
                match l {
                    Line::Ins(o, a) => {
                        if o == "CALLP" || o == "CALL" {
                            return true;
                        }
                        if a.contains("RL2") || a.contains("RW4") || a.contains("RW5") {
                            return false;
                        }
                    }
                    Line::Br(..) | Line::Label(_) => return false,
                    _ => {}
                }
            }
            false
        };
        let ins = |o: &str, a: &str| Line::Ins(o.to_string(), a.to_string());
        let io_syms = IO_SYMS.lock().unwrap().clone();
        let bank = |sym: &str| {
            if io_syms.iter().any(|s| s == sym) {
                vec![Line::Ins("MOVN".into(), "A, #0".into()), Line::Ins("MOV".into(), "ADB, A".into())]
            } else {
                vec![Line::Ins("MOV".into(), format!("A, #bnksym {}", sym)), Line::Ins("MOV".into(), "ADB, A".into())]
            }
        };
        let far_sym = |a: &str| -> Option<String> {
            let p = a.find("ADB:_").or_else(|| a.find("ADB:L"))?;
            Some(a[p + 4..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect())
        };
        // far data: the plain load of a far operand that ends `out`
        // (with its bank load, if just before): (op, operand)
        let take_load = |out: &mut Vec<Line>, start: usize| -> Option<(String, String, bool)> {
            let (op, a) = match out.last()? {
                Line::Ins(o, a) if matches!(o.as_str(), "MOV" | "MOVX" | "MOVW" | "MOVL") && a.starts_with("A, ADB:") => (o.clone(), a[3..].to_string()),
                _ => return None,
            };
            // (RW0 must be free here)
            if out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RW0") || x.contains("RL0"))) {
                return None;
            }
            out.pop();
            let sym = far_sym(&a).unwrap();
            let n = out.len();
            if n >= 2 && matches!(&out[n - 1], Line::Ins(o, x) if o == "MOV" && x == "ADB, A")
                && matches!(&out[n - 2], Line::Ins(o, x) if o == "MOV" && *x == format!("A, #bnksym {}", sym))
            {
                out.truncate(n - 2);
                return Some((op, a, true));
            }
            Some((op, a, false))
        };
        let mut need0 = false;
        let mut op_rw0 = false;
        let mut op_reg = "RW0";
        let mut adb_floor = 0usize;
        let mut swap_br = false;
        let mut first_sink: Option<usize> = None;
        // after an index set aside in a long register
        let mut reg_saved = 0usize;
        // (the operand set aside was the comparison's left side)
        let mut op_swaps = false;
        // the bank current at the statement's start
        let mut start_cur: Option<String> = None;
        // the bank before the last one loaded
        let mut prev_cur: Option<String> = None;
        // a call's result in A at `start`
        let mut ret_a = false;
        let mut regs_used = [false; 2];
        let mut idx_rl: u8 = 0;
        // A holds a computed value (not only loads)
        // (a constant widened is still a constant)
        let iord = std::env::var("NOIORD").is_err() && self.m.far_data;
        let computed = |v: &[Line]| v.iter().enumerate().any(|(i, l)| match l {
            Line::Ins(o, a) => !(matches!(o.as_str(), "MOV" | "MOVW" | "MOVX" | "MOVN" | "MOVL" | "MOVZ") && a.starts_with("A, ") && !(a.starts_with("A, I:") && iord))
                && !(matches!(o.as_str(), "EXTW" | "ZEXTW") && i > 0 && matches!(&v[i - 1], Line::Ins(_, x) if x.starts_with("A, #"))),
            _ => false,
        });
        for (i, l) in body.clone().into_iter().enumerate() {
            // after the byte pair rewritten: the operation on RW0
            let l = match l {
                Line::Ins(o, a) if op_rw0 && a == "A" => {
                    op_rw0 = false;
                    // (a comparison's operands now the other way round)
                    swap_br = std::mem::replace(&mut op_swaps, false) && o == "CMPW";
                    let r = std::mem::replace(&mut op_reg, "RW0");
                    Line::Ins(o, format!("A, {}", r))
                }
                Line::Br(o, a, x) if swap_br => {
                    swap_br = false;
                    let (base, w) = match o.strip_suffix("16") {
                        Some(b) => (b, "16"),
                        None => (o.as_str(), ""),
                    };
                    let nb = match base {
                        "BLT" => "BGT",
                        "BGT" => "BLT",
                        "BLE" => "BGE",
                        "BGE" => "BLE",
                        "BC" => "BHI",
                        "BHI" => "BC",
                        "BNC" => "BLS",
                        "BLS" => "BNC",
                        b => b,
                    };
                    Line::Br(format!("{}{}", nb, w), a, x)
                }
                l => {
                    op_rw0 = false;
                    op_swaps = false;
                    if !matches!(l, Line::Dbg(_)) {
                        swap_br = false;
                    }
                    l
                }
            };
            // (far data: ADB to bank 0 before an I/O test)
            let adb0_at = match &l {
                Line::Dbg(d) if d == "\u{0}adb0A" => Some(false),
                Line::Dbg(d) if d == "\u{0}adb0C" => Some(true),
                Line::Dbg(d) if d == "\u{0}adb0B" => {
                    need0 = true;
                    None
                }
                Line::Ins(_, a) | Line::Br(_, a, _) if need0 && a.contains("I:_") => {
                    need0 = false;
                    Some(false)
                }
                _ => None,
            };
            if let Some(need_io) = adb0_at {
                if let Some(at) = adb0_insert(&mut out, &io_syms, need_io) {
                    for x in [&mut start, &mut saved, &mut adb_floor, &mut reg_saved] {
                        if *x >= at {
                            *x += 2;
                        }
                    }
                    if let Some(f) = first_sink.as_mut() {
                        if *f >= at {
                            *f += 2;
                        }
                    }
                    cur = Some("\u{0}0".to_string());
                    start_cur = start_cur.clone();
                }
            }
            if matches!(&l, Line::Dbg(d) if d.starts_with("\u{0}adb0")) {
                continue;
            }
            match &l {
                Line::Label(x) => {
                    // (a label nothing jumps to is dropped later)
                    if used.contains(x.as_str()) {
                        cur = None;
                    }
                    out.push(l);
                    (start, saved, keep_a, later, ret_a) = (out.len(), out.len(), false, false, false);
                    start_cur = cur.clone();
                    first_sink = None;
                    continue;
                }
                Line::Dbg(d) if d.trim_start_matches('\u{0}').starts_with("._LINE") => {
                    out.push(l);
                    (start, saved, keep_a, later, ret_a) = (out.len(), out.len(), false, false, false);
                    start_cur = cur.clone();
                    first_sink = None;
                    continue;
                }
                // (-INF markers after a statement's line: part of it)
                Line::Dbg(d) if d.starts_with('\u{3}') && start == out.len() => {
                    out.push(l);
                    start = out.len();
                    saved = saved.max(start);
                    continue;
                }
                Line::Ins(..) | Line::Br(..) => {
                    let (op, args, br) = match &l {
                        Line::Ins(o, a) => (o.clone(), a.clone(), false),
                        Line::Br(o, a, _) => (o.clone(), a.clone(), true),
                        _ => unreachable!(),
                    };
                    if op == "MOV" && args == "ADB, A" || args.contains("ADB:@") || far && (matches!(op.as_str(), "SETB" | "CLRB" | "BBS" | "BBC") && args.starts_with("I:") || op == "MOVB" && args.contains("I:")) {
                        adb_floor = out.len() + 1;
                    }
                    let (op, args) = (op.as_str(), args.as_str());
                    if let Some(p) = args.find("ADB:_").or_else(|| args.find("ADB:L")) {
                        let sym: String = args[p + 4..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                        let key = if io_syms.contains(&sym) { "\u{0}0".to_string() } else { self.far_keys.get(&sym).cloned().unwrap_or_else(|| if far { sym.clone() } else { "D".to_string() }) };
                        if self.f16 && cur.as_ref() != Some(&key) {
                            // F2MC-16F: the bank loaded as an immediate (A kept)
                            out.push(ins("MOV", &format!("ADB, #bnksym {}", sym)));
                            cur = Some(key.clone());
                        }
                        // A an operand (a store from A, or A op= far)
                        let store_a = args.starts_with("ADB:") && args.ends_with(", A") && matches!(op, "MOV" | "MOVW" | "MOVL" | "MOVB" | "OR" | "AND" | "XOR" | "ADD" | "SUB")
                            || args.starts_with("A, ADB:") && !matches!(op, "MOV" | "MOVW" | "MOVX" | "MOVL");
                        // the first bank of a statement at its start; a later
                        // one after A was last saved
                        // (after a call its result is in A: after it is saved)
                        // (no far access yet in the statement: at its start)
                        // (only constants set into registers before it)
                        let first = out[start.min(out.len())..].iter().all(|l| match l {
                            Line::Ins(o, a) => matches!(o.as_str(), "MOVN" | "MOV" | "MOVW" | "MOVX") && a.starts_with("A, #")
                                || o == "MOVW" && a.starts_with("RW") && a.ends_with(", A"),
                            _ => true,
                        });
                        let addr_kept = !store_a && reg_saved > start && out[start..reg_saved].iter().any(|l| matches!(l, Line::Ins(o, a) if o == "ADDL" && a.starts_with("A, #_")))
                            && body.iter().skip(i + 1).take(4).any(|l| matches!(l, Line::Ins(o, a) if o == "ADDL" && a.starts_with("A, RL")));
                        let at = if (far && !(store_a == false && (addr_kept || feeds_address(i) && (reg_saved <= start || !body.iter().skip(i + 1).take(3).any(|l| matches!(l, Line::Ins(o, a) if o == "CALLP" && a == "MULUL"))))) || ret_a) && !(first && !ret_a && !store_a) { saved } else { start };
                        // (not before ADB was last set explicitly)
                        let at = at.max(adb_floor.min(out.len()));
                        let wl = op.ends_with('W') || op.ends_with('L');
                        let long = op.ends_with('L');
                        let rmw_mem = args.starts_with("ADB:") && args.ends_with(", A") && wl && !op.starts_with("MOV");
                        let plain_load = matches!(op, "MOV" | "MOVX" | "MOVW" | "MOVL") && args.starts_with("A, ADB:");
                        let next_op_a = matches!(body.get(i + 1), Some(Line::Ins(o, a)) if a == "A" && matches!(o.as_str(), "ADDW" | "SUBW" | "ANDW" | "ORW" | "XORW" | "CMPW" | "MULUW"));
                        // (a byte loaded and widened is a value: kept by SWAPW)
                        let word_loaded = matches!(out.last(), Some(Line::Ins(o, a)) if (o == "MOVW" || o == "MOVL") && a.starts_with("A, ADB:"));
                        // (two far operands in A and AH: the first's bank is current)
                        let pair = plain_load && next_op_a && matches!(out.last(), Some(Line::Ins(o, a)) if matches!(o.as_str(), "MOV" | "MOVX" | "MOVW") && a.starts_with("A, ADB:"));
                        let byte_loaded = false;
                        if far && cur.is_some() && cur.as_ref() != Some(&key) && byte_loaded && args.starts_with("A, ADB:") && matches!(op, "ADDW" | "SUBW" | "ANDW" | "ORW" | "XORW")
                            && !out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RW0") || x.contains("RL0")))
                        {
                            // a byte and a word from another bank: the word
                            // into RW0 first, then the byte, the operation on RW0
                            if let Some((lop, opnd, _)) = take_load(&mut out, start) {
                                let lsym = far_sym(&opnd).unwrap();
                                let lkey = self.far_keys.get(&lsym).cloned().unwrap_or_else(|| lsym.clone());
                                out.extend(bank(&sym));
                                out.push(ins("MOVW", &format!("RW0, {}", &args[3..])));
                                out.extend(bank(&lsym));
                                out.push(ins(&lop, &format!("A, {}", opnd)));
                                out.push(ins(op, "A, RW0"));
                                regs_used[0] = true;
                                cur = Some(lkey);
                                continue;
                            }
                        }
                        if far && cur.is_some() && cur.as_ref() != Some(&key) && (keep_a || pair) && (store_a && wl && word_loaded || rmw_mem || plain_load && next_op_a) {
                            if let Some((lop, opnd, popped_bank)) = take_load(&mut out, start) {
                                let lsym = far_sym(&opnd).unwrap();
                                let lkey = self.far_keys.get(&lsym).cloned().unwrap_or_else(|| lsym.clone());
                                let mut v: Vec<Line> = vec![];
                                if plain_load {
                                    // bytes in A and AH: the second into RW0 first
                                    // (its bank unless already there)
                                    let before = if popped_bank { prev_cur.clone() } else { cur.clone() };
                                    if before.as_ref() != Some(&key) {
                                        v.extend(bank(&sym));
                                    }
                                    v.push(l.clone());
                                    v.push(ins("MOVW", "RW0, A"));
                                    v.extend(bank(&lsym));
                                    v.push(ins(&lop, &format!("A, {}", opnd)));
                                    regs_used[0] = true;
                                    op_rw0 = true;
                                    cur = Some(lkey);
                                } else if rmw_mem {
                                    // x op= y: x into the register, y's bank,
                                    // the operation in A, then x's bank
                                    let dst = args.trim_end_matches(", A");
                                    v.extend(bank(&sym));
                                    if long {
                                        v.push(ins("MOVL", &format!("A, {}", dst)));
                                        v.push(ins("MOVL", "RL0, A"));
                                    } else {
                                        v.push(ins("MOVW", &format!("RW0, {}", dst)));
                                    }
                                    v.extend(bank(&lsym));
                                    if matches!(lop.as_str(), "MOV" | "MOVX") && !long {
                                        // (a byte operand: loaded, the register the operand)
                                        v.push(ins(&lop, &format!("A, {}", opnd)));
                                        v.push(ins(op, "A, RW0"));
                                    } else {
                                        v.push(ins(if long { "MOVL" } else { "MOVW" }, if long { "A, RL0" } else { "A, RW0" }));
                                        v.push(ins(op, &format!("A, {}", opnd)));
                                    }
                                    v.extend(bank(&sym));
                                    if long {
                                        v.insert(v.len() - 2, ins("MOVL", "RL0, A"));
                                        v.push(ins("MOVL", "A, RL0"));
                                    } else {
                                        v.push(ins("SWAPW", ""));
                                    }
                                    v.push(ins(if long { "MOVL" } else { "MOVW" }, &format!("{}, A", dst)));
                                    regs_used[0] = true;
                                    regs_used[1] |= long;
                                    cur = Some(key);
                                } else {
                                    // the loaded value into the register across the bank load
                                    if popped_bank {
                                        v.extend(bank(&lsym));
                                    }
                                    if lop == "MOVW" {
                                        v.push(ins("MOVW", &format!("RW0, {}", opnd)));
                                    } else if lop == "MOVL" {
                                        v.push(ins("MOVL", &format!("A, {}", opnd)));
                                        v.push(ins("MOVL", "RL0, A"));
                                        regs_used[1] = true;
                                    } else {
                                        v.push(ins(&lop, &format!("A, {}", opnd)));
                                        v.push(ins("MOVW", "RW0, A"));
                                    }
                                    regs_used[0] = true;
                                    v.extend(bank(&sym));
                                    v.push(ins(if lop == "MOVL" { "MOVL" } else { "MOVW" }, if lop == "MOVL" { "A, RL0" } else { "A, RW0" }));
                                    v.push(l.clone());
                                    cur = Some(key);
                                }
                                // the operand's own bank, if not loaded just before
                                let _ = lkey;
                                out.extend(v);
                                continue;
                            }
                        }
                        // (a value read from the current bank: not read again
                        // after another bank is loaded)
                        if far && cur.as_ref() == Some(&key) && plain_load {
                            keep_a = true;
                        }
                        let rw0_free = !out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RW0") || x.contains("RL0")));
                        let commutes = matches!(body.get(i + 1), Some(Line::Ins(o, _)) if matches!(o.as_str(), "ADDW" | "ANDW" | "ORW" | "XORW" | "MULUW"));
                        let no_call = !out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(o, _) if o == "CALL" || o == "CALLP"));
                        if far && cur.as_ref() != Some(&key) && start_cur.as_ref() == Some(&key) && plain_load && commutes && !long && out.len() > start && computed(&out[start..]) && rw0_free && no_call {
                            // (its bank current at the statement's start: read
                            // there, into RW0)
                            out.insert(start, l.clone());
                            out.insert(start + 1, ins("MOVW", "RW0, A"));
                            regs_used[0] = true;
                            op_rw0 = true;
                            saved = if saved > start { saved + 2 } else { start + 2 };
                            keep_a = true;
                            continue;
                        }
                        let rw4_free = !out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RW4") || x.contains("RL2") || x.contains("R0")));
                        if far && cur.as_ref() != Some(&key) && plain_load && next_op_a && !long && out.len() > at && computed(&out[at..]) && !rw0_free
                            && (!out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RW1") || x.contains("RL0")))
                                || rw4_free && body[i..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RL2") || x.contains("RW4"))))
                        {
                            // (RW0 taken: RW4)
                            op_swaps = true;
                            let rw1_free = !out[start.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, x) if x.contains("RW1") || x.contains("RL0")));
                            let r = if rw1_free { regs_used[1] = true; "RW1" } else { "RW4" };
                            out.push(ins("MOVW", &format!("{}, A", r)));
                            out.extend(bank(&sym));
                            out.push(l.clone());
                            op_rw0 = true;
                            op_reg = r;
                            cur = Some(key);
                            continue;
                        }
                        if far && cur.as_ref() != Some(&key) && plain_load && next_op_a && !long && (out.len() > at && computed(&out[at..]) || ret_a && out.len() == at) && rw0_free {
                            // a computed value in A: kept in RW0 across the bank load
                            op_swaps = true;
                            out.push(ins("MOVW", "RW0, A"));
                            out.extend(bank(&sym));
                            out.push(l.clone());
                            regs_used[0] = true;
                            op_rw0 = true;
                            cur = Some(key);
                            continue;
                        }
                        // (a long just read through a far pointer: kept too)
                        let via_ptr = std::env::var("NOVIAPTR").is_err() && matches!(out.last(), Some(Line::Ins(o, a)) if o == "MOVL" && a.starts_with("A, ADB:@RW"));
                        if cur.as_ref() != Some(&key) && far && long && store_a && ((out.len() > at || ret_a) && (keep_a || std::env::var("NOLONGKEEP").is_err() && computed(&out[at..])) || via_ptr) {
                            // a long value kept in RL0 across the bank load
                            // (not again when just stored from there)
                            let n = out.len();
                            let again = n >= 2 && matches!(&out[n - 2], Line::Ins(o, a) if o == "MOVL" && a == "A, RL0")
                                && matches!(&out[n - 1], Line::Ins(o, a) if o == "MOVL" && a.ends_with(", A") && !a.starts_with("RL"));
                            if !again {
                                out.push(ins("MOVL", "RL0, A"));
                            }
                            out.extend(bank(&sym));
                            out.push(ins("MOVL", "A, RL0"));
                            regs_used = [true, true];
                            cur = Some(key);
                        } else if cur.as_ref() != Some(&key) && far && store_a && (out.len() > at || ret_a) && (keep_a || computed(&out[at..out.len() - (op == "MOVB" && matches!(out.last(), Some(Line::Ins(o, _)) if o == "AND")) as usize])) {
                            // far data: the value in A kept across the bank load
                            // (a bit field's mask after it)
                            let mask = if op == "MOVB" && matches!(out.last(), Some(Line::Ins(o, a)) if o == "AND" && a.starts_with("A, #")) { out.pop() } else { None };
                            // (a value just reloaded from a register: the
                            // bank before the reload)
                            let n = out.len();
                            if mask.is_none() && n >= 2 && std::env::var("NOBNKRW").is_err()
                                && matches!(&out[n - 1], Line::Ins(o, a) if o == "MOVW" && a.starts_with("A, RW"))
                                && matches!(&out[n - 2], Line::Ins(o, a) if (o == "MOVW" || o == "MOV") && a.ends_with(", A") && !a.starts_with("RW"))
                            {
                                for (k, b) in bank(&sym).into_iter().enumerate() {
                                    out.insert(n - 1 + k, b);
                                }
                                out.push(l.clone());
                                cur = Some(key);
                                continue;
                            }
                            out.extend(bank(&sym));
                            out.push(Line::Ins("SWAPW".into(), String::new()));
                            out.extend(mask);
                            cur = Some(key);
                        } else if cur.as_ref() != Some(&key) {
                            if out[at.min(out.len())..].iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains("ADB:"))) {
                                // (a bank loaded before an access through the
                                // one there: not done)
                                out.push(ins("???", &format!("bank of {} before an access through another", sym)));
                            }
                            // (the first point A was given up after the last
                            // far access, with a row's symbol added after it)
                            let at = match first_sink {
                                Some(f) if f >= start && f < at && at == saved && f >= 2 && f >= adb_floor
                                    && matches!(&out[f - 2], Line::Ins(o, a) if o == "ADDL" && a.starts_with("A, #_"))
                                    && matches!(&out[f - 1], Line::Ins(o, a) if o == "MOVL" && a.starts_with("RL"))
                                    // (not when the row is added to again
                                    // before the access)
                                    && (std::env::var("NOEARLYL").is_ok() || op != "MOVL")
                                    && (std::env::var("NOROWAGAIN").is_ok() || !match &out[f - 1] {
                                        Line::Ins(_, a) => {
                                            // (unless the element is read
                                            // there before the access)
                                            let rl = a[..3].to_string();
                                            out[f..at].iter().any(|x| matches!(x, Line::Ins(o, y) if o == "ADDL" && *y == format!("A, {}", rl)))
                                                && !out[f..].iter().any(|x| matches!(x, Line::Ins(o, y) if o.starts_with("MOV") && y.starts_with(&format!("A, @{}", rl))))
                                        }
                                        _ => false,
                                    }) => f,
                                _ => at,
                            };
                            // (a variable compared with a value read through
                            // a far pointer: its bank first, at the mark)
                            let at = match out[..at].iter().rposition(|x| matches!(x, Line::Label(_) | Line::Br(..) | Line::Raw(_)) ) {
                                Some(k) if matches!(&out[k], Line::Raw(m) if m == BANK_HERE) && !out[k..at].iter().any(|x| matches!(x, Line::Ins(_, a) if a.contains("ADB"))) => k,
                                _ => at,
                            };
                            // (far data: bank 0 as early as it can go)
                            let at = if key == "\u{0}0" && at == start && far && !self.f16 && std::env::var("NOIOHOIST").is_err() {
                                match adb0_point(&out, at, &io_syms) {
                                    Some(pt) if pt < at => {
                                        for x in [&mut start, &mut saved, &mut adb_floor, &mut reg_saved] {
                                            if *x >= pt {
                                                *x += 2;
                                            }
                                        }
                                        if let Some(f) = first_sink.as_mut() {
                                            if *f >= pt {
                                                *f += 2;
                                            }
                                        }
                                        pt
                                    }
                                    _ => at,
                                }
                            } else {
                                at
                            };
                            keep_a = true;
                            later = true;
                            for (k, b) in bank(&sym).into_iter().enumerate() {
                                out.insert(at + k, b);
                            }
                            prev_cur = cur.clone();
                            // (an element read for an operation on another
                            // bank's variable: its index kept, the symbol added
                            // after the bank)
                            let reads = rmw_mem || plain_load || args.starts_with("A, ADB:");
                            if far && reads && at >= 2 {
                                let sym_add = match &out[at - 2] {
                                    Line::Ins(o, a) if o == "ADDL" && (a.starts_with("A, #_") || a.starts_with("A, #L")) && !a.contains('+') => Some(a[3..].to_string()),
                                    _ => None,
                                };
                                let rl = match &out[at - 1] {
                                    Line::Ins(o, a) if o == "MOVL" && a.starts_with("RL") && a.ends_with(", A") => Some(a[..3].to_string()),
                                    _ => None,
                                };
                                // (not straight after a multiplication)
                                let marked = out[..at].iter().rev().take_while(|x| !matches!(x, Line::Label(_) | Line::Br(..))).any(|x| matches!(x, Line::Raw(m) if m == SYM_LATE));
                                let after_mul = at >= 3 && !marked && std::env::var("NOSYMMUL").is_err() && matches!(&out[at - 3], Line::Ins(o, a) if o == "CALLP" && a == "MULUL");
                                if let (Some(sa), Some(rl), false) = (sym_add, rl, after_mul) {
                                    let used_next = matches!(out.get(at + 2), Some(Line::Ins(o, a)) if matches!(o.as_str(), "MOV" | "MOVX" | "MOVW") && a.starts_with(&format!("A, @{}", rl)))
                                        || out[at + 2..].iter().any(|x| matches!(x, Line::Ins(o, a) if o == "ADDL" && a == &format!("A, {}", rl)));
                                    if used_next {
                                        out.remove(at - 2);
                                        let p = at + 1;
                                        out.insert(p, ins("MOVL", &format!("A, {}", sa)));
                                        out.insert(p + 1, ins("ADDL", &format!("A, {}", rl)));
                                        out.insert(p + 2, ins("MOVL", &format!("{}, A", rl)));
                                        if saved >= at {
                                            saved += 2;
                                        }
                                    }
                                }
                            }
                            if saved >= at {
                                saved += 2;
                            }
                            cur = Some(key);
                        }
                    }
                    if op == "\u{1}BANK" {
                        continue;
                    }
                    // far data: an address formed index first (sym + RLn);
                    // a store through it forgets the bank
                    if far && op == "MOVL" && (args.starts_with("A, #_") || args.starts_with("A, #L"))
                        && matches!(body.get(i + 1), Some(Line::Ins(o, a)) if o == "ADDL" && a.starts_with("A, RL"))
                    {
                        if let Some(Line::Ins(o, a)) = body.get(i + 2) {
                            if o == "MOVL" && a.starts_with("RL") && a.ends_with(", A") {
                                idx_rl |= 1 << (a.as_bytes()[2] - b'0');
                            }
                        }
                    } else if far && op == "MOVL" && args.starts_with("RL") && args.ends_with(", A") && !matches!(out.last(), Some(Line::Ins(o, a)) if o == "ADDL" && a.starts_with("A, RL")) {
                        idx_rl &= !(1 << (args.as_bytes()[2] - b'0'));
                    }
                    let st_idx = far && args.starts_with("@RL") && args.ends_with(", A") && idx_rl & (1 << (args.as_bytes()[3] - b'0')) != 0;
                    // (an I/O bit set or cleared forgets it too)
                    if op == "MOV" && args == "ADB, A" || st_idx || far && (matches!(op, "SETB" | "CLRB" | "BBS" | "BBC") && args.starts_with("I:") || op == "MOVB" && args.contains("I:") || matches!(op, "MOV" | "MOVW") && args.starts_with("I:") && args.ends_with(", A") && std::env::var("NOIOSTF").is_err()) {
                        // (far data: a store through a 32-bit pointer
                        // forgets the bank)
                        cur = None;
                    }
                    // (far data: A loaded through a far address register:
                    // what A held is dead, a bank can go before it)
                    if far && matches!(op, "MOV" | "MOVX" | "MOVW" | "MOVL") && args.starts_with("A, @RL") && out.len() > start {
                        saved = out.len();
                        keep_a = false;
                    }
                    let call = op == "CALLP" || op == "CALL";
                    // A given up: the bank can be loaded from here on
                    let sink = (op == "PUSHW" && args == "A")
                        || (far && op == "MOVSI")
                        || (op == "MOVW" && args.starts_with("RW") && (args.ends_with(", A") || far && args.contains(", ADB:")))
                        || (op == "MOVL" && args.starts_with("RL") && args.ends_with(", A"))
                        || (far && matches!(op, "MOV" | "MOVW" | "MOVL") && args.starts_with("@RW3+") && args.ends_with(", A") && (out.len() <= adb_floor + 1 && adb_floor > 0 || op == "MOVL"));
                    // (far data: code after a conditional branch loads its own)
                    let brk = br && far && op != "BRA";
                    out.push(l);
                    if call {
                        cur = None;
                        (start, saved, keep_a, later, ret_a) = (out.len(), out.len(), true, true, true);
                        first_sink = None;
                    } else if brk {
                        (start, saved, keep_a, later, ret_a) = (out.len(), out.len(), false, false, false);
                        first_sink = None;
                    } else if sink && !(far && args.starts_with("RL2,") && helper_operand(i)) {
                        // (far data: not an argument pushed, nor a helper's
                        // operand)
                        saved = out.len();
                        if op == "MOVL" && args.starts_with("RL") {
                            reg_saved = out.len();
                        }
                        if first_sink.is_none() {
                            first_sink = Some(out.len());
                        }
                        keep_a = false;
                        if !far {
                            start = out.len();
                        }
                    }
                    if args.contains("ADB:") {
                        first_sink = None;
                    }
                    continue;
                }
                _ => {}
            }
            out.push(l);
        }
        for (r, u) in regs_used.iter().enumerate() {
            if *u {
                self.use_reg(r);
            }
        }
        out.retain(|l| !matches!(l, Line::Raw(m) if m == SYM_LATE || m == BANK_HERE));
        out
    }

    /// A float (single precision) value in A, through the helpers; a double
    /// is refused for now. True if `e` was handled.
    fn float_ev(&mut self, e: &Expr) -> bool {
        let from_float = matches!(&e.kind, ExprKind::Cast(x, _) if x.ty.is_float());
        if !e.ty.is_float() && !from_float {
            return false;
        }
        let dbl = |t: &Ty| t.is_float() && t.size(&Model::default()) == 8;
        if dbl(&e.ty) || matches!(&e.kind, ExprKind::Cast(x, _) if dbl(&x.ty)) {
            self.emit("???", "double");
            return true;
        }
        match &e.kind {
            ExprKind::FConst(v) => {
                self.load_const((*v as f32).to_bits() as i64, 4, false);
                true
            }
            ExprKind::Const(k) if e.ty.is_float() => {
                self.load_const((*k as f32).to_bits() as i64, 4, false);
                true
            }
            ExprKind::Cast(x, _) => {
                if e.ty.is_float() && x.ty.is_float() {
                    self.ev(x);
                    return true;
                }
                if e.ty.is_float() {
                    // an integer to float
                    if let Some(k) = const_of(x) {
                        let v = if x.ty.is_signed() { k as f32 } else { k as u64 as f32 };
                        self.load_const(v.to_bits() as i64, 4, false);
                        return true;
                    }
                    self.ev(x);
                    let xs = x.ty.size(&self.m);
                    let h = match (xs, x.ty.is_signed() || xs == 1) {
                        (4, true) => "LTOF",
                        (4, false) => "ULTOF",
                        (_, true) => "ITOF",
                        (_, false) => "UITOF",
                    };
                    self.call_helper(h);
                    return true;
                }
                // a float to an integer
                self.ev(x);
                let es = e.ty.size(&self.m);
                let h = match (es, e.ty.is_signed() || es == 1) {
                    (4, true) => "FTOL",
                    (4, false) => "FTOUL",
                    (_, true) => "FTOI",
                    (_, false) => "FTOUI",
                };
                self.call_helper(h);
                true
            }
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div), a, b) => {
                let h = match op {
                    BinOp::Add => "FADD",
                    BinOp::Sub => "FSUB",
                    BinOp::Mul => "FMUL",
                    _ => "FDIV",
                };
                self.float_operands_c(a, b, *op == BinOp::Sub, matches!(op, BinOp::Add | BinOp::Mul));
                self.helper(h);
                let c = self.call_op();
                self.emit(c, if h == "FSUB" { "FADD" } else { h });
                true
            }
            ExprKind::Un(UnOp::Neg, a) => {
                self.ev(a);
                self.float_negate();
                true
            }
            ExprKind::Un(UnOp::Plus, a) => {
                self.ev(a);
                true
            }
            // loads, stores, calls, ?: and , move a float like a long
            ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_) | ExprKind::Call(..) | ExprKind::Assign(..)
            | ExprKind::Cond(..) | ExprKind::Comma(..) => false,
            ExprKind::IncDec(..) => false,
            _ => {
                self.emit("???", "float");
                true
            }
        }
    }

    /// a op b on longs with `a` through a pointer in memory and `b` a
    /// constant, in memory or through the same pointer: the pointer first,
    /// b into RL2, a loaded. True if done.
    fn long_ptr_operands(&mut self, a: &Expr, b: &Expr) -> bool {
        let (sa, sb) = (strip_casts(a), strip_casts(b));
        let shared = sb.ty.size(&self.m) == 4
            && matches!(sb.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
            && matches!((ptr_disp(sa), ptr_disp(sb)), (Some((p1, _)), Some((p2, _))) if same_address(p1, p2));
        if !(self.long_through_ptr(a, b) || shared && self.long_through_ptr(a, &Expr { kind: ExprKind::Const(0), ty: Ty::int(), line: 0 })) {
            return false;
        }
        let m = self.reg_address(sa).unwrap();
        if shared {
            if let (Mem::Reg(r, _), Some((_, d))) = (&m, ptr_disp(sb)) {
                self.load_mem(&Mem::Reg(*r, d), &sb.ty);
            }
        } else {
            let saved = self.rt;
            if let Mem::Reg(r, _) = m {
                self.rt = self.rt.max(next_reg(r as usize));
            }
            self.ev(b);
            self.rt = saved;
        }
        self.emit("MOVL", "RL2, A");
        self.load_mem(&m, &sa.ty);
        true
    }

    /// `y` a long through a pointer in memory, `x` a constant or in memory.
    fn long_through_ptr(&mut self, y: &Expr, x: &Expr) -> bool {
        let sy = strip_casts(y);
        sy.ty.size(&self.m) == 4
            && matches!(sy.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
            && self.mem_operand(sy).is_none()
            && ptr_disp(sy).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some())
            && (const_of(x).is_some() || self.mem_operand(strip_casts(x)).is_some())
    }

    fn call_helper(&mut self, h: &str) {
        self.helper(h);
        let c = self.call_op();
        self.emit(c, h);
    }

    /// The right operand into RL2 (negated for a subtraction), the left in A.
    fn float_operands(&mut self, a: &Expr, b: &Expr, neg_b: bool) {
        self.float_operands_c(a, b, neg_b, false)
    }

    /// As float_operands; `commutes`: the operands may be exchanged.
    fn float_operands_c(&mut self, a: &Expr, b: &Expr, neg_b: bool, commutes: bool) {
        let sa = strip_casts(a);
        let simple_b = float_const(b) || self.mem_operand(strip_casts(b)).is_some();
        let at_addr = sa.ty.size(&self.m) == 4
            && matches!(sa.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
            && self.mem_operand(sa).is_none()
            && ptr_disp(sa).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m))
            && !calls_helper(sa)
            && simple_b;
        if commutes && calls_helper(a) && simple_b && !neg_b {
            // a left operand that calls a helper: first, into RL2
            self.ev(a);
            self.emit("MOVL", "RL2, A");
            self.ev(b);
            return;
        }
        if at_addr {
            // the left operand's address first
            let m = match self.reg_address(sa) {
                Some(m) => m,
                None => match self.address_operand(sa) {
                    Mem::AtA => {
                        let r = self.to_reg();
                        Mem::Reg(r as u8, 0)
                    }
                    m => m,
                },
            };
            let saved = self.rt;
            if let Mem::Reg(r, _) = m {
                self.rt = self.rt.max(next_reg(r as usize));
            }
            self.ev(b);
            if neg_b {
                self.float_negate();
            }
            self.rt = saved;
            self.emit("MOVL", "RL2, A");
            self.load_mem(&m, &sa.ty);
            return;
        }
        if (calls_helper(a) || matches!(strip_casts(a).kind, ExprKind::Un(UnOp::Neg, _))) && self.rt == 0 {
            // a left operand that calls a helper (or is negated): first,
            // kept in RL0
            self.ev(a);
            self.use_reg(0);
            self.use_reg(1);
            if matches!(self.out.last(), Some(Line::Ins(op, args)) if op == "MOVL" && args == "A, RL0") {
                self.out.pop();
            } else {
                self.emit("MOVL", "RL0, A");
            }
            self.rt = 4;
            self.ev(b);
            if neg_b {
                self.float_negate();
            }
            self.rt = 0;
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", "A, RL0");
            return;
        }
        self.ev(b);
        if neg_b {
            self.float_negate();
        }
        self.emit("MOVL", "RL2, A");
        self.ev(a);
    }

    /// A float in A negated: its sign bit flipped.
    fn float_negate(&mut self) {
        let r = if self.rt == 0 { 0 } else { 4 };
        self.use_reg(r);
        self.use_reg(r + 1);
        self.emit("MOVL", &format!("RL{}, A", r / 2));
        self.emit("MOVW", "A, #32768");
        self.emit("XORW", &format!("RW{}, A", r + 1));
        self.emit("MOVL", &format!("A, RL{}", r / 2));
    }

    /// A float condition: FCMP / FTEST and an unsigned branch.
    fn float_cond(&mut self, e: &Expr, when: bool, target: &str) -> bool {
        match &e.kind {
            ExprKind::Bin(op, a, b) if is_cmp(*op) && (a.ty.is_float() || b.ty.is_float()) => {
                self.float_compare(*op, a, b, when, target);
                true
            }
            ExprKind::Un(UnOp::LNot, a) if a.ty.is_float() => {
                self.float_test(a);
                self.br(if when { "BEQ" } else { "BNE" }, target);
                true
            }
            _ if e.ty.is_float() => {
                self.float_test(e);
                self.br(if when { "BNE" } else { "BEQ" }, target);
                true
            }
            _ => false,
        }
    }

    fn float_test(&mut self, e: &Expr) {
        if e.ty.size(&self.m) == 8 {
            self.emit("???", "double");
            return;
        }
        self.ev(e);
        self.call_helper("FTEST");
    }

    fn float_compare(&mut self, op: BinOp, a: &Expr, b: &Expr, when: bool, target: &str) {
        if a.ty.size(&self.m) == 8 || b.ty.size(&self.m) == 8 {
            self.emit("???", "double");
            return;
        }
        let op = if when { op } else { negate(op) };
        let zero = |e: &Expr| matches!(e.kind, ExprKind::FConst(v) if v == 0.0) || const_of(e) == Some(0)
            || matches!(&e.kind, ExprKind::Cast(x, _) if const_of(x) == Some(0));
        if zero(b) {
            self.float_test(a);
        } else {
            self.float_operands(a, b, false);
            self.call_helper("FCMP");
        }
        self.br(branch_op(op, true), target);
    }

    /// A call leaves the flags unset: test the result.
    fn flags_after_call(&mut self, sz: u32) {
        // (optimized: a value left in A, the line markers between)
        let skip = if self.level() >= 1 { self.out.iter().rev().take_while(|l| matches!(l, Line::Dbg(_))).count() } else { 0 };
        let mut n = self.out.len() - skip;
        // (a byte kept in A tested as it is: not extended)
        if self.level() >= 1 && n > 0 && matches!(self.out.get(n - 1), Some(Line::Ins(op, a)) if (op == "ZEXT" || op == "EXT") && a.is_empty()) && self.ina_ext == self.out.len() {
            self.out.remove(n - 1);
            n -= 1;
            while n > 0 && matches!(self.out.get(n - 1), Some(Line::Dbg(_))) {
                n -= 1;
            }
        }
        let after_call = |l: Option<&Line>| matches!(l, Some(Line::Ins(op, _)) if op == "CALLP" || op == "CALL");
        // (past constant stores to memory: A and its flags as the call left them)
        if std::env::var("NOZTK").is_err() {
            let mut m = n;
            while m > 0 && (matches!(self.out.get(m - 1), Some(Line::Dbg(_))) || matches!(self.out.get(m - 1), Some(Line::Ins(op, a)) if op == "MOV" && a.contains(", #") && !a.starts_with("A,") && !a.starts_with("R"))) {
                m -= 1;
            }
            if m < n && m >= 2 && matches!(self.out.get(m - 1), Some(Line::Ins(op, a)) if op == "POPW" && a == "AH") && after_call(self.out.get(m - 2)) {
                n = m;
            }
        }
        let last = if n > 0 { self.out.get(n - 1) } else { None };
        let popped = matches!(last, Some(Line::Ins(op, a)) if (op == "POPW" && a == "AH") || op == "ADDSP")
            && n >= 2
            && after_call(self.out.get(n - 2));
        let stepped = std::env::var("NOINCFL").is_err() && matches!(last, Some(Line::Ins(op, a)) if matches!(op.as_str(), "INC" | "DEC" | "INCW" | "DECW") && a != "A");
        if popped || after_call(last) || stepped {
            {
                if sz == 4 {
                    self.emit("ORW", "A");
                } else {
                    self.emit("NEGW", "A");
                }
            }
        }
    }

    fn compare(&mut self, op: BinOp, a: &Expr, b: &Expr, when: bool, target: &str) {
        if a.ty.is_float() || b.ty.is_float() {
            self.float_compare(op, a, b, when, target);
            return;
        }
        // (far data: a variable compared with a helper-indexed element:
        // the element's symbol added after the variable's bank, marked for
        // set_banks)
        if self.m.far_data && calls_helper(b) && !calls_helper(a) && std::env::var("NOSYMLATE").is_err()
            && matches!(self.mem_operand(strip_casts(a)), Some(Mem::Sym(_, _, Space::Far)))
        {
            self.out.push(Line::Raw(SYM_LATE.into()));
        }
        if self.m.far_data && std::env::var("NOBANKHERE").is_err() && strip_casts(b).ty.size(&self.m) <= 2
            && matches!(self.mem_operand(strip_casts(a)), Some(Mem::Sym(_, _, Space::Far)))
            && matches!(ptr_disp(strip_casts(b)), Some((p, _)) if p.ty.is_far_ptr(&self.m) && self.mem_operand(p).is_some())
            && !matches!(strip_casts(b).kind, ExprKind::Member(_, _, _, Some(_)))
        {
            self.out.push(Line::Raw(BANK_HERE.into()));
        }
        // (a variable stepped after its value is compared: a label taken;
        // late, only in a loop's bottom test)
        if std::env::var("NOPDCMP").is_err() && self.level() >= 1 && (!self.in_late || std::env::var("NOLATEPD").is_err() && self.pd_loop) && !(self.pd_loop && a.ty.is_signed() && !self.in_late) && !matches!(op, BinOp::Eq | BinOp::Ne) && const_of(strip_casts(b)) == Some(0) && [a, b].iter().any(|x| matches!(strip_casts(x).kind, ExprKind::IncDec(_, false, _))) {
            self.label_n += 1;
        }
        let ty = &a.ty;
        let sz = ty.size(&self.m);
        let mut uns = !ty.is_signed() || ty.is_ptr();
        // the condition to branch on
        let op = if when { op } else { negate(op) };
        // (optimized: both read where they are, through a register's
        // index: loaded in turn)
        let direct = |g: &mut Self, x: &Expr| {
            let x = strip_casts(x);
            if x.ty.size(&g.m) != 1 {
                return false;
            }
            let ExprKind::Deref(p) = &x.kind else { return false };
            let ExprKind::Bin(BinOp::Add, u, v) = &p.kind else { return false };
            let glob = |e: &Expr| matches!(&e.kind, ExprKind::Addr(y) if matches!(&y.kind, ExprKind::Var(w) if { let w = w.borrow(); (w.global || matches!(w.storage, Storage::Extern | Storage::Static)) && w.ty.q & Q_FAR == 0 }));
            let (base, idx) = if glob(u) { (u, v) } else if glob(v) { (v, u) } else { return false };
            let _ = base;
            matches!(&strip_casts(idx).kind, ExprKind::Var(_)) && matches!(g.mem_operand(strip_casts(idx)), Some(Mem::Rv(_)))
        };
        if self.level() >= 1 && sz <= 2 && std::env::var("NOCMPIX").is_err() && direct(self, a) && direct(self, b) {
            if std::env::var("DBGCMPIX").is_ok() { eprintln!("cmpix"); }
            self.ev(a);
            self.ev(b);
            self.emit("CMPW", "A");
            self.br(branch_op(op, uns), target);
            return;
        }
        // optimized: a local (in a register, or in A) compared with a
        // file-level word: the local in A, against the word
        if self.level() >= 1 && sz == 2 && std::env::var("NOCMPAV").is_err() && strip_casts(b).ty.size(&self.m) == 2 && strip_casts(a).ty.size(&self.m) == 2 {
            for (x, y, o) in [(a, b, op)] {
                let Some(ym @ Mem::Sym(..)) = self.mem_operand(strip_casts(y)) else { continue };
                if !matches!(strip_casts(y).kind, ExprKind::Var(_)) {
                    continue;
                }
                let xm = if matches!(strip_casts(x).kind, ExprKind::Var(_)) { self.mem_operand(strip_casts(x)) } else { None };
                if matches!(xm, Some(Mem::Rv(_)) | Some(Mem::InA)) {
                    self.ev(x);
                    self.emit("CMPW", &format!("A, {}", ym.fmt()));
                    self.br(branch_op(o, uns), target);
                    return;
                }
            }
        }
        if self.level() >= 1 && sz == 2 && !self.value_cmp {
            // optimized: two unsigned bytes compared as such; a local in a
            // register is the instruction's operand
            let ubyte = |e: &Expr| matches!(&e.kind, ExprKind::Cast(x, _) if x.ty.size(&Model::default()) == 1 && !x.ty.is_signed()) && const_of(e).is_none();
            if ubyte(a) && ubyte(b) {
                uns = true;
            }
            let rv = |g: &mut Self, e: &Expr| -> Option<Mem> {
                let s = strip_casts(e);
                if matches!(s.kind, ExprKind::Var(_)) && s.ty.size(&g.m) <= 2 { g.mem_operand(s).filter(|m| matches!(m, Mem::Rv(_))) } else { None }
            };
            // a local whose value A still holds (just stored, or left in A)
            // compared with a word in memory: A against it
            if std::env::var("NOCMPA").is_err() && strip_casts(b).ty.size(&self.m) == 2 && strip_casts(a).ty.size(&self.m) == 2 {
                if let Some(bm @ Mem::Sym(..)) = self.mem_operand(strip_casts(b)) {
                    let am = if matches!(strip_casts(a).kind, ExprKind::Var(_)) { self.mem_operand(strip_casts(a)) } else { None };
                    let held = match &am {
                        Some(m @ Mem::Rv(_)) => {
                            let st = format!("{}, A", m.fmt());
                            matches!(self.out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, x)) if o == "MOVW" && *x == st) || std::env::var("NOCMPRV2").is_err()
                        }
                        Some(Mem::InA) => true,
                        // (or in a register: loaded)
                        Some(Mem::Rv(_)) => std::env::var("NOCMPRV").is_err(),
                        _ => false,
                    };
                    if held {
                        if !matches!(am, Some(Mem::Rv(_))) || std::env::var("NOCMPRV").is_err() {
                            self.ev(a);
                        }
                        self.emit("CMPW", &format!("A, {}", bm.fmt()));
                        self.br(branch_op(op, uns), target);
                        return;
                    }
                }
            }
            if const_of(b).is_none() {
                // (two locals in registers: the first in A, as written)
                if std::env::var("NORVRV").is_err() && rv(self, a).is_some() {
                    if let Some(m) = rv(self, b) {
                        self.ev(a);
                        self.emit("CMPW", &format!("A, {}", m.fmt()));
                        self.br(branch_op(op, uns), target);
                        return;
                    }
                }
                // (a word through a converted pointer: its address in a
                // register, the local compared with it there)
                if std::env::var("NOCMPADDR").is_err() && strip_casts(b).ty.size(&self.m) == 2 && !has_call(b) && matches!(&strip_casts(b).kind, ExprKind::Deref(p) if !p.ty.is_far_ptr(&self.m) && matches!(&strip_casts(p).kind, ExprKind::Bin(BinOp::Add, x, _) if { let mut y: &Expr = x; while let ExprKind::Cast(z, _) = &y.kind { y = z; } let y = match &y.kind { ExprKind::Addr(z) => &**z, _ => y }; matches!(&y.kind, ExprKind::Var(w) if w.borrow().global && w.borrow().ty.is_array() && w.borrow().ty.pointee().map_or(false, |t| t.size(&Model::default()) == 1)) })) {
                    if let (Some(m), ExprKind::Deref(p)) = (rv(self, a), &strip_casts(b).kind) {
                        self.ev(p);
                        let r = self.to_reg();
                        self.emit("MOVW", &format!("A, {}", m.fmt()));
                        self.emit("CMPW", &format!("A, @RW{}", r));
                        self.br(branch_op(op, uns), target);
                        return;
                    }
                }
                if let Some(m) = rv(self, a) {
                    self.ev(b);
                    self.emit("CMPW", &format!("A, {}", m.fmt()));
                    self.br(branch_op(swap(op), uns), target);
                    return;
                }
                // (or an element of a far table: read, then against the register;
                // a member of one too (NOFELMEM))
                let far_el = |g: &Self, x: &Expr| std::env::var("NOCMPFE").is_err() && !has_call(x) && (matches!(strip_casts(x).kind, ExprKind::Deref(_)) || std::env::var("NOFELMEM").is_err() && matches!(strip_casts(x).kind, ExprKind::Member(_, _, _, None))) && g.m.far_data == false && strip_casts(x).ty.size(&g.m) == 1 && {
                    let mut far = false;
                    crate::ast::walk_expr(x, &mut |y| far |= y.ty.is_far_ptr(&g.m));
                    far
                };
                // (or an element indexed by a register: read, then against it)
                let ix_el = std::env::var("NOCMPIX").is_err() && !has_call(a) && match self.sym_offset(strip_casts(a)) {
                    Some((_, o, _)) => matches!(strip_casts(o).kind, ExprKind::Var(_)) && matches!(self.mem_operand(strip_casts(o)), Some(Mem::Rv(_))),
                    None => false,
                };
                // (or one indexed by a sum of registers and constants)
                // (or one indexed by a sum of registers and constants)
                let ix_el2 = !ix_el && std::env::var("NOCMPIX2").is_err() && !has_call(a) && match &strip_casts(a).kind {
                    ExprKind::Deref(x) => {
                        fn leaves<'e>(e: &'e Expr, v: &mut Vec<&'e Expr>) {
                            match &strip_casts(e).kind { ExprKind::Bin(BinOp::Add, p, q) => { leaves(p, v); leaves(q, v); } _ => v.push(strip_casts(e)) }
                        }
                        let mut v = vec![];
                        leaves(x, &mut v);
                        let syms = v.iter().filter(|y| matches!(&y.kind, ExprKind::Addr(z) if matches!(&z.kind, ExprKind::Var(w) if w.borrow().global))).count();
                        let regs = v.iter().filter(|y| matches!(y.kind, ExprKind::Var(_)) && matches!(self.mem_operand(y), Some(Mem::Rv(_)))).count();
                        let consts = v.iter().filter(|y| matches!(y.kind, ExprKind::Const(_))).count();
                        syms == 1 && regs >= 2 && syms + regs + consts == v.len()
                    }
                    _ => false,
                };
                if let Some(m) = rv(self, b).filter(|_| self.is_simple(a) || far_el(self, a) || ix_el || ix_el2) {
                    self.ev(a);
                    self.emit("CMPW", &format!("A, {}", m.fmt()));
                    self.br(branch_op(op, uns), target);
                    return;
                }
                // (-O 1: a plain value against a far table's element: the
                // value kept in a register first)
                if std::env::var("NOFARCMPL").is_err() && self.level() >= 1 && self.is_simple(a) && rv(self, a).is_none() && const_of(a).is_none() && far_el(self, b) {
                    self.ev(a);
                    let r = self.to_reg();
                    self.bump(1);
                    self.ev(b);
                    self.unbump(1);
                    self.emit("CMPW", &format!("A, RW{}", r));
                    self.br(branch_op(swap(op), uns), target);
                    return;
                }
                if ubyte(a) && ubyte(b) && self.is_simple(b) && !has_call(a) {
                    self.ev(a);
                    self.ev(b);
                    self.emit("CMPW", "A");
                    self.br(branch_op(op, uns), target);
                    return;
                }
            }
        }
        if sz == 4 && const_of(b) == Some(0) && (op == BinOp::Eq || op == BinOp::Ne) {
            self.ev(a);
            if self.value_cmp {
                self.emit("CMPL", "A, #0");
            } else if matches!(&strip_casts(a).kind, ExprKind::Bin(BinOp::And, _, k) if const_of(k).is_some())
                || matches!(&strip_casts(a).kind, ExprKind::Member(_, _, _, Some(_)))
            {
                // a long mask is done word by word: the flags from both words
                self.emit("ORW", "A");
            } else {
                self.flags_after_call(4);
            }
            self.br(branch_op(op, uns), target);
            return;
        }
        if sz == 4 {
            // long: const/simple on the left, memory operand in the instruction
            if let Some(mb) = self.mem_operand(b) {
                self.ev(a);
                self.emit("CMPL", &format!("A, {}", mb.fmt()));
                self.br(branch_op(op, uns), target);
                return;
            }
            if self.mem_operand(b).is_none() && ptr_disp(b).map_or(false, |(pb, _)| self.mem_operand(pb).is_some()) && !matches!(strip_casts(b).kind, ExprKind::Member(_, _, _, Some(_))) {
                // through a pointer: the other value first, then the pointer
                let n0 = self.out.len();
                self.ev(a);
                if let Some(mb) = self.reg_address(b) {
                    self.emit("CMPL", &format!("A, {}", mb.fmt()));
                    self.br(branch_op(op, uns), target);
                    return;
                }
                // (not so: taken back)
                if std::env::var("NOCMPLBACK").is_err() {
                    self.out.truncate(n0);
                }
            }
            if self.mem_operand(b).is_none() && self.is_simple(a) && ptr_disp(b).is_some() && !matches!(strip_casts(b).kind, ExprKind::Member(_, _, _, Some(_))) {
                // a computed pointer: its address first
                if let Some(mb) = self.reg_address(b) {
                    self.bump(1);
                    self.ev(a);
                    self.unbump(1);
                    self.emit("CMPL", &format!("A, {}", mb.fmt()));
                    self.br(branch_op(op, uns), target);
                    return;
                }
            }
            // a far element at a computed address: the address (bank in ADB)
            // after a computed left side, before a left side in memory
            let far_deref = match &strip_casts(b).kind {
                ExprKind::Deref(p) => Some((&**p, 0)),
                ExprKind::Member(x, _, off, None) => match &x.kind {
                    ExprKind::Deref(p) => Some((&**p, *off as i32)),
                    _ => None,
                },
                _ => None,
            };
            if let Some((p, moff)) = far_deref {
                if p.ty.is_far_ptr(&self.m) && self.mem_operand(strip_casts(b)).is_none() && const_of(a).is_none() {
                    let (base, d) = split_disp(p);
                    let d = d + moff;
                    let am = self.mem_operand(strip_casts(a)).filter(|_| strip_casts(a).ty.size(&self.m) == 4);
                    let held = if am.is_none() {
                        self.ev(a);
                        let r = self.rt;
                        self.use_reg(r);
                        self.use_reg(next_reg(r));
                        self.emit("MOVL", &format!("RL{}, A", r / 2));
                        self.bump(2);
                        Some(r)
                    } else {
                        None
                    };
                    self.ev(base);
                    let ra = self.rt;
                    self.use_reg(ra);
                    self.emit("MOVW", &format!("RW{}, A", ra));
                    self.emit0("SWAPW");
                    self.emit("MOV", "ADB, A");
                    match held {
                        Some(r) => {
                            self.unbump(2);
                            self.emit("MOVL", &format!("A, RL{}", r / 2));
                        }
                        None => self.emit("MOVL", &format!("A, {}", am.unwrap().fmt())),
                    }
                    self.emit("CMPL", &format!("A, {}", Mem::Adb(ra as u8, d).fmt()));
                    self.br(branch_op(op, uns), target);
                    return;
                }
            }
            // a constant beyond 16 bits: in the instruction
            let wide = const_of(b).map_or(false, |k| !(-32768..=65535).contains(&(k as i32 as i64)));
            if let Some(mb) = self.mem_operand(a).filter(|m| !wide && !(std::env::var("NOCMPLRV").is_err() && matches!(m, Mem::RvL(_)) && const_of(b).is_some())) {
                self.ev(b);
                self.emit("CMPL", &format!("A, {}", mb.fmt()));
                self.br(branch_op(swap(op), uns), target);
                return;
            }
            if let Some(k) = const_of(b) {
                self.ev(a);
                self.emit("CMPL", &format!("A, #{}", k as i32));
                self.br(branch_op(op, uns), target);
                return;
            }
            // far data: a widened word through a far pointer in memory
            // against a value using R0: the pointer in RL0, the value in
            // RL2, then the word
            if self.m.far_data && self.rt == 0 && needs_r0(b) && !has_call(b) && std::env::var("NOFARW0").is_err() {
                if let ExprKind::Cast(inner, _) = &a.kind {
                    let isz = inner.ty.size(&self.m);
                    if isz == 2 {
                        if let Some((pb, pd)) = ptr_disp(strip_casts(inner)).filter(|(_, d)| (0..=127).contains(d)) {
                            if let Some(pm) = self.mem_operand(pb).filter(|_| pb.ty.is_far_ptr(&self.m)) {
                                self.emit("MOVL", &format!("A, {}", pm.fmt()));
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.rt = 4;
                                self.ev(b);
                                self.rt = 0;
                                self.use_reg(4);
                                self.use_reg(5);
                                self.emit("MOVL", "RL2, A");
                                self.load_mem(&Mem::RegL(0, pd), &inner.ty);
                                self.emit0(if inner.ty.is_signed() { "EXTW" } else { "ZEXTW" });
                                self.emit("CMPL", "A, RL2");
                                self.br(branch_op(op, uns), target);
                                return;
                            }
                        }
                    }
                }
            }
            // (the right using R0, the left not: the right first, in RL2)
            if std::env::var("NOLCMPR0").is_err() && self.level() >= 1 && self.rt == 0 && needs_r0(b) && !needs_r0(a) && !has_call(a) && !has_call(b) && !self.value_cmp {
                self.ev(b);
                self.use_reg(4);
                self.use_reg(5);
                self.emit("MOVL", "RL2, A");
                self.ev(a);
                self.emit("CMPL", "A, RL2");
                self.br(branch_op(op, uns), target);
                return;
            }
            // both computed: the first kept in a long register
            self.ev(a);
            let r = self.rt;
            self.use_reg(r);
            self.use_reg(r + 1);
            self.emit("MOVL", &format!("RL{}, A", r / 2));
            self.bump(2);
            self.ev(b);
            self.unbump(2);
            if self.value_cmp {
                self.emit("MOVL", "RL2, A");
                self.emit("MOVL", &format!("A, RL{}", r / 2));
                self.emit("CMPL", "A, RL2");
                self.br(branch_op(op, uns), target);
            } else {
                self.emit("CMPL", &format!("A, RL{}", r / 2));
                self.br(branch_op(swap(op), uns), target);
            }
            return;
        }
        // a far element whose index calls a helper: the index first (RL0),
        // the other side in RW4, then the element
        if sz <= 2 && self.rt == 0 && const_of(a).is_none() {
            if let Some((sym, idx, d)) = far_indexed(strip_casts(b), &self.m) {
                let a_pow2 = self.m.far_data && matches!(far_indexed(strip_casts(a), &self.m), Some((_, ia, _)) if !has_call(ia)
                    && matches!(&strip_casts(ia).kind, ExprKind::Bin(BinOp::Mul, _, c) if matches!(const_of(c), Some(k) if k > 0 && k & (k - 1) == 0)));
                if calls_helper(idx) && !calls_helper(a) && !self.is_simple(a) && !a_pow2 {
                    self.ev(idx);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.rt = 4;
                    self.ev(a);
                    self.use_reg(4);
                    self.emit("MOVW", "RW4, A");
                    self.rt = 0;
                    self.emit("MOVL", &format!("A, #{}", sym));
                    self.emit("ADDL", "A, RL0");
                    let bt = strip_casts(b).ty.clone();
                    self.far_read(d, &bt);
                    self.emit("CMPW", "A, RW4");
                    self.br(branch_op(swap(op), uns), target);
                    return;
                }
            }
        }
        // compare with a constant
        if let Some(k) = const_of(b) {
            let (inner, byte) = byte_source(a);
            let byte = byte && !matches!(&inner.kind, ExprKind::Assign(None, _, r) if !self.is_simple(r) || std::env::var("NOASNVAR").is_err() && !matches!(strip_casts(r).kind, ExprKind::Var(_))) && !matches!(&inner.kind, ExprKind::Assign(Some(_), ..) | ExprKind::IncDec(..));
            // (a byte local in a register: a word)
            let byte = byte && !(matches!(inner.kind, ExprKind::Var(_)) && matches!(self.mem_operand(inner), Some(Mem::Rv(_))));
            if k == 0 && (op == BinOp::Eq || op == BinOp::Ne) && !self.value_cmp {
                let sa = strip_casts(a);
                if let ExprKind::Member(_, _, _, Some(_)) = &sa.kind {
                    // field test: branch when nonzero == (op is Ne)
                    self.cond(sa, op == BinOp::Ne, target);
                    return;
                }
                self.ev(a);
                self.flags_after_call(sz);
                self.br(branch_op(op, uns), target);
                return;
            }
            if !(0..=15).contains(&k) {
                let call = matches!(inner.kind, ExprKind::Call(..));
                // (a constant the byte's type can hold)
                let fits = if inner.ty.is_signed() { (-128..=127).contains(&k) } else { (0..=255).contains(&k) };
                if !call && byte && fits {
                    match &inner.kind {
                        // an explicit byte re-typing: read as the cast type
                        ExprKind::Cast(x, false) if x.ty.size(&self.m) == 1 && self.mem_operand(x).is_some() => {
                            let m = self.mem_operand(x).unwrap();
                            self.load_mem(&m, &inner.ty);
                        }
                        _ => self.ev(inner),
                    }
                    // a negative constant shown signed
                    let kb = if k < 0 { k.to_string() } else { (k as u8).to_string() };
                    let iuns = !inner.ty.is_signed();
                    // (F2MC-16F: a byte read by MOVP compared as a word)
                    if matches!(self.out.last(), Some(Line::Ins(o, _)) if o.starts_with("MOVP")) {
                        self.emit("CMPW", &format!("A, #{}", kb));
                        self.br(branch_op(op, iuns), target);
                        return;
                    }
                    if op == BinOp::Eq || op == BinOp::Ne {
                        let cop = if op == BinOp::Ne { "CBEQ" } else { "CBNE" };
                        let _ = cop;
                        let o = if op == BinOp::Eq { "CBNE" } else { "CBEQ" };
                        // branch when equal: CBNE skips... emit as compare-branch
                        if op == BinOp::Eq {
                            self.emit("CMP", &format!("A, #{}", kb));
                            self.br("BEQ", target);
                        } else if self.value_cmp {
                            self.emit("CMP", &format!("A, #{}", kb));
                            self.br("BNE", target);
                        } else {
                            self.out.push(Line::Br("CBNE".into(), format!("A, #{}, ", kb), target.into()));
                        }
                        let _ = o;
                        return;
                    }
                    self.emit("CMP", &format!("A, #{}", kb));
                    self.br(branch_op(op, iuns), target);
                    return;
                }
                self.ev(a);
                if op == BinOp::Ne && !self.value_cmp {
                    let kk = if a.ty.is_signed() { k as i16 as i64 } else { k as u16 as i64 };
                    self.out.push(Line::Br("CWBNE".into(), format!("A, #{}, ", kk), target.into()));
                    return;
                }
                let kk = if a.ty.is_signed() { k as i16 as i64 } else { k as u16 as i64 };
                self.emit("CMPW", &format!("A, #{}", kk));
                self.br(branch_op(op, uns), target);
                return;
            }
        }
        if let Some((ma, mb, ta, tb)) = self.far_pair(a, b, false) {
            // two far elements: the second loaded first
            self.load_mem(&mb, &tb);
            if self.value_cmp {
                self.emit("MOVW", "RW4, A");
                self.load_mem(&ma, &ta);
                self.emit("CMPW", "A, RW4");
                self.br(branch_op(op, uns), target);
            } else {
                self.load_mem(&ma, &ta);
                self.emit("CMPW", "A");
                self.br(branch_op(swap(op), uns), target);
            }
            return;
        }
        let word = |g: &Self, e: &Expr| e.ty.size(&g.m) == 2;
        if let Some(ma) = self.ptr_first(a, b) {
            let sa = strip_casts(a).ty.clone();
            self.bump(1);
            self.ev(b);
            self.unbump(1);
            self.load_mem(&ma, &sa);
            self.emit("CMPW", "A");
            self.br(branch_op(swap(op), uns), target);
            return;
        }
        if self.m.far_data && !self.f16 && self.rt == 0 {
            // far data: two far elements with scaled indices: both
            // addresses, then the right one and the left one
            let (sa, sb) = (strip_casts(a), strip_casts(b));
            let scaled = |i: &Expr| matches!(&strip_casts(i).kind, ExprKind::Bin(BinOp::Mul | BinOp::Shl, _, k) if const_of(k).is_some());
            if let (Some((ya, ia, da)), Some((yb, ib, db))) = (far_indexed(sa, &self.m), far_indexed(sb, &self.m)) {
                let pow2 = match &strip_casts(ia).kind {
                    ExprKind::Bin(BinOp::Mul, x, c) if matches!(const_of(c), Some(k) if k > 0 && k & (k - 1) == 0) => Some((x.as_ref(), const_of(c).unwrap().trailing_zeros())),
                    _ => None,
                };
                if let Some((x, sh)) = pow2.filter(|_| calls_helper(ib) && !has_call(ia) && !has_call(ib) && sa.ty.size(&self.m) <= 2 && sb.ty.size(&self.m) <= 2) {
                    // (the right index through a helper: the left index
                    // unscaled first)
                    self.ev(x);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.ev(ib);
                    self.use_reg(6);
                    self.use_reg(7);
                    self.emit("MOVL", "RL3, A");
                    self.emit("MOVL", "A, RL0");
                    self.emit("MOV", &format!("R0, #{}", sh));
                    self.emit("LSLL", "A, R0");
                    self.emit("ADDL", &format!("A, #{}", ya));
                    self.emit("MOVL", "RL0, A");
                    self.emit("MOVL", &format!("A, #{}", yb));
                    self.emit("ADDL", "A, RL3");
                    self.use_reg(4);
                    self.use_reg(5);
                    self.emit("MOVL", "RL2, A");
                    self.load_mem(&Mem::RegL(2, db), &sb.ty);
                    self.load_mem(&Mem::RegL(0, da), &sa.ty);
                    self.emit("CMPW", "A");
                    self.br(branch_op(swap(op), uns), target);
                    return;
                }
                if scaled(ia) && scaled(ib) && !has_call(ia) && !has_call(ib) && sa.ty.size(&self.m) == 1 && sb.ty.size(&self.m) == 1 {
                    self.ev(ia);
                    self.emit("ADDL", &format!("A, #{}", ya));
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.rt = 4;
                    self.ev(ib);
                    self.rt = 0;
                    self.emit("ADDL", &format!("A, #{}", yb));
                    self.use_reg(4);
                    self.use_reg(5);
                    self.emit("MOVL", "RL2, A");
                    self.load_mem(&Mem::RegL(2, db), &sb.ty);
                    self.load_mem(&Mem::RegL(0, da), &sa.ty);
                    self.emit("CMPW", "A");
                    self.br(branch_op(swap(op), uns), target);
                    return;
                }
            }
        }
        // (far data: a word at a pointer itself: read and kept first)
        let far_word0 = self.m.far_data && std::env::var("NOFARW0PP").is_err() && strip_casts(a).ty.size(&self.m) == 2
            && matches!(ptr_disp(strip_casts(a)), Some((p, 0)) if p.ty.is_far_ptr(&self.m));
        if let Some((ma, mb)) = if far_word0 { None } else { self.ptr_pair(a, b) } {
            // both through pointers: the pointers first
            let (sa, sb) = (strip_casts(a), strip_casts(b));
            if sa.ty.size(&self.m) == 2 && sb.ty.size(&self.m) == 2 {
                self.load_mem(&ma, &sa.ty);
                self.emit("CMPW", &format!("A, {}", mb.fmt()));
                self.br(branch_op(op, uns), target);
            } else {
                self.load_mem(&mb, &sb.ty);
                self.load_mem(&ma, &sa.ty);
                self.emit("CMPW", "A");
                self.br(branch_op(swap(op), uns), target);
            }
            return;
        }
        // (far data: the other side read through a far global pointer: the
        // variable kept in a register first, below)
        let via_gptr = self.m.far_data && std::env::var("NOFARAG").is_err() && matches!(self.mem_operand(strip_casts(a)), Some(Mem::Sym(_, _, Space::Far))) && {
            let mut g = false;
            crate::ast::walk_expr(b, &mut |x| {
                if let ExprKind::Deref(p) = &x.kind {
                    g |= matches!(&strip_casts(split_disp(p).0).kind, ExprKind::Var(v) if v.borrow().global);
                }
            });
            g
        };
        if word(self, b) && self.is_simple(a) && self.mem_operand(b).is_none() && ptr_disp(b).is_some() && !via_gptr {
            // the other operand's address in a register first
            if let Some(m) = self.reg_address(b) {
                self.ev(a);
                self.emit("CMPW", &format!("A, {}", m.fmt()));
                self.br(branch_op(op, uns), target);
                return;
            }
        }
        if word(self, b) {
            if let Some(m) = self.mem_operand(b) {
                self.ev(a);
                self.emit("CMPW", &format!("A, {}", m.fmt()));
                self.br(branch_op(op, uns), target);
                return;
            }
        }
        if word(self, a) && const_of(b).is_none() && !self.value_cmp && !via_gptr {
            if let Some(m) = self.mem_operand(a) {
                self.ev(b);
                self.emit("CMPW", &format!("A, {}", m.fmt()));
                self.br(branch_op(swap(op), uns), target);
                return;
            }
        }
        if word(self, b) && matches!(b.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) && self.is_simple(a) && !via_gptr {
            let m = self.read_operand(b);
            if let Mem::RegL(0xff, d) = m {
                self.far_read(d, &b.ty);
                self.ev(a);
                self.emit("CMPW", "A");
                self.br(branch_op(op, uns), target);
                return;
            }
            if !matches!(m, Mem::AtA) {
                self.ev(a);
                self.emit("CMPW", &format!("A, {}", m.fmt()));
                self.br(branch_op(op, uns), target);
                return;
            }
            self.ev(a);
            self.emit("CMPW", "A");
            self.br(branch_op(swap(op), uns), target);
            return;
        }
        if const_of(b).is_some() {
            self.ev(a);
            self.ev(b);
            self.emit("CMPW", "A");
            self.br(branch_op(op, uns), target);
            return;
        }
        if !self.is_simple(a) && self.is_simple(b) {
            let sa = strip_casts(a);
            if matches!(sa.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) {
                // the operand's address first, then the other value, then the load
                let m = self.read_operand(sa);
                if matches!(m, Mem::AtA | Mem::RegL(0xff, _)) {
                    // a computed address: the load at once
                    self.read_mem(&m, &sa.ty);
                    self.ev(b);
                    self.emit("CMPW", "A");
                    self.br(branch_op(op, uns), target);
                    return;
                }
                self.ev(b);
                self.load_mem(&m, &sa.ty);
                self.emit("CMPW", "A");
                self.br(branch_op(swap(op), uns), target);
                return;
            }
            self.ev(a);
            self.ev(b);
            self.emit("CMPW", "A");
            self.br(branch_op(op, uns), target);
            return;
        }
        let far_a = self.m.far_data && !self.value_cmp && matches!(self.mem_operand(strip_casts(a)), Some(Mem::Sym(_, _, Space::Far))) && !self.is_simple(b) && !locals_only(b) && !has_call(b) && {
            // (a dereference only of a far global pointer)
            let mut d = false;
            crate::ast::walk_expr(b, &mut |x| {
                if let ExprKind::Deref(p) = &x.kind {
                    let g = std::env::var("NOFARAG").is_err() && matches!(&strip_casts(split_disp(p).0).kind, ExprKind::Var(v) if v.borrow().global);
                    d |= !g;
                }
            });
            !d
        };
        // far data: p[i] against a byte of a helper-indexed row and
        // column: i (RL0), the row (RL3) and the column's element (RL2),
        // p added to i, then the rest
        {
            let (sa, sb) = (strip_casts(a), strip_casts(b));
            if self.m.far_data && self.rt == 0 && !self.value_cmp && sa.ty.size(&self.m) == 1 && sb.ty.size(&self.m) == 1 && std::env::var("NOHHCMP").is_err() {
                if let (ExprKind::Deref(ap), Some((bb, bd))) = (&sa.kind, ptr_disp(sb).filter(|_| !matches!(sb.kind, ExprKind::Member(_, _, _, Some(_))))) {
                    if let ExprKind::Bin(BinOp::Add, pp, ii) = &ap.kind {
                        if let (Some(pm), Some(h)) = (self.mem_operand(pp).filter(|_| pp.ty.is_far_ptr(&self.m)), self.hh_parts(bb)) {
                            if const_of(ii).is_none() && !has_call(ii) && !calls_helper(ii) {
                                self.ev(ii);
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.rt = 4;
                                self.hh_emit(&h, 3, &mut |g| {
                                    let rt = std::mem::replace(&mut g.rt, 0);
                                    g.emit("MOVL", &format!("A, {}", pm.fmt()));
                                    g.emit("ADDL", "A, RL0");
                                    g.emit("MOVL", "RL0, A");
                                    g.rt = rt;
                                });
                                self.rt = 0;
                                self.emit("MOVL", "RL2, A");
                                self.load_mem(&Mem::RegL(2, bd), &sb.ty);
                                self.load_mem(&Mem::RegL(0, 0), &sa.ty);
                                self.emit("CMPW", "A");
                                self.br(branch_op(swap(op), uns), target);
                                return;
                            }
                        }
                    }
                }
            }
        }
        // far data: two bytes at computed far addresses: the addresses
        // (RL0, RL2), then the right one's byte, then the left one's
        {
            let (sa, sb) = (strip_casts(a), strip_casts(b));
            let fd = |g: &mut Self, x: &Expr| x.ty.size(&g.m) == 1 && matches!(x.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) && ptr_disp(x).map_or(false, |(p, _)| p.ty.is_far_ptr(&g.m)) && g.mem_operand(x).is_none() && !has_call(x);
            if self.m.far_data && self.rt == 0 && !self.value_cmp && fd(self, sa) && fd(self, sb) && std::env::var("NOFARBB").is_err() {
                let ma = self.read_operand(sa);
                if matches!(ma, Mem::RegL(0, _)) {
                    self.rt = 4;
                    let mb = self.read_operand(sb);
                    self.rt = 0;
                    if matches!(mb, Mem::RegL(2, _)) {
                        self.load_mem(&mb, &sb.ty);
                        self.load_mem(&ma, &sa.ty);
                        self.emit("CMPW", "A");
                        self.br(branch_op(swap(op), uns), target);
                        return;
                    }
                    self.emit("???", "far byte pair");
                    return;
                }
                self.emit("???", "far byte pair (left)");
                return;
            }
        }
        if !self.is_simple(a) && !self.is_simple(b) || far_a {
            // both computed: the first kept in a register
            // (far data: a far variable against a computed value too)
            let r = match self.mem_operand(strip_casts(a)) {
                Some(m @ Mem::Sym(_, _, Space::Far)) if via_gptr && strip_casts(a).ty.size(&self.m) == 2 => {
                    let r = self.rt;
                    self.use_reg(r);
                    self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                    r
                }
                _ => {
                    self.ev(a);
                    self.to_reg()
                }
            };
            self.bump(1);
            self.ev(b);
            self.unbump(1);
            // (the right side set into a register: the left read back and
            // compared with it)
            if self.level() >= 1 && std::env::var("NOCMPSET").is_err() {
                let mut y = strip_casts(b);
                if let ExprKind::Assign(None, l, _) = &y.kind { y = strip_casts(l); }
                if !std::ptr::eq(y, strip_casts(b)) {
                    if let Some(m @ Mem::Rv(_)) = self.mem_operand(y) {
                        self.emit("MOVW", &format!("A, RW{}", r));
                        self.emit("CMPW", &format!("A, {}", m.fmt()));
                        self.br(branch_op(op, uns), target);
                        return;
                    }
                }
            }
            self.emit("CMPW", &format!("A, RW{}", r));
            self.br(branch_op(swap(op), uns), target);
            return;
        }
        if self.value_cmp {
            // as a value: the right operand kept in a register
            self.ev(b);
            let r = self.to_reg();
            self.bump(1);
            self.ev(a);
            self.unbump(1);
            self.emit("CMPW", &format!("A, RW{}", r));
            self.br(branch_op(op, uns), target);
            return;
        }
        // (two bytes, signed: as written)
        let sbyte = |e: &Expr| matches!(&e.kind, ExprKind::Cast(x, _) if x.ty.size(&Model::default()) == 1) && const_of(e).is_none();
        if std::env::var("NOSBYTECMP").is_err() && self.level() >= 1 && sbyte(a) && sbyte(b) && self.is_simple(a) && self.is_simple(b) {
            self.ev(a);
            self.ev(b);
            self.emit("CMPW", "A");
            self.br(branch_op(op, uns), target);
            return;
        }
        self.ev(b);
        self.ev(a);
        self.emit("CMPW", "A");
        self.br(branch_op(swap(op), uns), target);
    }

    fn cmp_const_eq(&mut self, v: i64, ty: &Ty) {
        if (0..=15).contains(&v) {
            self.emit("MOVN", &format!("A, #{}", v));
            self.emit("CMPW", "A");
        } else {
            let _ = ty;
            self.emit("CMPW", &format!("A, #{}", v as u16));
        }
    }

    // ------------------------------------------------------------ expressions

    /// Evaluate for side effects only.
    fn effect(&mut self, e: &Expr) {
        // optimized: a value read for nothing: not computed
        if self.level() >= 1 && !e.ty.is_struct() && expr_pure(e) && std::env::var("NOPURE").is_err() {
            let mut io = false;
            crate::ast::walk_expr(e, &mut |x| io |= x.ty.q & Q_IO != 0 || matches!(x.kind, ExprKind::Builtin(..)));
            if !io {
                return;
            }
        }
        match &e.kind {
            // nothing to do for a discarded constant or plain variable
            ExprKind::Const(_) => {}
            ExprKind::Var(_) if e.ty.q & crate::ast::Q_VOLATILE == 0 => {}
            ExprKind::Assign(Some(op), l, r) if self.ix_rmw(*op, l, const_of(r)) => {}
            ExprKind::Assign(None, ..) if self.const_chain(e) => {}
            ExprKind::IncDec(inc, _, x) if self.ix_rmw(if *inc { BinOp::Add } else { BinOp::Sub }, x, Some(1)) => {}
            // optimized: a field wider than a bit stepped as `x op= 1`
            ExprKind::IncDec(inc, _, x)
                if self.level() >= 1 && std::env::var("NOBFSTEP").is_err() && matches!(x.kind, ExprKind::Member(_, _, _, Some((_, w))) if w > 1) && x.ty.size(&self.m) <= 2 =>
            {
                let one = Expr { kind: ExprKind::Const(1), ty: crate::ast::Ty::int(), line: x.line };
                self.assign(Some(if *inc { BinOp::Add } else { BinOp::Sub }), x, &one, false);
            }
            ExprKind::Assign(op, l, r) => self.assign(*op, l, r, false),
            ExprKind::IncDec(inc, _, x) if self.far_elem_rmw(x, if *inc { BinOp::Add } else { BinOp::Sub }, None) => {}
            ExprKind::IncDec(inc, pre, x) => {
                self.incdec_prefix = *pre;
                self.incdec_stmt(*inc, x);
                self.incdec_prefix = false;
            }
            ExprKind::Cast(x, _) if e.ty.is_void() => self.effect(x),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.effect(b);
            }
            ExprKind::Call(..) => self.call(e),
            ExprKind::Builtin(..) => self.builtin(e),
            _ => self.ev(e),
        }
    }

    /// optimized: a chain of three or more assignments of a constant 0: the
    /// one-bit fields of a global byte among them cleared together (the
    /// mask in A, ANDed into the byte), then the rest stored in turn
    fn const_chain(&mut self, e: &Expr) -> bool {
        if self.level() < 1 || std::env::var("NOCCHAIN").is_ok() {
            return false;
        }
        let mut dests = vec![];
        let mut x = e;
        while let ExprKind::Assign(None, l, r) = &x.kind {
            dests.push(l.as_ref());
            x = strip_casts(r);
        }
        if dests.len() < 3 || const_of(x) != Some(0) {
            return false;
        }
        // (the fields: of a file-level variable, one bit wide, in its byte)
        let mut fields: Vec<(String, u32, usize)> = vec![];
        for (k, d) in dests.iter().enumerate() {
            if let ExprKind::Member(b, _, _, Some((_, 1))) = &d.kind {
                if let ExprKind::Var(v) = &strip_casts(b).kind {
                    if v.borrow().global && d.ty.q & (Q_IO | crate::ast::Q_VOLATILE) == 0 {
                        let at = self.out.len();
                        let f = self.field_access(d);
                        if self.out.len() != at {
                            self.out.truncate(at);
                            return false;
                        }
                        if let Some(f) = f.filter(|f| f.bytes == 1 && matches!(f.mem, Mem::Sym(..))) {
                            fields.push((f.mem.fmt_pref(), f.bo, k));
                        }
                    }
                }
            }
        }
        let Some(sym) = fields.first().map(|f| f.0.clone()) else { return false };
        let grp: Vec<&(String, u32, usize)> = fields.iter().filter(|f| f.0 == sym).collect();
        if grp.len() < 2 {
            return false;
        }
        let mask = grp.iter().fold(0i64, |m, f| m | 1 << f.1);
        let done: Vec<usize> = grp.iter().map(|f| f.2).collect();
        self.load_const(!mask & 0xff, 1, false);
        self.emit("AND", &format!("{}, A", sym));
        for (k, d) in dests.iter().enumerate().rev() {
            if !done.contains(&k) {
                self.assign(None, d, x, false);
            }
        }
        true
    }

    /// optimized: a byte global array's element indexed by a register,
    /// changed by a constant in place (INC, or the constant in A and the
    /// operation into the element)
    fn ix_rmw(&mut self, op: BinOp, l: &Expr, k: Option<i64>) -> bool {
        if self.level() < 1 || std::env::var("NOIXRMW").is_ok() || l.ty.size(&self.m) != 1 || l.ty.q & (Q_IO | crate::ast::Q_VOLATILE) != 0 || self.m.far_data {
            return false;
        }
        let Some(k) = k else { return false };
        if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
            return false;
        }
        let Some((sym, o, d)) = self.sym_offset(l) else { return false };
        if !matches!(strip_casts(o).kind, ExprKind::Var(_)) {
            return false;
        }
        let Some(Mem::Rv(r)) = self.mem_operand(strip_casts(o)) else { return false };
        let sym = if d == 0 { sym } else { format!("{}+{}", sym, d) };
        let m = Mem::Ix(r | 0x80, sym);
        if op == BinOp::Add && k == 1 {
            self.emit("INC", &m.fmt());
            return true;
        }
        let v = if op == BinOp::Sub { -k } else { k };
        if l.ty.is_signed() && (v as i8) < 0 {
            self.emit("MOVX", &format!("A, #{}", v & 0xff));
        } else {
            self.load_const(v & 0xff, 1, false);
        }
        let ins = match op {
            BinOp::Add | BinOp::Sub => "ADD",
            BinOp::And => "AND",
            BinOp::Or => "OR",
            _ => "XOR",
        };
        self.emit(ins, &format!("{}, A", m.fmt()));
        true
    }

    fn builtin(&mut self, e: &Expr) {
        if let ExprKind::Builtin(name, args) = &e.kind {
            match name.as_str() {
                "__DI" => self.emit("AND", "CCR, #191"),
                "__EI" => self.emit("OR", "CCR, #64"),
                "__wait_nop" => self.emit0("NOP"),
                "__set_il" => {
                    if let Some(k) = args.first().and_then(const_of) {
                        self.emit("MOV", &format!("ILM, #{}", k));
                    }
                }
                "__asm" => {
                    if let Some(a) = args.first() {
                        if let ExprKind::Addr(s) = &a.kind {
                            if let ExprKind::Str(_) = s.kind {
                                // string contents are emitted by the caller
                            }
                        }
                    }
                }
                _ => {
                    // unknown builtin: treat as an external call
                }
            }
        }
    }

    /// Memory operand for an lvalue that needs no address computation.
    fn mem_operand(&mut self, e: &Expr) -> Option<Mem> {
        match &e.kind {
            // (T *)p, a near pointer as another
            ExprKind::Cast(x, false) if e.ty.is_ptr() && x.ty.is_ptr() && !e.ty.is_far_ptr(&self.m) && !x.ty.is_far_ptr(&self.m) => self.mem_operand(x),
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.ty.is_func() {
                    return None;
                }
                if vb.global || vb.storage == Storage::Static {
                    let name = match self.static_labels.get(&vb.id) {
                        Some(l) => l.clone(),
                        None => format!("_{}", vb.name),
                    };
                    let sp = space_of(&vb.ty);
                    if sp == Space::Far {
                        if self.m.far_data && false {
                            return None;
                        }
                        // (far data by the model: each object in its own bank)
                        // the bank of the object's section; an object defined
                        // elsewhere has its own (far data by the model)
                        let is_const = vb.ty.q & Q_CONST != 0 || matches!(&vb.ty.kind, TyKind::Array(el, _) if el.q & Q_CONST != 0);
                        let defined_here = vb.defined || vb.storage != Storage::Extern;
                        let key = if self.m.far_data && !defined_here {
                            name.clone()
                        } else if is_const && (vb.init.is_some() || !self.m.far_data) {
                            "C".to_string()
                        } else if vb.init.is_some() {
                            "I".to_string()
                        } else {
                            "D".to_string()
                        };
                        self.far_keys.insert(name.clone(), key);
                    }
                    Some(Mem::Sym(name, 0, sp))
                } else if let Some(r) = self.reg_vars.get(&std::rc::Rc::as_ptr(v)) {
                    if vb.ty.size(&self.m) == 4 {
                        Some(Mem::RvL(*r))
                    } else {
                        Some(Mem::Rv(*r))
                    }
                } else if self.in_a.contains(&std::rc::Rc::as_ptr(v)) || &*vb.name == ".a" {
                    if self.in_a_wide.contains(&std::rc::Rc::as_ptr(v)) {
                        return Some(Mem::InAx);
                    }
                    Some(Mem::InA)
                } else {
                    Some(Mem::Frame(vb.offset))
                }
            }
            ExprKind::Member(b, _, off, None) => {
                let m = self.mem_operand(b)?;
                Some(m.offset(*off as i32))
            }
            ExprKind::Deref(p) => {
                // optimized: through a global's address kept in a register
                {
                    let (gb, gd) = split_disp(p);
                    if let ExprKind::Var(v) = &strip_casts(gb).kind {
                        if matches!(&*v.borrow().name, ".g" | ".p") || std::env::var("NORVPTR").is_err() && !gb.ty.is_far_ptr(&self.m) {
                            if let Some(r) = self.reg_vars.get(&std::rc::Rc::as_ptr(v)).copied() {
                                self.use_reg(r as usize);
                                return Some(Mem::Vp(r, gd));
                            }
                        }
                    }
                }
                // *(T *)&x, *(&x + k): a fixed address
                let (base, disp) = split_disp(p);
                let mut b = base;
                while let ExprKind::Cast(x, _) = &b.kind {
                    if !x.ty.is_ptr() {
                        return None;
                    }
                    b = x;
                }
                if let ExprKind::Addr(x) = &b.kind {
                    if matches!(x.kind, ExprKind::Var(_) | ExprKind::Member(..)) {
                        let m = self.mem_operand(x)?;
                        return Some(m.offset(disp));
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// 1-bit field operand: (memory, bit number)
    fn bit_operand(&mut self, e: &Expr) -> Option<(Mem, u32)> {
        if let ExprKind::Member(b, _, off, Some((bo, 1))) = &e.kind {
            let m = self.mem_operand(b)?;
            if let Mem::Sym(..) = m {
                let byte = bo / 8;
                return Some((m.offset((*off + byte) as i32), bo % 8));
            }
        }
        None
    }

    fn load_const(&mut self, k: i64, sz: u32, signed_src: bool) {
        if sz == 4 {
            let k32 = k as i32 as i64;
            if (0..=15).contains(&k32) {
                self.emit("MOVN", &format!("A, #{}", k32));
                self.emit0("ZEXTW");
            } else if (16..=255).contains(&k32) {
                self.emit("MOV", &format!("A, #{}", k32));
                self.emit0("ZEXTW");
            } else if (-128..0).contains(&k32) {
                self.emit("MOVX", &format!("A, #{}", k32));
                self.emit0("EXTW");
            } else if (256..=65535).contains(&k32) {
                self.emit("MOVW", &format!("A, #{}", k32));
                self.emit0("ZEXTW");
            } else if (-32768..-128).contains(&k32) {
                self.emit("MOVW", &format!("A, #{}", k32));
                self.emit0("EXTW");
            } else {
                self.emit("MOVL", &format!("A, #{}", k as i32));
            }
            let _ = signed_src;
            return;
        }
        let k = if sz == 1 { k as u8 as i64 } else { k as i16 as i64 };
        if (0..=15).contains(&k) {
            self.emit("MOVN", &format!("A, #{}", k));
        } else if (16..=255).contains(&k) {
            self.emit("MOV", &format!("A, #{}", k));
        } else if (-128..0).contains(&k) {
            self.emit("MOVX", &format!("A, #{}", k));
        } else {
            self.emit("MOVW", &format!("A, #{}", k as u16));
        }
    }

    fn load_mem(&mut self, m: &Mem, ty: &Ty) {
        let sz = ty.size(&self.m);
        // F2MC-16F: a far constant read from program space by its address
        if let Mem::Sym(n, off, Space::Far) = m {
            if self.f16 && ty.q & crate::ast::Q_CONST != 0 && !(sz == 1 && ty.is_signed()) {
                let ins = match sz {
                    1 => "MOVP",
                    2 => "MOVPW",
                    _ => "MOVPL",
                };
                let a = Mem::Sym(n.clone(), *off, Space::Near).fmt();
                self.emit(ins, &format!("A, {}", a));
                return;
            }
        }
        if let Mem::InA | Mem::InAx = m {
            // (a byte kept in A from a wider value: extended as its load would)
            // (at its store, after the call: before the line markers)
            if sz == 1 && matches!(m, Mem::InAx) {
                let skip = self.out.iter().rev().take_while(|l| matches!(l, Line::Dbg(_))).count();
                let at = self.out.len() - skip;
                self.out.insert(at, Line::Ins((if ty.is_signed() { "EXT" } else { "ZEXT" }).into(), String::new()));
            }
            return;
        }
        if let Mem::RvL(r) = m {
            self.use_reg(*r as usize);
            self.use_reg(*r as usize + 1);
            self.emit("MOVL", &format!("A, VL{}", r));
            return;
        }
        if let Mem::Rv(r) = m {
            // (a byte local in a register: its word)
            self.use_reg(*r as usize);
            self.emit("MOVW", &format!("A, VW{}", r));
            return;
        }
        match sz {
            1 => {
                if ty.is_signed() {
                    self.emit("MOVX", &format!("A, {}", m.fmt_pref()));
                } else {
                    self.emit("MOV", &format!("A, {}", m.fmt_pref()));
                }
            }
            2 => self.emit("MOVW", &format!("A, {}", m.fmt_pref())),
            4 => {
                if matches!(m, Mem::AtA) {
                    let r = self.to_reg();
                    self.emit("MOVL", &format!("A, @RW{}", r));
                } else if let (Mem::RegL(0, d), false) = (m, self.f16) {
                    // a long through a 32-bit address: its bank into ADB, the
                    // offset in RW0
                    let ds = if *d == 0 { String::new() } else { format!("+{}", d) };
                    if matches!(self.out.last(), Some(Line::Ins(o, a)) if o == "MOVL" && a == "RL0, A") {
                        self.out.pop();
                        self.emit("MOVW", "RW0, A");
                        self.emit0("SWAPW");
                    } else {
                        self.emit("MOVW", "A, RW1");
                    }
                    self.emit("MOV", "ADB, A");
                    self.emit("MOVL", &format!("A, ADB:@RW0{}", ds));
                } else {
                    self.emit("MOVL", &format!("A, {}", m.fmt()));
                }
            }
            _ => {}
        }
    }

    /// An element at a kept common index's register and a symbol.
    fn ix_cse(&self, m: &Mem) -> bool {
        let Mem::Ix(r, _) = m else { return false };
        if *r < 0x80 || std::env::var("NOCSEIXMV").is_ok() || self.level() == 0 {
            return false;
        }
        let r = r & 0x7f;
        self.reg_vars.iter().any(|(v, rr)| *rr == r && unsafe { &**v }.borrow().name.starts_with(".cse"))
    }

    fn store_mem(&mut self, m: &Mem, ty: &Ty) {
        let sz = ty.size(&self.m);
        // (a long at a kept common index and a symbol: the address made
        // into a register first)
        if sz == 4 && self.ix_cse(m) {
            let r = self.rt;
            self.use_reg(r);
            self.emit("MOVEA", &format!("RW{}, {}", r, m.fmt()));
            self.emit("MOVL", &format!("@RW{}, A", r));
            return;
        }
        if let Mem::RvL(r) = m {
            self.use_reg(*r as usize);
            self.use_reg(*r as usize + 1);
            self.emit("MOVL", &format!("VL{}, A", r));
            return;
        }
        if let Mem::Rv(r) = m {
            if sz == 1 && std::mem::take(&mut self.rv_narrow) {
                self.emit0(if ty.is_signed() { "EXT" } else { "ZEXT" });
            }
            self.use_reg(*r as usize);
            self.emit("MOVW", &format!("VW{}, A", r));
            return;
        }
        match sz {
            1 => self.emit("MOV", &format!("{}, A", m.fmt_pref())),
            2 => self.emit("MOVW", &format!("{}, A", m.fmt_pref())),
            4 => self.emit("MOVL", &format!("{}, A", m.fmt())),
            _ => {}
        }
    }

    /// Evaluate into A.
    fn ev(&mut self, e: &Expr) {
        // optimized: a value put in a variable's place is computed at its
        // own statement, before the line of the one reading it
        if e.line & crate::opt::SUBST_MARK != 0 && e.line != crate::opt::SUNK && self.level() >= 1 {
            let all = if std::env::var("NOBLALL").is_err() { crate::opt::COPY_LINES.with(|m| m.borrow().get(&(e.line & !crate::opt::SUBST_MARK)).copied()) } else { None };
            let save = std::mem::replace(&mut self.before_all, all);
            self.before_line(|g| g.ev_in(e));
            self.before_all = save;
            return;
        }
        self.ev_in(e)
    }

    /// Code emitted ahead of the line marker just put out.
    fn before_line(&mut self, f: impl FnOnce(&mut Self)) {
        {
            let start = self.out.len();
            let lm = start.checked_sub(1).filter(|&i| matches!(&self.out[i], Line::Dbg(d) if d.contains("._LINE")));
            f(self);
            if let Some(i) = lm {
                if self.out.len() > start {
                    let mut k = i;
                    if k > 0 && matches!(&self.out[k - 1], Line::Dbg(d) if d.starts_with('\u{3}')) {
                        k -= 1;
                    }
                    // (past every line marker in a row)
                    if let Some(dl) = self.before_all {
                        let own = format!("._LINE\t0, {}", dl);
                        while k > 0 && matches!(&self.out[k - 1], Line::Dbg(d) if d.contains("._LINE") && !d.ends_with(&own)) {
                            k -= 1;
                        }
                    }
                    let moved: Vec<Line> = self.out.drain(k..start).collect();
                    self.out.extend(moved);
                }
            }
        }
    }

    /// (optimized: a parameter read through its address cast: the address
    /// taken first, unused)
    fn param_movea(&mut self, e: &Expr) {
        if self.level() >= 1 && std::env::var("NOPMOVEA").is_err() {
            if let ExprKind::Deref(x) = &strip_casts(e).kind {
                let mut x0: &Expr = x;
                while let ExprKind::Cast(z, _) = &x0.kind {
                    x0 = z;
                }
                if let ExprKind::Addr(y) = &x0.kind {
                    if let ExprKind::Var(v) = &y.kind {
                        if v.borrow().param && !matches!(x.kind, ExprKind::Addr(_)) {
                            if let Some(Mem::Frame(o)) = self.mem_operand(y) {
                                let ins = Line::Dbg(format!("\u{0}pmovea{}", Mem::Frame(o).fmt()));
                                if self.out.last() != Some(&ins) {
                                    self.out.push(ins);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn ev_in(&mut self, e: &Expr) {
        self.param_movea(e);
        // (optimized: *g++ of a global byte pointer: read through it, then
        // the pointer stepped in memory)
        if self.level() >= 1 && std::env::var("NOGPINC").is_err() {
            if let ExprKind::Deref(p) = &e.kind {
                if let ExprKind::IncDec(true, false, x) = &p.kind {
                    if let ExprKind::Var(v) = &x.kind {
                        let ok = {
                            let b = v.borrow();
                            (b.global || matches!(b.storage, Storage::Extern | Storage::Static)) && !x.ty.is_far_ptr(&self.m) && x.ty.size(&self.m) == 2 && x.ty.q & (Q_VOLATILE | Q_IO) == 0
                        } && e.ty.size(&self.m) == 1 && e.ty.q & Q_VOLATILE == 0 && e.ty.is_integer();
                        if let (true, Some(m)) = (ok, self.mem_operand(x)) {
                            if matches!(m, Mem::Sym(..)) || m.fmt().starts_with('_') || m.fmt().starts_with("S:_") {
                                self.emit("MOVW", &format!("A, {}", m.fmt()));
                                self.emit(if e.ty.is_signed() { "MOVX" } else { "MOV" }, "A, @A");
                                self.emit("INCW", &m.fmt());
                                return;
                            }
                        }
                    }
                }
            }
        }
        // (optimized: a signed byte register local as an unsigned byte: its
        // word, the high byte cleared)
        if self.level() >= 1 && self.in_bf_store && std::env::var("NOSBZEXT").is_err() {
            if let ExprKind::Cast(x, _) = &e.kind {
                if e.ty.size(&self.m) == 1 && !e.ty.is_signed() && x.ty.size(&self.m) == 1 && x.ty.is_signed() && matches!(x.kind, ExprKind::Var(_)) {
                    if let Some(Mem::Rv(r)) = self.mem_operand(x) {
                        self.use_reg(r as usize);
                        self.emit("MOVW", &format!("A, {}", Mem::Rv(r).fmt()));
                        self.emit0("ZEXT");
                        return;
                    }
                }
            }
        }
        if self.float_ev(e) {
            return;
        }
        let sz = e.ty.size(&self.m);
        // a constant near address: one immediate
        if sz == 2 && e.ty.is_ptr() && matches!(e.kind, ExprKind::Addr(_) | ExprKind::Bin(BinOp::Add, ..)) {
            if let Some(a) = self.const_address(e) {
                self.emit("MOVW", &format!("A, #{}", a));
                return;
            }
        }
        match &e.kind {
            // (a far pointer constant: an int widened with its sign)
            ExprKind::Const(k) if sz == 4 && e.ty.is_ptr() && (0..=255).contains(k) => {
                self.load_const(*k, 2, false);
                self.emit0("EXTW");
            }
            ExprKind::Const(k) => self.load_const(*k, sz.max(2).min(4), e.ty.is_signed()),
            ExprKind::Var(_) | ExprKind::Member(..) | ExprKind::Deref(_) => {
                if let Some(m) = self.mem_operand(e) {
                    if let ExprKind::Member(_, _, _, Some(_)) = &e.kind {
                    } else {
                        self.load_mem(&m, &e.ty);
                        return;
                    }
                }
                if let ExprKind::Member(_, _, _, Some(_)) = &e.kind {
                    self.load_bitfield(e);
                    return;
                }
                self.load_only = self.f16;
                let m = self.address_operand(e);
                self.load_only = false;
                if let Mem::RegL(0xff, d) = m {
                    self.far_read(d, &e.ty);
                    return;
                }
                self.load_mem(&m, &e.ty);
            }
            ExprKind::Addr(x) => {
                if e.ty.is_far_ptr(&self.m) {
                    if let ExprKind::Var(v) = &x.kind {
                        let vb = v.borrow();
                        if !vb.global && vb.storage != Storage::Static {
                            // a far pointer to a local: the user stack's bank above
                            self.emit("MOV", "A, USB");
                        }
                    } else if let (ExprKind::Member(..), Some(Mem::Frame(o))) = (&x.kind, self.mem_operand(x)) {
                        // (a local's member: its address in one)
                        self.emit("MOV", "A, USB");
                        self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
                        return;
                    }
                }
                self.address_of(x)
            }
            ExprKind::Cast(x, implicit) => {
                if !*implicit && sz == 1 && x.ty.size(&self.m) >= 2 && const_of(x).is_none() {
                    // an explicit narrowing used as a value
                    let xs = x.ty.size(&self.m);
                    let signed = e.ty.is_signed();
                    let mut y: &Expr = x;
                    if let ExprKind::Bin(BinOp::And, a, k) = &x.kind {
                        if const_of(k) == Some(255) {
                            y = a;
                        }
                    }
                    let y = strip_casts(y);
                    let loadable = y.ty.size(&self.m) == 2
                        && (self.mem_operand(y).is_some()
                            || matches!(y.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) && !y.ty.is_far_ptr(&self.m) && ptr_disp(y).map_or(true, |(pb, _)| !pb.ty.is_far_ptr(&self.m)));
                    if xs == 2 && loadable {
                        // a byte read of the word
                        let m = match self.mem_operand(y) {
                            Some(m) => m,
                            None => self.address_operand(y),
                        };
                        self.load_mem(&m, &e.ty);
                        return;
                    }
                    if xs == 2 && !signed {
                        if let Some((o, a, k)) = byte_step(x) {
                            self.ev(a);
                            self.emit(if o == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k));
                            return;
                        }
                    }
                    self.ev(x);
                    self.emit0(if signed { "EXT" } else { "ZEXT" });
                } else {
                    self.cast(x, &e.ty);
                }
            }
            ExprKind::Assign(op, l, r) => self.assign(*op, l, r, true),
            ExprKind::IncDec(inc, pre, x) => self.incdec_value(*inc, *pre, x),
            ExprKind::Call(..) => self.call(e),
            ExprKind::Builtin(..) => self.builtin(e),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.ev(b);
            }
            ExprKind::Un(op, x) => {
                match op {
                    UnOp::LNot => {
                        self.bool_value(e);
                        return;
                    }
                    _ => {}
                }
                if sz == 4 {
                    match op {
                        UnOp::Neg => {
                            self.load_const(0, 4, false);
                            if let Some(m) = self.mem_operand(x) {
                                self.emit("SUBL", &format!("A, {}", m.fmt()));
                            } else {
                                self.emit("MOVL", "RL2, A");
                                self.ev(x);
                                self.emit("SUBL", "A, RL2");
                            }
                        }
                        UnOp::Not => {
                            self.ev(x);
                            self.emit("NOTW", "A");
                            self.emit0("SWAPW");
                            self.emit("NOTW", "A");
                            self.emit0("SWAPW");
                        }
                        _ => {}
                    }
                    return;
                }
                self.ev(x);
                let s = if sz == 4 { "L" } else { "W" };
                match op {
                    UnOp::Neg => self.emit(&format!("NEG{}", s), "A"),
                    UnOp::Not => self.emit(&format!("NOT{}", s), "A"),
                    _ => {}
                }
                let _ = s;
            }
            ExprKind::Bin(op, a, b) => self.binop(*op, a, b, &e.ty, e),
            ExprKind::Cond(..) => {
                let t = self.cond_to_temp(e);
                self.load_mem(&t, &e.ty);
            }
            ExprKind::Str(id) => {
                let l = format!("LS_{}", self.ls_of(*id));
                let op = if self.m.far_data { "MOVL" } else { "MOVW" };
                self.emit(op, &format!("A, #{}", l));
            }
            ExprKind::FConst(_) | ExprKind::SizeofVal(_) => {}
        }
    }

    /// The frame temporary after the next ?: one (a spill slot).
    fn spill_slot(&self) -> Mem {
        self.spill_slot_n(1)
    }

    /// The n-th frame temporary after the next ?: one.
    fn spill_slot_n(&self, n: usize) -> Mem {
        let f = self.f.as_ref().unwrap();
        let k = f.temp_next + n;
        let off: u32 = f.temp_sizes.get(k..).map(|x| x.iter().sum()).unwrap_or(3);
        Mem::Frame(-(off.max(2) as i32))
    }

    /// Evaluates c ? a : b into a frame temporary.
    fn cond_to_temp(&mut self, e: &Expr) -> Mem {
        let f = self.f.as_mut().unwrap();
        // in reverse order, like the locals
        let k = f.temp_next.min(f.temp_sizes.len().saturating_sub(1));
        let off: u32 = f.temp_sizes.get(k..).map(|x| x.iter().sum()).unwrap_or(3);
        let t = Mem::Frame(-(off.max(2) as i32));
        f.temp_next += 1;
        if let ExprKind::Cond(c, a, b) = &e.kind {
            let lelse = self.new_label();
            let lend = self.new_label();
            self.label_n += 1;
            let arm_line = if std::env::var("NOARML2").is_err() { self.arm_line() } else { None };
            self.cond(c, false, &lelse);
            if let Some(n) = arm_line {
                self.line(n);
            }
            let st = if e.ty.size(&self.m) == 4 { "MOVL" } else { "MOVW" };
            self.ev(a);
            self.emit(st, &format!("{}, A", t.fmt()));
            self.br("BRA", &lend);
            self.label(&lelse);
            if let Some(n) = arm_line {
                self.line(n);
            }
            self.ev(b);
            self.emit(st, &format!("{}, A", t.fmt()));
            self.label(&lend);
        }
        t
    }

    fn bool_value(&mut self, e: &Expr) {
        // x == 0 style: load, compare, set 1/0
        if let ExprKind::Un(UnOp::LNot, x) = &e.kind {
            if x.ty.is_float() {
                self.float_test(x);
            } else {
                self.ev(x);
                self.emit("MOVN", "A, #0");
                self.emit("CMPW", "A");
            }
            self.emit0("NCC");
            self.emit("MOVN", "A, #1");
            let l = self.new_local_label();
            self.br("BEQ", &l);
            self.emit("MOVN", "A, #0");
            self.label(&l);
        }
    }

    /// Computes the address of an lvalue that is not a direct operand and
    /// returns how to reach it (@RW0+d, @A, ...).
    /// optimized: a displacement folded into the array's address just added
    fn fold_disp(&mut self, disp: i32) -> i32 {
        if self.level() == 0 || disp <= 0 || std::env::var("NOFOLD").is_ok() {
            return disp;
        }
        // (in a loop, a register variable's index multiplied in place:
        // the displacement kept)
        let n = self.out.len();
        let rv_index = n >= 2 && {
            let mut j = n - 2;
            while j > 0 && std::env::var("NOFOLDLSL").is_err() && matches!(&self.out[j], Line::Ins(o, a) if o == "LSLW" && a == "A") {
                j -= 1;
            }
            matches!(&self.out[j], Line::Ins(o, a) if o == "MULUW" && a.starts_with("A, VW") || j < n - 2 && o == "MOVW" && a.starts_with("A, VW"))
        };
        if std::env::var("NOFOLDLOOP").is_err() && !(std::env::var("NOFOLD4").is_err() && self.level() >= 4 && self.fold_sz == 1) && self.f.as_ref().map_or(false, |f| !f.conts.is_empty()) && rv_index {
            return disp;
        }
        // (a long register's index after the symbol: the index first, the
        // symbol with the displacement added)
        if n >= 2 {
            if let (Line::Ins(o1, a1), Line::Ins(o2, a2)) = (&self.out[n - 2], &self.out[n - 1]) {
                if o1 == "MOVL" && a1.starts_with("A, #_") && !a1[4..].contains(['+', '-']) && o2 == "ADDL" && (a2.starts_with("A, VL") || a2.starts_with("A, RL")) {
                    // (in a loop: kept)
                    if std::env::var("NOLROWAL").is_err() && self.f.as_ref().map_or(false, |f| !f.conts.is_empty()) {
                        return disp;
                    }
                    let sym = a1[3..].to_string();
                    let r = a2[3..].to_string();
                    self.out[n - 2] = Line::Ins("MOVL".into(), format!("A, {}", r));
                    self.out[n - 1] = Line::Ins("ADDL".into(), format!("A, {}+{}", sym, disp));
                    return 0;
                }
            }
        }
        if let Some(Line::Ins(op, a)) = self.out.last_mut() {
            if (op == "ADDW" || op == "ADDL") && a.starts_with("A, #_") && !a[4..].contains(['+', '-']) {
                *a = format!("{}+{}", a, disp);
                return 0;
            }
        }
        disp
    }

    fn address_operand(&mut self, e: &Expr) -> Mem {
        self.fold_sz = e.ty.size(&self.m);
        if let ExprKind::Member(b, _, off, None) = &e.kind {
            if let Some(t) = self.ctemp(b) {
                if !self.ctemp_made.contains(&(strip_casts(b) as *const Expr)) {
                    self.call(strip_casts(b));
                }
                if *off == 0 {
                    return Mem::Frame(t);
                }
                let r = self.rt;
                self.use_reg(r);
                self.emit("MOVEA", &format!("RW{}, {}", r, Mem::Frame(t).fmt()));
                return Mem::Reg(r as u8, *off as i32);
            }
        }
        if let Some((pp, reg)) = self.ptr_reg.clone() {
            if let Some((pb, d)) = ptr_disp(e) {
                if same_address(pb, &pp) && !pb.ty.is_far_ptr(&self.m) {
                    return Mem::Reg(reg, d);
                }
            }
        }
        if let ExprKind::Deref(p) = &e.kind {
                // (through a pointer in a register plus a computed index, at
                // a displacement: the displacement added to the index, then
                // the pointer)
                if self.level() >= 1 && std::env::var("NOPMIDX").is_err() {
                    let (p0, disp) = split_disp(p);
                    if let ExprKind::Bin(BinOp::Add, x0, idx) = &p0.kind {
                        let pbs = strip_casts(x0);
                        if disp > 0 && matches!(pbs.kind, ExprKind::Var(_)) && pbs.ty.is_ptr() && !pbs.ty.is_far_ptr(&self.m) && const_of(idx).is_none() && !idx.ty.is_ptr() && !self.is_simple(idx) && idx.ty.size(&self.m) == 2 && e.ty.size(&self.m) <= 2 {
                            if let Some(Mem::Rv(r)) = self.mem_operand(pbs) {
                                let (y, disp) = match &strip_casts(idx).kind {
                                    ExprKind::Bin(BinOp::Add, y, k) if const_of(k).map_or(false, |k| k > 0) && !self.is_simple(y) => (&**y, disp + const_of(k).unwrap() as i32),
                                    _ => (&**idx, disp),
                                };
                                self.ev(y);
                                if (0..=15).contains(&disp) {
                                    self.emit("MOVN", &format!("A, #{}", disp));
                                    self.emit("ADDW", "A");
                                } else {
                                    self.emit("ADDW", &format!("A, #{}", disp));
                                }
                                self.use_reg(r as usize);
                                self.emit("ADDW", &format!("A, {}", Mem::Rv(r).fmt()));
                                let rr = self.to_reg();
                                return Mem::Reg(rr as u8, 0);
                            }
                        }
                    }
                }
        }
        match &e.kind {
            ExprKind::Deref(p) if matches!(p.kind, ExprKind::IncDec(_, false, _)) => {
                // *p++: the old pointer kept in a register
                if let ExprKind::IncDec(inc, _, x) = &p.kind {
                    if let Some(xm) = self.mem_operand(x).filter(|_| !x.ty.is_far_ptr(&self.m)) {
                        let step = x.ty.pointee().map(|t| t.size(&self.m)).unwrap_or(1) as i64;
                        self.load_mem(&xm, &x.ty);
                        let r = self.to_reg();
                        self.step_word(*inc, step);
                        self.store_mem(&xm, &x.ty);
                        return Mem::Reg(r as u8, 0);
                    }
                    // far data: a far pointer kept in a long register
                    if let Some(xm) = self.mem_operand(x).filter(|_| x.ty.is_far_ptr(&self.m) && self.m.far_data && !self.f16) {
                        let step = x.ty.pointee().map(|t| t.size(&self.m)).unwrap_or(1) as i64;
                        let r = match self.rt { 0 => 0, 1..=4 => 4, _ => 6 };
                        self.use_reg(r);
                        self.use_reg(r + 1);
                        self.load_mem(&xm, &x.ty);
                        self.emit("MOVL", &format!("RL{}, A", r / 2));
                        self.load_const(step, 4, false);
                        self.emit(if *inc { "ADDL" } else { "SUBL" }, &format!("A, RL{}", r / 2));
                        self.store_mem(&xm, &x.ty);
                        return Mem::RegL((r / 2) as u8, 0);
                    }
                }
                self.ev(p);
                // the old pointer reloaded from a register: addressed there
                if let Some(Line::Ins(op, args)) = self.out.last() {
                    if op == "MOVW" && !p.ty.is_far_ptr(&self.m) {
                        if let Some(n) = args.strip_prefix("A, RW").and_then(|n| n.parse::<u8>().ok()) {
                            self.out.pop();
                            return Mem::Reg(n, 0);
                        }
                    }
                }
                Mem::AtA
            }
            ExprKind::Deref(p) => {
                // pointer + constant
                let (base, disp) = split_disp(p);
                let far = p.ty.is_far_ptr(&self.m);
                let load_only = std::mem::take(&mut self.load_only);
                let member_off = std::mem::take(&mut self.far_member_off);
                // optimized, far data: a table's two indexes, the first kept
                // in RL2 (RL3 when that took RL2), the second added, then the
                // symbol with the displacement; read through RL2
                if far && self.level() >= 1 && self.rt == 0 && !self.f16 && std::env::var("NOFAR2").is_err() {
                    fn flat<'e>(e: &'e Expr, v: &mut Vec<&'e Expr>) {
                        match &strip_casts(e).kind {
                            ExprKind::Bin(BinOp::Add, a, b) if strip_casts(e).ty.is_ptr() || strip_casts(e).ty.size(&Model::default()) == 4 => {
                                flat(a, v);
                                flat(b, v);
                            }
                            _ => v.push(e),
                        }
                    }
                    let mut v = vec![];
                    flat(base, &mut v);
                    if std::env::var("DBGF2").is_ok() {
                        eprintln!("F2 n={} {:?}", v.len(), v.iter().map(|t| format!("{:?}", std::mem::discriminant(&strip_casts(t).kind))).collect::<Vec<_>>());
                    }
                    let mut sym = None;
                    let mut k = disp as i64 + member_off.unwrap_or(0) as i64;
                    let mut rest = vec![];
                    let mut ok = true;
                    for t in &v {
                        if let Some(c) = const_of(t) {
                            k += c;
                        } else if let ExprKind::Addr(_) = &strip_casts(t).kind {
                            match (self.sym_address(strip_casts(t)), &sym) {
                                (Some(n), None) => sym = Some(n),
                                _ => ok = false,
                            }
                        } else {
                            rest.push(*t);
                        }
                    }
                    let helper = |x: &Expr| { let mut h = false; crate::ast::walk_expr(x, &mut |y| h |= matches!(&y.kind, ExprKind::Bin(BinOp::Mul | BinOp::Div | BinOp::Mod, _, q) if !matches!(const_of(q), Some(c) if c > 0 && c & (c - 1) == 0)) || matches!(y.kind, ExprKind::Call(..))); h };
                    if ok && rest.len() == 2 && !helper(rest[1]) {
                        if let Some(sym) = sym {
                            if member_off.is_some() {
                                self.far_member_used = true;
                            }
                            let start = self.out.len();
                            self.ev(rest[0]);
                            let _ = start;
                            // (RL3 when the second is scaled itself)
                            let scaled = matches!(&strip_casts(rest[1]).kind, ExprKind::Bin(BinOp::Mul | BinOp::Shl, ..));
                            let t = if scaled { 3 } else { 2 };
                            self.use_reg(2 * t);
                            self.use_reg(2 * t + 1);
                            self.emit("MOVL", &format!("RL{}, A", t));
                            self.ev(rest[1]);
                            self.emit("ADDL", &format!("A, RL{}", t));
                            let s = if k == 0 { sym } else if k < 0 { format!("{}{}", sym, k) } else { format!("{}+{}", sym, k) };
                            self.emit("ADDL", &format!("A, #{}", s));
                            self.use_reg(4);
                            self.use_reg(5);
                            self.emit("MOVL", "RL2, A");
                            return Mem::RegL(2, 0);
                        }
                    }
                }
                if far {
                    self.ev(base);
                    // (a member's offset folded in with the element's)
                    let disp = match member_off {
                        Some(o) => {
                            let d = self.fold_disp(disp + o);
                            self.far_member_used = true;
                            d
                        }
                        None => self.fold_disp(disp),
                    };
                    // (a pointer read through a far pointer: the
                    // displacement added to it there)
                    let disp = match self.out.last() {
                        Some(Line::Ins(o, a)) if disp > 0 && self.rt == 0 && o == "MOVL" && a.starts_with("A, ADB:@RW") && std::env::var("NOADBADDD").is_err() => {
                            let a = a.clone();
                            self.out.pop();
                            self.load_const(disp as i64, 4, false);
                            self.emit("ADDL", &a);
                            0
                        }
                        _ => disp,
                    };
                    if self.f16 && load_only {
                        return Mem::RegL(0xff, disp);
                    }
                    if self.rt == 0 && (e.ty.size(&self.m) == 4 && !e.ty.is_struct() || self.adb_long || !(-128..=127).contains(&disp) && std::env::var("NOADBDISP").is_err()) {
                        // a long: the bank in ADB, the offset in RW0
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.emit0("SWAPW");
                        self.emit("MOV", "ADB, A");
                        return Mem::Adb(0, disp);
                    }
                    // F2MC-16F, only read: the address kept in A
                    if self.f16 && load_only {
                        return Mem::RegL(0xff, disp);
                    }
                    // RL0, or RL2 (RW4:RW5) when RW0 is taken
                    if self.rt == 0 {
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        return Mem::RegL(0, disp);
                    }
                    // (a long with RW0 taken: the bank in ADB, the offset
                    // in RW4)
                    if self.rt == 4 && (e.ty.size(&self.m) == 4 && !e.ty.is_struct() || self.adb_long) && (-128..=127).contains(&disp) && std::env::var("NOADBRW4").is_err() {
                        self.use_reg(4);
                        self.emit("MOVW", "RW4, A");
                        self.emit0("SWAPW");
                        self.emit("MOV", "ADB, A");
                        return Mem::Adb(4, disp);
                    }
                    self.emit("MOVL", "RL2, A");
                    return Mem::RegL(2, disp);
                }
                // *(&s.m + i + d) with s at a computed address: the address of
                // s, plus i, and the member as the displacement
                if let ExprKind::Bin(BinOp::Add, x0, idx) = &base.kind {
                    if let ExprKind::Addr(x) = &strip_casts(x0).kind {
                        if let (ExprKind::Member(_, _, _, None), Some((pb, d0))) = (&x.kind, ptr_disp(x)) {
                            if !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_none() && const_of(idx).is_none() && !idx.ty.is_ptr() && !far {
                                self.ev(pb);
                                if self.is_simple(idx) {
                                    self.ev(idx);
                                    self.emit("ADDW", "A");
                                    if d0 + disp == 0 {
                                        return Mem::AtA;
                                    }
                                    let r = self.to_reg();
                                    return Mem::Reg(r as u8, d0 + disp);
                                }
                                let r = self.to_reg();
                                self.bump(1);
                                self.ev(idx);
                                self.unbump(1);
                                self.emit("ADDW", &format!("A, RW{}", r));
                                if d0 + disp == 0 {
                                    return Mem::AtA;
                                }
                                self.to_reg();
                                return Mem::Reg(r as u8, d0 + disp);
                            }
                        }
                    }
                }
                // *(&p->m + d): as p->m, displaced
                if let ExprKind::Addr(x) = &strip_casts(base).kind {
                    if let ExprKind::Member(_, _, _, None) = &x.kind {
                        if ptr_disp(x).is_some() && self.mem_operand(x).is_none() {
                            return match self.address_operand(x) {
                                Mem::Reg(r, d) => Mem::Reg(r, d + disp),
                                Mem::AtA if disp == 0 => Mem::AtA,
                                Mem::AtA => {
                                    let r = self.to_reg();
                                    Mem::Reg(r as u8, disp)
                                }
                                m => m.offset(disp),
                            };
                        }
                    }
                }
                // (a register index plus the address of an element: the
                // element's address by MOVEA, its offset as the displacement)
                if let (ExprKind::Deref(p), true) = (&e.kind, self.level() >= 1 && e.ty.size(&self.m) <= 2 && std::env::var("NOIXK2").is_err()) {
                    let (p0, d) = split_disp(p);
                    if let ExprKind::Bin(BinOp::Add, x, y) = &p0.kind {
                        for (s, o) in [(x, y), (y, x)] {
                            if let ExprKind::Bin(BinOp::Add, a, k) = &s.kind {
                                if let (Some(k), true) = (const_of(k), matches!(&a.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global)) && !o.ty.is_ptr() && const_of(o).is_none()) {
                                    if let (ExprKind::Var(_), Some(Mem::Rv(r))) = (&strip_casts(o).kind, self.mem_operand(strip_casts(o))) {
                                        if let Some(sym) = self.sym_address(a) {
                                            let t = self.rt;
                                            self.use_reg(t);
                                            self.emit("MOVEA", &format!("RW{}, @VW{}+{}", t, r, sym));
                                            return Mem::Reg(t as u8, k as i32 + d);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // optimized: an index kept in a register, the array's
                // symbol as the displacement
                if let Some((sym, o, d)) = self.sym_offset(e) {
                    // (the index set into a register there: set, then read from it)
                    if std::env::var("NOIFROW").is_err() {
                        if let ExprKind::Assign(None, v, _) = &strip_casts(o).kind {
                            if matches!(&v.kind, ExprKind::Var(x) if &*x.borrow().name == ".cr") {
                                if let Some(Mem::Rv(r)) = self.mem_operand(v) {
                                    self.ev(o);
                                    let sym = if d == 0 { sym } else { format!("{}+{}", sym, d) };
                                    return Mem::Ix(r | 0x80, sym);
                                }
                            }
                        }
                    }
                    if let ExprKind::Var(_) = &strip_casts(o).kind {
                        if let Some(Mem::Rv(r)) = self.mem_operand(strip_casts(o)) {
                            // (a member's offset: the element's address by
                            // MOVEA, the offset as the displacement)
                            if d != 0 && std::env::var("NOIXMEMB").is_err() && !NO_IXMEMB.with(|c| c.get()) && self.level() >= 1 && e.ty.size(&self.m) <= 2 && matches!(&strip_casts(o).kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.') || std::env::var("NOIXMEMBD").is_err() && &*v.borrow().name == ".csb" && (std::env::var("NOCSBELSD").is_err() && crate::opt::CSB_ELSE.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v))) || {
                                let plain = format!("@VW{}+{}", r, sym);
                                !self.out.iter().any(|l| matches!(l, Line::Ins(_, a) if a.ends_with(&plain) || a.contains(&format!("{},", plain))))
                            })) {
                                let t = self.rt;
                                self.use_reg(t);
                                self.emit("MOVEA", &format!("RW{}, @VW{}+{}", t, r, sym));
                                return Mem::Reg(t as u8, d);
                            }
                            let sym = if d == 0 { sym } else { format!("{}+{}", sym, d) };
                            return Mem::Ix(r | 0x80, sym);
                        }
                    }
                    // (a kept row at an offset: the symbol added to it, in
                    // place at its last use)
                    if std::env::var("NOCSBOFF").is_err() {
                        if let ExprKind::Bin(BinOp::Add, x, kx) = &strip_casts(o).kind {
                            if let (ExprKind::Var(v), Some(k)) = (&strip_casts(x).kind, const_of(kx)) {
                                if crate::opt::CSEB_USES.with(|m| m.borrow().contains_key(&std::rc::Rc::as_ptr(v))) {
                                    if let Some(Mem::Rv(t)) = self.mem_operand(strip_casts(x)) {
                                        let last = crate::opt::CSEB_LAST.with(|m| m.borrow().contains(&(std::rc::Rc::as_ptr(v), strip_casts(x).line as u32)));
                                        let total = k as i32 + d;
                                        if last {
                                            self.emit("MOVW", &format!("A, #{}", sym));
                                            self.emit("ADDW", &format!("VW{}, A", t));
                                            return Mem::Vp(t, total);
                                        }
                                        if total == 0 {
                                            self.emit("MOVW", &format!("A, #{}", sym));
                                            self.emit("ADDW", &format!("A, VW{}", t));
                                            return Mem::AtA;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // (a register index plus a constant: the element's
                    // address by MOVEA, the constant as the displacement)
                    if let ExprKind::Bin(bop @ (BinOp::Add | BinOp::Sub), x, k) = &strip_casts(o).kind {
                        if let (Some(Mem::Rv(r)), Some(k), true) = (self.mem_operand(strip_casts(x)), const_of(k), std::env::var("NOIXK").is_err() && self.level() >= 1 && e.ty.size(&self.m) <= 2) {
                            let k = if *bop == BinOp::Sub { -k } else { k };
                            // (a member's offset: in the displacement too)
                            if d != 0 && std::env::var("NOIXKD").is_err() {
                                let t = self.rt;
                                self.use_reg(t);
                                self.emit("MOVEA", &format!("RW{}, @VW{}+{}", t, r, sym));
                                return Mem::Reg(t as u8, k as i32 + d);
                            }
                            let sym = if d == 0 { sym } else { format!("{}+{}", sym, d) };
                            let t = self.rt;
                            self.use_reg(t);
                            self.emit("MOVEA", &format!("RW{}, @VW{}+{}", t, r, sym));
                            return Mem::Reg(t as u8, k as i32);
                        }
                    }
                }
                if let Some(m) = self.mem_operand(base) {
                    // (a kept global's address: through its register)
                    let mut bb = base;
                    while let ExprKind::Cast(y, _) = &bb.kind { bb = y; }
                    if let (Mem::Rv(r), true, ExprKind::Var(v)) = (&m, std::env::var("NOGARR3").is_err(), &bb.kind) {
                        if &*v.borrow().name == ".g" {
                            let r = *r;
                            self.use_reg(r as usize);
                            return Mem::Vp(r, disp);
                        }
                    }
                    // (a long is not reached through @A)
                    let wreg = std::env::var("NOWDEREFR").is_err() && self.level() >= 1 && e.ty.size(&self.m) == 2 && matches!(m, Mem::Frame(_));
                    if disp != 0 || e.ty.size(&self.m) == 4 && !e.ty.is_struct() || wreg {
                        let r = self.rt;
                        self.use_reg(r);
                        self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                        return Mem::Reg(r as u8, disp);
                    }
                    self.load_mem(&m, &base.ty);
                    return Mem::AtA;
                }
                // (an index less a constant, the displacement past it: the
                // two cancelled)
                let mut disp = disp;
                let mut nb: Option<Expr> = None;
                // (an index plus a kept global's address and a constant,
                // X + (.g + k): .g + X, the constant the displacement)
                if self.level() >= 1 && std::env::var("NOGIDXK").is_err() {
                    if let ExprKind::Bin(BinOp::Add, x, gk) = &base.kind {
                        if let ExprKind::Bin(BinOp::Add, g, k) = &gk.kind {
                            if let (Some(k), true) = (const_of(k), matches!(&strip_casts(g).kind, ExprKind::Var(v) if &*v.borrow().name == ".g")) {
                                if k > 0 && !x.ty.is_ptr() && const_of(x).is_none() {
                                    nb = Some(Expr { kind: ExprKind::Bin(BinOp::Add, g.clone(), x.clone()), ty: base.ty.clone(), line: base.line });
                                    disp += k as i32;
                                }
                            }
                        }
                    }
                }
                if disp > 0 && self.level() >= 1 && std::env::var("NOSUBDISP").is_err() {
                    if let ExprKind::Bin(BinOp::Add, p, q) = &base.kind {
                        for (a, ix) in [(p, q), (q, p)] {
                            if !a.ty.is_ptr() || ix.ty.is_ptr() {
                                continue;
                            }
                            let si = strip_casts(ix);
                            if let ExprKind::Bin(BinOp::Sub, x, k) = &si.kind {
                                if let Some(k) = const_of(k) {
                                    if k > 0 && (k as i32) <= disp {
                                        let mut xx = (**x).clone();
                                        if xx.ty.size(&self.m) != ix.ty.size(&self.m) || xx.ty.is_signed() != ix.ty.is_signed() {
                                            xx = Expr { kind: ExprKind::Cast(Box::new(xx), true), ty: ix.ty.clone(), line: ix.line };
                                        }
                                        nb = Some(Expr { kind: ExprKind::Bin(BinOp::Add, a.clone(), Box::new(xx)), ty: base.ty.clone(), line: base.line });
                                        disp -= k as i32;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                // (a row's element, (&g + X) + Y: the indexes summed, the
                // array's address added last)
                if nb.is_none() && std::env::var("NONESTIX").is_err() && self.level() >= 1 {
                    if let ExprKind::Bin(BinOp::Add, x, y) = &base.kind {
                        if let ExprKind::Bin(BinOp::Add, s, o) = &x.kind {
                            // (a hoisted row, a register index and a member's
                            // offset: the index and offset summed, the row,
                            // then the array's address added)
                            // (the index a local plus a constant: the two
                            // constants summed)
                            let (y1, disp1): (&Expr, i32) = match &strip_casts(y).kind {
                                ExprKind::Bin(BinOp::Add, yy, k) if std::env::var("NOLHIDXK").is_err() && disp > 0 && const_of(k).map_or(false, |k| k > 0) && matches!(&strip_casts(yy).kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')) && matches!(&strip_casts(o).kind, ExprKind::Var(v) if &*v.borrow().name == ".lh") => (&**yy, disp + const_of(k).unwrap() as i32),
                                _ => (&**y, disp),
                            };
                            if std::env::var("NOLHIDX").is_err() && disp1 > 0 && matches!(&s.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global)) && matches!(&strip_casts(o).kind, ExprKind::Var(v) if &*v.borrow().name == ".lh") && matches!(&strip_casts(y1).kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')) {
                                if let (Some(ml @ Mem::Rv(_)), Some(mj @ Mem::Rv(_)), Some(sym)) = (self.mem_operand(strip_casts(o)), self.mem_operand(strip_casts(y1)), self.sym_address(s)) {
                                    self.emit("MOVW", &format!("A, {}", mj.fmt()));
                                    self.load_const(disp1 as i64, 2, false);
                                    self.emit("ADDW", "A");
                                    self.emit("ADDW", &format!("A, {}", ml.fmt()));
                                    self.emit("ADDW", &format!("A, #{}", sym));
                                    return Mem::AtA;
                                }
                            }
                            // (-O 4: a row not hoisted, a byte: the row
                            // into a register first, then the same)
                            if std::env::var("NOROW4").is_err() && self.level() >= 4 && self.fold_sz == 1 && disp > 0 && matches!(&s.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global)) && matches!(&strip_casts(o).kind, ExprKind::Bin(BinOp::Mul, a, k) if const_of(strip_casts(k)).is_some() && matches!(&strip_casts(a).kind, ExprKind::Var(_))) && matches!(&strip_casts(y).kind, ExprKind::Var(v) if !v.borrow().name.starts_with('.')) {
                                if let (Some(mj @ Mem::Rv(_)), Some(sym)) = (self.mem_operand(strip_casts(y)), self.sym_address(s)) {
                                    self.ev(o);
                                    let r = self.to_reg();
                                    self.emit("MOVW", &format!("A, {}", mj.fmt()));
                                    self.load_const(disp as i64, 2, false);
                                    self.emit("ADDW", "A");
                                    self.emit("ADDW", &format!("A, RW{}", r));
                                    self.emit("ADDW", &format!("A, #{}", sym));
                                    return Mem::AtA;
                                }
                            }
                            if matches!(&s.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global)) && const_of(o).is_none() && !o.ty.is_ptr() && const_of(y).is_none() && !y.ty.is_ptr() && o.ty.size(&self.m) == 2 && y.ty.size(&self.m) == 2 {
                                let sum = Expr { kind: ExprKind::Bin(BinOp::Add, o.clone(), y.clone()), ty: o.ty.clone(), line: base.line };
                                nb = Some(Expr { kind: ExprKind::Bin(BinOp::Add, s.clone(), Box::new(sum)), ty: base.ty.clone(), line: base.line });
                            }
                        }
                    }
                }
                // (a kept global's address and a register index, a
                // displacement: the index and displacement summed, the
                // address added)
                if std::env::var("NOGPK").is_err() && nb.is_none() && disp > 0 && self.level() >= 1 {
                    if let ExprKind::Bin(BinOp::Add, p, q) = &base.kind {
                        if let (true, Some(mp @ Mem::Rv(_)), Some(mq @ Mem::Rv(_))) = (matches!(&strip_casts(p).kind, ExprKind::Var(v) if &*v.borrow().name == ".g"), self.mem_operand(strip_casts(p)), self.mem_operand(strip_casts(q))) {
                            if !matches!(&strip_casts(q).kind, ExprKind::Var(v) if &*v.borrow().name == ".g") {
                                self.emit("MOVW", &format!("A, {}", mq.fmt()));
                                self.load_const(disp as i64, 2, false);
                                self.emit("ADDW", "A");
                                self.emit("ADDW", &format!("A, {}", mp.fmt()));
                                return Mem::AtA;
                            }
                        }
                    }
                }
                match &nb {
                    Some(b) => self.ev(b),
                    None => self.ev(base),
                }
                let disp = self.fold_disp(disp);
                if disp == 0 {
                    return Mem::AtA;
                }
                let r = self.to_reg();
                Mem::Reg(r as u8, disp)
            }
            ExprKind::Member(b, _, off, _) => {
                // p->m: the pointer straight into a register
                if let Some((pb, d)) = ptr_disp(b) {
                    if !pb.ty.is_far_ptr(&self.m) && *off as i32 + d != 0 && self.mem_operand(b).is_none() {
                        if let Some(pm) = self.mem_operand(pb) {
                            let r = self.rt;
                            self.use_reg(r);
                            self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
                            return Mem::Reg(r as u8, *off as i32 + d);
                        }
                    }
                }
                // a loaded pointer: the member's offset added in A
                if let (Some((pb, d)), false) = (ptr_disp(b), self.mem_operand(b).is_some()) {
                    let loaded = matches!(strip_casts(pb).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None) | ExprKind::Call(..));
                    let k = *off as i32 + d;
                    if loaded && k != 0 && !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_none() {
                        self.ev(pb);
                        if (0..=15).contains(&k) {
                            self.emit("MOVN", &format!("A, #{}", k));
                            self.emit("ADDW", "A");
                        } else {
                            self.emit("ADDW", &format!("A, #{}", k));
                        }
                        return Mem::AtA;
                    }
                }
                let m = match self.mem_operand(b) {
                    Some(m) => m,
                    None => {
                        // a long member of a far struct: reached through ADB
                        let saved = self.adb_long;
                        self.adb_long = e.ty.size(&self.m) == 4 && !e.ty.is_struct();
                        let fold = self.level() >= 1 && *off > 0 && matches!(b.kind, ExprKind::Deref(_)) && std::env::var("NOFMOFF").is_err();
                        if fold {
                            self.far_member_off = Some(*off as i32);
                            self.far_member_used = false;
                        }
                        let m = self.address_operand(b);
                        self.far_member_off = None;
                        self.adb_long = saved;
                        if fold && std::mem::take(&mut self.far_member_used) {
                            return m;
                        }
                        // (a pointer read through a far pointer: the
                        // member's offset added to it there)
                        let n = self.out.len();
                        if let Mem::RegL(r, 0) = m {
                            if *off > 0 && n >= 2 && std::env::var("NOADBADDD").is_err()
                                && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOVL" && *a == format!("RL{}, A", r))
                                && matches!(&self.out[n - 2], Line::Ins(o, a) if o == "MOVL" && a.starts_with("A, ADB:@RW"))
                            {
                                let mv = self.out.pop().unwrap();
                                let Some(Line::Ins(_, a)) = self.out.pop() else { unreachable!() };
                                self.load_const(*off as i64, 4, false);
                                self.emit("ADDL", &a);
                                self.out.push(mv);
                                return Mem::RegL(r, 0);
                            }
                        }
                        m
                    }
                };
                match m {
                    Mem::AtA => {
                        // (optimized: added to the symbol just added)
                        let off = if std::env::var("NOMFOLD").is_err() { self.fold_disp(*off as i32) } else { *off as i32 };
                        if off == 0 {
                            return Mem::AtA;
                        }
                        let r = self.to_reg();
                        Mem::Reg(r as u8, off)
                    }
                    // (a row kept for an if, at a member's offset: the
                    // element's address by MOVEA, the offset as the
                    // displacement)
                    Mem::Ix(r, sym) if r >= 0x80 && *off != 0 && (r & 0x7f) < 4 && std::env::var("NOCSBELSM").is_err() && {
                        let mut hit = false;
                        if let ExprKind::Deref(p) = &strip_casts(b).kind {
                            crate::ast::walk_expr(p, &mut |x| if let ExprKind::Var(v) = &x.kind { if &*v.borrow().name == ".csb" && crate::opt::CSB_ELSE.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v))) { hit = true; } });
                        }
                        hit
                    } => {
                        let t = self.rt;
                        self.use_reg(t);
                        self.emit("MOVEA", &format!("RW{}, @VW{}+{}", t, r & 0x7f, sym));
                        Mem::Reg(t as u8, *off as i32)
                    }
                    m => m.offset(*off as i32),
                }
            }
            ExprKind::Var(v) => {
                // far variable
                let vb = v.borrow();
                let name = format!("_{}", vb.name);
                drop(vb);
                self.emit("MOVL", &format!("A, #{}", name));
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                Mem::RegL(0, 0)
            }
            _ => {
                self.ev(e);
                Mem::AtA
            }
        }
    }

    /// x *= r, x /= r, x %= r with x (a byte or word) at an address in a
    /// register.
    fn muldiv_at(&mut self, bop: BinOp, m: &Mem, ty: &Ty, r: &Expr) {
        self.muldiv_to(bop, m, ty, r, m)
    }

    /// As muldiv_at, the result stored at `st`.
    fn muldiv_to(&mut self, bop: BinOp, m: &Mem, ty: &Ty, r: &Expr, st: &Mem) {
        let sr = strip_casts(r);
        let word = |t: &Ty| t.size(&Model::default()) == 2;
        let unsigned = (word(ty) && !ty.is_signed()) || (word(&sr.ty) && !sr.ty.is_signed());
        let next = match m {
            Mem::Reg(a, _) => next_reg(*a as usize),
            _ => self.rt,
        };
        let saved = self.rt;
        let rm = self.mem_operand(sr).filter(|_| word(&sr.ty));
        let k = const_of(r);
        match bop {
            BinOp::Mul => {
                if let Some(k) = k.filter(|k| *k > 0 && k & (k - 1) == 0) {
                    self.load_mem(m, ty);
                    self.shift_n("LSLW", k.trailing_zeros());
                } else if let (Some(k), true) = (k, word(ty)) {
                    self.load_const(k, 2, false);
                    self.emit("MULUW", &format!("A, {}", m.fmt()));
                } else if let (Some(rm), true) = (rm, word(ty)) {
                    self.load_mem(m, ty);
                    self.emit("MULUW", &format!("A, {}", rm.fmt()));
                } else if word(ty) && word(&sr.ty) && ptr_disp(sr).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some()) {
                    // a word through a pointer: its pointer in the next register
                    self.rt = next;
                    let m2 = self.reg_address(sr).unwrap();
                    self.rt = saved;
                    self.load_mem(m, ty);
                    self.emit("MULUW", &format!("A, {}", m2.fmt()));
                } else {
                    self.rt = self.rt.max(next);
                    self.ev(r);
                    self.rt = saved;
                    if word(ty) {
                        self.emit("MULUW", &format!("A, {}", m.fmt()));
                    } else {
                        self.load_mem(m, ty);
                        self.emit("MULUW", "A");
                    }
                }
            }
            _ if !unsigned => {
                self.load_mem(m, ty);
                self.rt = self.rt.max(next);
                self.ev(r);
                self.rt = saved;
                let h = if bop == BinOp::Div { "DIVW" } else { "MODW" };
                self.helper(h);
                let c = self.call_op();
                self.emit(c, h);
            }
            _ => {
                // the divisor in the next register
                self.use_reg(next);
                match (rm, k) {
                    (Some(rm), _) => self.emit("MOVW", &format!("RW{}, {}", next, rm.fmt())),
                    (None, Some(k)) if (k as u16) > 255 => self.emit("MOVW", &format!("RW{}, #{}", next, k as u16)),
                    _ => {
                        self.rt = self.rt.max(next_reg(next));
                        self.ev(r);
                        self.rt = saved;
                        self.emit("MOVW", &format!("RW{}, A", next));
                    }
                }
                self.load_mem(m, ty);
                self.emit0("ZEXTW");
                self.emit("DIVUW", &format!("A, RW{}", next));
                if bop == BinOp::Mod {
                    self.emit("MOVW", &format!("A, RW{}", next));
                }
            }
        }
        self.store_mem(st, ty);
    }

    /// Evaluates `e` without touching the register an address `m` is in.
    fn ev_past(&mut self, m: &Mem, e: &Expr) {
        let saved = self.rt;
        if let Mem::Reg(a, _) | Mem::RegL(a, _) = m {
            let n = if matches!(m, Mem::RegL(..)) { next_reg(next_reg(*a as usize)) } else { next_reg(*a as usize) };
            self.rt = self.rt.max(n);
        }
        self.ev(e);
        self.rt = saved;
    }

    /// The frame temporary receiving the result of a call returning a struct.
    fn ctemp(&self, e: &Expr) -> Option<i32> {
        let e = strip_casts(e);
        if !matches!(e.kind, ExprKind::Call(..)) || !e.ty.is_struct() {
            return None;
        }
        self.f.as_ref()?.ctemp_offs.get(&(e as *const Expr)).copied()
    }

    fn address_of(&mut self, x: &Expr) {
        if let Some(t) = self.ctemp(x) {
            // a call returning a struct: made, then its temporary
            self.call(strip_casts(x));
            self.emit("MOVEA", &format!("A, {}", Mem::Frame(t).fmt()));
            return;
        }
        match &x.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.global || vb.storage == Storage::Static {
                    let name = match self.static_labels.get(&vb.id) {
                        Some(l) => l.clone(),
                        None => format!("_{}", vb.name),
                    };
                    let far = space_of(&vb.ty) == Space::Far || space_of(&vb.ty) == Space::Dir && self.m.far_data || (vb.ty.is_func() && self.m.far_code);
                    drop(vb);
                    if far {
                        self.emit("MOVL", &format!("A, #{}", name));
                    } else {
                        self.emit("MOVW", &format!("A, #{}", name));
                    }
                } else {
                    let o = vb.offset;
                    drop(vb);
                    self.emit("MOVEA", &format!("A, @RW3+{}", o));
                }
            }
            ExprKind::Str(id) => {
                let k = self.ls_of(*id);
                let op = if self.m.far_data { "MOVL" } else { "MOVW" };
                self.emit(op, &format!("A, #LS_{}", k));
            }
            ExprKind::Deref(p) => {
                // (an element at a kept index register: its address made
                // in one)
                if std::env::var("NOAOFRV").is_err() && self.level() >= 1 && !p.ty.is_far_ptr(&self.m) {
                    let (b, d) = split_disp(p);
                    if let ExprKind::Bin(BinOp::Add, sa, ia) = &b.kind {
                        if let (Some(sym), Some(Mem::Rv(r))) = (self.sym_address(sa), self.mem_operand(strip_casts(ia)).filter(|_| strip_casts(ia).ty.size(&self.m) == 2)) {
                            self.use_reg(r as usize);
                            self.emit("MOVEA", &format!("A, @{}+{}", Mem::Rv(r).fmt(), fmt_sym_off(&sym, d as i64)));
                            return;
                        }
                    }
                }
                self.ev(p)
            }
            ExprKind::Member(b, _, off, _) if std::env::var("NOAOFRV").is_err() && self.level() >= 1 && matches!(&b.kind, ExprKind::Deref(p) if !p.ty.is_far_ptr(&self.m) && matches!(&split_disp(p).0.kind, ExprKind::Bin(BinOp::Add, sa, ia) if self.sym_address(sa).is_some() && matches!(self.mem_operand(strip_casts(ia)), Some(Mem::Rv(_))) && strip_casts(ia).ty.size(&self.m) == 2)) => {
                let ExprKind::Deref(p) = &b.kind else { unreachable!() };
                let (bb, d) = split_disp(p);
                let ExprKind::Bin(_, sa, ia) = &bb.kind else { unreachable!() };
                let sym = self.sym_address(sa).unwrap();
                let Some(Mem::Rv(r)) = self.mem_operand(strip_casts(ia)) else { unreachable!() };
                self.use_reg(r as usize);
                self.emit("MOVEA", &format!("A, @{}+{}", Mem::Rv(r).fmt(), fmt_sym_off(&sym, d as i64 + *off as i64)));
            }
            ExprKind::Member(b, _, off, _) => {
                // (an element at a kept index register: its address made
                // in one)
                if std::env::var("NOAOFRV").is_err() && self.level() >= 1 && !x.ty.is_far_ptr(&self.m) {
                    if let Some(m @ Mem::Ix(..)) = self.mem_operand(x).filter(|m| { let f = m.fmt(); f.starts_with("@VW") && f.contains("+_") }) {
                        self.emit("MOVEA", &format!("A, {}", m.fmt()));
                        return;
                    }
                }
                self.address_of(b);
                if *off != 0 {
                    self.load_const(*off as i64, 2, false);
                    self.emit("ADDW", "A");
                }
            }
            _ => self.ev(x),
        }
    }

    fn cast(&mut self, x: &Expr, to: &Ty) {
        let from = &x.ty;
        let fs = from.size(&self.m);
        let ts = to.size(&self.m);
        if let ExprKind::Const(k) = x.kind {
            self.load_const(crate::parse::wrap(k, to), ts.max(2), to.is_signed());
            return;
        }
        if self.narrow_loads && ts == 1 && fs == 1 && to.is_signed() != from.is_signed() {
            // a byte read as the target type
            if let Some(m) = self.mem_operand(x) {
                self.load_mem(&m, to);
                return;
            }
        }
        // optimized: an unsigned byte promoted to int, then to a long: zero-extended
        if self.level() >= 1 && fs == 2 && ts == 4 && std::env::var("NOZXL").is_err() {
            if let ExprKind::Cast(y, _) = &x.kind {
                if y.ty.size(&self.m) == 1 && !y.ty.is_signed() && !y.ty.is_float() {
                    self.ev(x);
                    self.emit0("ZEXTW");
                    return;
                }
            }
        }
        if fs == 1 && ts >= 2 {
            // a byte re-typed by a cast, then widened: extended as the cast type
            let mut y = x;
            while let ExprKind::Cast(z, _) = &y.kind {
                if z.ty.size(&self.m) != 1 {
                    break;
                }
                y = z;
            }
            // a computed word narrowed then widened: extended
            if let ExprKind::Cast(z, _) = &x.kind {
                let c = strip_casts(z);
                if z.ty.size(&self.m) == 2 && !matches!(c.kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Member(..) | ExprKind::Deref(_) | ExprKind::Call(..)) && self.level() >= 1 && std::env::var("NOCZX").is_err() {
                    let ext = if from.is_signed() { "EXT" } else { "ZEXT" };
                    if x.line & crate::opt::SUBST_MARK != 0 {
                        self.before_line(|g| {
                            g.ev_in(z);
                            g.emit0(ext);
                        });
                    } else {
                        self.ev(z);
                        self.emit0(ext);
                    }
                    if ts == 4 {
                        self.emit0(if from.is_signed() { "EXTW" } else { "ZEXTW" });
                    }
                    return;
                }
            }
            if !std::ptr::eq(y, x) && y.ty.is_signed() != from.is_signed() {
                match self.mem_operand(y) {
                    Some(m) => self.load_mem(&m, from),
                    None => {
                        self.ev(y);
                        self.emit0(if from.is_signed() { "EXT" } else { "ZEXT" });
                    }
                }
                if ts == 4 {
                    self.emit0(if from.is_signed() { "EXTW" } else { "ZEXTW" });
                }
                return;
            }
        }
        if ts <= 2 && fs == 4 && matches!(x.kind, ExprKind::Member(_, _, _, Some(_))) {
            self.narrow_field = true;
            self.ev(x);
            self.narrow_field = false;
            return;
        }
        if ts == 2 && fs == 4 {
            if let ExprKind::Bin(BinOp::Shr, a, b) = &x.kind {
                if const_of(b) == Some(16) {
                    // the high word
                    self.ev(a);
                    self.emit0("SWAPW");
                    return;
                }
            }
        }
        if ts == 1 && fs == 2 {
            if let Some(m @ Mem::Sym(..)) = self.mem_operand(x) {
                self.load_mem(&m, to);
                return;
            }
            if self.narrow_loads && !to.is_signed() {
                if let Some((o, a, k)) = byte_step(x) {
                    // a byte add of a small constant (to an unsigned byte)
                    self.ev(a);
                    self.emit(if o == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k));
                    return;
                }
            }
            // (a kept temporary's word narrowed for a byte argument: extended)
            if self.narrow_loads && std::env::var("NOCZXCSE").is_err() && self.level() >= 1 && !to.is_signed() && matches!(&x.kind, ExprKind::Var(v) if &*v.borrow().name == ".ct") {
                self.ev(x);
                self.emit0("ZEXT");
                return;
            }
            if self.narrow_loads && narrow_source(x) {
                // a byte read of the word
                if let Some(m) = self.mem_operand(x) {
                    self.load_mem(&m, to);
                    return;
                }
                if matches!(x.kind, ExprKind::Deref(_) | ExprKind::Member(..)) && !x.ty.is_far_ptr(&self.m) {
                    let m = self.read_operand(x);
                    self.read_mem(&m, to);
                    return;
                }
            }
            if let ExprKind::Bin(BinOp::Shr, a, b) = &x.kind {
                if const_of(b) == Some(8) {
                    self.ev(a);
                    self.emit0("SWAP");
                    return;
                }
            }
        }
        // (optimized: a word less a constant, made long: the constant's
        // negative added)
        if ts == 4 && fs == 2 && from.is_signed() && (1..4).contains(&self.level()) && std::env::var("NOSUBNEG").is_err() {
            if let ExprKind::Bin(BinOp::Sub, a, k) = &x.kind {
                if let Some(k) = const_of(k) {
                    if k > 0 {
                        self.ev(a);
                        self.emit("ADDW", &format!("A, #{}", -k));
                        self.emit0("EXTW");
                        return;
                    }
                }
            }
        }
        self.ev(x);
        if ts == 4 && fs < 4 {
            if from.is_signed() {
                self.emit0("EXTW");
            } else {
                self.emit0("ZEXTW");
            }
        }
    }

    fn binop(&mut self, op: BinOp, a: &Expr, b: &Expr, ty: &Ty, whole: &Expr) {
        let sz = ty.size(&self.m);
        // optimized: a computed value and a local in a register (a byte one
        // held as a word): the value, then the register added
        if self.level() >= 1 && sz == 2 && op == BinOp::Add && std::env::var("NORVADD").is_err() {
            let rv = |g: &mut Self, x: &Expr| -> Option<u8> {
                let sx = strip_casts(x);
                if !matches!(sx.kind, ExprKind::Var(_)) || sx.ty.size(&g.m) == 1 && sx.ty.is_signed() && x.ty.size(&g.m) == 2 {
                    return None;
                }
                if let Some(Mem::Rv(r)) = g.mem_operand(sx) { Some(r) } else { None }
            };
            let pick = match (rv(self, a), rv(self, b)) {
                (Some(r), None) if !self.is_simple(b) => Some((r, b)),
                (None, Some(r)) if !self.is_simple(a) => Some((r, a)),
                _ => None,
            };
            if let Some((r, other)) = pick {
                // (a pointer in a register, the index set into one: set,
                // then the pointer read and the index added)
                if std::env::var("NOGPK").is_err() && whole.ty.is_ptr() {
                    if let ExprKind::Assign(None, t, _) = &strip_casts(other).kind {
                        if let Some(mt @ Mem::Rv(_)) = self.mem_operand(strip_casts(t)) {
                            self.ev(other);
                            self.use_reg(r as usize);
                            self.emit("MOVW", &format!("A, {}", Mem::Rv(r).fmt()));
                            self.emit("ADDW", &format!("A, {}", mt.fmt()));
                            return;
                        }
                    }
                }
                self.ev(other);
                self.use_reg(r as usize);
                self.emit("ADDW", &format!("A, {}", Mem::Rv(r).fmt()));
                return;
            }
        }
        // (a frame temporary set as the right operand: the left value
        // held, the temporary set, then read as the operand)
        if self.level() >= 1 && sz == 2 && op == BinOp::Add && std::env::var("NOCSFADD").is_err() {
            if let ExprKind::Assign(None, t, rr) = &strip_casts(b).kind {
                if matches!(&strip_casts(t).kind, ExprKind::Var(v) if &*v.borrow().name == ".csf") && t.ty.size(&self.m) == 2 {
                    if let Some(mt) = self.mem_operand(strip_casts(t)) {
                        if !matches!(mt, Mem::Rv(_)) {
                            self.ev(a);
                            let r = self.rt;
                            self.use_reg(r);
                            self.emit("MOVW", &format!("RW{}, A", r));
                            self.bump(1);
                            self.ev(rr);
                            self.store_mem(&mt, &t.ty);
                            self.unbump(1);
                            self.emit("MOVW", &format!("A, RW{}", r));
                            self.emit("ADDW", &format!("A, {}", mt.fmt()));
                            return;
                        }
                    }
                }
            }
        }
        // (two byte locals in registers subtracted: the right one the
        // operand)
        if std::env::var("NOSUBRV").is_err() && self.level() >= 1 && sz == 2 && op == BinOp::Sub {
            let (sa, sb) = (strip_casts(a), strip_casts(b));
            if let (ExprKind::Var(_), ExprKind::Var(_), Some(Mem::Rv(_)), Some(mb @ Mem::Rv(_))) = (&sa.kind, &sb.kind, self.mem_operand(sa), self.mem_operand(sb)) {
                if sa.ty.size(&self.m) == 1 && sb.ty.size(&self.m) == 1 && !sa.ty.is_signed() && !sb.ty.is_signed() {
                    self.ev(a);
                    self.emit("SUBW", &format!("A, {}", mb.fmt()));
                    return;
                }
            }
        }
        if self.m.far_data && sz == 2 && matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) && !self.is_simple(b) && locals_only(b) {
            // far data: a far variable on the left of a computed right side:
            // its bank first
            if let Some(Mem::Sym(n, _, Space::Far)) = self.mem_operand(strip_casts(a)) {
                self.emit("\u{1}BANK", &format!("ADB:{}", n));
            }
        }
        if sz == 2 && matches!(op, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) {
            if let Some((ma, mb, ta, tb)) = self.far_pair(a, b, false) {
                self.load_mem(&mb, &tb);
                self.load_mem(&ma, &ta);
                self.emit(rmw_ins(op, 2), "A");
                return;
            }
        }
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) && sz == 2
            && matches!(a.kind, ExprKind::Cond(..)) && matches!(b.kind, ExprKind::Cond(..))
        {
            // two ?: values: each in its temporary, then the first operated on by the second
            let t1 = self.cond_to_temp(a);
            let t2 = self.cond_to_temp(b);
            self.load_mem(&t1, &a.ty);
            let ins = match op {
                BinOp::Add => "ADDW",
                BinOp::Sub => "SUBW",
                BinOp::And => "ANDW",
                BinOp::Or => "ORW",
                _ => "XORW",
            };
            self.emit(ins, &format!("A, {}", t2.fmt()));
            return;
        }
        if matches!(op, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) && cond_spill_left(a, b).is_some() && sz >= 2 {
            // a computed left side spilled while the ?: is evaluated
            // (its slot after those of what the ?: holds)
            let sp = self.spill_slot_n(1 + inner_temps(strip_casts(b)));
            self.ev(a);
            self.store_mem(&sp, &a.ty);
            let ins = match op {
                BinOp::Add => "ADD",
                BinOp::And => "AND",
                BinOp::Or => "OR",
                _ => "XOR",
            };
            let ins = format!("{}{}", ins, if sz == 4 { "L" } else { "W" });
            let c = strip_casts(b);
            if c.ty.size(&self.m) == sz {
                // no conversion: the spilled value, the ?: one as the operand
                let t = self.cond_to_temp(c);
                self.f.as_mut().unwrap().temp_next += 1;
                self.load_mem(&sp, &a.ty);
                self.emit(&ins, &format!("A, {}", t.fmt()));
                return;
            }
            self.ev(b);
            self.f.as_mut().unwrap().temp_next += 1;
            self.emit(&ins, &format!("A, {}", sp.fmt()));
            return;
        }
        if op == BinOp::Lt && const_of(b) == Some(0) && a.ty.size(&self.m) == 2 && a.ty.is_signed() && !a.ty.is_float() {
            // a signed word < 0: its sign bit
            self.ev(a);
            self.emit("MOV", "R0, #15");
            self.emit("LSRW", "A, R0");
            return;
        }
        if is_cmp(op) {
            let saved = self.value_cmp;
            self.value_cmp = true;
            self.compare(op, a, b, true, "L_VALUE");
            self.value_cmp = saved;
            if let Some(Line::Br(bop, pre, t)) = self.out.last() {
                if t == "L_VALUE" && pre.is_empty() {
                    let bop = bop.clone();
                    self.out.pop();
                    self.emit0("NCC");
                    self.emit("MOVN", "A, #1");
                    let l = self.new_local_label();
                    self.br(&bop, &l);
                    self.emit("MOVN", "A, #0");
                    self.label(&l);
                    return;
                }
            }
        }
        if op == BinOp::LAnd || op == BinOp::LOr {
            // a frame temporary set to 0, then to 1 when true
            let f = self.f.as_mut().unwrap();
            let k = f.temp_next.min(f.temp_sizes.len().saturating_sub(1));
            let off: u32 = f.temp_sizes.get(k..).map(|x| x.iter().sum()).unwrap_or(3);
            let t = Mem::Frame(-(off.max(2) as i32));
            f.temp_next += 1;
            self.emit("MOVN", "A, #0");
            self.emit("MOVW", &format!("{}, A", t.fmt()));
            let ltrue = self.new_label();
            let lfalse = self.new_label();
            self.cond_other = Some(ltrue.clone());
            self.cond(whole, false, &lfalse);
            self.cond_other = None;
            self.label(&ltrue);
            self.emit("MOVN", "A, #1");
            self.emit("MOVW", &format!("{}, A", t.fmt()));
            self.label(&lfalse);
            self.emit("MOVW", &format!("A, {}", t.fmt()));
            return;
        }
        if is_cmp(op) {
            // value of a condition: 1/0
            let lf = self.new_local_label();
            let _ = lf;
            let lfalse = self.new_label();
            let lend = self.new_label();
            self.cond(whole, false, &lfalse);
            self.emit("MOVN", "A, #1");
            self.br("BRA", &lend);
            self.label(&lfalse);
            self.emit("MOVN", "A, #0");
            self.label(&lend);
            return;
        }
        let w = if sz == 4 { "L" } else { "W" };
        // x | 0 and x * 1 are x
        if (op == BinOp::Or && const_of(b) == Some(0) || op == BinOp::Mul && const_of(b) == Some(1)) && sz <= 2 {
            self.ev(a);
            return;
        }
        match op {
            BinOp::Mul => {
                if sz == 4 {
                    if let Some(c) = const_of(b) {
                        // (-O 1: a variable's index shifted as a long; a
                        // computed one as a word)
                        let wordsh = self.level() == 0 || std::env::var("NOSCALELSLL").is_ok() || matches!(strip_casts(a).kind, ExprKind::Bin(..));
                        if c == 2 && b.ty.tdef.as_deref() == Some("$scale") && wordsh {
                            self.ev(a);
                            self.emit("LSLW", "A");
                            return;
                        }
                        if c > 0 && (c & (c - 1)) == 0 {
                            self.ev(a);
                            self.shift_n("LSLL", c.trailing_zeros());
                            return;
                        }
                    }
                    if !calls_helper(a) && !calls_helper(b) && self.long_ptr_operands(a, b) {
                        let h = if ty.is_signed() { "MULL" } else { "MULUL" };
                        self.call_helper(h);
                        return;
                    }
                    // (far data: an element read at a helper-computed
                    // address times a constant: the address (RL0), the
                    // constant (RL2), then the element)
                    if self.m.far_data && self.rt == 0 && const_of(b).is_some() && std::env::var("NOMULADDR").is_err() {
                        if let ExprKind::Cast(inner, _) = &a.kind {
                            let so = strip_casts(a);
                            if inner.ty.size(&self.m) <= 2 && so.ty.size(&self.m) <= 2 && matches!(so.kind, ExprKind::Member(_, _, _, None) | ExprKind::Deref(_)) && calls_helper(so) && !has_call(so) {
                                let m = self.address_operand(so);
                                if let Mem::RegL(0, _) = m {
                                    let tm = self.taken_mask;
                                    self.taken_mask |= 0x03;
                                    self.ev(b);
                                    self.use_reg(4);
                                    self.use_reg(5);
                                    self.emit("MOVL", "RL2, A");
                                    self.load_mem(&m, &so.ty);
                                    self.taken_mask = tm;
                                    self.emit0(if inner.ty.is_signed() { "EXTW" } else { "ZEXTW" });
                                    let h = if ty.is_signed() { "MULL" } else { "MULUL" };
                                    self.helper(h);
                                    let c = self.call_op();
                                    self.emit(c, h);
                                    return;
                                }
                                self.emit("???", "mul address");
                            }
                        }
                    }
                    // a computed operand first (into RL2), the constant last
                    let mut core = a;
                    while let ExprKind::Cast(x, _) = &core.kind {
                        core = x;
                    }
                    // (a value left in A: first too)
                    let held = std::env::var("NOFLMUL").is_err() && matches!(self.mem_operand(strip_casts(core)), Some(Mem::InA));
                    let (x, y) = if const_of(b).is_some() && (!self.is_simple(core) || held) { (a, b) } else { (b, a) };
                    if calls_helper(y) && !calls_helper(x) && self.rt == 0 {
                        // an operand that calls a helper: first, kept in RL0
                        self.ev(y);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(x);
                        self.rt = 0;
                        self.emit("MOVL", "RL2, A");
                        self.emit("MOVL", "A, RL0");
                    } else if self.rt == 0 && touches_rl2(y) {
                        // the other one would use RL2's registers: the first kept in RL0
                        self.ev(x);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(y);
                        self.rt = 0;
                        self.emit("MOVL", "RL2, A");
                        self.emit("MOVL", "A, RL0");
                    } else {
                        self.ev(x);
                        self.emit("MOVL", "RL2, A");
                        let tm = self.taken_mask;
                        self.taken_mask |= 0x30;
                        self.ev(y);
                        self.taken_mask = tm;
                    }
                    // (optimized: a far index scaled as a signed long)
                    let scaled = self.level() >= 1 && [a, b].iter().any(|x| matches!(x.ty.tdef.as_deref(), Some("$scale" | "$scalu"))) && std::env::var("NOMULL").is_err();
                    let h = if ty.is_signed() || scaled { "MULL" } else { "MULUL" };
                    self.helper(h);
                    let c = self.call_op();
                    self.emit(c, h);
                    return;
                }
                // constant first
                let (k, other) = if const_of(b).is_some() { (b, a) } else { (a, b) };
                if const_of(k).map_or(false, |c| !(c > 0 && (c & (c - 1)) == 0))
                    && matches!(strip_casts(other).kind, ExprKind::Member(_, _, _, None) | ExprKind::Deref(_))
                    && !self.is_simple(other)
                {
                    // the operand's address first, then the constant, then the load
                    let so = strip_casts(other);
                    let m = self.address_operand(so);
                    if let Mem::Reg(..) = m {
                        self.ev(k);
                        self.load_mem(&m, &so.ty);
                        self.emit("MULUW", "A");
                        return;
                    }
                    self.load_mem(&m, &so.ty);
                    let r = self.to_reg();
                    self.bump(1);
                    self.ev(k);
                    self.unbump(1);
                    self.emit("MULUW", &format!("A, RW{}", r));
                    return;
                }
                if const_of(a).is_none() && const_of(b).is_none() {
                    let wm = |g: &mut Self, e: &Expr| {
                        let se = strip_casts(e);
                        if se.ty.size(&g.m) == 2 { g.mem_operand(se) } else { None }
                    };
                    let (am, bm) = (wm(self, a), wm(self, b));
                    let sb = strip_casts(b);
                    let byte_load = am.is_none() && strip_casts(a).ty.size(&self.m) == 1 && self.mem_operand(strip_casts(a)).is_some();
                    if (am.is_some() || byte_load) && bm.is_none() && sb.ty.size(&self.m) == 2
                        && ptr_disp(sb).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some())
                        && !matches!(sb.kind, ExprKind::Member(_, _, _, Some(_)))
                    {
                        // a word through a pointer on the right: its pointer
                        // in a register (after a byte left side, before a
                        // word one), then the multiply from memory
                        if byte_load {
                            self.ev(a);
                        }
                        if let Some(mb) = self.reg_address(sb) {
                            if !byte_load {
                                self.ev(a);
                            }
                            self.emit("MULUW", &format!("A, {}", mb.fmt()));
                            return;
                        }
                    }
                    if let (Some(m), None) = (&am, &bm) {
                        // a word in memory on the left: in the instruction
                        self.ev(b);
                        self.emit("MULUW", &format!("A, {}", m.fmt()));
                        return;
                    }
                    if am.is_none() && bm.is_none() && self.is_simple(a) && is_load(strip_casts(a)) {
                        // a plain load on the left: the right side first
                        self.ev(b);
                        self.ev(a);
                        self.emit("MULUW", "A");
                        return;
                    }
                }
                if const_of(k).map_or(true, |c| !(c > 0 && (c & (c - 1)) == 0)) && !self.is_simple(other) && self.is_simple(k) {
                    // the computed operand first, kept in a register
                    self.ev(other);
                    let r = self.to_reg();
                    self.bump(1);
                    self.ev(k);
                    self.unbump(1);
                    self.emit("MULUW", &format!("A, RW{}", r));
                    return;
                }
                if let Some(c) = const_of(k) {
                    if c > 0 && (c & (c - 1)) == 0 && c <= 1 << 15 {
                        self.ev(other);
                        let n = c.trailing_zeros();
                        self.shift_n("LSLW", n);
                        return;
                    }
                }
                self.ev(k);
                let so = if strip_casts(other).ty.size(&self.m) == 2 { strip_casts(other) } else { other };
                let rv = match self.mem_operand(strip_casts(other)) {
                    // (optimized: a byte register is held extended)
                    Some(m @ Mem::Rv(_)) if self.level() >= 1 && !strip_casts(other).ty.is_signed() && std::env::var("NORVMUL").is_err() => Some(m),
                    _ => None,
                };
                if let Some(m) = self.mem_operand(so).filter(|_| so.ty.size(&self.m) == 2).or(rv) {
                    self.emit("MULUW", &format!("A, {}", m.fmt()));
                } else if !self.is_simple(other) {
                    let r = self.to_reg();
                    self.bump(1);
                    self.ev(other);
                    self.unbump(1);
                    self.emit("MULUW", &format!("A, RW{}", r));
                } else {
                    self.ev(other);
                    self.emit("MULUW", "A");
                }
            }
            BinOp::Div | BinOp::Mod => {
                if sz == 4 {
                    if calls_helper(a) || self.rt == 0 && touches_rl2(a) {
                        // a dividend that calls a helper: first, kept in RL0
                        // (RL3 when RW0 is taken)
                        let (lr, r0) = if self.rt == 0 { (0, 0) } else { (3, 6) };
                        self.ev(a);
                        self.use_reg(r0);
                        self.use_reg(r0 + 1);
                        self.emit("MOVL", &format!("RL{}, A", lr));
                        let saved = self.rt;
                        self.rt = if lr == 0 { 4 } else { 8 };
                        self.ev(b);
                        self.rt = saved;
                        self.emit("MOVL", "RL2, A");
                        self.emit("MOVL", &format!("A, RL{}", lr));
                    } else if self.long_ptr_operands(a, b) {
                    } else {
                        self.ev(b);
                        self.emit("MOVL", "RL2, A");
                        let tm = self.taken_mask;
                        self.taken_mask |= 0x30;
                        self.ev(a);
                        self.taken_mask = tm;
                    }
                    let h = match (op, ty.is_signed()) {
                        (BinOp::Div, true) => "DIVL",
                        (BinOp::Div, false) => "DIVUL",
                        (_, true) => "MODL",
                        (_, false) => "MODUL",
                    };
                    self.helper(h);
                    let c = self.call_op();
                    self.emit(c, h);
                    return;
                }
                if ty.is_signed() && !self.f16 {
                    self.pair(a, b);
                    let h = if op == BinOp::Div { "DIVW" } else { "MODW" };
                    self.helper(h);
                    let c = self.call_op();
                    self.emit(c, h);
                } else {
                    // (F2MC-16F: a post-incremented dividend first, its value
                    // kept in a register; the divisor moved there after)
                    if self.f16 && ty.is_signed() && matches!(strip_casts(a).kind, ExprKind::IncDec(_, false, _)) {
                        let r = self.rt;
                        self.ev(a);
                        if matches!(self.out.last(), Some(Line::Ins(o, x)) if o == "MOVW" && *x == format!("A, RW{}", r)) {
                            self.out.pop();
                        }
                        self.use_reg(r);
                        self.use_reg(r + 1);
                        self.bump(1);
                        self.ev(b);
                        self.unbump(1);
                        self.emit("MOVW", &format!("RW{}, A", r + 1));
                        self.emit("MOVW", &format!("A, RW{}", r));
                        self.emit0("EXTW");
                        self.emit("MOVW", &format!("RW{}, RW{}", r, r + 1));
                        self.emit("DIVW", &format!("A, RW{}", r));
                        if op == BinOp::Mod {
                            self.emit("MOVW", &format!("A, RW{}", r));
                        }
                        return;
                    }
                    // (a dividend through a pointer in memory: the pointer
                    // into a register first)
                    let mut pre: Option<Mem> = None;
                    if self.f16 && ty.is_signed() {
                        let sa = strip_casts(a);
                        if self.mem_operand(sa).is_none() {
                            if let Some((pb, d)) = ptr_disp(sa) {
                                if !pb.ty.is_far_ptr(&self.m) {
                                    if let Some(pm) = self.mem_operand(pb) {
                                        let r = self.rt;
                                        self.use_reg(r);
                                        self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
                                        self.bump(1);
                                        pre = Some(Mem::Reg(r as u8, d));
                                    }
                                }
                            }
                        }
                    }
                    // the divisor in the next free register (RW0 if none held)
                    let r = self.rt;
                    self.use_reg(r);
                    match const_of(b) {
                        // a divisor beyond MOVN straight into the register
                        Some(k) if (k as u16) > 255 => self.emit("MOVW", &format!("RW{}, #{}", r, k as u16)),
                        _ => {
                            self.ev(b);
                            self.emit("MOVW", &format!("RW{}, A", r));
                        }
                    }
                    self.bump(1);
                    match &pre {
                        Some(m) => {
                            let m = m.clone();
                            let sa = strip_casts(a);
                            // (MOV zero-extends, MOVX sign-extends a byte)
                            self.load_mem(&m, &sa.ty);
                        }
                        None => self.ev(a),
                    }
                    self.unbump(1);
                    if pre.is_some() {
                        self.unbump(1);
                    }
                    // (F2MC-16F: a signed divide instruction)
                    let s = ty.is_signed();
                    self.emit0(if s { "EXTW" } else { "ZEXTW" });
                    self.emit(if s { "DIVW" } else { "DIVUW" }, &format!("A, RW{}", r));
                    if op == BinOp::Mod {
                        self.emit("MOVW", &format!("A, RW{}", r));
                    }
                }
            }
            BinOp::Shl | BinOp::Shr => {
                let ins = match (op, ty.is_signed()) {
                    (BinOp::Shl, _) => "LSL",
                    (_, true) => "ASR",
                    (_, false) => "LSR",
                };
                if let Some(n) = const_of(b) {
                    if sz == 2 && n == 8 {
                        if op == BinOp::Shl {
                            // only the low byte matters
                            match self.mem_operand(a) {
                                Some(m) => self.emit("MOV", &format!("A, {}", m.fmt_pref())),
                                None => self.ev(a),
                            }
                            self.emit0("SWAP");
                        } else {
                            self.ev(a);
                            self.emit0("SWAP");
                            self.emit0(if ty.is_signed() { "EXT" } else { "ZEXT" });
                        }
                        return;
                    }
                    if sz == 4 && n == 16 {
                        // the halves swapped
                        self.ev(a);
                        if op == BinOp::Shl {
                            self.emit0("ZEXTW");
                            self.emit0("SWAPW");
                        } else {
                            self.emit0("SWAPW");
                            self.emit0(if ty.is_signed() { "EXTW" } else { "ZEXTW" });
                        }
                        return;
                    }
                    self.ev(a);
                    self.shift_n(&format!("{}{}", ins, w), n as u32);
                    return;
                }
                let sh = format!("{}{}", ins, w);
                let r = self.rt;
                if sz == 4 {
                    if self.mem_operand(strip_casts(a)).is_some() && strip_casts(a).ty.size(&self.m) == 4 {
                        // the count straight into RW4 (R0)
                        self.ev(b);
                        self.emit("MOVW", "RW4, A");
                        self.ev(a);
                    } else {
                        self.ev(a);
                        self.use_reg(r);
                        self.use_reg(r + 1);
                        self.emit("MOVL", &format!("RL{}, A", r / 2));
                        self.bump(2);
                        self.ev(b);
                        self.unbump(2);
                        self.emit("MOVW", "RW4, A");
                        self.emit("MOVL", &format!("A, RL{}", r / 2));
                    }
                    self.emit(&sh, "A, R0");
                    return;
                }
                let bm = self.mem_operand(strip_casts(b)).filter(|m| strip_casts(b).ty.size(&self.m) == 2 || std::env::var("NOPCOMP").is_err() && matches!(m, Mem::Rv(_)) && !strip_casts(b).ty.is_signed());
                let am = self.mem_operand(strip_casts(a)).is_some();
                if am && (strip_casts(a).ty.size(&self.m) == 2 || bm.is_none()) && r > 4 && self.free_mask & (1 << 4) != 0 {
                    // RW4 kept free: the count straight into it
                    self.use_reg(4);
                    match bm {
                        Some(m) => self.emit("MOVW", &format!("RW4, {}", m.fmt())),
                        None => {
                            self.ev(b);
                            self.emit("MOVW", "RW4, A");
                        }
                    }
                    self.ev(a);
                } else if am && (strip_casts(a).ty.size(&self.m) == 2 || bm.is_none()) {
                    // the count first, in a register
                    self.use_reg(r);
                    match bm {
                        Some(m) => self.emit("MOVW", &format!("RW{}, {}", r, m.fmt())),
                        None => {
                            self.ev(b);
                            self.emit("MOVW", &format!("RW{}, A", r));
                        }
                    }
                    self.bump(1);
                    self.ev(a);
                    self.unbump(1);
                    if r != 4 {
                        self.emit("MOVW", &format!("RW4, RW{}", r));
                    }
                } else if let Some(m) = bm {
                    self.ev(a);
                    self.emit("MOVW", &format!("RW4, {}", m.fmt()));
                } else {
                    // both computed: each in a register
                    self.ev(a);
                    let r0 = self.to_reg();
                    self.bump(1);
                    self.ev(b);
                    let r1 = self.to_reg();
                    self.unbump(1);
                    self.emit("MOVW", &format!("A, RW{}", r0));
                    if r1 != 4 {
                        self.emit("MOVW", &format!("RW4, RW{}", r1));
                    }
                }
                self.emit(&sh, "A, R0");
            }
            BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor => {
                let ins = match op {
                    BinOp::Add => "ADD",
                    BinOp::Sub => "SUB",
                    BinOp::And => "AND",
                    BinOp::Or => "OR",
                    _ => "XOR",
                };
                if sz == 4 && matches!(op, BinOp::And | BinOp::Or | BinOp::Xor) {
                    if let Some(k) = const_of(b) {
                        // word by word
                        self.ev(a);
                        self.long_bit_const(op, k as u32);
                        return;
                    }
                }
                if sz == 4 && self.rt == 0 {
                    // a long through a computed far pointer: its bank in ADB
                    let far = |g: &mut Self, e: &Expr| -> bool {
                        let x = strip_casts(e);
                        x.ty.size(&g.m) == 4
                            && matches!(&x.kind, ExprKind::Deref(p) if p.ty.is_far_ptr(&g.m))
                            && g.mem_operand(x).is_none()
                    };
                    let (fa, fb) = (far(self, a), far(self, b));
                    if fa != fb && (fb || op != BinOp::Sub) {
                        let (f, o) = if fb { (b, a) } else { (a, b) };
                        let ExprKind::Deref(p) = &strip_casts(f).kind else { unreachable!() };
                        self.ev(p);
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.emit0("SWAPW");
                        self.emit("MOV", "ADB, A");
                        let om = self.mem_operand(strip_casts(o)).filter(|_| strip_casts(o).ty.size(&self.m) == 4);
                        if fa && om.is_some() {
                            self.emit("MOVL", "A, ADB:@RW0");
                            self.emit(&format!("{}L", ins), &format!("A, {}", om.unwrap().fmt()));
                        } else {
                            self.ev(o);
                            self.emit(&format!("{}L", ins), "A, ADB:@RW0");
                        }
                        return;
                    }
                }
                if sz == 4 && op == BinOp::Add && whole.ty.is_far_ptr(&self.m) {
                    // a local array's element at a constant index: in the displacement
                    if let (ExprKind::Addr(x), Some(k)) = (&strip_casts(a).kind, const_of(b)) {
                        if let Some(Mem::Frame(o)) = self.mem_operand(x) {
                            self.emit("MOV", "A, USB");
                            self.emit("MOVEA", &format!("A, {}", Mem::Frame(o + k as i32).fmt()));
                            return;
                        }
                    }
                }
                if sz == 4 {
                    if let Some(sym) = self.sym_address(a).filter(|_| op == BinOp::Add) {
                        // (a constant offset: in the immediate)
                        if let Some(k) = const_of(b).filter(|_| self.m.far_data && std::env::var("NOSYMK").is_err()) {
                            let k = k as i32;
                            let imm = if k == 0 { sym } else if k > 0 { format!("{}+{}", sym, k) } else { format!("{}{}", sym, k) };
                            self.emit("MOVL", &format!("A, #{}", imm));
                            return;
                        }
                        // (a kept row in the frame: the symbol first, the row added)
                        if std::env::var("NOLSYMFIRST").is_err() {
                            let (t, asg) = match &strip_casts(b).kind { ExprKind::Assign(None, t, _) => (strip_casts(t), true), _ => (strip_casts(b), false) };
                            if matches!(&t.kind, ExprKind::Var(v) if &*v.borrow().name == ".lc") {
                                if let Some(m @ Mem::Frame(_)) = self.mem_operand(t) {
                                    if asg {
                                        self.ev(b);
                                    }
                                    self.emit("MOVL", &format!("A, #{}", sym));
                                    self.emit(&format!("{}L", ins), &format!("A, {}", m.fmt()));
                                    return;
                                }
                            }
                        }
                        // (a long kept in a register: the symbol first)
                        if std::env::var("NOLROW1").is_err() && self.level() >= 1 {
                            if let Some(m @ Mem::RvL(_)) = self.mem_operand(strip_casts(b)) {
                                self.emit("MOVL", &format!("A, #{}", sym));
                                self.emit(&format!("{}L", ins), &format!("A, {}", m.fmt()));
                                return;
                            }
                        }
                        self.ev(b);
                        self.emit(&format!("{}L", ins), &format!("A, #{}", sym));
                        return;
                    }
                    if let Some(sym) = self.sym_address(b) {
                        self.ev(a);
                        self.emit(&format!("{}L", ins), &format!("A, #{}", sym));
                        return;
                    }
                    if let Some(m) = self.mem_operand(b) {
                        self.ev(a);
                        self.emit(&format!("{}L", ins), &format!("A, {}", m.fmt()));
                        return;
                    }
                    if op != BinOp::Sub {
                        // (a long re-typed by a conversion is the same operand)
                        let sa = strip_casts(a);
                        if let Some(m) = self.mem_operand(a).or_else(|| self.mem_operand(sa).filter(|_| sa.ty.size(&self.m) == 4)) {
                            self.ev(b);
                            self.emit(&format!("{}L", ins), &format!("A, {}", m.fmt()));
                            return;
                        }
                    }
                    if let Some(k) = const_of(b) {
                        self.ev(a);
                        self.emit(&format!("{}L", ins), &format!("A, #{}", k as u32));
                        return;
                    }
                    // &sym + h1 + h2 + x (h1, h2 calling helpers: a far array
                    // of three dimensions): the terms in RL0, RL2, RL3
                    if op == BinOp::Add && self.rt == 0 {
                        let mut terms: Vec<&Expr> = vec![];
                        let mut cur = whole;
                        while let ExprKind::Bin(BinOp::Add, x, y) = &cur.kind {
                            if cur.ty.size(&self.m) != 4 {
                                break;
                            }
                            terms.push(y);
                            cur = x;
                        }
                        terms.push(cur);
                        terms.reverse();
                        if terms.len() == 4 && calls_helper(terms[1]) && calls_helper(terms[2]) && !calls_helper(terms[3]) {
                            if let Some(sym) = self.sym_address(terms[0]) {
                                self.ev(terms[1]);
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.rt = 4;
                                self.ev(terms[2]);
                                self.emit("MOVL", "RL2, A");
                                self.rt = 6;
                                self.ev(terms[3]);
                                self.rt = 0;
                                self.use_reg(6);
                                self.use_reg(7);
                                self.emit("MOVL", "RL3, A");
                                self.emit("MOVL", &format!("A, #{}", sym));
                                self.emit("ADDL", "A, RL0");
                                self.emit("MOVL", "RL0, A");
                                self.emit("MOVL", "A, RL2");
                                self.emit("ADDL", "A, RL3");
                                self.emit("ADDL", "A, RL0");
                                return;
                            }
                        }
                    }
                    // an operand that calls a helper goes first
                    let helper = |x: &Expr| {
                        let mut h = false;
                        crate::ast::walk_expr(x, &mut |e| {
                            h |= match &e.kind {
                                ExprKind::Bin(BinOp::Mul, p, q) if e.ty.size(&Model::default()) == 4 => {
                                    let k = const_of(q).or_else(|| const_of(p));
                                    !matches!(k, Some(c) if c > 0 && c & (c - 1) == 0)
                                }
                                ExprKind::Bin(BinOp::Div | BinOp::Mod, _, _) | ExprKind::Call(..) => true,
                                _ => false,
                            }
                        });
                        h
                    };
                    // a row address (with its symbol added) goes first too
                    let row = |g: &mut Self, x: &Expr| match &strip_casts(x).kind {
                        ExprKind::Bin(BinOp::Add, p, q) => g.sym_address(p).is_some() || g.sym_address(q).is_some(),
                        _ => false,
                    };
                    let arow = op != BinOp::Sub && !helper(b) && row(self, a);
                    // (a promoted operand after a running sum: the sum first)
                    let chain = matches!(strip_casts(a).kind, ExprKind::Bin(BinOp::Add | BinOp::Sub, ..));
                    let light = |g: &mut Self, x: &Expr| (g.mem_operand(strip_casts(x)).is_some() && !(chain && !std::ptr::eq(strip_casts(x), x))) || const_of(x).is_some();
                    if op != BinOp::Sub && !helper(a) && !helper(b) && !arow && self.rt <= 1 && !row(self, b) && !light(self, b)
                        && strip_casts(a).ty.size(&self.m) == 4
                        && matches!(strip_casts(a).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
                        && self.mem_operand(strip_casts(a)).is_none()
                        && ptr_disp(strip_casts(a)).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_none())
                    {
                        // a long at a computed address: the address kept in a
                        // register, the other side, then the long the operand
                        let m = self.reg_address(strip_casts(a)).unwrap();
                        self.bump(1);
                        self.ev(b);
                        self.unbump(1);
                        self.emit(&format!("{}L", ins), &format!("A, {}", m.fmt()));
                        return;
                    }
                    // (a pointer in memory cast to another: the other side,
                    // then the pointer added where it is)
                    if op == BinOp::Add && !helper(b) && std::env::var("NOCASTPA").is_err() {
                        if let ExprKind::Cast(x, _) = &strip_casts(a).kind {
                            if strip_casts(a).ty.is_ptr() && x.ty.is_ptr() && x.ty.size(&self.m) == 4 {
                                if let Some(m) = self.mem_operand(strip_casts(x)) {
                                    self.ev(b);
                                    self.emit("ADDL", &format!("A, {}", m.fmt()));
                                    return;
                                }
                            }
                        }
                    }
                    // (a local array's address: the index first)
                    let frame_a = matches!(&strip_casts(a).kind, ExprKind::Addr(v) if matches!(self.mem_operand(v), Some(Mem::Frame(_))));
                    if !helper(a) && !helper(b) && !arow && self.rt == 0 && !row(self, b) && !light(self, b) && !frame_a {
                        // both computed: the left one first, kept in RL0
                        self.ev(a);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(b);
                        self.rt = 0;
                        if op == BinOp::Sub {
                            self.emit("MOVL", "RL2, A");
                            self.emit("MOVL", "A, RL0");
                            self.emit("SUBL", "A, RL2");
                        } else {
                            self.emit(&format!("{}L", ins), "A, RL0");
                        }
                        return;
                    }
                    // x * 2^k + y (a row of a far table and its column): x
                    // kept in RL0, y in RL3, then the shift and the sum
                    if op == BinOp::Add && self.rt == 0 && !arow && const_of(b).is_none() && light(self, b) && !helper(a)
                        && self.mem_operand(strip_casts(b)).map_or(false, |m| m.fmt().contains("ADB:"))
                    {
                        if let ExprKind::Bin(BinOp::Mul, x, k) = &strip_casts(a).kind {
                            let kk = const_of(k).filter(|c| *c > 1 && c & (c - 1) == 0 && !(*c == 2 && k.ty.tdef.as_deref() == Some("$scale")));
                            if let Some(c) = kk.filter(|_| strip_casts(a).ty.size(&self.m) == 4) {
                                self.ev(x);
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.rt = 6;
                                self.ev(b);
                                self.rt = 0;
                                self.use_reg(6);
                                self.use_reg(7);
                                self.emit("MOVL", "RL3, A");
                                self.emit("MOVL", "A, RL0");
                                self.shift_n("LSLL", c.trailing_zeros());
                                self.emit("ADDL", "A, RL3");
                                return;
                            }
                        }
                    }
                    // far data: a row (&sym + x) and a column reading a far
                    // global: x in RL0, the column's bank, then the symbol
                    if arow && self.rt == 0 && self.m.far_data {
                        let mut fsym = None;
                        crate::ast::walk_expr(b, &mut |e| {
                            if fsym.is_none() && matches!(e.kind, ExprKind::Var(_)) {
                                fsym = Some(e as *const Expr);
                            }
                        });
                        let fs = fsym.and_then(|p| match self.mem_operand(unsafe { &*p }) {
                            Some(Mem::Sym(n, _, Space::Far)) => Some(n),
                            _ => None,
                        });
                        if let (Some(n), ExprKind::Bin(BinOp::Add, p, q)) = (fs, &strip_casts(a).kind) {
                            let (s, x) = match self.sym_address(p) {
                                Some(s) => (Some(s), q),
                                None => (self.sym_address(q), p),
                            };
                            // (only when the row reads a far global itself)
                            let mut xfar = false;
                            crate::ast::walk_expr(x, &mut |e| {
                                if let ExprKind::Var(v) = &e.kind {
                                    xfar |= v.borrow().global && e.ty.q & (Q_IO | Q_NEAR | Q_DIRECT) == 0;
                                }
                            });
                            if let Some(s) = s.filter(|_| !const_of(x).is_some() && xfar) {
                                self.ev(x);
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.emit("\u{1}BANK", &format!("ADB:{}", n));
                                self.emit("MOVL", &format!("A, #{}", s));
                                self.emit("ADDL", "A, RL0");
                                self.emit("MOVL", "RL0, A");
                                self.rt = 4;
                                self.ev(b);
                                self.rt = 0;
                                self.emit(&format!("{}L", ins), "A, RL0");
                                return;
                            }
                        }
                    }
                    // far data: &sym + x (x calling a helper) and a column
                    // read from another far element whose index calls one
                    // too: x in RL0, the element's address in RL2, the
                    // symbol added, then the column
                    // ((&sym + (row + col)) + y, the row calling a helper,
                    // the column shifted: row (RL0), y (RL3), the column,
                    // then the row, symbol and y added)
                    if op == BinOp::Add && self.rt == 0 && self.m.far_data && std::env::var("NOROWCOLY").is_err() && !calls_helper(b) && !has_call(b) && const_of(b).is_none() {
                        if let ExprKind::Bin(BinOp::Add, p0, q0) = &peel_member0(a).kind {
                            let (p, q) = if self.sym_address(p0).is_some() { (p0, q0) } else { (q0, p0) };
                            if let (Some(sym), ExprKind::Bin(BinOp::Add, row, col)) = (self.sym_address(p), &strip_casts(q).kind) {
                                let shifted = needs_r0(col) || matches!(&strip_casts(col).kind, ExprKind::Bin(BinOp::Mul, _, k) if matches!(const_of(k), Some(c) if c > 8 && c & (c - 1) == 0));
                                if calls_helper(row) && !has_call(row) && !calls_helper(col) && !has_call(col) && shifted {
                                    self.ev(row);
                                    self.use_reg(0);
                                    self.use_reg(1);
                                    self.emit("MOVL", "RL0, A");
                                    self.rt = 4;
                                    self.ev(b);
                                    self.use_reg(6);
                                    self.use_reg(7);
                                    self.emit("MOVL", "RL3, A");
                                    let tm = self.taken_mask;
                                    self.taken_mask |= 0xc0;
                                    self.ev(col);
                                    self.taken_mask = tm;
                                    self.rt = 0;
                                    self.emit("ADDL", "A, RL0");
                                    self.emit("ADDL", &format!("A, #{}", sym));
                                    self.emit("ADDL", "A, RL3");
                                    return;
                                }
                            }
                        }
                    }
                    // ((&sym + x) + y, x calling a helper: x in RL0, y in
                    // RL2, then the symbol and both added)
                    if op == BinOp::Add && self.rt == 0 && self.m.far_data && std::env::var("NOSYMXY").is_err() && !calls_helper(b) && !has_call(b) && const_of(b).is_none() && !self.is_simple(b)
                        && !needs_r0(b) && !matches!(strip_casts(b).kind, ExprKind::Bin(BinOp::Mul, ..))
                    {
                        if let ExprKind::Bin(BinOp::Add, p0, q0) = &strip_casts(a).kind {
                            let (p, x) = if self.sym_address(p0).is_some() { (p0, q0) } else { (q0, p0) };
                            if let Some(sym) = self.sym_address(p).filter(|_| calls_helper(x) && !has_call(x)) {
                                self.ev(x);
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.rt = 4;
                                self.ev(b);
                                self.rt = 0;
                                self.use_reg(4);
                                self.use_reg(5);
                                self.emit("MOVL", "RL2, A");
                                self.emit("MOVL", &format!("A, #{}", sym));
                                self.emit("ADDL", "A, RL0");
                                self.emit("ADDL", "A, RL2");
                                return;
                            }
                        }
                    }
                    // (&sym + (row + column) + k: k in RL3 once the column's
                    // element is addressed, the symbol and k added last)
                    if op == BinOp::Add && self.rt == 0 && self.m.far_data && std::env::var("NOROWHH").is_err() && !calls_helper(b) && !has_call(b) && const_of(b).is_none() {
                        if let ExprKind::Bin(BinOp::Add, p0, q0) = &peel_member0(a).kind {
                            let (p, q) = if self.sym_address(p0).is_some() { (p0, q0) } else { (q0, p0) };
                            if let (Some(sym), Some(h)) = (self.sym_address(p), self.hh_parts(q)) {
                                if h.0.is_none() {
                                    self.hh_emit(&h, 0, &mut |g| {
                                        g.ev(b);
                                        g.use_reg(6);
                                        g.use_reg(7);
                                        g.emit("MOVL", "RL3, A");
                                    });
                                    self.emit("ADDL", &format!("A, #{}", sym));
                                    self.emit("ADDL", "A, RL3");
                                    return;
                                }
                            }
                        }
                    }
                    if op == BinOp::Add && self.rt <= 4 && self.m.far_data && std::env::var("NOROWHH").is_err() {
                        if let Some(h) = self.hh_parts(whole) {
                            let rr = if self.rt == 0 { 0 } else { 3 };
                            self.hh_emit(&h, rr, &mut |_| {});
                            return;
                        }
                    }
                    let (a, b) = if helper(a) && !helper(b) && op != BinOp::Sub || arow { (b, a) } else { (a, b) };
                    let shl_r0 = needs_r0(a) || {
                        let mut c = false;
                        crate::ast::walk_expr(a, &mut |x| {
                            if let ExprKind::Bin(BinOp::Mul, _, k) = &x.kind {
                                c |= x.ty.size(&Model::default()) == 4 && matches!(const_of(k), Some(v) if v > 1 && v & (v - 1) == 0);
                            }
                        });
                        c
                    };
                    if self.rt != 0 && self.rt <= 4 && op == BinOp::Add && shl_r0 && self.m.far_data {
                        // (a row's address with a column shifted by R0: the
                        // row in RL2, the symbol added into RL3)
                        if let ExprKind::Bin(BinOp::Add, p, q) = &strip_casts(b).kind {
                            let (s, row) = match self.sym_address(p) {
                                Some(s) => (Some(s), q),
                                None => (self.sym_address(q), p),
                            };
                            if let Some(s) = s.filter(|_| const_of(row).is_none()) {
                                self.ev(row);
                                self.use_reg(4);
                                self.use_reg(5);
                                self.emit("MOVL", "RL2, A");
                                self.emit("MOVL", &format!("A, #{}", s));
                                self.emit("ADDL", "A, RL2");
                                self.use_reg(6);
                                self.use_reg(7);
                                self.emit("MOVL", "RL3, A");
                                self.ev(a);
                                self.emit(&format!("{}L", ins), "A, RL3");
                                return;
                            }
                        }
                    }
                    self.ev(b);
                    if self.rt == 0 {
                        // the working long register
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(a);
                        self.rt = 0;
                        self.emit(&format!("{}L", ins), "A, RL0");
                        return;
                    }
                    self.emit("MOVL", "RL2, A");
                    self.ev(a);
                    self.emit(&format!("{}L", ins), "A, RL2");
                    return;
                }
                // address + index: index first, then the address operand
                if matches!(b.kind, ExprKind::Addr(_) | ExprKind::Bin(BinOp::Add, ..)) {
                    if let Some(sym) = self.sym_address(b) {
                        self.ev(a);
                        self.emit(&format!("{}W", ins), &format!("A, #{}", sym));
                        return;
                    }
                }
                if a.ty.is_ptr() && op == BinOp::Add && const_of(b).is_none() {
                    // a word index in memory: the pointer first
                    // (or a byte index in a register, a pointer in a register too)
                    let breg = std::env::var("NOBREGIX").is_err() && self.level() >= 1
                        && matches!(self.mem_operand(strip_casts(b)), Some(Mem::Rv(_)))
                        && matches!(self.mem_operand(a), Some(Mem::Rv(_)) | Some(Mem::Frame(_)) if !matches!(self.mem_operand(a), Some(Mem::Frame(_))) || std::env::var("NOBREGFR").is_err());
                    if (strip_casts(b).ty.size(&self.m) == 2 || breg) && (self.mem_operand(a).is_some() || self.sym_address(a).is_some()) {
                        if let Some(m) = self.mem_operand(strip_casts(b)) {
                            self.ev(a);
                            self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                            return;
                        }
                    }
                    if let Some(m) = self.mem_operand(a) {
                        // (a pointer in a register, the index set into one:
                        // set, then the pointer read and the index added)
                        if std::env::var("NOGPK").is_err() && matches!(m, Mem::Rv(_)) {
                            if let ExprKind::Assign(None, t, _) = &strip_casts(b).kind {
                                if let Some(mt @ Mem::Rv(_)) = self.mem_operand(strip_casts(t)) {
                                    self.ev(b);
                                    self.emit("MOVW", &format!("A, {}", m.fmt()));
                                    self.emit(&format!("{}W", ins), &format!("A, {}", mt.fmt()));
                                    return;
                                }
                            }
                        }
                        self.ev(b);
                        self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                        return;
                    }
                    if let Some(sym) = self.sym_address(a) {
                        // (a block's kept row plus a constant: the symbol,
                        // the row added, then the constant)
                        if op == BinOp::Add && self.level() >= 1 && std::env::var("NOCSBSYMK").is_err() {
                            if let ExprKind::Bin(BinOp::Add, x, kx) = &strip_casts(b).kind {
                                if let (ExprKind::Var(v), Some(k)) = (&strip_casts(x).kind, const_of(kx)) {
                                    if crate::opt::CSEB_USES.with(|m| m.borrow().contains_key(&std::rc::Rc::as_ptr(v))) {
                                        if let Some(m @ Mem::Rv(_)) = self.mem_operand(strip_casts(x)) {
                                            self.emit("MOVW", &format!("A, #{}", sym));
                                            self.emit("ADDW", &format!("A, {}", m.fmt()));
                                            let k = k as i64 as u16 as i16 as i64;
                                            if (0..16).contains(&k) {
                                                self.emit("MOVN", &format!("A, #{}", k));
                                                self.emit("ADDW", "A");
                                            } else {
                                                self.emit("ADDW", &format!("A, #{}", k));
                                            }
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        self.ev(b);
                        self.emit(&format!("{}W", ins), &format!("A, #{}", sym));
                        return;
                    }
                }
                if op == BinOp::Add && a.ty.is_ptr() && sz == 2 && const_of(b).is_none() {
                    // &frame_object + i: i first (in a register), then the
                    // object's address, then the sum
                    if let ExprKind::Addr(x) = &strip_casts(a).kind {
                        if let Some(Mem::Frame(o)) = self.mem_operand(x) {
                            let sb = strip_casts(b);
                            // (the index plus a constant: the constant in the displacement)
                            if let ExprKind::Bin(BinOp::Add, ix, kx) = &sb.kind {
                                let ixs = strip_casts(ix);
                                if let (Some(k), true) = (const_of(kx), std::env::var("NOFRIDXK").is_err() && self.level() >= 1) {
                                    if let Some(m) = self.mem_operand(ixs).filter(|m| ixs.ty.size(&self.m) == 2 || matches!(m, Mem::Rv(_))) {
                                        if let Mem::Rv(r) = m {
                                            self.use_reg(r as usize);
                                        }
                                        self.emit("MOVEA", &format!("A, {}", Mem::Frame(o + k as i32).fmt()));
                                        self.emit("ADDW", &format!("A, {}", m.fmt()));
                                        return;
                                    }
                                }
                            }
                            if let Some(m) = self.mem_operand(sb).filter(|m| sb.ty.size(&self.m) == 2 || matches!(m, Mem::Rv(_))) {
                                if let Mem::Rv(r) = m {
                                    self.use_reg(r as usize);
                                }
                                self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
                                self.emit("ADDW", &format!("A, {}", m.fmt()));
                                return;
                            }
                            // (a byte in memory: the address first, in a register)
                            if std::env::var("NOFRBYTE").is_err() && self.level() >= 1 && sb.ty.size(&self.m) == 1 && !sb.ty.is_signed() && matches!(self.mem_operand(sb), Some(m) if !matches!(m, Mem::Rv(_))) {
                                let r = self.rt;
                                self.use_reg(r);
                                self.emit("MOVEA", &format!("RW{}, {}", r, Mem::Frame(o).fmt()));
                                self.bump(1);
                                self.ev(b);
                                self.unbump(1);
                                self.emit("ADDW", &format!("A, RW{}", r));
                                return;
                            }
                            self.ev(b);
                            let r = self.to_reg();
                            self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
                            self.emit("ADDW", &format!("A, RW{}", r));
                            return;
                        }
                    }
                }
                if op == BinOp::Add && a.ty.is_ptr() && sz == 2 {
                    // &frame_object + k: one MOVEA
                    if let (ExprKind::Addr(x), Some(k)) = (&strip_casts(a).kind, const_of(b)) {
                        if let Some(Mem::Frame(o)) = self.mem_operand(x) {
                            let k = if op == BinOp::Add { k } else { -k };
                            self.emit("MOVEA", &format!("A, {}", Mem::Frame(o + k as i32).fmt()));
                            return;
                        }
                    }
                }
                if op == BinOp::And && sz == 2 && const_of(b) == Some(0xff) {
                    // the low byte of a word in memory, read as a byte
                    let sa = strip_casts(a);
                    if sa.ty.size(&self.m) == 2 {
                        if let Some(m) = self.mem_operand(sa) {
                            self.emit("MOV", &format!("A, {}", m.fmt()));
                            return;
                        }
                        if matches!(sa.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) && !sa.ty.is_far_ptr(&self.m) && sa.ty.q & Q_VOLATILE == 0 {
                            let m = self.address_operand(sa);
                            self.load_mem(&m, &Ty::base(Base::UChar));
                            return;
                        }
                    }
                }
                if let Some(k) = const_of(b) {
                    self.ev(a);
                    if (0..=15).contains(&k) {
                        self.emit("MOVN", &format!("A, #{}", k));
                        self.emit(&format!("{}W", ins), "A");
                    } else if op == BinOp::And && is_ubyte_load(a) && !matches!(self.mem_operand(strip_casts(a)), Some(Mem::Rv(_))) {
                        self.emit("AND", &format!("A, #{}", k as u8));
                    } else {
                        self.emit(&format!("{}W", ins), &format!("A, #{}", k as u16));
                    }
                    return;
                }
                if let Some(m) = self.mem_operand(b).filter(|_| b.ty.size(&self.m) == 2) {
                    self.ev(a);
                    self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                    return;
                }
                if op != BinOp::Sub && sz <= 2 {
                    if let Some((ma, mb)) = self.ptr_pair(a, b) {
                        // both through pointers: the pointers first
                        let (sa, sb) = (strip_casts(a), strip_casts(b));
                        if sa.ty.size(&self.m) == 2 && sb.ty.size(&self.m) == 2 {
                            self.load_mem(&ma, &sa.ty);
                            self.emit(&format!("{}W", ins), &format!("A, {}", mb.fmt()));
                        } else {
                            self.load_mem(&mb, &sb.ty);
                            self.load_mem(&ma, &sa.ty);
                            self.emit(&format!("{}W", ins), "A");
                        }
                        return;
                    }
                    if let Some(ma) = self.ptr_first(a, b) {
                        let sa = strip_casts(a).ty.clone();
                        self.bump(1);
                        let held = self.ptr_reg.take();
                        self.ev(b);
                        self.ptr_reg = held;
                        self.unbump(1);
                        self.load_mem(&ma, &sa);
                        self.emit(&format!("{}W", ins), "A");
                        return;
                    }
                }
                if op == BinOp::Sub && sz <= 2 {
                    if let Some(ma) = self.ptr_first(a, b) {
                        // the right byte, then the left; the difference negated
                        let sa = strip_casts(a).ty.clone();
                        self.bump(1);
                        let held = self.ptr_reg.take();
                        self.ev(b);
                        self.ptr_reg = held;
                        self.unbump(1);
                        self.load_mem(&ma, &sa);
                        self.emit("SUBW", "A");
                        self.emit("NEGW", "A");
                        return;
                    }
                }
                if op == BinOp::Sub && sz <= 2 && const_of(a).is_some() && self.level() >= 1 && std::env::var("NOKSUBRV").is_err() {
                    // (optimized: k - a local in a register: k, less the register)
                    let bs = strip_casts(b);
                    if let (Some(Mem::Rv(r)), true) = (self.mem_operand(bs), bs.ty.size(&self.m) == 2 || !bs.ty.is_signed()) {
                        self.ev(a);
                        self.emit("SUBW", &format!("A, VW{}", r));
                        return;
                    }
                }
                if op == BinOp::Sub && sz <= 2 && const_of(b).is_none() && const_of(a).is_none() && self.level() >= 1 && std::env::var("NOSUBRVN").is_err() {
                    // (optimized: a local in a register less a value: the
                    // value, less the register, negated)
                    let sa = strip_casts(a);
                    let rb = matches!(self.mem_operand(strip_casts(b)), Some(Mem::Rv(_)));
                    if let (Some(Mem::Rv(r)), false) = (self.mem_operand(sa).filter(|_| matches!(sa.kind, ExprKind::Var(_))), rb) {
                        self.ev(b);
                        self.emit("SUBW", &format!("A, VW{}", r));
                        self.emit("NEGW", "A");
                        return;
                    }
                }
                if op == BinOp::Sub && sz <= 2 && const_of(a).is_some() {
                    // k - x: x first, then k, and the difference negated
                    self.ev(b);
                    self.ev(a);
                    self.emit("SUBW", "A");
                    self.emit("NEGW", "A");
                    return;
                }
                if sz <= 2 {
                    // a byte in memory and a byte reached through an address:
                    // the address first, then the right load, then the left
                    let (sa, sb) = (strip_casts(a), strip_casts(b));
                    let byte_mem = |g: &mut Self, x: &Expr| x.ty.size(&g.m) == 1 && g.mem_operand(x).is_some();
                    let byte_deref = |g: &mut Self, x: &Expr| {
                        x.ty.size(&g.m) == 1
                            && g.mem_operand(x).is_none()
                            && matches!(x.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
                            && x.ty.q & Q_VOLATILE == 0
                    };
                    let xr = byte_mem(self, sa) && byte_deref(self, sb);
                    // (a left one at a computed address in A, subtracted, goes
                    // through a register instead)
                    let at_a = |g: &mut Self, x: &Expr| match ptr_disp(x) {
                        Some((p, _)) => !p.ty.is_far_ptr(&g.m) && g.mem_operand(p).is_none(),
                        None => true,
                    };
                    let xl = byte_deref(self, sa) && byte_mem(self, sb) && !(op == BinOp::Sub && at_a(self, sa));
                    if xr || xl {
                        let (x, mo) = if xr { (sb, sa) } else { (sa, sb) };
                        let fx = if xr && self.rt == 0 { far_indexed(x, &self.m).filter(|(_, i, d)| *d == 0 && !has_call(i)) } else { None };
                        let mx = if let Some((sym, idx, _)) = fx {
                            // a far element on the right: its index first
                            self.ev(idx);
                            self.use_reg(0);
                            self.use_reg(1);
                            self.emit("MOVL", "RL0, A");
                            // (the other operand's bank loaded here)
                            if let Some(Mem::Sym(n, _, Space::Far)) = self.mem_operand(mo) {
                                self.emit("\u{1}BANK", &format!("ADB:{}", n));
                            }
                            self.emit("MOVL", &format!("A, #{}", sym));
                            self.emit("ADDL", "A, RL0");
                            self.emit("MOVL", "RL0, A");
                            Mem::RegL(0, 0)
                        } else {
                            self.read_operand(x)
                        };
                        // (F2MC-16F: a far address left in A, read first)
                        let in_a = matches!(mx, Mem::RegL(0xff, _));
                        let left_first = xl && (mx == Mem::AtA || in_a);
                        let mm = self.mem_operand(mo).unwrap();
                        let (first, ft, second, st) = if in_a {
                            (mx, &x.ty, mm, &mo.ty)
                        } else if xr || !left_first {
                            if xr { (mx, &x.ty, mm, &mo.ty) } else { (mm, &mo.ty, mx, &x.ty) }
                        } else {
                            (mx, &x.ty, mm, &mo.ty)
                        };
                        let (ft, st) = (ft.clone(), st.clone());
                        if let (true, Mem::RegL(_, d)) = (in_a, &first) {
                            self.far_read(*d, &ft);
                        } else {
                            self.load_mem(&first, &ft);
                        }
                        self.load_mem(&second, &st);
                        self.emit(&format!("{}W", ins), "A");
                        if op == BinOp::Sub && !left_first {
                            self.emit("NEGW", "A");
                        }
                        return;
                    }
                }
                {
                    let sb = strip_casts(b);
                    // computed op word through a pointer in memory: the
                    // pointer into a register, the word as the operand
                    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor)
                        && sz == 2 && !self.is_simple(a) && reg_free(a) && sb.ty.size(&self.m) == 2
                        && !matches!(sb.kind, ExprKind::Member(_, _, _, Some(_)))
                        && self.mem_operand(sb).is_none()
                    {
                        if let Some((pb, _)) = ptr_disp(sb) {
                            if !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some() {
                                self.ev(a);
                                let m = self.reg_address(sb).unwrap();
                                self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                                return;
                            }
                        }
                    }
                }
                if !self.is_simple(b) && reg_free(b) && sz <= 2 {
                    // a through a pointer: its address first, then b, then a
                    let sa = strip_casts(a);
                    if let Some((pa, _)) = ptr_disp(sa) {
                        if self.mem_operand(sa).is_none() && !matches!(sa.kind, ExprKind::Member(_, _, _, Some(_))) && !pa.ty.is_far_ptr(&self.m) && self.mem_operand(pa).is_some() {
                            let m = self.reg_address(sa).unwrap();
                            self.bump(1);
                            self.ev(b);
                            self.unbump(1);
                            self.load_mem(&m, &sa.ty);
                            self.emit(&format!("{}W", ins), "A");
                            if op == BinOp::Sub {
                                self.emit("NEGW", "A");
                            }
                            return;
                        }
                        // (far data: the far pointer into RL0)
                        if self.m.far_data && self.rt == 0 && self.mem_operand(sa).is_none() && !matches!(sa.kind, ExprKind::Member(_, _, _, Some(_))) && pa.ty.is_far_ptr(&self.m) && self.mem_operand(pa).is_some() && sa.ty.size(&self.m) == 1 {
                            self.ev(pa);
                            self.use_reg(0);
                            self.use_reg(1);
                            self.emit("MOVL", "RL0, A");
                            self.rt = 2;
                            self.ev(b);
                            self.rt = 0;
                            self.load_mem(&Mem::RegL(0, ptr_disp(sa).unwrap().1), &sa.ty);
                            self.emit(&format!("{}W", ins), "A");
                            if op == BinOp::Sub {
                                self.emit("NEGW", "A");
                            }
                            return;
                        }
                    }
                }
                if !self.is_simple(b) && reg_free(b) && sz <= 2 {
                    // a byte from memory with a computed right side: the
                    // right first, then the byte
                    let sa = strip_casts(a);
                    if sa.ty.size(&self.m) == 1 && self.mem_operand(sa).is_some() && !matches!(sa.kind, ExprKind::Member(_, _, _, Some(_))) {
                        self.ev(b);
                        self.ev(a);
                        self.emit(&format!("{}W", ins), "A");
                        if op == BinOp::Sub {
                            self.emit("NEGW", "A");
                        }
                        return;
                    }
                }
                if !self.is_simple(b) {
                    if let Some(m) = self.mem_operand(a).filter(|_| a.ty.size(&self.m) == 2) {
                        self.ev(b);
                        self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                        if op == BinOp::Sub {
                            self.emit("NEGW", "A");
                        }
                        return;
                    }
                    self.ev(a);
                    if self.rt == 4 && has_call(b) {
                        // across a call: RW7 (then RW6), which the callee keeps
                        let r = if self.taken_mask & (1 << 7) == 0 { 7 } else { 6 };
                        self.use_reg(r);
                        self.emit("MOVW", &format!("RW{}, A", r));
                        self.taken_mask |= 1 << r;
                        self.ev(b);
                        self.taken_mask &= !(1 << r);
                        self.emit(&format!("{}W", ins), &format!("A, RW{}", r));
                        if op == BinOp::Sub {
                            self.emit("NEGW", "A");
                        }
                        return;
                    }
                    // RW0 counts a struct copy made by the right side
                    let skip = usize::from(self.rt == 0 && copies_struct(b));
                    // RW4 (R0) takes a shift count made by the right side
                    let skip4 = usize::from(self.rt == 4 && needs_r0(b));
                    self.rt += skip + skip4;
                    let was = self.rw0_skip;
                    let fm = self.free_mask;
                    self.rw0_skip |= skip == 1;
                    if skip4 == 1 {
                        self.free_mask |= 1 << 4;
                    }
                    let r = self.to_reg();
                    self.bump(1);
                    self.ev(b);
                    self.unbump(1);
                    self.rt -= skip + skip4;
                    self.rw0_skip = was;
                    self.free_mask = fm;
                    // (the right a value set into a register variable: the
                    // left back in A, the variable its operand)
                    if std::env::var("NOASGRV").is_err() && self.level() >= 1 {
                        if let ExprKind::Assign(None, v, _) = &strip_casts(b).kind {
                            if let Some(m @ Mem::Rv(_)) = self.mem_operand(strip_casts(v)).filter(|_| matches!(&strip_casts(v).kind, ExprKind::Var(x) if &*x.borrow().name == ".cse2")) {
                                self.emit("MOVW", &format!("A, RW{}", r));
                                self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                                return;
                            }
                        }
                    }
                    self.emit(&format!("{}W", ins), &format!("A, RW{}", r));
                    if op == BinOp::Sub {
                        self.emit("NEGW", "A");
                    }
                    return;
                }
                // (a loop's hoisted row offset on the left: read first, the
                // other side added (worked out before it when not a plain
                // operand))
                if op == BinOp::Add && sz <= 2 && std::env::var("NOLHADD").is_err() && matches!(&strip_casts(a).kind, ExprKind::Var(v) if &*v.borrow().name == ".lh") {
                    let sb = strip_casts(b);
                    if let Some(mb) = self.mem_operand(sb).filter(|m| sb.ty.size(&self.m) == 2 || matches!(m, Mem::Rv(_)) && !sb.ty.is_signed()) {
                        self.ev(a);
                        self.emit("ADDW", &format!("A, {}", mb.fmt()));
                        return;
                    }
                    if b.ty.size(&self.m) == 2 {
                        self.ev(b);
                        let r = self.to_reg();
                        self.bump(1);
                        self.ev(a);
                        self.unbump(1);
                        self.emit("ADDW", &format!("A, RW{}", r));
                        return;
                    }
                }
                // (commutative, an unsigned byte's register on the right of
                // a computed left side: the register the operand)
                if std::env::var("NORVOR").is_err() && self.level() >= 1 && matches!(op, BinOp::Or | BinOp::And | BinOp::Xor) && sz == 2 && !self.is_simple(a) && !matches!(strip_casts(a).kind, ExprKind::Call(..)) {
                    let sb = strip_casts(b);
                    if let Some(mb @ Mem::Rv(_)) = self.mem_operand(sb) {
                        if sb.ty.size(&self.m) == 1 && !sb.ty.is_signed() {
                            self.ev(a);
                            self.emit(&format!("{}W", ins), &format!("A, {}", mb.fmt()));
                            return;
                        }
                    }
                }
                // (commutative, an unsigned byte's register on the left, a
                // global byte on the right: the global read, the register
                // its operand)
                if std::env::var("NORVOPND").is_err() && op != BinOp::Sub && sz == 2 {
                    let (sa, sb) = (strip_casts(a), strip_casts(b));
                    if let (Some(ma @ Mem::Rv(_)), Some(Mem::Sym(..))) = (self.mem_operand(sa), self.mem_operand(sb)) {
                        if sa.ty.size(&self.m) == 1 && !sa.ty.is_signed() && sb.ty.size(&self.m) == 1 {
                            self.ev(b);
                            self.emit(&format!("{}W", ins), &format!("A, {}", ma.fmt()));
                            return;
                        }
                    }
                }
                if op != BinOp::Sub && sz <= 2 && const_of(a).is_none() {
                    // commutative, a word in memory on the left: as its operand
                    if let Some(m) = self.mem_operand(a).filter(|_| a.ty.size(&self.m) == 2) {
                        // (far data: a byte from another bank: the word first,
                        // in a register)
                        let key = |g: &Self, m: &Mem| match m {
                            Mem::Sym(n, _, Space::Far) => Some(g.far_keys.get(n.as_str()).cloned().unwrap_or_else(|| n.clone())),
                            _ => None,
                        };
                        let sb = strip_casts(b);
                        let mb = self.mem_operand(sb).filter(|_| sb.ty.size(&self.m) == 1);
                        if let (true, Some(ka), Some(kb)) = (self.m.far_data && !self.f16, key(self, &m), mb.as_ref().and_then(|x| key(self, x))) {
                            if ka != kb {
                                let r = self.rt;
                                self.use_reg(r);
                                self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                                self.bump(1);
                                self.ev(b);
                                self.unbump(1);
                                self.emit(&format!("{}W", ins), &format!("A, RW{}", r));
                                return;
                            }
                        }
                        // (the right set into a register there: set, then
                        // the left read and the register its operand)
                        if std::env::var("NOGPK").is_err() && matches!(m, Mem::Rv(_)) {
                            if let ExprKind::Assign(None, t, _) = &strip_casts(b).kind {
                                if let Some(mt @ Mem::Rv(_)) = self.mem_operand(strip_casts(t)) {
                                    self.ev(b);
                                    self.emit("MOVW", &format!("A, {}", m.fmt()));
                                    self.emit(&format!("{}W", ins), &format!("A, {}", mt.fmt()));
                                    return;
                                }
                            }
                        }
                        self.ev(b);
                        self.emit(&format!("{}W", ins), &format!("A, {}", m.fmt()));
                        return;
                    }
                }
                // two loads from memory: a word as the operand
                if sz == 2 && self.mem_operand(strip_casts(a)).is_some() && self.mem_operand(strip_casts(b)).is_some() {
                    let (sa, sb) = (strip_casts(a), strip_casts(b));
                    // (a byte register local on the right: its word the operand)
                    let rvb = std::env::var("NORVOPS").is_err() && op != BinOp::Sub && self.level() >= 1 && sb.ty.size(&self.m) == 1 && matches!(self.mem_operand(sb), Some(Mem::Rv(_))) && matches!(self.mem_operand(sa), Some(Mem::Sym(..)));
                    if (sb.ty.size(&self.m) == 2 || rvb) && !matches!(sb.kind, ExprKind::Member(_, _, _, Some(_))) {
                        let mb = self.mem_operand(sb).unwrap();
                        self.ev(a);
                        self.emit(&format!("{}W", ins), &format!("A, {}", mb.fmt()));
                        return;
                    }
                    if sa.ty.size(&self.m) == 2 && !matches!(sa.kind, ExprKind::Member(_, _, _, Some(_))) {
                        let ma = self.mem_operand(sa).unwrap();
                        let key = |g: &Self, m: &Mem| match m {
                            Mem::Sym(n, _, Space::Far) => Some(g.far_keys.get(n.as_str()).cloned().unwrap_or_else(|| n.clone())),
                            _ => None,
                        };
                        let mb = self.mem_operand(sb).unwrap();
                        if let (true, Some(ka), Some(kb)) = (self.m.far_data && !self.f16, key(self, &ma), key(self, &mb)) {
                            if ka != kb {
                                // (far data, another bank: the word first, in a
                                // register)
                                let r = self.rt;
                                self.use_reg(r);
                                self.emit("MOVW", &format!("RW{}, {}", r, ma.fmt()));
                                self.bump(1);
                                self.ev(b);
                                self.unbump(1);
                                self.emit(&format!("{}W", ins), &format!("A, RW{}", r));
                                if op == BinOp::Sub {
                                    self.emit("NEGW", "A");
                                }
                                return;
                            }
                        }
                        self.ev(b);
                        self.emit(&format!("{}W", ins), &format!("A, {}", ma.fmt()));
                        if op == BinOp::Sub {
                            self.emit("NEGW", "A");
                        }
                        return;
                    }
                }
                // two loads from memory: the right one first (optimized:
                // in order)
                if self.level() == 0 && self.mem_operand(strip_casts(a)).is_some() && self.mem_operand(strip_casts(b)).is_some() {
                    self.ev(b);
                    self.ev(a);
                    self.emit(&format!("{}W", ins), "A");
                    if op == BinOp::Sub {
                        self.emit("NEGW", "A");
                    }
                    return;
                }
                {
                    let sb = strip_casts(b);
                    // computed - byte load: the left kept in a register
                    if op == BinOp::Sub && sz <= 2 && !self.is_simple(a) && reg_free(b) && !(std::env::var("NOSUBBL").is_err() && self.level() >= 1 && is_load(sb) && sb.ty.size(&self.m) == 1 && !sb.ty.is_signed())
                        && sb.ty.size(&self.m) == 1 && is_load(sb) && const_of(b).is_none()
                    {
                        self.ev(a);
                        let r = self.to_reg();
                        self.bump(1);
                        self.ev(b);
                        self.unbump(1);
                        self.emit("SUBW", &format!("A, RW{}", r));
                        self.emit("NEGW", "A");
                        return;
                    }
                }
                self.ev(a);
                self.ev(b);
                self.emit(&format!("{}W", ins), "A");
            }
            _ => {}
        }
    }

    /// True if evaluating `e` is one load into A (nothing held in AH is lost).
    fn is_simple(&mut self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Const(_) => true,
            ExprKind::Cast(x, _) => (e.ty.size(&self.m) == x.ty.size(&self.m) || e.ty.size(&self.m) <= 2 && x.ty.size(&self.m) <= 2) && self.is_simple(x),
            ExprKind::Addr(_) => self.sym_address(e).is_some(),
            _ => self.mem_operand(e).is_some(),
        }
    }

    /// `m = r` whose value is wanted: a simple right side is evaluated
    /// again; a computed one is kept in a register.
    fn store_value(&mut self, m: &Mem, ty: &Ty, r: &Expr) {
        // an address constant: kept in a register while stored
        // (-O 1 and up: a symbol's address stored first, made again for
        // the next store instead)
        let reload = std::env::var("NOADDRRELOAD").is_err() && self.level() >= 1;
        if !reload && r.ty.is_ptr() && matches!(strip_casts(r).kind, ExprKind::Addr(_) | ExprKind::Bin(BinOp::Add, ..)) && self.const_address(strip_casts(r)).is_some() {
            self.ev(r);
            let reg = self.to_reg();
            self.store_mem(m, ty);
            self.emit("MOVW", &format!("A, RW{}", reg));
            return;
        }
        // a conversion that changes the size makes it computed
        let converted = matches!(&r.kind, ExprKind::Cast(x, _) if x.ty.size(&self.m) != r.ty.size(&self.m) && const_of(x).is_none());
        // (optimized: into a register, the value loaded once and kept in A)
        if self.is_simple(r) && !converted && matches!(m, Mem::Rv(_)) && self.level() >= 1 && ty.size(&self.m) == 2 && std::env::var("NOSTVRV").is_err() {
            self.ev(r);
            self.store_mem(m, ty);
            return;
        }
        if self.is_simple(r) && !converted && !(std::env::var("NOASNVAR").is_err() && self.level() >= 1 && !matches!(strip_casts(r).kind, ExprKind::Var(_)) && const_of(r).is_none()) {
            self.store_to(m, ty, r);
            self.ev(r);
            return;
        }
        // a chain of assignments of a simple value: that value again
        if let ExprKind::Assign(None, il, ir) = &r.kind {
            let mut src: &Expr = ir;
            let mut ok = il.ty.size(&self.m) == ty.size(&self.m);
            while let ExprKind::Assign(None, l2, r2) = &src.kind {
                ok &= l2.ty.size(&self.m) == ty.size(&self.m);
                src = r2;
            }
            let conv = matches!(&src.kind, ExprKind::Cast(x, _) if x.ty.size(&self.m) != src.ty.size(&self.m) && const_of(x).is_none());
            if ok && self.is_simple(src) && !conv {
                self.ev(r);
                self.store_mem(m, ty);
                self.ev(src);
                return;
            }
        }
        // a chained assignment whose value is already kept in a register
        if let ExprKind::Assign(None, il, ir) = &r.kind {
            let conv = matches!(&ir.kind, ExprKind::Cast(x, _) if x.ty.size(&self.m) != ir.ty.size(&self.m) && const_of(x).is_none());
            if il.ty.size(&self.m) == ty.size(&self.m) && ty.size(&self.m) <= 2 && (!self.is_simple(ir) || conv) {
                let reg = self.rt;
                self.ev(r);
                self.store_mem(m, ty);
                self.emit("MOVW", &format!("A, RW{}", reg));
                return;
            }
        }
        let byte_add = match &strip_casts(r).kind {
            ExprKind::Bin(op @ (BinOp::Add | BinOp::Sub), x, c) if byte_source(x).1 => const_of(c).map(|k| (*op, byte_source(x).0, k)),
            _ => None,
        };
        if let (1, Some((op, x, k))) = (ty.size(&self.m), byte_add) {
            // byte arithmetic
            self.ev(x);
            self.emit(if op == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k as u8));
        } else if ty.size(&self.m) == 1 {
            // a byte of the other signedness: loaded as the variable's type
            let retyped = byte_retype(r, ty, &self.m);
            // a byte call of the other signedness: converted
            let resign_call = match &r.kind {
                ExprKind::Cast(x, _) if x.ty.size(&self.m) == 1 && x.ty.is_signed() != ty.is_signed() && matches!(x.kind, ExprKind::Call(..)) => Some(x.as_ref()),
                _ => None,
            };
            let n = std::mem::replace(&mut self.narrow_loads, converted);
            match (&retyped, resign_call) {
                (Some(y), _) => self.ev(y),
                (None, Some(x)) => {
                    self.ev(x);
                    self.emit0(if ty.is_signed() { "EXT" } else { "ZEXT" });
                }
                (None, None) => self.ev_narrow(r, ty),
            }
            self.narrow_loads = n;
        } else {
            self.ev(r);
        }
        // (optimized: to a variable in a register, the value kept in A)
        if self.level() >= 1 && matches!(m, Mem::Rv(_)) && std::env::var("NOSVRV").is_err() {
            self.store_mem(m, ty);
            return;
        }
        if reload && self.sym_address(strip_casts(r)).is_some() {
            self.store_mem(m, ty);
            self.ev(r);
            return;
        }
        let reg = self.to_reg();
        if !(std::env::var("NOKEEPREG1").is_err() && self.level() >= 1) {
            self.emit("MOVW", &format!("A, RW{}", reg));
        }
        self.store_mem(m, ty);
        self.emit("MOVW", &format!("A, RW{}", reg));
    }

    /// Two operands both reached through pointers held in memory: the
    /// pointers loaded into registers (one for the same pointer).
    fn ptr_pair(&mut self, a: &Expr, b: &Expr) -> Option<(Mem, Mem)> {
        let (sa, sb) = (strip_casts(a), strip_casts(b));
        if sa.ty.size(&self.m) > 2 || sb.ty.size(&self.m) > 2 || self.mem_operand(sa).is_some() || self.mem_operand(sb).is_some() {
            return None;
        }
        if matches!(sa.kind, ExprKind::Member(_, _, _, Some(_))) || matches!(sb.kind, ExprKind::Member(_, _, _, Some(_))) {
            return None;
        }
        let (pa, da) = ptr_disp(sa)?;
        let (pb, db) = ptr_disp(sb)?;
        // far data: both pointers in memory: RL0 and RL2 (each loaded)
        if pa.ty.is_far_ptr(&self.m) && pb.ty.is_far_ptr(&self.m) && self.m.far_data && self.rt == 0 && std::env::var("NOFARPP").is_err() {
            let ma = self.mem_operand(pa)?;
            let mb = self.mem_operand(pb)?;
            if !(-128..=127).contains(&da) || !(-128..=127).contains(&db) {
                return None;
            }
            self.emit("MOVL", &format!("A, {}", ma.fmt()));
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.emit("MOVL", &format!("A, {}", mb.fmt()));
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            return Some((Mem::RegL(0, da), Mem::RegL(2, db)));
        }
        if pa.ty.is_far_ptr(&self.m) || pb.ty.is_far_ptr(&self.m) {
            return None;
        }
        // a byte at the pointer itself is read through A, not a register
        if da == 0 && sa.ty.size(&self.m) == 1 || db == 0 && sb.ty.size(&self.m) == 1 {
            return None;
        }
        let ma = self.mem_operand(pa)?;
        let mb = self.mem_operand(pb)?;
        let r = self.rt;
        self.use_reg(r);
        self.emit("MOVW", &format!("RW{}, {}", r, ma.fmt()));
        if same_address(pa, pb) {
            return Some((Mem::Reg(r as u8, da), Mem::Reg(r as u8, db)));
        }
        let r1 = next_reg(r);
        self.use_reg(r1);
        self.emit("MOVW", &format!("RW{}, {}", r1, mb.fmt()));
        Some((Mem::Reg(r as u8, da), Mem::Reg(r1 as u8, db)))
    }

    /// A byte at p+d (d != 0) and a byte at a pointer itself: the first's
    /// pointer in a register before the second is read through A.
    fn ptr_first(&mut self, a: &Expr, b: &Expr) -> Option<Mem> {
        let (sa, sb) = (strip_casts(a), strip_casts(b));
        if sa.ty.size(&self.m) != 1 || sb.ty.size(&self.m) != 1 || self.mem_operand(sa).is_some() || self.mem_operand(sb).is_some() {
            return None;
        }
        if matches!(sa.kind, ExprKind::Member(_, _, _, Some(_))) || matches!(sb.kind, ExprKind::Member(_, _, _, Some(_))) {
            return None;
        }
        let (pa, da) = ptr_disp(sa)?;
        let (pb, db) = ptr_disp(sb)?;
        if da == 0 || db != 0 || pa.ty.is_far_ptr(&self.m) || pb.ty.is_far_ptr(&self.m) {
            return None;
        }
        let ma = self.mem_operand(pa)?;
        self.mem_operand(pb)?;
        if let Some(m) = self.shared_ptr(sa) {
            return Some(m);
        }
        let r = self.rt;
        self.use_reg(r);
        self.emit("MOVW", &format!("RW{}, {}", r, ma.fmt()));
        Some(Mem::Reg(r as u8, da))
    }

    /// The register holding the statement's shared pointer, if `e` is
    /// reached through it.
    fn shared_ptr(&self, e: &Expr) -> Option<Mem> {
        let (pp, reg) = self.ptr_reg.as_ref()?;
        let (pb, d) = ptr_disp(e)?;
        if same_address(pb, pp) && !pb.ty.is_far_ptr(&self.m) && !matches!(e.kind, ExprKind::Member(_, _, _, Some(_))) {
            return Some(Mem::Reg(*reg, d));
        }
        None
    }

    /// A store to an element at a block's kept scaled index: MOVEA of its
    /// address, into RW4 (the displacement left to the store) or, at the
    /// index's last read, its own register.
    fn level(&self) -> u32 {
        self.level_over.unwrap_or_else(|| self.cfg.level())
    }
    /// -O 3 and up (not -K SIZE): loops generated in a second pass
    fn loops_late(&self) -> bool {
        self.level() >= 3 && !self.cfg.kopts.iter().any(|k| k == "SIZE")
    }

    /// A value made in A alone: a symbol's address plus a kept row and a
    /// constant.
    fn is_simple_ptr_value(&mut self, r: &Expr) -> bool {
        let ExprKind::Bin(BinOp::Add, a, b) = &strip_casts(r).kind else { return false };
        self.sym_address(a).is_some() && matches!(&strip_casts(b).kind, ExprKind::Bin(BinOp::Add, x, k) if matches!(strip_casts(x).kind, ExprKind::Var(_)) && const_of(k).is_some())
    }

    fn cseb_store(&mut self, l: &Expr, r: &Expr) -> Option<Mem> {
        if self.level() == 0 || crate::opt::CSEB_USES.with(|m| m.borrow().is_empty()) {
            return None;
        }
        if l.ty.size(&self.m) > if std::env::var("NOCSBL").is_ok() { 2 } else { 4 } || l.ty.is_struct() || l.ty.is_float() {
            return None;
        }
        let (sym, o, d) = self.sym_offset(l)?;
        let ov = strip_casts(o);
        let ExprKind::Var(v) = &ov.kind else { return None };
        if !crate::opt::CSEB_USES.with(|m| m.borrow().contains_key(&std::rc::Rc::as_ptr(v))) {
            return None;
        }
        let Some(Mem::Rv(t)) = self.mem_operand(ov) else { return None };
        // (a row kept in its index's register: addressed through it)
        if std::env::var("NOCSBIDXS").is_err() && t < 4 && (crate::opt::CSB_IDX.with(|m| m.borrow().contains_key(&std::rc::Rc::as_ptr(v))) || crate::opt::CSB_LOFF.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v))) || std::env::var("NOCSBELS").is_err() && crate::opt::CSB_ELSE.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v))) && (d == 0 || std::env::var("NOCSBELSD").is_ok())) {
            return None;
        }
        let last = crate::opt::CSEB_LAST.with(|m| m.borrow().contains(&(std::rc::Rc::as_ptr(v), ov.line as u32)))
            && !(std::env::var("NOCSBELSD").is_err() && t < 4 && crate::opt::CSB_ELSE.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v))));
        if std::env::var("DBGCSB").is_ok() {
            eprintln!("cseb {} t={} last={} ptr={:p}", sym, t, last, ov);
        }
        // (one held in RW6/RW7: never changed in place)
        let last = last && !(std::env::var("NOCSB67").is_err() && t >= 6);
        // (the value read through the same kept row, at an offset)
        let same_row = std::env::var("NOCSBOFF").is_err() && crate::opt::mentions(r, std::rc::Rc::as_ptr(v));
        // (a row in a low register the stored value reads too: copied into
        // RW4 at the first such store, the copy addressed as a high row)
        if t < 4 && same_row && self.level() >= 1 && std::env::var("NOCSBCOPY").is_err() && self.is_simple_ptr_value(r) {
            let p = std::rc::Rc::as_ptr(v);
            if self.csb_copy.insert(p) {
                self.use_reg(4);
                self.emit("MOVW", &format!("RW4, VW{}", t));
            }
            self.emit("MOVW", &format!("A, #{}", sym));
            if last {
                self.emit("ADDW", "RW4, A");
                return Some(Mem::Reg(4, d));
            }
            self.emit("ADDW", "A, RW4");
            self.use_reg(5);
            self.emit("MOVW", "RW5, A");
            return Some(Mem::Reg(5, d));
        }
        let last = last && !same_row;
        if t >= 4 {
            // (no displacement from RW4..: the symbol added through A)
            if !last && !(self.is_simple(r) || const_of(r).is_some() || same_row) && !(std::env::var("NOCSBF4").is_err() && d == 0 && self.f.as_ref().map_or(false, |f| f.conts.is_empty())) {
                return None;
            }
            // (the last use at a displacement: folded into the symbol)
            if last && d != 0 && self.is_simple(r) && const_of(r).is_none() && std::env::var("NOCSB4D").is_err() {
                self.emit("MOVW", &format!("A, VW{}", t));
                self.emit("ADDW", &format!("A, #{}+{}", sym, d));
                self.emit("MOVW", &format!("VW{}, A", t));
                return Some(Mem::Vp(t, 0));
            }
            // (the row just set, still in A, a member's offset, a value
            // not constant: the symbol and offset added to it)
            if !last && !same_row && d != 0 && const_of(r).is_none() && std::env::var("NOCSBOFFB").is_err() && matches!(self.out.last(), Some(Line::Ins(o, a)) if o == "MOVW" && *a == format!("VW{}, A", t)) {
                self.emit("ADDW", &format!("A, #{}+{}", sym, d));
                let sc = if t == 4 { 5 } else { 4 };
                self.use_reg(sc as usize);
                self.emit("MOVW", &format!("RW{}, A", sc));
                return Some(Mem::Reg(sc, 0));
            }
            // (outside loops, a member's offset folded into the symbol, added
            // to the row: the member's address in a register of its own, or
            // at the row's last use, in the row's own)
            if std::env::var("NOCSBF4").is_err() && d != 0 && self.f.as_ref().map_or(false, |f| f.conts.is_empty()) && !same_row {
                self.emit("MOVW", &format!("A, VW{}", t));
                self.emit("ADDW", &format!("A, #{}+{}", sym, d));
                if last {
                    self.emit("MOVW", &format!("VW{}, A", t));
                    return Some(Mem::Vp(t, 0));
                }
                let sc = if t == 4 { 5 } else { 4 };
                self.use_reg(sc as usize);
                self.emit("MOVW", &format!("RW{}, A", sc));
                return Some(Mem::Reg(sc, 0));
            }
            self.emit("MOVW", &format!("A, #{}", sym));
            if last {
                self.emit("ADDW", &format!("VW{}, A", t));
                return Some(Mem::Vp(t, d));
            }
            self.emit("ADDW", &format!("A, VW{}", t));
            let sc = if t == 4 { 5 } else { 4 };
            self.emit("MOVW", &format!("RW{}, A", sc));
            return Some(Mem::Reg(sc, d));
        }
        if last {
            if std::env::var("CSBFOLD").is_ok() {
                let a = if d == 0 { sym } else { format!("{}+{}", sym, d) };
                self.emit("MOVEA", &format!("VW{}, @VW{}+{}", t, t, a));
                return Some(Mem::Vp(t, 0));
            }
            self.emit("MOVEA", &format!("VW{}, @VW{}+{}", t, t, sym));
            return Some(Mem::Vp(t, d));
        }
        // (a value that needs no register)
        if !(self.is_simple(r) || const_of(r).is_some()) {
            return None;
        }
        self.emit("MOVEA", &format!("RW4, @VW{}+{}", t, sym));
        Some(Mem::Reg(4, d))
    }

    /// `*(p + d)` / `p->m` addressed as @RWn+d: the pointer loaded or
    /// computed into the next register.
    fn reg_address(&mut self, e: &Expr) -> Option<Mem> {
        if let Some(m) = self.shared_ptr(e) {
            return Some(m);
        }
        let (pb, d) = ptr_disp(e)?;
        if pb.ty.is_far_ptr(&self.m) {
            return None;
        }
        let r = self.rt;
        if let Some(pm) = self.mem_operand(pb) {
            self.use_reg(r);
            self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
        } else {
            self.ev(pb);
            self.to_reg();
        }
        Some(Mem::Reg(r as u8, d))
    }

    /// An object at `&sym + offset + disp` with a computed offset.
    fn sym_offset<'e>(&mut self, e: &'e Expr) -> Option<(String, &'e Expr, i32)> {
        match &e.kind {
            ExprKind::Member(b, _, off, None) => {
                let (s, o, d) = self.sym_offset(b)?;
                Some((s, o, d + *off as i32))
            }
            ExprKind::Deref(p) => {
                let (p0, d) = split_disp(p);
                if let ExprKind::Bin(BinOp::Add, x, y) = &p0.kind {
                    fn gmember(e: &Expr) -> bool {
                        match &e.kind {
                            ExprKind::Var(var) => var.borrow().global,
                            ExprKind::Member(b, _, _, None) => gmember(b),
                            _ => false,
                        }
                    }
                    let mok = std::env::var("NOSOMEM").is_err() && self.level() >= 1;
                    for (s, o) in [(x, y), (y, x)] {
                        if matches!(&s.kind, ExprKind::Addr(v) if matches!(&v.kind, ExprKind::Var(var) if var.borrow().global) || mok && matches!(&v.kind, ExprKind::Member(..)) && gmember(v))
                            && const_of(o).is_none()
                            && !o.ty.is_ptr()
                        {
                            let name = self.sym_address(s)?;
                            return Some((name, o, d));
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// True if the object `e` lives in the stack frame.
    fn in_frame(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                !vb.global && vb.storage != Storage::Static
            }
            ExprKind::Member(b, ..) => self.in_frame(b),
            _ => false,
        }
    }

    /// `&sym`, `&sym.m`, `&sym[k]`, `&sym + k`: the symbol plus a constant.
    fn const_address(&mut self, e: &Expr) -> Option<String> {
        let (name, off) = self.const_address_parts(e)?;
        Some(match off {
            0 => name,
            o if o < 0 => format!("{}{}", name, o),
            o => format!("{}+{}", name, o),
        })
    }
    fn const_address_parts(&mut self, e: &Expr) -> Option<(String, i64)> {
        match &e.kind {
            ExprKind::Addr(x) => self.const_object_parts(x),
            ExprKind::Bin(BinOp::Add, a, k) if a.ty.is_ptr() => {
                // (a scaled index of constants: folded)
                let k = const_of(k).or_else(|| if std::env::var("NOSWONE").is_err() { const_of(&crate::parse::fold_expr((**k).clone())) } else { None })?;
                let (n, o) = self.const_address_parts(a)?;
                Some((n, o + k))
            }
            ExprKind::Cast(x, _) if e.ty.is_ptr() && x.ty.is_ptr() && e.ty.size(&self.m) == x.ty.size(&self.m) => self.const_address_parts(x),
            _ => None,
        }
    }

    /// A static object at a constant address: the symbol and offset.
    fn const_object_parts(&mut self, x: &Expr) -> Option<(String, i64)> {
        if x.ty.q & Q_FAR != 0 {
            return None;
        }
        match &x.kind {
            ExprKind::Var(_) => {
                if matches!(self.mem_operand(x), Some(Mem::Sym(_, _, Space::Io))) {
                    return None;
                }
                let (n, o) = self.sym_object(x)?;
                Some((n, o as i64))
            }
            ExprKind::Member(b, _, off, None) => {
                let (n, o) = self.const_object_parts(b)?;
                Some((n, o + *off as i64))
            }
            ExprKind::Deref(p) if !p.ty.is_far_ptr(&self.m) => self.const_address_parts(p),
            _ => None,
        }
    }

    fn sym_address(&mut self, e: &Expr) -> Option<String> {
        if let ExprKind::Bin(BinOp::Add, a, c) = &e.kind {
            // &sym + k, from a constant in an index
            if let (ExprKind::Addr(_), Some(k)) = (&a.kind, const_of(c)) {
                let n = self.sym_address(a)?;
                return Some(if k < 0 { format!("{}{}", n, k) } else { format!("{}+{}", n, k) });
            }
            return None;
        }
        if let ExprKind::Addr(x) = &e.kind {
            let (name, off) = self.sym_object(x)?;
            return if off == 0 { Some(name) } else { None };
        }
        // (T *)&sym: a near pointer cast
        if let ExprKind::Cast(x, _) = &e.kind {
            if e.ty.is_ptr() && x.ty.is_ptr() && e.ty.size(&self.m) == x.ty.size(&self.m) {
                return self.sym_address(x);
            }
        }
        None
    }

    /// A static object at a fixed offset from a symbol.
    fn sym_object(&self, x: &Expr) -> Option<(String, u32)> {
        match &x.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.global || vb.storage == Storage::Static {
                    return Some((
                        match self.static_labels.get(&vb.id) {
                            Some(l) => l.clone(),
                            None => format!("_{}", vb.name),
                        },
                        0,
                    ));
                }
                None
            }
            ExprKind::Member(b, _, off, None) => {
                let (n, o) = self.sym_object(b)?;
                Some((n, o + off))
            }
            _ => None,
        }
    }

    // ------------------------------------------------------------ assignment

    fn assign(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr, want: bool) {
        // (a register set from a word at a register pointer: loaded
        // straight into it)
        if op.is_none() && !want && std::env::var("NORVLD").is_err() && self.level() >= 1 && l.ty.size(&self.m) == 2 && strip_casts(r).ty.size(&self.m) == 2 {
            if let (Some(Mem::Rv(x)), ExprKind::Deref(p)) = (self.mem_operand(l), &strip_casts(r).kind) {
                if let Some(Mem::Rv(y)) = self.mem_operand(strip_casts(p)) {
                    if !p.ty.is_far_ptr(&self.m) && r.ty.q & Q_VOLATILE == 0 {
                        self.use_reg(x as usize);
                        self.use_reg(y as usize);
                        self.emit("MOVW", &format!("{}, @{}", Mem::Rv(x).fmt(), Mem::Rv(y).fmt()));
                        return;
                    }
                }
            }
        }
        // (a register set from the one it shares, less a word in memory:
        // subtracted in place)
        if op.is_none() && !want && std::env::var("NOREGSELF").is_err() && self.level() >= 1 && l.ty.size(&self.m) == 2 {
            if let ExprKind::Bin(bop @ BinOp::Sub, a, b) = &strip_casts(r).kind {
                if let (Some(Mem::Rv(x)), Some(Mem::Rv(y)), Some(Mem::Sym(..))) = (self.mem_operand(l), self.mem_operand(strip_casts(a)), self.mem_operand(strip_casts(b))) {
                    if x == y && !same_lvalue(l, strip_casts(a)) && strip_casts(a).ty.size(&self.m) == 2 && strip_casts(b).ty.size(&self.m) == 2 {
                        let bop = *bop;
                        let b = (**b).clone();
                        return self.assign(Some(bop), l, &b, want);
                    }
                }
            }
        }
        // (a byte register local set from a wider value: extended)
        let narrow = op.is_none() && l.ty.size(&self.m) == 1 && {
            let c = strip_casts(r);
            c.ty.size(&self.m) > 1 && (!matches!(c.kind, ExprKind::Const(_) | ExprKind::Call(..) | ExprKind::Var(_) | ExprKind::Member(_, _, _, Some(_)))
                || std::env::var("NOLVNARROW").is_err() && matches!(&c.kind, ExprKind::Var(v) if &*v.borrow().name == ".lv"))
        } && std::env::var("NORVX").is_err();
        let save = std::mem::replace(&mut self.rv_narrow, narrow);
        self.assign_in(op, l, r, want);
        self.rv_narrow = save;
    }

    fn assign_in(&mut self, op: Option<BinOp>, l: &Expr, r: &Expr, want: bool) {
        // (a stepped byte's new value, kept to be tested and stored: a
        // byte's step)
        if op.is_none() && matches!(&l.kind, ExprKind::Var(v) if &*v.borrow().name == ".sk") {
            if let ExprKind::Bin(o @ (BinOp::Add | BinOp::Sub), g, k) = &strip_casts(r).kind {
                if let (Some(m), Some(k)) = (self.mem_operand(strip_casts(g)), const_of(k)) {
                    if strip_casts(g).ty.size(&self.m) == 1 && !strip_casts(g).ty.is_signed() && (0..=15).contains(&k) {
                        self.load_mem(&m, &strip_casts(g).ty);
                        self.emit(if *o == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k));
                        if let Some(lm) = self.mem_operand(l) {
                            self.store_mem(&lm, &l.ty);
                        }
                        return;
                    }
                }
            }
        }
        // (level 4: a byte in memory `v = v + k + w`: the others loaded
        // last first, then v, summed, the constant last)
        if op.is_none() && !want && self.level() >= 4 && std::env::var("NOASUMB").is_err() && l.ty.size(&self.m) == 1 && l.ty.is_integer() {
            if let Some(lm @ Mem::Sym(..)) = self.mem_operand(l) {
                fn terms<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
                    match &e.kind {
                        ExprKind::Bin(BinOp::Add, a, b) => {
                            terms(a, out);
                            terms(b, out);
                        }
                        ExprKind::Cast(x, _) if matches!(x.kind, ExprKind::Bin(BinOp::Add, ..)) && x.ty.size(&Model::default()) == 2 => terms(x, out),
                        _ => out.push(e),
                    }
                }
                let mut ts = vec![];
                terms(strip_casts(r), &mut ts);
                let ks: Vec<i64> = ts.iter().filter_map(|t| const_of(t)).collect();
                let others: Vec<&Expr> = ts.iter().filter(|t| const_of(t).is_none()).copied().collect();
                let simple = others.iter().all(|t| matches!(self.mem_operand(strip_casts(t)), Some(Mem::Sym(..))) && strip_casts(t).ty.size(&self.m) == 1 && t.ty.size(&self.m) == 2);
                if ts.len() == 3 && ks.len() == 1 && others.len() == 2 && others.iter().any(|t| same_lvalue(strip_casts(t), l)) && simple && strip_casts(r).ty.size(&self.m) == 2 && !matches!(ts.last().map(|t| const_of(t)), Some(Some(_))) {
                    for t in others.iter().rev() {
                        self.ev(t);
                    }
                    self.emit("ADDW", "A");
                    self.load_const(ks[0], 2, false);
                    self.emit("ADDW", "A");
                    self.store_mem(&lm, &l.ty);
                    return;
                }
            }
        }
        // (level 4: `v = k + x + v` just after v was set from A: from A,
        // the others added, the constant last)
        if op.is_none() && !want && self.level() >= 4 && std::env::var("NOASUMA").is_err() {
            if let Some(lm @ (Mem::Rv(_) | Mem::RvL(_))) = self.mem_operand(l) {
                let sz = l.ty.size(&self.m);
                let held = format!("{}, A", lm.fmt());
                let just = matches!(self.out.iter().rev().find(|x| !matches!(x, Line::Dbg(_))), Some(Line::Ins(o, a)) if (o == "MOVL" && sz == 4 || o == "MOVW" && sz == 2) && *a == held);
                // (the statement setting it read no register local)
                let clean = {
                    let mut ok = true;
                    let mut skip_store = true;
                    let mut lead = true;
                    for x in self.out.iter().rev() {
                        if lead && matches!(x, Line::Dbg(_)) {
                            continue;
                        }
                        lead = false;
                        match x {
                            Line::Dbg(d) if d.contains("._LINE") => break,
                            Line::Label(_) | Line::Br(..) => break,
                            Line::Ins(_, a) => {
                                if skip_store { skip_store = false; continue; }
                                if a.contains("VW") || a.contains("VL") { ok = false; }
                            }
                            _ => {}
                        }
                    }
                    ok
                };
                if just && clean && r.ty.size(&self.m) == sz {
                    fn terms<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
                        match &strip_casts(e).kind {
                            ExprKind::Bin(BinOp::Add, a, b) => {
                                terms(a, out);
                                terms(b, out);
                            }
                            _ => out.push(e),
                        }
                    }
                    let mut ts = vec![];
                    terms(r, &mut ts);
                    let selfs: Vec<_> = ts.iter().filter(|t| same_lvalue(strip_casts(t), l)).collect();
                    let ks: Vec<i64> = ts.iter().filter_map(|t| const_of(t)).collect();
                    let others: Vec<&Expr> = ts.iter().filter(|t| !same_lvalue(strip_casts(t), l) && const_of(t).is_none()).copied().collect();
                    let ok = selfs.len() == 1 && ks.len() == 1 && others.iter().all(|t| strip_casts(t).ty.size(&self.m) == sz && matches!(self.mem_operand(strip_casts(t)), Some(Mem::Sym(..))));
                    if ok && !others.is_empty() {
                        let (add, sfx) = if sz == 4 { ("ADDL", "") } else { ("ADDW", "") };
                        let _ = sfx;
                        for t in &others {
                            let m = self.mem_operand(strip_casts(t)).unwrap();
                            self.emit(add, &format!("A, {}", m.fmt()));
                        }
                        let k = ks[0];
                        if sz == 4 { self.emit("ADDL", &format!("A, #{}", k as i32)); } else { self.emit("ADDW", &format!("A, #{}", k as i16)); }
                        self.store_mem(&lm, &l.ty);
                        return;
                    }
                }
            }
        }
        // (a test's conditional through its temporary: each arm's value
        // left in A, stored at the join)
        if let (None, ExprKind::Var(v), ExprKind::Cond(c, a, b)) = (op, &l.kind, &strip_casts(r).kind) {
            if &*v.borrow().name == ".ct" || std::env::var("NOCRMW").is_err() && &*v.borrow().name == ".rc" {
                if let Some(m) = self.mem_operand(l) {
                    let lelse = self.new_label();
                    let lend = self.new_label();
                    self.label_n += 1;
                    let arm_line = self.arm_line();
                    self.cond(c, false, &lelse);
                    if let Some(n) = arm_line {
                        self.line(n);
                    }
                    self.ev_narrow(a, &l.ty);
                    self.br("BRA", &lend);
                    if let Some(i) = self.kf_tail.take() {
                        let n = self.out.len();
                        if i + 2 == n && matches!(self.out[i], Line::Dbg(_)) && matches!(self.out[n - 1], Line::Br(..)) {
                            self.out.swap(i, n - 1);
                        }
                    }
                    self.label(&lelse);
                    if let Some(n) = arm_line {
                        self.line(n);
                    }
                    self.ev_narrow(b, &l.ty);
                    self.label(&lend);
                    if let Some(n) = arm_line {
                        self.line(n);
                    }
                    self.store_mem(&m, &l.ty);
                    return;
                }
            }
        }
        if op.is_none() && self.mem_operand(strip_casts(r)).is_some() {
            self.param_movea(r);
        }
        // (optimized: a word local set from another sharing its register,
        // less a constant: the constant taken off the register)
        if op.is_none() && !want && self.level() >= 1 && l.ty.size(&self.m) == 2 && std::env::var("NOSUBRR").is_err() {
            if let ExprKind::Bin(BinOp::Sub, x, k) = &strip_casts(r).kind {
                let sx = strip_casts(x);
                if let (Some(k), Some(Mem::Rv(a)), Some(Mem::Rv(b)), true) = (const_of(k), self.mem_operand(strip_casts(l)), self.mem_operand(sx), (sx.ty.size(&self.m) == 2 || !sx.ty.is_signed()) && !same_lvalue(sx, l)) {
                    if a == b && k != 1 {
                        self.emit("MOVW", &format!("A, #{}", k as u16));
                        self.use_reg(a as usize);
                        self.emit("SUBW", &format!("{}, A", Mem::Rv(a).fmt()));
                        return;
                    }
                }
            }
        }
        // optimized: a byte register local operated on: in A as a word,
        // extended back
        if let (Some(bop), Some(m @ Mem::Rv(_))) = (op, if self.level() >= 1 && l.ty.size(&self.m) == 1 { self.mem_operand(l) } else { None }) {
            if (matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) || matches!(bop, BinOp::Shr | BinOp::Shl) && std::env::var("NORVSH").is_err()) && !r.ty.is_float() && std::env::var("NORVOP").is_err() {
                let pty = if r.ty.size(&self.m) >= 2 { r.ty.unqual() } else { Ty::int() };
                // (a constant added or taken: byte arithmetic)
                if matches!(bop, BinOp::Add | BinOp::Sub) && std::env::var("NORVOPK").is_err() {
                    if let Some(k) = const_of(r).filter(|k| (0..=15).contains(k)) {
                        self.load_mem(&m, &l.ty);
                        self.emit(if bop == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k as u8));
                        self.rv_narrow = false;
                        self.store_mem(&m, &l.ty);
                        return;
                    }
                }
                // (the other operand first, then the register's word operated in)
                if matches!(bop, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) && const_of(r).is_none() && std::env::var("NORVOP2").is_err() {
                    self.ev(r);
                    let ins = match bop { BinOp::Add => "ADDW", BinOp::And => "ANDW", BinOp::Or => "ORW", _ => "XORW" };
                    self.emit(ins, &format!("A, {}", m.fmt()));
                    self.emit0(if l.ty.is_signed() { "EXT" } else { "ZEXT" });
                    self.store_mem(&m, &l.ty);
                    return;
                }
                let lw = Expr { kind: ExprKind::Cast(Box::new(l.clone()), true), ty: pty.clone(), line: l.line };
                let tmp = Expr { kind: ExprKind::Bin(bop, Box::new(lw), Box::new(r.clone())), ty: pty, line: l.line };
                self.ev(&tmp);
                self.emit0(if l.ty.is_signed() { "EXT" } else { "ZEXT" });
                self.store_mem(&m, &l.ty);
                return;
            }
        }
        // optimized: a byte register local set to a byte of the other
        // signedness: loaded as the local's type
        if op.is_none() && !want && self.level() >= 1 && l.ty.size(&self.m) == 1 && std::env::var("NORVRT").is_err() {
            if let Some(m @ Mem::Rv(_)) = self.mem_operand(l) {
                if let Some(y) = byte_retype(r, &l.ty, &self.m) {
                    if matches!(y.kind, ExprKind::Var(_)) && strip_casts(r).ty.is_signed() != l.ty.is_signed() {
                        if let Some(src) = self.mem_operand(&y).filter(|x| !matches!(x, Mem::Rv(_) | Mem::InA | Mem::InAx)) {
                            self.load_mem(&src, &l.ty);
                            self.store_mem(&m, &l.ty);
                            return;
                        }
                    }
                }
            }
        }
        // optimized: a byte register local set to a byte plus or minus a
        // constant: byte arithmetic
        if op.is_none() && !want && self.level() >= 1 && l.ty.size(&self.m) == 1 && std::env::var("NORVBA").is_err() {
            if let Some(m @ Mem::Rv(_)) = self.mem_operand(l) {
                // (a byte masked by a constant: a byte too)
                let masked = |x: &Expr| std::env::var("NORVBAM").is_err() && matches!(&strip_casts(x).kind, ExprKind::Bin(BinOp::And, y, c) if byte_source(y).1 && matches!(const_of(c), Some(0..=255)));
                let byte_add = match &strip_casts(r).kind {
                    ExprKind::Bin(o @ (BinOp::Add | BinOp::Sub), x, c) if byte_source(x).1 => const_of(c).map(|k| (*o, byte_source(x).0, k)),
                    ExprKind::Bin(o @ (BinOp::Add | BinOp::Sub), x, c) if masked(x) => const_of(c).map(|k| (*o, strip_casts(x), k)),
                    _ => None,
                };
                // (a shifted byte plus a byte in memory: the byte added)
                if std::env::var("NORVBSA").is_err() {
                    if let ExprKind::Bin(BinOp::Add, x, y) = &strip_casts(r).kind {
                        if matches!(&strip_casts(x).kind, ExprKind::Bin(BinOp::Shl, z, c) if byte_source(z).1 && const_of(c).is_some()) && byte_source(y).1 && !has_call(r) {
                            let yb = byte_source(y).0;
                            if let Some(ym) = self.mem_operand(yb).filter(|x| !matches!(x, Mem::Rv(_) | Mem::InA | Mem::InAx)) {
                                self.ev(x);
                                self.emit("ADD", &format!("A, {}", ym.fmt()));
                                self.rv_narrow = false;
                                self.store_mem(&m, &l.ty);
                                return;
                            }
                        }
                    }
                }
                if let Some((o, x, k)) = byte_add {
                    if !l.ty.is_signed() && (0..=15).contains(&k) {
                        self.ev(x);
                        self.emit(if o == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k as u8));
                        self.rv_narrow = false;
                        self.store_mem(&m, &l.ty);
                        return;
                    }
                }
            }
        }
        // optimized: a call's value stored through a kept global's address
        if op.is_none() && !want && self.level() >= 1 && matches!(strip_casts(r).kind, ExprKind::Call(..)) && l.ty.size(&self.m) <= 2 && !l.ty.is_float() && !l.ty.is_struct() && r.ty.size(&self.m) >= l.ty.size(&self.m) {
            if let Some(m @ Mem::Vp(..)) = self.mem_operand(l) {
                self.ev(r);
                self.store_mem(&m, &l.ty);
                return;
            }
        }
        // optimized: a frame address straight into a register local
        if op.is_none() && !want {
            // (a narrowed variable: only its low part read)
            if let (Some(Mem::Rv(n)), ExprKind::Cast(x, _)) = (self.mem_operand(l), &r.kind) {
                if r.ty.size(&self.m) < x.ty.size(&self.m) && r.ty.size(&self.m) == 1 && matches!(x.kind, ExprKind::Var(_)) {
                    if let Some(m) = self.mem_operand(x).filter(|m| !matches!(m, Mem::Rv(_) | Mem::InA | Mem::InAx)) {
                        self.load_mem(&m.offset(0), &r.ty);
                        self.use_reg(n as usize);
                        self.emit("MOVW", &format!("VW{}, A", n));
                        return;
                    }
                }
            }
            if let (Some(Mem::Rv(n)), ExprKind::Addr(x)) = (self.mem_operand(l), &r.kind) {
                if let Some(Mem::Frame(o)) = self.mem_operand(x) {
                    self.use_reg(n as usize);
                    self.emit("MOVEA", &format!("VW{}, {}", n, Mem::Frame(o).fmt()));
                    return;
                }
                // optimized: a global's address kept
                if let Some(Mem::Sym(sym, 0, Space::Near | Space::Dir)) = self.mem_operand(x) {
                    self.use_reg(n as usize);
                    self.emit("MOVW", &format!("VW{}, #{}", n, sym));
                    return;
                }
            }
            // optimized: a global pointer's value kept
            if let (Some(Mem::Rv(n)), ExprKind::Var(g)) = (self.mem_operand(l), &r.kind) {
                if g.borrow().ty.is_ptr() && l.ty.size(&self.m) == 2 {
                    if let Some(Mem::Sym(sym, d, Space::Near | Space::Dir)) = self.mem_operand(r) {
                        self.use_reg(n as usize);
                        self.emit("MOVW", &format!("VW{}, {}", n, Mem::Sym(sym, d, Space::Near).fmt()));
                        return;
                    }
                }
            }
        }
        if op.is_none() && !want && self.rt == 0 && self.call_store(l, r) {
            return;
        }
        if let (Some(bop), false) = (op, want) {
            if far_indexed(r, &self.m).is_none() && self.far_elem_rmw(l, bop, Some(r)) {
                return;
            }
        }
        if op.is_none() && self.m.far_data && self.rt == 0 && !want && std::env::var("NOFARCOPY2").is_err() {
            if let Some((da, sa)) = far_copy(l, r, &self.m) {
                if self.far_copy_emit(&da, &sa, &l.ty.clone()) {
                    return;
                }
            }
        }
        // (its value wanted)
        if op.is_none() && self.m.far_data && self.rt == 0 && want && std::env::var("NOFARCOPYW").is_err() {
            if let Some((da, sa)) = far_copy(l, r, &self.m) {
                if self.far_copy_want(&da, &sa, &l.ty.clone()) {
                    return;
                }
            }
        }
        if !want && op.is_none() && self.rt == 0 && self.far_helper_copy(l, r) {
            return;
        }
        if !want && matches!(op, None | Some(BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor)) {
            // far element = far element (op=): both indices first
            if let Some((ma, mb, ta, tb)) = self.far_pair_s(l, r, op.is_some(), true) {
                self.load_mem(&mb, &tb);
                match op {
                    None => self.store_mem(&ma, &ta),
                    Some(bop) => {
                        self.load_mem(&ma, &ta);
                        self.emit(rmw_ins(bop, 2), "A");
                        self.store_mem(&Mem::RegL(3, 0), &ta);
                    }
                }
                return;
            }
        }
        if !want && op.is_none() && self.rt == 0 && self.m.far_data && l.ty.size(&self.m) <= 2 && l.ty.q & Q_VOLATILE == 0 && !l.ty.is_struct() {
            // a far element stored from another (or it and a constant):
            // both indices, then both addresses
            let sr = strip_casts(r);
            let (src, k) = match &sr.kind {
                ExprKind::Bin(bop @ (BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor), x, c) if const_of(c).is_some() && sr.ty.size(&self.m) <= 2 => (strip_casts(x), Some((*bop, const_of(c).unwrap()))),
                _ => (sr, None),
            };
            if !src.ty.is_struct() && src.ty.size(&self.m) <= 2 && !is_bitfield(l) && !is_bitfield(src) {
                // (a row and a column of a far global: both into RL2 and RL3)
                if let (Some((bl, il, dl)), None, Some((sym, row, col, ds))) = (self.far_elem(l), self.far_elem(src), far_rowcol(src)) {
                    if !has_call(il) && !has_call(col) && p_far(src, &self.m) {
                        self.ev(il);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(row);
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.rt = 6;
                        self.ev(col);
                        self.rt = 0;
                        self.use_reg(6);
                        self.use_reg(7);
                        self.emit("MOVL", "RL3, A");
                        self.far_base_add(&bl, 0);
                        if matches!(&strip_casts(src).kind, ExprKind::Deref(p) if matches!(&split_disp(p).0.kind, ExprKind::Bin(_, x, _) if matches!(x.kind, ExprKind::Cast(..)))) {
                            // (a row of a 2-D array: row and column, then the symbol)
                            self.emit("MOVL", "A, RL2");
                            self.emit("ADDL", "A, RL3");
                            self.emit("ADDL", &format!("A, #{}", sym));
                        } else {
                            self.emit("MOVL", &format!("A, #{}", sym));
                            self.emit("ADDL", "A, RL2");
                            self.emit("ADDL", "A, RL3");
                        }
                        self.emit("MOVL", "RL2, A");
                        let ty = l.ty.unqual();
                        self.load_mem(&Mem::RegL(2, ds), &src.ty);
                        if let Some((bop, c)) = k {
                            self.far_op_const(bop, c, sr.ty.size(&self.m));
                        }
                        self.store_mem(&Mem::RegL(0, dl), &ty);
                        return;
                    }
                }
                if let (None, Some((sym, row, col, dl)), Some((bs, is, ds))) = (self.far_elem(l), far_rowcol(l), self.far_elem(src)) {
                    if !has_call(col) && !has_call(is) && p_far(l, &self.m) && calls_helper(row) {
                        // (a row and a column stored to: row, column, the
                        // source's index, then the addresses)
                        self.ev(row);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(col);
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.rt = 6;
                        self.ev(is);
                        self.rt = 0;
                        self.use_reg(6);
                        self.use_reg(7);
                        self.emit("MOVL", "RL3, A");
                        if matches!(&l.kind, ExprKind::Deref(p) if matches!(&split_disp(p).0.kind, ExprKind::Bin(_, x, _) if matches!(x.kind, ExprKind::Cast(..)))) {
                            self.emit("MOVL", "A, RL0");
                            self.emit("ADDL", "A, RL2");
                            self.emit("ADDL", &format!("A, #{}", sym));
                        } else {
                            self.emit("MOVL", &format!("A, #{}", sym));
                            self.emit("ADDL", "A, RL0");
                            self.emit("ADDL", "A, RL2");
                        }
                        self.emit("MOVL", "RL0, A");
                        match &bs {
                            FarBase::Sym(sy) => self.emit("MOVL", &format!("A, #{}", sy)),
                            FarBase::Frame(o) => {
                                self.emit("MOV", "A, USB");
                                self.emit("MOVEA", &format!("A, {}", Mem::Frame(*o).fmt()));
                            }
                            FarBase::Ptr(m) => self.emit("MOVL", &format!("A, {}", m.fmt())),
                        }
                        self.emit("ADDL", "A, RL3");
                        self.emit("MOVL", "RL2, A");
                        let ty = l.ty.unqual();
                        self.load_mem(&Mem::RegL(2, ds), &src.ty);
                        if let Some((bop, c)) = k {
                            self.far_op_const(bop, c, sr.ty.size(&self.m));
                        }
                        self.store_mem(&Mem::RegL(0, dl), &ty);
                        return;
                    }
                }
                let scaled = |i: &Expr| matches!(&strip_casts(i).kind, ExprKind::Bin(BinOp::Mul | BinOp::Shl, _, k) if const_of(k).is_some());
                if let (Some((bl, il, dl)), Some((bs, is, ds))) = (self.far_elem(l), self.far_elem(src)) {
                    if !has_call(il) && !has_call(is) && !(scaled(il) && scaled(is)) {
                        self.ev(il);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        self.ev(is);
                        self.rt = 0;
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.far_base_add(&bl, 0);
                        self.far_base_add(&bs, 2);
                        let ty = l.ty.unqual();
                        self.load_mem(&Mem::RegL(2, ds), &src.ty);
                        if let Some((bop, c)) = k {
                            self.far_op_const(bop, c, sr.ty.size(&self.m));
                        }
                        self.store_mem(&Mem::RegL(0, dl), &ty);
                        return;
                    }
                }
            }
        }
        if let (Some(bop @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)), true, false, true) =
            (op, l.ty.is_float(), want, l.ty.size(&self.m) == 4)
        {
            if self.mem_operand(l).is_none() && ptr_disp(l).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m)) && self.ix_base(l).is_none() {
                // through a pointer: its address held, the operand into RL2
                let m = self.rmw_address(l);
                let saved = self.rt;
                if let Mem::Reg(a, _) = m {
                    self.rt = self.rt.max(next_reg(a as usize));
                }
                self.ev(r);
                if bop == BinOp::Sub {
                    self.float_negate();
                }
                self.rt = saved;
                self.emit("MOVL", "RL2, A");
                self.load_mem(&m, &l.ty);
                let h = match bop {
                    BinOp::Add => "FADD",
                    BinOp::Sub => "FSUB",
                    BinOp::Mul => "FMUL",
                    _ => "FDIV",
                };
                self.helper(h);
                let c = self.call_op();
                self.emit(c, if h == "FSUB" { "FADD" } else { h });
                self.store_mem(&m, &l.ty);
                return;
            }
        }
        if let (Some(bop), true) = (op, l.ty.is_float()) {
            // x op= y on a float: x = x op y
            let tmp = Expr { kind: ExprKind::Bin(bop, Box::new(l.clone()), Box::new(r.clone())), ty: l.ty.unqual(), line: l.line };
            self.assign(None, l, &tmp, want);
            return;
        }
        if l.ty.size(&self.m) == 8 && l.ty.is_float() {
            self.emit("???", "double");
            return;
        }
        let ty = l.ty.clone();
        let sz = ty.size(&self.m);
        if ty.is_struct() {
            self.struct_copy(l, r);
            return;
        }
        // far data: a long stored at a computed far address from a far
        // global: the address in RL0, the value, then the bank from RW1
        if op.is_none() && self.m.far_data && self.rt == 0 && sz == 4 && !want && !ty.is_float() && std::env::var("NOFARLST").is_err() {
            if let (Some((base, d)), Some(Mem::Sym(_, _, Space::Far))) = (ptr_disp(l).filter(|_| !matches!(l.kind, ExprKind::Member(_, _, _, Some(_)))), self.mem_operand(strip_casts(r))) {
                if base.ty.is_far_ptr(&self.m) && self.mem_operand(base).is_none() && !has_call(base) && strip_casts(r).ty.size(&self.m) == 4 && (0..=127).contains(&d) {
                    self.ev(base);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.ev(r);
                    self.use_reg(4);
                    self.use_reg(5);
                    self.emit("MOVL", "RL2, A");
                    self.emit("MOVW", "A, RW1");
                    self.emit("MOV", "ADB, A");
                    self.emit("MOVL", "A, RL2");
                    self.store_mem(&Mem::Adb(0, d), &ty);
                    return;
                }
            }
        }
        // far data: through a pointer in memory, from a byte of a
        // helper-indexed row and column: the row and the column's element,
        // then the pointer (RL3), then the rest
        if op.is_none() && self.m.far_data && self.rt == 0 && sz == 1 && !want && std::env::var("NOHHST").is_err() {
            if let (ExprKind::Deref(lp), Some((rb, rd))) = (&l.kind, ptr_disp(strip_casts(r)).filter(|_| strip_casts(r).ty.size(&self.m) == 1 && !matches!(strip_casts(r).kind, ExprKind::Member(_, _, _, Some(_))))) {
                if let (Some(lm), Some(h)) = (self.mem_operand(lp).filter(|_| lp.ty.is_far_ptr(&self.m)), self.hh_parts(rb)) {
                    let rty = strip_casts(r).ty.clone();
                    self.hh_emit(&h, 0, &mut |g| {
                        g.emit("MOVL", &format!("A, {}", lm.fmt()));
                        g.use_reg(6);
                        g.use_reg(7);
                        g.emit("MOVL", "RL3, A");
                    });
                    self.emit("MOVL", "RL0, A");
                    self.load_mem(&Mem::RegL(0, rd), &rty);
                    self.store_mem(&Mem::RegL(3, 0), &ty);
                    return;
                }
            }
        }
        // far data: an element copied from another, both addressed through
        // helpers: the parts in frame temporaries and registers
        if op.is_none() && self.m.far_data && self.rt == 0 && !want && std::env::var("NOFARCOPY").is_err() {
            if let Some((da, sa)) = far_copy(l, r, &self.m) {
                if self.far_copy_emit(&da, &sa, &ty) {
                    return;
                }
            }
        }
        // far data: an element stored from another, both addressed through
        // helpers (not yet as the original: it spills to the frame): the
        // value pushed, the address, then the store
        if op.is_none() && self.m.far_data && self.rt == 0 && sz <= 2 && !want {
            if let (ExprKind::Deref(lp), ExprKind::Deref(rp)) = (&l.kind, &strip_casts(r).kind) {
                if lp.ty.size(&self.m) == 4 && rp.ty.size(&self.m) == 4 && calls_helper(lp) && calls_helper(rp) && !has_call(lp) && !has_call(rp) {
                    self.ev(r);
                    self.emit("PUSHW", "A");
                    self.ev(lp);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.emit("POPW", "A");
                    self.store_mem(&Mem::RegL(0, 0), &ty);
                    return;
                }
            }
        }
        if let (Some(bop), true) = (op, cond_spill_compound(l, r)) {
            if matches!(bop, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) && sz >= 2 {
                let ExprKind::Deref(p0) = &l.kind else { unreachable!() };
                let (p, d) = split_disp(p0);
                let vs = self.spill_slot_n(1);
                let asl = self.spill_slot_n(2);
                let farp = p.ty.is_far_ptr(&self.m);
                if farp && self.f16 {
                    self.emit("???", "far ?: compound (F2MC-16F)");
                    return;
                }
                self.ev(p);
                self.store_mem(&asl, &p.ty);
                self.use_reg(0);
                let dm = if farp {
                    // (far: the address reloaded, its bank into ADB)
                    self.emit("MOVL", &format!("A, {}", asl.fmt()));
                    self.emit("MOVW", "RW0, A");
                    self.emit0("SWAPW");
                    self.emit("MOV", "ADB, A");
                    Mem::Adb(0, d)
                } else {
                    self.emit("MOVW", &format!("RW0, {}", asl.fmt()));
                    Mem::Reg(0, d)
                };
                self.load_mem(&dm, &ty);
                self.store_mem(&vs, &ty);
                let c = strip_casts(r);
                let t = self.cond_to_temp(c);
                self.f.as_mut().unwrap().temp_next += 2;
                if farp {
                    if sz != 4 {
                        self.emit("???", "far ?: compound (word)");
                        return;
                    }
                    self.emit("MOVL", &format!("A, {}", asl.fmt()));
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                } else {
                    self.emit("MOVW", &format!("RW0, {}", asl.fmt()));
                }
                let ins = match bop {
                    BinOp::Add => "ADD",
                    BinOp::And => "AND",
                    BinOp::Or => "OR",
                    _ => "XOR",
                };
                let ins = format!("{}{}", ins, if sz == 4 { "L" } else { "W" });
                if c.ty.size(&self.m) == sz {
                    // the old value, then the ?: value as the operand
                    self.load_mem(&vs, &ty);
                    self.emit(&ins, &format!("A, {}", t.fmt()));
                } else {
                    self.load_mem(&t, &c.ty);
                    if sz == 4 {
                        self.emit0(if c.ty.is_signed() { "EXTW" } else { "ZEXTW" });
                    }
                    self.emit(&ins, &format!("A, {}", vs.fmt()));
                }
                if farp {
                    self.use_reg(4);
                    self.use_reg(5);
                    self.emit("MOVL", "RL2, A");
                    self.emit("MOVW", "A, RW1");
                    self.emit("MOV", "ADB, A");
                    self.emit("MOVL", "A, RL2");
                    self.store_mem(&Mem::Adb(0, d), &ty);
                    if want {
                        self.emit("???", "far ?: compound value");
                    }
                    return;
                }
                self.store_mem(&Mem::Reg(0, d), &ty);
                if want {
                    self.load_mem(&Mem::Reg(0, d), &ty);
                }
                return;
            }
        }
        if op.is_none() && cond_spill_index(l, r).is_some() && sz <= 2 {
            // the index spilled, the ?: into its temporary, then the store
            let ExprKind::Deref(p) = &l.kind else { unreachable!() };
            let ExprKind::Bin(BinOp::Add, base, idx) = &p.kind else { unreachable!() };
            let sp = self.spill_slot();
            self.ev(idx);
            let farix = self.m.far_data && std::env::var("NOFARSPIX").is_err();
            if farix {
                self.store_mem(&sp, &idx.ty);
                let t = self.cond_to_temp(strip_casts(r));
                self.f.as_mut().unwrap().temp_next += 1;
                self.ev(base);
                self.emit("ADDL", &format!("A, {}", sp.fmt()));
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.load_mem(&t, &strip_casts(r).ty);
                self.store_mem(&Mem::RegL(0, 0), &ty);
                if want {
                    self.load_mem(&Mem::RegL(0, 0), &ty);
                }
                return;
            }
            self.store_mem(&sp, &Ty::int());
            let t = self.cond_to_temp(strip_casts(r));
            self.f.as_mut().unwrap().temp_next += 1;
            self.ev(base);
            self.emit("ADDW", &format!("A, {}", sp.fmt()));
            self.use_reg(0);
            self.emit("MOVW", "RW0, A");
            self.load_mem(&t, &strip_casts(r).ty);
            self.store_mem(&Mem::Reg(0, 0), &ty);
            if want {
                self.load_mem(&Mem::Reg(0, 0), &ty);
            }
            return;
        }
        if !want && op.is_none() && sz <= 2 && self.m.far_data && l.ty.q & Q_VOLATILE == 0 && self.rt == 0 && self.frame_index(l).is_some() {
            let sr = strip_casts(r);
            let far_postinc = matches!(&sr.kind, ExprKind::Deref(p) if matches!(&p.kind, ExprKind::IncDec(_, false, x) if x.ty.is_far_ptr(&self.m) && self.mem_operand(x).is_some()));
            if far_postinc && !self.f16 {
                // far data: the index first, the pointer stepped, then the
                // element's address
                let at = self.out.len();
                let m = self.address_operand(l);
                let pos = self.out[at..].iter().position(|x| matches!(x, Line::Ins(o, a) if o == "MOV" && a == "A, USB"));
                if let (Mem::RegL(0, _), Some(pos)) = (&m, pos) {
                    let tail = self.out.split_off(at + pos);
                    self.rt = 4;
                    let mr = self.address_operand(sr);
                    self.rt = 0;
                    self.out.extend(tail);
                    self.load_mem(&mr, &sr.ty);
                    self.store_mem(&m, &ty);
                    return;
                }
                self.emit("???", "far frame element = *p++");
                return;
            }
        }
        if !want && sz <= 2 && l.ty.q & Q_VOLATILE == 0 && !self.m.far_data {
            if let Some((fo, idx, d)) = self.frame_index(l) {
                let sr = strip_casts(r);
                let call = matches!(sr.kind, ExprKind::Call(..)) && op.is_none();
                let postinc = op.is_none() && matches!(&sr.kind, ExprKind::Deref(p) if matches!(p.kind, ExprKind::IncDec(_, false, _)));
                let rmw = matches!(op, Some(BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor))
                    && sz == 2
                    && (const_of(r).is_some() || op != Some(BinOp::Sub) && self.mem_operand(sr).is_some());
                // (*p++ with p and the index in registers: the value read
                // and p stepped first, then the address formed)
                if postinc && std::env::var("NOPIREG").is_err() && self.level() >= 1 && d == 0 {
                    if let (ExprKind::Deref(pp), Some(Mem::Rv(ix))) = (&sr.kind, self.mem_operand(strip_casts(idx))) {
                        if let ExprKind::IncDec(inc, false, x) = &pp.kind {
                            if let (Some(Mem::Rv(pr)), Some(1)) = (self.mem_operand(x), x.ty.pointee().map(|t| t.size(&self.m))) {
                                self.load_mem(&Mem::Vp(pr, 0), &sr.ty);
                                let v = self.to_reg();
                                self.bump(1);
                                self.emit(if *inc { "INCW" } else { "DECW" }, &format!("VW{}", pr));
                                self.emit("MOVEA", &format!("A, {}", Mem::Frame(fo).fmt()));
                                self.emit("ADDW", &format!("A, VW{}", ix));
                                let a = self.to_reg();
                                self.unbump(1);
                                self.emit("MOVW", &format!("A, RW{}", v));
                                self.store_mem(&Mem::Reg(a as u8, 0), &ty);
                                return;
                            }
                        }
                    }
                }
                if call || postinc || rmw {
                    // the index kept in a register, the element's address
                    // formed from it after the right side's preparation
                    self.ev(idx);
                    let r0 = self.to_reg();
                    self.bump(1);
                    let addr = |g: &mut Self| {
                        g.emit("MOVEA", &format!("A, {}", Mem::Frame(fo).fmt()));
                        g.emit("ADDW", &format!("A, RW{}", r0));
                    };
                    if call {
                        self.ev(r);
                        let r1 = self.to_reg();
                        addr(self);
                        self.to_reg_at(r0);
                        self.emit("MOVW", &format!("A, RW{}", r1));
                        self.store_mem(&Mem::Reg(r0 as u8, d), &ty);
                    } else if postinc {
                        let m = self.address_operand(sr);
                        addr(self);
                        self.to_reg_at(r0);
                        self.load_mem(&m, &sr.ty);
                        self.store_mem(&Mem::Reg(r0 as u8, d), &ty);
                    } else {
                        // the address twice: one kept, one loaded through
                        addr(self);
                        let r1 = self.to_reg();
                        addr(self);
                        let src = if d == 0 { Mem::AtA } else { Mem::Reg(self.to_reg() as u8, d) };
                        self.load_mem(&src, &ty);
                        let bop = op.unwrap();
                        let ins = rmw_ins(bop, 2);
                        match const_of(r) {
                            Some(k) if (0..=15).contains(&k) => {
                                self.emit("MOVN", &format!("A, #{}", k));
                                self.emit(ins, "A");
                            }
                            Some(k) => {
                                let k = if sz == 1 { k & 0xff } else { k as i16 as i64 };
                                self.emit(ins, &format!("A, #{}", k));
                            }
                            None => {
                                let m = self.mem_operand(sr).unwrap();
                                if sr.ty.size(&self.m) == 2 {
                                    self.emit(ins, &format!("A, {}", m.fmt()));
                                } else {
                                    self.load_mem(&m, &sr.ty);
                                    self.emit(ins, "A");
                                }
                            }
                        }
                        self.store_mem(&Mem::Reg(r1 as u8, d), &ty);
                    }
                    self.unbump(1);
                    return;
                }
            }
        }
        if op.is_none() && !want && self.rt == 0 && sz <= 4 && !matches!(l.kind, ExprKind::Member(_, _, _, Some(_))) {
            // sym[i] = call(): the index kept across the call, then the
            // element's address formed from it
            let (core, widen) = match &r.kind {
                ExprKind::Cast(x, _) if matches!(x.kind, ExprKind::Call(..)) && x.ty.size(&self.m) == 2 && sz == 4 => (&**x, true),
                _ => (r, false),
            };
            if matches!(core.kind, ExprKind::Call(..)) && (core.ty.size(&self.m) == sz || widen || sz == 1) {
                if let Some((sym, off, disp)) = self.sym_offset(l) {
                    if self.m.far_data && self.obj_far(l) {
                        if core.ty.size(&self.m) != 4 || sz != 4 {
                            self.emit("???", "far sym[i] = call()");
                            return;
                        }
                        // far data: the index in RL0 across the call, the
                        // result in RL2, the address split into ADB and RW0
                        self.ev(off);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 2;
                        self.ev(core);
                        self.rt = 0;
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.emit("MOVL", &format!("A, #{}", sym));
                        self.emit("ADDL", "A, RL0");
                        self.emit("MOVW", "RW0, A");
                        self.emit0("SWAPW");
                        self.emit("MOV", "ADB, A");
                        self.emit("MOVL", "A, RL2");
                        self.emit("MOVL", &format!("ADB:@RW0{}, A", if disp == 0 { String::new() } else { format!("+{}", disp) }));
                        return;
                    }
                    // (-O 4: the call first, then the element's address,
                    // the member's offset in the symbol)
                    if std::env::var("NOCALLIDX4").is_err() && self.level() >= 4 && disp != 0 && core.ty.size(&self.m) == 4 && sz == 4 && matches!(self.mem_operand(strip_casts(off)), Some(Mem::Rv(_))) {
                        // (the index's common value set just before, in
                        // this statement: set after the call)
                        let Some(Mem::Rv(rv)) = self.mem_operand(strip_casts(off)) else { unreachable!() };
                        let st = self.out.iter().rposition(|x| matches!(x, Line::Dbg(d) if d.contains("._LINE"))).map_or(self.out.len(), |p| p + 1);
                        let tail_ok = self.out.len() > st && self.out[st..].iter().all(|x| matches!(x, Line::Ins(..))) && matches!(self.out.last(), Some(Line::Ins(o, a)) if o == "MOVW" && *a == format!("VW{}, A", rv));
                        let moved: Vec<Line> = if tail_ok { self.out.drain(st..).collect() } else { vec![] };
                        self.ev(core);
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        if moved.is_empty() {
                            self.ev(off);
                        } else {
                            self.out.extend(moved);
                        }
                        self.emit("ADDW", &format!("A, #{}+{}", sym, disp));
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.emit("MOVL", "A, RL2");
                        self.store_mem(&Mem::Reg(0, 0), &ty);
                        return;
                    }
                    // (a kept index and a member's offset: summed before the
                    // call, the array's address added after it)
                    if std::env::var("NOCALLIDX").is_err() && disp != 0 && core.ty.size(&self.m) == 4 && sz == 4 && matches!(self.mem_operand(strip_casts(off)), Some(Mem::Rv(_))) {
                        self.ev(off);
                        self.load_const(disp as i64, 2, false);
                        self.emit("ADDW", "A");
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.rt = 1;
                        self.ev(core);
                        self.rt = 0;
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.emit("MOVW", &format!("A, #{}", sym));
                        self.emit("ADDW", "RW0, A");
                        self.emit("MOVL", "A, RL2");
                        self.store_mem(&Mem::Reg(0, 0), &ty);
                        return;
                    }
                    self.ev(off);
                    self.use_reg(0);
                    self.emit("MOVW", "RW0, A");
                    self.rt = 1;
                    self.ev(core);
                    self.rt = 0;
                    if core.ty.size(&self.m) == 4 {
                        self.emit("MOVL", "RL2, A");
                    } else {
                        self.use_reg(1);
                        self.emit("MOVW", "RW1, A");
                    }
                    self.emit("MOVEA", &format!("RW0, @RW0+{}", sym));
                    if core.ty.size(&self.m) == 4 {
                        self.emit("MOVL", "A, RL2");
                    } else {
                        self.emit("MOVW", "A, RW1");
                    }
                    if widen {
                        self.emit0(if core.ty.is_signed() { "EXTW" } else { "ZEXTW" });
                    }
                    self.store_mem(&Mem::Reg(0, disp), &ty);
                    return;
                }
            }
        }
        if let (None, false, ExprKind::Assign(None, l2, r2)) = (op, want, &strip_casts(r).kind) {
            // x = y = k: two stores of the constant (through one pointer
            // register when both go through the same pointer)
            let plain = |e: &Expr| !matches!(e.kind, ExprKind::Member(_, _, _, Some(_))) && !e.ty.is_struct();
            if const_of(r2).is_some() && sz <= 2 && plain(l) && plain(l2) && l2.ty.size(&self.m) == sz {
                if let (Some((p1, d1)), Some((p2, d2))) = (ptr_disp(l), ptr_disp(l2)) {
                    if same_address(p1, p2) && !p1.ty.is_far_ptr(&self.m) && self.mem_operand(l).is_none() {
                        if let Some(pm) = self.mem_operand(p1) {
                            let k = self.rt;
                            self.use_reg(k);
                            self.emit("MOVW", &format!("RW{}, {}", k, pm.fmt()));
                            let t2 = l2.ty.clone();
                            self.store_to(&Mem::Reg(k as u8, d2), &t2, r2);
                            self.store_to(&Mem::Reg(k as u8, d1), &ty, r2);
                            return;
                        }
                    }
                }
                if self.mem_operand(l).is_some() && self.mem_operand(l2).is_some() {
                    self.assign(None, l2, r2, false);
                    self.assign(None, l, r2, false);
                    return;
                }
            }
        }
        if let (Some(_), false, None) = (op, want, &self.ptr_reg) {
            // x op= y through a pointer in memory that y also uses: the
            // pointer loaded once, shared
            let sl = !matches!(l.kind, ExprKind::Member(_, _, _, Some(_))) && !l.ty.is_struct() && (sz <= 2 || sz == 4 && op == Some(BinOp::Mul));
            if let (true, Some((pl, _))) = (sl, ptr_disp(l)) {
                if !pl.ty.is_far_ptr(&self.m) && self.mem_operand(l).is_none() {
                    if let Some(pm) = self.mem_operand(pl) {
                        let mut uses = false;
                        let mut calls = false;
                        crate::ast::walk_expr(r, &mut |x| {
                            calls |= matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..));
                            if let Some((pb, _)) = ptr_disp(x) {
                                uses |= same_address(pb, pl);
                            }
                        });
                        if uses && !calls {
                            let k = self.rt;
                            self.use_reg(k);
                            self.emit("MOVW", &format!("RW{}, {}", k, pm.fmt()));
                            self.ptr_reg = Some((pl.clone(), k as u8));
                            self.bump(1);
                            self.assign(op, l, r, false);
                            self.unbump(1);
                            self.ptr_reg = None;
                            return;
                        }
                    }
                }
            }
        }
        if let (None, false) = (op, want) {
            let plain = |e: &Expr| !matches!(e.kind, ExprKind::Member(_, _, _, Some(_))) && !e.ty.is_struct();
            let near_mem_ptr = |g: &mut Self, e: &Expr| match ptr_disp(e) {
                Some((pb, _)) => !pb.ty.is_far_ptr(&g.m) && g.mem_operand(pb).is_some() && g.mem_operand(e).is_none(),
                None => false,
            };
            if sz <= 2 && plain(l) && near_mem_ptr(self, l) {
                let (pl, dl) = ptr_disp(l).unwrap();
                let mut uses = false;
                let mut calls = false;
                crate::ast::walk_expr(r, &mut |x| {
                    calls |= matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..));
                    if let Some((pb, _)) = ptr_disp(x) {
                        uses |= same_address(pb, pl);
                    }
                });
                // *p = *p op x: as *p op= x
                let compound = match &strip_casts(r).kind {
                    ExprKind::Bin(bop, a, b)
                        if matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr)
                            && same_lvalue(strip_casts(a), l) =>
                    {
                        Some((*bop, b.as_ref()))
                    }
                    _ => None,
                };
                // the right side uses the same pointer: loaded once into a
                // register, used for both
                let shared = uses && !calls && self.ptr_reg.is_none();
                if shared {
                    let pm = self.mem_operand(pl).unwrap();
                    let k = self.rt;
                    self.use_reg(k);
                    self.emit("MOVW", &format!("RW{}, {}", k, pm.fmt()));
                    self.ptr_reg = Some((pl.clone(), k as u8));
                    self.bump(1);
                }
                match compound {
                    Some((bop, b)) => self.assign(Some(bop), l, b, false),
                    None if shared => {
                        let k = self.ptr_reg.as_ref().unwrap().1;
                        self.store_to(&Mem::Reg(k, dl), &ty, r);
                    }
                    None => {}
                }
                if shared {
                    self.unbump(1);
                    self.ptr_reg = None;
                }
                if compound.is_some() || shared {
                    return;
                }
            }
        }
        if let (None, false) = (op, want) {
            // p->a = p->b: the pointer loaded once
            let sr = strip_casts(r);
            let plain = |e: &Expr| !matches!(e.kind, ExprKind::Member(_, _, _, Some(_)));
            if sz <= 2 && sr.ty.size(&self.m) == sz && plain(l) && plain(sr) && self.mem_operand(l).is_none() && self.mem_operand(sr).is_none() {
                if let (Some((pl, dl)), Some((pr, dr))) = (ptr_disp(l), ptr_disp(sr)) {
                    if same_address(pl, pr) && !pl.ty.is_far_ptr(&self.m) {
                        if let Some(pm) = self.mem_operand(pl) {
                            let k = self.rt;
                            self.use_reg(k);
                            self.emit("MOVW", &format!("RW{}, {}", k, pm.fmt()));
                            self.load_mem(&Mem::Reg(k as u8, dr), &sr.ty);
                            self.store_mem(&Mem::Reg(k as u8, dl), &ty);
                            return;
                        }
                    }
                }
            }
        }
        if let (None, false, Some(k)) = (op, want, const_of(r)) {
            // a constant needing an immediate, through a pointer held in
            // memory: stored from the pointer's register
            let imm = match sz { 1 => (k as u8) > 15, 2 => (k as u16) > 255, _ => false };
            let plain = !matches!(l.kind, ExprKind::Member(_, _, _, Some(_)));
            if imm && plain && self.mem_operand(l).is_none() {
                if let Some((pb, _)) = ptr_disp(l) {
                    if !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some() {
                        let m = self.reg_address(l).unwrap();
                        self.store_to(&m, &ty, r);
                        return;
                    }
                }
            }
        }
        if let ExprKind::Member(_, _, _, Some((_, w))) = &l.kind {
            if want && op.is_none() && *w == 1 && const_of(r).is_none() && !self.is_simple(r) {
                if let Some(f) = self.field_access(l).filter(|f| matches!(f.mem, Mem::Sym(..))) {
                    // the value kept in a register, stored, then cut
                    self.ev_narrow(r, &l.ty);
                    let reg = self.to_reg();
                    self.emit("MOVW", &format!("A, RW{}", reg));
                    self.emit("AND", "A, #1");
                    self.emit("MOVB", &format!("{}:{}, A", f.mem.fmt_pref(), f.bo));
                    self.emit("MOVW", &format!("A, RW{}", reg));
                    self.and_const(1, 2);
                    return;
                }
            }
            self.store_bitfield(l, op, r);
            if want {
                // the value stored: the right side cut to the field's width
                if let (None, Some(k)) = (op, const_of(r)) {
                    self.load_const(k, 2, false);
                    self.and_const((1i64 << *w) - 1, 2);
                } else {
                    self.load_bitfield(l);
                }
            }
            return;
        }
        match op {
            None => {
                if let (ExprKind::Cond(c, a, b), false) = (&strip_casts(r).kind, want) {
                    if cond_distributes(l, r) {
                        let conv = |x: &Expr| -> Expr {
                            if r.ty.size(&Model::default()) == x.ty.size(&Model::default()) {
                                x.clone()
                            } else {
                                Expr { kind: ExprKind::Cast(Box::new(x.clone()), true), ty: r.ty.clone(), line: x.line }
                            }
                        };
                        let lelse = self.new_label();
                        let lend = self.new_label();
                        self.label_n += 1;
                        // optimized: the statement's line at each arm
                        let arm_line = self.arm_line();
                        self.cond(c, false, &lelse);
                        if let Some(n) = arm_line {
                            self.line(n);
                        }
                        self.assign(None, l, &conv(a), false);
                        self.br("BRA", &lend);
                        self.label(&lelse);
                        if let Some(n) = arm_line {
                            self.line(n);
                        }
                        self.assign(None, l, &conv(b), false);
                        self.label(&lend);
                        return;
                    }
                }
                if let Some(m) = self.mem_operand(l) {
                    // i = -i, i = ~i: in place
                    if let ExprKind::Un(uop @ (UnOp::Neg | UnOp::Not), x) = &strip_casts(r).kind {
                        let in_reg = std::env::var("NOREGNOT").is_err() && { let f = m.fmt(); f.starts_with("RW") || f.starts_with("VW") || f.starts_with('R') && f[1..].parse::<u8>().is_ok() };
                        // (optimized: through A)
                        let opt_a = std::env::var("NONEGMEM").is_err() && self.level() >= 1;
                        if opt_a && sz == 1 && *uop == UnOp::Neg && !want && same_lvalue(strip_casts(x), l) && !in_reg {
                            // (a byte: 0 - x)
                            self.emit("MOVN", "A, #0");
                            self.ev(x);
                            self.emit("SUBW", "A");
                            self.store_mem(&m, &ty);
                            return;
                        }
                        if sz <= 2 && !want && same_lvalue(strip_casts(x), l) && !in_reg && !opt_a {
                            let ins = if *uop == UnOp::Neg { "NEG" } else { "NOT" };
                            self.emit(&format!("{}{}", ins, if sz == 2 { "W" } else { "" }), &m.fmt());
                            return;
                        }
                    }
                    // a long one more or less: INCL, DECL
                    if let ExprKind::Bin(bop @ (BinOp::Add | BinOp::Sub), a, b) = &strip_casts(r).kind {
                        if sz == 4 && !want && !ty.is_float() && same_lvalue(strip_casts(a), l) && const_of(strip_casts(b)) == Some(1) {
                            self.emit(if *bop == BinOp::Add { "INCL" } else { "DECL" }, &m.fmt());
                            return;
                        }
                    }
                    // i = i op j  ->  i op= j;  i = j + i  ->  i += j
                    if let ExprKind::Bin(bop, a, b) = &strip_casts(r).kind {
                        if matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) && sz <= 2 && !want {
                            let (a, b) = (strip_casts(a), strip_casts(b));
                            let o1 = self.level() >= 1 && sz == 1 && (matches!(m, Mem::Sym(..)) || std::env::var("NOADDG").is_err() && { let f = m.fmt(); f.starts_with("@RW") || f.starts_with("@VW") }) && !self.m.far_data;
                            // (one more or less: INC, DEC)
                            if matches!(bop, BinOp::Add | BinOp::Sub) && same_lvalue(a, l) && const_of(b) == Some(1) {
                                self.emit(&format!("{}{}", if *bop == BinOp::Add { "INC" } else { "DEC" }, if sz == 1 { "" } else { "W" }), &m.fmt());
                                return;
                            }
                            if *bop == BinOp::Add && same_lvalue(b, l) && const_of(a) == Some(1) {
                                self.emit(if sz == 1 { "INC" } else { "INCW" }, &m.fmt());
                                return;
                            }
                            // optimized: a byte's x = x op y in memory but for
                            // a difference; y op x loaded
                            let plain_b = self.mem_operand(b).is_some()
                                || matches!(b.kind, ExprKind::Member(_, _, _, None)) && ptr_disp(b).map_or(false, |(pb, _)| self.mem_operand(pb).is_some());
                            if o1 && const_of(b).is_none() && const_of(a).is_none() && (plain_b || !same_lvalue(a, l) || *bop == BinOp::Sub) {
                                if same_lvalue(a, l) && *bop != BinOp::Sub {
                                    self.ev(b);
                                    self.emit(rmw_ins(*bop, 1), &format!("{}, A", m.fmt()));
                                    return;
                                }
                                // (x = y op x, y a local in a register: in memory)
                                if std::env::var("NORMWSWAP").is_err() && same_lvalue(b, l) && *bop != BinOp::Sub && matches!(self.mem_operand(a), Some(Mem::Rv(_))) {
                                    self.ev(a);
                                    self.emit(rmw_ins(*bop, 1), &format!("{}, A", m.fmt()));
                                    return;
                                }
                                self.store_to(&m, &ty, r);
                                return;
                            }
                            let other = if same_lvalue(a, l) {
                                if sz == 1 && *bop != BinOp::Sub && const_of(b).is_none() {
                                    self.ev(b);
                                    // (a local in a register: the register as the operand)
                                    if let (Mem::Rv(rr), true) = (&m, std::env::var("NORVOP1").is_err() && self.level() >= 1 && matches!(*bop, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor)) {
                                        let rr = *rr;
                                        self.use_reg(rr as usize);
                                        self.emit(rmw_ins(*bop, 2), &format!("A, {}", Mem::Rv(rr).fmt()));
                                        self.store_mem(&m, &ty);
                                        return;
                                    }
                                    self.load_mem(&m, &ty);
                                    self.emit(&format!("{}W", rmw_ins(*bop, 2).trim_end_matches('W')), "A");
                                    self.store_mem(&m, &ty);
                                    return;
                                }
                                Some(b)
                            } else if same_lvalue(b, l) && *bop != BinOp::Sub {
                                // a byte: only a constant or a plain load goes
                                // to memory; else the target is loaded after
                                let plain = const_of(a).is_some() || self.mem_operand(a).is_some()
                                    || matches!(a.kind, ExprKind::Member(_, _, _, None)) && ptr_disp(a).map_or(false, |(pb, _)| self.mem_operand(pb).is_some());
                                if sz == 1 && !plain {
                                    self.ev(a);
                                    self.load_mem(&m, &ty);
                                    self.emit(&format!("{}W", rmw_ins(*bop, 2).trim_end_matches('W')), "A");
                                    self.store_mem(&m, &ty);
                                    return;
                                }
                                Some(a)
                            } else {
                                None
                            };
                            if let Some(o) = other {
                                if let Some(k) = const_of(o) {
                                    self.rmw_const(k, &ty);
                                } else {
                                    self.ev(o);
                                }
                                let ins = rmw_ins(*bop, sz);
                                self.emit(ins, &format!("{}, A", m.fmt()));
                                return;
                            }
                        }
                    }
                    if want && sz <= 2 {
                        self.store_value(&m, &ty, r);
                        return;
                    }
                    // (far data: an address constant kept in RL0)
                    if want && sz == 4 && self.m.far_data && self.rt == 0 && r.ty.is_ptr() && std::env::var("NOFARKA").is_err()
                        && matches!(strip_casts(r).kind, ExprKind::Addr(_) | ExprKind::Bin(BinOp::Add, ..)) && (self.const_address(strip_casts(r)).is_some() || self.sym_address(strip_casts(r)).is_some())
                    {
                        self.ev(r);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.emit("MOVL", "A, RL0");
                        self.store_mem(&m, &ty);
                        return;
                    }
                    self.store_to(&m, &ty, r);
                    if want {
                        self.load_mem(&m, &ty);
                    }
                    return;
                }
                // (an element at a block's kept scaled index: its address
                // first)
                if op.is_none() {
                    if let Some((sym, idx, d)) = far_indexed(strip_casts(r), &self.m) {
                        if let Some(m) = self.cseb_store(l, r) {
                            self.ev(idx);
                            self.emit("ADDL", &format!("A, #{}", sym));
                            let rty = strip_casts(r).ty.clone();
                            self.far_read(d, &rty);
                            self.store_mem(&m, &ty);
                            return;
                        }
                    }
                }
                // a far array element with a computed index: the index
                // first, then the destination address (in RW4)
                let at_ptr = matches!(&l.kind, ExprKind::Deref(p) if self.mem_operand(p).is_some() && !p.ty.is_far_ptr(&self.m));
                if let (Some((sym, idx, d)), false) = (far_indexed(strip_casts(r), &self.m), at_ptr) {
                    // (a plain index scaled by a power of two: the usual order)
                    let plain = matches!(&strip_casts(idx).kind, ExprKind::Bin(BinOp::Mul, x, c)
                        if matches!(const_of(c), Some(k) if k > 0 && k & (k - 1) == 0) && self.is_simple(strip_casts(x)))
                        // (a register variable for the index, the element
                        // stored through a computed address: the usual order)
                        || std::env::var("NOFIRV").is_err() && self.level() >= 1 && matches!(self.mem_operand(strip_casts(idx)), Some(Mem::Rv(_)))
                            && matches!(&l.kind, ExprKind::Deref(..)) && self.mem_operand(l).is_none();
                    let pow2 = match &strip_casts(idx).kind {
                        ExprKind::Bin(BinOp::Mul, x, c) if matches!(const_of(c), Some(k) if k > 0 && k & (k - 1) == 0) => Some((x.as_ref(), const_of(c).unwrap().trailing_zeros())),
                        _ => None,
                    };
                    let via_ptr = ptr_disp(l).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some())
                        && self.mem_operand(l).is_none();
                    if let (Some((x, sh)), true, false, true) = (pow2, sz <= 2, plain, via_ptr) {
                        // a destination through a pointer in memory: loaded
                        // into RW0 meanwhile (A keeps the index)
                        self.ev(x);
                        let m = self.rmw_address(l);
                        self.emit("MOV", &format!("R0, #{}", sh));
                        self.emit("LSLL", "A, R0");
                        self.emit("ADDL", &format!("A, #{}", sym));
                        self.emit("MOVL", "RL2, A");
                        let rty = strip_casts(r).ty.clone();
                        self.load_mem(&Mem::RegL(2, d), &rty);
                        self.store_mem(&m, &ty);
                        return;
                    }
                    if let (Some((x, sh)), true, false) = (pow2, sz <= 2, plain) {
                        // the unscaled index kept in RL0, the destination in
                        // RW5 (R0 shifts), then the index scaled and the symbol
                        self.ev(x);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        let saved = self.rt;
                        self.rt = 5;
                        let m = self.rmw_address(l);
                        self.rt = saved;
                        self.emit("MOVL", "A, RL0");
                        self.emit("MOV", &format!("R0, #{}", sh));
                        self.emit("LSLL", "A, R0");
                        self.emit("ADDL", &format!("A, #{}", sym));
                        let rty = strip_casts(r).ty.clone();
                        self.far_read(d, &rty);
                        self.store_mem(&m, &ty);
                        return;
                    }
                    if sz <= 2 && !plain && self.rt == 0 && self.m.far_data {
                        if let Some((fo, li, ld)) = self.frame_index(l).filter(|(_, i, _)| const_of(i).is_none() && !has_call(i)) {
                            // a local array element: both indices, then both
                            // addresses
                            self.ev(li);
                            self.use_reg(0);
                            self.use_reg(1);
                            self.emit("MOVL", "RL0, A");
                            self.rt = 4;
                            self.ev(idx);
                            self.rt = 0;
                            self.use_reg(4);
                            self.use_reg(5);
                            self.emit("MOVL", "RL2, A");
                            self.emit("MOV", "A, USB");
                            self.emit("MOVEA", &format!("A, {}", Mem::Frame(fo).fmt()));
                            self.emit("ADDL", "A, RL0");
                            self.emit("MOVL", "RL0, A");
                            self.emit("MOVL", &format!("A, #{}", sym));
                            self.emit("ADDL", "A, RL2");
                            self.emit("MOVL", "RL2, A");
                            let rty = strip_casts(r).ty.clone();
                            self.load_mem(&Mem::RegL(2, d), &rty);
                            self.store_mem(&Mem::RegL(0, ld), &ty);
                            return;
                        }
                    }
                    if sz <= 2 && !plain {
                        self.ev(idx);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        let saved = self.rt;
                        self.rt = 4;
                        let m = self.rmw_address(l);
                        self.rt = saved;
                        self.emit("MOVL", &format!("A, #{}", sym));
                        self.emit("ADDL", "A, RL0");
                        let rty = strip_casts(r).ty.clone();
                        self.far_read(d, &rty);
                        self.store_mem(&m, &ty);
                        return;
                    }
                }
                // x[i] = (y = v): the index of x kept in a register, the
                // inner assignment, the symbol added, then v again
                if let ExprKind::Assign(None, l2, r2) = &strip_casts(r).kind {
                    // (far data: the offset kept in RL0; a long stored
                    // through ADB)
                    if self.m.far_data && self.rt == 0 && sz <= 4 && const_of(r2).is_some() && std::env::var("NOFARCHAIN").is_err() {
                        if let Some((sym, off, disp)) = self.sym_offset(l) {
                            if (0..=127).contains(&disp) {
                                self.ev(off);
                                self.use_reg(0);
                                self.use_reg(1);
                                self.emit("MOVL", "RL0, A");
                                self.rt = 4;
                                let tm = self.taken_mask;
                                self.taken_mask |= 0x03;
                                self.assign(None, l2, r2, false);
                                self.taken_mask = tm;
                                self.rt = 0;
                                self.emit("MOVL", &format!("A, #{}", sym));
                                self.emit("ADDL", "A, RL0");
                                let mut v = (**r2).clone();
                                if v.ty.size(&self.m) != sz {
                                    let line = v.line;
                                    v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: ty.clone(), line };
                                }
                                if sz == 4 {
                                    self.emit("MOVW", "RW0, A");
                                    self.emit0("SWAPW");
                                    self.emit("MOV", "ADB, A");
                                    self.ev(&v);
                                    self.store_mem(&Mem::Adb(0, disp), &ty);
                                } else {
                                    self.emit("MOVL", "RL0, A");
                                    self.store_to(&Mem::RegL(0, disp), &ty, &v);
                                }
                                return;
                            }
                        }
                    }
                    if let Some((sym, off, disp)) = self.sym_offset(l) {
                        // (at level 1, the index a kept common value's
                        // register: not copied, the member's offset added
                        // first if any)
                        let cse_reg = match &strip_casts(off).kind {
                            ExprKind::Var(v) if std::env::var("NOIXCHAIN").is_err() && self.level() >= 1 && v.borrow().name.starts_with(".cse") => self.reg_vars.iter().find(|(k, _)| std::ptr::eq(**k, std::rc::Rc::as_ptr(v))).map(|(_, r)| *r),
                            _ => None,
                        };
                        if let (Some(c), true) = (cse_reg, sz <= 4 && off.ty.size(&self.m) == 2) {
                            let mut v = (**r2).clone();
                            if v.ty.size(&self.m) != l2.ty.size(&self.m) {
                                let line = v.line;
                                v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: l2.ty.clone(), line };
                            }
                            if v.ty.size(&self.m) != sz {
                                let line = v.line;
                                v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: ty.clone(), line };
                            }
                            self.use_reg(c as usize);
                            // (-O 4: the member's offset in the symbol)
                            if disp == 0 || self.level() >= 4 {
                                self.chain_inner = true;
                                self.assign(None, l2, r2, false);
                                self.chain_inner = false;
                                let reg = self.rt;
                                self.use_reg(reg);
                                let a = if disp == 0 { sym.to_string() } else { format!("{}+{}", sym, disp) };
                                self.emit("MOVEA", &format!("RW{}, @VW{}+{}", reg, c, a));
                                self.store_to(&Mem::Reg(reg as u8, 0), &ty, &v);
                            } else {
                                self.emit("MOVW", &format!("A, VW{}", c));
                                if (0..=15).contains(&disp) {
                                    self.emit("MOVN", &format!("A, #{}", disp));
                                    self.emit("ADDW", "A");
                                } else {
                                    self.emit("ADDW", &format!("A, #{}", disp));
                                }
                                // (the address in the register after the
                                // inner assignment's own)
                                let reg = self.rt + 1;
                                self.use_reg(reg);
                                self.emit("MOVW", &format!("RW{}, A", reg));
                                let tm = self.taken_mask;
                                self.taken_mask |= 1 << reg;
                                self.chain_inner = true;
                                self.assign(None, l2, r2, false);
                                self.chain_inner = false;
                                self.taken_mask = tm;
                                self.emit("MOVEA", &format!("RW{}, @RW{}+{}", reg, reg, sym));
                                self.store_to(&Mem::Reg(reg as u8, 0), &ty, &v);
                            }
                            return;
                        }
                        if sz <= 4 {
                            self.ev(off);
                            let reg = self.to_reg();
                            self.bump(1);
                            self.assign(None, l2, r2, false);
                            self.unbump(1);
                            self.emit("MOVEA", &format!("RW{}, @RW{}+{}", reg, reg, sym));
                            let mut v = (**r2).clone();
                            if v.ty.size(&self.m) != l2.ty.size(&self.m) {
                                let line = v.line;
                                v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: l2.ty.clone(), line };
                            }
                            if sz == 4 && v.ty.size(&self.m) == 2 {
                                // the word value, then extended
                                let signed = v.ty.is_signed();
                                self.ev(&v);
                                self.emit0(if signed { "EXTW" } else { "ZEXTW" });
                                self.store_mem(&Mem::Reg(reg as u8, disp), &ty);
                                return;
                            }
                            if v.ty.size(&self.m) != sz {
                                let line = v.line;
                                v = Expr { kind: ExprKind::Cast(Box::new(v), true), ty: ty.clone(), line };
                            }
                            self.store_to(&Mem::Reg(reg as u8, disp), &ty, &v);
                            return;
                        }
                    }
                }
                // computed address
                let (pv, disp) = match ptr_disp(l) {
                    Some((b, d)) => (Some(b), d),
                    None => (None, 0),
                };
                if let Some(pb) = pv {
                    if disp == 0 && sz <= 2 && self.mem_operand(pb).is_some() && !pb.ty.is_far_ptr(&self.m) {
                        // value, then address: MOVW @AL, AH (no long form)
                        self.ev(r);
                        let m = self.mem_operand(pb).unwrap();
                        self.load_mem(&m, &pb.ty);
                        let s = match sz {
                            1 => "MOV",
                            4 => "MOVL",
                            _ => "MOVW",
                        };
                        self.emit(s, "@AL, AH");
                        return;
                    }
                }
                // a value computed by a helper, for a computed address: the
                // value first (held while the address is formed)
                let mut fcall = false;
                crate::ast::walk_expr(r, &mut |x| fcall |= matches!(x.kind, ExprKind::Call(..)));
                if !want && self.rt == 0 && matches!(sz, 2 | 4) && !ty.is_struct() && calls_helper(r) && !fcall
                    && !matches!(l.kind, ExprKind::Member(_, _, _, Some(_)))
                {
                    if let Some((pb, _)) = ptr_disp(l).filter(|(pb, _)| !pb.ty.is_far_ptr(&self.m)) {
                        if self.mem_operand(pb).is_some() {
                            self.ev(r);
                            let m = self.reg_address(l).unwrap();
                            self.store_mem(&m, &ty);
                            return;
                        }
                        self.ev(r);
                        self.use_reg(0);
                        if sz == 4 {
                            self.use_reg(1);
                            self.emit("MOVL", "RL0, A");
                            self.rt = 4;
                        } else {
                            self.emit("MOVW", "RW0, A");
                            self.rt = 1;
                        }
                        let m = match self.address_operand(l) {
                            Mem::AtA => {
                                let k = self.to_reg();
                                Mem::Reg(k as u8, 0)
                            }
                            m => m,
                        };
                        self.rt = 0;
                        self.emit(if sz == 4 { "MOVL" } else { "MOVW" }, if sz == 4 { "A, RL0" } else { "A, RW0" });
                        self.store_mem(&m, &ty);
                        return;
                    }
                }
                // a wanted value computed for a computed address: the value
                // first, in a register
                if want && sz <= 2 && !self.is_simple(r) {
                    if let Some((pb, _)) = ptr_disp(l) {
                        if self.mem_operand(pb).is_none() && !pb.ty.is_far_ptr(&self.m) {
                            if sz == 1 {
                                self.ev_narrow(r, &ty);
                            } else {
                                self.ev(r);
                            }
                            let reg = self.to_reg();
                            self.bump(1);
                            let m = match self.address_operand(l) {
                                Mem::AtA => {
                                    let k = self.to_reg();
                                    Mem::Reg(k as u8, 0)
                                }
                                m => m,
                            };
                            self.unbump(1);
                            self.emit("MOVW", &format!("A, RW{}", reg));
                            self.store_mem(&m, &ty);
                            self.emit("MOVW", &format!("A, RW{}", reg));
                            return;
                        }
                    }
                }
                // (optimized: an element at a block's kept scaled index:
                // its address into a register first)
                if op.is_none() {
                    if let Some(m) = self.cseb_store(l, r) {
                        if const_of(r).is_some() && std::env::var("NOCSBIMM").is_err() {
                            self.store_to(&m, &ty, r);
                        } else {
                            self.ev_narrow(r, &ty);
                            self.store_mem(&m, &ty);
                        }
                        return;
                    }
                }
                // far data, RL0 taken, the value shifting by R0: the
                // element's index in RL3, the value in RW5, then the address
                if self.m.far_data && want && sz == 2 && self.rt != 0 && self.rt <= 4 && needs_r0(r) && !has_call(r) && !calls_helper(r) && std::env::var("NOFARIX3").is_err() {
                    if let Some((sym, i, d)) = far_indexed(l, &self.m) {
                        let (x, sh) = match &strip_casts(i).kind {
                            ExprKind::Bin(BinOp::Mul, x, k) if const_of(k).map_or(false, |c| c > 1 && c & (c - 1) == 0) => (x.as_ref(), const_of(k).unwrap().trailing_zeros()),
                            _ => (i, 0),
                        };
                        if !has_call(x) && !calls_helper(x) {
                            let rt0 = self.rt;
                            self.ev(x);
                            self.use_reg(6);
                            self.use_reg(7);
                            self.emit("MOVL", "RL3, A");
                            let tm = self.taken_mask;
                            self.taken_mask |= 0xc0;
                            self.ev_narrow(r, &ty);
                            self.rt = rt0;
                            self.taken_mask = tm;
                            self.use_reg(5);
                            self.emit("MOVW", "RW5, A");
                            self.emit("MOVL", "A, RL3");
                            if sh > 0 {
                                self.emit("MOV", &format!("R0, #{}", sh));
                                self.emit("LSLL", "A, R0");
                            }
                            self.emit("ADDL", &format!("A, #{}", sym));
                            self.emit("MOVL", "RL3, A");
                            self.emit("MOVW", "A, RW5");
                            self.store_mem(&Mem::RegL(3, d), &ty);
                            self.emit("MOVW", "A, RW5");
                            return;
                        }
                    }
                }
                // (a byte global stored: the element's member read at the
                // index register plus symbol, no MOVEA)
                let dirg = std::env::var("NOSTDIRG").is_err() && sz == 1 && matches!(&strip_casts(r).kind, ExprKind::Var(v) if v.borrow().global);
                // (-K SIZE: a call's value stored through a global pointer:
                // the call first, then the pointer)
                if std::env::var("NOKCALLST").is_err() && crate::opt::KSIZE_ON.with(|c| c.get()) && self.rt == 0 && sz <= 2 && matches!(strip_casts(r).kind, ExprKind::Call(..))
                    && matches!(&l.kind, ExprKind::Member(d, _, _, None) if matches!(&d.kind, ExprKind::Deref(p) if { let p = strip_casts(p); p.ty.is_ptr() && (matches!(&p.kind, ExprKind::Var(v) if v.borrow().global) || matches!(&p.kind, ExprKind::Deref(g) if matches!(&strip_casts(g).kind, ExprKind::Var(v) if &*v.borrow().name == ".g"))) }))
                {
                    self.ev_narrow(r, &ty);
                    self.use_reg(1);
                    self.emit("MOVW", "RW1, A");
                    let tm = self.taken_mask;
                    self.taken_mask |= 0x02;
                    let m = self.address_operand(l);
                    self.taken_mask = tm;
                    if let Mem::Reg(..) = m {
                        self.emit("MOVW", "A, RW1");
                        self.store_mem(&m, &ty);
                        if want {
                            self.emit("MOVW", "A, RW1");
                        }
                        return;
                    }
                    self.emit("???", "KCALLST address");
                    return;
                }
                if dirg { NO_IXMEMB.with(|c| c.set(true)); }
                let m = self.address_operand(l);
                if dirg { NO_IXMEMB.with(|c| c.set(false)); }
                let m = match m {
                    Mem::AtA => {
                        let r = self.to_reg();
                        Mem::Reg(r as u8, 0)
                    }
                    m => m,
                };
                // an element at a register's index one more or less: INC, DEC
                if let (Mem::Ix(..), ExprKind::Bin(bop @ (BinOp::Add | BinOp::Sub), a, b)) = (&m, &strip_casts(r).kind) {
                    if sz <= 2 && !want && same_lvalue(strip_casts(a), l) && const_of(strip_casts(b)) == Some(1) {
                        self.emit(&format!("{}{}", if *bop == BinOp::Add { "INC" } else { "DEC" }, if sz == 1 { "" } else { "W" }), &m.fmt());
                        return;
                    }
                }
                // (far data: a long read through a far pointer, stored at
                // a computed far address: the address in RL0, the value in
                // RL2, the bank set again from RW1)
                if let Mem::Adb(0, d) = m {
                    let n = self.out.len();
                    let sr = strip_casts(r);
                    if self.rt == 0 && sz == 4 && !want && n >= 3 && std::env::var("NOFARLPTR").is_err()
                        && matches!(&self.out[n - 3], Line::Ins(o, a) if o == "MOVW" && a == "RW0, A")
                        && matches!(&self.out[n - 2], Line::Ins(o, _) if o == "SWAPW")
                        && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOV" && a == "ADB, A")
                        && sr.ty.size(&self.m) == 4 && !calls_helper(sr) && !has_call(sr)
                        && matches!(ptr_disp(sr), Some((p, _)) if p.ty.is_far_ptr(&self.m))
                        && !matches!(sr.kind, ExprKind::Member(_, _, _, Some(_)))
                    {
                        self.out.truncate(n - 3);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        let tm = self.taken_mask;
                        self.taken_mask |= 0x03;
                        self.ev(sr);
                        self.taken_mask = tm;
                        self.rt = 0;
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.emit("MOVW", "A, RW1");
                        self.emit("MOV", "ADB, A");
                        self.emit("MOVL", "A, RL2");
                        self.store_mem(&Mem::Adb(0, d), &ty);
                        return;
                    }
                }
                let saved = self.rt;
                if let Mem::Reg(k, _) = m {
                    self.rt = self.rt.max(k as usize + 1);
                }
                if let Mem::RegL(0, _) = m {
                    // (the far destination holds RW0:RW1; a value kept for
                    // a chain in RW4)
                    self.rt = self.rt.max(if (want || matches!(r.kind, ExprKind::Assign(..))) && self.m.far_data && std::env::var("NOFARRW4").is_err() { 4 } else { 2 });
                }
                if want && sz <= 2 {
                    self.store_value(&m, &ty, r);
                } else {
                    self.store_to(&m, &ty, r);
                }
                self.rt = saved;
            }
            Some(bop) => {
                if want && sz <= 2 && !matches!(bop, BinOp::Div | BinOp::Mod) {
                    if let Some(m) = self.mem_operand(l) {
                        self.compound_value(bop, l, r, &m);
                        return;
                    }
                }
                if want && sz <= 2 && self.mem_operand(l).is_none() && self.split_ok(l) {
                    let k = const_of(r);
                    let rm = self.mem_operand(strip_casts(r)).filter(|_| sz == 2 && strip_casts(r).ty.size(&self.m) == 2);
                    let simple = matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) && (k.is_some() || rm.is_some())
                        || bop == BinOp::Mul && sz == 2 && k.is_some();
                    if simple {
                        let (m, h, b) = self.split_elem(l).unwrap();
                        let ins = rmw_ins(bop, 2);
                        match (k, rm) {
                            (Some(k), _) if bop == BinOp::Mul => {
                                self.load_const(k, 2, false);
                                self.emit("MULUW", &format!("A, {}", m.fmt()));
                            }
                            (Some(k), _) if sz == 1 && matches!(bop, BinOp::Add | BinOp::Sub) && (0..=15).contains(&k) && !(ty.is_signed()) => {
                                self.load_mem(&m, &ty);
                                self.emit(if bop == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k));
                            }
                            (Some(k), _) if (0..=15).contains(&k) => {
                                self.load_mem(&m, &ty);
                                self.emit("MOVN", &format!("A, #{}", k));
                                self.emit(ins, "A");
                                if sz == 1 {
                                    self.emit0(if ty.is_signed() { "EXT" } else { "ZEXT" });
                                }
                            }
                            (Some(k), _) => {
                                self.load_mem(&m, &ty);
                                self.emit(ins, &format!("A, #{}", if sz == 1 { k & 0xff } else { k as u16 as i64 }));
                                if sz == 1 {
                                    self.emit0(if ty.is_signed() { "EXT" } else { "ZEXT" });
                                }
                            }
                            (None, Some(rm)) => {
                                self.load_mem(&m, &ty);
                                self.emit(ins, &format!("A, {}", rm.fmt()));
                            }
                            _ => unreachable!(),
                        }
                        self.emit("MOVW", &format!("RW{}, A", h));
                        let st = self.split_store(&b);
                        self.emit("MOVW", &format!("A, RW{}", h));
                        self.store_mem(&st, &ty);
                        self.emit("MOVW", &format!("A, RW{}", h));
                        return;
                    }
                }
                if let Some(m) = self.mem_operand(l) {
                    let branching = matches!(&strip_casts(r).kind, ExprKind::Bin(o, ..) if is_cmp(*o))
                        || matches!(&strip_casts(r).kind, ExprKind::Un(UnOp::LNot, _));
                    // (a word register variable: the value, then the
                    // variable changed in place)
                    if let (Mem::Rv(rv), true) = (&m, std::env::var("NOBRRV").is_err() && self.level() >= 1 && sz == 2 && branching && matches!(bop, BinOp::Add | BinOp::Sub)) {
                        let rv = *rv;
                        self.ev(r);
                        self.emit(rmw_ins(bop, 2), &format!("VW{}, A", rv));
                        if want {
                            self.emit("MOVW", &format!("A, VW{}", rv));
                        }
                        return;
                    }
                    if sz <= 2 && branching && matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
                        // a value from branches: the left side kept in a register
                        let reg = self.rt;
                        self.use_reg(reg);
                        if sz == 2 {
                            self.emit("MOVW", &format!("RW{}, {}", reg, m.fmt()));
                        } else {
                            self.load_mem(&m, &ty);
                            self.emit("MOVW", &format!("RW{}, A", reg));
                        }
                        self.bump(1);
                        self.ev(r);
                        self.unbump(1);
                        self.emit(rmw_ins(bop, 2), &format!("A, RW{}", reg));
                        if bop == BinOp::Sub {
                            self.emit("NEGW", "A");
                        }
                        self.store_mem(&m, &ty);
                        return;
                    }
                    if self.m.far_data && sz <= 2 && matches!(m, Mem::Sym(_, _, Space::Io)) && matches!(bop, BinOp::And | BinOp::Or | BinOp::Xor) {
                        if let Some(k) = const_of(r) {
                            // far data: an I/O register read, changed in A, written
                            self.load_mem(&m, &ty);
                            // (a byte's | and ^ on the word: a small mask by MOVN)
                            let ins = rmw_ins(bop, if bop == BinOp::And { sz } else { 2 });
                            let k = if sz == 1 { k & 0xff } else { k & 0xffff };
                            if sz == 1 && bop != BinOp::And && k < 16 {
                                self.emit("MOVN", &format!("A, #{}", k));
                                self.emit(ins, "A");
                            } else {
                                self.emit(ins, &format!("A, #{}", k));
                            }
                            self.store_mem(&m, &ty);
                            return;
                        }
                    }
                    if sz <= 2 && matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
                        if let Some(1) = const_of(r) {
                            if bop == BinOp::Add {
                                self.emit(if sz == 1 { "INC" } else { "INCW" }, &m.fmt());
                                return;
                            }
                            if bop == BinOp::Sub {
                                self.emit(if sz == 1 { "DEC" } else { "DECW" }, &m.fmt());
                                return;
                            }
                        }
                        // (far data: a value reading nothing far: the
                        // operation on the byte in memory)
                        let no_far = self.m.far_data && matches!(m, Mem::Sym(_, _, Space::Far)) && {
                            let mut f = false;
                            crate::ast::walk_expr(r, &mut |x| {
                                if let ExprKind::Var(v) = &x.kind {
                                    let vb = v.borrow();
                                    f |= vb.global && x.ty.q & (Q_IO | Q_NEAR | Q_DIRECT) == 0;
                                }
                                f |= matches!(x.kind, ExprKind::Deref(_) | ExprKind::Call(..));
                            });
                            !f
                        };
                        let sr = strip_casts(r);
                        let plain_r = self.mem_operand(sr).is_some()
                            || matches!(sr.kind, ExprKind::Member(_, _, _, None)) && ptr_disp(sr).map_or(false, |(pb, _)| self.mem_operand(pb).is_some());
                        // (a global reached through its address kept in a register: as the global)
                        let gref = std::env::var("NOGRMW").is_err() && matches!(m, Mem::Vp(..)) && matches!(&strip_casts(l).kind, ExprKind::Deref(x) if matches!(&strip_casts(x).kind, ExprKind::Var(t) if &*t.borrow().name == ".g"));
                        if std::env::var("DBGGR").is_ok() {
                            eprintln!("GR m={:?} gref={} plain_r={} l={:?}", m, gref, plain_r, std::mem::discriminant(&strip_casts(l).kind));
                        }
                        if self.level() >= 1 && sz == 1 && (matches!(m, Mem::Sym(..)) || gref) && !self.m.far_data && const_of(r).is_none() && (plain_r || bop == BinOp::Sub) {
                            // optimized: a byte's difference loaded; else in memory
                            if bop == BinOp::Sub {
                                let tmp = Expr { kind: ExprKind::Bin(bop, Box::new(l.clone()), Box::new(r.clone())), ty: r.ty.clone(), line: l.line };
                                self.ev(&tmp);
                                self.store_mem(&m, &ty);
                                return;
                            }
                            self.ev(r);
                            self.emit(rmw_ins(bop, 1), &format!("{}, A", m.fmt()));
                            return;
                        }
                        if sz == 1 && bop != BinOp::Sub && const_of(r).is_none() && !no_far {
                            self.ev(r);
                            self.load_mem(&m, &ty);
                            self.emit(&format!("{}W", rmw_ins(bop, 2).trim_end_matches('W')), "A");
                            self.store_mem(&m, &ty);
                            return;
                        }
                        // (far data: a byte less one from another bank: in A)
                        let other_bank = |g: &mut Self, x: &Expr| -> bool {
                            let (Mem::Sym(a, _, Space::Far), Some(Mem::Sym(b, _, Space::Far))) = (&m, g.mem_operand(strip_casts(x))) else { return false };
                            g.far_keys.get(a.as_str()).map_or(a.clone(), |k| k.clone()) != g.far_keys.get(b.as_str()).map_or(b.clone(), |k| k.clone())
                        };
                        if sz == 1 && bop == BinOp::Sub && self.m.far_data && const_of(r).is_none() && other_bank(self, r) {
                            self.ev(r);
                            self.load_mem(&m, &ty);
                            self.emit("SUBW", "A");
                            self.emit("NEGW", "A");
                            self.store_mem(&m, &ty);
                            return;
                        }
                        if let Some(k) = const_of(r) {
                            self.rmw_const(k, &ty);
                        } else {
                            self.ev(r);
                        }
                        self.emit(rmw_ins(bop, sz), &format!("{}, A", m.fmt()));
                        return;
                    }
                    // load, op, store (a shift has the left operand's type)
                    let tty = if matches!(bop, BinOp::Shl | BinOp::Shr) && sz >= 2 || sz == 4 && const_of(r).is_some() { ty.unqual() } else { r.ty.clone() };
                    let tmp = Expr {
                        kind: ExprKind::Bin(bop, Box::new(l.clone()), Box::new(r.clone())),
                        ty: tty,
                        line: l.line,
                    };
                    self.ev(&tmp);
                    self.store_mem(&m, &ty);
                    return;
                }
                if !want && sz <= 2 && self.m.far_data && !self.f16 && self.far_rmw_a(bop, l, r) {
                    return;
                }
                if !want && sz <= 2 && self.elem_rmw(bop, l, Some(r)) {
                    return;
                }
                if !want && self.elem_shared_rmw(bop, l, r) {
                    return;
                }
                if !want && (sz <= 2 || sz == 4 && !l.ty.is_struct()) && self.indexed_rmw(bop, l, r) {
                    return;
                }
                let m = self.rmw_address(l);
                if sz <= 2 && matches!(bop, BinOp::Mul | BinOp::Div | BinOp::Mod) {
                    self.muldiv_at(bop, &m, &ty, r);
                    return;
                }
                if sz <= 2 && matches!(bop, BinOp::Add | BinOp::Sub) && const_of(r) == Some(1) {
                    let w = if sz == 1 { "" } else { "W" };
                    self.emit(&format!("{}{}", if bop == BinOp::Add { "INC" } else { "DEC" }, w), &m.fmt());
                    return;
                }
                if sz <= 2 && matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor)
                    && !(sz == 1 && bop != BinOp::Sub && const_of(r).is_none())
                {
                    if let Some(k) = const_of(r) {
                        self.rmw_const(k, &ty);
                    } else {
                        self.ev_past(&m, r);
                    }
                    self.emit(rmw_ins(bop, sz), &format!("{}, A", m.fmt()));
                    return;
                }
                if sz == 4 {
                    if let Some(k) = const_of(r) {
                        match bop {
                            BinOp::Add | BinOp::Sub if k == 1 => {
                                self.emit(if bop == BinOp::Add { "INCL" } else { "DECL" }, &m.fmt());
                                return;
                            }
                            BinOp::And | BinOp::Or | BinOp::Xor => {
                                // (far: the address in RL0, the bank set from
                                // RW1 again before the store)
                                let n = self.out.len();
                                let rl0 = matches!(m, Mem::Adb(0, _)) && n >= 3 && std::env::var("NOADBRL0").is_err()
                                    && matches!(&self.out[n - 3], Line::Ins(o, a) if o == "MOVW" && a == "RW0, A")
                                    && matches!(&self.out[n - 2], Line::Ins(o, _) if o == "SWAPW")
                                    && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOV" && a == "ADB, A");
                                if rl0 {
                                    self.out.truncate(n - 3);
                                    self.use_reg(1);
                                    self.emit("MOVL", "RL0, A");
                                    self.emit("MOVW", "A, RW1");
                                    self.emit("MOV", "ADB, A");
                                }
                                self.load_mem(&m, &ty);
                                self.long_bit_const(bop, k as u32);
                                if rl0 {
                                    self.use_reg(4);
                                    self.use_reg(5);
                                    self.emit("MOVL", "RL2, A");
                                    self.emit("MOVW", "A, RW1");
                                    self.emit("MOV", "ADB, A");
                                    self.emit("MOVL", "A, RL2");
                                }
                                self.store_mem(&m, &ty);
                                return;
                            }
                            _ => {}
                        }
                    }
                    let sr = strip_casts(r);
                    if matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor)
                        && sr.ty.size(&self.m) == 4
                        && matches!(sr.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
                        && self.mem_operand(sr).is_none()
                        && ptr_disp(sr).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m))
                    {
                        // a long at a computed address: that address in the
                        // next register, the operand of the instruction
                        let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
                        let saved = self.rt;
                        if let Mem::Reg(a, _) = m {
                            self.rt = self.rt.max(next_reg(a as usize));
                        }
                        let ptr_in_mem = ptr_disp(sr).map_or(false, |(pb, _)| self.mem_operand(pb).is_some());
                        let m2 = if ptr_in_mem {
                            self.load_mem(&m, &ty);
                            self.reg_address(sr).unwrap()
                        } else {
                            let m2 = match self.address_operand(sr) {
                                Mem::AtA => {
                                    let t = self.to_reg();
                                    Mem::Reg(t as u8, 0)
                                }
                                m2 => m2,
                            };
                            self.load_mem(&m, &ty);
                            m2
                        };
                        self.rt = saved;
                        self.emit(&ins, &format!("A, {}", m2.fmt()));
                        self.store_mem(&m, &ty);
                        return;
                    }
                    if matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
                        let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
                        let rm = self.mem_operand(strip_casts(r)).filter(|_| strip_casts(r).ty.size(&self.m) == 4);
                        if let Some(rm) = rm {
                            self.load_mem(&m, &ty);
                            self.emit(&ins, &format!("A, {}", rm.fmt()));
                        } else if let (BinOp::Sub, Some(k)) = (bop, const_of(r)) {
                            self.load_mem(&m, &ty);
                            self.emit(&ins, &format!("A, #{}", k as u32));
                        } else if bop == BinOp::Sub {
                            self.ev_past(&m, r);
                            self.emit("MOVL", "RL2, A");
                            self.load_mem(&m, &ty);
                            self.emit(&ins, "A, RL2");
                        } else {
                            self.ev_past(&m, r);
                            self.emit(&ins, &format!("A, {}", m.fmt()));
                        }
                        self.store_mem(&m, &ty);
                        return;
                    }
                    if matches!(bop, BinOp::Mul | BinOp::Div | BinOp::Mod) {
                        let h = match (bop, ty.is_signed()) {
                            (BinOp::Mul, true) => "MULL",
                            (BinOp::Mul, false) => "MULUL",
                            (BinOp::Div, true) => "DIVL",
                            (BinOp::Div, false) => "DIVUL",
                            (_, true) => "MODL",
                            (_, false) => "MODUL",
                        };
                        self.ev_past(&m, r);
                        self.emit("MOVL", "RL2, A");
                        self.load_mem(&m, &ty);
                        self.helper(h);
                        let c = self.call_op();
                        self.emit(c, h);
                        self.store_mem(&m, &ty);
                        return;
                    }
                }
                if matches!(bop, BinOp::Shl | BinOp::Shr) {
                    if let Some(k) = const_of(r) {
                        // (far: a long through a far pointer, the address kept
                        // in RL0, its bank set again for the store)
                        let n = self.out.len();
                        let split = sz == 4 && matches!(m, Mem::Adb(0, _)) && n >= 3
                            && matches!(&self.out[n - 3], Line::Ins(o, a) if o == "MOVW" && a == "RW0, A")
                            && matches!(&self.out[n - 2], Line::Ins(o, _) if o == "SWAPW")
                            && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOV" && a == "ADB, A");
                        if split {
                            self.out.truncate(n - 3);
                            self.use_reg(1);
                            self.emit("MOVL", "RL0, A");
                            self.emit("MOVW", "A, RW1");
                            self.emit("MOV", "ADB, A");
                        }
                        self.load_mem(&m, &ty);
                        let ins = match (bop, ty.is_signed()) {
                            (BinOp::Shl, _) => "LSL",
                            (_, true) => "ASR",
                            _ => "LSR",
                        };
                        let w = if sz == 4 { "L" } else { "W" };
                        self.shift_n(&format!("{}{}", ins, w), k as u32);
                        if split {
                            self.use_reg(4);
                            self.use_reg(5);
                            self.emit("MOVL", "RL2, A");
                            self.emit("MOVW", "A, RW1");
                            self.emit("MOV", "ADB, A");
                            self.emit("MOVL", "A, RL2");
                        }
                        self.store_mem(&m, &ty);
                        return;
                    }
                }
                if matches!(bop, BinOp::Shl | BinOp::Shr) && sz <= 2 {
                    // a variable count: kept in the register after the
                    // address's, moved to RW4 (R0) after the load
                    let c = match m {
                        Mem::Reg(a, _) => next_reg(a as usize),
                        _ => self.rt,
                    };
                    let saved = self.rt;
                    self.use_reg(c);
                    let sr = strip_casts(r);
                    match self.mem_operand(sr).filter(|_| sr.ty.size(&self.m) == 2) {
                        Some(cm) => self.emit("MOVW", &format!("RW{}, {}", c, cm.fmt())),
                        None => {
                            self.rt = c;
                            self.ev(r);
                            self.emit("MOVW", &format!("RW{}, A", c));
                        }
                    }
                    self.rt = next_reg(c);
                    self.load_mem(&m, &ty);
                    self.rt = saved;
                    self.emit("MOVW", &format!("RW4, RW{}", c));
                    let ins = match bop {
                        BinOp::Shl => "LSLW",
                        _ if sz == 2 && !ty.is_signed() => "LSRW",
                        _ => "ASRW",
                    };
                    self.emit(ins, "A, R0");
                    self.store_mem(&m, &ty);
                    return;
                }
                // a byte at the shared pointer itself is read through A
                let sr = strip_casts(r);
                let held = if sr.ty.size(&self.m) == 1 && matches!(ptr_disp(sr), Some((_, 0))) { self.ptr_reg.take() } else { None };
                self.ev_past(&m, r);
                if held.is_some() {
                    self.ptr_reg = held;
                }
                self.load_mem(&m, &ty);
                self.emit(&format!("{}W", rmw_ins(bop, 2).trim_end_matches('W')), "A");
                self.store_mem(&m, &ty);
            }
        }
    }

    /// A return value: a byte result reads only the low byte of a word.
    fn ret_value(&mut self, e: &Expr) {
        if e.ty.is_struct() && self.obj_far(e) && !self.in_frame(e) {
            // from far: its bank, then the buffer's address (read through
            // SPB when data is far), then the source offset
            self.far_address(e, None);
            self.use_reg(0);
            self.emit("MOVW", "RW0, A");
            self.emit0("SWAPW");
            self.emit("MOV", "ADB, A");
            self.emit("MOVW", "A, SP");
            self.emit("MOVW", if self.m.far_data { "A, SPB:@A" } else { "A, @A" });
            self.emit("MOVW", "A, RW0");
            self.rw0_count();
            self.emit("MOVW", &format!("RW0, #{}", e.ty.size(&self.m)));
            self.emit("MOVSI", "SPB, ADB");
            return;
        }
        if e.ty.is_struct() {
            // copied to the caller's buffer, whose address is on the stack top
            self.emit("MOVW", "A, SP");
            self.emit("MOVW", "A, @A");
            if !matches!(e.kind, ExprKind::Var(_) | ExprKind::Deref(_) | ExprKind::Member(..)) {
                self.emit("???", "struct return value");
                return;
            }
            self.address_of(e);
            self.rw0_count();
            self.emit("MOVW", &format!("RW0, #{}", e.ty.size(&self.m)));
            self.use_reg(0);
            self.emit("MOVSI", "SPB, DTB");
            return;
        }
        // (a chain's value of its own, returned as a byte: extended)
        if let ExprKind::Cast(x, _) = &e.kind {
            // (or a word held in A)
            let held = std::env::var("NORETA").is_err() && x.ty.size(&self.m) == 2 && matches!(&x.kind, ExprKind::Var(v) if self.in_a.contains(&std::rc::Rc::as_ptr(v)));
            if (held || matches!(&x.kind, ExprKind::Var(v) if &*v.borrow().name == ".lv")) && e.ty.size(&self.m) == 1 {
                self.ev(x);
                self.emit0(if e.ty.is_signed() { "EXT" } else { "ZEXT" });
                return;
            }
        }
        let saved = self.narrow_loads;
        self.narrow_loads = e.ty.size(&self.m) == 1;
        if self.narrow_loads {
            let t = e.ty.clone();
            self.ev_narrow(e, &t);
        } else {
            self.ev(e);
        }
        self.narrow_loads = saved;
    }

    /// The parts of a member (or row element) of an indexed aggregate:
    /// the base operand, the scaled index and the constant offset.
    fn elem_parts<'e>(&mut self, l: &'e Expr) -> Option<(String, &'e Expr, i32)> {
        let sz = l.ty.size(&self.m) as i64;
        let mut e = l;
        let mut off = 0i32;
        let mut member = false;
        while let ExprKind::Member(b, _, o, None) = &e.kind {
            off += *o as i32;
            member = true;
            e = b;
        }
        let ExprKind::Deref(p) = &e.kind else { return None };
        let mut p = &**p;
        if let ExprKind::Bin(BinOp::Add, q, k) = &p.kind {
            if let Some(k) = const_of(k) {
                if q.ty.is_ptr() {
                    off += k as i32;
                    p = q;
                }
            }
        }
        let ExprKind::Bin(BinOp::Add, base, m) = &p.kind else { return None };
        let ExprKind::Bin(BinOp::Mul, i, k) = &m.kind else { return None };
        let k = const_of(k)?;
        if const_of(i).is_some() || !(member || k != sz) || p.ty.q & Q_FAR != 0 || base.ty.q & Q_FAR != 0 {
            return None;
        }
        if let Some(sym) = self.sym_address(base) {
            return Some((format!("#{}", sym), m, off));
        }
        if base.ty.is_ptr() && base.ty.size(&self.m) == 2 {
            if let Some(mm) = self.mem_operand(base) {
                return Some((mm.fmt(), m, off));
            }
        }
        // an array in the frame: its address (MOVEA)
        if let ExprKind::Addr(x) = &strip_casts(base).kind {
            if let Some(Mem::Frame(o)) = self.mem_operand(x) {
                return Some((format!("&{}", Mem::Frame(o).fmt()), m, off));
            }
        }
        None
    }

    /// A base operand into a register: `&x` as an address (MOVEA).
    fn load_base(&mut self, reg: usize, base: &str) {
        match base.strip_prefix('&') {
            Some(a) => self.emit("MOVEA", &format!("RW{}, {}", reg, a)),
            None => self.emit("MOVW", &format!("RW{}, {}", reg, base)),
        }
    }

    /// x op= r on a displaced member of an indexed aggregate: the base in
    /// RW0, the index in RW1, the element's address formed for the store and
    /// again for the operation, done as through a pointer in RW0.
    fn elem_shared_rmw(&mut self, bop: BinOp, l: &Expr, r: &Expr) -> bool {
        let ty = l.ty.clone();
        let sz = ty.size(&self.m);
        if self.rt != 0 || ty.q & Q_VOLATILE != 0 || ty.is_struct() || matches!(l.kind, ExprKind::Member(_, _, _, Some(_))) || !matches!(sz, 1 | 2 | 4) {
            return false;
        }
        let Some((base, idx, off)) = self.elem_parts(l) else { return false };
        if off == 0 {
            return false;
        }
        let Some((pb, _)) = ptr_disp(l) else { return false };
        let pb = pb.clone();
        let helper = matches!(bop, BinOp::Div | BinOp::Mod) && (sz == 4 || ty.is_signed() && strip_casts(r).ty.is_signed())
            || bop == BinOp::Mul && sz == 4;
        let var_shift = matches!(bop, BinOp::Shl | BinOp::Shr) && const_of(r).is_none();
        self.use_reg(0);
        self.use_reg(1);
        self.load_base(0, &base);
        self.rt = 1;
        self.ev(idx);
        self.rt = 0;
        self.emit("MOVW", "RW1, A");
        let addr = |g: &mut Self| {
            g.emit("MOVW", "A, RW0");
            g.emit("ADDW", "A, RW1");
        };
        // the operation: l op r with l through the shared pointer
        let tty = if matches!(bop, BinOp::Shl | BinOp::Shr) && sz >= 2 || sz == 4 && const_of(r).is_some() { ty.unqual() } else { r.ty.clone() };
        let tmp = Expr { kind: ExprKind::Bin(bop, Box::new(l.clone()), Box::new(r.clone())), ty: tty, line: l.line };
        if helper {
            // the helper uses the registers: the address formed again after
            addr(self);
            let hr = if sz == 4 { 7 } else { 4 };
            self.use_reg(hr);
            self.emit("MOVW", &format!("RW{}, A", hr));
            self.ptr_reg = Some((pb, hr as u8));
            self.rt = 5;
            self.ev(&tmp);
            self.rt = 0;
            self.ptr_reg = None;
            if sz == 4 {
                self.emit("MOVL", "RL2, A");
            } else {
                self.emit("MOVW", "RW4, A");
            }
            addr(self);
            self.emit("MOVW", "RW0, A");
            if sz == 4 {
                self.emit("MOVL", "A, RL2");
            } else {
                self.emit("MOVW", "A, RW4");
            }
            self.store_mem(&Mem::Reg(0, off), &ty);
            return true;
        }
        // the store address in RW4, or RW5 when R0 (RW4) is wanted
        let d = if var_shift || needs_r0(r) { 5 } else { 4 };
        addr(self);
        self.use_reg(d);
        self.emit("MOVW", &format!("RW{}, A", d));
        addr(self);
        self.emit("MOVW", "RW0, A");
        let m = Mem::Reg(0, off);
        let st = Mem::Reg(d as u8, off);
        let k = const_of(r);
        self.rt = 1;
        let tm = self.taken_mask;
        self.taken_mask |= 1 << d;
        let shift_ins = |bop: BinOp| match (bop, sz == 1 || ty.is_signed()) {
            (BinOp::Shl, _) => "LSLW",
            (_, true) => "ASRW",
            _ => "LSRW",
        };
        match bop {
            BinOp::Mul | BinOp::Div | BinOp::Mod if sz <= 2 => self.muldiv_to(bop, &m, &ty, r, &st),
            BinOp::Shl | BinOp::Shr if sz <= 2 => match k {
                Some(k) => {
                    self.load_mem(&m, &ty);
                    self.shift_n(shift_ins(bop), k as u32);
                    self.store_mem(&st, &ty);
                }
                None => {
                    // the count into the register after the address's
                    match self.mem_operand(strip_casts(r)).filter(|_| strip_casts(r).ty.size(&self.m) == 2) {
                        Some(cm) => self.emit("MOVW", &format!("RW1, {}", cm.fmt())),
                        None => {
                            self.ev(r);
                            self.emit("MOVW", "RW1, A");
                        }
                    }
                    self.load_mem(&m, &ty);
                    self.use_reg(4);
                    self.emit("MOVW", "RW4, RW1");
                    self.emit(shift_ins(bop), "A, R0");
                    self.store_mem(&st, &ty);
                }
            },
            _ if sz == 4 && k.is_some() => {
                let k = k.unwrap();
                match bop {
                    BinOp::Add => {
                        self.load_const(k, 4, false);
                        self.emit("ADDL", &format!("A, {}", m.fmt()));
                    }
                    BinOp::Sub => {
                        self.load_mem(&m, &ty);
                        self.emit("SUBL", &format!("A, #{}", k as i32));
                    }
                    BinOp::Mul => {
                        self.load_mem(&m, &ty);
                        self.shift_n("LSLL", k.trailing_zeros());
                    }
                    _ => {
                        self.load_mem(&m, &ty);
                        self.long_bit_const(bop, k as u32);
                    }
                }
                self.store_mem(&st, &ty);
            }
            _ if sz == 2
                && strip_casts(r).ty.size(&self.m) == 2
                && matches!(strip_casts(r).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
                && self.mem_operand(strip_casts(r)).is_none()
                && ptr_disp(strip_casts(r)).map_or(false, |(pb, d)| !pb.ty.is_far_ptr(&self.m) && (d != 0 || self.mem_operand(pb).is_some())) =>
            {
                // a word at a displaced address: that address into RW1,
                // the element loaded, the word the operand
                let m2 = self.reg_address(strip_casts(r)).unwrap();
                self.load_mem(&m, &ty);
                self.emit(rmw_ins(bop, 2), &format!("A, {}", m2.fmt()));
                self.store_mem(&st, &ty);
            }
            _ if sz <= 2 && k.is_none() && self.mem_operand(strip_casts(r)).filter(|_| r.ty.size(&self.m) == 2 && strip_casts(r).ty.size(&self.m) == 2).is_none() => {
                // computed: the operand first, then the element
                let ins = rmw_ins(bop, 2);
                self.ev(r);
                if sz == 2 {
                    self.emit(ins, &format!("A, {}", m.fmt()));
                    if bop == BinOp::Sub {
                        self.emit("NEGW", "A");
                    }
                } else {
                    self.load_mem(&m, &ty);
                    self.emit(ins, "A");
                    if bop == BinOp::Sub {
                        self.emit("NEGW", "A");
                    }
                }
                self.store_mem(&st, &ty);
            }
            _ => {
                self.ptr_reg = Some((pb, 0));
                self.ev(&tmp);
                self.ptr_reg = None;
                self.store_mem(&st, &ty);
            }
        }
        self.rt = 0;
        self.taken_mask = tm;
        true
    }

    /// x op= r (or ++/-- when r is None) on a member of an indexed aggregate:
    /// the base in RW0, the index in RW1, the element's address formed twice.
    fn elem_rmw(&mut self, bop: BinOp, l: &Expr, r: Option<&Expr>) -> bool {
        if self.rt != 0 || !matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) {
            return false;
        }
        let ty = l.ty.clone();
        let sz = ty.size(&self.m);
        if sz > 2 || ty.q & Q_VOLATILE != 0 {
            return false;
        }
        let Some((base, idx, off)) = self.elem_parts(l) else { return false };
        // the operand: a constant, a word in memory, or something else
        enum Op { K(i64), M(String), E }
        let opnd = match r {
            None => Op::K(1),
            Some(r) => match const_of(r) {
                Some(k) => Op::K(k),
                None => match self.mem_operand(strip_casts(r)).filter(|_| r.ty.size(&self.m) == 2 && strip_casts(r).ty.size(&self.m) == 2) {
                    Some(m) => Op::M(m.fmt()),
                    None => Op::E,
                },
            },
        };
        let incdec_byte = r.is_none() && sz == 1;
        if matches!(opnd, Op::E) && (off == 0 || bop == BinOp::Sub || !reg_free(r.unwrap())) {
            return false;
        }
        let ins = rmw_ins(bop, 2);
        self.use_reg(0);
        self.use_reg(1);
        self.load_base(0, &base);
        self.ev(idx);
        self.emit("MOVW", "RW1, A");
        let addr = |g: &mut Self| {
            g.emit("MOVW", "A, RW0");
            g.emit("ADDW", "A, RW1");
        };
        let at = |r: u8, o: i32| Mem::Reg(r, o);
        if incdec_byte {
            addr(self);
            if off == 0 {
                self.load_mem(&Mem::AtA, &ty);
                self.emit("MOVW", "RW4, A");
                addr(self);
                self.emit("MOVW", "RW0, A");
                self.emit("MOVW", "A, RW4");
            } else {
                self.emit("MOVW", "RW4, A");
                addr(self);
                self.emit("MOVW", "RW0, A");
                self.load_mem(&at(4, off), &ty);
            }
            self.emit("MOVN", "A, #1");
            self.emit(ins, "A");
            self.store_mem(&at(0, off), &ty);
            return true;
        }
        addr(self);
        self.emit("MOVW", "RW4, A");
        addr(self);
        let src = if off == 0 {
            Mem::AtA
        } else {
            self.emit("MOVW", "RW0, A");
            at(0, off)
        };
        if matches!(opnd, Op::E) {
            self.ev(r.unwrap());
            if sz == 2 && !matches!(src, Mem::AtA) {
                // a word: the element the operand
                self.emit(ins, &format!("A, {}", src.fmt()));
                self.store_mem(&at(4, off), &ty);
                return true;
            }
        }
        self.load_mem(&src, &ty);
        match opnd {
            Op::K(k) if (0..=15).contains(&k) => {
                self.emit("MOVN", &format!("A, #{}", k));
                self.emit(ins, "A");
            }
            Op::K(k) => {
                let k = if sz == 1 { k & 0xff } else { k as i16 as i64 };
                self.emit(ins, &format!("A, #{}", k));
            }
            Op::M(m) => self.emit(ins, &format!("A, {}", m)),
            Op::E => self.emit(ins, "A"),
        }
        self.store_mem(&at(4, off), &ty);
        true
    }

    /// sym[i] op= r: the index in a register, the element's address in the
    /// next, the element loaded, operated on in A, and stored.
    fn indexed_rmw(&mut self, bop: BinOp, l: &Expr, r: &Expr) -> bool {
        // far data: a far symbol's element: done as near, then its
        // addresses made far: the index in RL0, the element's address in
        // RL2 to store and in RL0 to load
        if self.m.far_data && self.rt == 0 && !self.far_ix && std::env::var("NOFARIXRMW").is_err() {
            if let Some((sym, _, _)) = far_indexed(l, &self.m) {
                if l.ty.size(&self.m) <= 2 {
                    let n0 = self.out.len();
                    self.far_ix = true;
                    let done = self.indexed_rmw(bop, l, r);
                    self.far_ix = false;
                    if !done {
                        self.out.truncate(n0);
                        return false;
                    }
                    let body: Vec<Line> = self.out.drain(n0..).collect();
                    let is = |l: &Line, o: &str, a: &str| matches!(l, Line::Ins(x, y) if x == o && y == a);
                    let i = body.iter().position(|l| is(l, "MOVW", "RW0, A"));
                    let ok = i.map_or(false, |i| i + 2 < body.len()
                        && is(&body[i + 1], "MOVEA", &format!("RW1, @RW0+{}", sym))
                        && matches!(&body[i + 2], Line::Ins(o, a) if o.starts_with("MOV") && a.starts_with(&format!("A, @RW0+{}", sym))));
                    let last = body.iter().rposition(|l| matches!(l, Line::Ins(o, a) if o.starts_with("MOV") && a.starts_with("@RW1") && a.ends_with(", A")));
                    if !ok || last.is_none() || body.iter().filter(|l| matches!(l, Line::Ins(_, a) if a.contains("RW1") || a.contains("@RW0"))).count() != 3 {
                        self.out.extend(body);
                        self.out.truncate(n0);
                        return false;
                    }
                    let (i, last) = (i.unwrap(), last.unwrap());
                    let (lop, larg) = match &body[i + 2] { Line::Ins(o, a) => (o.clone(), a.clone()), _ => unreachable!() };
                    let d = larg[format!("A, @RW0+{}", sym).len()..].to_string();
                    let (sop, sarg) = match &body[last] { Line::Ins(o, a) => (o.clone(), a.clone()), _ => unreachable!() };
                    let sd = sarg["@RW1".len()..sarg.len() - 3].to_string();
                    let mut out: Vec<Line> = body[..i].to_vec();
                    for (o, a) in [("MOVL", "RL0, A".to_string()), ("MOVL", "A, RL0".into()), ("ADDL", format!("A, #{}", sym)), ("MOVL", "RL2, A".into()),
                        ("MOVL", format!("A, #{}", sym)), ("ADDL", "A, RL0".into()), ("MOVL", "RL0, A".into())] {
                        out.push(Line::Ins(o.into(), a));
                    }
                    out.push(Line::Ins(lop, format!("A, @RL0{}", d)));
                    out.extend(body[i + 3..last].iter().cloned());
                    out.push(Line::Ins(sop, format!("@RL2{}, A", sd)));
                    out.extend(body[last + 1..].iter().cloned());
                    for r in [0, 1, 4, 5] {
                        self.use_reg(r);
                    }
                    self.out.extend(out);
                    return true;
                }
            }
        }
        // the address register is held while the operand is computed
        let tm = self.taken_mask;
        let ir1 = self.ix_r1.take();
        let done = self.indexed_rmw_in(bop, l, r);
        self.taken_mask = tm;
        self.ix_r1 = ir1;
        done
    }

    fn indexed_rmw_in(&mut self, bop: BinOp, l: &Expr, r: &Expr) -> bool {
        let shift = matches!(bop, BinOp::Shl | BinOp::Shr);
        let long_pow2 = bop == BinOp::Mul && l.ty.size(&self.m) == 4 && matches!(const_of(r), Some(k) if k > 0 && k & (k - 1) == 0);
        let muldiv = matches!(bop, BinOp::Mul | BinOp::Div | BinOp::Mod) && l.ty.size(&self.m) <= 2;
        if !matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) && !shift && !long_pow2 && !muldiv {
            return false;
        }
        let Some((base, off, disp)) = self.ix_base(l) else { return false };
        // (far data: not through a near address; see indexed_rmw)
        if self.m.far_data && matches!(base, IxBase::Sym(_)) && !self.far_ix {
            return false;
        }
        let ptr = matches!(base, IxBase::Ptr(_));
        let ty = l.ty.clone();
        let sz = ty.size(&self.m);
        if disp != 0 && (sz != 1 || !(0..=15).contains(&disp)) {
            return false;
        }
        // (optimized: a byte element at a kept global's value, OR'd with
        // another kept global: the address summed twice, once kept)
        if std::env::var("NOIXGREL").is_err() && sz == 1 && disp == 0 && self.level() >= 1 && matches!(bop, BinOp::Or | BinOp::And | BinOp::Xor | BinOp::Add) {
            if let IxBase::Sym(sym) = &base {
                let gdx = matches!(&strip_casts(off).kind, ExprKind::Deref(p) if matches!(&strip_casts(p).kind, ExprKind::Var(v) if &*v.borrow().name == ".g"));
                let rm = self.mem_operand(strip_casts(r)).filter(|m| matches!(m, Mem::Vp(..)) && strip_casts(r).ty.size(&self.m) == 1);
                if gdx {
                    if let Some(m) = rm {
                        let sym = sym.clone();
                        let t = self.rt;
                        self.use_reg(t);
                        self.ev(off);
                        self.emit("ADDW", &format!("A, #{}", sym));
                        self.emit("MOVW", &format!("RW{}, A", t));
                        self.ev(off);
                        self.emit("ADDW", &format!("A, #{}", sym));
                        self.emit("MOV", "A, @A");
                        self.emit("MOV", &format!("A, {}", m.fmt()));
                        self.emit(rmw_ins(bop, 2), "A");
                        self.emit("MOV", &format!("@RW{}, A", t));
                        return true;
                    }
                }
            }
        }
        if sz == 4 {
            // a long: the element's address in two registers, the
            // operand from memory or a constant
            if shift || l.ty.is_far_ptr(&self.m) || self.mem_operand(strip_casts(off)).is_some() {
                return false;
            }
            let rm = self.mem_operand(strip_casts(r)).filter(|_| strip_casts(r).ty.size(&self.m) == 4);
            let k = const_of(r);
            let commutes = matches!(bop, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor);
            let lval = strip_casts(r).ty.size(&self.m) == 4 && matches!(strip_casts(r).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None));
            if rm.is_none() && k.is_none() && !(commutes && reg_free(r)) && !lval {
                return false;
            }
            let reg = self.rt;
            let ir = self.ix_prologue(&base, off, 0);
            let r1 = ir;
            let dst = if ptr { next_reg(r1) } else { r1 };
            self.use_reg(dst);
            self.ix_dest(&base, reg, dst);
            self.ix_recompute(&base, reg);
            let r1 = dst;
            let at = format!("A, @RW{}", reg);
            match (k, rm) {
                (Some(k), _) if bop == BinOp::Mul => {
                    self.emit("MOVL", &at);
                    self.shift_n("LSLL", k.trailing_zeros());
                }
                (Some(k), _) if bop == BinOp::Sub => {
                    self.emit("MOVL", &at);
                    self.emit("SUBL", &format!("A, #{}", k as i32));
                }
                (Some(k), _) if bop != BinOp::Add => {
                    self.emit("MOVL", &at);
                    self.long_bit_const(bop, k as u32);
                }
                (Some(k), _) => {
                    self.load_const(k, 4, false);
                    self.emit("ADDL", &at);
                }
                (None, Some(m)) => {
                    self.emit("MOVL", &at);
                    let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
                    self.emit(&ins, &format!("A, {}", m.fmt()));
                }
                (None, None) if strip_casts(r).ty.size(&self.m) == 4 && matches!(strip_casts(r).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) => {
                    // a long at a computed address: through a pointer in
                    // memory, that pointer into the work register after the
                    // element; else the address into the free register
                    let sr = strip_casts(r);
                    if ptr_disp(sr).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some()) {
                        self.emit("MOVL", &at);
                        let m2 = self.reg_address(sr).unwrap();
                        let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
                        self.emit(&ins, &format!("A, {}", m2.fmt()));
                        self.emit("MOVL", &format!("@RW{}, A", r1));
                        return true;
                    }
                    self.rt = if ptr { ir } else { next_reg(r1) };
                    let m2 = match self.address_operand(strip_casts(r)) {
                        Mem::AtA => {
                            let t = self.to_reg();
                            Mem::Reg(t as u8, 0)
                        }
                        m => m,
                    };
                    self.rt = reg;
                    self.emit("MOVL", &at);
                    let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
                    self.emit(&ins, &format!("A, {}", m2.fmt()));
                }
                (None, None) => {
                    self.rt = next_reg(r1);
                    self.ev(r);
                    self.rt = reg;
                    let ins = format!("{}L", rmw_ins(bop, 2).trim_end_matches('W'));
                    self.emit(&ins, &at);
                }
            }
            self.emit("MOVL", &format!("@RW{}, A", r1));
            return true;
        }
        let w = if sz == 2 { "W" } else { "" };
        let reg = self.rt;
        let ir = self.ix_prologue(&base, off, disp);
        // the register the element's address is stored through
        let r1 = if ptr {
            if shift && const_of(r).is_none() || next_reg(ir) == 4 && needs_r0(r) { next_reg(next_reg(ir)) } else { next_reg(ir) }
        } else {
            ir
        };
        self.use_reg(r1);
        // held from when the address is formed
        self.ix_r1 = Some(r1);
        // free once the element is loaded: a pointer's index register
        let past = if ptr { ir } else { next_reg(r1) };
        if muldiv {
            let sr = strip_casts(r);
            let word = |t: &Ty| t.size(&Model::default()) == 2;
            let unsigned = (word(&ty) && !ty.is_signed()) || (word(&sr.ty) && !sr.ty.is_signed());
            let rm = self.mem_operand(sr).filter(|_| word(&sr.ty));
            let k = const_of(r);
            if bop != BinOp::Mul && !unsigned {
                // the quotient into the next register, then the address
                let load = self.ix_load(&base, reg);
                self.emit(&format!("MOV{}", w), &load);
                self.rt = if ptr { next_reg(ir) } else { next_reg(r1) };
                self.ev(r);
                self.rt = reg;
                let h = if bop == BinOp::Div { "DIVW" } else { "MODW" };
                self.helper(h);
                let c = self.call_op();
                self.emit(c, h);
                self.emit("MOVW", &format!("RW{}, A", r1));
                self.ix_recompute(&base, reg);
                self.emit("MOVW", &format!("A, RW{}", r1));
                self.emit(&format!("MOV{}", w), &format!("@RW{}, A", reg));
                return true;
            }
            self.ix_dest(&base, reg, r1);
            let load = self.ix_load(&base, reg);
            self.emit(&format!("MOV{}", w), &load);
            if bop == BinOp::Mul {
                match (k, rm) {
                    (Some(k), _) if k > 0 && k & (k - 1) == 0 => self.shift_n("LSLW", k.trailing_zeros()),
                    (None, Some(m)) => self.emit("MULUW", &format!("A, {}", m.fmt())),
                    (None, None) if is_load(sr) && self.mem_operand(sr).is_some() => {
                        self.ev(r);
                        self.emit("MULUW", "A");
                    }
                    _ => {
                        self.emit("MOVW", &format!("RW{}, A", reg));
                        self.rt = past;
                        self.ev(r);
                        self.rt = reg;
                        self.emit("MULUW", &format!("A, RW{}", reg));
                    }
                }
            } else {
                match rm {
                    Some(m) => {
                        self.emit("MOVW", &format!("RW{}, {}", reg, m.fmt()));
                        self.emit0("ZEXTW");
                    }
                    None if matches!(k, Some(k) if (k as u16) > 255) => {
                        // a divisor beyond MOV straight into the register
                        self.emit("MOVW", &format!("RW{}, #{}", reg, k.unwrap() as u16));
                        self.emit0("ZEXTW");
                    }
                    None if ptr => {
                        self.emit("MOVW", &format!("RW{}, A", reg));
                        self.rt = past;
                        self.ev(r);
                        self.rt = reg;
                        self.emit("MOVW", &format!("RW{}, A", ir));
                        self.emit("MOVW", &format!("A, RW{}", reg));
                        self.emit0("ZEXTW");
                        if bop == BinOp::Mod {
                            // the remainder: in the divisor's register
                            self.emit("MOVW", &format!("RW{}, RW{}", reg, ir));
                            self.emit("DIVUW", &format!("A, RW{}", reg));
                            self.emit("MOVW", &format!("A, RW{}", reg));
                        } else {
                            self.emit("DIVUW", &format!("A, RW{}", ir));
                        }
                        self.emit(&format!("MOV{}", w), &format!("@RW{}, A", r1));
                        return true;
                    }
                    None => {
                        self.emit("MOVW", &format!("RW{}, A", reg));
                        self.rt = past;
                        self.ev(r);
                        self.rt = reg;
                        self.use_reg(4);
                        self.emit("MOVW", "RW4, A");
                        self.emit("MOVW", &format!("A, RW{}", reg));
                        self.emit0("ZEXTW");
                        if bop == BinOp::Div {
                            // the quotient: divided by RW4 itself
                            self.emit("DIVUW", "A, RW4");
                            self.emit(&format!("MOV{}", w), &format!("@RW{}, A", r1));
                            return true;
                        }
                        self.emit("MOVW", &format!("RW{}, RW4", reg));
                    }
                }
                self.emit("DIVUW", &format!("A, RW{}", reg));
                if bop == BinOp::Mod {
                    self.emit("MOVW", &format!("A, RW{}", reg));
                }
            }
            self.emit(&format!("MOV{}", w), &format!("@RW{}, A", r1));
            return true;
        }
        self.ix_dest(&base, reg, r1);
        let load = self.ix_load(&base, reg);
        self.emit(&format!("MOV{}", w), &load);
        let ins = rmw_ins(bop, 2);
        if shift && const_of(r).is_none() {
            // a variable count: the element kept in the index's register,
            // the count into RW4 (R0)
            match self.mem_operand(strip_casts(r)).filter(|_| strip_casts(r).ty.size(&self.m) == 2) {
                // a word count in memory: straight into RW4
                Some(m) => self.emit("MOVW", &format!("RW4, {}", m.fmt())),
                None if ptr => {
                    // the count kept in the index's register
                    self.emit("MOVW", &format!("RW{}, A", reg));
                    self.rt = ir;
                    self.ev(r);
                    self.emit("MOVW", &format!("RW{}, A", ir));
                    self.rt = reg;
                    self.emit("MOVW", &format!("A, RW{}", reg));
                    self.emit("MOVW", &format!("RW4, RW{}", ir));
                }
                None => {
                    self.emit("MOVW", &format!("RW{}, A", reg));
                    self.rt = past;
                    self.ev(r);
                    self.emit("MOVW", "RW4, A");
                    self.rt = reg;
                    self.emit("MOVW", &format!("A, RW{}", reg));
                }
            }
            let sins = match (bop, sz == 1 || ty.is_signed()) {
                (BinOp::Shl, _) => "LSLW",
                (_, true) => "ASRW",
                _ => "LSRW",
            };
            self.emit(sins, "A, R0");
            self.emit(&format!("MOV{}", w), &format!("@RW{}, A", r1));
            return true;
        }
        if let Some(k) = const_of(r) {
            if shift {
                // a byte is promoted to (signed) int
                let sins = match (bop, sz == 1 || ty.is_signed()) {
                    (BinOp::Shl, _) => "LSLW",
                    (_, true) => "ASRW",
                    _ => "LSRW",
                };
                self.shift_n(sins, k as u32);
            } else if (0..=15).contains(&k) {
                self.emit("MOVN", &format!("A, #{}", k));
                self.emit(ins, "A");
            } else if bop == BinOp::And && sz == 1 {
                self.emit("AND", &format!("A, #{}", k as u8));
            } else {
                self.emit(ins, &format!("A, #{}", k as u16));
            }
        } else if let Some(m) = self.mem_operand(r).filter(|_| r.ty.size(&self.m) == 2) {
            self.emit(ins, &format!("A, {}", m.fmt()));
        } else if bop != BinOp::Sub && self.is_simple(r) {
            self.ev(r);
            self.emit(ins, "A");
        } else if sz == 2
            && strip_casts(r).ty.size(&self.m) == 2
            && matches!(strip_casts(r).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
            && ptr_disp(strip_casts(r)).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some())
            && self.mem_operand(strip_casts(r)).is_none()
        {
            // through a pointer in memory: the pointer into the work
            // register, the element the operand
            let m2 = self.reg_address(strip_casts(r)).unwrap();
            self.emit(ins, &format!("A, {}", m2.fmt()));
        } else if bop == BinOp::Sub
            && sz == 2
            && strip_casts(r).ty.size(&self.m) == 2
            && matches!(strip_casts(r).kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
            && ptr_disp(strip_casts(r)).map_or(false, |(pb, _)| !pb.ty.is_far_ptr(&self.m))
        {
            // a word at a computed address: that address into the free
            // register, the operand of SUBW
            let t = self.to_reg();
            let scratch = if ptr { ir } else { next_reg(r1) };
            self.use_reg(scratch);
            self.rt = scratch;
            let m2 = match self.address_operand(strip_casts(r)) {
                Mem::AtA => {
                    let x = self.to_reg();
                    Mem::Reg(x as u8, 0)
                }
                m2 => m2,
            };
            self.rt = reg;
            self.emit("MOVW", &format!("A, RW{}", t));
            self.emit("SUBW", &format!("A, {}", m2.fmt()));
        } else {
            let t = self.to_reg();
            self.rt = past;
            self.ev(r);
            self.rt = reg;
            self.emit(ins, &format!("A, RW{}", t));
            if bop == BinOp::Sub {
                self.emit("NEGW", "A");
            }
        }
        self.emit(&format!("MOV{}", w), &format!("@RW{}, A", r1));
        true
    }

    /// The base, the (scaled) index and the displacement of an indexed element.
    fn ix_base<'e>(&mut self, l: &'e Expr) -> Option<(IxBase, &'e Expr, i32)> {
        let elem0 = matches!(l.kind, ExprKind::Member(_, _, _, None)) && matches!(self.elem_parts(l), Some((_, _, 0)));
        if let Some((s, o, d)) = self.sym_offset(l).filter(|_| !elem0) {
            if o.ty.q & Q_ROWSUM != 0 && d == 0 && self.rt == 0 {
                // two subscripts: the array's address held like a pointer
                return Some((IxBase::Ptr(format!("#{}", s)), o, 0));
            }
            return Some((IxBase::Sym(s), o, d));
        }
        if let Some((m, o)) = self.ptr_index(l).filter(|_| self.rt == 0) {
            return Some((IxBase::Ptr(m), o, 0));
        }
        // (far data: a frame array's element through its 32-bit address)
        if self.m.far_data {
            return None;
        }
        let (fo, o) = self.frame_elem(l)?;
        Some((IxBase::Frame(fo), o, 0))
    }

    /// A statement x++ / x-- on a byte element: the element loaded and
    /// kept, the address formed again, the sum stored there.
    fn byte_postinc(&mut self, inc: bool, x: &Expr) -> bool {
        if self.rt != 0 || x.ty.q & Q_VOLATILE != 0 {
            return false;
        }
        // (a pointer and an index both in registers: the address kept in
        // a scratch, then formed again for the load)
        if std::env::var("NOGPK").is_err() {
            if let ExprKind::Deref(pq) = &x.kind {
                if let ExprKind::Bin(BinOp::Add, p, q) = &pq.kind {
                    if let (Some(mp @ Mem::Rv(_)), Some(mq @ Mem::Rv(_))) = (self.mem_operand(strip_casts(p)), self.mem_operand(strip_casts(q))) {
                        if !pq.ty.is_far_ptr(&self.m) && p.ty.is_ptr() {
                            let r = 4;
                            self.use_reg(r);
                            self.emit("MOVW", &format!("A, {}", mp.fmt()));
                            self.emit("ADDW", &format!("A, {}", mq.fmt()));
                            self.emit("MOVW", &format!("RW{}, A", r));
                            self.emit("MOVW", &format!("A, {}", mp.fmt()));
                            self.emit("ADDW", &format!("A, {}", mq.fmt()));
                            let mv = if x.ty.is_signed() { "MOVX" } else { "MOV" };
                            self.emit(mv, "A, @A");
                            self.emit("MOVN", "A, #1");
                            self.emit(if inc { "ADDW" } else { "SUBW" }, "A");
                            self.store_mem(&Mem::Reg(r as u8, 0), &x.ty);
                            return true;
                        }
                    }
                }
            }
        }
        let Some((base, off, 0)) = self.ix_base(x) else { return false };
        if matches!(base, IxBase::Sym(_)) && off.ty.size(&self.m) != 2 {
            return false;
        }
        let reg = self.rt;
        let ir = self.ix_prologue(&base, off, 0);
        let h = if matches!(base, IxBase::Ptr(_)) { next_reg(ir) } else { ir };
        self.use_reg(h);
        let load = self.ix_load(&base, reg);
        let mv = if x.ty.is_signed() { "MOVX" } else { "MOV" };
        self.emit(mv, &load);
        self.emit("MOVW", &format!("RW{}, A", h));
        self.ix_recompute(&base, reg);
        self.emit("MOVW", &format!("A, RW{}", h));
        self.emit("MOVN", "A, #1");
        self.emit(if inc { "ADDW" } else { "SUBW" }, "A");
        self.store_mem(&Mem::Reg(reg as u8, 0), &x.ty);
        true
    }

    /// An indexed element whose value is used after it is changed: its
    /// registers set up; returns where it is loaded from and the register
    /// its new value is kept in. `split_store` then forms the address again.
    fn split_elem(&mut self, x: &Expr) -> Option<(Mem, usize, SplitBase)> {
        if self.rt != 0 || x.ty.q & Q_VOLATILE != 0 {
            return None;
        }
        if let Some((sym, idx, d)) = far_indexed(x, &self.m) {
            // far: the index in RL0, idx+sym in RL2 for the load, the value
            // kept in RW4
            if d != 0 || x.ty.size(&self.m) > 2 {
                return None;
            }
            self.ev(idx);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.emit("MOVL", "A, RL0");
            self.emit("ADDL", &format!("A, #{}", sym));
            self.emit("MOVL", "RL2, A");
            return Some((Mem::RegL(2, 0), 4, SplitBase::Far(sym)));
        }
        if let Some((base, idx, off)) = self.elem_parts(x).filter(|(_, _, o)| *o != 0) {
            // a displaced member: base in RW0, index in RW1, the address
            // formed into RW4 for the load
            self.use_reg(0);
            self.use_reg(1);
            self.load_base(0, &base);
            self.rt = 1;
            self.ev(idx);
            self.rt = 0;
            self.emit("MOVW", "RW1, A");
            self.ix_sum(0);
            self.use_reg(4);
            self.emit("MOVW", "RW4, A");
            return Some((Mem::Reg(4, off), 4, SplitBase::Elem(off)));
        }
        let (base, off, disp) = self.ix_base(x)?;
        if disp != 0 || matches!(base, IxBase::Sym(_)) && off.ty.size(&self.m) != 2 {
            return None;
        }
        let reg = self.rt;
        let ir = self.ix_prologue(&base, off, 0);
        let (m, h) = match &base {
            IxBase::Sym(sym) => (Mem::Ix(reg as u8, sym.clone()), ir),
            IxBase::Frame(_) => {
                self.ix_load(&base, reg);
                (Mem::AtA, ir)
            }
            IxBase::Ptr(_) => {
                self.ix_load(&base, reg);
                (Mem::AtA, next_reg(ir))
            }
        };
        self.use_reg(h);
        Some((m, h, SplitBase::Ix(base)))
    }

    /// The element's address formed again (after split_elem): where to store.
    fn split_store(&mut self, b: &SplitBase) -> Mem {
        match b {
            SplitBase::Elem(off) => {
                self.ix_sum(0);
                self.emit("MOVW", "RW0, A");
                Mem::Reg(0, *off)
            }
            SplitBase::Ix(base) => {
                self.ix_recompute(base, 0);
                Mem::Reg(0, 0)
            }
            SplitBase::Far(sym) => {
                self.emit("MOVL", &format!("A, #{}", sym));
                self.emit("ADDL", "A, RL0");
                self.emit("MOVL", "RL0, A");
                Mem::RegL(0, 0)
            }
        }
    }

    /// `a[i]` with `a` an array in the frame: its offset and the (scaled) index.
    fn frame_elem<'e>(&mut self, l: &'e Expr) -> Option<(i32, &'e Expr)> {
        let ExprKind::Deref(p) = &l.kind else { return None };
        let ExprKind::Bin(BinOp::Add, a, idx) = &p.kind else { return None };
        let ExprKind::Addr(x) = &strip_casts(a).kind else { return None };
        let Some(Mem::Frame(o)) = self.mem_operand(x) else { return None };
        if const_of(idx).is_some() || idx.ty.is_ptr() {
            return None;
        }
        Some((o, idx))
    }

    /// `p[i]` with `p` a pointer in memory: the pointer and the (scaled) index.
    fn ptr_index<'e>(&mut self, e: &'e Expr) -> Option<(String, &'e Expr)> {
        // a member at offset 0 of an indexed aggregate
        if let Some((b, idx, 0)) = self.elem_parts(e) {
            return Some((b, idx));
        }
        let ExprKind::Deref(p) = &e.kind else { return None };
        let ExprKind::Bin(BinOp::Add, x, y) = &p.kind else { return None };
        if !x.ty.is_ptr() || x.ty.is_far_ptr(&self.m) || const_of(y).is_some() || y.ty.is_ptr() {
            return None;
        }
        let m = self.mem_operand(x)?;
        Some((m.fmt(), y))
    }

    /// The registers of an indexed element: for a symbol the index in the
    /// work register; for a pointer the pointer there and the index in the
    /// next. Returns the next register.
    fn ix_prologue(&mut self, base: &IxBase, off: &Expr, disp: i32) -> usize {
        self.ix_var = None;
        self.ix_gmem = None;
        // (a kept array address, indexed by a variable in memory: the
        // index read and added to it each time)
        if let (IxBase::Ptr(b), true) = (base, std::env::var("NOGCMP2").is_err() && disp == 0) {
            if b.starts_with("VW") {
                let o = strip_casts(off);
                if let Some(m @ Mem::Sym(..)) = self.mem_operand(o) {
                    let sz = o.ty.size(&self.m);
                    if sz <= 2 {
                        let ld = if sz == 2 { ("MOVW", format!("A, {}", m.fmt())) } else if o.ty.is_signed() { ("MOVX", format!("A, {}", m.fmt())) } else { ("MOV", format!("A, {}", m.fmt())) };
                        self.ix_gmem = Some((ld.0.to_string(), ld.1, b.clone()));
                        let reg = self.rt;
                        return next_reg(reg);
                    }
                }
            }
        }
        if let (IxBase::Frame(_), Some(Mem::Rv(r)), true) = (base, self.mem_operand(strip_casts(off)), disp == 0 && self.level() >= 1) {
            // optimized: an index in a register as it is
            self.ix_var = Some(r);
            self.use_reg(r as usize);
            let reg = self.rt;
            return next_reg(reg);
        }
        let reg = self.rt;
        self.use_reg(reg);
        let ir = next_reg(reg);
        let into = match base {
            IxBase::Sym(_) | IxBase::Frame(_) => reg,
            IxBase::Ptr(m) => {
                self.load_base(reg, m);
                self.use_reg(ir);
                ir
            }
        };
        match self.mem_operand(strip_casts(off)).filter(|_| strip_casts(off).ty.size(&self.m) == 2 && disp == 0) {
            Some(m) => self.emit("MOVW", &format!("RW{}, {}", into, m.fmt())),
            None => {
                self.rt = into;
                self.ev(off);
                if disp != 0 {
                    self.emit("MOVN", &format!("A, #{}", disp));
                    self.emit("ADDW", "A");
                }
                self.to_reg();
                self.rt = reg;
            }
        }
        ir
    }

    /// The element's address into register `d`.
    fn ix_dest(&mut self, base: &IxBase, reg: usize, d: usize) {
        let held = self.ix_r1 == Some(d) && d >= 4;
        if held {
            self.taken_mask &= !(1 << d);
        }
        self.ix_dest_in(base, reg, d);
        if held {
            self.taken_mask |= 1 << d;
        }
    }

    fn ix_dest_in(&mut self, base: &IxBase, reg: usize, d: usize) {
        match base {
            IxBase::Sym(sym) => self.emit("MOVEA", &format!("RW{}, @RW{}+{}", d, reg, sym)),
            IxBase::Frame(fo) => {
                self.emit("MOVEA", &format!("A, {}", Mem::Frame(*fo).fmt()));
                if let Some(r) = self.ix_var {
                    self.emit("ADDW", &format!("A, VW{}", r));
                    self.use_reg(d);
                    self.emit("MOVW", &format!("RW{}, A", d));
                } else if d == reg {
                    self.emit("ADDW", &format!("RW{}, A", reg));
                } else {
                    self.emit("ADDW", &format!("A, RW{}", reg));
                    self.emit("MOVW", &format!("RW{}, A", d));
                }
            }
            IxBase::Ptr(_) => {
                self.ix_sum(reg);
                self.emit("MOVW", &format!("RW{}, A", d));
            }
        }
    }

    /// The element's address into the work register itself.
    fn ix_recompute(&mut self, base: &IxBase, reg: usize) {
        self.ix_dest(base, reg, reg);
    }

    /// The operand loading the element (after any code it needs).
    fn ix_load(&mut self, base: &IxBase, reg: usize) -> String {
        match base {
            IxBase::Sym(sym) => format!("A, @RW{}+{}", reg, sym),
            IxBase::Frame(fo) => {
                self.emit("MOVEA", &format!("A, {}", Mem::Frame(*fo).fmt()));
                match self.ix_var {
                    Some(r) => self.emit("ADDW", &format!("A, VW{}", r)),
                    None => self.emit("ADDW", &format!("A, RW{}", reg)),
                }
                "A, @A".into()
            }
            IxBase::Ptr(_) => {
                self.ix_sum(reg);
                "A, @A".into()
            }
        }
    }

    fn ix_sum(&mut self, reg: usize) {
        if let Some((o, a, b)) = self.ix_gmem.clone() {
            self.emit(&o, &a);
            self.emit("ADDW", &format!("A, {}", b));
            return;
        }
        self.emit("MOVW", &format!("A, RW{}", reg));
        self.emit("ADDW", &format!("A, RW{}", next_reg(reg)));
    }

    /// The value of `l op= r` (l in memory): computed, kept in a register,
    /// stored, and reloaded.
    fn compound_value(&mut self, bop: BinOp, l: &Expr, r: &Expr, m: &Mem) {
        let ty = l.ty.clone();
        let sz = ty.size(&self.m);
        let signed = ty.is_signed();
        let k = const_of(r);
        let mut ext = false;
        if sz == 1 && !signed && matches!(bop, BinOp::Add | BinOp::Sub) && matches!(k, Some(0..=15)) {
            self.load_mem(m, &ty);
            self.emit(if bop == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k.unwrap()));
        } else if sz == 1 && !signed && bop == BinOp::Add && k.is_none() && strip_casts(r).ty.size(&self.m) == 1 {
            self.ev(strip_casts(r));
            self.emit("ADD", &format!("A, {}", m.fmt_pref()));
        } else if sz == 1 && matches!(bop, BinOp::And | BinOp::Or | BinOp::Xor) && k.is_none() && strip_casts(r).ty.size(&self.m) == 1 {
            self.ev(strip_casts(r));
            self.load_mem(m, &ty);
            self.emit(&format!("{}W", rmw_ins(bop, 2).trim_end_matches('W')), "A");
            ext = true;
              } else if sz == 1 && !signed && bop == BinOp::Sub && k.is_none() && strip_casts(r).ty.size(&self.m) == 1 {
            self.ev(strip_casts(r));
            self.load_mem(m, &ty);
            self.emit("SUBW", "A");
            self.emit("NEGW", "A");
            ext = true;
        } else {
            let int = if sz == 1 { Ty::int() } else { ty.clone() };
            let wide = |e: &Expr| -> Expr {
                if e.ty.size(&Model::default()) < 2 {
                    Expr { kind: ExprKind::Cast(Box::new(e.clone()), true), ty: int.clone(), line: e.line }
                } else {
                    e.clone()
                }
            };
            let tmp = Expr { kind: ExprKind::Bin(bop, Box::new(wide(l)), Box::new(wide(r))), ty: int.clone(), line: l.line };
            self.ev(&tmp);
            ext = sz == 1;
        }
        if ext {
            self.emit0(if signed { "EXT" } else { "ZEXT" });
        }
        let reg = self.to_reg();
        self.emit("MOVW", &format!("A, RW{}", reg));
        self.store_mem(m, &ty);
        self.emit("MOVW", &format!("A, RW{}", reg));
    }

    /// True if `x` is an indexed element split_elem handles (nothing emitted).
    fn split_ok(&mut self, x: &Expr) -> bool {
        if self.rt != 0 || x.ty.q & Q_VOLATILE != 0 {
            return false;
        }
        if let Some((_, idx, d)) = far_indexed(x, &self.m) {
            return d == 0 && x.ty.size(&self.m) <= 2 && !has_call(idx);
        }
        if self.elem_parts(x).map_or(false, |(_, _, o)| o != 0) {
            return true;
        }
        match self.ix_base(x) {
            Some((IxBase::Sym(_), off, 0)) => off.ty.size(&self.m) == 2,
            Some((_, _, 0)) => true,
            _ => false,
        }
    }

    /// Address of an lvalue that is read and written: held in a register.
    fn rmw_address(&mut self, l: &Expr) -> Mem {
        if let Some(m) = self.shared_ptr(l) {
            return m;
        }
        if let ExprKind::Member(_, _, _, None) = &l.kind {
            if let Some((pb, d)) = ptr_disp(l) {
                if !pb.ty.is_far_ptr(&self.m) && self.mem_operand(l).is_none() {
                    if let Some(pm) = self.mem_operand(pb) {
                        let r = self.rt;
                        self.use_reg(r);
                        self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
                        return Mem::Reg(r as u8, d);
                    }
                }
            }
        }
        if let ExprKind::Deref(p) = &l.kind {
            let (b, d) = split_disp(p);
            if d == 0 && !p.ty.is_far_ptr(&self.m) {
                if let Some(pm) = self.mem_operand(b) {
                    let r = self.rt;
                    self.use_reg(r);
                    self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
                    return Mem::Reg(r as u8, 0);
                }
            }
        }
        match self.address_operand(l) {
            Mem::AtA => {
                let r = self.to_reg();
                Mem::Reg(r as u8, 0)
            }
            m => m,
        }
    }

    /// The constant operand of a read-modify-write instruction.
    fn rmw_const(&mut self, k: i64, ty: &Ty) {
        let sz = ty.size(&self.m);
        if (0..=15).contains(&k) {
            self.emit("MOVN", &format!("A, #{}", k));
        } else if sz == 1 && ty.is_signed() {
            // a signed byte: the constant sign-extended
            self.emit("MOVX", &format!("A, #{}", k as i8));
        } else if sz == 1 {
            self.emit("MOV", &format!("A, #{}", k as u8));
        } else {
            self.emit("MOVW", &format!("A, #{}", k as u16));
        }
    }

    fn store_to(&mut self, m: &Mem, ty: &Ty, r: &Expr) {
        let sz = ty.size(&self.m);
        // (a long constant at a kept common index and a symbol: the address
        // made first)
        if sz == 4 && const_of(r).is_some() && std::env::var("NOIXLFIRST").is_err() && self.ix_cse(m) {
            // (the common value's last use: the address made in its own
            // register)
            let Mem::Ix(cr, _) = m else { unreachable!() };
            let cr = cr & 0x7f;
            let lastu = std::env::var("NOIXLLAST").is_err() && self.reg_vars.iter().any(|(k, rr)| *rr == cr && unsafe { &**k }.borrow().name.starts_with(".cse") && self.cse_last.get(k).map_or(false, |u| *u == r.line));
            if lastu {
                self.emit("MOVEA", &format!("VW{}, {}", cr, m.fmt()));
                self.ev(r);
                self.emit("MOVL", &format!("@VW{}, A", cr));
                return;
            }
            let t = self.rt;
            self.use_reg(t);
            self.emit("MOVEA", &format!("RW{}, {}", t, m.fmt()));
            self.rt = t + 1;
            self.ev(r);
            self.rt = t;
            self.emit("MOVL", &format!("@RW{}, A", t));
            return;
        }
        if let Some(k) = const_of(r) {
            match sz {
                1 => {
                    let k = k as u8;
                    // (no immediate store through a 32-bit pointer)
                    // (nor, in far data, to an I/O register)
                    if k > 15 && self.ix_cse(m) && self.chain_inner {
                        let r = self.rt;
                        self.use_reg(r);
                        self.emit("MOVEA", &format!("RW{}, {}", r, m.fmt()));
                        self.emit("MOV", &format!("@RW{}, #{}", r, k));
                        return;
                    }
                    if k > 15 && !matches!(m, Mem::AtA | Mem::RegL(..) | Mem::Rv(_)) && !(self.m.far_data && matches!(m, Mem::Sym(_, _, Space::Io))) {
                        self.emit("MOV", &format!("{}, #{}", m.fmt_pref(), k));
                        return;
                    }
                }
                2 => {
                    let k = k as u16;
                    // (no word immediate at a register and a symbol: the
                    // address made into a register first)
                    if k > 255 && matches!(m, Mem::Ix(..)) && std::env::var("NOWIXMOVEA").is_err() {
                        let r = self.rt;
                        self.use_reg(r);
                        self.emit("MOVEA", &format!("RW{}, {}", r, m.fmt()));
                        self.emit("MOVW", &format!("@RW{}, #{}", r, k));
                        return;
                    }
                    if k > 255 && !matches!(m, Mem::AtA | Mem::RegL(..)) && !(self.m.far_data && matches!(m, Mem::Sym(_, _, Space::Io))) {
                        let t = m.fmt_pref();
                        let t = if t.starts_with("S:") { m.fmt() } else { t };
                        self.emit("MOVW", &format!("{}, #{}", t, k));
                        return;
                    }
                    if k > 255 {
                        // (far data, to I/O: the word through A)
                        self.emit("MOVW", &format!("A, #{}", k));
                        self.store_mem(m, ty);
                        return;
                    }
                }
                _ => {}
            }
        }
        // an explicit narrowing stored to a byte changes nothing
        if let ExprKind::Cast(x, false) = &r.kind {
            if sz == 1 && r.ty.size(&self.m) == 1 && x.ty.size(&self.m) >= 2 && const_of(x).is_none() {
                let imp = Expr { kind: ExprKind::Cast(x.clone(), true), ty: r.ty.clone(), line: r.line };
                self.store_to(m, ty, &imp);
                return;
            }
        }
        // (a signed byte given a constant beyond its range: the constant
        // as written, sign-extended)
        if sz == 1 && ty.is_signed() && std::env::var("NOMOVX255").is_err() {
            if let Some(c) = const_of(r).filter(|c| (-128..0).contains(c)) {
                self.emit("MOVX", &format!("A, #{}", c as u8));
                self.store_mem(m, ty);
                return;
            }
        }
        // a field stored to a byte: a signed bit not widened
        let bit_byte = sz == 1 && matches!(strip_casts(r).kind, ExprKind::Member(_, _, _, Some(_)));
        let nb = std::mem::replace(&mut self.bit_narrow, bit_byte);
        self.ev(r);
        self.bit_narrow = nb;
        self.store_mem(m, ty);
    }

    /// Locates a bit field: the byte or word holding it (narrowed to one
    /// byte when the field fits in one), emitting any address computation.
    fn field_access(&mut self, e: &Expr) -> Option<Field> {
        if let ExprKind::Member(b, _, off, Some((bo, w))) = &e.kind {
            let (bo, w) = (*bo, *w);
            let unit = e.ty.size(&self.m).max(1);
            let (boff, ubytes, bit) = if (unit == 2 || unit == 4) && bo / 8 == (bo + w - 1) / 8 {
                (bo / 8, 1, bo % 8)
            } else {
                (0, unit, bo)
            };
            // a pointer in memory: into a register (to be written through)
            let preg = match ptr_disp(b) {
                Some((pb, d)) if self.field_store && !pb.ty.is_far_ptr(&self.m) && self.mem_operand(b).is_none() => {
                    self.mem_operand(pb).map(|pm| (pm, d))
                }
                _ => None,
            };
            let base = match self.mem_operand(b) {
                Some(m) => m,
                None if preg.is_some() => {
                    let (pm, d) = preg.unwrap();
                    let r = self.rt;
                    self.use_reg(r);
                    self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
                    Mem::Reg(r as u8, d)
                }
                None => {
                    let m = self.address_operand(b);
                    match m {
                        Mem::AtA => {
                            if *off + boff == 0 {
                                Mem::AtA
                            } else {
                                let r = self.to_reg();
                                Mem::Reg(r as u8, 0)
                            }
                        }
                        m => m,
                    }
                }
            };
            let mem = base.offset((*off + boff) as i32);
            return Some(Field { mem, bytes: ubytes, bo: bit, w, signed: e.ty.is_signed() });
        }
        None
    }

    fn shift_n(&mut self, ins: &str, n: u32) {
        if n == 0 {
            return;
        }
        if n <= 3 && !ins.ends_with('L') {
            for _ in 0..n {
                self.emit(ins, "A");
            }
        } else {
            self.emit("MOV", &format!("R0, #{}", n));
            self.emit(ins, "A, R0");
        }
    }

    /// A long in A and, or, xor a constant, word by word.
    fn long_bit_const(&mut self, op: BinOp, k: u32) {
        if op == BinOp::And {
            self.long_and_const(k);
            return;
        }
        let ins = if op == BinOp::Or { "ORW" } else { "XORW" };
        let (lo, hi) = (k & 0xffff, k >> 16);
        if lo != 0 {
            self.emit(ins, &format!("A, #{}", lo));
        }
        if hi != 0 {
            self.emit0("SWAPW");
            self.emit(ins, &format!("A, #{}", hi));
            self.emit0("SWAPW");
        }
    }

    /// A long in A masked by a constant, word by word.
    fn long_and_const(&mut self, k: u32) {
        let (lo, hi) = (k & 0xffff, k >> 16);
        if hi == 0 {
            // the low word masked, the high word cleared
            if lo <= 15 {
                self.emit("MOVN", &format!("A, #{}", lo));
                self.emit("ANDW", "A");
            } else if lo == 0xff {
                self.emit0("ZEXT");
            } else {
                self.emit("ANDW", &format!("A, #{}", lo));
            }
            self.emit0("ZEXTW");
            return;
        }
        if lo != 0xffff {
            self.emit("ANDW", &format!("A, #{}", lo));
        }
        if hi != 0xffff {
            self.emit0("SWAPW");
            self.emit("ANDW", &format!("A, #{}", hi));
            self.emit0("SWAPW");
        }
    }

    fn load_unit(&mut self, f: &Field) {
        let ty = Ty::base(match (f.bytes, f.signed) {
            (1, true) => Base::SChar,
            (1, false) => Base::UChar,
            (4, _) => Base::ULong,
            (_, true) => Base::Int,
            _ => Base::UInt,
        });
        self.read_mem(&f.mem, &ty);
    }

    fn load_bitfield(&mut self, e: &Expr) {
        // (only read: F2MC-16F, a far unit's address may stay in A)
        self.load_only = self.f16;
        let f = self.field_access(e);
        self.load_only = false;
        let f = match f {
            Some(f) => f,
            None => return,
        };
        self.field_value(&f, e);
    }

    /// The value of a bit-field whose unit is at f.
    fn field_value(&mut self, f: &Field, e: &Expr) {
        let f = f.clone();
        if f.w == 1 && matches!(f.mem, Mem::Sym(..)) {
            self.emit("MOVB", &format!("A, {}:{}", f.mem.fmt_pref(), f.bo));
            if f.signed {
                // a signed bit: 0 or -1 as it is, widened (not for a byte)
                if !std::mem::take(&mut self.bit_narrow) {
                    self.emit0("EXT");
                }
            } else {
                self.emit("NEG", "A");
            }
            return;
        }
        self.load_unit(&f);
        if f.bytes == 4 {
            // a long unit
            if f.bo == 0 {
                self.long_and_const(((1u64 << f.w) - 1) as u32);
            } else if f.bo + f.w == 32 {
                self.shift_n("LSRL", f.bo);
            } else {
                self.shift_n("LSLL", 32 - f.bo - f.w);
                self.shift_n("LSRL", 32 - f.w);
            }
            return;
        }
        let long = e.ty.size(&self.m) == 4 && !self.narrow_field;
        let bits = f.bytes * 8;
        if f.bo + f.w == bits {
            self.shift_n(if f.signed { "ASRW" } else { "LSRW" }, f.bo);
        } else if f.bo == 0 && !f.signed {
            let mask = (1i64 << f.w) - 1;
            self.and_const(mask, f.bytes);
        } else {
            self.shift_n("LSLW", 16 - f.bo - f.w);
            self.shift_n(if f.signed { "ASRW" } else { "LSRW" }, 16 - f.w);
        }
        if long {
            // a byte of a long field, as a long
            self.emit0("ZEXTW");
        }
    }

    fn and_const(&mut self, k: i64, bytes: u32) {
        if (0..=15).contains(&k) {
            self.emit("MOVN", &format!("A, #{}", k));
            self.emit("ANDW", "A");
        } else if bytes == 1 {
            self.emit("AND", &format!("A, #{}", k as u8));
        } else {
            self.emit("ANDW", &format!("A, #{}", k as i16));
        }
    }

    /// A field of a long unit: the other bits (in RL0), the value moved
    /// into place, the two or-ed.
    fn store_long_field(&mut self, l: &Expr, op: Option<BinOp>, r: &Expr, f: &Field) {
        let lt = Ty::base(Base::ULong);
        let fmask: u32 = if f.w >= 32 { u32::MAX } else { (1u32 << f.w) - 1 };
        let mask: u32 = fmask << f.bo;
        let inv = !mask;
        self.load_mem(&f.mem, &lt);
        self.long_and_const(inv);
        if op.is_none() {
            if let Some(k) = const_of(r) {
                let v = (k as u32 & fmask) << f.bo;
                if v != 0 {
                    self.long_bit_const(BinOp::Or, v);
                }
                self.store_mem(&f.mem, &lt);
                return;
            }
        }
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        let saved = self.rt;
        self.rt = 4;
        match op {
            None => self.ev(r),
            Some(bop) => {
                let tmp = Expr {
                    kind: ExprKind::Bin(bop, Box::new(l.clone()), Box::new(r.clone())),
                    ty: lt.clone(),
                    line: l.line,
                };
                self.ev(&tmp);
            }
        }
        self.rt = saved;
        if f.bo == 0 {
            self.long_and_const(fmask);
        } else {
            self.shift_n("LSLL", 32 - f.w);
            self.shift_n("LSRL", 32 - f.w - f.bo);
        }
        self.emit("ORL", "A, RL0");
        self.store_mem(&f.mem, &lt);
    }

    fn store_bitfield(&mut self, l: &Expr, op: Option<BinOp>, r: &Expr) {
        let save = std::mem::replace(&mut self.in_bf_store, true);
        self.store_bitfield_in(l, op, r);
        self.in_bf_store = save;
    }

    fn store_bitfield_in(&mut self, l: &Expr, op: Option<BinOp>, r: &Expr) {
        let used1 = self.f.as_ref().map_or(false, |f| f.used[1]);
        self.field_store = true;
        let f = self.field_access(l);
        self.field_store = false;
        let mut f = match f {
            Some(f) => f,
            None => return,
        };
        // far data: a field cleared or filled through a far pointer: the
        // pointer's bank in ADB, the operation on ADB:@RW0
        if let (Mem::RegL(0, d), None, Some(k), true) = (&f.mem, op, const_of(r), self.m.far_data && !self.f16) {
            let v = k & ((1i64 << f.w) - 1);
            if (v == 0 || v == (1i64 << f.w) - 1) && f.bytes <= 2 && matches!(self.out.last(), Some(Line::Ins(o, a)) if o == "MOVL" && a == "RL0, A") {
                let d = *d;
                self.out.pop();
                self.emit("MOVW", "RW0, A");
                self.emit0("SWAPW");
                self.emit("MOV", "ADB, A");
                if let Some(fr) = self.f.as_mut() {
                    fr.used[1] = used1;
                }
                f.mem = Mem::Adb(0, d);
            }
        }
        if f.bytes == 4 {
            self.store_long_field(l, op, r, &f);
            return;
        }
        let bits = f.bytes * 8;
        let mask: i64 = ((1i64 << f.w) - 1) << f.bo;
        let inv: i64 = !mask & ((1i64 << bits) - 1);
        let (b, w) = if f.bytes == 1 { ("", "") } else { ("W", "W") };
        let _ = w;
        let fmt_k = |k: i64| -> String {
            if f.bytes == 1 { format!("{}", k as u8) } else { format!("{}", k as i16) }
        };
        if op.is_none() {
            if let Some(k) = const_of(r) {
                let v = k & ((1i64 << f.w) - 1);
                if f.w == 1 && matches!(f.mem, Mem::Sym(..)) {
                    self.emit(if v != 0 { "SETB" } else { "CLRB" }, &format!("{}:{}", f.mem.fmt_pref(), f.bo));
                    return;
                }
                if v == 0 {
                    self.load_const(inv, 2, false);
                    self.emit(&format!("AND{}", b), &format!("{}, A", f.mem.fmt()));
                    return;
                }
                if v == (1i64 << f.w) - 1 {
                    self.load_const(mask, 2, false);
                    self.emit(&format!("OR{}", b), &format!("{}, A", f.mem.fmt()));
                    return;
                }
                self.load_unit(&f);
                self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                let sv = v << f.bo;
                if (0..=15).contains(&sv) {
                    self.emit("MOVN", &format!("A, #{}", sv));
                    self.emit("ORW", "A");
                } else {
                    self.emit("ORW", &format!("A, #{}", sv as u16 as i16));
                }
                self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                return;
            }
            if f.w == 1 && matches!(f.mem, Mem::Sym(..)) {
                // a middle bit of another field: masked in place
                if let ExprKind::Member(rb, _, _, Some((rbo, 1))) = &strip_casts(r).kind {
                    let unit = strip_casts(r).ty.size(&self.m);
                    let (bit, bytes) = if unit == 2 { (rbo % 8, 1) } else { (*rbo, unit) };
                    let direct = matches!(self.mem_operand(rb), Some(Mem::Sym(..)));
                    if !direct && bytes == 1 && bit > 0 && bit < 7 && !self.m.far_data {
                        self.load_only = self.f16;
                        let rf = self.field_access(strip_casts(r)).unwrap();
                        self.load_only = false;
                        self.load_unit(&rf);
                        self.emit("AND", &format!("A, #{}", 1 << rf.bo));
                        self.emit("MOVB", &format!("{}:{}, A", f.mem.fmt_pref(), f.bo));
                        return;
                    }
                }
                // a byte in memory into a byte field: read as it is
                let sr = strip_casts(r);
                if matches!(sr.kind, ExprKind::Member(_, _, _, Some(_))) && sr.ty.is_signed() && !l.ty.is_signed() {
                    // a signed field: widened, then converted to a byte field's type
                    self.ev(sr);
                    if l.ty.size(&self.m) == 1 {
                        self.emit0("ZEXT");
                    }
                    self.emit("AND", "A, #1");
                    self.emit("MOVB", &format!("{}:{}, A", f.mem.fmt_pref(), f.bo));
                    return;
                }
                // (a conditional's word temporary: read as a byte)
                if std::env::var("NOCQBFW").is_err() && l.ty.size(&self.m) == 1 && matches!(&sr.kind, ExprKind::Var(v) if crate::opt::LVB.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v)))) {
                    if let Some(m) = self.mem_operand(sr) {
                        if let Mem::Rv(_) = m {
                            self.load_mem(&m, &sr.ty);
                            self.emit0("ZEXT");
                        } else {
                            self.load_mem(&m, &Ty::base(Base::UChar));
                        }
                        self.emit("AND", "A, #1");
                        self.emit("MOVB", &format!("{}:{}, A", f.mem.fmt_pref(), f.bo));
                        return;
                    }
                }
                match self.mem_operand(sr).filter(|_| sr.ty.size(&self.m) == 1 && l.ty.size(&self.m) == 1 && !matches!(sr.kind, ExprKind::Member(_, _, _, Some(_)))) {
                    Some(m) => {
                        self.load_mem(&m, &Ty::base(Base::UChar));
                        if matches!(m, Mem::Rv(_)) && std::env::var("NOCQBF").is_err() {
                            self.emit0("ZEXT");
                        }
                    }
                    None => self.ev_narrow(r, &l.ty),
                }
                self.emit("AND", "A, #1");
                self.emit("MOVB", &format!("{}:{}, A", f.mem.fmt_pref(), f.bo));
                return;
            }
        }
        let pre = match (&op, &strip_casts(r).kind) {
            (None, ExprKind::Cond(..)) => Some(self.cond_to_temp(strip_casts(r))),
            _ => None,
        };
        // a far element indexed by a power of two: a plain index takes the
        // usual order; a computed one is kept (unscaled) in RL0
        let far_pow2 = match (op, &pre, far_indexed(strip_casts(r), &self.m)) {
            (None, None, Some((sym, idx, d))) => match &strip_casts(idx).kind {
                ExprKind::Bin(BinOp::Mul, x, c) if matches!(const_of(c), Some(k) if k > 0 && k & (k - 1) == 0) && strip_casts(idx).ty.size(&self.m) == 4 => {
                    Some((sym, x.as_ref(), const_of(c).unwrap().trailing_zeros(), d, self.is_simple(strip_casts(x))))
                }
                _ => None,
            },
            _ => None,
        };
        if let Some((sym, x, sh, d, simple)) = far_pow2.clone() {
            if !simple {
                self.ev(x);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.load_unit(&f);
                self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                // RW4 is R0's word: the other bits in RW5 (F2MC-16F: no
                // R0 for the shift)
                let k = if self.f16 { 4 } else { 5 };
                self.use_reg(k);
                self.emit("MOVW", &format!("RW{}, A", k));
                self.emit("MOVL", "A, RL0");
                self.emit("MOV", &format!("R0, #{}", sh));
                self.emit("LSLL", "A, R0");
                self.emit("ADDL", &format!("A, #{}", sym));
                let rty = strip_casts(r).ty.clone();
                let lt = if l.ty.size(&self.m) == 1 && rty.size(&self.m) == 2 { l.ty.clone() } else { rty };
                let narrowed = lt.size(&self.m) == 1 && !lt.is_signed();
                self.far_read(d, &lt);
                self.field_insert(&f, is_ubyte_load(strip_casts(r)) || narrowed);
                self.emit("ORW", &format!("A, RW{}", k));
                self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                return;
            }
        }
        // (an index that is a register variable widened: the usual order)
        let rvix = std::env::var("NOFRVIX").is_err() && matches!(far_indexed(strip_casts(r), &self.m), Some((_, idx, _)) if matches!(&idx.kind, ExprKind::Cast(x, _) if matches!(self.mem_operand(strip_casts(x)), Some(Mem::Rv(_)))));
        if let (None, None, Some((sym, idx, d)), None, false) = (op, &pre, far_indexed(strip_casts(r), &self.m), far_pow2, rvix) {
            // a far element with a computed index: the index first (RL0),
            // the cleared unit in RW4
            if let ExprKind::Bin(BinOp::Add, e1, i2) = &strip_casts(idx).kind {
                if idx.ty.size(&self.m) == 4 {
                    // two index parts in RL0 and RL2, the unit in RW7
                    let helper = |x: &Expr| matches!(strip_casts(x).kind, ExprKind::Bin(BinOp::Mul, _, ref q) if !matches!(const_of(q), Some(c) if c > 0 && c & (c - 1) == 0));
                    let (p1, p2) = if helper(e1) { (e1, i2) } else { (i2, e1) };
                    // (RW0 or RW1 holding a variable: the parts in RL2 and
                    // RL3, the unit in RW2, read through RL2)
                    let held01 = self.level() >= 1 && std::env::var("NOFBF2").is_err() && self.reg_vars.values().any(|r| *r <= 1);
                    if held01 && !self.reg_vars.values().any(|r| *r == 2) && self.is_simple(strip_casts(p2)) && !calls_helper(p2) {
                        self.ev(p1);
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        let tm = self.taken_mask;
                        self.taken_mask |= 0x30;
                        self.ev(p2);
                        self.use_reg(6);
                        self.use_reg(7);
                        self.emit("MOVL", "RL3, A");
                        self.load_unit(&f);
                        self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                        self.use_reg(2);
                        self.emit("MOVW", "RW2, A");
                        self.taken_mask = tm;
                        self.emit("MOVL", "A, RL2");
                        self.emit("ADDL", "A, RL3");
                        self.emit("ADDL", &format!("A, #{}", sym));
                        let rty = strip_casts(r).ty.clone();
                        self.emit("MOVL", "RL2, A");
                        self.load_mem(&Mem::RegL(2, d), &rty);
                        self.field_insert(&f, is_ubyte_load(strip_casts(r)));
                        self.emit("ORW", "A, RW2");
                        self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                        return;
                    }
                    // (RW2 too: the first part and the unit in the frame)
                    if held01 && std::env::var("NOFBF3").is_err() && self.is_simple(strip_casts(p2)) && !calls_helper(p2) {
                        let (ws, ls) = {
                            let fr = self.f.as_mut().unwrap();
                            if fr.fbf_slot.is_none() {
                                fr.fbf_slot = Some((-(fr.frame + 2), -(fr.frame + 6)));
                                fr.frame += 6;
                            }
                            fr.fbf_slot.unwrap()
                        };
                        self.ev(p1);
                        self.emit("MOVL", &format!("@RW3+{}, A", ls));
                        self.ev(p2);
                        self.use_reg(6);
                        self.use_reg(7);
                        self.emit("MOVL", "RL3, A");
                        self.load_unit(&f);
                        self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                        self.emit("MOVW", &format!("@RW3+{}, A", ws));
                        self.emit("MOVL", &format!("A, @RW3+{}", ls));
                        self.emit("ADDL", "A, RL3");
                        self.emit("ADDL", &format!("A, #{}", sym));
                        let rty = strip_casts(r).ty.clone();
                        self.use_reg(4);
                        self.use_reg(5);
                        self.emit("MOVL", "RL2, A");
                        self.load_mem(&Mem::RegL(2, d), &rty);
                        self.field_insert(&f, is_ubyte_load(strip_casts(r)));
                        self.emit("ORW", &format!("A, @RW3+{}", ws));
                        self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                        return;
                    }
                    self.ev(p1);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.rt = 4;
                    self.ev(p2);
                    self.rt = 0;
                    self.emit("MOVL", "RL2, A");
                    self.load_unit(&f);
                    self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                    self.use_reg(7);
                    self.emit("MOVW", "RW7, A");
                    self.emit("MOVL", "A, RL0");
                    self.emit("ADDL", "A, RL2");
                    self.emit("ADDL", &format!("A, #{}", sym));
                    let rty = strip_casts(r).ty.clone();
                    self.far_read(d, &rty);
                    self.field_insert(&f, is_ubyte_load(strip_casts(r)));
                    self.emit("ORW", "A, RW7");
                    self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                    return;
                }
            }
            // (the index set into a long register variable: read from it)
            let kept = match &strip_casts(idx).kind {
                ExprKind::Assign(None, v, _) if std::env::var("NOLROW1").is_err() => match self.mem_operand(strip_casts(v)) {
                    Some(m @ Mem::RvL(_)) => Some(m.fmt()),
                    _ => None,
                },
                _ => None,
            };
            // (RW0 or RW1 holding a variable: the unit first, then the index)
            if kept.is_none() && self.level() >= 1 && std::env::var("NOFBF3").is_err() && self.reg_vars.values().any(|r| *r <= 1) && self.is_simple(strip_casts(idx)) && !calls_helper(idx) {
                self.load_unit(&f);
                self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                self.use_reg(4);
                self.emit("MOVW", "RW4, A");
                let tm = self.taken_mask;
                self.taken_mask |= 0x10;
                self.ev(idx);
                self.taken_mask = tm;
                self.emit("ADDL", &format!("A, #{}", sym));
                let rty = strip_casts(r).ty.clone();
                self.far_read(d, &rty);
                self.field_insert(&f, is_ubyte_load(strip_casts(r)));
                self.emit("ORW", "A, RW4");
                self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                return;
            }
            self.ev(idx);
            if kept.is_none() {
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
            }
            self.load_unit(&f);
            self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
            self.use_reg(4);
            self.emit("MOVW", "RW4, A");
            self.emit("MOVL", &format!("A, #{}", sym));
            self.emit("ADDL", &format!("A, {}", kept.as_deref().unwrap_or("RL0")));
            let rty = strip_casts(r).ty.clone();
            self.far_read(d, &rty);
            self.field_insert(&f, is_ubyte_load(strip_casts(r)));
            self.emit("ORW", "A, RW4");
            self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
            return;
        }
        if op.is_none() && pre.is_none() && self.rt == 0 && calls_helper(r) && !matches!(strip_casts(r).kind, ExprKind::Call(..)) {
            // a value that calls a helper: that part first (RL0), then the
            // other bits (RW4, or RW5 when R0 is needed), then the rest
            let r0 = strip_casts(r);
            let (h, rest): (&Expr, Option<(BinOp, &Expr)>) = match &r0.kind {
                ExprKind::Bin(o @ (BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor), x, y)
                    if calls_helper(y) && !calls_helper(x) && y.ty.size(&self.m) == 4 => (y.as_ref(), Some((*o, x.as_ref()))),
                _ => (r0, None),
            };
            if h.ty.size(&self.m) == 2 && rest.is_none() && matches!(h.kind, ExprKind::Bin(..)) {
                // a word: the value in RW0, the other bits in RW1
                self.ev(h);
                self.use_reg(0);
                self.emit("MOVW", "RW0, A");
                self.load_unit(&f);
                self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                self.use_reg(1);
                self.emit("MOVW", "RW1, A");
                self.emit("MOVW", "A, RW0");
                if f.bytes == 1 {
                    self.emit0(if f.signed { "EXT" } else { "ZEXT" });
                }
                self.field_insert(&f, false);
                self.emit("ORW", "A, RW1");
                self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                return;
            }
            if h.ty.size(&self.m) == 4 && matches!(h.kind, ExprKind::Bin(..)) {
                self.ev(h);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.load_unit(&f);
                self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
                let rs = 16 - f.w - f.bo;
                let needs_r0 = f.bo != 0 && (16 - f.w > 3 || rs != 8 && rs > 3)
                    || rest.map_or(false, |(_, x)| {
                        let mut u = false;
                        crate::ast::walk_expr(x, &mut |e| {
                            if let ExprKind::Member(_, _, _, Some((bo, _))) = &e.kind {
                                u |= *bo > 3;
                            }
                        });
                        u
                    });
                // (F2MC-16F: shift counts as immediates, no R0)
                let ob = if needs_r0 && !self.f16 { 5 } else { 4 };
                self.use_reg(ob);
                self.emit("MOVW", &format!("RW{}, A", ob));
                self.rt = 6;
                // (RW4 left free for a shift count)
                let fm = self.free_mask;
                if ob == 5 {
                    self.free_mask |= 1 << 4;
                }
                match rest {
                    None => self.emit("MOVW", "A, RW0"),
                    Some((o, x)) => {
                        self.ev(x);
                        let ins = match o {
                            BinOp::Add => "ADDL",
                            BinOp::Sub => "SUBL",
                            BinOp::And => "ANDL",
                            BinOp::Or => "ORL",
                            _ => "XORL",
                        };
                        self.emit(ins, "A, RL0");
                    }
                }
                self.rt = 0;
                self.free_mask = fm;
                if f.bytes == 1 {
                    self.emit0(if f.signed { "EXT" } else { "ZEXT" });
                }
                self.field_insert(&f, false);
                self.emit("ORW", &format!("A, RW{}", ob));
                self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
                return;
            }
        }
        if matches!(op, Some(BinOp::Or | BinOp::Xor)) && const_of(r) == Some(0) && f.bytes == 1 {
            // f |= 0: the field's own value first, then the other bits
            self.field_value(&f, l);
            let r0 = self.to_reg();
            self.bump(1);
            self.load_unit(&f);
            self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
            let r1 = self.to_reg();
            self.unbump(1);
            self.emit("MOVW", &format!("A, RW{}", r0));
            self.emit0(if f.signed { "EXT" } else { "ZEXT" });
            self.field_insert(&f, false);
            self.emit("ORW", &format!("A, RW{}", r1));
            self.store_mem(&f.mem, &Ty::base(Base::UChar));
            return;
        }
        self.load_unit(&f);
        self.emit(&format!("AND{}", b), &format!("A, #{}", fmt_k(inv)));
        // the other bits kept in the next free register (optimized, a
        // function calling nothing: RW4, unless R0's shift needs it)
        let rs = 16i32 - f.w as i32 - f.bo as i32;
        let needs_r0 = f.bo != 0 && (16 - f.w > 3 || rs != 8 && rs > 3);
        let ob = match f.mem {
            Mem::Reg(r, _) => next_reg(r as usize),
            _ if self.level() >= 1 && self.fn_leaf && self.rt == 0 && !needs_r0 && self.reg_vars.is_empty() && std::env::var("NOBFLEAF").is_err() => 4,
            _ => self.rt,
        };
        self.use_reg(ob);
        if ob == 4 && !matches!(f.mem, Mem::Reg(..)) {
            self.out.push(Line::Dbg("\u{0}bf4".into()));
        }
        self.emit("MOVW", &format!("RW{}, A", ob));
        // f = f +/- k (or f +=/-= k) on an unsigned byte field: a byte add
        let step = match (op, &strip_casts(r).kind) {
            (Some(o @ (BinOp::Add | BinOp::Sub)), _) => const_of(r).map(|k| (o, k)),
            (None, ExprKind::Bin(o @ (BinOp::Add | BinOp::Sub), a, b)) if same_lvalue(strip_casts(a), l) || is_fd(a) => const_of(b).map(|k| (*o, k)),
            _ => None,
        };
        // (the field's value the test read, kept)
        let fd = match &strip_casts(r).kind {
            ExprKind::Bin(_, a, _) if op.is_none() && is_fd(a) => Some((**a).clone()),
            _ => None,
        };
        let step = step.filter(|(_, k)| (0..=15).contains(k) && l.ty.size(&self.m) == 1 && !l.ty.is_signed());
        // RW0 holds the other bits meanwhile
        let rt_saved = self.rt;
        self.rt = self.rt.max(ob + 1);
        match op {
            _ if step.is_some() => {
                let (o, k) = step.unwrap();
                if let Some(t) = &fd {
                    self.ev(t);
                } else if matches!(f.mem, Mem::Reg(..)) {
                    // the unit already reached through the register
                    self.field_value(&f, l);
                } else {
                    self.load_bitfield(l);
                }
                self.emit(if o == BinOp::Add { "ADD" } else { "SUB" }, &format!("A, #{}", k));
            }
            None if pre.is_some() => {
                let t = pre.unwrap();
                self.load_mem(&t, &l.ty);
            }
            None => {
                let saved = self.narrow_loads;
                self.narrow_loads = l.ty.size(&self.m) == 1;
                self.ev_narrow(r, &l.ty);
                self.narrow_loads = saved;
                // (a byte kept in a register: its upper byte cleared)
                let x = strip_casts(r);
                if let ExprKind::Var(v) = &x.kind {
                    let lv = v.borrow().name.as_ref() == ".lv" || std::env::var("BFRVZALL").is_ok();
                    if lv && x.ty.size(&self.m) == 1 && !x.ty.is_signed() && matches!(self.mem_operand(x), Some(Mem::Rv(_))) && std::env::var("NOBFRVZ").is_err() {
                        self.emit0("ZEXT");
                    }
                }
            }
            Some(bop) => {
                let tmp = Expr {
                    kind: ExprKind::Bin(bop, Box::new(l.clone()), Box::new(r.clone())),
                    ty: l.ty.unqual(),
                    line: l.line,
                };
                self.ev(&tmp);
                // the int result narrowed to the field's byte
                if f.bytes == 1 && matches!(bop, BinOp::And | BinOp::Or | BinOp::Xor) {
                    self.emit0(if f.signed { "EXT" } else { "ZEXT" });
                }
            }
        }
        self.rt = rt_saved;
        // a byte load (a signed one read unsigned for an unsigned byte field)
        let byte_load = op.is_none()
            && (is_ubyte_load(strip_casts(r))
                || l.ty.size(&self.m) == 1 && !l.ty.is_signed() && strip_casts(r).ty.size(&self.m) == 1 && narrow_source(strip_casts(r))
                || l.ty.size(&self.m) == 1 && !l.ty.is_signed() && strip_casts(r).ty.size(&self.m) == 2 && matches!(strip_casts(r).kind, ExprKind::Var(_) | ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)));
        // (optimized: a local kept in a register is loaded as a word)
        let rv_src = {
            let x = strip_casts(r);
            matches!(x.kind, ExprKind::Var(_)) && std::env::var("NOBFRV").is_err() && matches!(self.mem_operand(x), Some(Mem::Rv(_)))
        };
        // (a conditional's word temporary in a register: as a byte)
        if std::env::var("NOCQBFW").is_err() && rv_src && l.ty.size(&self.m) == 1 && matches!(&strip_casts(r).kind, ExprKind::Var(v) if crate::opt::LVB.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v)))) && !matches!(self.out.last(), Some(Line::Ins(o, _)) if o == "ZEXT") {
            self.emit0("ZEXT");
        }
        self.field_insert(&f, byte_load && !rv_src);
        self.emit("ORW", &format!("A, RW{}", ob));
        self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
    }

    /// Moves the value in A to the field's position, other bits clear.
    fn field_insert(&mut self, f: &Field, byte_load: bool) {
        let rs = 16 - f.w - f.bo;
        if f.bo == 0 {
            let k = (1i64 << f.w) - 1;
            if (0..=15).contains(&k) {
                self.emit("MOVN", &format!("A, #{}", k));
                self.emit("ANDW", "A");
            } else if byte_load {
                self.emit("AND", &format!("A, #{}", k));
            } else {
                self.emit("ANDW", &format!("A, #{}", k));
            }
        } else if rs == 8 {
            self.shift_n("LSLW", 16 - f.w);
            self.emit0("SWAP");
            self.emit0("ZEXT");
        } else {
            self.shift_n("LSLW", 16 - f.w);
            self.shift_n("LSRW", rs);
        }
    }

    /// Evaluates `r` converted to the (narrower) type `to`, materialising
    /// the narrowing (ZEXT/EXT) when the value is computed.
    fn ev_narrow(&mut self, r: &Expr, to: &Ty) {
        if let ExprKind::Cast(x, false) = &r.kind {
            if r.ty.size(&self.m) == 1 && x.ty.size(&self.m) >= 2 {
                // stored to a byte: the cast changes nothing
                let imp = Expr { kind: ExprKind::Cast(x.clone(), true), ty: r.ty.clone(), line: r.line };
                self.ev_narrow(&imp, to);
                return;
            }
        }
        if let ExprKind::Cond(..) = &strip_casts(r).kind {
            let t = self.cond_to_temp(strip_casts(r));
            self.load_mem(&t, to);
            return;
        }
        let r0 = r;
        let mut r = r;
        while let ExprKind::Cast(x, _) = &r.kind {
            if r.ty.size(&self.m) != 1 {
                break;
            }
            r = x.as_ref();
        }
        let rs = r.ty.size(&self.m);
        let field_value = matches!(&r.kind, ExprKind::Assign(_, l, _) if matches!(l.kind, ExprKind::Member(_, _, _, Some(_))));
        let ext = to.size(&self.m) == 1 && (rs >= 2 || field_value) && !is_load(r) && !(self.narrow_loads && (narrow_source(r) && !r.ty.is_far_ptr(&self.m) || byte_step(r).is_some() && !to.is_signed()));
        let ext_op = if to.is_signed() { "EXT" } else { "ZEXT" };
        // (a value put in a variable's place: narrowed at its own statement)
        if ext && r0.line & crate::opt::SUBST_MARK != 0 && r0.line != crate::opt::SUNK && self.level() >= 1 && std::env::var("NONXBL").is_err() {
            let all = if std::env::var("NOBLALL").is_err() { crate::opt::COPY_LINES.with(|m| m.borrow().get(&(r0.line & !crate::opt::SUBST_MARK)).copied()) } else { None };
            let save = std::mem::replace(&mut self.before_all, all);
            self.before_line(|g| {
                g.ev_in(r0);
                g.emit0(ext_op);
            });
            self.before_all = save;
            return;
        }
        self.ev(r0);
        if ext {
            self.emit0(ext_op);
        }
    }

    /// `*p;` of a struct: copied into its frame temporary.
    fn struct_discard(&mut self, e: &Expr) {
        let f = self.f.as_mut().unwrap();
        let o = f.stemp_offs[f.stemp_next];
        f.stemp_next += 1;
        let sz = e.ty.size(&self.m);
        // far data: by MEMCPYFF (the size, the source, the temporary)
        if self.m.far_data && std::env::var("NOFARDISCARD").is_err() {
            let n0 = self.out.len();
            self.address_of(e);
            let n = self.out.len();
            if n > n0 && matches!(&self.out[n - 1], Line::Ins(o, a) if o == "MOVL" && a.starts_with("A, RL")) {
                let reload = self.out.pop().unwrap();
                self.load_const(sz as i64, 2, false);
                self.emit("PUSHW", "A");
                self.out.push(reload);
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
                self.emit("MOV", "A, USB");
                self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
                self.helper("MEMCPYFF");
                self.emit("CALLP", "MEMCPYFF");
                self.emit("ADDSP", "#10");
                return;
            }
            self.out.truncate(n0);
        }
        let one_load = match &e.kind {
            ExprKind::Deref(p) => self.mem_operand(strip_casts(p)).is_some() || self.const_address(p).is_some(),
            _ => self.const_object_parts(e).is_some() || self.in_frame(e),
        };
        if one_load {
            self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
            self.address_of(e);
        } else {
            let postinc = matches!(&e.kind, ExprKind::Deref(p) if matches!(&p.kind, ExprKind::IncDec(_, false, x) if self.mem_operand(x).is_some() && !x.ty.is_far_ptr(&self.m)));
            let reg = if postinc {
                match self.address_operand(e) {
                    Mem::Reg(r, _) => r as usize,
                    _ => unreachable!(),
                }
            } else {
                self.address_of(e);
                self.to_reg()
            };
            self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
            self.emit("MOVW", &format!("A, RW{}", reg));
        }
        self.use_reg(0);
        self.rw0_count();
        self.emit("MOVW", &format!("RW0, #{}", sz));
        let sr = if self.in_frame(e) && !is_param(e) { "SPB" } else { "DTB" };
        self.emit("MOVSI", &format!("DTB, {}", sr));
    }

    /// The object is reached through a far address (a local is, when data
    /// is far by the model: its address is in the user stack's bank).
    fn obj_far(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if vb.global || vb.storage == Storage::Static {
                    space_of(&vb.ty) == Space::Far
                } else {
                    self.m.far_data
                }
            }
            ExprKind::Deref(p) => p.ty.is_far_ptr(&self.m),
            ExprKind::Member(b, ..) | ExprKind::Cast(b, _) => self.obj_far(b),
            _ => self.m.far_data,
        }
    }

    /// Two far byte elements with computed indices: both indices first
    /// (RL0, RL2), then each made its address (the first also kept in RL3
    /// for `copy`).
    /// The frame temporary at index k.
    fn temp_at(&self, k: usize) -> Mem {
        let f = self.f.as_ref().unwrap();
        let off: u32 = f.temp_sizes.get(k..).map(|x| x.iter().sum()).unwrap_or(3);
        Mem::Frame(-(off.max(2) as i32))
    }

    /// An address sum's operands, added in the original's order.
    fn add_ops(&mut self, ops: &[String]) {
        for (i, o) in ops.iter().enumerate() {
            self.emit(if i == 0 { "MOVL" } else { "ADDL" }, &format!("A, {}", o));
        }
    }

    fn far_copy_want(&mut self, d: &(CopyAddr, i32), s: &(CopyAddr, i32), ty: &Ty) -> bool {
        let (CopyAddr::A { sym: ds, row: dr, y: dy, sym_first: df }, CopyAddr::A { sym: ss, row: sr, y: sy, sym_first: sf }) = (&d.0, &s.0) else { return false };
        let (fb, nt) = self.f.as_ref().unwrap().copy_temps;
        let wt = self.f.as_ref().unwrap().copy_wtemp;
        if nt < 1 || wt == 0 || ty.size(&self.m) > 2 {
            return false;
        }
        let t0 = Mem::Frame(-(fb + 4 * nt as i32));
        let tw = Mem::Frame(wt);
        let (Some(dsn), Some(ssn)) = (self.sym_address(ds).map(|x| format!("#{}", x)), self.sym_address(ss).map(|x| format!("#{}", x))) else { return false };
        let tm = self.taken_mask;
        self.ev(dr);
        self.emit("MOVL", &format!("{}, A", t0.fmt()));
        self.ev(dy);
        self.use_reg(6);
        self.use_reg(7);
        self.emit("MOVL", "RL3, A");
        self.taken_mask |= 0xc0;
        self.ev(sr);
        self.use_reg(4);
        self.use_reg(5);
        self.emit("MOVL", "RL2, A");
        self.taken_mask |= 0x30;
        self.ev(sy);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        self.taken_mask = tm | 0xc0;
        let sops = if *sf { vec![ssn, "RL2".into(), "RL0".into()] } else { vec!["RL2".into(), "RL0".into(), ssn] };
        self.add_ops(&sops);
        self.emit("MOVL", "RL0, A");
        self.load_mem(&Mem::RegL(0, s.1), ty);
        self.emit("MOVW", &format!("{}, A", tw.fmt()));
        self.taken_mask = tm;
        let dops = if *df { vec![dsn, t0.fmt(), "RL3".into()] } else { vec![t0.fmt(), "RL3".into(), dsn] };
        self.add_ops(&dops);
        self.emit("MOVL", "RL0, A");
        self.emit("MOVW", &format!("A, {}", tw.fmt()));
        self.use_reg(4);
        self.emit("MOVW", "RW4, A");
        self.store_mem(&Mem::RegL(0, d.1), ty);
        self.emit("MOVW", "A, RW4");
        true
    }

    fn far_copy_emit(&mut self, d: &(CopyAddr, i32), s: &(CopyAddr, i32), ty: &Ty) -> bool {
        let n = match (&d.0, &s.0) {
            (CopyAddr::C { .. }, _) | (CopyAddr::D { .. }, _) => 0,
            (CopyAddr::B { .. }, CopyAddr::B { .. }) => 3,
            (CopyAddr::A { .. }, CopyAddr::A { .. }) => 2,
            _ => return false,
        };
        let (fb, nt) = self.f.as_ref().unwrap().copy_temps;
        if n > nt {
            return false;
        }
        let t: Vec<Mem> = (0..n).map(|i| Mem::Frame(-(fb + 4 * (nt - i) as i32))).collect();
        let sym = |g: &mut Self, e: &Expr| g.sym_address(e).map(|x| format!("#{}", x));
        let tm = self.taken_mask;
        match (&d.0, &s.0) {
            // (a long from a row's: the index (RL0), the row (RL3), the
            // destination's address (RL0), the row's symbol, the column;
            // the source through ADB:@RW4, the bank set again from RW1)
            (CopyAddr::D { sym: ds, y: dy, sh: dsh }, CopyAddr::A { sym: ss, row: sr, y: sy, sym_first: true }) => {
                let (Some(dsn), Some(ssn)) = (sym(self, ds), sym(self, ss)) else { return false };
                if !(-128..=127).contains(&s.1) || d.1 != 0 {
                    return false;
                }
                self.ev(dy);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.taken_mask |= 0x03;
                self.ev(sr);
                self.use_reg(6);
                self.use_reg(7);
                self.emit("MOVL", "RL3, A");
                self.taken_mask = tm;
                self.emit("MOVL", "A, RL0");
                self.shift_n("LSLL", *dsh);
                self.emit("ADDL", &format!("A, {}", dsn));
                self.emit("MOVL", "RL0, A");
                self.add_ops(&[ssn, "RL3".into()]);
                self.emit("MOVL", "RL3, A");
                self.taken_mask |= 0x03 | 0xc0;
                self.ev(sy);
                self.taken_mask = tm;
                self.emit("ADDL", "A, RL3");
                self.use_reg(4);
                self.use_reg(5);
                self.emit("MOVW", "RW4, A");
                self.emit0("SWAPW");
                self.emit("MOV", "ADB, A");
                self.load_mem(&Mem::Adb(4, s.1), ty);
                self.emit("MOVL", "RL2, A");
                self.emit("MOVW", "A, RW1");
                self.emit("MOV", "ADB, A");
                self.emit("MOVL", "A, RL2");
                self.store_mem(&Mem::Adb(0, 0), ty);
            }
            // (an element from a row's: the index (RL0), the row (RL2),
            // both symbols added, then the column)
            (CopyAddr::C { sym: ds, y: dy }, CopyAddr::A { sym: ss, row: sr, y: sy, sym_first: true }) => {
                let (Some(dsn), Some(ssn)) = (sym(self, ds), sym(self, ss)) else { return false };
                self.ev(dy);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.taken_mask |= 0x03;
                self.ev(sr);
                self.use_reg(4);
                self.use_reg(5);
                self.emit("MOVL", "RL2, A");
                let shifted = needs_r0(sy) || matches!(&strip_casts(sy).kind, ExprKind::Bin(BinOp::Mul, ..));
                if !shifted {
                    // (an unshifted column kept first, in RL3)
                    self.taken_mask |= 0x30;
                    self.ev(sy);
                    self.use_reg(6);
                    self.use_reg(7);
                    self.emit("MOVL", "RL3, A");
                }
                self.taken_mask = tm;
                self.add_ops(&[dsn, "RL0".into()]);
                self.emit("MOVL", "RL0, A");
                if shifted {
                    self.add_ops(&[ssn, "RL2".into()]);
                    self.use_reg(6);
                    self.use_reg(7);
                    self.emit("MOVL", "RL3, A");
                    self.taken_mask |= 0x03 | 0xc0;
                    self.ev(sy);
                    self.taken_mask = tm;
                    self.emit("ADDL", "A, RL3");
                } else {
                    self.add_ops(&[ssn, "RL2".into(), "RL3".into()]);
                }
                self.emit("MOVL", "RL2, A");
                self.load_mem(&Mem::RegL(2, s.1), ty);
                self.store_mem(&Mem::RegL(0, d.1), ty);
            }
            (CopyAddr::C { sym: ds, y: dy }, CopyAddr::C { sym: ss, y: sy }) => {
                let (Some(dsn), Some(ssn)) = (sym(self, ds), sym(self, ss)) else { return false };
                self.ev(dy);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.taken_mask |= 0x03;
                self.ev(sy);
                self.use_reg(4);
                self.use_reg(5);
                self.emit("MOVL", "RL2, A");
                self.taken_mask = tm;
                self.add_ops(&[dsn, "RL0".into()]);
                self.emit("MOVL", "RL0, A");
                self.add_ops(&[ssn, "RL2".into()]);
                self.emit("MOVL", "RL2, A");
                self.load_mem(&Mem::RegL(2, s.1), ty);
                self.store_mem(&Mem::RegL(0, d.1), ty);
            }
            (CopyAddr::A { sym: ds, row: dr, y: dy, sym_first: df }, CopyAddr::A { sym: ss, row: sr, y: sy, sym_first: sf }) => {
                let (Some(dsn), Some(ssn)) = (sym(self, ds), sym(self, ss)) else { return false };
                self.ev(dr);
                self.emit("MOVL", &format!("{}, A", t[0].fmt()));
                self.ev(dy);
                self.use_reg(6);
                self.use_reg(7);
                self.emit("MOVL", "RL3, A");
                self.taken_mask |= 0xc0;
                self.ev(sr);
                self.use_reg(4);
                self.use_reg(5);
                self.emit("MOVL", "RL2, A");
                self.taken_mask |= 0x30;
                self.ev(sy);
                self.emit("MOVL", &format!("{}, A", t[1].fmt()));
                self.taken_mask = tm;
                let dops = if *df { vec![dsn, t[0].fmt(), "RL3".into()] } else { vec![t[0].fmt(), "RL3".into(), dsn] };
                self.add_ops(&dops);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                let sops = if *sf { vec![ssn, "RL2".into(), t[1].fmt()] } else { vec!["RL2".into(), t[1].fmt(), ssn] };
                self.add_ops(&sops);
                self.emit("MOVL", "RL2, A");
                self.load_mem(&Mem::RegL(2, s.1), ty);
                self.store_mem(&Mem::RegL(0, d.1), ty);
            }
            (CopyAddr::B { sym: ds, row: dr, col: dc, sh: dsh, y: dy }, CopyAddr::B { sym: ss, row: sr, col: sc, sh: ssh, y: sy }) => {
                let (Some(dsn), Some(ssn)) = (sym(self, ds), sym(self, ss)) else { return false };
                self.ev(dr);
                self.emit("MOVL", &format!("{}, A", t[0].fmt()));
                self.ev(dc);
                self.use_reg(6);
                self.use_reg(7);
                self.emit("MOVL", "RL3, A");
                self.taken_mask |= 0xc0;
                self.ev(dy);
                self.emit("MOVL", &format!("{}, A", t[1].fmt()));
                self.ev(sr);
                self.emit("MOVL", &format!("{}, A", t[2].fmt()));
                self.ev(sy);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.emit("MOVL", "A, RL3");
                self.shift_n("LSLL", *dsh);
                for o in [t[0].fmt(), dsn, t[1].fmt()] {
                    self.emit("ADDL", &format!("A, {}", o));
                }
                self.taken_mask = tm;
                self.emit("MOVL", "RL3, A");
                self.taken_mask |= 0x03 | 0xc0;
                self.ev(sc);
                self.taken_mask = tm;
                self.shift_n("LSLL", *ssh);
                for o in [t[2].fmt(), ssn, "RL0".into()] {
                    self.emit("ADDL", &format!("A, {}", o));
                }
                self.emit("MOVL", "RL0, A");
                self.load_mem(&Mem::RegL(0, s.1), ty);
                self.store_mem(&Mem::RegL(3, d.1), ty);
            }
            _ => return false,
        }
        self.taken_mask = tm;
        true
    }

    /// Far data: `&sym + x + col` with x calling a helper and the column
    /// a power-of-two multiple of a byte read at a far address that calls
    /// one too: (symbol or none, x, the byte's address, its type, shift).
    fn hh_parts<'e>(&mut self, e: &'e Expr) -> Option<(Option<String>, &'e Expr, &'e Expr, Ty, u32)> {
        let e = peel_member0(e);
        let ExprKind::Bin(BinOp::Add, a, b) = &e.kind else { return None };
        if !calls_helper(a) || !calls_helper(b) {
            return None;
        }
        let (s, x): (Option<String>, &Expr) = match &strip_casts(a).kind {
            ExprKind::Bin(BinOp::Add, p, q) if self.sym_address(p).is_some() => (self.sym_address(p), q),
            ExprKind::Bin(BinOp::Add, p, q) if self.sym_address(q).is_some() => (self.sym_address(q), p),
            ExprKind::Bin(BinOp::Mul, ..) => (None, a),
            _ => return None,
        };
        let ExprKind::Bin(BinOp::Mul, ix, k) = &strip_casts(b).kind else { return None };
        let c = const_of(k).filter(|c| *c > 1 && c & (c - 1) == 0)?;
        let inner = strip_casts(ix);
        let ExprKind::Deref(addr) = &inner.kind else { return None };
        if inner.ty.size(&self.m) != 1 || addr.ty.size(&self.m) != 4 {
            return None;
        }
        Some((s, x, addr, inner.ty.clone(), c.trailing_zeros()))
    }

    /// The address `hh_parts` described, in A: x in RL`rr`, the byte's
    /// address in RL2, then `mid`, the symbol added, then the column.
    fn hh_emit(&mut self, h: &(Option<String>, &Expr, &Expr, Ty, u32), rr: u32, mid: &mut dyn FnMut(&mut Self)) {
        let (s, x, addr, ity, sh) = h;
        let rt0 = self.rt;
        self.ev(x);
        self.use_reg((rr * 2) as usize);
        self.use_reg((rr * 2 + 1) as usize);
        self.emit("MOVL", &format!("RL{}, A", rr));
        if rr == 0 {
            self.rt = 4;
        }
        // (a constant index in the displacement)
        let (abase, ad) = split_disp(addr);
        let (abase, ad) = if (0..=127).contains(&ad) && std::env::var("NOHHDISP").is_err() { (abase, ad) } else { (*addr, 0) };
        self.ev(abase);
        self.rt = rt0;
        self.use_reg(4);
        self.use_reg(5);
        self.emit("MOVL", "RL2, A");
        let tm = self.taken_mask;
        self.taken_mask |= 0x30 | (3 << (rr * 2));
        mid(self);
        self.taken_mask = tm;
        if let Some(s) = s {
            self.emit("MOVL", &format!("A, #{}", s));
            self.emit("ADDL", &format!("A, RL{}", rr));
            self.emit("MOVL", &format!("RL{}, A", rr));
        }
        self.load_mem(&Mem::RegL(2, ad), ity);
        self.emit0("EXTW");
        self.shift_n("LSLL", *sh);
        self.emit("ADDL", &format!("A, RL{}", rr));
    }

    fn far_pair(&mut self, a: &Expr, b: &Expr, copy: bool) -> Option<(Mem, Mem, Ty, Ty)> {
        self.far_pair_s(a, b, copy, false)
    }

    fn far_pair_s(&mut self, a: &Expr, b: &Expr, copy: bool, store: bool) -> Option<(Mem, Mem, Ty, Ty)> {
        if self.rt != 0 {
            return None;
        }
        let (sa, sb) = (strip_casts(a), strip_casts(b));
        if sa.ty.is_struct() || sb.ty.is_struct() {
            return None;
        }
        let (ya, ia, da) = far_indexed(sa, &self.m)?;
        let (yb, ib, db) = far_indexed(sb, &self.m)?;
        if has_call(ia) || has_call(ib) {
            return None;
        }
        // (a store whose destination index is scaled by a power of two:
        // the source's index first (unscaled), the destination's address in
        // place (RL3 when R0 shifts the source's), then the source's)
        fn pow2(i: &Expr) -> Option<(&Expr, u32)> {
            match &strip_casts(i).kind {
                ExprKind::Bin(BinOp::Mul, x, k) => const_of(k).filter(|c| *c > 1 && c & (c - 1) == 0).map(|c| (x.as_ref(), c.trailing_zeros())),
                _ => None,
            }
        }
        let (za, zb) = (sa.ty.size(&self.m), sb.ty.size(&self.m));
        if store && !copy && pow2(ia).is_some() && za <= 2 && zb <= 2 && za == zb {
            let ps = pow2(ib);
            self.ev(ps.map_or(ib, |(x, _)| x));
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            let dr = if ps.is_some() { 6 } else { 4 };
            self.rt = 4;
            self.ev(ia);
            self.rt = 0;
            self.emit("ADDL", &format!("A, #{}", ya));
            self.use_reg(dr);
            self.use_reg(dr + 1);
            self.emit("MOVL", &format!("RL{}, A", dr / 2));
            if let Some((_, k)) = ps {
                self.emit("MOVL", "A, RL0");
                self.shift_n("LSLL", k);
                self.emit("ADDL", &format!("A, #{}", yb));
            } else {
                self.emit("MOVL", &format!("A, #{}", yb));
                self.emit("ADDL", "A, RL0");
            }
            self.emit("MOVL", "RL0, A");
            return Some((Mem::RegL((dr / 2) as u8, da), Mem::RegL(0, db), sa.ty.clone(), sb.ty.clone()));
        }
        if sa.ty.size(&self.m) != 1 || sb.ty.size(&self.m) != 1 || da != 0 || db != 0 {
            return None;
        }
        // (both indices scaled: each address in place)
        let scaled = |i: &Expr| matches!(&strip_casts(i).kind, ExprKind::Bin(BinOp::Mul | BinOp::Shl, _, k) if const_of(k).is_some());
        if !copy && scaled(ia) && scaled(ib) {
            return None;
        }
        if let ExprKind::Bin(BinOp::Add, row, col) = &strip_casts(ib).kind {
            if !copy && calls_helper(row) && const_of(col).is_none() && !calls_helper(ia) {
                // (a row and a column: each in its own register)
                self.ev(ia);
                self.use_reg(0);
                self.use_reg(1);
                self.emit("MOVL", "RL0, A");
                self.rt = 4;
                self.ev(row);
                self.use_reg(4);
                self.use_reg(5);
                self.emit("MOVL", "RL2, A");
                self.rt = 6;
                self.ev(col);
                self.rt = 0;
                self.use_reg(6);
                self.use_reg(7);
                self.emit("MOVL", "RL3, A");
                self.emit("MOVL", &format!("A, #{}", ya));
                self.emit("ADDL", "A, RL0");
                self.emit("MOVL", "RL0, A");
                self.emit("MOVL", "A, RL2");
                self.emit("ADDL", "A, RL3");
                self.emit("ADDL", &format!("A, #{}", yb));
                self.emit("MOVL", "RL2, A");
                return Some((Mem::RegL(0, 0), Mem::RegL(2, 0), sa.ty.clone(), sb.ty.clone()));
            }
        }
        self.ev(ia);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        self.rt = 4;
        self.ev(ib);
        self.rt = 0;
        self.emit("MOVL", "RL2, A");
        if copy {
            self.emit("MOVL", &format!("A, #{}", ya));
            self.emit("ADDL", "A, RL0");
            self.use_reg(6);
            self.use_reg(7);
            self.emit("MOVL", "RL3, A");
        }
        self.emit("MOVL", &format!("A, #{}", ya));
        self.emit("ADDL", "A, RL0");
        self.emit("MOVL", "RL0, A");
        self.emit("MOVL", &format!("A, #{}", yb));
        self.emit("ADDL", "A, RL2");
        self.emit("MOVL", "RL2, A");
        Some((Mem::RegL(0, 0), Mem::RegL(2, 0), sa.ty.clone(), sb.ty.clone()))
    }

    /// Far data: `x op= k` on a byte or word at a far address, read,
    /// changed in A and written: through a far pointer, a far pointer
    /// indexed (the address formed twice) or a frame array element.
    fn far_rmw_a(&mut self, bop: BinOp, l: &Expr, r: &Expr) -> bool {
        let Some(k) = const_of(r) else { return false };
        if !matches!(bop, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) || self.rt != 0 || l.ty.q & Q_VOLATILE != 0 {
            return false;
        }
        let ty = l.ty.unqual();
        let sz = ty.size(&self.m);
        let (lm, sm) = if let Some((fo, idx, d)) = self.frame_index(l) {
            // the index (RL0), the element's address twice (RL2, RL0)
            self.ev(idx);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            for k in [2, 0] {
                self.emit("MOV", "A, USB");
                self.emit("MOVEA", &format!("A, {}", Mem::Frame(fo).fmt()));
                self.emit("ADDL", "A, RL0");
                self.emit("MOVL", &format!("RL{}, A", k));
            }
            self.use_reg(4);
            self.use_reg(5);
            (Mem::RegL(0, d), Mem::RegL(2, d))
        } else if let Some((pb, d)) = ptr_disp(l) {
            match &pb.kind {
                ExprKind::Bin(BinOp::Add, p, i) if p.ty.is_far_ptr(&self.m) && self.mem_operand(p).is_some() && const_of(i).is_none() && !has_call(i) => {
                    // the pointer (RL0), the index (RL2), the address twice
                    let pm = self.mem_operand(p).unwrap();
                    self.load_mem(&pm, &p.ty);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    self.rt = 4;
                    self.ev(i);
                    self.rt = 0;
                    self.use_reg(4);
                    self.use_reg(5);
                    self.use_reg(6);
                    self.use_reg(7);
                    self.emit("MOVL", "RL2, A");
                    self.emit("MOVL", "A, RL2");
                    self.emit("ADDL", "A, RL0");
                    self.emit("MOVL", "RL3, A");
                    self.emit("MOVL", "A, RL0");
                    self.emit("ADDL", "A, RL2");
                    self.emit("MOVL", "RL0, A");
                    (Mem::RegL(0, d), Mem::RegL(3, d))
                }
                _ if pb.ty.is_far_ptr(&self.m) && self.mem_operand(pb).is_some() => {
                    let pm = self.mem_operand(pb).unwrap();
                    self.load_mem(&pm, &pb.ty);
                    self.use_reg(0);
                    self.use_reg(1);
                    self.emit("MOVL", "RL0, A");
                    (Mem::RegL(0, d), Mem::RegL(0, d))
                }
                _ => return false,
            }
        } else {
            return false;
        };
        self.load_mem(&lm, &ty);
        self.far_op_const(bop, k, sz);
        self.store_mem(&sm, &ty);
        true
    }

    /// Far data: A op= k for a byte or word read into A (| ^ + - on the
    /// word; a small constant by MOVN).
    fn far_op_const(&mut self, bop: BinOp, k: i64, sz: u32) {
        let k = if sz == 1 { k & 0xff } else { k & 0xffff };
        let ins = rmw_ins(bop, 2);
        if (0..16).contains(&k) {
            self.emit("MOVN", &format!("A, #{}", k));
            self.emit(ins, "A");
        } else if bop == BinOp::And && sz == 1 {
            self.emit("AND", &format!("A, #{}", k));
        } else {
            self.emit(ins, &format!("A, #{}", k));
        }
    }

    /// `x[i].m = y[j].n`, both indices calling a helper: the indices in RL0
    /// and RL2, then the addresses; a long through ADB.
    fn far_helper_copy(&mut self, l: &Expr, r: &Expr) -> bool {
        let (sa, sb) = (l, strip_casts(r));
        let sz = sa.ty.size(&self.m);
        if sz != sb.ty.size(&self.m) || !matches!(sz, 1 | 2 | 4) || sa.ty.is_struct() || sa.ty.is_float() {
            return false;
        }
        // (or the address of a far element stored)
        // (or the address of a far element stored)
        let Some((ya, ia, da)) = far_indexed(sa, &self.m) else { return false };
        if let Some((yb, ib)) = far_elem_addr(sb, &self.m).filter(|_| sz == 4 && calls_helper(ia) && !has_call(ia)) {
            if has_call(ib) {
                return false;
            }
            self.ev(ia);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.rt = 4;
            self.ev(ib);
            self.rt = 0;
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", &format!("A, #{}", ya));
            self.emit("ADDL", "A, RL0");
            self.emit("MOVL", "RL0, A");
            self.emit("MOVL", &format!("A, #{}", yb));
            self.emit("ADDL", "A, RL2");
            self.emit("MOVL", "RL2, A");
            self.emit("MOVW", "A, RW1");
            self.emit("MOV", "ADB, A");
            self.emit("MOVL", "A, RL2");
            self.emit("MOVL", &format!("ADB:@RW0{}, A", if da == 0 { String::new() } else { format!("+{}", da) }));
            return true;
        }
        let Some((yb, ib, db)) = far_indexed(sb, &self.m) else { return false };
        if has_call(ia) || has_call(ib) || !calls_helper(ia) || !calls_helper(ib) {
            return false;
        }
        self.ev(ia);
        self.use_reg(0);
        self.use_reg(1);
        self.emit("MOVL", "RL0, A");
        self.rt = 4;
        self.ev(ib);
        self.rt = 0;
        self.emit("MOVL", "RL2, A");
        self.emit("MOVL", &format!("A, #{}", ya));
        self.emit("ADDL", "A, RL0");
        self.emit("MOVL", "RL0, A");
        self.emit("MOVL", &format!("A, #{}", yb));
        self.emit("ADDL", "A, RL2");
        if sz == 4 {
            let disp = |d: i32| if d == 0 { String::new() } else { format!("+{}", d) };
            self.use_reg(4);
            self.use_reg(5);
            self.emit("MOVW", "RW4, A");
            self.emit0("SWAPW");
            self.emit("MOV", "ADB, A");
            self.emit("MOVL", &format!("A, ADB:@RW4{}", disp(db)));
            self.emit("MOVL", "RL2, A");
            self.emit("MOVW", "A, RW1");
            self.emit("MOV", "ADB, A");
            self.emit("MOVL", "A, RL2");
            self.emit("MOVL", &format!("ADB:@RW0{}, A", disp(da)));
            return true;
        }
        self.emit("MOVL", "RL2, A");
        self.load_mem(&Mem::RegL(2, db), &sb.ty);
        self.store_mem(&Mem::RegL(0, da), &sa.ty);
        true
    }

    /// `x[i] op= r` (or ++/--, `r` None) on a far element with a computed
    /// index: the index in RL0, then idx+sym in RL2 and sym+idx in RL0;
    /// read through one, written through the other.
    fn far_elem_rmw(&mut self, l: &Expr, bop: BinOp, r: Option<&Expr>) -> bool {
        if self.rt != 0 || l.ty.is_struct() {
            return false;
        }
        let sz = l.ty.size(&self.m);
        let Some((sym, idx, d)) = far_indexed(l, &self.m) else { return false };
        if has_call(idx) || r.map_or(false, has_call) {
            return false;
        }
        if sz == 4 && d == 0 {
            // a long: through ADB (the bank of the second address in RW5)
            let Some(k) = r.map_or(Some(1), const_of) else { return false };
            if !matches!(bop, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor) || l.ty.is_float() {
                return false;
            }
            self.ev(idx);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.emit("MOVL", "A, RL0");
            self.emit("ADDL", &format!("A, #{}", sym));
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", &format!("A, #{}", sym));
            self.emit("ADDL", "A, RL0");
            self.emit("MOVW", "RW0, A");
            self.emit0("SWAPW");
            self.emit("MOV", "ADB, A");
            self.load_const(k, 4, false);
            self.emit(&format!("{}L", rmw_ins(bop, 2).trim_end_matches('W')), "A, ADB:@RW0");
            self.emit("MOVL", "RL0, A");
            self.emit("MOVW", "A, RW5");
            self.emit("MOV", "ADB, A");
            self.emit("MOVL", "A, RL0");
            self.emit("MOVL", "ADB:@RW4, A");
            return true;
        }
        if sz != 1 && sz != 2 {
            return false;
        }
        // the operand's form
        enum Op { K(i64), M(Mem), E }
        let opnd = match r {
            None => Op::K(1),
            Some(r) => match const_of(r) {
                Some(k) => Op::K(k),
                None => {
                    let sr = strip_casts(r);
                    match self.mem_operand(sr) {
                        Some(m) if sz == 2 && sr.ty.size(&self.m) == 2 => Op::M(m),
                        Some(_) if sz == 1 => Op::E,
                        _ => return false,
                    }
                }
            },
        };
        let ok = match (&opnd, bop) {
            (_, BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor) => true,
            (Op::K(_), BinOp::Mul) => sz == 2,
            (Op::K(1), BinOp::Shl) => true,
            _ => false,
        };
        if !ok {
            return false;
        }
        if let Op::K(k) = opnd {
            if sz == 1 && !(0..=15).contains(&k) && !matches!(bop, BinOp::Shl) {
                return false;
            }
        }
        let ty = l.ty.clone();
        let row = matches!(&strip_casts(idx).kind, ExprKind::Bin(BinOp::Mul | BinOp::Shl, _, k) if const_of(k).is_some());
        let (ld, st) = if d != 0 || row && r.is_none() && sz == 1 {
            // a member of an element: the base first (RL0), the index
            // (RL2), the element's address twice (RL3, RL0)
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", &format!("A, #{}", sym));
            self.emit("MOVL", "RL0, A");
            self.rt = 2;
            self.ev(idx);
            self.rt = 0;
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", "A, RL2");
            self.emit("ADDL", "A, RL0");
            self.use_reg(6);
            self.use_reg(7);
            self.emit("MOVL", "RL3, A");
            self.emit("MOVL", "A, RL0");
            self.emit("ADDL", "A, RL2");
            self.emit("MOVL", "RL0, A");
            if d == 0 { (Mem::RegL(3, 0), Mem::RegL(0, 0)) } else { (Mem::RegL(0, d), Mem::RegL(3, d)) }
        } else {
            self.ev(idx);
            self.use_reg(0);
            self.use_reg(1);
            self.emit("MOVL", "RL0, A");
            self.emit("MOVL", "A, RL0");
            self.emit("ADDL", &format!("A, #{}", sym));
            self.emit("MOVL", "RL2, A");
            self.emit("MOVL", &format!("A, #{}", sym));
            self.emit("ADDL", "A, RL0");
            self.emit("MOVL", "RL0, A");
            // (a byte ++/-- reads through RL2 and writes through RL0)
            if r.is_none() && sz == 1 { (Mem::RegL(2, 0), Mem::RegL(0, 0)) } else { (Mem::RegL(0, 0), Mem::RegL(2, 0)) }
        };
        let ins = rmw_ins(bop, 2);
        match opnd {
            Op::K(1) if bop == BinOp::Shl => {
                self.load_mem(&ld, &ty);
                self.emit("LSLW", "A");
            }
            Op::K(k) if bop == BinOp::Mul => {
                self.load_const(k, 2, false);
                self.load_mem(&ld, &ty);
                self.emit("MULUW", "A");
            }
            Op::K(k) if (0..=15).contains(&k) => {
                self.load_mem(&ld, &ty);
                self.emit("MOVN", &format!("A, #{}", k));
                self.emit(ins, "A");
            }
            Op::K(k) => {
                self.load_mem(&ld, &ty);
                self.emit(ins, &format!("A, #{}", k as u16 as i16));
            }
            Op::M(m) => {
                self.load_mem(&ld, &ty);
                self.emit(ins, &format!("A, {}", m.fmt()));
            }
            Op::E => {
                self.ev(r.unwrap());
                self.load_mem(&ld, &ty);
                self.emit(ins, "A");
            }
        }
        self.store_mem(&st, &ty);
        true
    }

    /// A named far object (or a member of one): its label and offset.
    fn far_object_parts(&self, e: &Expr) -> Option<(String, i32)> {
        match &e.kind {
            ExprKind::Var(v) => {
                let vb = v.borrow();
                if !(vb.global || vb.storage == Storage::Static) {
                    return None;
                }
                Some((self.static_labels.get(&vb.id).cloned().unwrap_or_else(|| format!("_{}", vb.name)), 0))
            }
            ExprKind::Member(b, _, off, None) => self.far_object_parts(b).map(|(s, d)| (s, d + *off as i32)),
            // an element at a constant index
            ExprKind::Deref(p) => {
                let (b, d) = split_disp(p);
                match &b.kind {
                    ExprKind::Addr(x) => self.far_object_parts(x).map(|(s, o)| (s, o + d)),
                    ExprKind::Bin(BinOp::Add, a, i) => match (&a.kind, const_of(strip_all_casts(i))) {
                        (ExprKind::Addr(x), Some(k)) => self.far_object_parts(x).map(|(s, o)| (s, o + d + k as i32)),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// `&e` as a far pointer.
    fn far_addr_expr(e: &Expr) -> Expr {
        Expr { kind: ExprKind::Addr(Box::new(e.clone())), ty: Ty::ptr(e.ty.clone().with_q(Q_FAR)), line: e.line }
    }

    /// The far address of `e` into A: an element's index computed before
    /// (in RL`pre`), else evaluated here.
    fn far_address(&mut self, e: &Expr, pre: Option<(usize, &str, i32)>) {
        if let Some((r, sym, d)) = pre {
            self.emit("MOVL", &format!("A, #{}", sym));
            self.emit("ADDL", &format!("A, RL{}", r));
            if d != 0 {
                self.emit("ADDL", &format!("A, #{}", d));
            }
            return;
        }
        let ae = Self::far_addr_expr(e);
        self.ev(&ae);
    }

    /// A struct copied where either side is far: by MEMCPYFF when both are,
    /// else MOVSI with the far side through ADB.
    fn far_struct_copy(&mut self, l: &Expr, r: &Expr) -> bool {
        let temp = self.ctemp(r);
        let (fl, fr) = (self.obj_far(l), if temp.is_some() { self.m.far_data } else { self.obj_far(r) });
        if !fl && !fr {
            return false;
        }
        let sz = l.ty.size(&self.m);
        if let Some(t) = temp {
            // a struct returned: into its temporary first, copied from there
            self.call(strip_casts(r));
            let tf = Mem::Frame(t).fmt();
            if fl && fr {
                self.load_const(sz as i64, 2, false);
                self.emit("PUSHW", "A");
                self.emit("MOV", "A, USB");
                self.emit("MOVEA", &format!("A, {}", tf));
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
                self.far_address(l, None);
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
                self.helper("MEMCPYFF");
                self.emit("CALLP", "MEMCPYFF");
                self.emit("ADDSP", "#10");
            } else {
                self.far_address(l, None);
                self.use_reg(0);
                self.emit("MOVW", "RW0, A");
                self.emit0("SWAPW");
                self.emit("MOV", "ADB, A");
                self.emit("MOVW", "A, RW0");
                self.emit("MOVEA", &format!("A, {}", tf));
                self.rw0_count();
                self.emit("MOVW", &format!("RW0, #{}", sz));
                self.emit("MOVSI", "ADB, DTB");
            }
            return true;
        }
        if fl && fr {
            // computed indices first (RL0, RL2), then the arguments
            // (both calling a helper: the destination's first)
            let hl = |e: &Expr, m: &Model| far_indexed(strip_casts(e), m).map_or(false, |(_, i, _)| calls_helper(i));
            let dst_first = hl(l, &self.m) && hl(r, &self.m);
            let mut pre: Vec<Option<(usize, String, i32)>> = vec![None, None];
            let mut next = 0;
            for (k, e) in if dst_first { [(1, l), (0, r)] } else { [(0, r), (1, l)] } {
                if let Some((sym, idx, d)) = far_indexed(strip_casts(e), &self.m) {
                    self.rt = next;
                    self.ev(idx);
                    self.rt = 0;
                    self.use_reg(next);
                    self.use_reg(next + 1);
                    self.emit("MOVL", &format!("RL{}, A", next / 2));
                    pre[k] = Some((next / 2, sym, d));
                    next += 4;
                }
            }
            self.load_const(sz as i64, 2, false);
            self.emit("PUSHW", "A");
            for (i, e) in [r, l].into_iter().enumerate() {
                let p = pre[i].as_ref().map(|(r, s, d)| (*r, s.as_str(), *d));
                self.far_address(e, p);
                self.emit("PUSHW", "AH");
                self.emit("PUSHW", "A");
            }
            self.helper("MEMCPYFF");
            self.emit("CALLP", "MEMCPYFF");
            self.emit("ADDSP", "#10");
            return true;
        }
        // one far side: its address first, the bank from it
        let (far_e, near_e) = if fr { (r, l) } else { (l, r) };
        self.far_address(far_e, None);
        self.use_reg(0);
        self.emit("MOVW", "RW0, A");
        self.emit0("SWAPW");
        self.emit("MOV", "ADB, A");
        if fr {
            self.address_of(near_e);
            self.emit("MOVW", "A, RW0");
        } else {
            self.emit("MOVW", "A, RW0");
            self.address_of(near_e);
        }
        self.rw0_count();
        self.emit("MOVW", &format!("RW0, #{}", sz));
        self.emit("MOVSI", if fr { "DTB, ADB" } else { "ADB, DTB" });
        true
    }

    /// A condition's operands reading members of one row of a symbol: the
    /// row kept in the first one's register, each member at a displacement.
    fn cond_row(&mut self, at: usize, line: u32) {
        let ins = |l: &Line| if let Line::Ins(o, a) = l { Some((o.clone(), a.clone())) } else { None };
        let mut i = at;
        while i + 4 < self.out.len() {
            let w: Vec<Option<(String, String)>> = (0..5).map(|k| ins(&self.out[i + k])).collect();
            let hit = (|| {
                let (o0, a0) = w[0].clone()?;
                let (o1, a1) = w[1].clone()?;
                let (o2, a2) = w[2].clone()?;
                let (o3, a3) = w[3].clone()?;
                let (_, a4) = w[4].clone()?;
                if !(matches!(o0.as_str(), "MOV" | "MOVN" | "MOVW") && a0.starts_with("A, #") && o1 == "MULUW" && a1.starts_with("A, VW") && o2 == "ADDW" && a2.starts_with("A, #_") && o3 == "MOVW" && a3.starts_with("RW") && a3.ends_with(", A")) {
                    return None;
                }
                let t = a3[..3].to_string();
                let src = format!("@{}", t);
                if !(a4.ends_with(&src) || a4.contains(&format!("{},", src))) || a4.contains(&format!("{}+", src)) {
                    return None;
                }
                let (sym, d) = match a2[4..].split_once('+') { Some((s, d)) => (s.to_string(), d.parse::<i64>().ok()?), None => (a2[4..].to_string(), 0) };
                Some((a0, a1, sym, d, t))
            })();
            let Some((a0, a1, sym, d, t)) = hit else { i += 1; continue };
            // (a later operand computing the same row)
            let v = a1[3..].to_string();
            let mut j = i + 5;
            let mut later = vec![];
            while j + 4 < self.out.len() {
                match &self.out[j] {
                    Line::Label(_) => break,
                    Line::Ins(_, a) if a.contains(&t) && !(a.starts_with("A, ") || a.starts_with("A,")) || a.starts_with(&format!("{},", v)) => break,
                    _ => {}
                }
                let w: Vec<Option<(String, String)>> = (0..5).map(|k| ins(&self.out[j + k])).collect();
                if matches!((&w[0], &w[1], &w[2], &w[3]), (Some((_, b0)), Some((_, b1)), Some((o2, b2)), Some((_, b3))) if *b0 == a0 && *b1 == a1 && o2 == "ADDW" && (b2[4..] == sym || b2[4..].starts_with(&format!("{}+", sym))) && *b3 == format!("{}, A", t))
                    && matches!(&w[4], Some((_, b4)) if b4.ends_with(&format!("@{}", t)) && !b4.contains(&format!("@{}+", t))) {
                    let Some((_, b2)) = &w[2] else { unreachable!() };
                    let d2 = b2[4..].split_once('+').and_then(|x| x.1.parse::<i64>().ok()).unwrap_or(0);
                    later.push((j, d2));
                    j += 5;
                    continue;
                }
                j += 1;
            }
            if later.is_empty() {
                i += 5;
                continue;
            }
            // (a common value's register, its last read before, low:
            // the row kept there)
            let dead: Option<u8> = self.reg_vars.iter().filter(|(k, r)| **r <= 3 && unsafe { &***k }.borrow().name.starts_with(".cse") && self.cse_last.get(*k).map_or(false, |u| *u < line) && self.reg_vars.iter().filter(|(_, r2)| *r2 == *r).count() == 1).map(|(_, r)| *r).min();
            let t0 = t.clone();
            let t = match dead { Some(r) if std::env::var("NOCONDROWV").is_err() => format!("VW{}", r), _ => t };
            let disp = |d: i64| if d == 0 { sym.clone() } else { format!("{}+{}", sym, d) };
            for (j, d2) in later.into_iter().rev() {
                let Line::Ins(o, a) = self.out[j + 4].clone() else { unreachable!() };
                let na = a.replace(&format!("@{}", t0), &format!("@{}+{}", t, disp(d2)));
                self.out.splice(j..j + 5, [Line::Ins(o, na)]);
            }
            let Line::Ins(o, a) = self.out[i + 4].clone() else { unreachable!() };
            let na = a.replace(&format!("@{}", t0), &format!("@{}+{}", t, disp(d)));
            self.out.splice(i + 2..i + 5, [Line::Ins("MOVW".into(), format!("{}, A", t)), Line::Ins(o, na)]);
            i += 4;
        }
    }

    /// A byte local's step `i++` after a last statement that made i+1 for
    /// an element's address: that sum kept in a register of its own, the
    /// step taking it.
    fn step_plus1(&mut self, st: &Expr) -> bool {
        if std::env::var("NOIPLUS1").is_ok() || self.level() == 0 {
            return false;
        }
        let ExprKind::IncDec(true, _, x) = &st.kind else { return false };
        let ExprKind::Var(v) = &strip_casts(x).kind else { return false };
        if x.ty.size(&self.m) != 1 || x.ty.is_signed() {
            return false;
        }
        let Some(&r) = self.reg_vars.get(&std::rc::Rc::as_ptr(v)) else { return false };
        let n = self.out.len();
        let is_line = |l: &Line| matches!(l, Line::Dbg(d) if d.contains("._LINE"));
        // (the last statement: from its line to the step's)
        let Some(e) = (0..n).rev().find(|&i| is_line(&self.out[i])) else { return false };
        let Some(b) = (0..e).rev().find(|&i| is_line(&self.out[i])) else { return false };
        if self.out[b..e].iter().any(|l| matches!(l, Line::Label(_) | Line::Br(..))) {
            return false;
        }
        let vr = format!("VW{}", r);
        if self.out[b..e].iter().any(|l| matches!(l, Line::Ins(_, a) if a.starts_with(&format!("{},", vr)))) {
            return false;
        }
        let Some(p) = (b..e.saturating_sub(3)).find(|&i| {
            matches!(&self.out[i], Line::Ins(o, a) if o == "MOVW" && *a == format!("A, {}", vr))
                && matches!(&self.out[i + 1], Line::Ins(o, a) if o == "MOVN" && a == "A, #1")
                && matches!(&self.out[i + 2], Line::Ins(o, a) if o == "ADDW" && a == "A")
                && matches!(&self.out[i + 3], Line::Ins(o, a) if o == "ADDW" && a.starts_with("A, ") && (a[3..].starts_with("VW") || a[3..].starts_with("RW")) && a.len() == 6 && !a.contains(&vr))
        }) else { return false };
        let tn = |k: u8| if std::env::var("NOIPLUSV").is_err() { format!("VW{}", k) } else { format!("RW{}", k) };
        let used = |o: &[Line], tok: &str| o.iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains(tok)));
        // (a local in that register still to be read: its last line not
        // before this statement's)
        let cur: u32 = match &self.out[b] { Line::Dbg(d) => d.rsplit(", ").next().and_then(|x| x.trim().parse().ok()).unwrap_or(0), _ => 0 };
        let isvar = |k: u8| self.reg_vars.iter().any(|(kv, rr)| *rr == k && match self.var_lines.get(kv).map(|x| x.1).or_else(|| self.cse_last.get(kv).copied()) { Some(u) => u >= cur, None => !(unsafe { &**kv }.borrow().name.as_ref() == ".csb" && !self.out[b..n].iter().any(|l| matches!(l, Line::Ins(_, a) if a.contains(&format!("VW{}", k))))) });
        // (a low register no local holds, free in the statement; or one
        // the code's own temporary takes there, that renamed; or the
        // local's own when its old value is not read again)
        let free = (0..3u8).find(|&k| !isvar(k) && !used(&self.out[b..n], &format!("RW{}", k)) && !used(&self.out[b..n], &format!("VW{}", k)));
        let t = match free {
            Some(k) => k,
            None => match (0..3u8).find(|&k| !isvar(k) && !used(&self.out[b..n], &format!("VW{}", k))) {
                Some(k) => {
                    let Some(m) = (0..8u8).find(|&m| m != k && !used(&self.out[b..n], &format!("RW{}", m))) else { return false };
                    let from = format!("RW{}", k);
                    for l in self.out[b..n].iter_mut() {
                        if let Line::Ins(_, a) = l {
                            let toks: Vec<usize> = a.match_indices(&from).map(|(i, _)| i).filter(|&i| i == 0 || !a.as_bytes()[i - 1].is_ascii_alphanumeric()).collect();
                            for i in toks.into_iter().rev() {
                                a.replace_range(i..i + 3, &format!("RW{}", m));
                            }
                        }
                    }
                    self.use_reg(m as usize);
                    k
                }
                None if std::env::var("NOIPLUSOWN").is_err() && !used(&self.out[p + 3..e], &vr) => r,
                None => return false,
            },
        };
        let Line::Ins(_, a3) = self.out[p + 3].clone() else { return false };
        let xop = a3[3..].to_string();
        // (the local's own register: stepped in place with INCW right after
        // a store's address is made just before, the symbol added after)
        if t == r && std::env::var("NOIPOWNINC").is_err() && p >= b + 2 {
            if let (Line::Ins(o1, a1), Line::Ins(o2, a2)) = (self.out[p - 2].clone(), self.out[p - 1].clone()) {
                if o1 == "ADDW" && a1.starts_with("A, #_") && o2 == "MOVW" && a2.starts_with("RW") && a2.ends_with(", A") && a2.len() == 6 {
                    let rx = a2[..3].to_string();
                    let sym = a1[3..].to_string();
                    self.out.splice(p - 2..p + 4, [
                        Line::Ins("MOVW".into(), format!("{}, A", rx)),
                        Line::Ins("INCW".into(), vr.clone()),
                        Line::Ins("MOVW".into(), format!("A, {}", sym)),
                        Line::Ins("ADDW".into(), format!("{}, A", rx)),
                        Line::Ins("MOVW".into(), format!("A, {}", xop)),
                        Line::Ins("ADDW".into(), format!("A, {}", vr)),
                    ]);
                    self.emit("MOVW", &format!("A, {}", vr));
                    self.emit0("ZEXT");
                    self.emit("MOVW", &format!("{}, A", vr));
                    return true;
                }
            }
        }
        self.use_reg(t as usize);
        self.out.splice(p + 3..p + 4, [
            Line::Ins("MOVW".into(), format!("{}, A", tn(t))),
            Line::Ins("MOVW".into(), format!("A, {}", xop)),
            Line::Ins("ADDW".into(), format!("A, {}", tn(t))),
        ]);
        self.emit("MOVW", &format!("A, {}", tn(t)));
        self.emit0("ZEXT");
        self.emit("MOVW", &format!("{}, A", vr));
        true
    }

    fn struct_copy(&mut self, l: &Expr, r: &Expr) {
        // (interrupts disabled: RW0 kept across the copy on the stack)
        let di = std::env::var("NODIRW0").is_err() && self.level() >= 1 && {
            let k = 0;
            // (an enable on a way leaving by a jump before the next label:
            // not on this path)
            let dip = std::env::var("NODIPATH").is_err();
            let leaves = |i: usize| -> bool { dip && self.out[i + 1..].iter().find(|x| matches!(x, Line::Label(_) | Line::Br(..))).map_or(false, |x| matches!(x, Line::Br(b, _, _) if b == "BRA" || b == "BRA16")) };
            matches!(self.out[k..].iter().enumerate().rev().find(|(i, x)| matches!(x, Line::Ins(o, a) if (o == "AND" || o == "OR") && a.starts_with("CCR,")) && !(matches!(x, Line::Ins(o, _) if o == "OR") && leaves(*i))).map(|x| x.1), Some(Line::Ins(o, a)) if o == "AND" && a == "CCR, #191")
        } || std::env::var("NOGPUSH0").is_err() && self.level() >= 1 && self.out.iter().any(|x| matches!(x, Line::Ins(o, a) if o == "MOVW" && a.starts_with("VW0, #_")))
          // (a register local in RW0 set before the copy and read after it)
          || std::env::var("NORW0LIVE").is_err() && self.level() >= 1 && { let ln = l.line; self.reg_vars.iter().any(|(k, r)| *r == 0 && match self.var_lines.get(k) {
              Some((a, u)) => *a < ln && *u > ln,
              // (a common value: set already)
              None => std::env::var("NORW0CSE").is_err() && unsafe { (**k).borrow().name.starts_with(".cse") } && self.out.iter().any(|x| matches!(x, Line::Ins(_, a) if a.contains("VW0"))),
          }) };
        if di {
            // (A holding RW0's value already: pushed as it is)
            let in_a = std::env::var("NORW0INA").is_err() && matches!(self.out.iter().rev().find(|x| matches!(x, Line::Ins(..))), Some(Line::Ins(o, a)) if o == "MOVW" && (a == "RW0, A" || a == "VW0, A"));
            // (outside loops, a kept row's member: its address made in a
            // register of its own before the push)
            let outside = self.f.as_ref().map_or(false, |f| f.conts.is_empty());
            if !in_a && std::env::var("NOCSBF4").is_err() && (outside || std::env::var("NOPREDST2").is_err()) {
                let n = self.out.len();
                let saved_rt = self.rt;
                self.address_of(l);
                let m = if outside && self.out.len() == n + 1 { match &self.out[n] {
                    Line::Ins(o, a) if o == "MOVEA" => a.strip_prefix("A, @VW").and_then(|x| { let (t, rest) = x.split_once('+')?; let t: u8 = t.parse().ok()?; (t >= 4 && rest.starts_with('_') && rest.contains('+')).then(|| (t, rest.to_string())) }),
                    _ => None,
                } } else { None };
                // (an address computed through A ending with a member's
                // offset added: the offset folded into the symbol, the
                // address kept in RW4)
                let tail: Option<Vec<Line>> = if m.is_none() && std::env::var("NOPREDST2").is_err() && self.out.len() >= n + 4 {
                    let k = self.out.len();
                    match (&self.out[k - 3], &self.out[k - 2], &self.out[k - 1]) {
                        (Line::Ins(o1, a1), Line::Ins(o2, a2), Line::Ins(o3, a3)) if o1 == "ADDW" && a1.starts_with("A, #_") && !a1.contains('+') && o2 == "MOVN" && a2.starts_with("A, #") && o3 == "ADDW" && a3 == "A"
                            && self.out[n..k - 3].iter().all(|x| matches!(x, Line::Ins(_, a) if !a.contains("RW4") && !a.contains("VW4"))) => {
                            let mut v: Vec<Line> = self.out[n..k - 3].to_vec();
                            v.push(Line::Ins("ADDW".into(), format!("{}+{}", a1, &a2[4..])));
                            Some(v)
                        }
                        _ => None,
                    }
                } else { None };
                self.out.truncate(n);
                self.rt = saved_rt;
                if let Some(v) = tail {
                    self.out.extend(v);
                    self.use_reg(4);
                    self.emit("MOVW", "RW4, A");
                    self.pre_dst = Some(4);
                }
                if let Some((t, rest)) = m {
                    self.emit("MOVW", &format!("A, VW{}", t));
                    self.emit("ADDW", &format!("A, #{}", rest));
                    let sc = if t == 4 { 5 } else { 4 };
                    self.use_reg(sc as usize);
                    self.emit("MOVW", &format!("RW{}, A", sc));
                    self.pre_dst = Some(sc);
                }
            }
            if !in_a {
                self.emit("MOVW", "A, RW0");
            }
            self.emit("PUSHW", "A");
            self.struct_copy_in(l, r);
            self.pre_dst = None;
            self.emit("POPW", "A");
            self.emit("MOVW", "RW0, A");
            return;
        }
        self.struct_copy_in(l, r);
    }

    fn struct_copy_in(&mut self, l: &Expr, r: &Expr) {
        if self.far_struct_copy(l, r) {
            return;
        }
        let sz = l.ty.size(&self.m);
        if let Some(t) = self.ctemp(r) {
            self.call(strip_casts(r));
            self.address_of(l);
            self.emit("MOVEA", &format!("A, {}", Mem::Frame(t).fmt()));
            self.use_reg(0);
            self.rw0_count();
            self.emit("MOVW", &format!("RW0, #{}", sz));
            self.emit("MOVSI", "DTB, DTB");
            return;
        }
        let cl = self.const_object_parts(l).map(|(n, o)| fmt_sym_off(&n, o));
        let cr = self.const_object_parts(r).map(|(n, o)| fmt_sym_off(&n, o));
        let so_l = if cl.is_none() { self.sym_offset(l).filter(|(_, o, _)| o.ty.size(&self.m) == 2) } else { None };
        let so_r = if cr.is_none() { self.sym_offset(r).filter(|(_, o, _)| o.ty.size(&self.m) == 2) } else { None };
        match (&cl, &cr) {
            (Some(a), Some(b)) => {
                self.emit("MOVW", &format!("A, #{}", a));
                self.emit("MOVW", &format!("A, #{}", b));
            }
            (None, Some(b)) => {
                self.address_of(l);
                self.emit("MOVW", &format!("A, #{}", b));
            }
            (Some(a), None) if so_r.is_some() => {
                // the computed source address kept in a register
                self.address_of(r);
                let reg = self.to_reg();
                self.emit("MOVW", &format!("A, #{}", a));
                self.emit("MOVW", &format!("A, RW{}", reg));
            }
            (None, None) if so_l.is_some() && so_r.is_some() => {
                // both indexed: the indices first, then the addresses
                let mut regs = vec![];
                for (_, off, _) in [so_l.clone().unwrap(), so_r.clone().unwrap()] {
                    let so = strip_casts(off);
                    let reg = self.rt;
                    self.use_reg(reg);
                    match self.mem_operand(so).filter(|_| so.ty.size(&self.m) == 2) {
                        Some(m) => self.emit("MOVW", &format!("RW{}, {}", reg, m.fmt())),
                        None => {
                            self.ev(off);
                            self.to_reg();
                        }
                    }
                    self.bump(1);
                    regs.push(reg);
                }
                // each index replaced by its address
                self.reuse_ok = true;
                for (i, (sym, _, d)) in [so_l.unwrap(), so_r.unwrap()].into_iter().enumerate() {
                    let reg = regs[i];
                    if d == 0 {
                        self.emit("MOVEA", &format!("RW{}, @RW{}+{}", reg, reg, sym));
                    } else {
                        self.emit("MOVW", &format!("A, #{}", sym));
                        self.emit("ADDW", &format!("A, RW{}", reg));
                        if (0..=15).contains(&d) {
                            self.emit("MOVN", &format!("A, #{}", d));
                            self.emit("ADDW", "A");
                        } else {
                            self.emit("ADDW", &format!("A, #{}", d));
                        }
                        self.emit("MOVW", &format!("RW{}, A", reg));
                    }
                }
                self.reuse_ok = false;
                self.unbump(2);
                self.emit("MOVW", &format!("A, RW{}", regs[0]));
                self.emit("MOVW", &format!("A, RW{}", regs[1]));
            }
            (Some(a), None) => {
                self.emit("MOVW", &format!("A, #{}", a));
                self.address_of(r);
            }
            (None, None) => {
                match self.pre_dst.take() {
                    Some(sc) => self.emit("MOVW", &format!("A, RW{}", sc)),
                    None => self.address_of(l),
                }
                self.address_of(r);
            }
        }
        self.use_reg(0);
        self.rw0_count();
        self.emit("MOVW", &format!("RW0, #{}", sz));
        // a parameter is addressed through DTB (as the original does)
        // a union is copied through DTB wherever it is
        let union = matches!(&l.ty.kind, crate::ast::TyKind::Tag(t) if t.borrow().kind == crate::ast::TagKind::Union);
        let d = if self.in_frame(l) && !is_param(l) && !union { "SPB" } else { "DTB" };
        let sr = if self.in_frame(r) && !is_param(r) && !union { "SPB" } else { "DTB" };
        self.emit("MOVSI", &format!("{}, {}", d, sr));
    }

    fn incdec_stmt(&mut self, inc: bool, x: &Expr) {
        if x.ty.is_float() {
            let one = Expr { kind: ExprKind::FConst(1.0), ty: x.ty.unqual(), line: x.line };
            self.assign(Some(if inc { BinOp::Add } else { BinOp::Sub }), x, &one, false);
            return;
        }
        if let ExprKind::Member(_, _, _, Some(_)) = &x.kind {
            if x.ty.size(&self.m) == 4 {
                if let Some(f) = self.field_access(x).filter(|f| f.bytes == 4) {
                    // (the unit's address is re-formed by the store)
                    let one = Expr { kind: ExprKind::Const(1), ty: Ty::base(Base::ULong), line: x.line };
                    let _ = f;
                    self.store_bitfield(x, Some(if inc { BinOp::Add } else { BinOp::Sub }), &one);
                    return;
                }
            }
            // old value, the other bits, then the new value merged in
            self.load_bitfield(x);
            let r0 = self.to_reg();
            self.bump(1);
            let f = match self.field_access(x) {
                Some(f) => f,
                None => return,
            };
            self.load_unit(&f);
            let bits = f.bytes * 8;
            let mask: i64 = ((1i64 << f.w) - 1) << f.bo;
            let inv: i64 = !mask & ((1i64 << bits) - 1);
            if f.bytes == 1 {
                self.emit("AND", &format!("A, #{}", inv as u8));
            } else {
                self.emit("ANDW", &format!("A, #{}", inv as u16 as i16));
            }
            let r1 = self.to_reg();
            self.unbump(1);
            self.emit("MOVW", &format!("A, RW{}", r0));
            let op = if inc { "ADD" } else { "SUB" };
            if f.bytes == 1 {
                self.emit(op, "A, #1");
            } else {
                self.emit(&format!("{}W", op), "A, #1");
            }
            self.field_insert(&f, false);
            self.emit("ORW", &format!("A, RW{}", r1));
            self.store_mem(&f.mem, &Ty::base(if f.bytes == 1 { Base::UChar } else { Base::UInt }));
            return;
        }
        let sz = x.ty.size(&self.m);
        let step = if x.ty.is_ptr() { x.ty.pointee().map(|t| t.size(&self.m)).unwrap_or(1) } else { 1 };
        if step == 1 && self.elem_rmw(if inc { BinOp::Add } else { BinOp::Sub }, x, None) {
            return;
        }
        if step == 1 && sz == 4 && !x.ty.is_ptr() {
            let one = Expr { kind: ExprKind::Const(1), ty: Ty::base(Base::Long), line: x.line };
            if self.elem_shared_rmw(if inc { BinOp::Add } else { BinOp::Sub }, x, &one) {
                return;
            }
        }
        if step == 1 && (sz <= 2 || sz == 4 && !x.ty.is_ptr()) && self.rt == 0 && x.ty.q & Q_VOLATILE == 0 {
            let bop = if inc { BinOp::Add } else { BinOp::Sub };
            if sz == 2 {
                let one = Expr { kind: ExprKind::Const(1), ty: Ty::base(Base::Int), line: x.line };
                if self.indexed_rmw(bop, x, &one) {
                    return;
                }
            } else if sz == 4 && !x.ty.is_struct() && !x.ty.is_ptr() {
                let one = Expr { kind: ExprKind::Const(1), ty: Ty::base(Base::Long), line: x.line };
                if self.indexed_rmw(bop, x, &one) {
                    return;
                }
            } else if sz == 1 && self.incdec_prefix {
                // a prefix ++/-- on a byte: as += 1
                let one = Expr { kind: ExprKind::Const(1), ty: Ty::base(Base::Int), line: x.line };
                if self.indexed_rmw(bop, x, &one) {
                    return;
                }
            } else if sz == 1 && self.byte_postinc(inc, x) {
                return;
            } else if let Some((sym, off, 0)) = self.sym_offset(x) {
                // a byte: loaded first, then the address
                if off.ty.size(&self.m) == 2 {
                    self.use_reg(0);
                    self.use_reg(1);
                    match self.mem_operand(strip_casts(off)).filter(|_| strip_casts(off).ty.size(&self.m) == 2) {
                        Some(m) => self.emit("MOVW", &format!("RW0, {}", m.fmt())),
                        None => {
                            self.ev(off);
                            self.emit("MOVW", "RW0, A");
                        }
                    }
                    let mv = if x.ty.is_signed() { "MOVX" } else { "MOV" };
                    self.emit(mv, &format!("A, @RW0+{}", sym));
                    self.emit("MOVW", "RW1, A");
                    self.emit("MOVEA", &format!("RW0, @RW0+{}", sym));
                    self.emit("MOVW", "A, RW1");
                    self.emit("MOVN", "A, #1");
                    self.emit(rmw_ins(bop, 2), "A");
                    self.store_mem(&Mem::Reg(0, 0), &x.ty);
                    return;
                }
            }
        }
        if let Some(m) = self.mem_operand(x) {
            // (a signed byte in a register: stepped in A, extended again)
            if let (Mem::Rv(r), true) = (&m, step == 1 && sz == 1 && x.ty.is_signed() && self.level() >= 1 && std::env::var("NOSCHINC").is_err()) {
                self.emit("MOVW", &format!("A, VW{}", r));
                self.emit("MOVN", "A, #1");
                self.emit(if inc { "ADDW" } else { "SUBW" }, "A");
                self.emit0("EXT");
                self.emit("MOVW", &format!("VW{}, A", r));
                return;
            }
            // (a local in a register: a word)
            let sz = if matches!(m, Mem::Rv(_)) { 2 } else { sz };
            if step == 1 {
                let s = match sz {
                    1 => "",
                    4 => "L",
                    _ => "W",
                };
                self.emit(&format!("{}{}", if inc { "INC" } else { "DEC" }, s), &m.fmt());
                return;
            }
            self.load_const(step as i64, 2, false);
            self.emit(if inc { "ADDW" } else { "SUBW" }, &format!("{}, A", m.fmt()));
            return;
        }
        let m = self.rmw_address(x);
        // (through a far address register: loaded, stepped, stored)
        if matches!(m, Mem::RegL(..)) && sz <= 2 && std::env::var("NORLINC").is_err() {
            let ty = x.ty.unqual();
            self.load_mem(&m, &ty);
            self.load_const(step as i64, 2, false);
            self.emit(if inc { "ADDW" } else { "SUBW" }, "A");
            self.store_mem(&m, &ty);
            return;
        }
        if step != 1 {
            self.load_const(step as i64, 2, false);
            self.emit(if inc { "ADDW" } else { "SUBW" }, &format!("{}, A", m.fmt()));
            return;
        }
        let s = match sz {
            1 => "",
            4 => "L",
            _ => "W",
        };
        self.emit(&format!("{}{}", if inc { "INC" } else { "DEC" }, s), &m.fmt());
    }

    /// A += step / A -= step on a word.
    fn step_word(&mut self, inc: bool, step: i64) {
        let ins = if inc { "ADDW" } else { "SUBW" };
        if (0..=15).contains(&step) {
            self.emit("MOVN", &format!("A, #{}", step));
            self.emit(ins, "A");
        } else {
            self.emit(ins, &format!("A, #{}", step));
        }
    }

    fn incdec_value(&mut self, inc: bool, pre: bool, x: &Expr) {
        if x.ty.is_float() {
            if !pre {
                self.emit("???", "float x++ value");
                return;
            }
            let one = Expr { kind: ExprKind::FConst(1.0), ty: x.ty.unqual(), line: x.line };
            self.assign(Some(if inc { BinOp::Add } else { BinOp::Sub }), x, &one, true);
            return;
        }
        let sz = x.ty.size(&self.m);
        // a pointer steps by the size of what it points to
        let step = if x.ty.is_ptr() { x.ty.pointee().map(|t| t.size(&self.m)).unwrap_or(1) as i64 } else { 1 };
        if sz == 4 {
            if let Some(m) = self.mem_operand(x) {
                // a long: the value kept in a long register (RW2/RW3 not
                // used: the next is RL2)
                let lt = x.ty.clone();
                let r = match self.rt { 0 => 0, 1..=4 => 4, r => r + (r & 1) };
                self.use_reg(r);
                self.use_reg(next_reg(r));
                let rl = format!("RL{}", r / 2);
                match (pre, inc) {
                    (false, true) => {
                        self.load_mem(&m, &lt);
                        self.emit("MOVL", &format!("{}, A", rl));
                        self.load_const(step, 4, false);
                        self.emit("ADDL", &format!("A, {}", rl));
                    }
                    (false, false) => {
                        self.load_mem(&m, &lt);
                        self.emit("MOVL", &format!("{}, A", rl));
                        self.emit("MOVL", &format!("A, {}", rl));
                        self.emit("SUBL", &format!("A, #{}", step));
                    }
                    (true, true) => {
                        self.load_const(step, 4, false);
                        self.emit("ADDL", &format!("A, {}", m.fmt()));
                        self.emit("MOVL", &format!("{}, A", rl));
                        self.emit("MOVL", &format!("A, {}", rl));
                    }
                    (true, false) => {
                        self.load_mem(&m, &lt);
                        self.emit("SUBL", &format!("A, #{}", step));
                        self.emit("MOVL", &format!("{}, A", rl));
                        self.emit("MOVL", &format!("A, {}", rl));
                    }
                }
                self.store_mem(&m, &lt);
                self.emit("MOVL", &format!("A, {}", rl));
                return;
            }
        }
        if sz <= 2 && self.mem_operand(x).is_none() && self.split_ok(x) {
            let (m, h, b) = self.split_elem(x).unwrap();
            let sbyte = sz == 1 && x.ty.is_signed();
            if pre {
                self.load_mem(&m, &x.ty);
                if sz == 1 && step == 1 && !sbyte {
                    self.emit(if inc { "ADD" } else { "SUB" }, "A, #1");
                } else {
                    self.step_word(inc, step);
                    if sbyte {
                        self.emit0("EXT");
                    }
                }
                self.emit("MOVW", &format!("RW{}, A", h));
            } else if sz == 2 && matches!(m, Mem::Reg(r, _) if r as usize == h) {
                self.emit("MOVW", &format!("RW{}, {}", h, m.fmt()));
            } else {
                self.load_mem(&m, &x.ty);
                self.emit("MOVW", &format!("RW{}, A", h));
            }
            let st = self.split_store(&b);
            self.emit("MOVW", &format!("A, RW{}", h));
            if !pre {
                self.step_word(inc, step);
            }
            self.store_mem(&st, &x.ty);
            self.emit("MOVW", &format!("A, RW{}", h));
            return;
        }
        if sz <= 2 && self.mem_operand(x).is_none() {
            // through a pointer: the address in a register, the value in
            // the next one
            let saved = self.rt;
            let m = self.rmw_address(x);
            if let Mem::Reg(r, _) = m {
                self.rt = next_reg(r as usize);
            }
            let v = self.rt;
            self.load_mem(&m, &x.ty);
            if pre {
                if sz == 1 && step == 1 {
                    self.emit(if inc { "ADD" } else { "SUB" }, "A, #1");
                } else {
                    self.step_word(inc, step);
                }
                self.use_reg(v);
                self.emit("MOVW", &format!("RW{}, A", v));
                self.emit("MOVW", &format!("A, RW{}", v));
            } else {
                self.use_reg(v);
                self.emit("MOVW", &format!("RW{}, A", v));
                if sz == 1 {
                    self.emit("MOVW", &format!("A, RW{}", v));
                }
                self.step_word(inc, step);
            }
            self.store_mem(&m, &x.ty);
            self.emit("MOVW", &format!("A, RW{}", v));
            self.rt = saved;
            return;
        }
        if let Some(Mem::Rv(r)) = self.mem_operand(x).filter(|m| std::env::var("NOPOSTINCRV").is_err() && self.level() >= 1 && !pre && sz <= 2 && step == 1 && matches!(m, Mem::Rv(_))) {
            // x++ on a register local: read, then stepped in place
            self.use_reg(r as usize);
            self.emit("MOVW", &format!("A, VW{}", r));
            self.emit(if inc { "INCW" } else { "DECW" }, &format!("VW{}", r));
            return;
        }
        if let Some(m) = self.mem_operand(x).filter(|m| std::env::var("NOPOSTINCG").is_err() && self.level() >= 1 && !pre && sz <= 2 && step == 1 && matches!(m, Mem::Sym(..))) {
            // x++ on a global: read, then stepped in place
            self.load_mem(&m, &x.ty);
            let s = if sz == 1 { "" } else { "W" };
            self.emit(&format!("{}{}", if inc { "INC" } else { "DEC" }, s), &m.fmt_pref());
            return;
        }
        if let Some(m) = self.mem_operand(x).filter(|m| std::env::var("NOPREINCW").is_err() && self.level() >= 1 && pre && sz == 2 && step == 1 && x.ty.is_integer() && !matches!(m, Mem::Rv(_))) {
            // ++x on a word in memory: stepped in place, then read
            self.emit(if inc { "INCW" } else { "DECW" }, &m.fmt_pref());
            self.load_mem(&m, &x.ty);
            return;
        }
        if let Some(m) = self.mem_operand(x).filter(|_| !pre && sz <= 2) {
            // x++: the old value kept in a register
            self.load_mem(&m, &x.ty);
            let r = self.to_reg();
            if sz == 1 {
                self.emit("MOVW", &format!("A, RW{}", r));
            }
            self.step_word(inc, step);
            self.store_mem(&m, &x.ty);
            self.emit("MOVW", &format!("A, RW{}", r));
            return;
        }
        if let Some(m) = self.mem_operand(x) {
            self.load_mem(&m, &x.ty);
            if sz == 1 {
                self.emit(if inc { "ADD" } else { "SUB" }, "A, #1");
            } else {
                self.step_word(inc, step);
            }
            self.use_reg(0);
            self.emit("MOVW", "RW0, A");
            self.emit("MOVW", "A, RW0");
            self.store_mem(&m, &x.ty);
            self.emit("MOVW", "A, RW0");
            let _ = pre;
        }
    }

    // ------------------------------------------------------------ calls

    fn call(&mut self, e: &Expr) {
        if let ExprKind::Call(f, args) = &e.kind {
            let mut bytes = 0u32;
            // arguments up to the last one holding a call are evaluated
            // first, left to right, each kept in a register (the last
            // argument is pushed at once)
            let has_call = |a: &Expr| {
                let mut c = false;
                crate::ast::walk_expr(a, &mut |x| c |= matches!(x.kind, ExprKind::Call(..)));
                c
            };
            let n = args.len();
            let member_call = |g: &Self, a: &Expr| match &strip_casts(a).kind {
                ExprKind::Member(b, _, _, None) if g.ctemp(b).is_some() => Some(strip_casts(b) as *const Expr),
                _ => None,
            };
            let saved = match args.iter().rposition(|a| has_call(a)) {
                Some(c) if c + 1 == n => c,
                Some(c) if member_call(self, &args[c]).is_some() && args[..c].iter().all(|a| !has_call(a)) => {
                    if let ExprKind::Member(b, ..) = &strip_casts(&args[c]).kind {
                        self.call(strip_casts(b));
                        self.ctemp_made.push(strip_casts(b) as *const Expr);
                    }
                    0
                }
                Some(c) => c + 1,
                None => 0,
            };
            let saved = if args[..saved].iter().all(|a| !a.ty.is_struct() && a.ty.size(&self.m) <= 2) { saved } else { 0 };
            let rt0 = self.rt;
            // an indirect call: the target into RL0 before the arguments
            // (a pointer in memory is called through directly)
            let direct = matches!(&f.kind, ExprKind::Addr(x) if matches!(x.kind, ExprKind::Var(_)));
            let mut target_first = false;
            let mut target_mem = None;
            if !direct && saved == 0 {
                // (*p)() is p()
                let mut fv = strip_casts(f);
                // &*p: p
                if let ExprKind::Addr(x) = &fv.kind {
                    if let ExprKind::Deref(y) = &x.kind {
                        fv = strip_casts(y);
                    }
                }
                let var = matches!(fv.kind, ExprKind::Var(_));
                match self.mem_operand(fv).filter(|_| var) {
                    Some(m @ Mem::Sym(..)) => target_mem = Some(m),
                    _ if rt0 != 0 => {}
                    _ if self.m.far_code => {
                        self.ev(f);
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.rt = 4;
                        target_first = true;
                    }
                    _ => {
                        // near code: the target in RW0
                        self.ev(f);
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.rt = 1;
                        target_first = true;
                    }
                }
            }
            let mut regs = vec![];
            for a in &args[..saved] {
                let r = self.rt;
                let sz = a.ty.size(&self.m);
                let sa = strip_casts(a);
                let mut done = false;
                if sz == 2 && sa.ty.size(&self.m) == 2 && member_call(self, sa).is_some() {
                    if let ExprKind::Member(_, _, 0, None) = &sa.kind {
                        let m = self.address_operand(sa);
                        self.use_reg(r);
                        self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                        done = true;
                    }
                }
                if done {
                } else if sz == 2 && sa.ty.size(&self.m) == 2 {
                    if let Some(m) = self.mem_operand(sa) {
                        self.use_reg(r);
                        self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                        done = true;
                    } else if let Some((pb, d)) = ptr_disp(sa).filter(|(pb, _)| !pb.ty.is_far_ptr(&self.m)) {
                        if let Some(pm) = self.mem_operand(pb) {
                            // the pointer into the register, then the value
                            self.use_reg(r);
                            self.emit("MOVW", &format!("RW{}, {}", r, pm.fmt()));
                            self.emit("MOVW", &format!("RW{}, {}", r, Mem::Reg(r as u8, d).fmt()));
                            done = true;
                        }
                    }
                    if done {
                    } else if matches!(sa.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None)) {
                        let m = self.address_operand(sa);
                        if let Mem::Reg(k, _) = m {
                            if k as usize == r {
                                self.emit("MOVW", &format!("RW{}, {}", r, m.fmt()));
                                done = true;
                            }
                        }
                        if !done {
                            self.load_mem(&m, &sa.ty);
                            self.to_reg();
                            done = true;
                        }
                    }
                }
                if !done {
                    if sz == 1 {
                        let t = a.ty.clone();
                        self.narrow_loads = true;
                        self.ev_narrow(a, &t);
                        self.narrow_loads = false;
                    } else {
                        self.ev(a);
                    }
                    self.to_reg();
                }
                // a computed byte of the other signedness: converted when pushed
                let conv = match &a.kind {
                    ExprKind::Cast(x, _) if sz == 1 && x.ty.size(&self.m) == 1 && x.ty.is_signed() != a.ty.is_signed()
                        && (!is_load(x) || matches!(x.kind, ExprKind::Member(_, _, _, Some(_)))) =>
                    {
                        Some(if a.ty.is_signed() { "EXT" } else { "ZEXT" })
                    }
                    _ => None,
                };
                regs.push((r, conv));
                self.bump(1);
            }
            // far data: a far element (or its address) as an argument: its
            // index first, kept in RL0 (RL2 when a struct is copied)
            let mut pre_idx: Option<(*const Expr, String, usize, i32, bool)> = None;
            if self.m.far_data && !self.f16 && saved == 0 && !target_first && self.rt == 0 {
                let m = self.m.clone();
                fn far_arg<'a>(a: &'a Expr, m: &Model) -> Option<(String, &'a Expr, i32, bool)> {
                    let sa = strip_casts(a);
                    if sa.ty.is_struct() || sa.ty.is_float() {
                        return None;
                    }
                    if let Some((sym, idx, d)) = far_indexed(sa, m) {
                        return Some((sym, idx, d, true));
                    }
                    if sa.ty.is_far_ptr(m) {
                        if let ExprKind::Bin(BinOp::Add, x, i) = &sa.kind {
                            if let ExprKind::Addr(v) = &x.kind {
                                if let ExprKind::Var(vv) = &v.kind {
                                    let vb = vv.borrow();
                                    if const_of(i).is_none() {
                                        if vb.global {
                                            return Some((format!("_{}", vb.name), i.as_ref(), 0, false));
                                        }
                                        if vb.storage != Storage::Static {
                                            // (a local array: its frame object)
                                            return Some((format!("\u{5}{}", v.as_ref() as *const Expr as usize), i.as_ref(), 0, false));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // a local array's element
                    if let ExprKind::Deref(p) = &sa.kind {
                        let (b, d) = split_disp(p);
                        if let ExprKind::Bin(BinOp::Add, x, i) = &b.kind {
                            if let ExprKind::Addr(v) = &strip_casts(x).kind {
                                if let ExprKind::Var(vv) = &v.kind {
                                    let vb = vv.borrow();
                                    if !vb.global && vb.storage != Storage::Static && const_of(i).is_none() && b.ty.is_far_ptr(m) {
                                        return Some((format!("\u{5}{}", v.as_ref() as *const Expr as usize), i.as_ref(), d, true));
                                    }
                                }
                            }
                        }
                    }
                    None
                }
                let mut cands: Vec<_> = args.iter().filter_map(|a| far_arg(a, &m).map(|c| (a as *const Expr, c))).collect();
                // (several: the one whose index calls a helper)
                if cands.len() > 1 {
                    let h: Vec<_> = cands.iter().filter(|c| calls_helper(c.1 .1)).cloned().collect();
                    if h.len() == 1 {
                        cands = h;
                    }
                }
                // (an index scaled by a power of two is computed in place,
                // unless another argument reads a far variable: then kept
                // unscaled)
                fn pow2(i: &Expr) -> Option<(&Expr, u32)> {
                    match &strip_casts(i).kind {
                        ExprKind::Bin(BinOp::Mul, x, k) => const_of(k).filter(|c| *c > 1 && c & (c - 1) == 0).map(|c| (x.as_ref(), c.trailing_zeros())),
                        _ => None,
                    }
                }
                let other_far = |g: &mut Self, skip: *const Expr| {
                    let mut f = false;
                    for a in args.iter().filter(|a| !std::ptr::eq(*a, skip)) {
                        // (an address taken reads nothing)
                        let mut addr: Vec<*const Expr> = vec![];
                        crate::ast::walk_expr(a, &mut |x| {
                            if let ExprKind::Addr(y) = &x.kind {
                                addr.push(y.as_ref() as *const Expr);
                            }
                        });
                        crate::ast::walk_expr(a, &mut |x| {
                            if addr.contains(&(x as *const Expr)) {
                                return;
                            }
                            if let ExprKind::Var(v) = &x.kind {
                                let vb = v.borrow();
                                f |= vb.global && !x.ty.is_array() && x.ty.q & (Q_IO | Q_NEAR | Q_DIRECT) == 0;
                            }
                        });
                    }
                    let _ = g;
                    f
                };
                let ok = cands.len() == 1 && (args.len() > 1 || std::env::var("PREIDX1").is_ok()) && !has_call(cands[0].1 .1) && (pow2(cands[0].1 .1).is_none() || other_far(self, cands[0].0) && !cands[0].1 .0.starts_with('\u{5}'));
                if ok {
                    let (ap, (sym, idx, d, val)) = (cands[0].0, cands[0].1.clone());
                    let r = if args.iter().any(|a| a.ty.is_struct()) { 4 } else { 0 };
                    let sh = pow2(idx);
                    let idx = sh.map_or(idx, |(x, _)| x);
                    self.pre_shift = sh.map(|(_, k)| k);
                    self.ev(idx);
                    self.use_reg(r);
                    self.use_reg(r + 1);
                    self.emit("MOVL", &format!("RL{}, A", r / 2));
                    self.taken_mask |= 3 << r;
                    pre_idx = Some((ap, sym, r, d, val));
                }
            }
            for a in args[saved..].iter().rev() {
                let sz = a.ty.size(&self.m);
                if let Some((ap, sym, r, d, val)) = pre_idx.clone().filter(|p| std::ptr::eq(p.0, a)) {
                    let _ = ap;
                    self.taken_mask &= !(3 << r);
                    if let Some(k) = self.pre_shift.take() {
                        self.emit("MOVL", &format!("A, RL{}", r / 2));
                        self.shift_n("LSLL", k);
                        self.emit("ADDL", &format!("A, #{}", sym));
                    } else if let Some(p) = sym.strip_prefix('\u{5}') {
                        // a local array: its address above the user stack's bank
                        let x = unsafe { &*(p.parse::<usize>().unwrap() as *const Expr) };
                        let Some(Mem::Frame(o)) = self.mem_operand(x) else { unreachable!() };
                        self.emit("MOV", "A, USB");
                        self.emit("MOVEA", &format!("A, {}", Mem::Frame(o).fmt()));
                        self.emit("ADDL", &format!("A, RL{}", r / 2));
                    } else {
                        self.emit("MOVL", &format!("A, #{}", sym));
                        self.emit("ADDL", &format!("A, RL{}", r / 2));
                    }
                    if val {
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        let sa = strip_casts(a);
                        self.load_mem(&Mem::RegL(0, d), &sa.ty);
                    } else if d != 0 {
                        self.emit("ADDL", &format!("A, #{}", d));
                    }
                    if sz == 4 {
                        self.emit("PUSHW", "AH");
                        self.emit("PUSHW", "A");
                        bytes += 4;
                    } else {
                        self.emit("PUSHW", "A");
                        bytes += 2;
                    }
                    continue;
                }
                if a.ty.is_struct() && !self.in_frame(a) && self.ctemp(a).is_none() && self.obj_far(a) {
                    // a far struct: copied from its bank
                    let n = (sz + 1) & !1;
                    let named = self.far_object_parts(a);
                    if let Some((sym, d)) = named {
                        // (the bank pass loads ADB for it)
                        self.emit("\u{1}BANK", &format!("ADB:{}", sym));
                        self.emit("ADDSP", &format!("#-{}", n));
                        self.emit("MOVW", "A, SP");
                        self.emit("MOVW", &format!("A, #{}", fmt_sym_off(&sym, d as i64)));
                    } else {
                        // (a member's offset as the displacement)
                        let (mut base, mut off) = (a, 0u32);
                        while let ExprKind::Member(b, _, o, None) = &base.kind {
                            if !self.obj_far(b) || ptr_disp(b).is_none() && !matches!(b.kind, ExprKind::Member(..)) {
                                break;
                            }
                            base = b;
                            off += *o as u32;
                        }
                        self.far_address(base, None);
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.emit0("SWAPW");
                        self.emit("MOV", "ADB, A");
                        self.emit("ADDSP", &format!("#-{}", n));
                        self.emit("MOVW", "A, SP");
                        self.emit("MOVEA", &if off == 0 { "A, @RW0".to_string() } else { format!("A, @RW0+{}", off) });
                    }
                    self.use_reg(0);
                    self.rw0_count();
                    self.emit("MOVW", &format!("RW0, #{}", sz));
                    self.emit("MOVSI", "SPB, ADB");
                    bytes += n;
                    continue;
                }
                if a.ty.is_struct() {
                    let n = (sz + 1) & !1;
                    let pd = if self.in_frame(a) { None } else { ptr_disp(a).filter(|(pe, _)| !pe.ty.is_far_ptr(&self.m)) };
                    if let Some((pe, d)) = pd {
                        if let Some(sym) = self.sym_address(pe) {
                            self.emit("ADDSP", &format!("#-{}", n));
                            self.emit("MOVW", "A, SP");
                            let at = match d {
                                0 => sym,
                                d if d < 0 => format!("{}{}", sym, d),
                                d => format!("{}+{}", sym, d),
                            };
                            self.emit("MOVW", &format!("A, #{}", at));
                        } else if let Some((r, gsym)) = (|| {
                            // (a row kept for an if: the element's address by
                            // MOVEA into RW5, RW4 left for RW0)
                            if std::env::var("NOCSBELSA").is_err() && self.level() >= 1 {
                                if let ExprKind::Bin(BinOp::Add, x, y) = &strip_casts(pe).kind {
                                    for (g, o) in [(x, y), (y, x)] {
                                        if let (ExprKind::Var(v), Some(gs)) = (&strip_casts(o).kind, if matches!(&strip_casts(g).kind, ExprKind::Addr(_)) { self.sym_address(g) } else { None }) {
                                            if &*v.borrow().name == ".csb" && crate::opt::CSB_ELSE.with(|m| m.borrow().contains(&std::rc::Rc::as_ptr(v))) {
                                                if let Some(Mem::Rv(r)) = self.mem_operand(strip_casts(o)) {
                                                    if r < 4 {
                                                        return Some((r, gs));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            None
                        })() {
                            self.use_reg(5);
                            self.emit("MOVEA", &format!("RW5, @VW{}+{}", r, gsym));
                            self.emit("ADDSP", &format!("#-{}", n));
                            self.emit("MOVW", "A, SP");
                            self.emit("MOVEA", &format!("A, {}", Mem::Reg(5, d).fmt()));
                        } else {
                            // the struct's pointer first
                            self.use_reg(0);
                            match self.mem_operand(pe) {
                                Some(m) => self.emit("MOVW", &format!("RW0, {}", m.fmt())),
                                None => {
                                    self.ev(pe);
                                    self.emit("MOVW", "RW0, A");
                                }
                            }
                            self.emit("ADDSP", &format!("#-{}", n));
                            self.emit("MOVW", "A, SP");
                            self.emit("MOVEA", &format!("A, {}", Mem::Reg(0, d).fmt()));
                        }
                    } else if let Some(t) = self.ctemp(a) {
                        self.call(strip_casts(a));
                        self.emit("ADDSP", &format!("#-{}", n));
                        self.emit("MOVW", "A, SP");
                        self.emit("MOVEA", &format!("A, {}", Mem::Frame(t).fmt()));
                    } else {
                        self.emit("ADDSP", &format!("#-{}", n));
                        self.emit("MOVW", "A, SP");
                        self.address_of(a);
                    }
                    self.use_reg(0);
                    self.rw0_count();
                    self.emit("MOVW", &format!("RW0, #{}", sz));
                    let src = if self.in_frame(a) || self.ctemp(a).is_some() { "SPB" } else { "DTB" };
                    self.emit("MOVSI", &format!("SPB, {}", src));
                    if self.level() >= 1 {
                        // optimized: RW0 kept in RW4 over the copy
                        let pos = self.out.iter().rposition(|l| matches!(l, Line::Ins(o, x) if o == "ADDSP" && *x == format!("#-{}", n)));
                        if let Some(p) = pos {
                            self.out.insert(p + 1, Line::Ins("MOVW".into(), "RW4, RW0".into()));
                            self.use_reg(4);
                            self.emit("MOVW", "RW0, RW4");
                        }
                    }
                    bytes += n;
                    continue;
                }
                // a byte of the other signedness: a load read as the
                // parameter's type, a computed byte converted
                let resign = match &a.kind {
                    ExprKind::Cast(x, _) if sz == 1 && x.ty.size(&self.m) == 1 && x.ty.is_signed() != a.ty.is_signed() => Some(x.as_ref()),
                    _ => None,
                };
                if let Some(y) = byte_retype(a, &a.ty, &self.m).filter(|_| sz == 1) {
                    self.ev(&y);
                } else if let Some(x) = resign.filter(|x| !is_load(x) || matches!(x.kind, ExprKind::Member(_, _, _, Some(_)))) {
                    self.ev(x);
                    self.emit0(if a.ty.is_signed() { "EXT" } else { "ZEXT" });
                } else if sz == 1 {
                    let t = a.ty.clone();
                    self.narrow_loads = true;
                    // (RL0 held for a later argument: the working long RL2)
                    let held = pre_idx.as_ref().map_or(false, |p| p.2 == 0) && self.taken_mask & 3 != 0 && self.rt == 0;
                    if held {
                        self.rt = 4;
                    }
                    self.ev_narrow(a, &t);
                    if held {
                        self.rt = 0;
                    }
                    self.narrow_loads = false;
                } else {
                    let held = pre_idx.as_ref().map_or(false, |p| p.2 == 0) && self.taken_mask & 3 != 0 && self.rt == 0;
                    if held {
                        self.rt = 4;
                    }
                    self.ev(a);
                    if held {
                        self.rt = 0;
                    }
                }
                if sz == 4 {
                    self.emit("PUSHW", "AH");
                    self.emit("PUSHW", "A");
                    bytes += 4;
                } else {
                    self.emit("PUSHW", "A");
                    bytes += 2;
                }
            }
            for (r, conv) in regs.into_iter().rev() {
                self.emit("MOVW", &format!("A, RW{}", r));
                if let Some(c) = conv {
                    self.emit0(c);
                }
                self.emit("PUSHW", "A");
                bytes += 2;
            }
            self.rt = rt0;
            if let Some(t) = self.ctemp(e) {
                // the result's temporary
                self.emit("MOVEA", &format!("A, {}", Mem::Frame(t).fmt()));
            }
            let c = self.user_call_op();
            if target_first {
                self.emit(c, if self.m.far_code { "@RL0" } else { "@RW0" });
            } else if let Some(m) = target_mem {
                self.emit(c, &format!("@{}", m.fmt()));
            } else {
            match &f.kind {
                ExprKind::Addr(x) if matches!(x.kind, ExprKind::Var(_)) => {
                    if let ExprKind::Var(v) = &x.kind {
                        let n = format!("_{}", v.borrow().name);
                        self.emit(c, &n);
                    }
                }
                _ => {
                    self.ev(f);
                    if self.m.far_code {
                        self.use_reg(0);
                        self.use_reg(1);
                        self.emit("MOVL", "RL0, A");
                        self.emit(c, "@RL0");
                    } else {
                        // near code: through RW0
                        self.use_reg(0);
                        self.emit("MOVW", "RW0, A");
                        self.emit(c, "@RW0");
                    }
                }
            }
            }
            if bytes == 2 && (e.ty.size(&self.m) < 4 || e.ty.is_struct()) {
                // (a long or float result is in AH too)
                self.emit("POPW", "AH");
            } else if bytes > 0 {
                self.emit("ADDSP", &format!("#{}", bytes));
            }
        }
    }
}

// ---------------------------------------------------------------- helpers

#[derive(Clone)]
struct Field {
    mem: Mem,
    bytes: u32,
    bo: u32,
    w: u32,
    signed: bool,
}

/// An unsigned byte loaded with MOV (zero-extended), possibly promoted.
fn is_ubyte_load(e: &Expr) -> bool {
    let x = match &e.kind {
        ExprKind::Cast(x, _) => x.as_ref(),
        _ => e,
    };
    x.ty.size(&Model::default()) == 1 && !x.ty.is_signed() && x.ty.is_integer()
        && matches!(x.kind, ExprKind::Var(_) | ExprKind::Member(_, _, _, None) | ExprKind::Deref(_))
}

/// Strips every conversion.
fn strip_all_casts(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Cast(x, _) => strip_all_casts(x),
        _ => e,
    }
}

/// Strips implicit conversions.
fn strip_casts(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Cast(x, true) => strip_casts(x),
        _ => e,
    }
}

/// &sym + idx: a far element's address with a computed index.
fn far_elem_addr<'e>(e: &'e Expr, m: &Model) -> Option<(String, &'e Expr)> {
    if !e.ty.is_far_ptr(m) {
        return None;
    }
    let ExprKind::Bin(BinOp::Add, x, i) = &e.kind else { return None };
    let ExprKind::Addr(v) = &x.kind else { return None };
    let ExprKind::Var(vv) = &v.kind else { return None };
    let vb = vv.borrow();
    (vb.global && const_of(i).is_none()).then(|| (format!("_{}", vb.name), i.as_ref()))
}

/// *(&sym + idx + d) with a far pointer and a computed index.
#[derive(Clone)]
enum FarBase {
    Sym(String),
    Frame(i32),
    Ptr(Mem),
}

/// `*(&sym + row + col + d)`: a row and a column of a global.
fn far_rowcol(e: &Expr) -> Option<(String, &Expr, &Expr, i32)> {
    let ExprKind::Deref(p) = &e.kind else { return None };
    let (p0, d) = split_disp(p);
    let ExprKind::Bin(BinOp::Add, x, col) = &p0.kind else { return None };
    let (x0, d2) = split_disp(strip_casts(x));
    let ExprKind::Bin(BinOp::Add, a, row) = &x0.kind else { return None };
    let ExprKind::Addr(v) = &a.kind else { return None };
    let ExprKind::Var(var) = &v.kind else { return None };
    let vb = var.borrow();
    if !vb.global || const_of(row).is_some() || const_of(col).is_some() {
        return None;
    }
    Some((format!("_{}", vb.name), &**row, &**col, d + d2))
}

fn p_far(e: &Expr, m: &Model) -> bool {
    matches!(&e.kind, ExprKind::Deref(p) if p.ty.is_far_ptr(m))
}

fn far_indexed<'e>(e: &'e Expr, m: &Model) -> Option<(String, &'e Expr, i32)> {
    if let ExprKind::Member(b, _, off, None) = &e.kind {
        return far_indexed(b, m).map(|(s, i, d)| (s, i, d + *off as i32));
    }
    if let ExprKind::Deref(p) = &e.kind {
        if !p.ty.is_far_ptr(m) {
            return None;
        }
        let (b, d) = split_disp(p);
        if let ExprKind::Bin(BinOp::Add, a, i) = &b.kind {
            if let ExprKind::Addr(x) = &a.kind {
                if let ExprKind::Var(v) = &x.kind {
                    let vb = v.borrow();
                    if vb.global && const_of(i).is_none() {
                        return Some((format!("_{}", vb.name), i, d));
                    }
                }
            }
        }
    }
    None
}

/// `l = c ? a : b` becomes an if/else of two stores.
fn cond_distributes(l: &Expr, r: &Expr) -> bool {
    // only a ?: of the target's own type (no conversion), stored to a
    // variable; otherwise it goes through a frame temporary
    matches!(r.kind, ExprKind::Cond(..)) && matches!(l.kind, ExprKind::Var(_))
}

/// ?: values that need a frame temporary: their sizes, in source order.
/// A temporary has the size of the ?: value itself; a spill slot follows
/// its ?: temporary.
/// A statement that generates nothing.
fn stmt_empty(s: &Stmt) -> bool {
    match s {
        Stmt::Empty(_) => true,
        Stmt::Block(v, _, _) => v.iter().all(stmt_empty),
        _ => false,
    }
}

/// An expression without side effects (no calls, stores or volatile reads).
/// A break or return anywhere in an if/block nest.
fn stmt_exits(s: &Stmt) -> bool {
    match s {
        Stmt::Break(_) | Stmt::Return(..) => true,
        Stmt::Block(v, ..) => v.iter().any(stmt_exits),
        Stmt::If(_, a, b, _) => stmt_exits(a) || b.as_ref().map_or(false, |b| stmt_exits(b)),
        _ => false,
    }
}

pub(crate) fn expr_pure(e: &Expr) -> bool {
    let mut ok = true;
    crate::ast::walk_expr(e, &mut |x| {
        if matches!(x.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::IncDec(..)) || x.ty.q & Q_VOLATILE != 0 {
            ok = false;
        }
    });
    ok
}

/// An expression statement whose struct value is discarded.
fn is_struct_discard(e: &Expr) -> bool {
    e.ty.is_struct() && matches!(e.kind, ExprKind::Deref(_) | ExprKind::Member(..) | ExprKind::Var(_))
}

/// The struct temporaries in source order (a call after the calls in its
/// operands): a discarded struct value (None) or the result of a call
/// returning a struct (the call).
type STemp = (Option<*const Expr>, Ty);
fn struct_discards(s: &Stmt) -> Vec<STemp> {
    let mut v = vec![];
    fn calls(e: &Expr, v: &mut Vec<STemp>) {
        crate::ast::walk_expr_post(e, &mut |x| {
            if matches!(x.kind, ExprKind::Call(..)) && x.ty.is_struct() {
                v.push((Some(x as *const Expr), x.ty.clone()));
            }
        });
    }
    fn go(s: &Stmt, v: &mut Vec<STemp>) {
        match s {
            Stmt::Expr(e) if is_struct_discard(e) => {
                calls(e, v);
                v.push((None, e.ty.clone()));
            }
            Stmt::Expr(e) | Stmt::Return(Some(e), _) => calls(e, v),
            Stmt::Switch(e, b, _) => {
                calls(e, v);
                go(b, v);
            }
            Stmt::Block(b, _, _) => b.iter().for_each(|x| go(x, v)),
            Stmt::If(c, a, b, _) => {
                calls(c, v);
                go(a, v);
                if let Some(b) = b {
                    go(b, v);
                }
            }
            Stmt::While(c, b, ..) => {
                calls(c, v);
                go(b, v);
            }
            Stmt::DoWhile(b, c, ..) => {
                go(b, v);
                calls(c, v);
            }
            Stmt::For(i, c, st, b, ..) => {
                for e in [i, c].into_iter().flatten() {
                    calls(e, v);
                }
                go(b, v);
                if let Some(e) = st {
                    calls(e, v);
                }
            }
            _ => {}
        }
    }
    go(s, &mut v);
    v
}

/// `a[i] = c ? x : y` with a computed index: the index is spilled to a
/// frame temporary (after the ?: one) while the ?: is evaluated.
fn cond_spill_index(l: &Expr, r: &Expr) -> Option<(&'static str, u32)> {
    let ExprKind::Cond(..) = &strip_casts(r).kind else { return None };
    let ExprKind::Deref(p) = &l.kind else { return None };
    let ExprKind::Bin(BinOp::Add, base, idx) = &p.kind else { return None };
    if !matches!(&strip_casts(base).kind, ExprKind::Addr(x) if matches!(x.kind, ExprKind::Var(_))) {
        return None;
    }
    if const_of(idx).is_some() || matches!(idx.kind, ExprKind::Var(_)) {
        return None;
    }
    Some(("index", 2))
}

/// True if evaluating `e` calls a library helper or a function (which
/// clobbers RL2).
/// The value of a constant float initializer.
fn float_value(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::FConst(v) => Some(*v),
        ExprKind::Const(k) => Some(if e.ty.is_signed() || !e.ty.is_integer() { *k as f64 } else { *k as u64 as f64 }),
        ExprKind::Cast(x, _) => {
            let v = float_value(x)?;
            Some(if e.ty.is_float() && e.ty.size(&Model::default()) == 4 { v as f32 as f64 } else { v })
        }
        ExprKind::Un(UnOp::Neg, x) => float_value(x).map(|v| -v),
        _ => None,
    }
}

/// A constant (of any type, or converted to float).
fn float_const(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Const(_) | ExprKind::FConst(_) => true,
        ExprKind::Cast(x, _) => float_const(x),
        _ => false,
    }
}

/// True if `e` does float arithmetic (through the helpers).
fn float_helper(e: &Expr) -> bool {
    let mut h = false;
    crate::ast::walk_expr(e, &mut |x| {
        h |= match &x.kind {
            ExprKind::Bin(op, a, _) => x.ty.is_float() && !is_cmp(*op) || a.ty.is_float() && is_cmp(*op),
            ExprKind::Cast(a, _) => x.ty.is_float() != a.ty.is_float(),
            _ => false,
        }
    });
    h
}

/// A byte in memory reached through conversions ending in the byte type
/// `to`: that byte, re-typed (loaded as `to`).
fn byte_retype(e: &Expr, to: &Ty, m: &Model) -> Option<Expr> {
    if to.size(m) != 1 || !matches!(e.kind, ExprKind::Cast(..)) {
        return None;
    }
    let mut base = e;
    while let ExprKind::Cast(x, _) = &base.kind {
        base = x;
    }
    if base.ty.size(m) != 1
        || !matches!(base.kind, ExprKind::Deref(_) | ExprKind::Member(_, _, _, None) | ExprKind::Var(_))
    {
        return None;
    }
    let mut y = base.clone();
    y.ty = to.unqual();
    Some(y)
}

/// Evaluating `e` may write RW4/RW5 (RL2): a shift through R0, a call or a
/// helper.
fn touches_rl2(e: &Expr) -> bool {
    needs_r0(e) || has_call(e) || calls_helper(e)
}

/// A function call somewhere in `e`.
/// A body ending with an if (no else) whose arm does not end in a jump.
fn ends_open_if(s: &Stmt) -> bool {
    fn jumps(s: &Stmt) -> bool {
        match s {
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Return(..) | Stmt::Goto(..) => true,
            Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))).map_or(false, jumps),
            // (an if/else left by a jump from both arms)
            Stmt::If(_, a, Some(b), _) if std::env::var("NOENTMX").is_err() => jumps(a) && jumps(b),
            _ => false,
        }
    }
    match s {
        Stmt::Block(v, ..) => v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_) | Stmt::Decl(..))).map_or(false, ends_open_if),
        Stmt::If(_, a, None, _) => !jumps(a),
        // (or an else not left by a jump)
        Stmt::If(_, _, Some(b), _) if std::env::var("NOIFELSEOPEN").is_err() => !jumps(b),
        _ => false,
    }
}

fn has_call(e: &Expr) -> bool {
    let mut c = false;
    crate::ast::walk_expr(e, &mut |x| c |= matches!(x.kind, ExprKind::Call(..)));
    c
}

/// A shift by a computed count (the count in R0) somewhere in `e`.
/// The F2MC-16F (shift counts as immediates): set for the unit.
static FAR_DATA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// I/O symbols seen addressed by ADB (far data): their bank is 0
static IO_SYMS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static F16: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn needs_r0(e: &Expr) -> bool {
    let f16 = F16.load(std::sync::atomic::Ordering::Relaxed);
    let mut c = false;
    crate::ast::walk_expr(e, &mut |x| {
        if let ExprKind::Bin(BinOp::Shl | BinOp::Shr, _, n) = &x.kind {
            c |= match (const_of(n), x.ty.size(&Model::default())) {
                (None, _) => true,
                (Some(_), _) if f16 => false,
                // a constant count beyond 3 goes through R0 too
                (Some(k), 2) => k > 3 && k != 8,
                (Some(k), _) => k != 0 && k != 16,
            };
        }
    });
    c
}

/// A struct copy (MOVSI, counted in RW0) somewhere in `e`.
fn copies_struct(e: &Expr) -> bool {
    let mut c = false;
    crate::ast::walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Call(_, args) => c |= args.iter().any(|a| a.ty.is_struct()) || x.ty.is_struct(),
        ExprKind::Assign(_, l, _) => c |= l.ty.is_struct(),
        _ => {}
    });
    c
}

fn calls_helper(e: &Expr) -> bool {
    let mut h = false;
    crate::ast::walk_expr(e, &mut |x| {
        h |= match &x.kind {
            ExprKind::Bin(BinOp::Mul, p, q) if x.ty.size(&Model::default()) == 4 => {
                let k = const_of(q).or_else(|| const_of(p));
                !matches!(k, Some(c) if c > 0 && c & (c - 1) == 0)
            }
            // (F2MC-16F: a signed word division is an instruction)
            ExprKind::Bin(BinOp::Div | BinOp::Mod, _, _) => x.ty.size(&Model::default()) == 4 || x.ty.is_signed() && !F16.load(std::sync::atomic::Ordering::Relaxed),
            ExprKind::Call(..) => true,
            _ => false,
        }
    });
    h || float_helper(e)
}

/// `*p op= c ? x : y` with `p` a pointer variable: the address and the old
/// value are spilled to frame temporaries (after the ?: one).
fn cond_spill_compound(l: &Expr, r: &Expr) -> bool {
    matches!(strip_casts(r).kind, ExprKind::Cond(..))
        && matches!(&l.kind, ExprKind::Deref(p) if matches!(split_disp(p).0.kind, ExprKind::Var(_)) && split_disp(p).0.ty.is_ptr())
}

/// `a op (c ? x : y)` with a computed `a`: `a` is spilled to a frame
/// temporary (after the ?: one).
fn cond_spill_left(a: &Expr, b: &Expr) -> Option<u32> {
    if !matches!(strip_casts(b).kind, ExprKind::Cond(..)) {
        return None;
    }
    let sa = strip_casts(a);
    // (a ?: on the left is in its own temporary)
    if matches!(sa.kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Member(_, _, _, None) | ExprKind::Cond(..)) {
        return None;
    }
    Some(a.ty.size(&Model::default()).max(2))
}

/// The roots of statement conditions (and expression statements).
fn stmt_conds(s: &Stmt, out: &mut Vec<*const Expr>) {
    match s {
        Stmt::Expr(e) => out.push(e as *const Expr),
        Stmt::Block(v, _, _) => v.iter().for_each(|x| stmt_conds(x, out)),
        Stmt::If(c, a, b, _) => {
            out.push(c as *const Expr);
            stmt_conds(a, out);
            if let Some(b) = b {
                stmt_conds(b, out);
            }
        }
        Stmt::While(c, b, ..) | Stmt::DoWhile(b, c, ..) => {
            out.push(c as *const Expr);
            stmt_conds(b, out);
        }
        Stmt::For(_, c, _, b, ..) => {
            if let Some(c) = c {
                out.push(c as *const Expr);
            }
            stmt_conds(b, out);
        }
        Stmt::Switch(_, b, _) => stmt_conds(b, out),
        _ => {}
    }
}

fn cond_temps(body: &Stmt) -> Vec<u32> {
    let m = Model { far_data: FAR_DATA.load(std::sync::atomic::Ordering::Relaxed), ..Model::default() };
    let mut v = vec![];
    // && / || in a condition (else a value, which needs a temporary)
    let mut conds: Vec<*const Expr> = vec![];
    stmt_conds(body, &mut conds);
    crate::ast::walk_stmt(body, &mut |e| {
        let me = conds.contains(&(e as *const Expr));
        match &e.kind {
            ExprKind::Cond(c, ..) => conds.push(c.as_ref() as *const Expr),
            ExprKind::Bin(BinOp::LAnd | BinOp::LOr, a, b) => {
                conds.push(a.as_ref() as *const Expr);
                conds.push(b.as_ref() as *const Expr);
            }
            ExprKind::Un(UnOp::LNot, a) if me => conds.push(a.as_ref() as *const Expr),
            _ => {}
        }
    });
    let mut skip: Vec<*const Expr> = vec![];
    // a spill slot that follows a ?: temporary
    let mut spill: Vec<(*const Expr, u32)> = vec![];
    // a ?: with a spill: its own temporaries listed whole, the spill after
    let mut inside: std::collections::HashSet<*const Expr> = Default::default();
    let mut with_inner = |x: &Expr, v: &mut Vec<u32>, inside: &mut std::collections::HashSet<*const Expr>, sp: &[(*const Expr, u32)]| {
        let mine: Vec<u32> = sp.iter().filter(|(p, _)| *p == x as *const Expr).map(|(_, n)| *n).collect();
        if mine.is_empty() || !matches!(x.kind, ExprKind::Cond(..)) {
            return false;
        }
        let sub = cond_temps(&Stmt::Expr(x.clone()));
        v.push(x.ty.size(&Model::default()).max(2));
        v.extend(sub.iter().skip(1));
        v.extend(mine);
        crate::ast::walk_expr(x, &mut |y| {
            inside.insert(y as *const Expr);
        });
        true
    };
    crate::ast::walk_stmt(body, &mut |e| if inside.contains(&(e as *const Expr)) {} else { match &e.kind {
        ExprKind::Assign(None, l, r) if cond_distributes(l, r) => {
            if let ExprKind::Cond(..) = &strip_casts(r).kind {
                skip.push(strip_casts(r) as *const Expr);
            }
        }
        ExprKind::Assign(None, l, r) if cond_spill_index(l, r).is_some() => {
            // (far data: a long index)
            spill.push((strip_casts(r) as *const Expr, if m.far_data && std::env::var("NOFARSPIX").is_err() { 4 } else { 2 }));
        }
        ExprKind::Assign(Some(_), l, r) if cond_spill_compound(l, r) => {
            // the old value, then the address
            spill.push((strip_casts(r) as *const Expr, l.ty.size(&m).max(2)));
            let asz = match &l.kind {
                ExprKind::Deref(p) => p.ty.size(&m).max(2),
                _ => 2,
            };
            spill.push((strip_casts(r) as *const Expr, asz));
        }
        ExprKind::Bin(op, a, b) if !matches!(op, BinOp::LAnd | BinOp::LOr) && cond_spill_left(a, b).is_some() => {
            spill.push((strip_casts(b) as *const Expr, cond_spill_left(a, b).unwrap()));
        }
        ExprKind::Cast(x, true) if matches!(x.kind, ExprKind::Cond(..)) => {
            if !skip.contains(&(x.as_ref() as *const Expr)) && !inside.contains(&(x.as_ref() as *const Expr)) {
                if with_inner(x, &mut v, &mut inside, &spill) {
                    skip.push(x.as_ref() as *const Expr);
                    return;
                }
                v.push(x.ty.size(&m).max(2));
                skip.push(x.as_ref() as *const Expr);
                for (_, n) in spill.iter().filter(|(p, _)| *p == x.as_ref() as *const Expr) {
                    v.push(*n);
                }
            }
        }
        ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..) if !conds.contains(&(e as *const Expr)) => v.push(2),
        ExprKind::Cond(..) => {
            if !skip.contains(&(e as *const Expr)) {
                if with_inner(e, &mut v, &mut inside, &spill) {
                    return;
                }
                v.push(e.ty.size(&m).max(2));
                for (_, n) in spill.iter().filter(|(p, _)| *p == e as *const Expr) {
                    v.push(*n);
                }
            }
        }
        _ => {}
    }});
    v
}

/// Frame temporaries a ?: takes for what is nested in it.
fn inner_temps(c: &Expr) -> usize {
    cond_temps(&Stmt::Expr(c.clone())).len().saturating_sub(1)
}

/// True if evaluating `e` is a plain load (no computation).
/// A word in memory read as its low byte when narrowed.
/// x + k / x - k with k in 0..15: a byte ADD/SUB when narrowed.
fn byte_step(e: &Expr) -> Option<(BinOp, &Expr, i64)> {
    if let ExprKind::Bin(o @ (BinOp::Add | BinOp::Sub), a, b) = &e.kind {
        if let Some(k) = const_of(b) {
            if (0..=15).contains(&k) && !a.ty.is_ptr() && e.ty.size(&Model::default()) == 2 {
                return Some((*o, a, k));
            }
        }
    }
    None
}

/// An expression computed in A alone (no register needed).
/// Only locals and constants.
fn locals_only(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(v) => !v.borrow().global,
        ExprKind::Const(_) => true,
        ExprKind::Cast(x, _) => locals_only(x),
        ExprKind::Bin(_, a, b) => locals_only(a) && locals_only(b),
        _ => false,
    }
}

fn reg_free(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(_) | ExprKind::Const(_) => true,
        ExprKind::Cast(x, _) => reg_free(x),
        ExprKind::Bin(op, a, b) => {
            matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor)
                && matches!(a.kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Cast(..))
                && matches!(b.kind, ExprKind::Var(_) | ExprKind::Const(_) | ExprKind::Cast(..))
                && reg_free(a)
                && reg_free(b)
                || matches!(op, BinOp::Shl | BinOp::Shr) && const_of(b).is_some() && reg_free(a)
        }
        _ => false,
    }
}

fn narrow_source(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Var(_) | ExprKind::Deref(_) | ExprKind::Member(_, _, _, None))
}

/// Whether control can leave `s` at its end.
/// The ifs whose end is followed (through enclosing arms' ends) by a
/// jump: 1 a break right after, 2 one after an enclosing if's end, 3 and 4
/// the same for a return.
fn brk_next_walk(s: &Stmt, brk: u8, set: &mut HashMap<*const Stmt, u8>) {
    match s {
        Stmt::Block(v, ..) => {
            for (i, x) in v.iter().enumerate() {
                let nx = v[i + 1..].iter().find(|y| !matches!(y, Stmt::Empty(_)));
                let b = match nx {
                    Some(Stmt::Break(_)) => 1,
                    Some(Stmt::Return(None, _)) => 3,
                    None => brk,
                    _ => 0,
                };
                brk_next_walk(x, b, set);
            }
        }
        Stmt::If(_, a, b, _) => {
            if brk > 0 {
                set.insert(s as *const Stmt, brk);
            }
            let ib = match brk { 0 => 0, 1 | 2 => 2, 3 | 4 => 4, _ => 5 };
            brk_next_walk(a, ib, set);
            if let Some(b) = b {
                brk_next_walk(b, ib, set);
            }
        }
        Stmt::Switch(_, b, ..) => {
            if brk > 0 {
                set.insert(s as *const Stmt, brk);
            }
            brk_next_walk(b, 0, set)
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => brk_next_walk(b, 0, set),
        _ => {}
    }
}

fn stmt_falls(s: &Stmt) -> bool {
    let forever = |c: &Option<Expr>| match c {
        None => true,
        Some(e) => const_of(e).map_or(false, |k| k != 0),
    };
    match s {
        Stmt::Return(..) | Stmt::Goto(..) | Stmt::Break(..) | Stmt::Continue(..) => false,
        Stmt::Block(v, _, _) => {
            let mut reach = true;
            for x in v {
                if matches!(x, Stmt::Label(..) | Stmt::Case(..) | Stmt::Default(..)) {
                    reach = true;
                }
                if reach {
                    reach = stmt_falls(x);
                }
            }
            reach
        }
        Stmt::If(_, a, Some(b), _) => stmt_falls(a) || stmt_falls(b),
        Stmt::While(c, body, ..) => !forever(&Some(c.clone())) || has_break(body),
        Stmt::For(_, c, _, body, ..) => !forever(c) || has_break(body),
        Stmt::DoWhile(body, c, ..) => !forever(&Some(c.clone())) || has_break(body),
        // without a default, or left by a break, or falling out of the end
        Stmt::Switch(_, body, ..) => !has_default(body) || has_break(body) || stmt_falls(body),
        _ => true,
    }
}

/// A `default:` of the switch whose body is `s`.
fn has_default(s: &Stmt) -> bool {
    match s {
        Stmt::Default(..) => true,
        Stmt::Block(v, _, _) => v.iter().any(has_default),
        Stmt::If(_, a, b, _) => has_default(a) || b.as_ref().map_or(false, |b| has_default(b)),
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) => has_default(b),
        Stmt::For(_, _, _, b, ..) => has_default(b),
        _ => false,
    }
}

/// A `break` leaving the loop whose body is `s`.
fn has_break(s: &Stmt) -> bool {
    match s {
        Stmt::Break(..) => true,
        Stmt::Block(v, _, _) => v.iter().any(has_break),
        Stmt::If(_, a, b, _) => has_break(a) || b.as_ref().map_or(false, |b| has_break(b)),
        _ => false,
    }
}

fn is_param(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(v) => v.borrow().param,
        ExprKind::Member(b, ..) => is_param(b),
        _ => false,
    }
}

fn is_load(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(_) | ExprKind::Const(_) => true,
        ExprKind::Member(b, _, _, _) => is_load(b),
        ExprKind::Cast(x, _) => is_load(x),
        _ => false,
    }
}

fn fmt_sym_off(n: &str, o: i64) -> String {
    match o {
        0 => n.to_string(),
        o if o < 0 => format!("{}{}", n, o),
        o => format!("{}+{}", n, o),
    }
}

/// The work register after RWr (RW2 and RW3 are not used).
fn next_reg(r: usize) -> usize {
    if r + 1 == 2 { 4 } else { r + 1 }
}

fn rmw_ins(op: BinOp, sz: u32) -> &'static str {
    match (op, sz) {
        (BinOp::Add, 1) => "ADD",
        (BinOp::Sub, 1) => "SUB",
        (BinOp::And, 1) => "AND",
        (BinOp::Or, 1) => "OR",
        (BinOp::Xor, 1) => "XOR",
        (BinOp::Add, _) => "ADDW",
        (BinOp::Sub, _) => "SUBW",
        (BinOp::And, _) => "ANDW",
        (BinOp::Or, _) => "ORW",
        (BinOp::Xor, _) => "XORW",
        _ => "???",
    }
}

pub(crate) fn same_lvalue(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Var(x), ExprKind::Var(y)) => Rc::ptr_eq(x, y),
        (ExprKind::Member(x, _, o1, b1), ExprKind::Member(y, _, o2, b2)) => o1 == o2 && b1 == b2 && same_lvalue(x, y),
        (ExprKind::Deref(x), ExprKind::Deref(y)) => same_address(x, y),
        _ => false,
    }
}

/// Two address expressions without side effects that are the same.
fn same_address(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Addr(x), ExprKind::Addr(y)) => same_lvalue(x, y),
        (ExprKind::Var(x), ExprKind::Var(y)) => Rc::ptr_eq(x, y),
        (ExprKind::Const(x), ExprKind::Const(y)) => x == y,
        (ExprKind::Cast(x, _), ExprKind::Cast(y, _)) => a.ty.size(&Model::default()) == b.ty.size(&Model::default()) && same_address(x, y),
        (ExprKind::Bin(o1, x1, y1), ExprKind::Bin(o2, x2, y2)) => o1 == o2 && same_address(x1, x2) && same_address(y1, y2),
        (ExprKind::Member(..), ExprKind::Member(..)) | (ExprKind::Deref(_), ExprKind::Deref(_)) => same_lvalue(a, b),
        _ => false,
    }
}

fn is_cmp(op: BinOp) -> bool {
    matches!(op, BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne)
}

fn negate(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Ge,
        BinOp::Ge => BinOp::Lt,
        BinOp::Gt => BinOp::Le,
        BinOp::Le => BinOp::Gt,
        BinOp::Eq => BinOp::Ne,
        BinOp::Ne => BinOp::Eq,
        o => o,
    }
}

fn swap(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Gt => BinOp::Lt,
        BinOp::Le => BinOp::Ge,
        BinOp::Ge => BinOp::Le,
        o => o,
    }
}

fn branch_op(op: BinOp, uns: bool) -> &'static str {
    match (op, uns) {
        (BinOp::Eq, _) => "BEQ",
        (BinOp::Ne, _) => "BNE",
        (BinOp::Lt, false) => "BLT",
        (BinOp::Ge, false) => "BGE",
        (BinOp::Gt, false) => "BGT",
        (BinOp::Le, false) => "BLE",
        (BinOp::Lt, true) => "BC",
        (BinOp::Ge, true) => "BNC",
        (BinOp::Gt, true) => "BHI",
        (BinOp::Le, true) => "BLS",
        _ => "BRA",
    }
}

/// `v = k` then a test of v against a constant that k passes.
fn first_test_passes(init: &Expr, c: &Expr) -> bool {
    // (a loop's hoisted row offset set after: as without it)
    if let ExprKind::Comma(a, b) = &init.kind {
        if matches!(&b.kind, ExprKind::Assign(None, l, _) if matches!(&l.kind, ExprKind::Var(v) if &*v.borrow().name == ".lh")) {
            return first_test_passes(a, c);
        }
    }
    let ExprKind::Assign(None, l, r) = &strip_casts(init).kind else { return false };
    let (ExprKind::Var(v), Some(k)) = (&strip_casts(l).kind, const_of(strip_casts(r))) else { return false };
    // (`!x` and `x`: against zero)
    if std::env::var("NOFTPNOT").is_err() {
        let (x, want_zero) = match &strip_casts(c).kind {
            ExprKind::Un(UnOp::LNot, x) => (strip_casts(x), true),
            _ => (strip_casts(c), false),
        };
        if let ExprKind::Var(w) = &x.kind {
            return std::rc::Rc::ptr_eq(v, w) && ((k == 0) == want_zero);
        }
    }
    let ExprKind::Bin(op, a, b) = &strip_casts(c).kind else { return false };
    let (ExprKind::Var(w), Some(m)) = (&strip_casts(a).kind, const_of(strip_casts(b))) else { return false };
    if !std::rc::Rc::ptr_eq(v, w) {
        return false;
    }
    // (the value as stored)
    let sz = l.ty.as_base().map_or(4, |b| b.size());
    let k = match (sz, l.ty.is_signed()) {
        (1, false) => k & 0xFF,
        (1, true) => k as i8 as i64,
        (2, false) => k & 0xFFFF,
        (2, true) => k as i16 as i64,
        _ => k,
    };
    match op {
        BinOp::Lt => k < m,
        BinOp::Le => k <= m,
        BinOp::Gt => k > m,
        BinOp::Ge => k >= m,
        BinOp::Eq => k == m,
        BinOp::Ne => k != m,
        _ => false,
    }
}

/// `(t = f) > k`, t a kept field value: as `f > k`.
fn strip_fd_assign(e: &Expr) -> Option<Expr> {
    if let ExprKind::Bin(op, a, k) = &strip_casts(e).kind {
        if let ExprKind::Assign(None, t, x) = &a.kind {
            if is_fd(t) || matches!(&strip_casts(t).kind, ExprKind::Var(v) if &*v.borrow().name == ".lt") {
                return Some(Expr { kind: ExprKind::Bin(*op, x.clone(), k.clone()), ty: e.ty.clone(), line: e.line });
            }
        }
    }
    None
}

/// A field's value kept by the test before its decrement.
fn is_fd(e: &Expr) -> bool {
    matches!(&strip_casts(e).kind, ExprKind::Var(v) if &*v.borrow().name == ".fd")
}

/// `_sym+32+1`: its offsets summed (`_sym+33`).
fn fold_sym(s: &str) -> String {
    let Some(p) = s.find(['+', '-']) else { return s.to_string() };
    let (name, rest) = s.split_at(p);
    let mut sum = 0i64;
    let mut n = 0;
    let mut cur = String::new();
    for ch in rest.chars().chain(std::iter::once('+')) {
        if (ch == '+' || ch == '-') && !cur.is_empty() {
            match cur.parse::<i64>() {
                Ok(v) => sum += v,
                Err(_) => return s.to_string(),
            }
            n += 1;
            cur.clear();
        }
        if ch == '-' || ch.is_ascii_digit() {
            cur.push(ch);
        } else if ch != '+' {
            return s.to_string();
        }
    }
    if n < 2 {
        return s.to_string();
    }
    match sum {
        0 => name.to_string(),
        v if v > 0 => format!("{}+{}", name, v),
        v => format!("{}{}", name, v),
    }
}

fn const_of(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Const(k) => Some(*k),
        _ => None,
    }
}

/// For a promoted byte value (Cast(byte -> int)), the byte expression.
fn byte_source(e: &Expr) -> (&Expr, bool) {
    if let ExprKind::Cast(x, _) = &e.kind {
        if matches!(x.ty.as_base(), Some(Base::UChar) | Some(Base::SChar))
            && !matches!(x.kind, ExprKind::Member(_, _, _, Some(_)))
        {
            return (x, true);
        }
    }
    (e, false)
}

/// `*(p + d)` or `p->m`: the pointer and the displacement.
fn ptr_disp(e: &Expr) -> Option<(&Expr, i32)> {
    match &e.kind {
        ExprKind::Deref(p) => Some(split_disp(p)),
        ExprKind::Member(b, _, off, None) => {
            let (p, d) = ptr_disp(b)?;
            Some((p, d + *off as i32))
        }
        _ => None,
    }
}

/// Splits p + const (scaled) into (p, const).
/// How a split element's address is formed again.
enum SplitBase {
    Elem(i32),
    Ix(IxBase),
    /// a far element: its symbol (the index in RL0)
    Far(String),
}

/// The base of an indexed element: an array symbol or a pointer in memory.
enum IxBase {
    Sym(String),
    Ptr(String),
    /// an array in the frame, at this offset
    Frame(i32),
}

pub fn split_disp(p: &Expr) -> (&Expr, i32) {
    // (T *)&q->m: q, displaced by the member
    if let ExprKind::Cast(x, false) = &p.kind {
        if p.ty.is_ptr() && x.ty.is_ptr() && p.ty.q & Q_FAR == 0 && x.ty.q & Q_FAR == 0 {
            if let ExprKind::Addr(m) = &x.kind {
                if let ExprKind::Member(_, _, _, None) = &m.kind {
                    if let Some((q, d)) = ptr_disp(m) {
                        // (far: a constant inside folded too)
                        if q.ty.q & Q_FAR != 0 || std::env::var("SPLITREC").is_ok() {
                            let (q2, d2) = split_disp(q);
                            return (q2, d + d2);
                        }
                        return (q, d);
                    }
                }
            }
        }
    }
    // (far: &(*(q + k)).m: q, displaced by k and the member)
    if let ExprKind::Addr(m) = &p.kind {
        if p.ty.q & Q_FAR != 0 || p.ty.is_far_ptr(&Model { far_data: FAR_DATA.load(std::sync::atomic::Ordering::Relaxed), ..Model::default() }) {
            if let ExprKind::Member(_, _, _, None) = &m.kind {
                if std::env::var("NOFARMD").is_err() {
                    if let Some((q, d)) = ptr_disp(m) {
                        let (q2, d2) = split_disp(q);
                        if d + d2 != 0 {
                            return (q2, d + d2);
                        }
                    }
                }
            }
        }
    }
    if let ExprKind::Bin(BinOp::Add, a, b) = &p.kind {
        if a.ty.is_ptr() {
            if let Some(k) = const_of(b) {
                let (a2, k2) = split_disp(a);
                if k2 != 0 && !std::ptr::eq(a2, a.as_ref()) && a.ty.is_far_ptr(&Model { far_data: FAR_DATA.load(std::sync::atomic::Ordering::Relaxed), ..Model::default() }) && std::env::var("NOFARMD").is_err() {
                    return (a2, k as i32 + k2);
                }
                return (a, k as i32);
            }
            if let ExprKind::Bin(BinOp::Mul, x, y) = &b.kind {
                if let (Some(i), Some(s)) = (const_of(x), const_of(y)) {
                    return (a, (i * s) as i32);
                }
            }
        }
    }
    (p, 0)
}

fn space_of(ty: &Ty) -> Space {
    if ty.q & Q_IO != 0 {
        Space::Io
    } else if ty.q & Q_DIRECT != 0 {
        Space::Dir
    } else if ty.q & Q_FAR != 0 {
        Space::Far
    } else {
        Space::Near
    }
}

/// Every case/default statement, in source order (nested switches too).
fn all_case_stmts(s: &Stmt, out: &mut Vec<*const Stmt>) {
    match s {
        Stmt::Case(..) | Stmt::Default(..) | Stmt::Label(..) => out.push(s as *const Stmt),
        Stmt::Block(v, _, _) => v.iter().for_each(|x| all_case_stmts(x, out)),
        Stmt::If(_, a, b, _) => {
            all_case_stmts(a, out);
            if let Some(b) = b {
                all_case_stmts(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => all_case_stmts(b, out),
        _ => {}
    }
}

/// The case/default statements of one switch (value None: default).
fn switch_case_stmts(s: &Stmt, out: &mut Vec<(*const Stmt, Option<i64>)>) {
    match s {
        Stmt::Case(v, _) => out.push((s as *const Stmt, Some(*v))),
        Stmt::Default(_) => out.push((s as *const Stmt, None)),
        Stmt::Block(v, _, _) => v.iter().for_each(|x| switch_case_stmts(x, out)),
        Stmt::If(_, a, b, _) => {
            switch_case_stmts(a, out);
            if let Some(b) = b {
                switch_case_stmts(b, out);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => switch_case_stmts(b, out),
        _ => {}
    }
}

#[allow(dead_code)]
fn collect_cases(s: &Stmt, cases: &mut Vec<i64>, default: &mut Option<()>) {
    match s {
        Stmt::Case(v, _) => cases.push(*v),
        Stmt::Default(_) => *default = Some(()),
        Stmt::Block(v, _, _) => {
            for x in v {
                collect_cases(x, cases, default);
            }
        }
        Stmt::If(_, a, b, _) => {
            collect_cases(a, cases, default);
            if let Some(b) = b {
                collect_cases(b, cases, default);
            }
        }
        Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => collect_cases(b, cases, default),
        _ => {}
    }
}

/// Qualifiers of the innermost element of an array type.
fn elem_q(t: &Ty) -> u8 {
    match &t.kind {
        TyKind::Array(e, _) => elem_q(e) | t.q,
        _ => t.q,
    }
}

fn zero_fill(n: u32) -> String {
    if n == 1 { "\t.DATA.B\t0".into() } else { format!("\t.DATAB.B\t{}, 0", n) }
}

/// The space for data directives: one .RES per value.
fn items_res(items: &[String]) -> Vec<String> {
    let mut out = vec![];
    for it in items {
        let t = it.trim_start();
        let (op, arg) = t.split_once('\t').unwrap_or((t, ""));
        let r = match op {
            ".DATA.B" => "\t.RES.B\t1".to_string(),
            ".DATA.H" => "\t.RES.H\t1".to_string(),
            ".DATA.L" => "\t.RES.L\t1".to_string(),
            ".FDATA.S" => "\t.FRES.S\t1".to_string(),
            ".FDATA.D" => "\t.FRES.D\t1".to_string(),
            ".DATAB.B" => format!("\t.RES.B\t{}", arg.split(',').next().unwrap_or("0")),
            ".SDATA" => {
                let b = arg.as_bytes();
                let (mut n, mut i) = (0, 1);
                while i + 1 < b.len() {
                    i += if b[i] == b'\\' { 4 } else { 1 };
                    n += 1;
                }
                format!("\t.RES.B\t{}", n)
            }
            "" => continue,
            _ => format!("\t???\t{}", t),
        };
        out.push(r);
    }
    out
}

fn sdata(b: &[u8], nul: bool) -> String {
    let mut s = String::new();
    for &c in b {
        if (0x20..0x7f).contains(&c) && c != b'"' && c != b'\\' {
            s.push(c as char);
        } else {
            let _ = write!(s, "\\{:03o}", c);
        }
    }
    if nul {
        s.push_str("\\000");
    }
    s
}

fn sort_vars(v: &mut Vec<&VarRef>, m: &Model) {
    // reverse declaration order, word-aligned before bytes
    v.sort_by_key(|x| std::cmp::Reverse(x.borrow().ord));
    v.sort_by_key(|x| if x.borrow().ty.align(m) >= 2 { 0 } else { 1 });
}

/// Drops labels nothing branches to, then picks short or long branches.
/// Without -g: the jump of a switch's last break or of a function's last
/// return is removed (only labels between it and its target).
fn drop_jumps_to_next(lines: Vec<Line>, ends: &std::collections::HashSet<String>) -> Vec<Line> {
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        if let Line::Br(op, _, t) = l {
            if op == "BRA" {
                // a switch's last break, a function's last return: only
                // labels between
                let mut next = lines[i + 1..].iter().filter(|x| !matches!(x, Line::Dbg(d) if d != "\u{0}dead")).take_while(|x| matches!(x, Line::Label(_)));
                if ends.contains(t) && next.any(|x| matches!(x, Line::Label(n) if n == t)) {
                    continue;
                }
            }
        }
        out.push(l.clone());
    }
    out
}

fn relax(lines: Vec<Line>, opt: bool) -> Vec<Line> {
    let out = relax0(lines, opt);
    if !out.iter().any(|l| matches!(l, Line::Dbg(d) if d.starts_with("\u{0}rlcw\t"))) {
        return out;
    }
    // (a reload after a label reached by a compare-and-branch: gone when
    // that branch was made far, A still holding the value)
    let mut res: Vec<Line> = Vec::with_capacity(out.len());
    let mut drop_next = false;
    for l in out.iter() {
        if let Line::Dbg(d) = l {
            if let Some(lab) = d.strip_prefix("\u{0}rlcw\t") {
                drop_next = !out.iter().any(|x| matches!(x, Line::Br(o, _, t) if t == lab && o.starts_with("CWB")));
                continue;
            }
        }
        if drop_next {
            if let Line::Ins(o, a) = l {
                drop_next = false;
                if o == "MOVW" && a.starts_with("A, ") {
                    continue;
                }
            }
        }
        res.push(l.clone());
    }
    res
}

fn relax0(lines: Vec<Line>, opt: bool) -> Vec<Line> {
    let lines = if opt && std::env::var("NOREGCOPY").is_err() { crate::opt::reg_copy(lines) } else { lines };
    // (an inverted compare-branch: compare, then BEQ; never CBEQ)
    let lines: Vec<Line> = lines
        .into_iter()
        .flat_map(|l| match &l {
            Line::Br(op, pre, t) if (op == "CBEQ" || op == "CWBEQ") && std::env::var("KEEPCBEQ").is_err() => {
                let k = pre.trim_start_matches("A, ").trim_end_matches(", ").to_string();
                vec![Line::Ins(if op == "CBEQ" { "CMP" } else { "CMPW" }.into(), format!("A, {}", k)), Line::Br("BEQ".into(), String::new(), t.clone())]
            }
            _ => vec![l],
        })
        .collect();
    let mut used = std::collections::HashSet::new();
    for l in &lines {
        match l {
            Line::Br(_, _, t) => {
                used.insert(t.clone());
            }
            // (a jump table's entries)
            Line::Ins(o, a) if o == ".DATA.H" => {
                used.insert(a.clone());
            }
            Line::Ins(_, a) if a.contains("#L_5") => {
                used.insert(a.split('#').nth(1).unwrap_or("").to_string());
            }
            _ => {}
        }
    }
    let mut lines: Vec<Line> = lines
        .into_iter()
        .filter(|l| match l {
            Line::Label(n) => !n.starts_with("L_") || used.contains(n),
            _ => true,
        })
        .collect();
    // a memory counter decremented and tested for zero: DBNZ/DWBNZ (no long
    // form: left as it was when the branch is far)
    let mut fuse: HashMap<usize, (usize, String, String)> = HashMap::new(); // bne index -> (dec index, op, operand)
    if opt && std::env::var("NODBNZ").is_err() {
        let label_at: HashMap<&str, usize> = lines.iter().enumerate().filter_map(|(i, l)| if let Line::Label(n) = l { Some((n.as_str(), i)) } else { None }).collect();
        let a_free = |from: usize| -> bool {
            let mut j = from;
            while matches!(lines.get(j), Some(Line::Dbg(_)) | Some(Line::Label(_)) | Some(Line::Raw(_))) || matches!(lines.get(j), Some(Line::Ins(o, _)) if o.starts_with('.')) {
                j += 1;
            }
            match lines.get(j) {
                Some(Line::Ins(o, a)) => {
                    (matches!(o.as_str(), "MOV" | "MOVN" | "MOVW" | "MOVX" | "MOVL" | "MOVEA") && a.starts_with("A, ") && !a.contains("@A"))
                        || matches!(o.as_str(), "SETB" | "CLRB" | "CALLP" | "RETP" | "RETI" | "UNLINK")
                        || o == "POPW" && a.starts_with('(')
                        || matches!(o.as_str(), "INC" | "DEC" | "INCW" | "DECW" | "INCL" | "DECL") && a != "A"
                        || matches!(o.as_str(), "MOV" | "MOVW") && !a.contains(", A") && !a.starts_with("A") && a.contains(", #")
                }
                Some(Line::Br(o, _, _)) => o.starts_with("BB") || o == "BRA",
                _ => false,
            }
        };
        for i in 0..lines.len() {
            let Line::Ins(o, x) = &lines[i] else { continue };
            let (bop, lop) = match o.as_str() {
                "DEC" => ("DBNZ", "MOV"),
                "DECW" => ("DWBNZ", "MOVW"),
                _ => continue,
            };
            if !(x.starts_with('_') || x.starts_with("@RW") && !x.contains('+')) || x.starts_with("S:") {
                continue;
            }
            let mut j = i + 1;
            while matches!(lines.get(j), Some(Line::Dbg(_))) {
                j += 1;
            }
            let ok_load = matches!(lines.get(j), Some(Line::Ins(o2, a2)) if o2 == lop && *a2 == format!("A, {}", x));
            let Some(Line::Br(b, pre, t)) = lines.get(j + 1) else { continue };
            if !ok_load || b != "BNE" || !pre.is_empty() {
                continue;
            }
            let Some(&ti) = label_at.get(t.as_str()) else { continue };
            if !a_free(j + 2) || !a_free(ti) {
                continue;
            }
            fuse.insert(j + 1, (i, bop.to_string(), x.clone()));
        }
    }
    let dec_of: std::collections::HashSet<usize> = fuse.values().map(|v| v.0).collect();
    let load_of: std::collections::HashSet<usize> = fuse.keys().map(|k| k - 1).collect();
    let n = lines.len();
    let mut long = vec![false; n];
    let short_size = |op: &str, pre: &str| -> u32 { ins_size(op, &format!("{}L_0", pre)) };
    let long_size = |op: &str, pre: &str| -> u32 {
        match op {
            "BRA" => 3,
            "BBC" | "BBS" => ins_size("BBS", &format!("{}L_0", pre)) + 3,
            // CMP(W) A,#k; BNE16
            "CBNE" | "CBEQ" => 2 + 5,
            "CWBNE" | "CWBEQ" => 3 + 5,
            _ => 5,
        }
    };
    loop {
        // addresses
        let mut addr = vec![0u32; n + 1];
        let mut labels: HashMap<&str, u32> = HashMap::new();
        let mut a = 0u32;
        for (k, l) in lines.iter().enumerate() {
            addr[k] = a;
            a += match l {
                // (fused: the decrement and load gone, the branch DBNZ)
                Line::Ins(..) if (dec_of.contains(&k) || load_of.contains(&k)) && fuse.iter().any(|(b, f)| !long[*b] && (f.0 == k || b - 1 == k)) => 0,
                Line::Ins(op, args) => ins_size(op, args),
                Line::Br(_, _, _) if fuse.contains_key(&k) && !long[k] => {
                    let (di, _, _) = &fuse[&k];
                    if let Line::Ins(o, x) = &lines[*di] { ins_size(o, x) + 1 } else { 0 }
                }
                Line::Br(op, pre, _) if fuse.contains_key(&k) => long_size(op, pre),
                Line::Br(op, pre, _) => {
                    if long[k] {
                        long_size(op, pre)
                    } else {
                        short_size(op, pre)
                    }
                }
                Line::Label(name) => {
                    labels.insert(name.as_str(), a);
                    0
                }
                _ => 0,
            };
        }
        let mut changed = false;
        for (k, l) in lines.iter().enumerate() {
            if let Line::Br(op, pre, t) = l {
                if long[k] {
                    continue;
                }
                let end = addr[k] + if fuse.contains_key(&k) { if let Line::Ins(o, x) = &lines[fuse[&k].0] { ins_size(o, x) + 1 } else { 0 } } else { short_size(op, pre) };
                let dest = *labels.get(t.as_str()).unwrap_or(&end);
                let d = dest as i64 - end as i64;
                if std::env::var("FCC_RELAX_DEBUG").is_ok() {
                    eprintln!("{} {} d={}", op, t, d);
                }
                if !(-128..=127).contains(&d) {
                    long[k] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let fused_dec: std::collections::HashSet<usize> = fuse.iter().filter(|(b, _)| !long[**b]).map(|(_, f)| f.0).collect();
    let fused_load: std::collections::HashSet<usize> = fuse.keys().filter(|b| !long[**b]).map(|b| b - 1).collect();
    let mut out = Vec::with_capacity(lines.len());
    let lines_ref = lines.clone();
    let out_next = |v: &Vec<Line>, k: usize| v.get(k + 1).cloned();
    let mut pend_label: Option<String> = None;
    let mut skip: std::collections::HashSet<usize> = Default::default();
    for (k, mut l) in lines.into_iter().enumerate() {
        if skip.contains(&k) {
            continue;
        }
        if matches!(&l, Line::Dbg(d) if d == "\u{0}fline") {
            let pb = (0..k).rev().find(|&j| matches!(lines_ref[j], Line::Br(..)));
            if pb.map_or(false, |j| long[j]) {
                skip.insert(k + 1);
            }
            continue;
        }
        if fused_dec.contains(&k) || fused_load.contains(&k) {
            continue;
        }
        if let (Some((_, op, x)), false) = (fuse.get(&k), long[k]) {
            if let Line::Br(_, _, t) = &l {
                out.push(Line::Br(op.clone(), format!("{}, ", x), t.clone()));
                continue;
            }
        }
        // (a branch inverted over a jump, far: as it was, short, over the
        // long jump)
        if long[k] {
            if let (Line::Br(op, pre, t), Some(Line::Dbg(d))) = (&l, out_next(&lines_ref, k)) {
                if let Some(rest) = d.strip_prefix("\u{0}inv\t") {
                    let mut it = rest.splitn(2, '\t');
                    let l1 = it.next().unwrap_or("").to_string();
                    let ls = it.next().unwrap_or("");
                    if let Some(orig) = crate::opt::invert(op) {
                        out.push(Line::Br(orig.into(), pre.clone(), l1.clone()));
                        for x in ls.split('\u{1}').filter(|x| !x.is_empty()) {
                            out.push(Line::Dbg(x.to_string()));
                        }
                        out.push(Line::Br("BRA16".into(), String::new(), t.clone()));
                        // (the line markers kept after it: given already)
                        let mut j = k + 2;
                        while let Some(Line::Dbg(x)) = lines_ref.get(j) {
                            if ls.split('\u{1}').any(|y| y == x) {
                                skip.insert(j);
                            }
                            j += 1;
                        }
                        pend_label = Some(l1);
                        continue;
                    }
                }
            }
        }
        if let Some(l1) = pend_label.take() {
            // (after the marker: the label, unless it is there already)
            let mut j = k;
            while matches!(lines_ref.get(j), Some(Line::Dbg(_))) {
                j += 1;
            }
            if !matches!(lines_ref.get(j), Some(Line::Label(n)) if *n == l1) {
                out.push(Line::Label(l1.clone()));
            }
            // (the marker itself: dropped)
            if matches!(&l, Line::Dbg(d) if d.starts_with("\u{0}inv\t")) {
                continue;
            }
        }
        if long[k] {
            if let Line::Br(op, pre, t) = &mut l {
                if matches!(op.as_str(), "CBNE" | "CWBNE" | "CBEQ" | "CWBEQ") {
                    // no long form: compare, then a long branch
                    let k = pre.trim_start_matches("A, ").trim_end_matches(", ").to_string();
                    let c = if op.starts_with("CB") { "CMP" } else { "CMPW" };
                    out.push(Line::Ins(c.into(), format!("A, {}", k)));
                    out.push(Line::Br(if op.ends_with("NE") { "BNE16" } else { "BEQ16" }.into(), String::new(), t.clone()));
                    continue;
                }
                op.push_str("16");
            }
        }
        out.push(l);
    }
    out
}

fn ins_size(op: &str, args: &str) -> u32 {
    if op == ".DATA.H" {
        return 2;
    }
    if op.starts_with('.') {
        return 0;
    }
    // the original sizes a byte MOV through @RWn (no displacement) as the
    // @RWn+d8 form: 3 bytes, though it encodes in 2
    if op == "MOV" {
        let at = |x: &str| x.len() == 4 && x.starts_with("@RW");
        if let Some((d, src)) = args.split_once(", ") {
            if (d == "A" && at(src)) || (src == "A" && at(d)) {
                return 3;
            }
            // (@RW4 to @RW7 have no plain form: as @RWn+d8, one byte more)
            if std::env::var("NOSZMOVI").is_err() && at(d) && d.as_bytes()[3] >= b'4' && src.starts_with('#') {
                return crate::size::size(op, args).unwrap_or(3) + 1;
            }
        }
    }
    match crate::size::size(op, args) {
        Some(s) => s,
        None => {
            if std::env::var_os("FCC907_SIZE_WARN").is_some() {
                eprintln!("size? {} [{} {:?}]", crate::size::shape(op, args), op, args);
            }
            2
        }
    }
}

fn render(lines: &[Line]) -> String {
    let mut s = String::new();
    for l in lines {
        match l {
            Line::Raw(r) => {
                s.push_str(r);
                s.push('\n');
            }
            Line::Ins(op, a) => {
                if a.is_empty() {
                    let _ = writeln!(s, "\t{}", op);
                } else {
                    let _ = writeln!(s, "\t{}\t{}", op, a);
                }
            }
            Line::Label(l) => {
                let _ = writeln!(s, "{}:", l);
            }
            Line::Br(op, pre, l) => {
                let _ = writeln!(s, "\t{}\t{}{}", op, pre, l);
            }
            Line::Dbg(d) if d.starts_with('\u{0}') => {}
            Line::Dbg(d) if d.starts_with('\u{2}') => {
                let _ = writeln!(s, "{}", &d[1..]);
            }
            Line::Dbg(d) if d.starts_with('\u{7}') || d.starts_with('\u{8}') || d.starts_with('\u{6}') || d.starts_with('\u{e}') => {
                let _ = writeln!(s, "\t{}", &d[1..]);
            }
            Line::Dbg(d) => {
                let _ = writeln!(s, "\t{}", d);
            }
        }
    }
    s
}

/// A non-bitfield memory reference (member, element, dereference) in `e`.
fn mem_ref(e: &Expr) -> bool {
    match &strip_casts(e).kind {
        // (a global read through its address kept in a register: as the
        // variable itself)
        ExprKind::Deref(p) if matches!(&strip_casts(p).kind, ExprKind::Var(v) if &*v.borrow().name == ".g") && std::env::var("NOGREF").is_err() => false,
        ExprKind::Member(_, _, _, None) | ExprKind::Deref(_) | ExprKind::Call(..) => true,
        ExprKind::Bin(op, a, b) if !matches!(op, BinOp::LAnd | BinOp::LOr) => mem_ref(a) || mem_ref(b),
        ExprKind::Un(_, a) => mem_ref(a),
        _ => false,
    }
}

fn is_bitfield(e: &Expr) -> bool {
    matches!(strip_casts(e).kind, ExprKind::Member(_, _, _, Some(_)))
}

#[allow(dead_code)]
pub fn shape(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Const(v) => format!("{}", v),
        ExprKind::Var(v) => v.borrow().name.to_string(),
        ExprKind::Bin(op, a, b) => format!("({:?} {} {})", op, shape(a), shape(b)),
        ExprKind::Un(op, a) => format!("({:?} {})", op, shape(a)),
        ExprKind::Cast(a, i) => format!("(cast{} {})", if *i { "i" } else { "" }, shape(a)),
        ExprKind::Deref(a) => format!("*{}", shape(a)),
        ExprKind::Addr(a) => format!("&{}", shape(a)),
        ExprKind::Member(b, n, o, _) => format!("{}.{}@{}", shape(b), n, o),
        _ => "?".into(),
    }
}

/// The locals the plain statements before `v[k]` set (back to the last
/// statement that is not one).
fn defs_before(v: &[Stmt], k: usize) -> Vec<*const std::cell::RefCell<crate::ast::Var>> {
    let mut out = vec![];
    for s in v[..k].iter().rev() {
        match s {
            Stmt::Expr(e) => {
                if let ExprKind::Assign(op, l, _) = &e.kind {
                    if let ExprKind::Var(x) = &strip_casts(l).kind {
                        // (a compound assignment: not a value set afresh)
                        if op.is_some() && std::env::var("NOOPDEF").is_err() {
                            continue;
                        }
                        out.push(std::rc::Rc::as_ptr(x));
                    }
                }
            }
            Stmt::Empty(_) => {}
            _ => break,
        }
    }
    out
}

/// The optimizer's stand-in for the value an arm leaves in A.
fn is_atemp(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Var(v) if &*v.borrow().name == ".a")
}

/// A loop anywhere in the statement.
/// A loop in the statement:
/// the function numbered again late.
fn late_loop(s: &Stmt) -> bool {
    match s {
        Stmt::While(..) | Stmt::For(..) => true,
        // (probe pb17: a do loop with no branch in its body: not)
        Stmt::DoWhile(b, ..) => std::env::var("NODOPLAIN").is_ok() || late_loop(b) || { fn br(s: &Stmt) -> bool { match s { Stmt::If(..) | Stmt::Continue(_) | Stmt::Break(_) | Stmt::Switch(..) => true, Stmt::Block(v, ..) => v.iter().any(br), _ => false } } br(b) },
        Stmt::Block(v, ..) => v.iter().any(late_loop),
        Stmt::If(_, a, b, _) => late_loop(a) || b.as_ref().map_or(false, |b| late_loop(b)),
        Stmt::Switch(_, b, _) => late_loop(b),
        _ => false,
    }
}

fn stmt_has_loop(s: &Stmt) -> bool {
    match s {
        Stmt::While(..) | Stmt::DoWhile(..) | Stmt::For(..) => true,
        Stmt::Block(v, ..) => v.iter().any(stmt_has_loop),
        Stmt::If(_, a, b, _) => stmt_has_loop(a) || b.as_ref().map_or(false, |b| stmt_has_loop(b)),
        Stmt::Switch(_, b, _) => stmt_has_loop(b),
        _ => false,
    }
}

/// The loops in the statement.
fn count_loops(s: &Stmt) -> u32 {
    match s {
        Stmt::While(c, b, ..) | Stmt::For(_, Some(c), _, b, ..) if std::env::var("CHAINCOUNT").is_err() && matches!(strip_casts(c).kind, ExprKind::Bin(BinOp::LAnd | BinOp::LOr, ..)) => count_loops(b),
        Stmt::While(c, b, ..) if std::env::var("SECOUNT").is_ok() && { let mut x = false; crate::ast::walk_expr(c, &mut |e| x |= matches!(e.kind, ExprKind::IncDec(..) | ExprKind::Assign(..))); x } => count_loops(b),
        Stmt::While(_, b, ..) | Stmt::For(_, _, _, b, ..) => 1 + count_loops(b),
        Stmt::DoWhile(b, ..) => (std::env::var("DOCOUNT").is_ok() as u32) + count_loops(b),
        Stmt::Block(v, ..) => v.iter().map(count_loops).sum(),
        Stmt::If(_, a, b, _) => count_loops(a) + b.as_ref().map_or(0, |b| count_loops(b)),
        Stmt::Switch(_, b, _) => count_loops(b),
        _ => 0,
    }
}

/// The while and for loops of the statement, in source order.
fn collect_loops(s: &Stmt, out: &mut Vec<()>) {
    match s {
        Stmt::While(_, b, ..) | Stmt::For(_, _, _, b, ..) => {
            out.push(());
            collect_loops(b, out);
        }
        Stmt::DoWhile(b, ..) => collect_loops(b, out),
        Stmt::Block(v, ..) => v.iter().for_each(|x| collect_loops(x, out)),
        Stmt::If(_, a, b, _) => {
            collect_loops(a, out);
            if let Some(b) = b {
                collect_loops(b, out);
            }
        }
        Stmt::Switch(_, b, _) => collect_loops(b, out),
        _ => {}
    }
}

/// Placeholder numbers of labels given in the late pass.
const LATE_BASE: u32 = 70000;
/// Placeholder numbers of a guarded loop's labels given after its body.
const GUARD_BASE: u32 = 80000;
const CASE_BASE: u32 = 70000;
/// The placeholder number of a late function's exit label.
const EXIT_PH: u32 = 99000;

/// `from` (a whole label name) replaced by `to`.
fn replace_label(t: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(from) {
        let end = i + from.len();
        let next_digit = rest.as_bytes().get(end).map_or(false, |c| c.is_ascii_digit());
        out.push_str(&rest[..i]);
        out.push_str(if next_digit { from } else { to });
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// -O 3: a loop the original unrolls eight times: `while (v > 0) { ...; v--; }`,
/// `v` an unsigned word local the rest of the body leaves alone, with no
/// calls, loops or jumps in it.
fn unrollable(s: &Stmt) -> bool {
    let Stmt::While(c, body, ..) = s else { return false };
    let ExprKind::Bin(BinOp::Gt, a, k) = &strip_casts(c).kind else { return false };
    if const_of(strip_casts(k)) != Some(0) {
        return false;
    }
    let ExprKind::Var(v) = &strip_casts(a).kind else { return false };
    {
        let b = v.borrow();
        if b.global || !matches!(b.storage, Storage::Auto | Storage::Register) || b.addr_taken || b.ty.is_signed() || !b.ty.is_scalar() || b.ty.is_ptr() || b.ty.is_float() {
            return false;
        }
        if !matches!(b.ty.as_base(), Some(Base::UInt | Base::UShort)) {
            return false;
        }
    }
    let Stmt::Block(v_st, ..) = &**body else { return false };
    let Some((last, rest)) = v_st.split_last() else { return false };
    let Stmt::Expr(e) = last else { return false };
    if !matches!(&e.kind, ExprKind::IncDec(false, _, x) if matches!(&strip_casts(x).kind, ExprKind::Var(w) if Rc::ptr_eq(w, v))) {
        return false;
    }
    let mut ok = true;
    for st in rest {
        ok &= plain_body(st, v);
    }
    ok
}

fn plain_body(s: &Stmt, v: &VarRef) -> bool {
    let e_ok = |e: &Expr| {
        let mut ok = !has_call(e);
        crate::ast::walk_expr(e, &mut |x| ok &= !matches!(&x.kind, ExprKind::Var(w) if Rc::ptr_eq(w, v)));
        ok
    };
    match s {
        Stmt::Expr(e) => e_ok(e),
        Stmt::Block(b, ..) => b.iter().all(|x| plain_body(x, v)),
        Stmt::If(c, a, b, _) => e_ok(c) && plain_body(a, v) && b.as_ref().map_or(true, |b| plain_body(b, v)),
        Stmt::Empty(_) => true,
        _ => false,
    }
}

/// -O 3: `for (v = a; v < b; v++)`, a word counter and constant bounds: the
/// times the original unrolls it (the largest divisor of its count up to five).
fn stmt_has_cont(s: &Stmt) -> bool {
    match s {
        Stmt::Continue(_) => true,
        Stmt::Block(v, ..) => v.iter().any(stmt_has_cont),
        Stmt::If(_, a, b, _) => stmt_has_cont(a) || b.as_ref().map_or(false, |b| stmt_has_cont(b)),
        _ => false,
    }
}
fn unroll_factor(init: Option<&Expr>, c: Option<&Expr>, step: Option<&Expr>) -> Option<u32> {
    let mut init = strip_casts(init?);
    if std::env::var("NOUNRCI").is_err() {
        while let ExprKind::Comma(x, _) = &init.kind {
            init = strip_casts(x);
        }
    }
    let ExprKind::Assign(None, v, a) = &init.kind else { return None };
    let ExprKind::Var(v) = &strip_casts(v).kind else { return None };
    {
        let b = v.borrow();
        if b.global || b.addr_taken || b.ty.size(&Model::default()) != 2 || !b.ty.is_integer() {
            return None;
        }
    }
    let a = const_of(strip_casts(a))?;
    let ExprKind::Bin(op, x, k) = &strip_casts(c?).kind else { return None };
    if !matches!(&strip_casts(x).kind, ExprKind::Var(w) if Rc::ptr_eq(w, v)) {
        return None;
    }
    let k = const_of(strip_casts(k))?;
    let n = match op {
        BinOp::Lt => k - a,
        BinOp::Le => k - a + 1,
        _ => return None,
    };
    let mut step = strip_casts(step?);
    if let ExprKind::Comma(a, _) = &step.kind {
        step = strip_casts(a);
    }
    if !matches!(&step.kind, ExprKind::IncDec(true, _, w) if matches!(&strip_casts(w).kind, ExprKind::Var(w) if Rc::ptr_eq(w, v))) {
        return None;
    }
    if n < 2 {
        return None;
    }
    (2..=5u32).rev().find(|&f| n % f as i64 == 0)
}

fn has_unrollable(s: &Stmt) -> bool {
    match s {
        _ if unrollable(s) => true,
        Stmt::While(_, b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => has_unrollable(b),
        Stmt::Block(v, ..) => v.iter().any(has_unrollable),
        Stmt::If(_, a, b, _) => has_unrollable(a) || b.as_ref().map_or(false, |b| has_unrollable(b)),
        _ => false,
    }
}

/// `&(*q).m` with m at offset 0 (and casts): q.
fn peel_member0(e: &Expr) -> &Expr {
    let mut e = strip_casts(e);
    while let ExprKind::Addr(m) = &e.kind {
        match (&m.kind, ptr_disp(m)) {
            (ExprKind::Member(_, _, 0, None), Some((q, 0))) => e = strip_casts(q),
            _ => break,
        }
    }
    e
}

/// A far element's address in a copy, by its parts.
enum CopyAddr<'e> {
    /// (&sym + row) + y, or &sym + (row + y)
    A { sym: &'e Expr, row: &'e Expr, y: &'e Expr, sym_first: bool },
    /// &sym + y
    C { sym: &'e Expr, y: &'e Expr },
    /// &sym + y << sh
    D { sym: &'e Expr, y: &'e Expr, sh: u32 },
    /// (&sym + (row + col << sh)) + y
    B { sym: &'e Expr, row: &'e Expr, col: &'e Expr, sh: u32, y: &'e Expr },
}

fn is_sym_addr(e: &Expr) -> bool {
    matches!(&strip_ptr_casts(e).kind, ExprKind::Addr(x) if matches!(x.kind, ExprKind::Var(_)))
}

/// Casts (explicit too) between pointers of one size taken off.
fn strip_ptr_casts(e: &Expr) -> &Expr {
    let mut e = strip_casts(e);
    while let ExprKind::Cast(x, _) = &e.kind {
        if !(e.ty.is_ptr() && (x.ty.is_ptr() || x.ty.is_array())) {
            break;
        }
        e = strip_casts(x);
    }
    e
}

fn copy_addr<'e>(p: &'e Expr) -> Option<CopyAddr<'e>> {
    let leaf = |x: &Expr| !calls_helper(x) && !has_call(x) && const_of(x).is_none();
    let row = |x: &Expr| calls_helper(x) && !has_call(x);
    let ExprKind::Bin(BinOp::Add, a, b) = &peel_member0(p).kind else { return None };
    if is_sym_addr(a) && leaf(b) && !needs_r0(b) && !matches!(strip_casts(b).kind, ExprKind::Bin(BinOp::Mul, ..)) {
        return Some(CopyAddr::C { sym: a, y: b });
    }
    // &sym + y << sh
    if is_sym_addr(a) {
        if let ExprKind::Bin(BinOp::Mul, y, k) = &strip_casts(b).kind {
            if let Some(k) = const_of(k).filter(|k| *k > 1 && k & (k - 1) == 0) {
                if leaf(y) {
                    return Some(CopyAddr::D { sym: a, y, sh: k.trailing_zeros() });
                }
            }
        }
    }
    // &sym + (row + y)
    if is_sym_addr(a) {
        if let ExprKind::Bin(BinOp::Add, r, y) = &strip_casts(b).kind {
            if row(r) && leaf(y) {
                return Some(CopyAddr::A { sym: strip_casts(a), row: r, y, sym_first: false });
            }
        }
        return None;
    }
    if !leaf(b) {
        return None;
    }
    let ExprKind::Bin(BinOp::Add, s, q) = &peel_member0(a).kind else { return None };
    if !is_sym_addr(s) {
        return None;
    }
    if let ExprKind::Bin(BinOp::Add, r, c) = &strip_casts(q).kind {
        if let ExprKind::Bin(BinOp::Mul, cn, k) = &strip_casts(c).kind {
            if let Some(k) = const_of(k).filter(|k| *k > 8 && k & (k - 1) == 0) {
                if row(r) && leaf(cn) {
                    return Some(CopyAddr::B { sym: strip_casts(s), row: r, col: cn, sh: k.trailing_zeros(), y: b });
                }
            }
        }
        return None;
    }
    if row(q) {
        return Some(CopyAddr::A { sym: strip_casts(s), row: q, y: b, sym_first: true });
    }
    None
}

/// Far data: `*p = *q`, bytes or words, both addresses computed with a
/// helper, as their parts and displacements.
fn far_copy<'e>(l: &'e Expr, r: &'e Expr, m: &Model) -> Option<((CopyAddr<'e>, i32), (CopyAddr<'e>, i32))> {
    let (ExprKind::Deref(lp), ExprKind::Deref(rp)) = (&l.kind, &strip_casts(r).kind) else { return None };
    if l.ty.size(m) > 4 || strip_casts(r).ty.size(m) != l.ty.size(m) || lp.ty.size(m) != 4 || rp.ty.size(m) != 4 {
        return None;
    }
    if !matches!(l.kind, ExprKind::Deref(_)) || l.ty.is_struct() {
        return None;
    }
    let (lb, ld) = split_disp(lp);
    let (rb, rd) = split_disp(rp);
    if !(0..=127).contains(&ld) || !(0..=127).contains(&rd) {
        return None;
    }
    let (da, sa) = (copy_addr(lb)?, copy_addr(rb)?);
    if l.ty.size(m) == 4 && !matches!(da, CopyAddr::D { .. }) {
        return None;
    }
    match (&da, &sa) {
        (CopyAddr::A { .. }, CopyAddr::A { .. }) | (CopyAddr::B { .. }, CopyAddr::B { .. }) | (CopyAddr::C { .. }, CopyAddr::C { .. }) => Some(((da, ld), (sa, rd))),
        (CopyAddr::C { .. }, CopyAddr::A { sym_first: true, .. }) => Some(((da, ld), (sa, rd))),
        (CopyAddr::D { .. }, CopyAddr::A { sym_first: true, y, .. }) if l.ty.size(m) == 4 && matches!(&strip_casts(y).kind, ExprKind::Bin(BinOp::Mul, ..)) => Some(((da, ld), (sa, rd))),
        _ => None,
    }
}

/// Far data: the temporaries the function's far copies take: words (for
/// a copy whose value is used) and longs.
fn copy_temp_count(body: &Stmt, m: &Model) -> (usize, usize) {
    fn roots(s: &Stmt, v: &mut Vec<*const Expr>) {
        match s {
            Stmt::Expr(e) => v.push(e as *const Expr),
            Stmt::Block(b, _, _) => b.iter().for_each(|x| roots(x, v)),
            Stmt::If(_, a, b, _) => {
                roots(a, v);
                if let Some(b) = b {
                    roots(b, v);
                }
            }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::Switch(_, b, _) => roots(b, v),
            Stmt::For(i, _, st, b, ..) => {
                for e in [i, st].into_iter().flatten() {
                    v.push(e as *const Expr);
                }
                roots(b, v);
            }
            _ => {}
        }
    }
    let mut top = vec![];
    roots(body, &mut top);
    let (mut w, mut n) = (0, 0);
    crate::ast::walk_stmt(body, &mut |e| {
        if let ExprKind::Assign(None, l, r) = &e.kind {
            if let Some((d, _)) = far_copy(l, r, m) {
                let want = !top.contains(&(e as *const Expr));
                match d.0 {
                    CopyAddr::B { .. } if !want => n = n.max(3),
                    CopyAddr::A { .. } if want => {
                        w = 1;
                        n = n.max(1);
                    }
                    CopyAddr::A { .. } => n = n.max(2),
                    _ => {}
                }
            }
        }
    });
    (w, n)
}

thread_local! {
    /// (the operands of a chain given their statement's line again)
    static RELINED: std::cell::RefCell<std::collections::HashSet<usize>> = Default::default();
}

thread_local! {
    /// (the line of an address just put aside)
    static PA_LINE: std::cell::Cell<Option<u32>> = Default::default();
}

/// A variable, or one reached through a kept address: its key.
fn step_key(e: &Expr) -> Option<(*const std::cell::RefCell<Var>, bool)> {
    match &e.kind {
        ExprKind::Var(v) => Some((Rc::as_ptr(v), false)),
        ExprKind::Deref(p) => match &strip_casts(p).kind {
            ExprKind::Var(v) => Some((Rc::as_ptr(v), true)),
            _ => None,
        },
        _ => None,
    }
}

/// Returns of a local whose only setting before them (in the text, outside
/// loops) is a constant at the body's top level: that constant.
fn ret_known_consts(body: &Stmt) -> std::collections::HashMap<*const Stmt, i64> {
    let mut out = std::collections::HashMap::new();
    let Stmt::Block(v, ..) = body else { return out };
    let mut gotos = false;
    fn any_goto(s: &Stmt, g: &mut bool) {
        match s {
            Stmt::Goto(..) | Stmt::Label(..) | Stmt::Asm(..) => *g = true,
            Stmt::Block(v, ..) => v.iter().for_each(|x| any_goto(x, g)),
            Stmt::If(_, a, b, _) => { any_goto(a, g); if let Some(b) = b { any_goto(b, g); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => any_goto(b, g),
            _ => {}
        }
    }
    any_goto(body, &mut gotos);
    if gotos {
        return out;
    }
    fn var_of(e: &Expr) -> Option<*const std::cell::RefCell<crate::ast::Var>> {
        match &e.kind {
            ExprKind::Var(v) => Some(Rc::as_ptr(v)),
            ExprKind::Cast(x, _) => var_of(x),
            _ => None,
        }
    }
    // (each local's settings: the line of each, and whether its address is taken)
    let mut sets: std::collections::HashMap<*const std::cell::RefCell<crate::ast::Var>, Vec<u32>> = Default::default();
    let mut addr: std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>> = Default::default();
    crate::ast::walk_stmt(body, &mut |e| match &e.kind {
        ExprKind::Assign(_, l, _) | ExprKind::IncDec(_, _, l) => {
            if let ExprKind::Var(x) = &l.kind {
                sets.entry(Rc::as_ptr(x)).or_default().push(e.line);
            }
        }
        ExprKind::Addr(x) => {
            if let ExprKind::Var(x) = &x.kind {
                addr.insert(Rc::as_ptr(x));
            }
        }
        _ => {}
    });
    fn decls(s: &Stmt, d: &mut std::collections::HashSet<*const std::cell::RefCell<crate::ast::Var>>) {
        match s {
            Stmt::Decl(x, _) => { if x.borrow().has_init || x.borrow().init.is_some() { d.insert(Rc::as_ptr(x)); } }
            Stmt::Block(v, ..) => v.iter().for_each(|x| decls(x, d)),
            Stmt::If(_, a, b, _) => { decls(a, d); if let Some(b) = b { decls(b, d); } }
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) | Stmt::Switch(_, b, _) => decls(b, d),
            _ => {}
        }
    }
    let mut dd = Default::default();
    decls(body, &mut dd);
    let mut known: std::collections::HashMap<*const std::cell::RefCell<crate::ast::Var>, (i64, u32)> = Default::default();
    for (p, st) in v.iter().enumerate() {
        if let Stmt::Expr(e) = st {
            if let ExprKind::Assign(None, l, r) = &e.kind {
                if let (ExprKind::Var(x), Some(k)) = (&l.kind, const_of(strip_casts(r))) {
                    let k = &k;
                    let x = Rc::as_ptr(x);
                    let xb = unsafe { &*x }.borrow();
                    let local = !xb.global && !xb.param && !matches!(xb.storage, crate::ast::Storage::Static | crate::ast::Storage::Extern);
                    drop(xb);
                    if local && !addr.contains(&x) && !dd.contains(&x) && !known.contains_key(&x) {
                        known.insert(x, (*k, e.line));
                    }
                }
            }
        }
        let _ = p;
    }
    fn rets(s: &Stmt, in_loop: bool, f: &mut dyn FnMut(&Stmt, bool)) {
        match s {
            Stmt::Return(..) => f(s, in_loop),
            Stmt::Block(v, ..) => v.iter().for_each(|x| rets(x, in_loop, f)),
            Stmt::If(_, a, b, _) => { rets(a, in_loop, f); if let Some(b) = b { rets(b, in_loop, f); } }
            Stmt::Switch(_, b, _) => rets(b, in_loop, f),
            Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => rets(b, true, f),
            _ => {}
        }
    }
    rets(body, false, &mut |s, in_loop| {
        let Stmt::Return(Some(e), rl) = s else { return };
        if in_loop {
            return;
        }
        let Some(x) = var_of(e) else { return };
        let Some(&(k, kl)) = known.get(&x) else { return };
        if kl >= *rl {
            return;
        }
        if sets.get(&x).map_or(false, |ls| ls.iter().any(|&l| l != kl && l <= *rl)) {
            return;
        }
        out.insert(s as *const Stmt, k);
    });
    out
}

/// Every return of the body gives the same local (two or more, the last
/// statement one of them).
fn ret_same_local(body: &Stmt) -> bool {
    let Stmt::Block(v, ..) = body else { return false };
    let Some(Stmt::Return(Some(last), _)) = v.iter().rev().find(|x| !matches!(x, Stmt::Empty(_))) else { return false };
    let ExprKind::Var(x) = &strip_casts(last).kind else { return false };
    {
        let xb = x.borrow();
        if xb.global || xb.addr_taken || xb.ty.q & Q_VOLATILE != 0 || matches!(xb.storage, Storage::Static | Storage::Extern) || !xb.ty.is_integer() {
            return false;
        }
    }
    let mut n = 0;
    let mut same = true;
    fn rets(s: &Stmt, f: &mut dyn FnMut(&Option<Expr>)) {
        match s {
            Stmt::Return(e, _) => f(e),
            Stmt::Block(v, ..) => v.iter().for_each(|x| rets(x, f)),
            Stmt::If(_, a, b, _) => { rets(a, f); if let Some(b) = b { rets(b, f); } }
            Stmt::Switch(_, b, _) | Stmt::While(_, b, ..) | Stmt::DoWhile(b, ..) | Stmt::For(_, _, _, b, ..) => rets(b, f),
            _ => {}
        }
    }
    rets(body, &mut |e| {
        n += 1;
        same &= matches!(e, Some(e) if matches!(&strip_casts(e).kind, ExprKind::Var(y) if Rc::ptr_eq(x, y)));
    });
    same && n >= 2
}

// ---------------------------------------------------------------- far data: ADB for I/O tests
// (far data: an if whose test ends in I/O reads (or reads nothing from
// memory) and whose then arm starts with an I/O access has ADB set to bank
// 0 before the test; 0 an I/O access, 1 other data, 2 a call)
fn adb_events(e: &Expr, ev: &mut Vec<u8>) {
    match &e.kind {
        ExprKind::Var(v) => {
            let b = v.borrow();
            if (b.global || b.label.is_some()) && !b.ty.is_func() {
                ev.push(if b.ty.q & crate::ast::Q_IO != 0 { 0 } else { 1 });
            }
        }
        ExprKind::Call(f, args) => {
            for a in args.iter().rev() {
                adb_events(a, ev);
            }
            if !matches!(f.kind, ExprKind::Var(_)) {
                adb_events(f, ev);
            }
            ev.push(2);
        }
        ExprKind::Assign(op, l, r) => {
            if op.is_some() {
                adb_events(l, ev);
            }
            adb_events(r, ev);
            adb_events(l, ev);
        }
        ExprKind::Bin(_, x, y) | ExprKind::Comma(x, y) => {
            adb_events(x, ev);
            adb_events(y, ev);
        }
        ExprKind::Cond(c, x, y) => {
            adb_events(c, ev);
            adb_events(x, ev);
            adb_events(y, ev);
        }
        // (a datum's address: its bank's data)
        ExprKind::Addr(x) => {
            let mut v = Vec::new();
            adb_events(x, &mut v);
            ev.extend(v.into_iter().map(|e| if e == 0 { 0 } else { 1 }));
        }
        // (3: through a pointer of no data's address)
        ExprKind::Deref(x) => {
            let n = ev.len();
            adb_events(x, ev);
            if !ev[n..].contains(&1) {
                ev.push(3);
            }
        }
        ExprKind::Un(_, x) | ExprKind::IncDec(_, _, x) | ExprKind::Cast(x, _) | ExprKind::Member(x, ..) => adb_events(x, ev),
        ExprKind::Builtin(_, args) => {
            for a in args {
                adb_events(a, ev);
            }
        }
        _ => {}
    }
}

/// the first data event of a statement: Ok(None) when it has none
fn adb_first(s: &Stmt) -> Result<Option<u8>, ()> {
    let of = |e: &Expr| {
        let mut v = Vec::new();
        adb_events(e, &mut v);
        v.first().copied()
    };
    match s {
        Stmt::Expr(e) if of(e) == Some(3) => Err(()),
        Stmt::Expr(e) => Ok(of(e)),
        Stmt::Block(v, ..) => {
            for x in v {
                match adb_first(x) {
                    Ok(None) => continue,
                    r => return r,
                }
            }
            Ok(None)
        }
        Stmt::If(c, ..) => of(c).map(Some).ok_or(()),
        Stmt::Return(Some(e), _) => Ok(of(e)),
        Stmt::Empty(_) => Ok(None),
        _ => Err(()),
    }
}

/// 'A': ADB set at the test's start (as early as it can go); 'B': before
/// the test's first I/O access after its last other data; None: neither
fn adb0_mode(c: &Expr, then: &Stmt) -> Option<char> {
    let io_first = adb_first(then) == Ok(Some(0));
    fn parts<'a>(e: &'a Expr, v: &mut Vec<&'a Expr>) {
        match &e.kind {
            ExprKind::Bin(BinOp::LAnd | BinOp::LOr, x, y) => {
                parts(x, v);
                parts(y, v);
            }
            _ => v.push(e),
        }
    }
    // (not for an || chain)
    if std::env::var("NOADB0OR").is_err() && matches!(c.kind, ExprKind::Bin(BinOp::LOr, ..)) {
        return None;
    }
    let mut ps = Vec::new();
    parts(c, &mut ps);
    let evs: Vec<Vec<u8>> = ps.iter().map(|p| { let mut v = Vec::new(); adb_events(p, &mut v); v }).collect();
    let z = |x: &u8| *x == 0 || *x == 3;
    if std::env::var("DBGADB0").is_ok() {
        eprintln!("adb0 {:?} io_first {}", evs, io_first);
    }
    // (a test of two or more I/O parts: whatever the arm starts with)
    match evs.iter().rposition(|e| !e.iter().all(z)) {
        None if evs.iter().any(|e| e.contains(&0)) && (io_first || evs.len() >= 3 && std::env::var("NOADB0MULTI").is_err()) => Some('A'),
        // (a test reading no I/O: only after an I/O access in its block)
        None if io_first && std::env::var("NOADB0C").is_err() => Some('C'),
        Some(k) if k + 1 < evs.len() && io_first && evs[k + 1..].iter().all(|e| e.contains(&0) && e.iter().all(z)) => Some('B'),
        _ => None,
    }
}

/// far data: ADB set to bank 0 as early as it can go before the end of
/// `out`, unless known to be 0 there: the index of the two lines put in
fn adb0_insert(out: &mut Vec<Line>, io: &[String], need_io: bool) -> Option<usize> {
    let ins = adb0_point(out, out.len(), io)?;
    if need_io && !out[ins..].iter().any(|l| matches!(l, Line::Ins(_, a) | Line::Br(_, a, _) if a.contains("I:_"))) {
        return None;
    }
    out.insert(ins, Line::Ins("MOVN".into(), "A, #0".into()));
    out.insert(ins + 1, Line::Ins("MOV".into(), "ADB, A".into()));
    Some(ins)
}

/// far data: the earliest point before `p` bank 0 can be set (None: known
/// to be set there already)
fn adb0_point(out: &[Line], p: usize, io: &[String]) -> Option<usize> {
    let opa = |l: &Line| -> Option<(String, String)> {
        match l {
            Line::Ins(o, a) => Some((o.clone(), a.clone())),
            Line::Br(o, a, _) => Some((o.clone(), a.clone())),
            _ => None,
        }
    };
    let mut j = p;
    while j > 0 {
        match &out[j - 1] {
            Line::Label(_) | Line::Br(..) => break,
            Line::Ins(o, a) if a.contains("ADB") || o.starts_with("CALL") => break,
            _ => j -= 1,
        }
    }
    // (the bank there)
    let mut k = j;
    let zero = loop {
        if k == 0 {
            break false;
        }
        match &out[k - 1] {
            Line::Label(_) => break false,
            l => {
                if let Some((o, a)) = opa(l) {
                    if o.starts_with("CALL") {
                        break false;
                    }
                    if o == "MOV" && a == "ADB, A" {
                        break k >= 2 && matches!(&out[k - 2], Line::Ins(o2, a2) if o2 == "MOVN" && a2 == "A, #0");
                    }
                    if let Some(q) = a.find("ADB:") {
                        let s: String = a[q + 4..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                        break io.iter().any(|x| *x == s);
                    }
                }
                k -= 1;
            }
        }
    };
    if zero {
        return None;
    }
    let mut ins = j;
    while ins < p && matches!(out[ins], Line::Dbg(_)) {
        ins += 1;
    }
    // (after an access in A's statement: at the next statement's start)
    if ins == j && j > 0 && j < p && matches!(&out[j - 1], Line::Ins(..)) {
        match out[j..p].iter().position(|l| matches!(l, Line::Dbg(d) if d.starts_with("._LINE"))) {
            Some(q) => {
                ins = j + q;
                while ins < p && matches!(out[ins], Line::Dbg(_)) {
                    ins += 1;
                }
            }
            None => ins = p,
        }
    }
    Some(ins)
}
