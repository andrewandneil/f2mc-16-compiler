//! C preprocessor (the role of Softune's CPPS.EXE).
//!
//! Produces a token stream for the compiler, each token tagged with the
//! source file and line it came from, plus the list of files in the order
//! the original records them for debug output.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TK {
    Ident,
    Number,
    Char,
    Str,
    Punct,
    Other,
    Newline,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub kind: TK,
    pub text: Rc<str>,
    pub space: bool, // preceded by white space
    pub file: u32,
    pub line: u32,
    pub hide: Option<Rc<HashSet<Rc<str>>>>,
}

impl Tok {
    pub fn is(&self, s: &str) -> bool {
        (self.kind == TK::Punct || self.kind == TK::Ident) && &*self.text == s
    }
}

#[derive(Clone)]
struct Macro {
    func: bool,
    params: Vec<Rc<str>>,
    variadic: bool,
    body: Vec<Tok>,
}

pub struct SrcFile {
    /// Name as it appears in line markers / debug output.
    pub name: String,
}

pub struct Options {
    pub include_dirs: Vec<PathBuf>,
    /// Standard include directory (searched last).
    pub sys_dirs: Vec<PathBuf>,
    pub defines: Vec<(String, Option<String>)>,
    pub undefs: Vec<String>,
    /// Display prefix for files found in sys_dirs (Windows-style path the
    /// original prints, e.g. `Z:\...\lib\907\include`). None: use the real path.
    pub sys_display: Option<String>,
    pub keep_comments: bool,
}

pub struct Output {
    pub toks: Vec<Tok>,
    pub files: Vec<SrcFile>,
    /// Preprocessed text in the style of the original's -P/-E output.
    pub text: String,
    pub errors: usize,
    pub pragmas: Vec<(u32, u32, Vec<Tok>)>,
}

struct Cond {
    active: bool,
    taken: bool,
    seen_else: bool,
    parent_active: bool,
}

pub struct Pp {
    opts: Options,
    macros: HashMap<Rc<str>, Macro>,
    files: Vec<SrcFile>,
    file_ids: HashMap<String, u32>,
    out: Vec<Tok>,
    text: String,
    text_line: u32,
    text_file: u32,
    errors: usize,
    depth: usize,
}

/// Raw line-based lexer for one source buffer.
struct Lexer {
    src: Vec<u8>,
    pos: usize,
    line: u32,
    file: u32,
    /// a character constant left open at a line's end (W1008P)
    unterm: bool,
    /// in active text: an open character constant runs to the file's end
    eof_char: bool,
}

fn is_id_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'$'
}
fn is_id(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

const PUNCTS: &[&str] = &[
    "<<=", ">>=", "...", "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "*=",
    "/=", "%=", "+=", "-=", "&=", "^=", "|=", "##",
];

impl Lexer {
    fn new(src: Vec<u8>, file: u32) -> Self {
        // trigraphs and line splices are handled here, keeping a map of
        // newlines so line numbers stay right: splice removes "\\\n" but we
        // record the lost newline by tracking pending lines.
        Lexer { src, pos: 0, line: 1, file, unterm: false, eof_char: false }
    }

    fn peek(&self, o: usize) -> u8 {
        *self.src.get(self.pos + o).unwrap_or(&0)
    }

    /// Skip line splices at the current position.
    fn splice(&mut self) {
        loop {
            if self.peek(0) == b'\\' {
                if self.peek(1) == b'\n' {
                    self.pos += 2;
                    self.line += 1;
                    continue;
                }
                if self.peek(1) == b'\r' && self.peek(2) == b'\n' {
                    self.pos += 3;
                    self.line += 1;
                    continue;
                }
            }
            break;
        }
    }

    fn cur(&mut self) -> u8 {
        self.splice();
        self.peek(0)
    }

    fn bump(&mut self) -> u8 {
        self.splice();
        let c = self.peek(0);
        if c != 0 {
            self.pos += 1;
        }
        self.splice();
        c
    }

    fn at_end(&self) -> bool {
        self.pos >= self.src.len()
    }

    /// Lex one token; returns Newline at end of a line, Eof at end.
    /// `comments` receives true if a comment contained a newline.
    fn next(&mut self) -> Tok {
        let mut space = false;
        loop {
            let c = self.cur();
            if c == b' ' || c == b'\t' || c == b'\x0c' || c == b'\x0b' || c == b'\r' {
                self.bump();
                space = true;
                continue;
            }
            if c == b'/' && {
                let save = self.pos;
                let sl = self.line;
                self.bump();
                let n = self.cur();
                self.pos = save;
                self.line = sl;
                n == b'*'
            } {
                self.bump();
                self.bump();
                loop {
                    if self.at_end() {
                        break;
                    }
                    let c = self.bump();
                    if c == b'\n' {
                        self.line += 1;
                    }
                    if c == b'*' && self.cur() == b'/' {
                        self.bump();
                        break;
                    }
                }
                space = true;
                continue;
            }
            if c == b'/' && {
                let save = self.pos;
                let sl = self.line;
                self.bump();
                let n = self.cur();
                self.pos = save;
                self.line = sl;
                n == b'/'
            } {
                // C++ comment (accepted by -zfe=Lacceptcomment)
                while !self.at_end() && self.cur() != b'\n' {
                    self.bump();
                }
                space = true;
                continue;
            }
            break;
        }
        let line = self.line;
        let file = self.file;
        let mk = |kind, text: String| Tok {
            kind,
            text: Rc::from(text),
            space,
            file,
            line,
            hide: None,
        };
        if self.at_end() {
            return mk(TK::Eof, String::new());
        }
        let c = self.cur();
        if c == b'\n' {
            self.bump();
            self.line += 1;
            return mk(TK::Newline, String::new());
        }
        if is_id_start(c) {
            let mut s = String::new();
            // wide literal prefix
            if c == b'L' {
                let save = (self.pos, self.line);
                self.bump();
                let n = self.cur();
                if n == b'\'' || n == b'"' {
                    let mut t = self.quoted(n);
                    t.insert(0, 'L');
                    return mk(if n == b'"' { TK::Str } else { TK::Char }, t);
                }
                self.pos = save.0;
                self.line = save.1;
            }
            while is_id(self.cur()) {
                s.push(self.bump() as char);
            }
            return mk(TK::Ident, s);
        }
        if c.is_ascii_digit() || (c == b'.' && self.peek_spliced(1).is_ascii_digit()) {
            let mut s = String::new();
            loop {
                let c = self.cur();
                if is_id(c) || c == b'.' {
                    s.push(self.bump() as char);
                    if (c == b'e' || c == b'E' || c == b'p' || c == b'P')
                        && (self.cur() == b'+' || self.cur() == b'-')
                    {
                        s.push(self.bump() as char);
                    }
                } else {
                    break;
                }
            }
            return mk(TK::Number, s);
        }
        if c == b'"' || c == b'\'' {
            let t = self.quoted(c);
            return mk(if c == b'"' { TK::Str } else { TK::Char }, t);
        }
        // punctuators: longest match
        let save = (self.pos, self.line);
        let mut buf = String::new();
        for _ in 0..3 {
            let c = self.cur();
            if c == 0 || c == b'\n' {
                break;
            }
            buf.push(self.bump() as char);
        }
        self.pos = save.0;
        self.line = save.1;
        for p in PUNCTS {
            if buf.starts_with(p) {
                for _ in 0..p.len() {
                    self.bump();
                }
                return mk(TK::Punct, p.to_string());
            }
        }
        let c = self.bump();
        let kind = if b"[](){}.&*+-~!/%<>^|?:;=,#".contains(&c) {
            TK::Punct
        } else {
            TK::Other
        };
        mk(kind, (c as char).to_string())
    }

    fn peek_spliced(&mut self, n: usize) -> u8 {
        let save = (self.pos, self.line);
        for _ in 0..n {
            self.bump();
        }
        let c = self.cur();
        self.pos = save.0;
        self.line = save.1;
        c
    }

    fn quoted(&mut self, q: u8) -> String {
        let mut s = String::new();
        s.push(self.bump() as char);
        loop {
            let c = self.cur();
            // (a raw new line in a string: dropped, the string going on, as
            // the original does (ext https_callbacks.c))
            if c == b'\n' && q == b'"' && self.pos + 1 < self.src.len() {
                self.bump();
                self.line += 1;
                continue;
            }
            if c == 0 || c == b'\n' {
                if q == b'\'' {
                    self.unterm = true;
                    // (the original: the constant goes on to the file's
                    // end, the rest of the file lost (NOCHAREOF;
                    // docs/ORIGINAL-BUGS.md; vect probe hexnum))
                    if self.eof_char {
                        while self.cur() != 0 {
                            if self.bump() == b'\n' {
                                self.line += 1;
                            }
                        }
                    }
                }
                break;
            }
            self.bump();
            s.push(c as char);
            if c == b'\\' {
                let n = self.cur();
                if n != 0 && n != b'\n' {
                    s.push(self.bump() as char);
                }
                continue;
            }
            if c == q {
                break;
            }
        }
        s
    }

    /// Rest of the line as raw text (for #error, #pragma asm bodies).
    fn rest_of_line(&mut self) -> String {
        let mut s = String::new();
        while !self.at_end() && self.cur() != b'\n' {
            s.push(self.bump() as char);
        }
        s
    }
}

fn replace_trigraphs(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        if src[i] == b'?' && i + 2 < src.len() && src[i + 1] == b'?' {
            let r = match src[i + 2] {
                b'=' => Some(b'#'),
                b'(' => Some(b'['),
                b'/' => Some(b'\\'),
                b')' => Some(b']'),
                b'\'' => Some(b'^'),
                b'<' => Some(b'{'),
                b'!' => Some(b'|'),
                b'>' => Some(b'}'),
                b'-' => Some(b'~'),
                _ => None,
            };
            if let Some(r) = r {
                out.push(r);
                i += 3;
                continue;
            }
        }
        out.push(src[i]);
        i += 1;
    }
    out
}

fn tok(kind: TK, s: &str) -> Tok {
    Tok {
        kind,
        text: Rc::from(s),
        space: false,
        file: 0,
        line: 0,
        hide: None,
    }
}

impl Pp {
    pub fn new(opts: Options) -> Self {
        let mut pp = Pp {
            opts,
            macros: HashMap::new(),
            files: Vec::new(),
            file_ids: HashMap::new(),
            out: Vec::new(),
            text: String::new(),
            text_line: 1,
            text_file: 0,
            errors: 0,
            depth: 0,
        };
        let defs = pp.opts.defines.clone();
        for (n, v) in defs {
            pp.define_cmdline(&n, v.as_deref());
        }
        for u in pp.opts.undefs.clone() {
            pp.macros.remove(u.as_str());
        }
        pp
    }

    fn define_cmdline(&mut self, name: &str, val: Option<&str>) {
        let src = format!("{} {}\n", name, val.unwrap_or("1"));
        let mut lx = Lexer::new(src.into_bytes(), 0);
        let name_tok = lx.next();
        let mut body = Vec::new();
        loop {
            let t = lx.next();
            if t.kind == TK::Newline || t.kind == TK::Eof {
                break;
            }
            body.push(t);
        }
        if let Some(f) = body.first_mut() {
            f.space = false;
        }
        self.macros.insert(
            name_tok.text.clone(),
            Macro {
                func: false,
                params: vec![],
                variadic: false,
                body,
            },
        );
    }

    fn err(&mut self, file: u32, line: u32, msg: &str) {
        let name = self
            .files
            .get(file as usize)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        eprintln!("*** {}({}) E4xxxP: {}", name, line, msg);
        self.errors += 1;
    }

    fn file_id(&mut self, name: &str) -> u32 {
        if let Some(&i) = self.file_ids.get(name) {
            return i;
        }
        let i = self.files.len() as u32;
        self.files.push(SrcFile {
            name: name.to_string(),
        });
        self.file_ids.insert(name.to_string(), i);
        i
    }

    pub fn run(mut self, path: &Path, display: &str) -> Output {
        let src = match std::fs::read(path) {
            Ok(s) => s,
            Err(_) => {
                eprintln!("*** E4xxxP: cannot open file \"{}\"", display);
                self.errors += 1;
                return self.finish();
            }
        };
        let id = self.file_id(display);
        self.text_marker(1, display, None);
        self.process_file(src, id, path.parent().unwrap_or(Path::new(".")).to_path_buf());
        self.finish()
    }

    fn finish(self) -> Output {
        Output {
            toks: self.out,
            files: self.files,
            text: self.text,
            errors: self.errors,
            pragmas: vec![],
        }
    }

    fn text_marker(&mut self, line: u32, name: &str, flag: Option<u32>) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        match flag {
            Some(f) => self.text.push_str(&format!("# {} \"{}\" {}\n", line, name, f)),
            None => self.text.push_str(&format!("# {} \"{}\"\n", line, name)),
        }
        self.text_line = line;
    }

    /// Emit a token to the output stream and the text image.
    fn emit(&mut self, t: Tok) {
        // keep text lines in step with source lines
        if t.file == self.text_file && t.line >= self.text_line {
            if t.line > self.text_line {
                while self.text_line < t.line {
                    self.text.push('\n');
                    self.text_line += 1;
                }
            } else if t.space {
                self.text.push(' ');
            }
        } else if t.space {
            self.text.push(' ');
        }
        self.text.push_str(&t.text);
        self.out.push(t);
    }

    fn process_file(&mut self, src: Vec<u8>, id: u32, dir: PathBuf) {
        self.depth += 1;
        if self.depth > 64 {
            self.err(id, 0, "too nested include file");
            self.depth -= 1;
            return;
        }
        let saved_file = self.text_file;
        self.text_file = id;
        let src = replace_trigraphs(&src);
        let mut lx = Lexer::new(src, id);
        let mut conds: Vec<Cond> = Vec::new();
        let mut line_toks: Vec<Tok> = Vec::new();
        let mut at_bol = true;
        loop {
            lx.eof_char = conds.last().map(|c| c.active).unwrap_or(true) && std::env::var("NOCHAREOF").is_err();
            let t = lx.next();
            match t.kind {
                TK::Eof => {
                    self.flush_line(&mut line_toks, &mut lx);
                    break;
                }
                TK::Newline => {
                    at_bol = true;
                    // a function-like macro invocation may continue over
                    // lines: only flush when no call is pending
                    if self.pending_call(&line_toks) {
                        continue;
                    }
                    self.flush_line(&mut line_toks, &mut lx);
                    continue;
                }
                _ => {}
            }
            let active = conds.last().map(|c| c.active).unwrap_or(true);
            if at_bol && t.is("#") && line_toks.is_empty() {
                self.directive(&mut lx, &mut conds, &dir, id);
                at_bol = true;
                continue;
            }
            at_bol = false;
            if active {
                line_toks.push(t);
            }
        }
        if !conds.is_empty() {
            self.err(id, lx.line, "unterminated #if");
        }
        // (an open character constant: a warning at the file's end, as the
        // original (NOW1008P; vect probe hexnum `#pragma intvect h12 H'0C`))
        if lx.unterm && std::env::var("NOW1008P").is_err() {
            let name = self.files.get(id as usize).map(|f| f.name.clone()).unwrap_or_default();
            eprintln!("*** {}({}) W1008P: unterminated character constant: `'' expected", name, lx.line);
        }
        self.text_file = saved_file;
        self.depth -= 1;
    }

    /// True if `toks` ends inside an unfinished function-like macro call.
    fn pending_call(&self, toks: &[Tok]) -> bool {
        // scan for NAME ( ... with unbalanced parens where NAME is a
        // function-like macro
        let mut i = 0;
        while i < toks.len() {
            let t = &toks[i];
            if t.kind == TK::Ident {
                if let Some(m) = self.macros.get(&t.text) {
                    if m.func {
                        if i + 1 == toks.len() {
                            return true; // name at end of line: maybe "(" follows
                        }
                        if toks[i + 1].is("(") {
                            let mut d = 0;
                            let mut j = i + 1;
                            while j < toks.len() {
                                if toks[j].is("(") {
                                    d += 1;
                                } else if toks[j].is(")") {
                                    d -= 1;
                                    if d == 0 {
                                        break;
                                    }
                                }
                                j += 1;
                            }
                            if j >= toks.len() {
                                return true;
                            }
                            i = j;
                        }
                    }
                }
            }
            i += 1;
        }
        false
    }

    fn flush_line(&mut self, toks: &mut Vec<Tok>, _lx: &mut Lexer) {
        if toks.is_empty() {
            return;
        }
        let v = std::mem::take(toks);
        let out = self.expand(v);
        for t in out {
            self.emit(t);
        }
    }

    fn read_directive_line(&mut self, lx: &mut Lexer) -> Vec<Tok> {
        let mut v = Vec::new();
        loop {
            let t = lx.next();
            if t.kind == TK::Newline || t.kind == TK::Eof {
                break;
            }
            v.push(t);
        }
        v
    }

    fn directive(&mut self, lx: &mut Lexer, conds: &mut Vec<Cond>, dir: &Path, id: u32) {
        let line = lx.line;
        let name_tok = lx.next();
        if name_tok.kind == TK::Newline || name_tok.kind == TK::Eof {
            return;
        }
        let name = name_tok.text.to_string();
        let active = conds.last().map(|c| c.active).unwrap_or(true);
        match name.as_str() {
            "if" | "ifdef" | "ifndef" => {
                let args = self.read_directive_line(lx);
                let v = if !active {
                    false
                } else if name == "if" {
                    self.eval_if(args, id, line)
                } else {
                    let d = args
                        .first()
                        .map(|t| self.macros.contains_key(&t.text))
                        .unwrap_or(false);
                    if name == "ifdef" { d } else { !d }
                };
                conds.push(Cond {
                    active: active && v,
                    taken: v,
                    seen_else: false,
                    parent_active: active,
                });
            }
            "elif" => {
                let args = self.read_directive_line(lx);
                let (pa, taken) = match conds.last() {
                    Some(c) => (c.parent_active, c.taken),
                    None => {
                        self.err(id, line, "unexpected #elif");
                        return;
                    }
                };
                let v = pa && !taken && self.eval_if(args, id, line);
                let c = conds.last_mut().unwrap();
                c.active = v;
                if v {
                    c.taken = true;
                }
            }
            "else" => {
                self.read_directive_line(lx);
                match conds.last_mut() {
                    Some(c) => {
                        c.active = c.parent_active && !c.taken;
                        c.taken = true;
                        c.seen_else = true;
                    }
                    None => self.err(id, line, "unexpected #else"),
                }
            }
            "endif" => {
                self.read_directive_line(lx);
                if conds.pop().is_none() {
                    self.err(id, line, "unexpected #endif");
                }
            }
            _ if !active => {
                // skip; but don't lex through quotes oddly
                self.read_directive_line(lx);
            }
            "define" => {
                let args = self.read_directive_line(lx);
                self.define(args, id, line);
            }
            "undef" => {
                let args = self.read_directive_line(lx);
                if let Some(t) = args.first() {
                    self.macros.remove(&t.text);
                }
            }
            "include" => {
                let args = self.read_directive_line(lx);
                self.include(args, dir, id, line);
            }
            "line" => {
                let args = self.read_directive_line(lx);
                let args = self.expand(args);
                if let Some(n) = args.first().and_then(|t| t.text.parse::<u32>().ok()) {
                    lx.line = n;
                }
            }
            "error" => {
                let s = lx.rest_of_line();
                self.err(id, line, &format!("#error {}", s.trim()));
            }
            "pragma" => {
                // pass through to the compiler as tokens:  #pragma ... NL
                let args = self.read_directive_line(lx);
                let is_asm = args.first().map(|t| t.is("asm")).unwrap_or(false);
                let mut h = tok(TK::Punct, "#pragma");
                h.file = id;
                h.line = line;
                h.space = false;
                self.emit_pragma(h, args, id, line);
                if is_asm {
                    // raw lines until #pragma endasm
                    loop {
                        if lx.at_end() {
                            break;
                        }
                        let l = lx.line;
                        let raw = lx.rest_of_line();
                        if lx.cur() == b'\n' {
                            lx.bump();
                            lx.line += 1;
                        }
                        let tr = raw.trim();
                        if tr.starts_with('#') {
                            let rest = tr[1..].trim_start();
                            if rest.starts_with("pragma") && rest[6..].trim() == "endasm" {
                                let mut e = tok(TK::Punct, "#pragma");
                                e.file = id;
                                e.line = l;
                                let mut a = tok(TK::Ident, "endasm");
                                a.file = id;
                                a.line = l;
                                self.emit_pragma(e, vec![a], id, l);
                                break;
                            }
                        }
                        let mut t = tok(TK::Other, &raw);
                        t.kind = TK::Other;
                        t.file = id;
                        t.line = l;
                        let mut h = tok(TK::Punct, "#asmline");
                        h.file = id;
                        h.line = l;
                        self.out.push(h);
                        self.out.push(t);
                    }
                }
            }
            _ => {
                if name_tok.kind == TK::Number {
                    // # 12 "file": line marker
                    if let Ok(n) = name_tok.text.parse::<u32>() {
                        self.read_directive_line(lx);
                        lx.line = n;
                    }
                    return;
                }
                self.read_directive_line(lx);
                self.err(id, line, &format!("unknown directive #{}", name));
            }
        }
    }

    fn emit_pragma(&mut self, h: Tok, args: Vec<Tok>, id: u32, line: u32) {
        // Expansion of macros in pragmas is not done by the original for
        // the pragmas used here.
        self.out.push(h);
        for mut a in args {
            a.file = id;
            a.line = line;
            self.out.push(a);
        }
        let mut nl = tok(TK::Newline, "");
        nl.file = id;
        nl.line = line;
        self.out.push(nl);
    }

    fn define(&mut self, args: Vec<Tok>, id: u32, line: u32) {
        if args.is_empty() || args[0].kind != TK::Ident {
            self.err(id, line, "#define: empty macro name: identifier required");
            return;
        }
        let name = args[0].text.clone();
        let mut m = Macro {
            func: false,
            params: vec![],
            variadic: false,
            body: vec![],
        };
        let mut i = 1;
        if args.len() > 1 && args[1].is("(") && !args[1].space {
            m.func = true;
            i = 2;
            loop {
                if i >= args.len() {
                    self.err(id, line, "#define: parameter syntax error");
                    return;
                }
                if args[i].is(")") {
                    i += 1;
                    break;
                }
                if args[i].is("...") {
                    m.variadic = true;
                    m.params.push(Rc::from("__VA_ARGS__"));
                } else {
                    m.params.push(args[i].text.clone());
                }
                i += 1;
                if i < args.len() && args[i].is(",") {
                    i += 1;
                }
            }
        }
        m.body = args[i..].to_vec();
        if let Some(f) = m.body.first_mut() {
            f.space = false;
        }
        self.macros.insert(name, m);
    }

    fn include(&mut self, args: Vec<Tok>, dir: &Path, id: u32, line: u32) {
        let args = if args.first().map(|t| t.kind == TK::Str || t.is("<")) == Some(true) {
            args
        } else {
            self.expand(args)
        };
        let (fname, sys) = if let Some(t) = args.first() {
            if t.kind == TK::Str {
                (t.text[1..t.text.len() - 1].to_string(), false)
            } else if t.is("<") {
                let mut s = String::new();
                for t in &args[1..] {
                    if t.is(">") {
                        break;
                    }
                    if t.space && !s.is_empty() {
                        s.push(' ');
                    }
                    s.push_str(&t.text);
                }
                (s, true)
            } else {
                self.err(id, line, "#include: invalid character: `<' or `\"' expected");
                return;
            }
        } else {
            self.err(id, line, "#include: empty directive line");
            return;
        };
        let fname_n = fname.replace('\\', "/");
        let mut cands: Vec<(PathBuf, String)> = Vec::new();
        if !sys {
            let p = dir.join(&fname_n);
            let disp = display_join(&self.files[id as usize].name, &fname);
            cands.push((p, disp));
        }
        for d in &self.opts.include_dirs {
            // (the name as written: the original keeps its `/`, "include\\IO/x.h")
            let disp = format!("{}\\{}", d.to_string_lossy().replace('/', "\\"), fname);
            cands.push((d.join(&fname_n), disp));
        }
        for d in &self.opts.sys_dirs {
            let base = match &self.opts.sys_display {
                Some(s) => s.clone(),
                None => d.to_string_lossy().to_string(),
            };
            let disp = format!("{}\\{}", base, fname);
            cands.push((d.join(&fname_n), disp));
        }
        for (p, disp) in cands {
            if let Some(real) = find_case_insensitive(&p) {
                let src = match std::fs::read(&real) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let nid = self.file_id(&disp);
                self.text_marker(1, &disp, Some(1));
                let ndir = real.parent().unwrap_or(Path::new(".")).to_path_buf();
                self.process_file(src, nid, ndir);
                let back = self.files[id as usize].name.clone();
                self.text_marker(line + 1, &back, Some(2));
                return;
            }
        }
        if sys {
            self.err(id, line, &format!("#include: cannot find file <{}>", fname));
        } else {
            self.err(id, line, &format!("#include: cannot find file \"{}\"", fname));
        }
    }

    fn eval_if(&mut self, args: Vec<Tok>, id: u32, line: u32) -> bool {
        // handle defined before expansion
        let mut v = Vec::new();
        let mut i = 0;
        while i < args.len() {
            if args[i].is("defined") {
                let (name, skip) = if i + 1 < args.len() && args[i + 1].is("(") {
                    (args.get(i + 2).map(|t| t.text.clone()), 4)
                } else {
                    (args.get(i + 1).map(|t| t.text.clone()), 2)
                };
                let d = name.map(|n| self.macros.contains_key(&n)).unwrap_or(false);
                let mut t = args[i].clone();
                t.kind = TK::Number;
                t.text = Rc::from(if d { "1" } else { "0" });
                v.push(t);
                i += skip;
                continue;
            }
            v.push(args[i].clone());
            i += 1;
        }
        let v = self.expand(v);
        let mut e = IfEval { t: &v, i: 0, err: false };
        let r = e.cond();
        if e.err {
            self.err(id, line, "#if: syntax error");
        }
        r != 0
    }

    // ---- macro expansion (Prosser's algorithm) ----

    fn expand(&mut self, toks: Vec<Tok>) -> Vec<Tok> {
        let mut out = Vec::new();
        let mut input: std::collections::VecDeque<Tok> = toks.into();
        while let Some(t) = input.pop_front() {
            if t.kind != TK::Ident {
                out.push(t);
                continue;
            }
            if t.hide.as_ref().map(|h| h.contains(&t.text)).unwrap_or(false) {
                out.push(t);
                continue;
            }
            if let Some(r) = self.builtin(&t) {
                out.push(r);
                continue;
            }
            let m = match self.macros.get(&t.text) {
                Some(m) => m.clone(),
                None => {
                    out.push(t);
                    continue;
                }
            };
            if !m.func {
                let mut hs: HashSet<Rc<str>> = t.hide.as_deref().cloned().unwrap_or_default();
                hs.insert(t.text.clone());
                let hs = Rc::new(hs);
                let body = self.subst(&m, &[], &hs, &t);
                for b in body.into_iter().rev() {
                    input.push_front(b);
                }
                continue;
            }
            // function-like: need '('
            if !input.front().map(|n| n.is("(")).unwrap_or(false) {
                out.push(t);
                continue;
            }
            input.pop_front();
            let mut args: Vec<Vec<Tok>> = vec![vec![]];
            let mut depth = 0;
            let mut rparen: Option<Tok> = None;
            while let Some(a) = input.pop_front() {
                if a.is("(") {
                    depth += 1;
                } else if a.is(")") {
                    if depth == 0 {
                        rparen = Some(a);
                        break;
                    }
                    depth -= 1;
                } else if a.is(",") && depth == 0 && !(m.variadic && args.len() == m.params.len()) {
                    args.push(vec![]);
                    continue;
                }
                args.last_mut().unwrap().push(a);
            }
            let rp = match rparen {
                Some(r) => r,
                None => {
                    self.err(t.file, t.line, &format!("unterminated macro `{}': `)' expected", t.text));
                    continue;
                }
            };
            if m.params.is_empty() && args.len() == 1 && args[0].is_empty() {
                args.clear();
            }
            if args.len() != m.params.len() {
                if !(m.variadic && args.len() + 1 == m.params.len()) {
                    self.err(
                        t.file,
                        t.line,
                        &format!("wrong number of arguments {} for macro `{}': {} expected", args.len(), t.text, m.params.len()),
                    );
                }
                while args.len() < m.params.len() {
                    args.push(vec![]);
                }
            }
            let mut hs: HashSet<Rc<str>> = t.hide.as_deref().cloned().unwrap_or_default();
            if let Some(h) = &rp.hide {
                hs = hs.intersection(h).cloned().collect();
            } else {
                hs.clear();
            }
            hs.insert(t.text.clone());
            let hs = Rc::new(hs);
            // (a call over several lines: its expansion is on the line of
            // its closing parenthesis; ext appLED.c)
            let mut call = t.clone();
            if rp.file == t.file && rp.line > t.line && std::env::var_os("NOPPRPLINE").is_none() {
                call.line = rp.line;
            }
            let body = self.subst(&m, &args, &hs, &call);
            for b in body.into_iter().rev() {
                input.push_front(b);
            }
        }
        out
    }

    fn builtin(&self, t: &Tok) -> Option<Tok> {
        let mut r = t.clone();
        match &*t.text {
            "__LINE__" => {
                r.kind = TK::Number;
                r.text = Rc::from(t.line.to_string());
            }
            "__FILE__" => {
                r.kind = TK::Str;
                let n = &self.files[t.file as usize].name;
                r.text = Rc::from(format!("\"{}\"", n.replace('\\', "\\\\")));
            }
            // (the translation's date and time: UTC, or SOURCE_DATE_EPOCH's;
            // ext NDD21.c)
            "__DATE__" | "__TIME__" => {
                let secs: i64 = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|x| x.parse().ok()).unwrap_or_else(|| {
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
                });
                let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
                // (civil from days)
                let z = days + 719468;
                let era = z.div_euclid(146097);
                let doe = z - era * 146097;
                let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
                let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
                let mp = (5 * doy + 2) / 153;
                let d = doy - (153 * mp + 2) / 5 + 1;
                let m = if mp < 10 { mp + 3 } else { mp - 9 };
                let y = yoe + era * 400 + (m <= 2) as i64;
                const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
                r.kind = TK::Str;
                r.text = Rc::from(if &*t.text == "__DATE__" {
                    format!("\"{} {:2} {}\"", MON[(m - 1) as usize], d, y)
                } else {
                    format!("\"{:02}:{:02}:{:02}\"", rem / 3600, rem / 60 % 60, rem % 60)
                });
            }
            "__STDC__" => {
                r.kind = TK::Number;
                r.text = Rc::from("0");
            }
            _ => return None,
        }
        Some(r)
    }

    fn subst(&mut self, m: &Macro, args: &[Vec<Tok>], hs: &Rc<HashSet<Rc<str>>>, call: &Tok) -> Vec<Tok> {
        let pidx = |t: &Tok| -> Option<usize> {
            if t.kind == TK::Ident {
                m.params.iter().position(|p| *p == t.text)
            } else {
                None
            }
        };
        let mut out: Vec<Tok> = Vec::new();
        let body = &m.body;
        let mut i = 0;
        while i < body.len() {
            let t = &body[i];
            // # param
            if m.func && t.is("#") && i + 1 < body.len() {
                if let Some(p) = pidx(&body[i + 1]) {
                    let mut s = String::from("\"");
                    for (k, a) in args[p].iter().enumerate() {
                        if k > 0 && a.space {
                            s.push(' ');
                        }
                        if a.kind == TK::Str || a.kind == TK::Char {
                            for c in a.text.chars() {
                                if c == '"' || c == '\\' {
                                    s.push('\\');
                                }
                                s.push(c);
                            }
                        } else {
                            s.push_str(&a.text);
                        }
                    }
                    s.push('"');
                    let mut nt = t.clone();
                    nt.kind = TK::Str;
                    nt.text = Rc::from(s);
                    out.push(nt);
                    i += 2;
                    continue;
                }
            }
            // x ## y
            if i + 1 < body.len() && body[i + 1].is("##") {
                // left operand
                let mut lhs: Vec<Tok> = match pidx(t) {
                    Some(p) => args[p].clone(),
                    None => vec![t.clone()],
                };
                i += 1;
                while i + 1 < body.len() && body[i].is("##") {
                    let r = &body[i + 1];
                    let rhs: Vec<Tok> = match pidx(r) {
                        Some(p) => args[p].clone(),
                        None => vec![r.clone()],
                    };
                    lhs = paste(lhs, rhs);
                    i += 2;
                }
                out.extend(lhs);
                continue;
            }
            if let Some(p) = pidx(t) {
                let mut e = self.expand(args[p].clone());
                if let Some(f) = e.first_mut() {
                    f.space = t.space;
                }
                out.extend(e);
                i += 1;
                continue;
            }
            out.push(t.clone());
            i += 1;
        }
        for (k, o) in out.iter_mut().enumerate() {
            let mut h: HashSet<Rc<str>> = o.hide.as_deref().cloned().unwrap_or_default();
            h.extend(hs.iter().cloned());
            o.hide = Some(Rc::new(h));
            o.file = call.file;
            o.line = call.line;
            if k == 0 {
                o.space = call.space;
            }
        }
        out
    }
}

fn paste(mut lhs: Vec<Tok>, mut rhs: Vec<Tok>) -> Vec<Tok> {
    if lhs.is_empty() {
        return rhs;
    }
    if rhs.is_empty() {
        return lhs;
    }
    let l = lhs.pop().unwrap();
    let r = rhs.remove(0);
    let s = format!("{}{}", l.text, r.text);
    let mut lx = Lexer::new(s.clone().into_bytes(), l.file);
    let mut nt = lx.next();
    nt.space = l.space;
    nt.file = l.file;
    nt.line = l.line;
    nt.hide = l.hide.clone();
    if nt.text.len() != s.len() {
        nt.text = Rc::from(s);
    }
    lhs.push(nt);
    lhs.extend(rhs);
    lhs
}

fn display_join(parent: &str, name: &str) -> String {
    // Names of quoted includes are relative to the including file's
    // directory, printed the way the original does ("include\\io.h",
    // ".\\io.h" next to a main file given without a directory), the name
    // as written (a `/` in it kept)
    match parent.rfind('\\') {
        Some(p) => format!("{}\\{}", &parent[..p], name),
        None => format!(".\\{}", name),
    }
}

/// Windows file names are case-insensitive: find `p` ignoring case.
pub fn find_case_insensitive(p: &Path) -> Option<PathBuf> {
    if p.exists() {
        return Some(p.to_path_buf());
    }
    let parent = p.parent()?;
    let parent = if parent.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        find_case_insensitive(parent)?
    };
    let want = p.file_name()?.to_string_lossy().to_lowercase();
    for e in std::fs::read_dir(&parent).ok()? {
        let e = e.ok()?;
        if e.file_name().to_string_lossy().to_lowercase() == want {
            return Some(e.path());
        }
    }
    None
}

struct IfEval<'a> {
    t: &'a [Tok],
    i: usize,
    err: bool,
}

impl<'a> IfEval<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek().map(|t| t.is(s)).unwrap_or(false) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn cond(&mut self) -> i64 {
        let c = self.bin(0);
        if self.eat("?") {
            let a = self.cond();
            if !self.eat(":") {
                self.err = true;
            }
            let b = self.cond();
            return if c != 0 { a } else { b };
        }
        c
    }
    fn prec(op: &str) -> Option<u8> {
        Some(match op {
            "||" => 1,
            "&&" => 2,
            "|" => 3,
            "^" => 4,
            "&" => 5,
            "==" | "!=" => 6,
            "<" | ">" | "<=" | ">=" => 7,
            "<<" | ">>" => 8,
            "+" | "-" => 9,
            "*" | "/" | "%" => 10,
            _ => return None,
        })
    }
    fn bin(&mut self, min: u8) -> i64 {
        let mut l = self.unary();
        loop {
            let op = match self.peek() {
                Some(t) if t.kind == TK::Punct => t.text.clone(),
                _ => break,
            };
            let p = match Self::prec(&op) {
                Some(p) if p > min => p,
                _ => break,
            };
            self.i += 1;
            let r = self.bin(p);
            l = match &*op {
                "||" => ((l != 0) || (r != 0)) as i64,
                "&&" => ((l != 0) && (r != 0)) as i64,
                "|" => l | r,
                "^" => l ^ r,
                "&" => l & r,
                "==" => (l == r) as i64,
                "!=" => (l != r) as i64,
                "<" => (l < r) as i64,
                ">" => (l > r) as i64,
                "<=" => (l <= r) as i64,
                ">=" => (l >= r) as i64,
                "<<" => l.wrapping_shl(r as u32),
                ">>" => l.wrapping_shr(r as u32),
                "+" => l.wrapping_add(r),
                "-" => l.wrapping_sub(r),
                "*" => l.wrapping_mul(r),
                "/" => {
                    if r == 0 {
                        self.err = true;
                        0
                    } else {
                        l / r
                    }
                }
                "%" => {
                    if r == 0 {
                        self.err = true;
                        0
                    } else {
                        l % r
                    }
                }
                _ => l,
            };
        }
        l
    }
    fn unary(&mut self) -> i64 {
        if self.eat("-") {
            return self.unary().wrapping_neg();
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("!") {
            return (self.unary() == 0) as i64;
        }
        if self.eat("~") {
            return !self.unary();
        }
        if self.eat("(") {
            let v = self.cond();
            if !self.eat(")") {
                self.err = true;
            }
            return v;
        }
        let t = match self.peek() {
            Some(t) => t.clone(),
            None => {
                self.err = true;
                return 0;
            }
        };
        self.i += 1;
        match t.kind {
            TK::Number => parse_int(&t.text).unwrap_or_else(|| {
                self.err = true;
                0
            }) as i64,
            TK::Char => crate::lex::char_value(&t.text) as i64,
            TK::Ident => 0,
            _ => {
                self.err = true;
                0
            }
        }
    }
}

pub fn parse_int(s: &str) -> Option<u64> {
    let s = s.trim_end_matches(|c| c == 'u' || c == 'U' || c == 'l' || c == 'L');
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()
    } else if let Some(b) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        u64::from_str_radix(b, 2).ok()
    } else if s.len() > 1 && s.starts_with('0') {
        u64::from_str_radix(&s[1..], 8).ok()
    } else {
        s.parse().ok()
    }
}
