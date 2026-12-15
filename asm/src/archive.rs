//! Libraries: our archive format and the linker's library search.
//!
//! An archive is a text file holding whole objects (asm/README.md):
//!
//! ```text
//! F2LIB 1
//! MEMBER name
//! F2OBJ 1
//! ...
//! END
//! MEMBER name
//! ...
//! ```
//!
//! Members are kept sorted by module name, as FLIB907S keeps its own; a
//! global symbol may be defined by one member only. The search rules, and
//! the probes that showed them, are in LIB-NOTES.md.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use crate::obj::Object;
use crate::value::RExpr;

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub members: Vec<Object>,
}

impl Library {
    pub fn read(text: &str) -> Result<Library, String> {
        let mut lines = text.lines();
        if lines.next().map(|l| l.trim()) != Some("F2LIB 1") {
            return Err("not an F2LIB library file".into());
        }
        let mut lib = Library::default();
        let mut cur: Option<String> = None;
        for l in lines {
            if let Some(name) = l.strip_prefix("MEMBER ") {
                if cur.is_some() {
                    return Err(format!("member {name}: previous member has no END"));
                }
                let _ = name;
                cur = Some(String::new());
                continue;
            }
            let Some(body) = cur.as_mut() else {
                if l.trim().is_empty() {
                    continue;
                }
                return Err(format!("bad line: {l}"));
            };
            body.push_str(l);
            body.push('\n');
            if l.trim() == "END" {
                let o = Object::read(&cur.take().unwrap())?;
                lib.members.push(o);
            }
        }
        if cur.is_some() {
            return Err("last member has no END".into());
        }
        Ok(lib)
    }

    pub fn write(&self) -> String {
        let mut o = String::from("F2LIB 1\n");
        for m in &self.members {
            o += &format!("MEMBER {}\n", m.module);
            o += &m.write();
        }
        o
    }

    /// Adds or replaces a member; refuses one whose global symbols another
    /// member already defines. Keeps the members sorted by module name.
    pub fn put(&mut self, obj: Object, replace: bool) -> Result<(), String> {
        let pos = self.members.iter().position(|m| m.module == obj.module);
        if pos.is_some() && !replace {
            return Err(format!("duplicated module name ({})", obj.module));
        }
        for s in obj.symbols.iter().filter(|s| s.global) {
            if let Some(m) = self.members.iter().find(|m| m.module != obj.module && defines(m, &s.name)) {
                return Err(format!("symbol {} of {} is already defined by {}", s.name, obj.module, m.module));
            }
        }
        if let Some(p) = pos {
            self.members.remove(p);
        }
        self.members.push(obj);
        self.members.sort_by(|a, b| a.module.cmp(&b.module));
        Ok(())
    }

    fn definer(&self, sym: &str) -> Option<usize> {
        self.members.iter().position(|m| defines(m, sym))
    }
}

fn defines(o: &Object, sym: &str) -> bool {
    o.symbols.iter().any(|s| s.global && s.name == sym)
}

fn ext_names(e: &RExpr, out: &mut Vec<String>) {
    match e {
        RExpr::Ext(n) => out.push(n.clone()),
        RExpr::Bin(_, a, b) => {
            ext_names(a, out);
            ext_names(b, out);
        }
        RExpr::Un(_, a) | RExpr::Name(_, a) => ext_names(a, out),
        _ => {}
    }
}

/// The external symbols an object's fields use (an `.IMPORT` that no field
/// uses does not pull a member in).
pub fn references(o: &Object) -> Vec<String> {
    let mut v = Vec::new();
    for s in &o.sections {
        for f in &s.fixes {
            ext_names(&f.e, &mut v);
        }
    }
    v
}

/// Finds a library file: a name with a directory is used as it is;
/// otherwise the `-L` directories are tried, then those in `LIB907`.
/// Names are matched without regard to case, as on Windows.
pub fn find(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 {
        return p.exists().then(|| p.to_path_buf());
    }
    let mut all: Vec<PathBuf> = dirs.to_vec();
    if let Ok(v) = std::env::var("LIB907") {
        all.extend(std::env::split_paths(&v));
    }
    for d in all {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                return Some(e.path());
            }
        }
    }
    None
}

/// A library being searched: its name for messages and the map, and its members.
pub struct Searched {
    pub name: String,
    pub lib: Library,
}

/// Adds the library members a link needs to `objs`, and returns their
/// names as `library(member)`, in the order they were added.
///
/// The rules (LIB-NOTES.md): symbols named by `-el` are taken from their
/// library first; then each library is searched in turn (the `-l` ones in
/// order, then the default ones named by `.LIBRARY`). A library is searched
/// in rounds: each round takes, in order of symbol name, the members that
/// define a symbol still undefined, and the rounds go on until one adds
/// nothing. The whole series is repeated until no library adds a member.
pub fn resolve(objs: &mut Vec<Object>, libs: &[Searched], el: &[(String, usize)]) -> Vec<String> {
    resolve_limited(objs, libs, libs.len(), el)
}

/// As `resolve`, but only the first `searched` libraries are searched in
/// turn; the others are used for their `-el` symbols only.
pub fn resolve_limited(objs: &mut Vec<Object>, libs: &[Searched], searched: usize, el: &[(String, usize)]) -> Vec<String> {
    let mut defined: HashSet<String> = HashSet::new();
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for o in objs.iter() {
        note(o, &mut defined, &mut wanted);
    }
    let mut taken: HashSet<(usize, usize)> = HashSet::new();
    let mut names = Vec::new();
    let mut take = |li: usize, mi: usize, objs: &mut Vec<Object>, defined: &mut HashSet<String>, wanted: &mut BTreeSet<String>| {
        if taken.insert((li, mi)) {
            let m = libs[li].lib.members[mi].clone();
            names.push(format!("{}({})", libs[li].name, m.module));
            note(&m, defined, wanted);
            objs.push(m);
        }
    };
    loop {
        let before = objs.len();
        for (sym, li) in el {
            if wanted.contains(sym) && !defined.contains(sym) {
                if let Some(mi) = libs[*li].lib.definer(sym) {
                    take(*li, mi, objs, &mut defined, &mut wanted);
                }
            }
        }
        for li in 0..searched.min(libs.len()) {
            loop {
                let round: Vec<String> = wanted.iter().filter(|s| !defined.contains(*s)).cloned().collect();
                let n = objs.len();
                for s in round {
                    if defined.contains(&s) || el.iter().any(|(e, _)| *e == s) {
                        continue;
                    }
                    if let Some(mi) = libs[li].lib.definer(&s) {
                        take(li, mi, objs, &mut defined, &mut wanted);
                    }
                }
                if objs.len() == n {
                    break;
                }
            }
        }
        if objs.len() == before {
            break;
        }
    }
    names
}

fn note(o: &Object, defined: &mut HashSet<String>, wanted: &mut BTreeSet<String>) {
    for s in o.symbols.iter().filter(|s| s.global) {
        defined.insert(s.name.clone());
    }
    for r in references(o) {
        wanted.insert(r);
    }
}
