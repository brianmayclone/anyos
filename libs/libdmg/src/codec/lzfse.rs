//! LZFSE and LZVN decompression, after the format of the BSD-licensed
//! reference implementation.
use super::{literals, repeat};
use crate::read::{bytes, le32, le64, Error, Result};
use alloc::{vec, vec::Vec};

const BAD: Error = Error::Damaged("LZFSE data");

pub fn decode(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let (mut out, mut at) = (Vec::new(), 0usize);
    loop {
        let magic = le32(data, at)?.to_le_bytes();
        if &magic == b"bvx$" {
            return Ok(out);
        }
        let raw = le32(data, at + 4)? as usize;
        if raw > limit - out.len() {
            return Err(BAD);
        }
        let end = out.len() + raw;
        at += match &magic {
            b"bvx-" => {
                literals(&mut out, bytes(data, at + 8, raw)?, end)?;
                8 + raw
            }
            b"bvxn" => {
                let len = le32(data, at + 8)? as usize;
                lzvn_block(bytes(data, at + 12, len)?, &mut out, end)?;
                12 + len
            }
            b"bvx2" => block(&data[at..], &mut out, end)?,
            b"bvx1" => return Err(Error::Unsupported("LZFSE block with plain tables")),
            _ => return Err(BAD),
        };
        if out.len() != end {
            return Err(BAD);
        }
    }
}

/// A bare LZVN stream, as in compressed files.
pub fn lzvn(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    lzvn_block(data, &mut out, limit)?;
    Ok(out)
}

fn lzvn_block(data: &[u8], out: &mut Vec<u8>, end: usize) -> Result<()> {
    let start = out.len();
    let (mut at, mut distance) = (0, 0usize);
    loop {
        let op = *data.get(at).ok_or(BAD)? as usize;
        let byte = |n: usize| data.get(at + n).map(|&b| b as usize).ok_or(BAD);
        // Length of the instruction, literals and match.
        let (size, l, m) = match op {
            0x06 => return Ok(()),
            0x0e | 0x16 => (1, 0, 0),
            0x1e | 0x26 | 0x2e | 0x36 | 0x3e | 0x70..=0x7f | 0xd0..=0xdf => return Err(BAD),
            0xa0..=0xbf => {
                let rest = byte(1)? | byte(2)? << 8;
                distance = rest >> 2;
                (3, op >> 3 & 3, ((op & 7) << 2 | rest & 3) + 3)
            }
            0xe0 => (2, byte(1)? + 16, 0),
            0xe1..=0xef => (1, op & 15, 0),
            0xf0 => (2, 0, byte(1)? + 16),
            0xf1..=0xff => (1, 0, op & 15),
            _ => {
                let size = match op & 7 {
                    6 => 1,
                    7 => {
                        distance = byte(1)? | byte(2)? << 8;
                        3
                    }
                    high => {
                        distance = high << 8 | byte(1)?;
                        2
                    }
                };
                (size, op >> 6, (op >> 3 & 7) + 3)
            }
        };
        literals(out, bytes(data, at + size, l)?, end)?;
        at += size + l;
        if m != 0 {
            if distance > out.len() - start {
                return Err(BAD);
            }
            repeat(out, distance, m, end)?;
        }
    }
}

/// Reads bits from the end of a buffer towards its start.
struct Backward<'a> {
    /// The payload with eight readable bytes behind it.
    data: &'a [u8],
    bit: usize,
}

impl<'a> Backward<'a> {
    /// `unused` bits at the top of the last byte are not part of the stream.
    fn new(data: &'a [u8], unused: usize) -> Result<Backward<'a>> {
        let bit = ((data.len() - 8) * 8).checked_sub(unused).ok_or(BAD)?;
        Ok(Backward { data, bit })
    }
    #[inline]
    fn pull(&mut self, n: u32) -> Result<usize> {
        self.bit = self.bit.checked_sub(n as usize).ok_or(BAD)?;
        let word = le64(self.data, self.bit >> 3)?;
        Ok((word >> (self.bit & 7)) as usize & ((1 << n) - 1))
    }
}

#[derive(Clone, Copy, Default)]
struct Entry {
    bits: u8,
    extra: u8,
    delta: u16,
    base: u32,
}

/// Decoder table of a finite state entropy code.
fn table(states: usize, frequencies: &[u16], symbol: impl Fn(usize) -> (u8, u32)) -> Result<Vec<Entry>> {
    let mut t = Vec::with_capacity(states);
    for (s, &f) in frequencies.iter().enumerate().filter(|(_, &f)| f != 0) {
        let f = f as usize;
        if f > states - t.len() {
            return Err(BAD);
        }
        let (extra, base) = symbol(s);
        let k = f.leading_zeros() - states.leading_zeros();
        let split = (2 * states >> k) - f;
        for j in 0..f {
            let (bits, delta) =
                if j < split { (k, ((f + j) << k) - states) } else { (k - 1, (j - split) << (k - 1)) };
            t.push(Entry { bits: bits as u8, extra, delta: delta as u16, base });
        }
    }
    t.resize(states, Entry::default());
    Ok(t)
}

#[inline]
fn step(t: &[Entry], state: &mut usize, bits: &mut Backward) -> Result<usize> {
    let e = *t.get(*state).ok_or(BAD)?;
    let value = bits.pull(e.bits as u32 + e.extra as u32)?;
    *state = e.delta as usize + (value >> e.extra);
    Ok(e.base as usize + (value & ((1 << e.extra) - 1)))
}

const L_EXTRA: [u8; 20] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 5, 8];
const M_EXTRA: [u8; 20] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 5, 8, 11];

/// Extra bits and first value of a length or distance symbol.
fn ranges(extra: impl Iterator<Item = u8>) -> Vec<(u8, u32)> {
    let mut base = 0;
    extra
        .map(|e| {
            base += 1 << e;
            (e, base - (1 << e))
        })
        .collect()
}

fn frequencies(data: &[u8]) -> Result<[u16; 360]> {
    const BITS: [u8; 32] =
        [2, 3, 2, 5, 2, 3, 2, 8, 2, 3, 2, 5, 2, 3, 2, 14, 2, 3, 2, 5, 2, 3, 2, 8, 2, 3, 2, 5, 2, 3, 2, 14];
    const VALUE: [u8; 32] =
        [0, 2, 1, 4, 0, 3, 1, 0, 0, 2, 1, 5, 0, 3, 1, 0, 0, 2, 1, 6, 0, 3, 1, 0, 0, 2, 1, 7, 0, 3, 1, 0];
    let mut out = [0; 360];
    let (mut hold, mut count, mut at) = (0u32, 0u32, 0);
    for f in &mut out {
        while count <= 24 && at < data.len() {
            hold |= (data[at] as u32) << count;
            count += 8;
            at += 1;
        }
        let low = (hold & 31) as usize;
        let n = BITS[low] as u32;
        *f = match n {
            8 => 8 + (hold >> 4 & 0xf) as u16,
            14 => 24 + (hold >> 4 & 0x3ff) as u16,
            _ => VALUE[low] as u16,
        };
        if n > count {
            return Err(BAD);
        }
        hold >>= n;
        count -= n;
    }
    if count >= 8 || at != data.len() { Err(BAD) } else { Ok(out) }
}

/// Decodes one block and returns its size.
fn block(data: &[u8], out: &mut Vec<u8>, end: usize) -> Result<usize> {
    let start = out.len();
    let fields = [le64(data, 8)?, le64(data, 16)?, le64(data, 24)?];
    let field = |n: usize, at: u32, bits: u32| (fields[n] >> at) as usize & ((1usize << bits) - 1);
    let (n_literals, literal_bytes, n_matches) = (field(0, 0, 20), field(0, 20, 20), field(0, 40, 20));
    let (lmd_bytes, header) = (field(1, 40, 20), field(2, 0, 32));
    let unused = |n: usize| 7usize.checked_sub(field(n, 60, 3)).ok_or(BAD);
    if n_literals > 40_000 || n_literals % 4 != 0 || n_matches > 10_000 || header < 32 {
        return Err(BAD);
    }
    let f = frequencies(bytes(data, 32, header - 32)?)?;
    let plain = table(1024, &f[104..], |s| (0, s as u32))?;
    let (lr, mr) = (ranges(L_EXTRA.into_iter()), ranges(M_EXTRA.into_iter()));
    let dr = ranges((0..64).map(|i| i / 4));
    let (lt, mt, dt) =
        (table(64, &f[..20], |s| lr[s])?, table(64, &f[20..40], |s| mr[s])?, table(256, &f[40..104], |s| dr[s])?);

    let padded = |at: usize, len: usize| -> Result<Vec<u8>> {
        let mut v = vec![0; len + 8];
        v[..len].copy_from_slice(bytes(data, at, len)?);
        Ok(v)
    };
    let payload = padded(header, literal_bytes)?;
    let mut bits = Backward::new(&payload, unused(0)?)?;
    let mut states = [field(1, 0, 10), field(1, 10, 10), field(1, 20, 10), field(1, 30, 10)];
    let mut text = Vec::with_capacity(n_literals);
    for i in 0..n_literals {
        text.push(step(&plain, &mut states[i & 3], &mut bits)? as u8);
    }

    let payload = padded(header + literal_bytes, lmd_bytes)?;
    let mut bits = Backward::new(&payload, unused(1)?)?;
    let (mut l, mut m, mut d) = (field(2, 32, 10), field(2, 42, 10), field(2, 52, 10));
    let (mut used, mut distance) = (0, 0);
    for _ in 0..n_matches {
        let run = step(&lt, &mut l, &mut bits)?;
        let len = step(&mt, &mut m, &mut bits)?;
        let new = step(&dt, &mut d, &mut bits)?;
        if new != 0 {
            distance = new;
        }
        literals(out, bytes(&text, used, run)?, end)?;
        used += run;
        if len != 0 {
            repeat(out, distance, len, end)?;
        }
    }
    if out.len() - start != end - start {
        return Err(BAD);
    }
    Ok(header + literal_bytes + lmd_bytes)
}
