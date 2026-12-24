// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! TIFF decoder (TIFF 6.0 with the common extensions).
//!
//! Strips and tiles, uncompressed, LZW, Deflate and PackBits; gray, palette,
//! RGB and CMYK with 1 to 16 bits. A file can hold several pictures.

use crate::deflate;
use crate::types::*;
use alloc::{vec, vec::Vec};

const MAX_SIDE: u32 = 16384;
/// A chain of pictures can be damaged and lead back to itself.
const MAX_PAGES: usize = 256;

#[derive(Copy, Clone)]
struct Reader<'a> {
    data: &'a [u8],
    big: bool,
}

/// The place of the values of one tag.
#[derive(Copy, Clone)]
struct Field {
    kind: u16,
    count: usize,
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        match data.get(..4)? {
            [b'I', b'I', 42, 0] => Some(Self { data, big: false }),
            [b'M', b'M', 0, 42] => Some(Self { data, big: true }),
            _ => None,
        }
    }

    fn u16(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at.checked_add(2)?)?;
        let b = [b[0], b[1]];
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } as u32)
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at.checked_add(4)?)?;
        let b = [b[0], b[1], b[2], b[3]];
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }

    /// Where the directory of picture `page` starts.
    fn directory(&self, page: usize) -> Option<usize> {
        let mut at = self.u32(4)? as usize;
        for _ in 0..page {
            at = self.next(at)?;
        }
        (page < MAX_PAGES && at != 0).then_some(at)
    }

    fn next(&self, at: usize) -> Option<usize> {
        let entries = self.u16(at)? as usize;
        Some(self.u32(at + 2 + 12 * entries)? as usize).filter(|&n| n != 0)
    }

    fn field(&self, directory: usize, tag: u32) -> Option<Field> {
        let entries = self.u16(directory)? as usize;
        let at = (0..entries).map(|i| directory + 2 + 12 * i).find(|&at| self.u16(at) == Some(tag))?;
        let kind = self.u16(at + 2)? as u16;
        let count = self.u32(at + 4)? as usize;
        let size = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let bytes = count.checked_mul(size)?;
        let at = if bytes <= 4 { at + 8 } else { self.u32(at + 8)? as usize };
        (at.checked_add(bytes)? <= self.data.len()).then_some(Field { kind, count, at })
    }

    fn value(&self, f: Field, i: usize) -> Option<u32> {
        if i >= f.count {
            return None;
        }
        match f.kind {
            1 | 7 => self.data.get(f.at + i).map(|&b| b as u32),
            3 => self.u16(f.at + 2 * i),
            4 => self.u32(f.at + 4 * i),
            _ => None,
        }
    }

    fn number(&self, directory: usize, tag: u32, otherwise: u32) -> u32 {
        self.field(directory, tag).and_then(|f| self.value(f, 0)).unwrap_or(otherwise)
    }
}

/// How the samples of one picture are stored.
struct Layout {
    width: usize,
    height: usize,
    bits: usize,
    samples: usize,
    colours: usize,
    photometric: u32,
    compression: u32,
    planar: bool,
    predictor: bool,
    /// 0: no alpha, 1: the colours are multiplied with it, 2: they are not.
    alpha: u32,
    orientation: u32,
    /// Size of a strip or tile.
    part: (usize, usize),
    offsets: Field,
    lengths: Field,
}

fn layout(r: &Reader, d: usize) -> Option<Layout> {
    let (width, height) = (r.number(d, 256, 0), r.number(d, 257, 0));
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let samples = r.number(d, 277, 1) as usize;
    let bits = r.number(d, 258, 1) as usize;
    if let Some(f) = r.field(d, 258) {
        if (0..f.count.min(samples)).any(|i| r.value(f, i) != Some(bits as u32)) {
            return None;
        }
    }
    let photometric = r.number(d, 262, 1);
    let colours = match photometric {
        0 | 1 | 3 => 1,
        2 => 3,
        5 => 4,
        _ => return None,
    };
    let compression = r.number(d, 259, 1);
    let predictor = r.number(d, 317, 1);
    let whole_bytes = bits == 8 || bits == 16;
    if samples < colours || samples > 8 || r.number(d, 339, 1) != 1 && whole_float(r, d)
        || !matches!(compression, 1 | 5 | 8 | 32773 | 32946)
        || !(whole_bytes || colours == 1 && samples == 1 && matches!(bits, 1 | 2 | 4))
        || photometric == 3 && bits == 16
        || !(predictor == 1 || predictor == 2 && whole_bytes)
        || r.number(d, 266, 1) != 1
    {
        return None;
    }
    let tiled = r.field(d, 322).is_some();
    let part = if tiled {
        (r.number(d, 322, 0) as usize, r.number(d, 323, 0) as usize)
    } else {
        (width as usize, r.number(d, 278, height).min(height) as usize)
    };
    if part.0 == 0 || part.1 == 0 || part.0 > MAX_SIDE as usize || part.1 > MAX_SIDE as usize {
        return None;
    }
    // A short damaged file must not ask for gigabytes: more than this does not
    // come out of its bytes. Uncompressed files may be cut off.
    let most = r.data.len() as u64 * match compression { 1 => 4, 32773 => 64, 5 => 2600, _ => 1032 } + (1 << 20);
    let bytes = |across: usize, down: usize| (across * samples * bits).div_ceil(8) as u64 * down as u64;
    if bytes(width as usize, height as usize) > most || bytes(part.0, part.1) > most {
        return None;
    }
    let (offsets, lengths) = if tiled { (324, 325) } else { (273, 279) };
    Some(Layout {
        width: width as usize,
        height: height as usize,
        bits,
        samples,
        colours,
        photometric,
        compression,
        planar: r.number(d, 284, 1) == 2 && samples > 1,
        predictor: predictor == 2,
        alpha: if samples > colours { r.number(d, 338, 0).min(3) % 3 } else { 0 },
        orientation: r.number(d, 274, 1),
        part,
        offsets: r.field(d, offsets)?,
        lengths: r.field(d, lengths)?,
    })
}

/// Some writers leave nonsense in the tag of the sample format. Only the
/// known kinds of signed numbers and fractions are refused.
fn whole_float(r: &Reader, d: usize) -> bool {
    matches!(r.number(d, 339, 1), 2 | 3 | 5 | 6)
}

/// How many pictures the file holds.
pub fn pages(data: &[u8]) -> usize {
    let Some(r) = Reader::new(data) else { return 0 };
    let mut at = r.directory(0);
    let mut count = 0;
    while let (Some(d), true) = (at, count < MAX_PAGES) {
        count += 1;
        at = r.next(d);
    }
    count
}

pub fn probe(data: &[u8]) -> Option<ImageInfo> {
    probe_page(data, 0)
}

pub fn probe_page(data: &[u8], page: usize) -> Option<ImageInfo> {
    let r = Reader::new(data)?;
    let l = layout(&r, r.directory(page)?)?;
    Some(ImageInfo { width: l.width as u32, height: l.height as u32, format: FMT_TIFF, scratch_needed: 0 })
}

/// Pixels per inch of a picture, if the file tells.
pub fn resolution(data: &[u8], page: usize) -> Option<u32> {
    let r = Reader::new(data)?;
    let d = r.directory(page)?;
    let f = r.field(d, 282).filter(|f| f.kind == 5 && f.count > 0)?;
    let (over, under) = (r.u32(f.at)? as u64, r.u32(f.at + 4)? as u64);
    let per_unit = |factor: u64, divisor: u64| (over * factor + under * divisor / 2).checked_div(under * divisor);
    let dots = match r.number(d, 296, 2) {
        2 => per_unit(1, 1)?,
        3 => per_unit(254, 100)?,
        _ => return None,
    };
    (1..=10000).contains(&dots).then_some(dots as u32)
}

pub fn decode(data: &[u8], out: &mut [u32], _scratch: &mut [u8]) -> i32 {
    decode_page(data, 0, out)
}

pub fn decode_page(data: &[u8], page: usize, out: &mut [u32]) -> i32 {
    let Some(r) = Reader::new(data) else { return ERR_INVALID_DATA };
    let Some(d) = r.directory(page) else { return ERR_INVALID_DATA };
    let Some(l) = layout(&r, d) else { return ERR_UNSUPPORTED };
    if out.len() < l.width * l.height {
        return ERR_BUFFER_TOO_SMALL;
    }
    let palette = if l.photometric == 3 {
        match r.field(d, 320) {
            Some(f) if f.count >= 3 << l.bits => Some(f),
            _ => return ERR_INVALID_DATA,
        }
    } else {
        None
    };
    match draw(&r, &l, palette, out) {
        Some(()) => {
            turn(&l, out);
            ERR_OK
        }
        None => ERR_INVALID_DATA,
    }
}

/// Unpacks every strip or tile and writes its pixels.
fn draw(r: &Reader, l: &Layout, palette: Option<Field>, out: &mut [u32]) -> Option<()> {
    let planes = if l.planar { l.samples } else { 1 };
    let together = if l.planar { 1 } else { l.samples };
    let row = (l.part.0 * together * l.bits).div_ceil(8);
    let across = l.width.div_ceil(l.part.0);
    let down = l.height.div_ceil(l.part.1);
    let size = row.checked_mul(l.part.1)?;
    if size.checked_mul(planes)? > 1 << 31 {
        return None;
    }
    let mut part = vec![0u8; size * planes];
    let mut table = Vec::new();
    for y in 0..down {
        // The last strip ends with the picture, tiles are always complete.
        let top = y * l.part.1;
        let rows = l.part.1.min(l.height - top);
        for x in 0..across {
            for plane in 0..planes {
                let n = plane * across * down + y * across + x;
                let at = r.value(l.offsets, n)? as usize;
                let packed = r.data.get(at..)?;
                let packed = &packed[..packed.len().min(r.value(l.lengths, n)? as usize)];
                let to = &mut part[plane * size..][..row * rows];
                to.fill(0);
                match l.compression {
                    1 => {
                        let n = to.len().min(packed.len());
                        to[..n].copy_from_slice(&packed[..n]);
                    }
                    5 => unpack_lzw(packed, to, &mut table),
                    32773 => unpack_bits(packed, to),
                    _ => inflate(packed, to)?,
                }
                if l.predictor {
                    to.chunks_exact_mut(row).for_each(|line| add_up(line, l.bits, together, r.big));
                }
            }
            let left = x * l.part.0;
            for v in 0..rows {
                let line = &mut out[(top + v) * l.width + left..][..l.part.0.min(l.width - left)];
                for (h, pixel) in line.iter_mut().enumerate() {
                    let sample = |i: usize| {
                        let (plane, i) = if l.planar { (i, h) } else { (0, h * l.samples + i) };
                        let line = &part[plane * size + v * row..][..row];
                        match l.bits {
                            8 => line[i] as u32,
                            16 => line[2 * i + !r.big as usize] as u32,
                            bits => {
                                let place = i * bits;
                                (line[place / 8] as u32 >> (8 - bits - place % 8)) & ((1 << bits) - 1)
                            }
                        }
                    };
                    *pixel = colour(r, l, palette, sample)?;
                }
            }
        }
    }
    Some(())
}

fn colour(r: &Reader, l: &Layout, palette: Option<Field>, sample: impl Fn(usize) -> u32) -> Option<u32> {
    let mut c = match l.photometric {
        3 => {
            let (f, i) = (palette?, sample(0) as usize);
            let of = |k: usize| r.value(f, (k << l.bits) + i).map(|v| v >> 8);
            [of(0)?, of(1)?, of(2)?]
        }
        2 => [sample(0), sample(1), sample(2)],
        5 => {
            let light = 255 - sample(3);
            [0, 1, 2].map(|i| ((255 - sample(i)) * light + 127) / 255)
        }
        kind => {
            let most = if l.bits < 8 { (1 << l.bits) - 1 } else { 255 };
            let v = sample(0) * 255 / most;
            [if kind == 0 { 255 - v } else { v }; 3]
        }
    };
    let alpha = if l.alpha == 0 { 255 } else { sample(l.colours) };
    if l.alpha == 1 && alpha > 0 {
        c = c.map(|v| ((v * 255 + alpha / 2) / alpha).min(255));
    }
    Some(alpha << 24 | c[0] << 16 | c[1] << 8 | c[2])
}

/// Every sample was stored as the difference to the one before it.
fn add_up(line: &mut [u8], bits: usize, samples: usize, big: bool) {
    if bits == 8 {
        for i in samples..line.len() {
            line[i] = line[i].wrapping_add(line[i - samples]);
        }
        return;
    }
    let read = |b: &[u8]| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) };
    for i in samples..line.len() / 2 {
        let v = read(&line[2 * i..]).wrapping_add(read(&line[2 * (i - samples)..]));
        line[2 * i..2 * i + 2].copy_from_slice(&if big { v.to_be_bytes() } else { v.to_le_bytes() });
    }
}

fn inflate(packed: &[u8], to: &mut [u8]) -> Option<()> {
    let mut window = vec![0u8; 32768];
    // Two bytes of zlib come before the data.
    (deflate::decompress(packed.get(2..)?, to, &mut window) >= 0).then_some(())
}

/// Damaged data leaves the rest of the strip empty.
fn unpack_bits(packed: &[u8], to: &mut [u8]) {
    let (mut at, mut end) = (0, 0);
    while let (Some(&n), true) = (packed.get(at), end < to.len()) {
        at += 1;
        let left = to.len() - end;
        if n < 128 {
            let n = (n as usize + 1).min(left).min(packed.len() - at);
            to[end..end + n].copy_from_slice(&packed[at..at + n]);
            at += n;
            end += n;
        } else if n > 128 {
            let Some(&b) = packed.get(at) else { return };
            let n = (257 - n as usize).min(left);
            to[end..end + n].fill(b);
            at += 1;
            end += n;
        }
    }
}

/// The LZW of TIFF: highest bit first, and codes grow one step early. Every
/// entry of `table` is a text that is already in the output: start and length.
fn unpack_lzw(packed: &[u8], to: &mut [u8], table: &mut Vec<(usize, usize)>) {
    const CLEAR: usize = 256;
    const END: usize = 257;
    const FIRST: usize = 258;
    table.clear();
    let (mut bits, mut have, mut width, mut end) = (0u32, 0, 9, 0);
    let mut before: Option<(usize, usize)> = None;
    let mut bytes = packed.iter();
    while end < to.len() {
        while have < width {
            let Some(&b) = bytes.next() else { return };
            bits = bits << 8 | b as u32;
            have += 8;
        }
        have -= width;
        let code = (bits >> have) as usize & ((1 << width) - 1);
        if code == CLEAR {
            table.clear();
            width = 9;
            before = None;
            continue;
        }
        if code == END {
            return;
        }
        // The new entry is the text before and the first byte of this one,
        // which follow each other in the output.
        if let Some((start, length)) = before {
            if table.len() < 4096 - FIRST {
                table.push((start, length + 1));
            }
        }
        let start = end;
        if code < CLEAR {
            to[end] = code as u8;
            end += 1;
        } else {
            let Some(&(from, length)) = table.get(code - FIRST) else { return };
            // The text can reach into itself.
            for i in 0..length.min(to.len() - end) {
                to[end + i] = to[from + i];
            }
            end += length.min(to.len() - end);
        }
        before = Some((start, end - start));
        width = match table.len() + FIRST + 2 {
            0..=512 => 9,
            513..=1024 => 10,
            1025..=2048 => 11,
            _ => 12,
        };
    }
}

/// Pictures that start at another corner. Those on their side stay as they are.
fn turn(l: &Layout, out: &mut [u32]) {
    let out = &mut out[..l.width * l.height];
    if matches!(l.orientation, 3 | 4) {
        out.reverse();
    }
    if matches!(l.orientation, 2 | 4) {
        out.chunks_exact_mut(l.width).for_each(|line| line.reverse());
    }
}

#[cfg(test)]
mod tests;
