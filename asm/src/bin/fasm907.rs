//! fasm907: assembles F2MC-16 source into an F2OBJ object file.
//!
//!   fasm907 [-cpu NAME] [-o FILE.obj] [--dump FILE] [-g] FILE.asm

use std::path::PathBuf;
use std::process::ExitCode;

use f2asm::assemble::{Asm, read_source};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out: Option<PathBuf> = None;
    let mut dump: Option<PathBuf> = None;
    let mut input: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "-o" => {
                i += 1;
                out = args.get(i).map(PathBuf::from);
            }
            "--dump" => {
                i += 1;
                dump = args.get(i).map(PathBuf::from);
            }
            // options of FASM907S that do not change the code
            "-cpu" | "-pl" | "-pw" | "-tab" | "-lf" | "-I" | "-D" | "-U" | "-Xo" => {
                i += 1;
            }
            _ if a.starts_with('-') => {}
            _ => input = Some(PathBuf::from(a)),
        }
        i += 1;
    }
    let Some(input) = input else {
        eprintln!("usage: fasm907 [-o FILE.obj] [--dump FILE] FILE.asm");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("fasm907: {}: {e}", input.display());
            return ExitCode::from(3);
        }
    };
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let mut asm = Asm::new(read_source(&text));
    asm.run();
    let name = input.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for d in &asm.warnings {
        eprintln!("*** {name}({}) {}", d.line, d.msg);
    }
    for d in &asm.diags {
        eprintln!("*** {name}({}) {}", d.line, d.msg);
    }
    if let Some(p) = dump {
        let mut s = String::new();
        for d in &asm.dump {
            let hex: String = d.bytes.iter().map(|b| format!("{b:02X}")).collect();
            let sec = d.section.map(|i| asm.sections[i].name.as_str()).unwrap_or("");
            let flag = if d.flag.is_empty() { " ".to_string() } else { d.flag.clone() };
            s += &format!("{}\t{}\t{:06X}\t{}\t{}\n", d.line, sec, d.loc, hex, flag);
        }
        if let Err(e) = std::fs::write(&p, s) {
            eprintln!("fasm907: {}: {e}", p.display());
            return ExitCode::from(3);
        }
    }
    if !asm.diags.is_empty() {
        return ExitCode::from(2);
    }
    let out = out.unwrap_or_else(|| input.with_extension("obj"));
    let obj = asm.object(&name);
    if let Err(e) = std::fs::write(&out, obj.write()) {
        eprintln!("fasm907: {}: {e}", out.display());
        return ExitCode::from(3);
    }
    ExitCode::SUCCESS
}
