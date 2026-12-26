// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! DEFLATE decompressor (RFC 1951).
//!
//! The next bits lead through a table to a symbol with everything about it.
//! Copies come from the output itself, there is no separate window.

/// Longest codes that one look into a table finds.
const FAST: u32 = 11;
const FAST_MASK: u64 = (1 << FAST) - 1;

/// What a symbol means, in the upper half of an entry the byte, the shortest
/// length or the shortest distance. Below: `bits of the code` and, from bit 8,
/// the extra bits. 0 is no symbol.
type Entry = u32;
const LITERAL: Entry = 1 << 15;
const END: Entry = 1 << 14;
/// The code is longer than the table.
const LONG: Entry = 1 << 13;

struct Table {
    fast: [Entry; 1 << FAST],
    counts: [u16; 16],
    /// Entries without the bits of the code, in the order of the codes.
    sorted: [Entry; 320],
}

impl Table {
    const fn new() -> Self {
        Table { fast: [0; 1 << FAST], counts: [0; 16], sorted: [0; 320] }
    }

    /// `meaning` gives the entry of a symbol. `None` if there are more codes
    /// than possible.
    fn build(&mut self, lengths: &[u8], meaning: impl Fn(usize) -> Entry) -> Option<()> {
        self.fast.fill(0);
        self.counts = [0; 16];
        for &length in lengths {
            self.counts[length as usize & 15] += 1;
        }
        self.counts[0] = 0;
        let (mut code, mut total) = (0u32, 0);
        let (mut codes, mut places) = ([0u32; 16], [0u16; 16]);
        for length in 1..16 {
            code = (code + self.counts[length - 1] as u32) << 1;
            if code + self.counts[length] as u32 > 1 << length {
                return None;
            }
            (codes[length], places[length]) = (code, total);
            total += self.counts[length];
        }
        for (symbol, &length) in lengths.iter().enumerate().filter(|(_, &length)| length != 0) {
            let length = length as u32 & 15;
            let entry = meaning(symbol);
            self.sorted[places[length as usize] as usize] = entry;
            places[length as usize] += 1;
            let code = codes[length as usize].reverse_bits() >> (32 - length);
            codes[length as usize] += 1;
            if length <= FAST {
                self.fast[code as usize..].iter_mut().step_by(1 << length).for_each(|to| *to = entry | length);
            } else {
                self.fast[(code as u64 & FAST_MASK) as usize] = LONG;
            }
        }
        Some(())
    }

    /// The entry for the next bits, 0 if they are no code.
    #[inline(always)]
    fn look(&self, bits: u64) -> Entry {
        let entry = self.fast[(bits & FAST_MASK) as usize];
        if entry == LONG { self.look_long(bits) } else { entry }
    }

    #[cold]
    fn look_long(&self, bits: u64) -> Entry {
        let (mut code, mut first, mut place) = (0u32, 0u32, 0u32);
        for length in 1..16 {
            code = code << 1 | (bits >> (length - 1)) as u32 & 1;
            let count = self.counts[length as usize] as u32;
            if code < first + count {
                return self.sorted[(place + code - first) as usize] | length;
            }
            place += count;
            first = (first + count) << 1;
        }
        0
    }
}

struct BitStream<'a> {
    data: &'a [u8],
    pos: usize,
    /// The next bits, the first of them at the bottom.
    bits: u64,
    count: u32,
    /// Zero bits behind the end of the data that are in `bits`.
    missing: u32,
}

impl BitStream<'_> {
    /// Have at least 56 bits.
    #[inline(always)]
    fn fill(&mut self) {
        if let Some(next) = self.data.get(self.pos..self.pos + 8) {
            let next = u64::from_le_bytes([next[0], next[1], next[2], next[3], next[4], next[5], next[6], next[7]]);
            self.bits |= next << self.count;
            self.pos += (63 - self.count as usize) >> 3;
            self.count |= 56;
        } else {
            self.fill_bytes();
        }
    }

    #[cold]
    fn fill_bytes(&mut self) {
        while self.count <= 56 {
            match self.data.get(self.pos) {
                Some(&byte) => {
                    self.bits |= (byte as u64) << self.count;
                    self.pos += 1;
                }
                None => self.missing += 8,
            }
            self.count += 8;
        }
    }

    #[inline(always)]
    fn skip(&mut self, bits: u32) {
        self.bits >>= bits;
        self.count -= bits;
    }

    /// Take up to 16 bits, there must be as many.
    #[inline(always)]
    fn take(&mut self, bits: u32) -> usize {
        let value = self.bits & ((1 << bits) - 1);
        self.skip(bits);
        value as usize
    }

    /// Bits were used that are not in the data.
    fn is_over(&self) -> bool {
        self.missing > self.count
    }

    /// Whole bytes that follow the current one.
    fn rest(&self) -> &[u8] {
        let ahead = (self.count.saturating_sub(self.missing) / 8) as usize;
        &self.data[self.pos - ahead..]
    }
}

static LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13,
    15, 17, 19, 23, 27, 31, 35, 43, 51, 59,
    67, 83, 99, 115, 131, 163, 195, 227, 258,
];

static LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1,
    1, 1, 2, 2, 2, 2, 3, 3, 3, 3,
    4, 4, 4, 4, 5, 5, 5, 5, 0,
];

static DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25,
    33, 49, 65, 97, 129, 193, 257, 385, 513, 769,
    1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];

static DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3,
    4, 4, 5, 5, 6, 6, 7, 7, 8, 8,
    9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];

static CL_ORDER: [u8; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn literal_or_length(symbol: usize) -> Entry {
    match symbol {
        0..=255 => (symbol as u32) << 16 | LITERAL,
        256 => END,
        _ => range(&LEN_BASE, &LEN_EXTRA, symbol - 257),
    }
}

fn range(base: &[u16], extra: &[u8], place: usize) -> Entry {
    base.get(place).zip(extra.get(place)).map_or(0, |(&base, &extra)| (base as u32) << 16 | (extra as u32) << 8)
}

/// Decompress DEFLATE data without the header of zlib.
///
/// Returns the number of bytes written to `output`, or a negative error.
pub fn decompress(input: &[u8], output: &mut [u8]) -> i32 {
    unpack(input, output).map_or(-1, |end| end as i32)
}

fn unpack(input: &[u8], output: &mut [u8]) -> Option<usize> {
    let mut from = BitStream { data: input, pos: 0, bits: 0, count: 0, missing: 0 };
    let (mut codes, mut distances) = (Table::new(), Table::new());
    let mut end = 0;
    loop {
        from.fill();
        let is_last = from.take(1) == 1;
        match from.take(2) {
            0 => {
                let bits = from.count % 8;
                from.skip(bits);
                let rest = from.rest();
                let length = u16::from_le_bytes([*rest.first()?, *rest.get(1)?]) as usize;
                output.get_mut(end..end + length)?.copy_from_slice(rest.get(4..4 + length)?);
                end += length;
                let pos = input.len() - rest.len() + 4 + length;
                from = BitStream { data: input, pos, bits: 0, count: 0, missing: 0 };
            }
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                codes.build(&lengths, literal_or_length)?;
                distances.build(&[5; 32], |symbol| range(&DIST_BASE, &DIST_EXTRA, symbol))?;
                block(&mut from, &codes, &distances, output, &mut end)?;
            }
            2 => {
                let literals = from.take(5) + 257;
                let total = literals + from.take(5) + 1;
                let mut lengths = [0; 19];
                for &place in &CL_ORDER[..from.take(4) + 4] {
                    from.fill();
                    lengths[place as usize] = from.take(3) as u8;
                }
                codes.build(&lengths, |symbol| (symbol as u32) << 16)?;
                let mut lengths = [0; 320];
                let mut at = 0;
                while at < total {
                    from.fill();
                    let entry = codes.look(from.bits);
                    from.skip(entry & 15);
                    let (value, count) = match entry >> 16 {
                        _ if entry == 0 => return None,
                        length @ 0..=15 => (length as u8, 1),
                        16 => (lengths[at.checked_sub(1)?], from.take(2) + 3),
                        17 => (0, from.take(3) + 3),
                        _ => (0, from.take(7) + 11),
                    };
                    lengths[at..(at + count).min(total)].fill(value);
                    at += count;
                }
                codes.build(&lengths[..literals], literal_or_length)?;
                distances.build(&lengths[literals..total], |symbol| range(&DIST_BASE, &DIST_EXTRA, symbol))?;
                block(&mut from, &codes, &distances, output, &mut end)?;
            }
            _ => return None,
        }
        if from.is_over() {
            return None;
        }
        if is_last {
            return Some(end);
        }
    }
}

/// The contents of a block with Huffman codes.
fn block(from: &mut BitStream, codes: &Table, distances: &Table, output: &mut [u8], end: &mut usize) -> Option<()> {
    let mut at = *end;
    loop {
        from.fill();
        let mut entry = codes.look(from.bits);
        // Two literals and all of a copy need no more than 56 bits together,
        // unless the codes are long.
        if entry & LITERAL != 0 {
            from.skip(entry & 15);
            *output.get_mut(at)? = (entry >> 16) as u8;
            at += 1;
            entry = codes.look(from.bits);
            if entry & LITERAL != 0 {
                from.skip(entry & 15);
                *output.get_mut(at)? = (entry >> 16) as u8;
                at += 1;
                continue;
            }
            from.fill();
        }
        from.skip(entry & 15);
        if entry & END != 0 {
            *end = at;
            return Some(());
        }
        if entry >> 16 == 0 {
            return None;
        }
        let length = (entry >> 16) as usize + from.take(entry >> 8 & 15);
        let entry = distances.look(from.bits);
        from.skip(entry & 15);
        let distance = (entry >> 16) as usize + from.take(entry >> 8 & 15);
        // Data without an end would go on with zeros.
        if distance == 0 || distance > at || from.is_over() {
            return None;
        }
        copy(output, at, distance, length)?;
        at += length;
    }
}

/// Repeat `length` bytes from `distance` bytes before `at`.
#[inline(always)]
fn copy(output: &mut [u8], at: usize, distance: usize, length: usize) -> Option<()> {
    let begin = at - distance;
    if distance >= 16 && at + length + 16 <= output.len() {
        let mut done = 0;
        while done < length {
            // SAFETY: both parts end before `at + length + 16` and the first
            // one before the second starts.
            unsafe {
                let to = output.as_mut_ptr();
                core::ptr::copy_nonoverlapping(to.add(begin + done), to.add(at + done), 16);
            }
            done += 16;
        }
        return Some(());
    }
    let part = output.get_mut(begin..at + length)?;
    if distance == 1 {
        let value = part[0];
        part[1..].fill(value);
    } else {
        for i in distance..part.len() {
            part[i] = part[i - distance];
        }
    }
    Some(())
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn blocks_of_all_kinds() {
        // "abc" stored, then nothing behind it.
        let mut out = [0; 16];
        assert_eq!(decompress(&[1, 3, 0, 0xFC, 0xFF, b'a', b'b', b'c'], &mut out), 3);
        assert_eq!(&out[..3], b"abc");
        // Python: zlib.compress(b"a" * 10 + b"b" * 5)[2:-4]
        assert_eq!(decompress(&[0x4B, 0x4C, 0x84, 0x81, 0x24, 0x10, 0, 0], &mut out), 15);
        assert_eq!(&out[..15], b"aaaaaaaaaabbbbb");
    }

    #[test]
    fn damaged_data_ends_with_an_error() {
        let mut out = [0; 64];
        assert_eq!(decompress(&[], &mut out), -1);
        assert_eq!(decompress(&[1, 3, 0, 0xFC, 0xFF, b'a'], &mut out), -1);
        let mut seed = 9u32;
        for _ in 0..50_000 {
            let data: [u8; 40] = core::array::from_fn(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 16) as u8 });
            assert!(decompress(&data, &mut out) <= 64);
        }
    }
}
