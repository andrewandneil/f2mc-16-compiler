//! flnk907: links F2OBJ objects into an F2ABS load module.
//!
//!   flnk907 [-cpu NAME] [-a] [-o FILE.abs] [-m FILE.map] [-Xm]
//!           [-sc ITEMS]... [-ro NAME=S/E] [-ra NAME=S/E] [-e SYM] FILE.obj...

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use f2asm::link::{Options, link, parse_num, parse_sc};
use f2asm::obj::Object;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out: Option<PathBuf> = None;
    let mut map: Option<PathBuf> = None;
    let mut no_map = false;
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut sc_args: Vec<String> = Vec::new();
    let mut opt = Options::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = || {
            i += 1;
            args.get(i).cloned().unwrap_or_default()
        };
        match a {
            "-o" => out = Some(PathBuf::from(next())),
            "-m" => {
                map = Some(PathBuf::from(next()));
                no_map = false;
            }
            "-Xm" => no_map = true,
            "-sc" => sc_args.push(next()),
            "-e" => opt.entry = Some(next()),
            "-ro" | "-ra" => {
                for item in next().split(',') {
                    if let Some((n, r)) = item.split_once('=') {
                        if let Some((s, e)) = r.split_once('/') {
                            if let (Some(s), Some(e)) = (parse_num(s), parse_num(e)) {
                                opt.areas.insert(n.trim().to_string(), (s, e));
                            }
                        }
                    }
                }
            }
            // options that take a value and do not change the output
            "-cpu" | "-pl" | "-pw" | "-w" | "-AL" | "-gr" | "-l" | "-L" | "-lib" | "-f" => {
                next();
            }
            _ if a.starts_with('-') => {}
            _ => inputs.push(PathBuf::from(a)),
        }
        i += 1;
    }
    if inputs.is_empty() {
        eprintln!("usage: flnk907 [-o FILE.abs] [-sc ITEMS] FILE.obj...");
        return ExitCode::from(2);
    }
    for s in &sc_args {
        match parse_sc(s, &opt.areas) {
            Ok(v) => opt.sc.extend(v),
            Err(e) => {
                eprintln!("*** -sc {s}: {e}");
                return ExitCode::from(2);
            }
        }
    }
    let mut objs = Vec::new();
    for p in &inputs {
        let p = if p.extension().is_none() { p.with_extension("obj") } else { p.clone() };
        let text = match std::fs::read(&p) {
            Ok(b) => b.iter().map(|&b| b as char).collect::<String>(),
            Err(_) => {
                eprintln!("*** F9011L: Input file not found ({})", p.display());
                return ExitCode::from(3);
            }
        };
        match Object::read(&text) {
            Ok(o) => objs.push(o),
            Err(e) => {
                eprintln!("*** {}: {e}", p.display());
                return ExitCode::from(3);
            }
        }
    }
    let out = out.unwrap_or_else(|| inputs[0].with_extension("abs"));
    let out = if out.extension().is_none() { out.with_extension("abs") } else { out };
    let r = link(&objs, &opt);
    for w in &r.warnings {
        eprintln!("{w}");
    }
    for e in &r.errors {
        eprintln!("{e}");
    }
    if !no_map {
        let mp = map.unwrap_or_else(|| out.with_extension("mp1"));
        let _ = std::fs::write(&mp, &r.map);
    }
    if !r.errors.is_empty() {
        let _ = std::fs::remove_file(&out);
        return ExitCode::from(2);
    }
    if let Err(e) = std::fs::write(&out, r.abs.write()) {
        eprintln!("*** {}: {e}", Path::new(&out).display());
        return ExitCode::from(3);
    }
    ExitCode::SUCCESS
}
