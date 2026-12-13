//! Motorola S-record output, as F2MS writes it (see NOTES.md):
//! an S0 header holding the file's base name, each data record cut into
//! lines of at most 16 bytes, S1 below 0x10000 and S2 above (S3 above
//! 0xFFFFFF), then an S8 if there were S2 lines and an S9 if there were
//! S1 lines or none at all (an S7 for S3). Lines end with CR LF.

use crate::abs::Abs;

fn line(kind: u8, addr: u32, alen: usize, data: &[u8]) -> String {
    let count = (alen + data.len() + 1) as u8;
    let mut bytes = vec![count];
    for i in (0..alen).rev() {
        bytes.push((addr >> (8 * i)) as u8);
    }
    bytes.extend_from_slice(data);
    let sum = !bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    let mut s = format!("S{kind}");
    for b in bytes {
        s += &format!("{b:02X}");
    }
    s += &format!("{sum:02X}\r\n");
    s
}

pub fn to_srec(abs: &Abs, name: &str) -> String {
    let mut out = line(0, 0, 2, name.as_bytes());
    let (mut s1, mut s2, mut s3) = (false, false, false);
    for (addr, data) in &abs.records {
        for (k, part) in data.chunks(16).enumerate() {
            let a = addr + 16 * k as u32;
            if a < 0x10000 {
                s1 = true;
                out += &line(1, a, 2, part);
            } else if a < 0x1000000 {
                s2 = true;
                out += &line(2, a, 3, part);
            } else {
                s3 = true;
                out += &line(3, a, 4, part);
            }
        }
    }
    let entry = abs.entry.unwrap_or(0);
    if s3 {
        out += &line(7, entry, 4, &[]);
    }
    if s2 {
        out += &line(8, entry, 3, &[]);
    }
    // with no data at all F2MS writes just an S9
    if s1 || !(s2 || s3) {
        out += &line(9, entry & 0xFFFF, 2, &[]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty() {
        assert_eq!(to_srec(&Abs::default(), "out"), "S00600006F7574A1\r\nS9030000FC\r\n");
    }

    #[test]
    fn matches_f2ms() {
        // from a probe: one byte at 0xFE1145 and two at 0x1000
        let a = Abs { records: vec![(0xFE1145, vec![0xA1]), (0x1000, vec![1, 2])], ..Default::default() };
        let s = to_srec(&a, "out");
        assert_eq!(
            s,
            "S00600006F7574A1\r\nS205FE1145A105\r\nS10510000102E7\r\nS804000000FB\r\nS9030000FC\r\n"
        );
    }
}
