//! Our absolute load module: what the linker writes and the S-record
//! converter reads. A line-based text file:
//!
//! ```text
//! F2ABS 1
//! SECTION name kind start size        (the map)
//! SYM name value                      (global symbols)
//! DATA address hexbytes               (in output order)
//! ENTRY address                       (optional)
//! END
//! ```

#[derive(Clone, Debug, Default)]
pub struct Abs {
    pub sections: Vec<AbsSection>,
    pub symbols: Vec<(String, u32)>,
    /// data records in the order the converter writes them
    pub records: Vec<(u32, Vec<u8>)>,
    pub entry: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct AbsSection {
    pub name: String,
    pub kind: String,
    pub start: u32,
    pub size: u32,
}

impl Abs {
    pub fn write(&self) -> String {
        let mut o = String::from("F2ABS 1\n");
        for s in &self.sections {
            o += &format!("SECTION {} {} 0x{:06X} 0x{:X}\n", s.name, s.kind, s.start, s.size);
        }
        for (n, v) in &self.symbols {
            o += &format!("SYM {n} 0x{v:06X}\n");
        }
        for (a, b) in &self.records {
            o += &format!("DATA 0x{a:06X} ");
            for x in b {
                o += &format!("{x:02X}");
            }
            o += "\n";
        }
        if let Some(e) = self.entry {
            o += &format!("ENTRY 0x{e:06X}\n");
        }
        o += "END\n";
        o
    }

    pub fn read(text: &str) -> Result<Abs, String> {
        let mut a = Abs::default();
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some("F2ABS 1") {
            return Err("not an F2ABS load module".into());
        }
        let num = |s: &str| -> Result<u32, String> {
            u32::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|_| format!("bad number {s}"))
        };
        for l in lines {
            let f: Vec<&str> = l.split_whitespace().collect();
            match f.first().copied() {
                None => {}
                Some("SECTION") if f.len() >= 5 => a.sections.push(AbsSection {
                    name: f[1].into(),
                    kind: f[2].into(),
                    start: num(f[3])?,
                    size: num(f[4])?,
                }),
                Some("SYM") if f.len() >= 3 => a.symbols.push((f[1].into(), num(f[2])?)),
                Some("DATA") if f.len() >= 2 => {
                    let h = f.get(2).copied().unwrap_or("");
                    if h.len() % 2 != 0 {
                        return Err("odd hex".into());
                    }
                    let b = (0..h.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| "bad hex".to_string()))
                        .collect::<Result<Vec<u8>, String>>()?;
                    a.records.push((num(f[1])?, b));
                }
                Some("ENTRY") if f.len() >= 2 => a.entry = Some(num(f[1])?),
                Some("END") => break,
                _ => return Err(format!("bad line: {l}")),
            }
        }
        Ok(a)
    }
}
