//! Bounded NDR32 SRVSVC share enumeration (MS-SRVS 3.1.4.8).
extern crate alloc;
use alloc::{string::String, vec, vec::Vec};
fn word(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn pdu(kind: u8, id: u32, body: &[u8]) -> Vec<u8> {
    let mut p = vec![5, 0, kind, 3, 0x10, 0, 0, 0];
    p.extend_from_slice(&((16 + body.len()) as u16).to_le_bytes());
    p.extend_from_slice(&[0, 0]);
    word(&mut p, id);
    p.extend_from_slice(body);
    p
}
pub fn bind() -> Vec<u8> {
    let mut b = vec![0xb8, 0x10, 0xb8, 0x10, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0];
    b.extend_from_slice(&[
        0xc8, 0x4f, 0x32, 0x4b, 0x70, 0x16, 0xd3, 0x01, 0x12, 0x78, 0x5a, 0x47, 0xbf, 0x6e, 0xe1,
        0x88, 3, 0, 0, 0,
    ]);
    b.extend_from_slice(&[
        4, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 8, 0, 0x2b, 0x10, 0x48, 0x60, 2,
        0, 0, 0,
    ]);
    pdu(11, 1, &b)
}
pub fn request() -> Vec<u8> {
    request_page(0)
}
pub fn request_page(resume: u32) -> Vec<u8> {
    let mut stub = Vec::new();
    for n in [0u32, 1, 1, 0x20000, 0, 0, 65536, 0x20004, resume] {
        word(&mut stub, n);
    }
    let mut b = Vec::new();
    word(&mut b, stub.len() as u32);
    b.extend_from_slice(&[0, 0, 15, 0]);
    b.extend_from_slice(&stub);
    pdu(0, 2, &b)
}
pub fn frame(data: &[u8], kind: u8, id: u32) -> Option<&[u8]> {
    if data.len() < 16
        || data[..4] != [5, 0, kind, 3]
        || data[4..8] != [0x10, 0, 0, 0]
        || data[10..12] != [0, 0]
        || u32::from_le_bytes(data[12..16].try_into().ok()?) != id
    {
        return None;
    }
    let n = u16::from_le_bytes(data[8..10].try_into().ok()?) as usize;
    if n != data.len() {
        return None;
    }
    Some(&data[16..])
}
pub fn accepted(data: &[u8]) -> bool {
    let Some(b) = frame(data, 12, 1) else {
        return false;
    };
    if b.len() < 10 {
        return false;
    }
    let n = u16::from_le_bytes([b[8], b[9]]) as usize;
    let offset = (10 + n + 3) & !3;
    b.get(offset) == Some(&1) && b.get(offset + 4..offset + 6) == Some(&[0, 0][..])
}
struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}
impl Reader<'_> {
    fn u32(&mut self) -> Option<u32> {
        let v = u32::from_le_bytes(self.b.get(self.p..self.p + 4)?.try_into().ok()?);
        self.p += 4;
        Some(v)
    }
    fn string(&mut self) -> Option<String> {
        let max = self.u32()? as usize;
        let offset = self.u32()?;
        let count = self.u32()? as usize;
        if offset != 0 || count == 0 || count > max || count > 256 {
            return None;
        }
        let bytes = self.b.get(self.p..self.p + count * 2)?;
        if bytes[bytes.len() - 2..] != [0, 0] {
            return None;
        }
        let units: Vec<u16> = bytes[..bytes.len() - 2]
            .chunks_exact(2)
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .collect();
        let s = String::from_utf16(&units).ok()?;
        if s.chars().any(|c| c.is_control() || c == '/' || c == '\\') {
            return None;
        }
        self.p = (self.p + count * 2 + 3) & !3;
        Some(s)
    }
}
pub fn parse(data: &[u8]) -> Option<Vec<String>> {
    let (names, resume) = parse_page(data)?;
    if resume.is_some() {
        None
    } else {
        Some(names)
    }
}
pub fn parse_page(data: &[u8]) -> Option<(Vec<String>, Option<u32>)> {
    let body = frame(data, 2, 2)?;
    if body.len() < 8 {
        return None;
    }
    let mut r = Reader {
        b: &body[8..],
        p: 0,
    };
    let level = r.u32()?;
    if level > 1 || r.u32()? != level || r.u32()? == 0 {
        return None;
    }
    let count = r.u32()? as usize;
    let ptr = r.u32()?;
    if count > 256 {
        return None;
    }
    let mut out = Vec::new();
    if ptr != 0 {
        if r.u32()? as usize != count {
            return None;
        }
        let mut pointers = Vec::new();
        for _ in 0..count {
            let name = r.u32()?;
            let remark = if level == 1 {
                let _kind = r.u32()?;
                r.u32()?
            } else {
                0
            };
            pointers.push((name, remark));
        }
        for (ptr, remark) in pointers {
            if ptr == 0 {
                return None;
            }
            out.push(r.string()?);
            if remark != 0 {
                let _ = r.string()?;
            }
        }
    } else if count != 0 {
        return None;
    }
    let _total = r.u32()?;
    let resume = r.u32()?;
    let next = if resume != 0 { Some(r.u32()?) } else { None };
    let status = r.u32()?;
    if !matches!(status, 0 | 234)
        || r.p != r.b.len()
        || (status == 234 && (next == None || next == Some(0)))
    {
        return None;
    }
    Some((out, if status == 234 { next } else { None }))
}
