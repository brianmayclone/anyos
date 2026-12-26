// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Bits and Huffman codes of JPEG scans.

/// Codes of up to this length are found with one look into a table.
const FAST: u32 = 10;

/// The codes of one table, sorted by length as in the file.
#[derive(Clone)]
pub(super) struct HuffTable {
    /// `symbol << 8 | length` for the next bits, 0 for longer codes.
    fast: [u16; 1 << FAST],
    /// `value << 16 | run << 8 | bits` when the code of a coefficient and its
    /// value fit into the next bits together, else 0.
    values: [u32; 1 << FAST],
    /// First 16 bits behind the codes of each length.
    ends: [u32; 17],
    /// Added to a code of each length, this is the place of its symbol.
    places: [i32; 17],
    symbols: [u8; 256],
    pub(super) num_codes: usize,
}

impl HuffTable {
    pub(super) const fn new() -> Self {
        HuffTable {
            fast: [0; 1 << FAST],
            values: [0; 1 << FAST],
            ends: [0; 17],
            places: [0; 17],
            symbols: [0; 256],
            num_codes: 0,
        }
    }

    pub(super) fn build(&mut self, counts: &[u8; 16], symbols: &[u8]) {
        *self = Self::new();
        let mut code = 0u32;
        'lengths: for length in 1..=16u32 {
            self.places[length as usize] = self.num_codes as i32 - code as i32;
            self.ends[length as usize] = code << (16 - length);
            for _ in 0..counts[length as usize - 1] {
                // Damaged tables can hold more codes than fit into the length.
                if self.num_codes >= symbols.len().min(256) || code >= 1 << length {
                    self.ends[length as usize..].fill(code << (16 - length));
                    break 'lengths;
                }
                let symbol = symbols[self.num_codes];
                self.symbols[self.num_codes] = symbol;
                self.num_codes += 1;
                if length <= FAST {
                    let first = (code << (FAST - length)) as usize;
                    self.fast[first..first + (1 << (FAST - length))].fill((symbol as u16) << 8 | length as u16);
                }
                code += 1;
                self.ends[length as usize] = code << (16 - length);
            }
            code <<= 1;
        }
        for (next, value) in self.values.iter_mut().enumerate() {
            let (length, symbol) = (self.fast[next] as u32 & 0xFF, self.fast[next] as u32 >> 8);
            let (run, size) = (symbol >> 4, symbol & 15);
            if length != 0 && size != 0 && length + size <= FAST {
                let bits = (next as u32 >> (FAST - length - size)) & ((1 << size) - 1);
                *value = (extend(bits as i32, size) as u32) << 16 | run << 8 | (length + size);
            }
        }
    }
}

/// The value that `size` bits stand for.
#[inline(always)]
fn extend(bits: i32, size: u32) -> i32 {
    if bits < 1 << (size - 1) { bits + (-1 << size) + 1 } else { bits }
}

/// Reads the bits of a scan and leaves out the stuffed zero bytes.
pub(super) struct BitReader<'a> {
    data: &'a [u8],
    pub(super) pos: usize,
    /// The next bits, the first of them at the top. Zeros follow.
    bits: u64,
    count: u32,
    /// Set at a real marker. Only zeros follow then.
    marker_seen: u8,
}

impl<'a> BitReader<'a> {
    pub(super) fn new(data: &'a [u8], start: usize) -> Self {
        BitReader { data, pos: start, bits: 0, count: 0, marker_seen: 0 }
    }

    /// Have at least 32 bits, enough for a code and its value.
    #[inline(always)]
    fn fill(&mut self) {
        if self.count >= 32 {
            return;
        }
        if let (Some(next), 0) = (self.data.get(self.pos..self.pos + 4), self.marker_seen) {
            let word = u32::from_be_bytes([next[0], next[1], next[2], next[3]]);
            // No byte is 0xFF.
            if (!word).wrapping_sub(0x0101_0101) & word & 0x8080_8080 == 0 {
                self.bits |= (word as u64) << (32 - self.count);
                self.count += 32;
                self.pos += 4;
                return;
            }
        }
        self.fill_bytes();
    }

    #[cold]
    fn fill_bytes(&mut self) {
        while self.count <= 56 {
            let mut byte = 0;
            if self.pos < self.data.len() && self.marker_seen == 0 {
                byte = self.data[self.pos];
                self.pos += 1;
                if byte == 0xFF && self.pos < self.data.len() {
                    match self.data[self.pos] {
                        0 => self.pos += 1,
                        // More padding, look at the second one next.
                        0xFF => {}
                        // A real marker. Whoever reads the file goes on there.
                        marker => {
                            self.pos -= 1;
                            self.marker_seen = marker;
                            byte = 0;
                        }
                    }
                }
            }
            self.bits |= (byte as u64) << (56 - self.count);
            self.count += 8;
        }
    }

    #[inline(always)]
    fn skip(&mut self, bits: u32) {
        self.bits <<= bits;
        self.count -= bits;
    }

    /// Up to 16 bits.
    #[inline(always)]
    pub(super) fn read_bits(&mut self, bits: u32) -> i32 {
        self.fill();
        self.take(bits)
    }

    #[inline(always)]
    fn take(&mut self, bits: u32) -> i32 {
        let value = (self.bits >> 32) as u32 as u64;
        self.skip(bits);
        (value >> (32 - bits)) as i32
    }

    /// The next symbol, `None` for a code that is not in the table. At least
    /// 16 more bits are there afterwards.
    #[inline(always)]
    pub(super) fn symbol(&mut self, table: &HuffTable) -> Option<u32> {
        self.fill();
        let entry = table.fast[(self.bits >> (64 - FAST)) as usize] as u32;
        if entry != 0 {
            self.skip(entry & 0xFF);
            return Some(entry >> 8);
        }
        self.long_symbol(table)
    }

    fn long_symbol(&mut self, table: &HuffTable) -> Option<u32> {
        let next = (self.bits >> 48) as u32;
        let length = (1..=16).find(|&length| next < table.ends[length])?;
        self.skip(length as u32);
        let place = (next >> (16 - length)) as i32 + table.places[length];
        table.symbols.get(place as usize).map(|&symbol| symbol as u32)
    }

    /// The value of `size` bits behind a symbol, at most 16.
    #[inline(always)]
    pub(super) fn value(&mut self, size: u32) -> i32 {
        if size == 0 { 0 } else { let bits = self.take(size); extend(bits, size) }
    }

    /// Code and value of a coefficient at once: the zeros before it, the value
    /// and the bits to skip. `None` when they need more than one look.
    #[inline(always)]
    pub(super) fn peek_value(&mut self, table: &HuffTable) -> Option<(usize, i32, u32)> {
        self.fill();
        let entry = table.values[(self.bits >> (64 - FAST)) as usize];
        (entry != 0).then(|| ((entry >> 8 & 15) as usize, entry as i32 >> 16, entry & 15))
    }

    #[inline(always)]
    pub(super) fn accept(&mut self, bits: u32) {
        self.skip(bits);
    }

    /// Go on behind the next restart marker.
    pub(super) fn restart(&mut self) {
        (self.bits, self.count) = (0, 0);
        let is_restart = |marker: u8| (0xD0..=0xD7).contains(&marker);
        if is_restart(self.marker_seen) {
            self.pos += 2;
        } else {
            while self.pos + 1 < self.data.len() {
                if self.data[self.pos] == 0xFF && is_restart(self.data[self.pos + 1]) {
                    self.pos += 2;
                    break;
                }
                self.pos += 1;
            }
        }
        self.marker_seen = 0;
    }
}
