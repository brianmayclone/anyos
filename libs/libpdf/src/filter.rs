//! What streams are packed with.
use crate::object::hex;
use alloc::{vec, vec::Vec};

const LARGEST: usize = 64 << 20;

/// Data with a zlib header.
pub fn inflate(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let raw = data.get(2..)?;
    // No more can come out of deflated data.
    let most = most.min(LARGEST).min(raw.len().saturating_mul(1032) + 1024);
    let mut window = vec![0; 32768];
    let mut room = raw.len().saturating_mul(4).max(4096);
    loop {
        room = room.min(most);
        let mut out = vec![0; room];
        let n = libimage::deflate::decompress(raw, &mut out, &mut window);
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
