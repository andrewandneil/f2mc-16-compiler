//! f2ms: converts an F2ABS load module into Motorola S-records.
//!
//!   f2ms [-o FILE.mhx] FILE.abs

use std::path::PathBuf;
use std::process::ExitCode;

use f2asm::abs::Abs;
use f2asm::srec::to_srec;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out: Option<PathBuf> = None;
    let mut input: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                out = args.get(i).map(PathBuf::from);
            }
            a if a.starts_with('-') => {}
            a => input = Some(PathBuf::from(a)),
        }
        i += 1;
    }
    let Some(input) = input else {
        eprintln!("usage: f2ms [-o FILE.mhx] FILE.abs");
        return ExitCode::from(2);
    };
    let input = if input.extension().is_none() { input.with_extension("abs") } else { input };
    let text = match std::fs::read_to_string(&input) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("*** F9015U: File open error ({}): {e}", input.display());
            return ExitCode::from(3);
        }
    };
    let abs = match Abs::read(&text) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("*** {}: {e}", input.display());
            return ExitCode::from(3);
        }
    };
    let name = input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let out = out.unwrap_or_else(|| input.with_extension("mhx"));
    if let Err(e) = std::fs::write(&out, to_srec(&abs, &name)) {
        eprintln!("*** {}: {e}", out.display());
        return ExitCode::from(3);
    }
    ExitCode::SUCCESS
}
