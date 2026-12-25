//! bzip2 decompression.
use crate::read::{Error, Result};
use alloc::{vec, vec::Vec};

const BAD: Error = Error::Damaged("bzip2 data");

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u64,
    count: u32,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            // Zeros follow the end. `take` rejects them.
            let byte = self.data.get(self.at).copied().unwrap_or(0);
            self.at += 1;
            self.hold |= (byte as u64) << (56 - self.count);
            self.count += 8;
        }
    }
    fn peek(&mut self, n: u32) -> u32 {
        if self.count < n {
            self.fill();
        }
        (self.hold >> (64 - n)) as u32
    }
    fn skip(&mut self, n: u32) {
        self.hold <<= n;
        self.count -= n;
    }
    /// 1 to 32 bits.
    fn take(&mut self, n: u32) -> Result<u32> {
        let value = self.peek(n);
        self.skip(n);
        self.check()?;
        Ok(value)
    }
    fn check(&self) -> Result<()> {
        if self.at * 8 - self.count as usize > self.data.len() * 8 { Err(BAD) } else { Ok(()) }
    }
    fn bit(&mut self) -> Result<bool> {
        Ok(self.take(1)? != 0)
    }
}

const FAST: u32 = 10;

struct Codes {
    /// Symbol << 5 | length by the next `FAST` bits, 0 for longer codes.
    fast: Vec<u16>,
    /// Largest code of each length plus one, aligned to 20 bits.
    limit: [u32; 22],
    offset: [i32; 22],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8]) -> Result<Codes> {
        let mut count = [0u32; 22];
        for &l in lengths {
            count[l as usize] += 1;
        }
        let mut symbols = Vec::with_capacity(lengths.len());
        for len in 1..=20 {
            symbols.extend((0..lengths.len()).filter(|&s| lengths[s] == len).map(|s| s as u16));
        }
        let mut c = Codes { fast: vec![0; 1 << FAST], limit: [0; 22], offset: [0; 22], symbols };
        let (mut code, mut index) = (0u32, 0u32);
        for len in 1..=20u32 {
            let n = count[len as usize];
            if code + n > 1 << len {
                return Err(BAD);
            }
            c.offset[len as usize] = index as i32 - code as i32;
            if len <= FAST {
                for i in 0..n {
                    let from = ((code + i) << (FAST - len)) as usize;
                    let entry = c.symbols[(index + i) as usize] << 5 | len as u16;
                    c.fast[from..from + (1 << (FAST - len))].fill(entry);
                }
            }
            code += n;
            index += n;
            c.limit[len as usize] = code << (20 - len);
            code <<= 1;
        }
        Ok(c)
    }
    #[inline]
    fn next(&self, bits: &mut Bits) -> Result<usize> {
        let ahead = bits.peek(20);
        let entry = self.fast[(ahead >> (20 - FAST)) as usize];
        if entry != 0 {
            bits.skip(entry as u32 & 31);
            return Ok((entry >> 5) as usize);
        }
        for len in FAST + 1..=20 {
            if ahead < self.limit[len as usize] {
                bits.skip(len);
                let index = (ahead >> (20 - len)) as i32 + self.offset[len as usize];
                return self.symbols.get(index as usize).map(|&s| s as usize).ok_or(BAD);
            }
        }
        Err(BAD)
    }
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut k) = ((i as u32) << 24, 0);
        while k < 8 {
            c = if c >> 31 != 0 { c << 1 ^ 0x04c1_1db7 } else { c << 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}
static CRC: [u32; 256] = crc_table();

/// Parallel compressors write several streams, one behind the other.
pub fn decode(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let (mut out, mut at) = (Vec::new(), 0);
    loop {
        at += stream(&data[at..], &mut out, limit)?;
        if !data[at..].starts_with(b"BZh") {
            return Ok(out);
        }
    }
}

/// Appends one stream and returns its length.
fn stream(data: &[u8], out: &mut Vec<u8>, limit: usize) -> Result<usize> {
    let mut bits = Bits { data, at: 0, hold: 0, count: 0 };
    if bits.take(24)? != 0x425a68 {
        return Err(BAD);
    }
    let level = bits.take(8)?.wrapping_sub(b'0' as u32);
    if !(1..=9).contains(&level) {
        return Err(BAD);
    }
    let mut total = 0u32;
    loop {
        let magic = (bits.take(24)? as u64) << 24 | bits.take(24)? as u64;
        let crc = bits.take(32)?;
        match magic {
            0x314159265359 => {
                let start = out.len();
                block(&mut bits, level as usize * 100_000, out, limit)?;
                let sum = !out[start..].iter().fold(!0u32, |c, &b| c << 8 ^ CRC[(c >> 24) as usize ^ b as usize]);
                if sum != crc {
                    return Err(Error::Damaged("bzip2 checksum"));
                }
                total = total.rotate_left(1) ^ crc;
            }
            0x177245385090 if total == crc => return Ok(bits.at - bits.count as usize / 8),
            _ => return Err(BAD),
        }
    }
}

fn block(bits: &mut Bits, capacity: usize, out: &mut Vec<u8>, limit: usize) -> Result<()> {
    if bits.bit()? {
        return Err(Error::Unsupported("randomized bzip2 block"));
    }
    let origin = bits.take(24)? as usize;
    let groups = bits.take(16)?;
    let mut mtf = Vec::with_capacity(256);
    for group in 0..16u32 {
        if groups >> (15 - group) & 1 != 0 {
            let used = bits.take(16)?;
            mtf.extend((0..16).filter(|i| used >> (15 - i) & 1 != 0).map(|i| (group * 16 + i) as u8));
        }
    }
    let alphabet = mtf.len() + 2;
    let tables = bits.take(3)? as usize;
    let selectors = bits.take(15)? as usize;
    if mtf.is_empty() || !(2..=6).contains(&tables) || selectors == 0 {
        return Err(BAD);
    }
    let mut order = [0u8, 1, 2, 3, 4, 5];
    let mut choice = Vec::with_capacity(selectors);
    for _ in 0..selectors {
        let mut n = 0;
        while bits.bit()? {
            n += 1;
            if n >= tables {
                return Err(BAD);
            }
        }
        order[..=n].rotate_right(1);
        choice.push(order[0]);
    }
    let mut codes = Vec::with_capacity(tables);
    for _ in 0..tables {
        let mut lengths = vec![0u8; alphabet];
        let mut len = bits.take(5)?;
        for slot in &mut lengths {
            loop {
                if !(1..=20).contains(&len) {
                    return Err(BAD);
                }
                if !bits.bit()? {
                    break;
                }
                len = if bits.bit()? { len - 1 } else { len + 1 };
            }
            *slot = len as u8;
        }
        codes.push(Codes::new(&lengths)?);
    }

    let mut text: Vec<u32> = Vec::with_capacity(capacity);
    let mut count = [0u32; 256];
    let (mut run, mut weight) = (0usize, 1usize);
    'data: for &table in &choice {
        for _ in 0..50 {
            let symbol = codes[table as usize].next(bits)?;
            if symbol <= 1 {
                run += weight << symbol;
                weight <<= 1;
                if run > capacity {
                    return Err(BAD);
                }
                continue;
            }
            if run != 0 {
                if run > capacity - text.len() {
                    return Err(BAD);
                }
                count[mtf[0] as usize] += run as u32;
                text.resize(text.len() + run, mtf[0] as u32);
                (run, weight) = (0, 1);
            }
            if symbol == alphabet - 1 {
                break 'data;
            }
            mtf[..symbol].rotate_right(1);
            if text.len() == capacity {
                return Err(BAD);
            }
            count[mtf[0] as usize] += 1;
            text.push(mtf[0] as u32);
        }
        bits.check()?;
    }
    if origin >= text.len() {
        return Err(BAD);
    }

    // Inverse Burrows-Wheeler transform: the upper 24 bits link the text.
    let mut sum = 0;
    let mut next = count.map(|n| {
        sum += n;
        sum - n
    });
    for i in 0..text.len() {
        let slot = &mut next[(text[i] & 0xff) as usize];
        text[*slot as usize] |= (i as u32) << 8;
        *slot += 1;
    }
    let mut at = text[origin] >> 8;
    let (mut previous, mut same) = (256u32, 0);
    for _ in 0..text.len() {
        let entry = text[at as usize];
        at = entry >> 8;
        let byte = entry & 0xff;
        let n = if same == 4 {
            same = 0;
            let n = byte as usize;
            if n > limit - out.len() {
                return Err(BAD);
            }
            out.resize(out.len() + n, previous as u8);
            previous = 256;
            continue;
        } else if byte == previous {
            same + 1
        } else {
            1
        };
        same = n;
        previous = byte;
        if out.len() == limit {
            return Err(BAD);
        }
        out.push(byte as u8);
    }
    Ok(())
}
