//! Literal decoding helpers shared by the preprocessor and parser.

/// Decode escapes in a quoted literal body (without quotes).
pub fn unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c != b'\\' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= b.len() {
            break;
        }
        let e = b[i];
        i += 1;
        match e {
            b'n' => out.push(10),
            b't' => out.push(9),
            b'r' => out.push(13),
            b'a' => out.push(7),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'v' => out.push(11),
            b'x' => {
                let mut v: u32 = 0;
                while i < b.len() && (b[i] as char).is_ascii_hexdigit() {
                    v = v * 16 + (b[i] as char).to_digit(16).unwrap();
                    i += 1;
                }
                out.push(v as u8);
            }
            b'0'..=b'7' => {
                let mut v: u32 = (e - b'0') as u32;
                let mut n = 1;
                while n < 3 && i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                    v = v * 8 + (b[i] - b'0') as u32;
                    i += 1;
                    n += 1;
                }
                out.push(v as u8);
            }
            other => out.push(other),
        }
    }
    out
}

/// Value of a character constant token ('a', '\n', 'ab').
pub fn char_value(tok: &str) -> i64 {
    let t = tok.trim_start_matches('L');
    let body = &t[1..t.len().saturating_sub(1)];
    let bytes = unescape(body);
    let mut v: i64 = 0;
    for b in bytes {
        v = (v << 8) | b as i64;
    }
    v
}
