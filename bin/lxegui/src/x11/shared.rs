// SPDX-License-Identifier: MIT
//! DRI3 1.2 and the fences of SYNC 3.1. Clients draw with the graphics card
//! into their own buffers and name them as pixmaps. Only linear 32-bit
//! buffers are offered, so the processor can read them.
use super::{
    drawable::Drawables,
    protocol::{error, id, put16, put32, reply, word, RESOURCE_MASK},
};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};

pub(super) const DRI3: u8 = 158;
pub(super) const SYNC: u8 = 159;
pub(super) const SYNC_EVENT: u8 = 98;
pub(super) const SYNC_ERROR: u8 = 200;
const BAD_FENCE: u8 = SYNC_ERROR + 2;
const LIMIT: usize = 1024;

/// A buffer of the graphics card in our memory, counted in 32-bit words.
pub trait Memory {
    fn size(&self) -> usize;
    /// Wait for the card and make its writes visible. False if it cannot.
    fn access(&self, begin: bool, write: bool) -> bool;
    fn load(&self, at: usize, out: &mut [u32]);
    fn store(&self, at: usize, data: &[u32]);
}

pub trait Fence {
    fn triggered(&self) -> bool;
    fn trigger(&self);
    fn reset(&self);
}

/// Where descriptors come from. Taking one removes it, also when it is unfit.
pub trait Host {
    fn open(&mut self) -> Option<u32>;
    fn memory(&mut self) -> Option<Box<dyn Memory>>;
    fn fence(&mut self) -> Option<Box<dyn Fence>>;
    fn skip(&mut self);
}

/// A fence that only requests can trigger.
struct Plain(core::cell::Cell<bool>);
impl Fence for Plain {
    fn triggered(&self) -> bool { self.0.get() }
    fn trigger(&self) { self.0.set(true) }
    fn reset(&self) { self.0.set(false) }
}

struct Buffer {
    memory: Box<dyn Memory>,
    /// Both in words.
    start: usize,
    stride: usize,
    /// What a pixel without alpha has there.
    opaque: u32,
}

#[derive(Default)]
pub(super) struct Shared {
    buffers: BTreeMap<u32, Buffer>,
    fences: BTreeMap<u32, Box<dyn Fence>>,
    counters: BTreeMap<u32, i64>,
}

fn failure(seq: u16, b: &[u8], code: u8, value: u32) -> Vec<u8> {
    let mut e = error(seq, code, b[0], value);
    put16(&mut e, 8, b[1] as u16);
    e.to_vec()
}

fn value64(b: &[u8], at: usize) -> i64 {
    (id(b, at) as u64 as i64) << 32 | id(b, at + 4) as i64
}

impl Shared {
    pub fn has(&self, pixmap: u32) -> bool {
        self.buffers.contains_key(&pixmap)
    }

    pub fn forget(&mut self, pixmap: u32) {
        self.buffers.remove(&pixmap);
    }

    pub fn fence(&self, xid: u32) -> Option<&dyn Fence> {
        self.fences.get(&xid).map(|f| &**f)
    }

    /// Bring the card's picture into the pixmap for an ordinary request.
    pub fn pull(&self, pixmap: u32, tree: &mut Drawables) {
        let (Some(buffer), Ok(s)) = (self.buffers.get(&pixmap), tree.get_mut(pixmap)) else { return };
        if !buffer.memory.access(true, false) {
            return;
        }
        for (y, row) in s.pixels.chunks_exact_mut(s.w as usize).enumerate() {
            buffer.memory.load(buffer.start + y * buffer.stride, row);
            row.iter_mut().for_each(|p| *p |= buffer.opaque);
        }
        buffer.memory.access(false, false);
    }

    /// Hand what an ordinary request has drawn to the card.
    pub fn push(&self, pixmap: u32, tree: &Drawables) {
        let (Some(buffer), Ok(s)) = (self.buffers.get(&pixmap), tree.get(pixmap)) else { return };
        if !buffer.memory.access(true, true) {
            return;
        }
        for (y, row) in s.pixels.chunks_exact(s.w as usize).enumerate() {
            buffer.memory.store(buffer.start + y * buffer.stride, row);
        }
        buffer.memory.access(false, true);
    }

    /// Straight from the buffer into the window. False if nothing was copied.
    pub fn show(&self, pixmap: u32, win: u32, at: (i32, i32), tree: &mut Drawables) -> bool {
        let (Some(buffer), Ok(source)) = (self.buffers.get(&pixmap), tree.get(pixmap)) else { return false };
        let size = (source.w, source.h);
        if !buffer.memory.access(true, false) {
            return false;
        }
        let done = tree.fill_rows(win, at, size, |x, y, row| {
            buffer.memory.load(buffer.start + y * buffer.stride + x, row);
            row.iter_mut().for_each(|p| *p |= buffer.opaque);
        });
        buffer.memory.access(false, false);
        done.is_ok()
    }

    /// The answer, and a descriptor that belongs to it.
    pub fn dri3(
        &mut self,
        seq: u16,
        b: &[u8],
        base: u32,
        tree: &mut Drawables,
        host: &mut dyn Host,
    ) -> (Vec<u8>, Option<u32>) {
        let fail = |code, value| (failure(seq, b, code, value), None);
        let own = |xid: u32| xid & !RESOURCE_MASK == base;
        match (b[1], b.len()) {
            (0, 12) => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, 1);
                put32(&mut out, 12, 2);
                (out, None)
            }
            (1, 12) => {
                let Some(fd) = host.open() else { return fail(11, 0) };
                let mut out = reply(seq, 0);
                out[1] = 1; // descriptors
                (out, Some(fd))
            }
            (2, 24) | (7, 64) => {
                let many = b[1] == 7;
                let planes = if many { b[12] as usize } else { 1 };
                let (depth, bits) = if many { (b[52], b[53]) } else { (b[22], b[23]) };
                let (stride, start) =
                    if many { (id(b, 20), id(b, 24)) } else { (word(b, 20) as u32, 0) };
                let linear = !many || b[56..64] == [0; 8];
                // One descriptor per plane came along, whatever we think of it.
                let memory = if planes == 0 { None } else { host.memory() };
                (1..planes.min(4)).for_each(|_| host.skip());
                let (pixmap, w, h) = (id(b, 4), word(b, 16), word(b, 18));
                if !own(pixmap) || self.has(pixmap) {
                    return fail(14, pixmap);
                }
                if planes != 1 || bits != 32 || !matches!(depth, 24 | 32) || !linear {
                    return fail(2, depth as u32);
                }
                let Some(memory) = memory else { return fail(2, 0) };
                let end = (h as u64 * stride as u64).checked_add(start as u64);
                if stride % 4 != 0 || start % 4 != 0 || stride < w as u32 * 4
                    || end.is_none_or(|end| end > memory.size() as u64)
                {
                    return fail(2, stride);
                }
                if self.buffers.len() >= LIMIT {
                    return fail(11, pixmap);
                }
                let mut create = [0; 16];
                create[0] = 53;
                create[1] = depth;
                put32(&mut create, 4, pixmap);
                put32(&mut create, 8, id(b, 8));
                put16(&mut create, 12, w);
                put16(&mut create, 14, h);
                if tree.create(&create).is_err() {
                    return fail(if tree.get(pixmap).is_ok() { 14 } else { 11 }, pixmap);
                }
                self.buffers.insert(pixmap, Buffer {
                    memory,
                    start: start as usize / 4,
                    stride: stride as usize / 4,
                    opaque: if depth == 32 { 0 } else { 0xff00_0000 },
                });
                (Vec::new(), None)
            }
            (4, 16) => {
                let fence = host.fence();
                let xid = id(b, 8);
                if !own(xid) || self.fences.contains_key(&xid) {
                    return fail(14, xid);
                }
                let Some(fence) = fence else { return fail(2, 0) };
                if self.fences.len() >= LIMIT {
                    return fail(11, xid);
                }
                if b[12] != 0 {
                    fence.trigger();
                }
                self.fences.insert(xid, fence);
                (Vec::new(), None)
            }
            (6, 12) => {
                // Linear for windows and for the screen, or nothing.
                let count = u32::from(b[9] == 32 && matches!(b[8], 24 | 32));
                let mut out = reply(seq, count as usize * 16);
                put32(&mut out, 8, count);
                put32(&mut out, 12, count);
                (out, None)
            }
            // Pixmaps of this server have no buffer that a card could use.
            (3 | 8, 8) => fail(8, id(b, 4)),
            (5, 12) => fail(8, id(b, 8)),
            (0..=8, _) => fail(16, 0),
            _ => fail(1, 0),
        }
    }

    /// Counters only hold their value. Alarms and waiting for a counter are
    /// refused, there is no system counter that could make use of them.
    pub fn sync(&mut self, seq: u16, b: &[u8], base: u32) -> Vec<u8> {
        let fail = |code, value| failure(seq, b, code, value);
        let own = |xid: u32| xid & !RESOURCE_MASK == base;
        let xid = if b.len() >= 8 { id(b, 4) } else { 0 };
        match (b[1], b.len()) {
            (0, 8) => {
                let mut out = reply(seq, 0);
                out[8] = 3;
                out[9] = 1;
                out
            }
            (1, 4) => reply(seq, 0),
            (2, 16) => {
                if !own(xid) || self.counters.contains_key(&xid) {
                    return fail(14, xid);
                }
                if self.counters.len() >= LIMIT {
                    return fail(11, xid);
                }
                self.counters.insert(xid, value64(b, 8));
                Vec::new()
            }
            (3 | 4, 16) => {
                let Some(counter) = self.counters.get_mut(&xid) else { return fail(SYNC_ERROR, xid) };
                let change = value64(b, 8);
                let new = if b[1] == 3 { Some(change) } else { counter.checked_add(change) };
                let Some(new) = new else { return fail(2, id(b, 8)) };
                *counter = new;
                Vec::new()
            }
            (5, 8) => {
                let Some(&value) = self.counters.get(&xid) else { return fail(SYNC_ERROR, xid) };
                let mut out = reply(seq, 0);
                put32(&mut out, 8, (value >> 32) as u32);
                put32(&mut out, 12, value as u32);
                out
            }
            (6, 8) => match self.counters.remove(&xid) {
                Some(_) => Vec::new(),
                None => fail(SYNC_ERROR, xid),
            },
            (12, 12) => Vec::new(),
            (13, 8) => reply(seq, 0),
            (14, 16) => {
                let xid = id(b, 8);
                if !own(xid) || self.fences.contains_key(&xid) {
                    return fail(14, xid);
                }
                if self.fences.len() >= LIMIT {
                    return fail(11, xid);
                }
                self.fences.insert(xid, Box::new(Plain(core::cell::Cell::new(b[12] != 0))));
                Vec::new()
            }
            (15..=18, 8) => {
                let Some(fence) = self.fences.get(&xid) else { return fail(BAD_FENCE, xid) };
                match b[1] {
                    15 => fence.trigger(),
                    16 if !fence.triggered() => return fail(8, xid),
                    16 => fence.reset(),
                    17 => { self.fences.remove(&xid); }
                    _ => {
                        let mut out = reply(seq, 0);
                        out[8] = u8::from(fence.triggered());
                        return out;
                    }
                }
                Vec::new()
            }
            (19, 8..) => {
                for at in (4..b.len()).step_by(4) {
                    match self.fences.get(&id(b, at)) {
                        None => return fail(BAD_FENCE, id(b, at)),
                        // Would hold back everything else of this client.
                        Some(f) if !f.triggered() => return fail(17, id(b, at)),
                        _ => {}
                    }
                }
                Vec::new()
            }
            (7..=11, _) => fail(17, 0),
            (0..=19, _) => fail(16, 0),
            _ => fail(1, 0),
        }
    }
}
