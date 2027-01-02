//! fcc907s: a reimplementation of the Fujitsu Softune F2MC-16 C compiler
//! driver (FCC907S.EXE) and its passes (CPPS.EXE, CCOMS.EXE), aiming for
//! output identical to V30L10.

mod ast;
mod bankchk;
mod codegen;
mod dbg;
mod freassoc;
mod fcse;
mod ffactor;
mod funroll;
mod condsplit;
mod deadloop;
mod dwfwd;
mod emptyhead;
mod gsink;
mod kmerge;
mod lex;
mod loopa;
mod pmem2;
mod avail;
mod simple;
mod inlbody;
mod opt;
mod parse;
mod pp;
mod size;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub struct Config {
    pub cpu: String,
    pub model: String,
    pub debug: bool,
    pub opt: u32,
    /// -O was given (otherwise nothing is optimized)
    pub opt_set: bool,
    pub mode: Mode,
    pub output: Option<PathBuf>,
    pub include: Vec<PathBuf>,
    pub defines: Vec<(String, Option<String>)>,
    pub undefs: Vec<String>,
    pub sections: Vec<(String, String, Option<String>, Option<String>)>,
    pub uchar: bool,
    pub ubit: bool,
    pub ramconst: bool,
    /// -J c
    pub strict: bool,
    /// -ilm n / -regbank n: set at each function's entry
    pub ilm: Option<u32>,
    pub regbank: Option<u32>,
    pub files: Vec<PathBuf>,
    pub cmsg: bool,
    pub version: bool,
    pub tool_dir: Option<PathBuf>,
    /// Name the original would give the temporary .i (debug `._FILE`).
    pub temp_i: String,
    /// Windows-style path printed for the standard include directory.
    pub sys_include_display: String,
    pub warn: u32,
    pub kopts: Vec<String>,
    /// -INF LINENO / SRCIN: a comment before each statement
    pub inf: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    E,
    P,
    S,
    C,
}

impl Config {
    /// The optimization level in effect: 0 unless -O (or -K SPEED/SIZE)
    pub fn level(&self) -> u32 {
        if self.opt_set {
            self.opt
        } else if self.kopts.iter().any(|k| k == "SPEED" || k == "SIZE") {
            4
        } else {
            0
        }
    }
}

fn usage() {
    print!("{}", include_str!("usage.txt"));
}

fn parse_args(args: Vec<String>, cfg: &mut Config, depth: u32) -> Result<(), String> {
    let mut i = 0;
    let need = |i: &mut usize, a: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).cloned().ok_or_else(|| format!("*** E4003D : Illegal vaule ({})", a))
    };
    while i < args.len() {
        let a = args[i].clone();
        if !a.starts_with('-') {
            cfg.files.push(PathBuf::from(a));
            i += 1;
            continue;
        }
        // options taking a value, either attached or separate
        let (name, attached) = split_opt(&a);
        match name {
            "-E" => cfg.mode = Mode::E,
            "-P" => {
                if cfg.mode != Mode::E {
                    cfg.mode = Mode::P
                }
            }
            "-S" => {
                if cfg.mode == Mode::C {
                    cfg.mode = Mode::S
                }
            }
            "-c" => {}
            "-g" => cfg.debug = true,
            "-cmsg" => cfg.cmsg = true,
            "-V" => cfg.version = true,
            "-help" => {
                usage();
                std::process::exit(0);
            }
            "-ramconst" => cfg.ramconst = true,
            "-Xdof" | "-except" | "-ssb" | "-C" | "-H" => {}
            "-o" => cfg.output = Some(PathBuf::from(attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?)),
            "-I" => cfg.include.push(PathBuf::from(attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?)),
            "-D" => {
                let v = attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?;
                match v.split_once('=') {
                    Some((n, x)) => cfg.defines.push((n.to_string(), Some(x.to_string()))),
                    None => cfg.defines.push((v, None)),
                }
            }
            "-U" => cfg.undefs.push(attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?),
            "-O" => {
                // -O [0-4]: level may follow as next arg
                let v = match attached {
                    Some(v) => v,
                    None => {
                        if args.get(i + 1).map(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit()) == Some(true) {
                            i += 1;
                            args[i].clone()
                        } else {
                            "2".into()
                        }
                    }
                };
                cfg.opt = v.parse().map_err(|_| "*** E4014D : Illegal optimize level".to_string())?;
                cfg.opt_set = true;
            }
            "-cpu" => cfg.cpu = need(&mut i, &a)?,
            "-model" => cfg.model = need(&mut i, &a)?.to_ascii_uppercase(),
            "-w" => cfg.warn = need(&mut i, &a)?.parse().unwrap_or(1),
            "-ilm" | "-regbank" => {
                let v = attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?;
                let n: u32 = v.parse().map_err(|_| format!("*** E4004D : Illegal sub-parameter({} {})", name, v))?;
                if name == "-ilm" { cfg.ilm = Some(n) } else { cfg.regbank = Some(n) }
            }
            "-J" => {
                let v = attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?;
                match v.as_str() {
                    "a" => cfg.strict = false,
                    "c" => cfg.strict = true,
                    _ => return Err(format!("*** E4004D : Illegal sub-parameter(-J {})", v)),
                }
            }
            "-INF" => {
                let v = need(&mut i, &a)?;
                for k in v.split(',') {
                    let k = k.to_ascii_uppercase();
                    if k == "LINENO" || k == "SRCIN" {
                        cfg.inf = Some(k);
                    }
                }
            }
            "-xauto" | "-x" => {
                if attached.is_none() {
                    need(&mut i, &a)?;
                }
            }
            "-T" | "-Y" => {
                if attached.is_none() {
                    need(&mut i, &a)?;
                }
            }
            "-K" => {
                let v = attached.map(Ok).unwrap_or_else(|| need(&mut i, &a))?;
                for k in v.split(',') {
                    match k.to_ascii_uppercase().as_str() {
                        "SCHAR" => cfg.uchar = false,
                        "UCHAR" => cfg.uchar = true,
                        "SBIT" => cfg.ubit = false,
                        "UBIT" => cfg.ubit = true,
                        // (documented, but refused by the original for every CPU)
                        "A1" | "A2" => return Err(format!("*** E4004D : Illegal sub-parameter(-K {})", k)),
                        other => cfg.kopts.push(other.to_string()),
                    }
                }
            }
            "-s" => {
                // -s defname=newname[,attr[,address]]
                let v = need(&mut i, &a)?;
                let (def, rest) = v.split_once('=').ok_or("*** E4011D : Illegal section name")?;
                let mut parts = rest.split(',');
                let new = parts.next().unwrap_or("").to_string();
                let attr = parts.next().map(|s| s.to_string());
                let addr = parts.next().map(|s| s.to_string());
                cfg.sections.push((def.to_string(), new, attr, addr));
            }
            "-f" => {
                let f = need(&mut i, &a)?;
                if depth >= 8 {
                    return Err("*** E4007D : Nested option-file exceeds 8".into());
                }
                let text = std::fs::read_to_string(&f).map_err(|_| "*** E4006D : Can not open option-file".to_string())?;
                let mut v = vec![];
                for line in text.lines() {
                    let line = line.split('#').next().unwrap_or("");
                    v.extend(line.split_whitespace().map(|s| s.trim_matches('"').to_string()));
                }
                parse_args(v, cfg, depth + 1)?;
            }
            "-temp-i" => cfg.temp_i = need(&mut i, &a)?,
            "-sys-include-display" => cfg.sys_include_display = need(&mut i, &a)?,
            "-tool-dir" => cfg.tool_dir = Some(PathBuf::from(need(&mut i, &a)?)),
            _ => return Err(format!("*** E4002D : Illegal option-name ({})", a)),
        }
        i += 1;
    }
    Ok(())
}

/// Splits "-Ifoo" into ("-I", Some("foo")) for single-letter value options.
fn split_opt(a: &str) -> (&str, Option<String>) {
    for p in ["-I", "-D", "-U", "-o", "-K", "-O"] {
        if a.len() > p.len() && a.starts_with(p) && !a.starts_with("-ilm") && a != "-INF" {
            return (p, Some(a[p.len()..].to_string()));
        }
    }
    (a, None)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tool_dir = std::env::var_os("FETOOL").map(PathBuf::from);
    let mut cfg = Config {
        cpu: String::new(),
        model: "SMALL".into(),
        debug: false,
        opt: 2,
        opt_set: false,
        mode: Mode::C,
        output: None,
        include: vec![],
        defines: vec![],
        undefs: vec![],
        sections: vec![],
        uchar: true,
        ubit: true,
        ramconst: false,
        strict: false,
        ilm: None,
        regbank: None,
        files: vec![],
        cmsg: false,
        version: false,
        tool_dir,
        temp_i: std::env::var("FCC907_TEMP_I").unwrap_or_else(|_| "C:\\TEMP\\f0000.i".into()),
        sys_include_display: std::env::var("FCC907_INCLUDE_DISPLAY").unwrap_or_default(),
        warn: 1,
        inf: None,
        kopts: vec![],
    };
    if let Err(e) = parse_args(args, &mut cfg, 0) {
        eprintln!("{}", e);
        return ExitCode::from(1);
    }
    if cfg.version {
        println!("F2MC-16 Family SOFTUNE C Compiler V30L10.");
        println!("ALL RIGHTS RESERVED, COPYRIGHT (C) FUJITSU LIMITED 1986");
        println!("LICENSED MATERIAL - PROGRAM PROPERTY OF FUJITSU LIMITED");
    }
    if cfg.files.is_empty() {
        if cfg.version {
            return ExitCode::SUCCESS;
        }
        eprintln!("*** E4001D : Source filename not specified");
        return ExitCode::from(1);
    }
    if cfg.cpu.is_empty() {
        eprintln!("*** E4021D : option -cpu is not defined.");
        return ExitCode::from(1);
    }
    let mut failed = false;
    for f in cfg.files.clone() {
        if !compile_one(&cfg, &f) {
            failed = true;
        }
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

/// The CPU's family from the tool's 907.CSV ("FMC16LX", "FMC16F", ...).
pub fn cpu_family(cfg: &Config) -> Option<String> {
    let csv = sys_include_dir(cfg)?.parent()?.join("907.CSV");
    let text = std::fs::read(&csv).ok()?;
    let text = String::from_utf8_lossy(&text);
    let cpu = cfg.cpu.to_ascii_uppercase();
    text.lines().skip(1).find_map(|l| {
        let mut f = l.split(',');
        let name = f.next()?.trim().to_ascii_uppercase();
        if name == cpu { f.next().map(|x| x.trim().to_string()) } else { None }
    })
}

fn sys_include_dir(cfg: &Config) -> Option<PathBuf> {
    if let Ok(d) = std::env::var("INC907") {
        return Some(PathBuf::from(d));
    }
    cfg.tool_dir.as_ref().map(|t| t.join("lib").join("907").join("include"))
}

fn compile_one(cfg: &Config, file: &Path) -> bool {
    // (the original's driver lower-cases the source file's path:
    // "subdir\\kvvc.c")
    let display = file.to_string_lossy().replace('/', "\\").to_lowercase();
    let mut defines = vec![
        (format!("__CPU_{}__", cpu_family(cfg).as_deref().and_then(|f| f.strip_prefix("FMC")).unwrap_or("16LX")), None),
        (format!("__CPU_{}__", cfg.cpu.to_ascii_uppercase()), None),
        ("__COMPILER_FCC907__".to_string(), None),
    ];
    defines.extend(cfg.defines.clone());
    let sysdir = sys_include_dir(cfg);
    let sys_display = if !cfg.sys_include_display.is_empty() {
        Some(cfg.sys_include_display.clone())
    } else {
        sysdir.as_ref().map(|d| d.to_string_lossy().replace('/', "\\"))
    };
    let opts = pp::Options {
        include_dirs: cfg.include.clone(),
        sys_dirs: sysdir.into_iter().collect(),
        defines,
        undefs: cfg.undefs.clone(),
        sys_display,
        keep_comments: false,
    };
    // (several files on the command line: none takes what the one before
    // left, its functions' label counts, the functions taken out of
    // NOSCLOOP or its variables' reference counts (NOFILECLR))
    if std::env::var("NOFILECLR").is_err() {
        codegen::file_reset();
        crate::opt::SCLOOP_OFF.with(|h| h.borrow_mut().clear());
        parse::REF_COUNT.with(|m| m.borrow_mut().clear());
        parse::AGGROW.with(|m| m.borrow_mut().clear());
    }
    let pre = pp::Pp::new(opts).run(file, &display);
    if pre.errors > 0 {
        return false;
    }
    let stem = file.file_stem().unwrap().to_string_lossy().to_string();
    match cfg.mode {
        Mode::E => {
            print!("{}", pre.text);
            return true;
        }
        Mode::P => {
            let out = cfg.output.clone().unwrap_or_else(|| PathBuf::from(format!("{}.i", stem)));
            return std::fs::write(out, pre.text.replace('\n', "\r\n")).is_ok();
        }
        _ => {}
    }
    let model = ast::Model {
        far_code: matches!(cfg.model.as_str(), "MEDIUM" | "LARGE"),
        far_data: matches!(cfg.model.as_str(), "COMPACT" | "LARGE"),
    };
    let files: Vec<String> = pre.files.iter().map(|f| f.name.clone()).collect();
    let fconst = cfg.kopts.iter().fold(false, |f, k| match k.to_ascii_uppercase().as_str() { "FCONST" => true, "DCONST" => false, _ => f });
    let popts = parse::Opts { strict: cfg.strict, uchar: cfg.uchar, fconst, ubit: cfg.ubit, model: model.clone(), fold_const: cfg.level() >= 1 && std::env::var("NOCONSTG").is_err(), o0_memarr: cfg.level() == 0 && std::env::var("NOO0MEMARR").is_err(), gaddr: cfg.level() >= 1 && std::env::var("NOGADDR").is_err(), o0_null: cfg.level() == 0 && std::env::var("NONULLCMP").is_err(), o0_fpk: cfg.level() == 0 && std::env::var("NOFPKSIGN").is_err(), o0_kpint: cfg.level() == 0 && std::env::var("NOKPTRINT").is_err(), lib: cfg.kopts.iter().any(|k| k.eq_ignore_ascii_case("LIB") || k.eq_ignore_ascii_case("SPEED")) || cfg.opt_set && cfg.opt >= 4 && !cfg.kopts.iter().any(|k| k.eq_ignore_ascii_case("SIZE")) };
    let mut unit = parse::Parser::new(&pre.toks, popts, files.clone()).parse();
    if cfg.inf.is_some() {
        unit.tok_lines = pre.toks.iter().filter(|t| t.file == 0).map(|t| t.line).collect();
    }
    if unit.errors > 0 {
        return false;
    }
    opt::byte_values(&mut unit);
    if cfg.level() >= 1 {
        opt::OPT_LEVEL.with(|l| l.set(cfg.level()));
        opt::inline_pragma(&mut unit);
        opt::unref_static(&unit);
    }
    // (the module name: lower case, each character but a letter, digit or
    // `_` made `_`, as a leading digit; FCC907S warns W1003D for each such
    // name (NOMODNAME; probe hy: a-b, 9c, a$b, x+y, `a b`, A_Z9 -> a_z9))
    let modname = if std::env::var("NOMODNAME").is_err() {
        let low = stem.to_lowercase();
        let m: String = low.chars().enumerate().map(|(i, c)| if c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit() && i > 0 { c } else { '_' }).collect();
        if m != low {
            eprintln!("*** W1003D : Using the character not permitted as a module name.({})", stem);
        }
        m
    } else {
        stem.clone()
    };
    codegen::retry_fns(Default::default(), Default::default());
    // (DBGRETRYSET=`hold,..;plain,..;simple,..;scloop-off,..`: start from
    // that retry state, for a fresh build to compare a retry with)
    if let Ok(v) = std::env::var("DBGRETRYSET") {
        let mut p = v.split(';').map(|s| s.split(',').filter(|x| !x.is_empty()).map(String::from).collect::<std::collections::HashSet<String>>());
        let (h, pl, si, sc) = (p.next().unwrap_or_default(), p.next().unwrap_or_default(), p.next().unwrap_or_default(), p.next().unwrap_or_default());
        let pl: std::collections::HashSet<String> = pl.union(&si).cloned().collect();
        codegen::retry_fns(h.union(&pl).cloned().collect(), pl);
        simple::FNS.with(|f| *f.borrow_mut() = si);
        crate::opt::SCLOOP_OFF.with(|h| *h.borrow_mut() = sc);
    }
    // (DBGRETRY: each run made twice, and a function whose code differs
    // between the two, or between two runs that made it the same way,
    // reported (state carried from one run into the next))
    let dbg = std::env::var_os("DBGRETRY").is_some();
    let mut dbg_pass = 0u32;
    let mut dbg_prev: std::collections::HashMap<String, (String, String)> = Default::default();
    let mut dbg_tree: Option<u64> = None;
    // (each run from the tree as parsed: a run sets the variables' frame
    // offsets, and the next one read those left by the run before (a
    // function made again as at -O 0 not as made first that way: pa50
    // ag50_i f0 at -O 3) (NOVARRESET))
    let tree_vars = if std::env::var("NOVARRESET").is_err() { all_vars(&unit) } else { vec![] };
    // (each run its own debug type numbers: a tag numbered in the run
    // before gave no `._MEMBER` definition in the next (corpus iic.c with
    // -g, -model SMALL -O 1, made twice) (NODBGIDCLR))
    let tag_ids: Vec<(ast::TagRef, Option<u32>)> = if std::env::var("NODBGIDCLR").is_err() { unit.tags.iter().map(|t| (t.clone(), t.borrow().dbg)).collect() } else { vec![] };
    let restore = || {
        for (v, b) in &tree_vars {
            *v.borrow_mut() = b.clone();
        }
        for (t, d) in &tag_ids {
            t.borrow_mut().dbg = *d;
        }
    };
    let mut regen = |dbg_pass: &mut u32| {
        restore();
        // (DBGRETRYAST: the tree's hash before each run, and a change
        // reported; DBGRETRYAST=a folder: the tree written there; deep
        // expressions can overflow the stack)
        if std::env::var_os("DBGRETRYAST").is_some() {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            format!("{:?}{:?}", unit.items, unit.globals).hash(&mut h);
            let t = h.finish();
            eprintln!("DBGRETRY {} before run {}: tree {:016x}", display, *dbg_pass + 1, t);
            if *dbg_tree.get_or_insert(t) != t {
                eprintln!("DBGRETRY {} before run {}: tree changed", display, *dbg_pass + 1);
            }
            if let Ok(d) = std::env::var("DBGRETRYAST") {
                if Path::new(&d).is_dir() {
                    let _ = std::fs::write(Path::new(&d).join(format!("{}.tree{}", stem, *dbg_pass + 1)), format!("{:#?}\n{:#?}", unit.items, unit.globals));
                }
            }
        }
        let a = codegen::generate(cfg, &unit, &files, &modname, &model);
        if dbg {
            *dbg_pass += 1;
            let mode = |n: &str| {
                let h = codegen::hold_fn(n);
                let p = codegen::plain_fn(n);
                let s = simple::FNS.with(|f| f.borrow().contains(n));
                let c = crate::opt::SCLOOP_OFF.with(|f| f.borrow().contains(n));
                format!("{}{}{}{}", if h { "h" } else { "" }, if p { "p" } else { "" }, if s { "s" } else { "" }, if c { "c" } else { "" })
            };
            restore();
            let b = codegen::generate(cfg, &unit, &files, &modname, &model);
            // (DBGRETRY=a folder: each run's output written there too)
            if let Some(d) = std::env::var_os("DBGRETRY").filter(|d| Path::new(d).is_dir()) {
                let _ = std::fs::write(Path::new(&d).join(format!("{}.{}.asm", stem, dbg_pass)), &a);
                let _ = std::fs::write(Path::new(&d).join(format!("{}.{}b.asm", stem, dbg_pass)), &b);
            }
            let (fa, fb) = (dbg_split(&a), dbg_split(&b));
            for (n, t) in &fa {
                if fb.get(n) != Some(t) {
                    eprintln!("DBGRETRY {} pass {} {} [{}]: second run differs", display, dbg_pass, n, mode(n));
                }
                let m = mode(n);
                if std::env::var_os("DBGRETRYV").is_some() {
                    eprintln!("DBGRETRY {} pass {} {} [{}]", display, dbg_pass, n, m);
                }
                if let Some((pm, pt)) = dbg_prev.get(n) {
                    if *pm == m && *pt != *t {
                        eprintln!("DBGRETRY {} pass {} {} [{}]: differs from the pass before", display, dbg_pass, n, m);
                    }
                }
                dbg_prev.insert(n.clone(), (m, t.clone()));
            }
        }
        a
    };
    let mut asm = regen(&mut dbg_pass);
    // (a function the registers did not do for: again, its calls' held
    // arguments all in the frame (NOHOLDRETRY; FCC_TWICE: always again, to
    // check that a second run gives the same code))
    if std::env::var_os("FCC_TWICE").is_some() {
        asm = regen(&mut dbg_pass);
    }
    // (a register past the last, RW8 on: run out too)
    let runs_out = |l: &str| l.contains("???") || l.starts_with('\t') && !l.starts_with("\t.") && ["RW8", "RW9", "RW10", "RL4", "RL5"].iter().any(|r| l.match_indices(r).any(|(i, _)| {
        let c = |x: Option<char>| x.map_or(false, |c| c.is_ascii_alphanumeric() || c == '_');
        !c(l[..i].chars().last()) && !c(l[i + r.len()..].chars().next())
    }));
    // (a frame access reaching the saved frame pointer at @RW3+0, a long
    // at @RW3+-3 to -1 or a word at @RW3+-1: a temporary made larger than
    // planned; run out too, made again (NOFPOVER; wrong code before: far
    // data, a ?: made twice, a long at @RW3+-2; longgen g25866))
    let fp_over = |l: &str| std::env::var("NOFPOVER").is_err() && l.starts_with('\t') && !l.starts_with("\t.") && {
        let mut it = l[1..].splitn(2, '\t');
        let op = it.next().unwrap_or("");
        let args = it.next().unwrap_or("");
        let w = match op {
            "MOVL" | "ADDL" | "SUBL" | "CMPL" | "ANDL" | "ORL" | "XORL" => 4,
            "MOVW" | "ADDW" | "SUBW" | "CMPW" | "ANDW" | "ORW" | "XORW" | "INCW" | "DECW" => 2,
            _ => 0,
        };
        w > 0 && args.match_indices("@RW3+-").any(|(i, _)| {
            let d: String = args[i + 6..].chars().take_while(|c| c.is_ascii_digit()).collect();
            d.parse::<i32>().map_or(false, |n| n > 0 && n < w)
        })
    };
    let runs_out = |l: &str| runs_out(l) || fp_over(l);
    let failed = |asm: &str| {
        let mut cur = String::new();
        let mut bad = std::collections::HashSet::new();
        for l in asm.lines() {
            if l.starts_with('_') && l.contains(':') {
                cur = l[1..l.find(':').unwrap()].to_string();
            }
            if runs_out(l) {
                bad.insert(cur.clone());
            }
        }
        bad
    };
    let mut hold = failed(&asm);
    // (DBGHOLDWHY: each such function's first line that fails, and so
    // too after each retry)
    let why = |asm: &str, tag: &str| {
        if std::env::var_os("DBGHOLDWHY").is_some() {
            let mut cur = String::new();
            let mut seen = std::collections::HashSet::new();
            for l in asm.lines() {
                if l.starts_with('_') && l.contains(':') {
                    cur = l[1..l.find(':').unwrap()].to_string();
                }
                if runs_out(l) && seen.insert(cur.clone()) {
                    eprintln!("WHY{} {} {} | {}", tag, display, cur, l.trim());
                }
            }
        }
    };
    why(&asm, "HOLD");
    // (first again without NOSCLOOP's rule for them (NOSCLRETRY; ext sdo.c
    // SDOmGR at -K SIZE and -O 4))
    if !hold.is_empty() && cfg.level() >= 4 && std::env::var("NOSCLRETRY").is_err() && std::env::var("NOSCLOOP").is_err() {
        crate::opt::SCLOOP_OFF.with(|h| *h.borrow_mut() = hold.clone());
        asm = regen(&mut dbg_pass);
        hold = failed(&asm);
    }
    if !hold.is_empty() && std::env::var("NOHOLDRETRY").is_err() {
        codegen::retry_fns(hold.clone(), Default::default());
        asm = regen(&mut dbg_pass);
        // (still not: as at -O 0, the locals in the frame too (NOPLAINRETRY))
        let plain = failed(&asm);
        why(&asm, "PLAIN");
        // (DBGPLAINFN: the functions made again as at -O 0 named)
        if std::env::var_os("DBGPLAINFN").is_some() {
            for n in &hold { eprintln!("HOLDFN {} {}", display, n); }
            for n in &plain { eprintln!("PLAINFN {} {}", display, n); }
        }
        if !plain.is_empty() && cfg.level() > 0 && std::env::var("NOPLAINRETRY").is_err() {
            hold.extend(plain.iter().cloned());
            codegen::retry_fns(hold.clone(), plain.clone());
            asm = regen(&mut dbg_pass);
        }
        // (nor that: one operation a statement, each value in the frame
        // (NOSIMPLE; memgen m10: `g += f(p->a[i & 3])` and the like with
        // far data))
        let left = failed(&asm);
        why(&asm, "SIMPLE");
        if !left.is_empty() && std::env::var("NOSIMPLE").is_err() {
            if std::env::var_os("DBGPLAINFN").is_some() {
                for n in &left { eprintln!("SIMPLEFN {} {}", display, n); }
            }
            hold.extend(left.iter().cloned());
            let plain = plain.union(&left).cloned().collect();
            simple::FNS.with(|f| *f.borrow_mut() = left);
            codegen::retry_fns(hold, plain);
            asm = regen(&mut dbg_pass);
            simple::FNS.with(|f| f.borrow_mut().clear());
        }
    }
    // a construct the code generator does not handle: refuse rather than
    // write code that is wrong
    if let Some(l) = asm.lines().find(|l| runs_out(l)) {
        eprintln!("*** internal error: unsupported construct (generated `{}`)", l.trim());
        // (FCC907_DUMP=path: the output kept for study)
        if let Ok(p) = std::env::var("FCC907_DUMP") {
            let _ = std::fs::write(p, &asm);
        }
        return false;
    }
    let out_asm = match cfg.mode {
        Mode::S => cfg.output.clone().unwrap_or_else(|| PathBuf::from(format!("{}.asm", stem))),
        _ => PathBuf::from(format!("{}.asm", stem)),
    };
    if std::fs::write(&out_asm, asm.replace('\n', "\r\n")).is_err() {
        eprintln!("*** F9001D : cannot write {}", out_asm.display());
        return false;
    }
    if cfg.mode == Mode::C {
        // assemble with FASM907S (the original assembler)
        let obj = cfg.output.clone().unwrap_or_else(|| PathBuf::from(format!("{}.obj", stem)));
        let ok = run_assembler(cfg, &out_asm, &obj);
        let _ = std::fs::remove_file(&out_asm);
        if cfg.cmsg {
            if ok {
                println!("COMPLETED C Compile, FOUND NO ERROR : {}", display);
            } else {
                println!("COMPLETED C Compile, FOUND ERRORS : {}", display);
            }
        }
        return ok;
    }
    if cfg.cmsg {
        println!("COMPLETED C Compile, FOUND NO ERROR : {}", display);
    }
    true
}

/// Every variable of the tree, as it is now (NOVARRESET).
fn all_vars(unit: &parse::Unit) -> Vec<(ast::VarRef, ast::Var)> {
    fn init_vars(i: &ast::Init, out: &mut Vec<ast::VarRef>) {
        match i {
            ast::Init::Expr(e) => ast::walk_expr(e, &mut |x| if let ast::ExprKind::Var(v) = &x.kind { out.push(v.clone()) }),
            ast::Init::List(l) => l.iter().for_each(|x| init_vars(x, out)),
            ast::Init::Str(_) => {}
        }
    }
    fn stmt_vars(s: &ast::Stmt, out: &mut Vec<ast::VarRef>) {
        match s {
            ast::Stmt::Decl(v, _) => out.push(v.clone()),
            ast::Stmt::Block(v, ..) => v.iter().for_each(|x| stmt_vars(x, out)),
            ast::Stmt::If(_, a, b, _) => {
                stmt_vars(a, out);
                if let Some(b) = b {
                    stmt_vars(b, out);
                }
            }
            ast::Stmt::While(_, b, ..) | ast::Stmt::DoWhile(b, ..) | ast::Stmt::For(_, _, _, b, ..) | ast::Stmt::Switch(_, b, _) => stmt_vars(b, out),
            _ => {}
        }
        ast::walk_stmt(s, &mut |x| if let ast::ExprKind::Var(v) = &x.kind { out.push(v.clone()) });
    }
    let mut work: Vec<ast::VarRef> = unit.globals.clone();
    for it in &unit.items {
        match it {
            ast::TopItem::Func(f) => {
                work.push(f.var.clone());
                work.extend(f.params.iter().cloned());
                work.extend(f.locals.iter().cloned());
                stmt_vars(&f.body, &mut work);
            }
            ast::TopItem::Var(v) => work.push(v.clone()),
            _ => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    while let Some(v) = work.pop() {
        if !seen.insert(std::rc::Rc::as_ptr(&v)) {
            continue;
        }
        let b = v.borrow().clone();
        if let Some(i) = &b.init {
            init_vars(i, &mut work);
        }
        out.push((v, b));
    }
    out
}

/// The functions of an output, each its lines (from its debug record or
/// its `;-------begin_of_function` on) with the labels numbered afresh in
/// order of first use (DBGRETRY).
fn dbg_split(asm: &str) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    // (name once its label is seen, text, started by its debug record)
    let mut cur: Option<(Option<String>, String, bool)> = None;
    let mut labs: std::collections::HashMap<String, usize> = Default::default();
    let mut close = |cur: &mut Option<(Option<String>, String, bool)>, m: &mut std::collections::HashMap<String, String>| {
        if let Some((Some(n), t, _)) = cur.take() {
            m.insert(n, t);
        }
    };
    for l in asm.lines() {
        let rec = l.starts_with("\t._SYMBOL\t\"") && l.contains("\", F, ");
        let begin = l == ";-------begin_of_function";
        if rec || begin && !matches!(&cur, Some((None, _, true))) {
            close(&mut cur, &mut m);
            labs.clear();
            cur = Some((None, String::new(), rec));
        }
        if let Some((n, t, _)) = cur.as_mut() {
            if n.is_none() && l.starts_with('_') && l.ends_with(':') {
                *n = Some(l[1..l.len() - 1].to_string());
            }
            let mut o = String::new();
            let b = l.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'L' && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) && i + 1 < b.len() && b[i + 1] == b'_' {
                    let mut j = i + 2;
                    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                        j += 1;
                    }
                    let k = labs.len();
                    let n = *labs.entry(l[i..j].to_string()).or_insert(k);
                    o.push_str(&format!("L#{}", n));
                    i = j;
                } else {
                    o.push(b[i] as char);
                    i += 1;
                }
            }
            t.push_str(&o);
            t.push('\n');
        }
    }
    close(&mut cur, &mut m);
    m
}

fn run_assembler(cfg: &Config, asm: &Path, obj: &Path) -> bool {
    let cmd = std::env::var("FASM907").unwrap_or_else(|_| "fasm907s".into());
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().unwrap();
    let mut c = std::process::Command::new(prog);
    c.args(parts);
    c.arg("-cpu").arg(&cfg.cpu);
    if cfg.debug {
        c.arg("-g");
    }
    c.arg("-o").arg(obj).arg(asm);
    match c.status() {
        Ok(s) => s.success(),
        Err(e) => {
            eprintln!("*** E4017D : tool execute is failed ({}: {})", prog, e);
            false
        }
    }
}
