//! What streams are packed with.
use crate::object::hex;
use alloc::{vec, vec::Vec};

const LARGEST: usize = 64 << 20;

/// Data with a zlib header.
pub fn inflate(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let raw = data.get(2..)?;
    // No more can come out of deflated data.
    let most = most.min(LARGEST).min(raw.len().saturating_mul(1032) + 1024);
    let mut room = raw.len().saturating_mul(4).max(4096);
    loop {
        room = room.min(most);
        let mut out = vec![0; room];
        let n = libimage::deflate::decompress(raw, &mut out);
        if n >= 0 {
            out.truncate(n as usize);
            return Some(out);
        }
        if room == most {
            return None;
        }
        room = room.saturating_mul(8);
    }
}

pub fn from_hex(data: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = data.iter().take_while(|c| **c != b'>').filter_map(|c| hex(*c)).collect();
    digits.chunks(2).map(|c| c[0] << 4 | c.get(1).unwrap_or(&0)).collect()
}

pub fn from_85(data: &[u8]) -> Vec<u8> {
    let (mut out, mut value, mut have) = (Vec::new(), 0u32, 0);
    for &c in data.iter().take_while(|c| **c != b'~') {
        match c {
            b'z' if have == 0 => out.extend([0; 4]),
            b'!'..=b'u' => {
                value = value.wrapping_mul(85).wrapping_add((c - b'!') as u32);
                have += 1;
                if have == 5 {
                    out.extend(value.to_be_bytes());
                    (value, have) = (0, 0);
                }
            }
            _ => {}
        }
    }
    if have > 1 {
        for _ in have..5 {
            value = value.wrapping_mul(85).wrapping_add(84);
        }
        out.extend(&value.to_be_bytes()[..have - 1]);
    }
    out
}

/// Takes the differences to neighbours back, as in PNG.
pub fn predict(data: Vec<u8>, kind: usize, colours: usize, bits: usize, columns: usize) -> Option<Vec<u8>> {
    if kind == 2 && bits == 8 {
        let mut data = data;
        for row in data.chunks_mut((columns * colours).max(1)) {
            for x in colours..row.len() {
                row[x] = row[x].wrapping_add(row[x - colours]);
            }
        }
        return Some(data);
    }
    if kind < 10 {
        return (kind == 1).then_some(data);
    }
    let row = (columns * colours * bits).div_ceil(8);
    let step = (colours * bits).div_ceil(8);
    let mut out = vec![0; data.len() / (row + 1) * row];
    let mut above = vec![0; row];
    for (from, to) in data.chunks_exact(row + 1).zip(out.chunks_exact_mut(row)) {
        for x in 0..row {
            let left = if x >= step { to[x - step] } else { 0 } as i32;
            let (up, corner) = (above[x] as i32, if x >= step { above[x - step] } else { 0 } as i32);
            let add = match from[0] {
                1 => left,
                2 => up,
                3 => (left + up) / 2,
                4 => {
                    let guess = left + up - corner;
                    let (a, b, c) = ((guess - left).abs(), (guess - up).abs(), (guess - corner).abs());
                    if a <= b && a <= c { left } else if b <= c { up } else { corner }
                }
                _ => 0,
            };
            to[x] = from[x + 1].wrapping_add(add as u8);
        }
        above.copy_from_slice(to);
    }
    Some(out)
}

pub fn from_runs(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let (mut out, mut rest) = (Vec::new(), data);
    while let [len, more @ ..] = rest {
        match *len {
            0..=127 => {
                let n = (*len as usize + 1).min(more.len());
                out.extend(&more[..n]);
                rest = &more[n..];
            }
            128 => break,
            _ => {
                let Some((byte, more)) = more.split_first() else { break };
                out.extend(core::iter::repeat_n(*byte, 257 - *len as usize));
                rest = more;
            }
        }
        if out.len() > most.min(LARGEST) {
            return None;
        }
    }
    Some(out)
}

pub fn from_lzw(data: &[u8], early: bool, most: usize) -> Option<Vec<u8>> {
    // Each entry is a piece of what is already written.
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    let mut out: Vec<u8> = Vec::new();
    let (mut bits, mut have, mut size) = (0u32, 0, 9);
    let mut last: Option<(usize, usize)> = None;
    for &byte in data {
        bits = bits << 8 | byte as u32;
        have += 8;
        if have < size {
            continue;
        }
        have -= size;
        let code = (bits >> have) as usize & ((1 << size) - 1);
        let start = out.len();
        match code {
            256 => {
                pieces.clear();
                (size, last) = (9, None);
                continue;
            }
            257 => break,
            0..=255 => out.push(code as u8),
            _ => {
                let piece = match (pieces.get(code - 258), last) {
                    (Some(piece), _) => *piece,
                    // The entry that is about to be made: the last piece and its first byte.
                    (None, Some((at, len))) if code - 258 == pieces.len() => (at, len + 1),
                    _ => break,
                };
                for i in 0..piece.1 {
                    out.push(out[piece.0 + i]);
                }
            }
        }
        if out.len() > most.min(LARGEST) {
            return None;
        }
        if let Some((at, len)) = last {
            if pieces.len() < 4096 - 258 {
                pieces.push((at, len + 1));
            }
        }
        last = Some((start, out.len() - start));
        // This entry and the next one that will be made.
        let next = 258 + pieces.len() + early as usize + 1;
        size = if next > 2048 { 12 } else if next > 1024 { 11 } else if next > 512 { 10 } else { 9 };
    }
    Some(out)
}
