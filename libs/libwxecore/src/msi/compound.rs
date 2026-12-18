//! Flat CFB v3/v4 MSI storage. Follow FAT chains within a fixed package budget.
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
pub(super) const MAX_INPUT: usize = 16 * 1024 * 1024;
pub(super) fn decode(b: &[u8]) -> Option<Streams> {
    let sector = match b.get(26..34)? {
        [3, 0, 254, 255, 9, 0, 6, 0] => 512,
        [4, 0, 254, 255, 12, 0, 6, 0] => 4096,
        _ => return None,
    };
    if b.len() > MAX_INPUT
        || b.len() < sector
        || b.len() % sector != 0
        || b.get(..8)? != [208, 207, 17, 224, 161, 177, 26, 225]
        || long(b, 56)? != 4096
        || long(b, 72)? != 0
    {
        return None;
    }
    let sectors = &b[sector..];
    let mut fat = Vec::new();
    let count = long(b, 44)?;
    if count > 109 {
        return None;
    }
    for n in 0..count {
        let off = long(b, 76 + n * 4)?.checked_mul(sector)?;
        fat.extend_from_slice(sectors.get(off..off.checked_add(sector)?)?)
    }
    let dir = chain(sectors, &fat, sector, long(b, 48)?, None)?;
    if (sector == 4096 && long(b, 40)? != dir.len() / sector)
        || long(&dir, 124)? != 0
        || *dir.get(66)? != 5
        || dir.get(80..96)?
            != [
                0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
            ]
    {
        return None;
    }
    let mini = chain(
        sectors,
        &fat,
        sector,
        long(&dir, 116)?,
        Some(long(&dir, 120)?),
    )?;
    let index = chain(
        sectors,
        &fat,
        sector,
        long(b, 60)?,
        Some(long(b, 64)?.checked_mul(sector)?),
    )?;
    let mut streams = Streams::new();
    let mut budget = b.len();
    for e in dir.chunks_exact(128).skip(1) {
        if e[66] == 0 {
            continue;
        }
        if e[66] != 2 || long(e, 124)? != 0 {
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
            chain(sectors, &fat, sector, first, Some(len))?
        };
        if streams.insert(name, data).is_some() {
            return None;
        }
    }
    Some(streams)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_four_sector_offsets() {
        let mut b = vec![0u8; 4096 * 3];
        b[..8].copy_from_slice(&[208, 207, 17, 224, 161, 177, 26, 225]);
        b[26..34].copy_from_slice(&[4, 0, 254, 255, 12, 0, 6, 0]);
        for (off, value) in [
            (40, 1u32),
            (44, 1),
            (48, 1),
            (56, 4096),
            (60, END as u32),
            (4096, 0xffff_fffd),
            (4100, END as u32),
            (8192 + 116, END as u32),
        ] {
            b[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        b[8192 + 66] = 5;
        b[8192 + 80..8192 + 96].copy_from_slice(&[
            0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
        ]);
        assert!(decode(&b).unwrap().is_empty());
        b[40] = 2;
        assert!(decode(&b).is_none());
    }
}
