//! flib907: makes and edits libraries of F2OBJ objects for flnk907.
//!
//!   flib907 [-cpu NAME] LIB [-a OBJ,...] [-r OBJ,...] [-d MOD,...] [-x MOD,...] [-m FILE]
//!
//! The options follow FLIB907S: -a adds modules (creating the library if
//! needed), -r replaces them, -d deletes, -x extracts a module to
//! MODULE.obj, -m writes a list of the modules and the symbols each one
//! defines ("-m -" to the standard output). The library format is our own
//! (asm/README.md), not FLIB907S's.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use f2asm::archive::Library;
use f2asm::obj::Object;

fn read_obj(p: &str) -> Result<Object, String> {
    let path = if Path::new(p).extension().is_none() { format!("{p}.obj") } else { p.to_string() };
    let b = std::fs::read(&path).map_err(|_| format!("F9011L: Input file not found ({path})"))?;
    Object::read(&b.iter().map(|&b| b as char).collect::<String>()).map_err(|e| format!("{path}: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut lib: Option<PathBuf> = None;
    let mut ops: Vec<(char, String)> = Vec::new();
    let mut list: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = || {
            i += 1;
            args.get(i).cloned().unwrap_or_default()
        };
        match a {
            "-a" | "-r" | "-d" | "-x" => {
                let c = a.chars().nth(1).unwrap();
                for item in next().split(',').filter(|s| !s.is_empty()) {
                    ops.push((c, item.to_string()));
                }
            }
            "-m" => list = Some(next()),
            "-cpu" | "-pl" | "-pw" | "-f" => {
                next();
            }
            _ if a.starts_with('-') => {}
            _ => lib = Some(PathBuf::from(a)),
        }
        i += 1;
    }
    let Some(lib) = lib else {
        eprintln!("usage: flib907 LIB [-a OBJ,...] [-r OBJ,...] [-d MOD,...] [-x MOD,...] [-m FILE]");
        return ExitCode::from(2);
    };
    let lib = if lib.extension().is_none() { lib.with_extension("lib") } else { lib };
    let mut l = match std::fs::read(&lib) {
        Ok(b) => match Library::read(&b.iter().map(|&b| b as char).collect::<String>()) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("*** {}: {e}", lib.display());
                return ExitCode::from(3);
            }
        },
        Err(_) => Library::default(),
    };
    let mut changed = false;
    let mut bad = false;
    for (c, item) in &ops {
        match c {
            'a' | 'r' => match read_obj(item).and_then(|o| l.put(o, *c == 'r')) {
                Ok(()) => changed = true,
                Err(e) => {
                    eprintln!("*** {e}");
                    bad = true;
                }
            },
            'd' => match l.members.iter().position(|m| m.module == *item) {
                Some(p) => {
                    l.members.remove(p);
                    changed = true;
                }
                None => {
                    eprintln!("*** module not in library ({item})");
                    bad = true;
                }
            },
            _ => match l.members.iter().find(|m| m.module == *item) {
                Some(m) => {
                    let _ = std::fs::write(format!("{item}.obj"), m.write());
                }
                None => {
                    eprintln!("*** module not in library ({item})");
                    bad = true;
                }
            },
        }
    }
    if changed {
        if let Err(e) = std::fs::write(&lib, l.write()) {
            eprintln!("*** {}: {e}", lib.display());
            return ExitCode::from(3);
        }
    }
    if let Some(f) = list {
        let mut o = format!("Library File Name : {}\nNumber of Modules : {}\n\n", lib.display(), l.members.len());
        for m in &l.members {
            o += &format!("{}\n", m.module);
            for s in m.symbols.iter().filter(|s| s.global) {
                o += &format!("    {}\n", s.name);
            }
        }
        if f == "-" { print!("{o}") } else { let _ = std::fs::write(&f, o); }
    }
    if bad { ExitCode::from(2) } else { ExitCode::SUCCESS }
}
