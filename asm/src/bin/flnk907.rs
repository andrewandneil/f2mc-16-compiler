//! flnk907: links F2OBJ objects into an F2ABS load module.
//!
//!   flnk907 [-cpu NAME] [-a] [-o FILE.abs] [-m FILE.map] [-Xm]
//!           [-sc ITEMS]... [-ro NAME=S/E] [-ra NAME=S/E] [-e SYM]
//!           [-L DIR,...] [-l LIB,...] [-el SYM/SYM=LIB] [-nl] [-nd] FILE.obj...
//!
//! Libraries (our F2LIB archives, made by flib907) are searched for the
//! symbols the objects leave undefined: those named by -el, then the -l
//! ones, then the default libraries named by `.LIBRARY` (found in the -L
//! directories, then in LIB907). -nl turns all library search off, -nd
//! only the default libraries.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use f2asm::archive::{self, Library, Searched};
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
    let mut libs: Vec<String> = Vec::new();
    let mut lib_dirs: Vec<PathBuf> = Vec::new();
    let mut el: Vec<(String, String)> = Vec::new();
    let mut no_libs = false;
    let mut no_default = false;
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
            "-l" => {
                no_libs = false;
                libs.extend(next().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
            }
            "-L" => lib_dirs.extend(next().split(',').map(|s| PathBuf::from(s.trim()))),
            "-el" => {
                let v = next();
                for item in v.split(',') {
                    if let Some((syms, lib)) = item.split_once('=') {
                        for s in syms.split('/') {
                            el.push((s.trim().to_string(), lib.trim().to_string()));
                        }
                    }
                }
            }
            "-nl" => {
                no_libs = true;
                libs.clear();
                lib_dirs.clear();
                el.clear();
            }
            "-nd" => no_default = true,
            // options that take a value and do not change the output
            "-cpu" | "-pl" | "-pw" | "-w" | "-AL" | "-gr" | "-lib" | "-f" => {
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
    let mut lib_names: Vec<String> = Vec::new();
    if !no_libs {
        let mut searched: Vec<Searched> = Vec::new();
        let load = |name: &str, default: bool, searched: &mut Vec<Searched>| -> Result<Option<usize>, ExitCode> {
            let name = if Path::new(name).extension().is_none() { format!("{name}.lib") } else { name.to_string() };
            if let Some(i) = searched.iter().position(|s| s.name.eq_ignore_ascii_case(&name)) {
                return Ok(Some(i));
            }
            let Some(p) = archive::find(&name, &lib_dirs) else {
                if default {
                    // FLNK907S stops here; we go on, so links that name
                    // Softune's library but do not need it still work
                    return Ok(None);
                }
                eprintln!("*** F9012L: Library file not found ({name})");
                return Err(ExitCode::from(3));
            };
            let text: String = std::fs::read(&p).unwrap_or_default().iter().map(|&b| b as char).collect();
            match Library::read(&text) {
                Ok(lib) => {
                    searched.push(Searched { name: p.display().to_string(), lib });
                    Ok(Some(searched.len() - 1))
                }
                Err(e) => {
                    eprintln!("*** {}: {e}", p.display());
                    Err(ExitCode::from(3))
                }
            }
        };
        let mut el_idx: Vec<(String, usize)> = Vec::new();
        for (sym, lib) in &el {
            match load(lib, false, &mut searched) {
                Ok(Some(i)) => el_idx.push((sym.clone(), i)),
                Ok(None) => {}
                Err(c) => return c,
            }
        }
        // the libraries are searched in this order: -l, then the defaults
        let mut order: Vec<(String, bool)> = libs.iter().map(|l| (l.clone(), false)).collect();
        if !no_default {
            for o in &objs {
                for l in &o.libraries {
                    let l = l.trim_matches('"').to_string();
                    if !order.iter().any(|(n, _)| n.eq_ignore_ascii_case(&l)) {
                        order.push((l, true));
                    }
                }
            }
        }
        let mut idx = Vec::new();
        for (n, d) in &order {
            match load(n, *d, &mut searched) {
                Ok(Some(i)) => idx.push(i),
                Ok(None) => {}
                Err(c) => return c,
            }
        }
        // search -el libraries only through -el, the others in their order
        let mut ordered: Vec<Searched> = Vec::new();
        let mut remap = vec![usize::MAX; searched.len()];
        for &i in &idx {
            if remap[i] == usize::MAX {
                remap[i] = ordered.len();
                ordered.push(Searched { name: searched[i].name.clone(), lib: std::mem::take(&mut searched[i].lib) });
            }
        }
        let el_only: Vec<usize> = (0..searched.len()).filter(|&i| remap[i] == usize::MAX).collect();
        let first_el = ordered.len();
        for &i in &el_only {
            remap[i] = ordered.len();
            ordered.push(Searched { name: searched[i].name.clone(), lib: std::mem::take(&mut searched[i].lib) });
        }
        let el_idx: Vec<(String, usize)> = el_idx.into_iter().map(|(s, i)| (s, remap[i])).collect();
        let mut objs2 = objs;
        lib_names = archive::resolve_limited(&mut objs2, &ordered, first_el, &el_idx);
        objs = objs2;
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
        let mut m = String::from("Input Module(s)\n");
        for (k, o) in objs.iter().enumerate().take(inputs.len()) {
            m += &format!("  {:4} {}({})\n", k + 1, inputs[k].display(), o.module);
        }
        for (k, n) in lib_names.iter().enumerate() {
            m += &format!("  {:4} {}\n", inputs.len() + k + 1, n);
        }
        m += "\n";
        m += &r.map;
        let _ = std::fs::write(&mp, &m);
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
