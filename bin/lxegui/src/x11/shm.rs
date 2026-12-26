// SPDX-License-Identifier: MIT
//! MIT-SHM 1.1: programs hand over whole pictures in shared memory. Shared
//! pixmaps are not offered, and neither are segments as descriptors (1.2).
//!
//! PutImage becomes the core request with its pixels, which are copied out
//! once. After that the program can no longer change what is checked or drawn.
use super::protocol::{error, id, put16, put32, reply, word, RESOURCE_MASK};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};

pub(super) const NAME: &[u8] = b"MIT-SHM";
pub(super) const OPCODE: u8 = 161;
/// The completion of a PutImage, if the program asked for it.
pub(super) const EVENT: u8 = 96;
pub(super) const ERROR: u8 = 210;
pub(super) const PUT: u8 = 3;
pub(super) const GET: u8 = 4;

const BAD_REQUEST: u8 = 1;
const BAD_VALUE: u8 = 2;
const BAD_MATCH: u8 = 8;
const BAD_DRAWABLE: u8 = 9;
const BAD_ACCESS: u8 = 10;
const BAD_ALLOC: u8 = 11;
const BAD_ID: u8 = 14;
const BAD_LENGTH: u8 = 16;
const BAD_IMPLEMENTATION: u8 = 17;
const LIMIT: usize = 256;

type Packet = [u8; 32];

/// Memory of a program, which can change it at any time.
pub trait Segment {
    /// In bytes.
    fn size(&self) -> usize;
    fn read_only(&self) -> bool;
    /// The caller keeps to the size, here and in `write`.
    fn read(&self, at: usize, out: &mut [u8]);
    fn write(&self, at: usize, data: &[u8]);
}

#[derive(Default)]
pub(super) struct Segments(BTreeMap<u32, Box<dyn Segment>>);

pub(super) fn failure(seq: u16, b: &[u8], code: u8, value: u32) -> Packet {
    let mut e = error(seq, code, OPCODE, value);
    put16(&mut e, 8, b[1] as u16);
    e
}

/// Bytes of a row. X11 pads rows of single bits to 32.
fn stride(depth: u8, width: usize) -> usize {
    if depth == 1 { width.div_ceil(32) * 4 } else { width * 4 }
}

fn fits(segment: &dyn Segment, at: u32, bytes: usize) -> bool {
    segment.size().checked_sub(at as usize).is_some_and(|rest| bytes <= rest)
}

impl Segments {
    pub fn get(&self, xid: u32) -> Option<&dyn Segment> {
        self.0.get(&xid).map(|s| &**s)
    }

    /// Everything without a picture. `attach` gets the number of the segment
    /// and whether it is only read. The answer is empty if there is none.
    pub fn request(
        &mut self,
        seq: u16,
        b: &[u8],
        base: u32,
        attach: impl FnOnce(u32, bool) -> Option<Box<dyn Segment>>,
    ) -> Vec<u8> {
        let fail = |code, value| failure(seq, b, code, value).to_vec();
        match (b[1], b.len()) {
            (0, 4) => {
                let mut out = reply(seq, 0);
                put16(&mut out, 8, 1);
                put16(&mut out, 10, 1);
                out[16] = 2; // ZPixmap
                out
            }
            (1, 16) => {
                let xid = id(b, 4);
                if xid & !RESOURCE_MASK != base || self.0.contains_key(&xid) {
                    return fail(BAD_ID, xid);
                }
                if b[12] > 1 {
                    return fail(BAD_VALUE, b[12] as u32);
                }
                if self.0.len() >= LIMIT {
                    return fail(BAD_ALLOC, 0);
                }
                // Programs answer this error by sending pictures as before.
                let Some(segment) = attach(id(b, 8), b[12] == 1) else { return fail(BAD_ACCESS, id(b, 8)) };
                self.0.insert(xid, segment);
                Vec::new()
            }
            (2, 8) => match self.0.remove(&id(b, 4)) {
                Some(_) => Vec::new(),
                None => fail(ERROR, id(b, 4)),
            },
            (5, 28) => fail(BAD_IMPLEMENTATION, 0),
            (0..=2 | 5, _) => fail(BAD_LENGTH, 0),
            _ => fail(BAD_REQUEST, 0),
        }
    }
}

/// Write the core request for a PutImage to `out`. The result is the event
/// that has to follow it. `depth` is that of the drawable, if there is one.
pub(super) fn put(
    seq: u16,
    b: &[u8],
    segment: Option<&dyn Segment>,
    depth: Option<u8>,
    out: &mut Vec<u8>,
) -> Result<Option<Packet>, Packet> {
    let fail = |code, value| Err(failure(seq, b, code, value));
    if b.len() != 40 {
        return fail(BAD_LENGTH, 0);
    }
    let Some(segment) = segment else { return fail(ERROR, id(b, 32)) };
    let Some(depth) = depth else { return fail(BAD_DRAWABLE, id(b, 4)) };
    let (format, event) = (b[29], b[30]);
    if format > 2 || event > 1 {
        return fail(BAD_VALUE, format.max(event) as u32);
    }
    // XYBitmap fits every drawable. Colors only come as whole pixels.
    if b[28] != if format == 0 { 1 } else { depth } || format == 1 && depth != 1 || !matches!(b[28], 1 | 24 | 32) {
        return fail(BAD_MATCH, 0);
    }
    let at = |i| word(b, i) as usize;
    let (total_w, total_h, x, y, w, h) = (at(12), at(14), at(16), at(18), at(20), at(22));
    if x + w > total_w || y + h > total_h {
        return fail(BAD_VALUE, if x + w > total_w { w } else { h } as u32);
    }
    let from = stride(b[28], total_w);
    let offset = id(b, 36);
    if !fits(segment, offset, from * total_h) {
        return fail(BAD_ACCESS, id(b, 32));
    }
    // Bits start in the middle of a word, the core request says where.
    let (skip, pad) = if b[28] == 1 { (x / 32 * 4, x % 32) } else { (x * 4, 0) };
    let row = if w == 0 || h == 0 { 0 } else { stride(b[28], pad + w) };
    let (row, h) = if row == 0 { (0, 0) } else { (row, h) };
    out.resize(24 + row * h, 0);
    out[..24].fill(0);
    out[0] = 72;
    out[1] = if b[28] == 1 && format == 2 { 1 } else { format };
    out[4..12].copy_from_slice(&b[4..12]);
    put16(out, 12, if h == 0 { 0 } else { w as u16 });
    put16(out, 14, h as u16);
    out[16..20].copy_from_slice(&b[24..28]);
    out[20] = pad as u8;
    out[21] = b[28];
    let first = offset as usize + y * from + skip;
    if row == from {
        segment.read(first, &mut out[24..]);
    } else if row != 0 {
        for (i, line) in out[24..].chunks_exact_mut(row).enumerate() {
            segment.read(first + i * from, line);
        }
    }
    if event == 0 {
        return Ok(None);
    }
    let mut done = [0; 32];
    done[0] = EVENT;
    put16(&mut done, 2, seq);
    done[4..8].copy_from_slice(&b[4..8]);
    put16(&mut done, 8, PUT as u16);
    done[10] = OPCODE;
    done[12..16].copy_from_slice(&b[32..36]);
    put32(&mut done, 16, offset);
    Ok(Some(done))
}

/// The core request for a GetImage, after checking the target.
pub(super) fn get(
    seq: u16,
    b: &[u8],
    segment: Option<&dyn Segment>,
    depth: Option<u8>,
) -> Result<[u8; 20], Packet> {
    let fail = |code, value| Err(failure(seq, b, code, value));
    if b.len() != 32 {
        return fail(BAD_LENGTH, 0);
    }
    let Some(segment) = segment else { return fail(ERROR, id(b, 24)) };
    let Some(depth) = depth else { return fail(BAD_DRAWABLE, id(b, 4)) };
    if !matches!(b[20], 1 | 2) {
        return fail(BAD_VALUE, b[20] as u32);
    }
    let bytes = stride(depth, word(b, 12) as usize) * word(b, 14) as usize;
    if segment.read_only() || !fits(segment, id(b, 28), bytes) {
        return fail(BAD_ACCESS, id(b, 24));
    }
    let mut core = [0; 20];
    core[0] = 73;
    core[1] = b[20];
    core[4..20].copy_from_slice(&b[4..20]);
    Ok(core)
}

/// Turn the core answer to `get` into the one for the program. A picture
/// goes to the segment.
pub(super) fn got(b: &[u8], segment: &dyn Segment, answer: &[u8]) -> Packet {
    let mut out: Packet = answer[..32].try_into().unwrap();
    if out[0] != 1 {
        out[10] = OPCODE;
        put16(&mut out, 8, b[1] as u16);
        return out;
    }
    let pixels = &answer[32..];
    if fits(segment, id(b, 28), pixels.len()) {
        segment.write(id(b, 28) as usize, pixels);
    }
    put32(&mut out, 4, 0);
    put32(&mut out, 12, pixels.len() as u32);
    out
}
