// SPDX-License-Identifier: MIT
//! LZX as in cabinets, one frame of 32 KiB per data block. The same method
//! as `libwxecore/win32/cabinet_lzx.h`.
use alloc::{boxed::Box, vec::Vec};

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    word: u64,
    left: u32,
}
impl Bits<'_> {
    /// Sixteen-bit words, the first bit is the highest one.
    fn fill(&mut self) -> Option<()> {
        let word = self.data.get(self.at..self.at + 2)?;
        self.word = self.word << 16 | u64::from(u16::from_le_bytes([word[0], word[1]]));
        self.at += 2;
        self.left += 16;
        Some(())
    }
    fn take(&mut self, n: u32) -> Option<u32> {
        while self.left < n {
            self.fill()?;
        }
        self.left -= n;
        Some((self.word >> self.left) as u32 & (((1u64 << n) - 1) as u32))
    }
}

/// Canonical code: the codes of one length follow each other.
#[derive(Clone, Default)]
struct Tree {
    first: [u32; 17],
    count: [u32; 17],
    start: [usize; 17],
    order: Vec<u16>,
}
impl Tree {
    fn new(lengths: &[u8], optional: bool) -> Option<Self> {
        let mut t = Self::default();
        for l in lengths {
            *t.count.get_mut(usize::from(*l))? += 1;
        }
        let (mut code, mut index) = (0u32, 0usize);
        for n in 1..=16 {
            code <<= 1;
            if code + t.count[n] > 1 << n {
                return None;
            }
            (t.first[n], t.start[n]) = (code, index);
            code += t.count[n];
            index += t.count[n] as usize;
        }
        if code != 65536 && !(optional && index == 0) {
            return None;
        }
        for n in 1..=16u8 {
            let of_length = lengths.iter().enumerate().filter(|(_, l)| **l == n);
            t.order.extend(of_length.map(|(i, _)| i as u16));
        }
        Some(t)
    }
    fn symbol(&self, bits: &mut Bits) -> Option<usize> {
        let mut code = 0;
        for n in 1..=16 {
            code = code << 1 | bits.take(1)?;
            let offset = code.wrapping_sub(self.first[n]);
            if offset < self.count[n] {
                return Some(self.order[self.start[n] + offset as usize].into());
            }
        }
        None
    }
}

const LENGTHS: usize = 249;
pub(crate) struct Decoder {
    window: usize,
    symbols: usize,
    remaining: usize,
    kind: u32,
    odd: bool,
    recent: [usize; 3],
    intel: i32,
    begun: bool,
    main: Tree,
    length: Tree,
    align: Tree,
    main_lengths: Box<[u8; 256 + 400]>,
    length_lengths: Box<[u8; LENGTHS]>,
}
impl Decoder {
    pub(crate) fn new(bits: u32) -> Option<Self> {
        let slots = match bits {
            15..=19 => bits as usize * 2,
            20 => 42,
            21 => 50,
            _ => return None,
        };
        Some(Self {
            window: 1 << bits,
            symbols: 256 + 8 * slots,
            remaining: 0,
            kind: 0,
            odd: false,
            recent: [1; 3],
            intel: 0,
            begun: false,
            main: Tree::default(),
            length: Tree::default(),
            align: Tree::default(),
            main_lengths: Box::new([0; 656]),
            length_lengths: Box::new([0; LENGTHS]),
        })
    }
    fn header(&mut self, b: &mut Bits) -> Option<()> {
        self.kind = b.take(3)?;
        self.remaining = b.take(24)? as usize;
        if self.remaining == 0 {
            return None;
        }
        match self.kind {
            1 => {}
            2 => {
                let mut lengths = [0; 8];
                for l in &mut lengths {
                    *l = b.take(3)? as u8;
                }
                self.align = Tree::new(&lengths, true)?;
            }
            3 => {
                // A stored block starts at a word, after at least one bit.
                let skip = if b.left % 16 == 0 { 16 } else { b.left % 16 };
                b.take(skip)?;
                b.at -= b.left as usize / 8;
                b.left = 0;
                for r in &mut self.recent {
                    *r = u32::from_le_bytes(b.data.get(b.at..b.at + 4)?.try_into().ok()?) as usize;
                    b.at += 4;
                }
                self.odd = self.remaining & 1 != 0;
                return Some(());
            }
            _ => return None,
        }
        lengths(b, &mut self.main_lengths[..256])?;
        lengths(b, &mut self.main_lengths[256..self.symbols])?;
        self.main = Tree::new(&self.main_lengths[..self.symbols], false)?;
        lengths(b, &mut self.length_lengths[..])?;
        self.length = Tree::new(&self.length_lengths[..], true)?;
        Some(())
    }
    fn distance(&mut self, b: &mut Bits, slot: usize) -> Option<usize> {
        if slot < 3 {
            self.recent.swap(0, slot);
            return Some(self.recent[0]);
        }
        let (extra, base) = if slot >= 36 {
            (17, (slot - 34) << 17)
        } else {
            let extra = slot as u32 / 2 - 1;
            (extra, (2 + (slot & 1)) << extra)
        };
        let low = if self.kind == 2 && extra >= 3 {
            let high = (b.take(extra - 3)? as usize) << 3;
            high + self.align.symbol(b)?
        } else {
            b.take(extra)? as usize
        };
        let distance = (base + low).checked_sub(2)?;
        self.recent = [distance, self.recent[0], self.recent[1]];
        Some(distance)
    }
    pub(crate) fn frame(&mut self, data: &[u8], out: &mut Vec<u8>, bytes: usize) -> Option<()> {
        let mut b = Bits { data, at: 0, word: 0, left: 0 };
        if !core::mem::replace(&mut self.begun, true) && b.take(1)? != 0 {
            let high = b.take(16)?;
            self.intel = i32::try_from(high << 16 | b.take(16)?).ok()?;
        }
        let end = out.len() + bytes;
        while out.len() < end {
            if self.remaining == 0 {
                self.header(&mut b)?;
            }
            let room = self.remaining.min(end - out.len());
            if self.kind == 3 {
                out.extend_from_slice(data.get(b.at..b.at + room)?);
                b.at += room;
                self.remaining -= room;
                if self.remaining == 0 && self.odd {
                    b.at += 1;
                }
                continue;
            }
            let symbol = self.main.symbol(&mut b)?;
            if symbol < 256 {
                out.push(symbol as u8);
                self.remaining -= 1;
                continue;
            }
            let mut n = (symbol & 7) + 2;
            if n == 9 {
                n += self.length.symbol(&mut b)?;
            }
            let distance = self.distance(&mut b, (symbol - 256) / 8)?;
            if n > room || distance == 0 || distance > out.len() || distance > self.window {
                return None;
            }
            self.remaining -= n;
            let from = out.len() - distance;
            for i in from..from + n {
                out.push(out[i]);
            }
        }
        Some(())
    }
    /// Programs were stored with absolute call targets.
    /// `start` is the place of `out` in its folder, a multiple of a frame.
    pub(crate) fn finish(&self, out: &mut [u8], mut start: usize) {
        if self.intel == 0 {
            return;
        }
        for frame in out.chunks_mut(32768) {
            // Only the first 32768 frames have such targets.
            if start >= 1 << 30 {
                return;
            }
            let mut i = 0;
            while i + 10 < frame.len() {
                if frame[i] != 0xe8 {
                    i += 1;
                    continue;
                }
                let at = (start + i) as i32;
                let target = i32::from_le_bytes(frame[i + 1..i + 5].try_into().unwrap());
                if target >= -at && target < self.intel {
                    let relative = if target >= 0 { target - at } else { target + self.intel };
                    frame[i + 1..i + 5].copy_from_slice(&relative.to_le_bytes());
                }
                i += 5;
            }
            start += 32768;
        }
    }
}
/// Code lengths as differences to those of the block before
fn lengths(b: &mut Bits, out: &mut [u8]) -> Option<()> {
    let mut first = [0; 20];
    for l in &mut first {
        *l = b.take(4)? as u8;
    }
    let tree = Tree::new(&first, false)?;
    let mut i = 0;
    while i < out.len() {
        let mut symbol = tree.symbol(b)?;
        let (run, zero) = match symbol {
            17 => (4 + b.take(4)? as usize, true),
            18 => (20 + b.take(5)? as usize, true),
            19 => {
                let run = 4 + b.take(1)? as usize;
                symbol = tree.symbol(b)?;
                if symbol > 16 {
                    return None;
                }
                (run, false)
            }
            _ => (1, false),
        };
        let value = if zero { 0 } else { (usize::from(out[i]) + 17 - symbol) % 17 };
        out.get_mut(i..i + run)?.fill(value as u8);
        i += run;
    }
    Some(())
}
