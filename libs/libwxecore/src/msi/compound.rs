//! Flat CFB v3 MSI storage. Follow FAT chains within a fixed package budget.
use alloc::{collections::BTreeMap, string::String, vec::Vec};
pub(super) fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}
pub(super) fn long(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
const END: usize = 0xffff_fffe;
fn chain(src: &[u8], fat: &[u8], size: usize, mut i: usize, len: Option<usize>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let cap = len.unwrap_or(128 * 512);
    if len.is_some() && cap > src.len() {
        return None;
    }
    while i != END {
        if out.len() >= cap {
            return None;
        }
        let at = i.checked_mul(size)?;
        out.extend_from_slice(src.get(at..at.checked_add(size)?)?);
        i = long(fat, i * 4)?;
    }
    if len.is_some_and(|n| out.len() < n) {
        return None;
    }
    out.truncate(cap);
    Some(out)
}
fn stream_name(entry: &[u8]) -> Option<String> {
    let len = word(entry, 64)?;
    if !(2..=64).contains(&len) || len % 2 != 0 || word(entry, len - 2)? != 0 {
        return None;
    }
    let mut s = String::new();
    let digits = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
    for pair in entry[..len - 2].chunks_exact(2) {
        let n = word(pair, 0)?;
        match n {
            0x3800..=0x47ff => {
                s.push(digits[n & 63] as char);
                s.push(digits[(n - 0x3800) >> 6] as char)
            }
            0x4800..=0x483f => s.push(digits[n & 63] as char),
            0x4840 if s.is_empty() => s.push('!'),
            33 => return None,
            _ => s.push(char::from_u32(n as u32)?),
        }
    }
    Some(s)
}
pub(super) type Streams = BTreeMap<String, Vec<u8>>;
pub(super) fn decode(b: &[u8]) -> Option<Streams> {
    if b.len() > 6 * 1024 * 1024
        || b.len() % 512 != 0
        || b.get(..8)? != [208, 207, 17, 224, 161, 177, 26, 225]
        || b.get(26..34)? != [3, 0, 254, 255, 9, 0, 6, 0]
        || long(b, 56)? != 4096
        || long(b, 72)? != 0
    {
        return None;
    }
    let sectors = &b[512..];
    let mut fat = Vec::new();
    let count = long(b, 44)?;
    if count > 109 {
        return None;
    }
    for n in 0..count {
        let off = long(b, 76 + n * 4)? * 512;
        fat.extend_from_slice(sectors.get(off..off + 512)?)
    }
    let dir = chain(sectors, &fat, 512, long(b, 48)?, None)?;
    if *dir.get(66)? != 5
        || dir.get(80..96)?
            != [
                0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
            ]
    {
        return None;
    }
    let mini = chain(sectors, &fat, 512, long(&dir, 116)?, Some(long(&dir, 120)?))?;
    let index = chain(sectors, &fat, 512, long(b, 60)?, Some(long(b, 64)? * 512))?;
    let mut streams = Streams::new();
    let mut budget = b.len();
    for e in dir.chunks_exact(128).skip(1) {
        if e[66] == 0 {
            continue;
        }
        if e[66] != 2 {
            return None;
        }
        let len = long(e, 120)?;
        budget = budget.checked_sub(len)?;
        let name = stream_name(e)?;
        let first = long(e, 116)?;
        let data = if len == 0 {
            Vec::new()
        } else if len < 4096 {
            chain(&mini, &index, 64, first, Some(len))?
        } else {
            chain(sectors, &fat, 512, first, Some(len))?
        };
        if streams.insert(name, data).is_some() {
            return None;
        }
    }
    Some(streams)
}
