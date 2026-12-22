// SPDX-License-Identifier: MIT
//! X11 Present for a local, copy-only display. Mesa's software Vulkan WSI
//! registers Present events even when it sends pixels using core PutImage.
//! Handle immediate copies and event selection for them. Clients on a local
//! socket present buffers of the graphics card: they also get fences and a
//! clock of 60 pictures per second, which paces them.
use super::{
    drawable::{Drawables, GraphicsContext, Surface},
    protocol::{error, id, put16, put32, reply, word, PRESENT, RESOURCE_MASK},
    shared::Shared,
};
use alloc::{collections::BTreeMap, vec::Vec};

const CONFIGURE: u16 = 0;
const COMPLETE: u16 = 1;
const IDLE: u16 = 2;
/// The compositor shows windows at its own pace. This is the one we promise.
const RATE: u64 = 60;
const MAX_WAITING: usize = 1024;

/// A PresentPixmap or PresentNotifyMSC whose time has not come.
struct Waiting {
    request: Vec<u8>,
    target: u64,
}

impl Waiting {
    fn copy(&self) -> bool { self.request[1] == 1 }
    fn window(&self) -> u32 { id(&self.request, 4) }
    fn pixmap(&self) -> u32 { id(&self.request, 8) }
}

fn id64(b: &[u8], at: usize) -> u64 {
    id(b, at) as u64 | (id(b, at + 4) as u64) << 32
}

#[derive(Default)]
pub(super) struct Present {
    // Per-connection Present event IDs are independent of core event masks.
    selections: BTreeMap<u32, (u32, u32)>,
    copies: u64,
    waiting: Vec<Waiting>,
    /// The last time in milliseconds, without its overflows.
    clock: u64,
}

impl Present {
    pub fn retire(&mut self, tree: &Drawables) {
        self.selections
            .retain(|_, (win, _)| tree.surfaces.contains_key(win));
    }

    fn events(&self, seq: u16, win: u32, kind: u16, fill: impl Fn(&mut [u8])) -> Vec<u8> {
        let mut out = Vec::new();
        for (&eid, &(window, mask)) in &self.selections {
            if window != win || mask & (1 << kind) == 0 {
                continue;
            }
            let mut packet = reply(seq, if kind == IDLE { 0 } else { 8 });
            packet[0] = 35; // GenericEvent (XGE)
            packet[1] = PRESENT;
            put16(&mut packet, 8, kind);
            put32(&mut packet, 12, eid);
            put32(&mut packet, 16, window);
            fill(&mut packet);
            out.extend_from_slice(&packet);
        }
        out
    }

    pub fn configure(&self, seq: u16, win: u32, surface: &Surface) -> Vec<u8> {
        self.events(seq, win, CONFIGURE, |e| {
            put16(e, 20, surface.x as u16);
            put16(e, 22, surface.y as u16);
            put16(e, 24, surface.w);
            put16(e, 26, surface.h);
            put16(e, 32, surface.w);
            put16(e, 34, surface.h);
        })
    }

    /// Return the response/event stream and whether a drawable changed.
    pub fn request(
        &mut self,
        seq: u16,
        b: &[u8],
        base: u32,
        tree: &mut Drawables,
        ust: u64,
    ) -> (Vec<u8>, bool) {
        let fail = |code, value| {
            let mut e = error(seq, code, PRESENT, value);
            put16(&mut e, 8, b[1] as u16);
            (e.to_vec(), false)
        };
        match (b[1], b.len()) {
            (0, 12) => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, 1); // Present 1.0
                return (out, false);
            }
            (4, 8) => return (reply(seq, 0), false), // No optional capabilities.
            (3, 16) => {
                let (eid, win, mask) = (id(b, 4), id(b, 8), id(b, 12));
                if !tree.get(win).is_ok_and(|s| s.parent != 0) {
                    return fail(3, win); // BadWindow
                }
                if mask & !7 != 0 {
                    return fail(2, mask);
                }
                if eid & !RESOURCE_MASK != base
                    || tree.surfaces.contains_key(&eid)
                    || self.selections.get(&eid).is_some_and(|&(w, _)| w != win)
                {
                    return fail(14, eid);
                }
                if mask == 0 {
                    self.selections.remove(&eid);
                } else if self.selections.len() >= 256 && !self.selections.contains_key(&eid) {
                    return fail(11, eid);
                } else {
                    self.selections.insert(eid, (win, mask));
                }
                return (Vec::new(), false);
            }
            (1, 72) | (2, 40) => {}
            (0..=4, _) => return fail(16, 0),
            _ => return fail(1, 0),
        }

        let win = id(b, 4);
        let Ok(dest) = tree.get(win) else {
            return fail(3, win);
        };
        if dest.parent == 0 {
            return fail(3, win);
        }
        // Only immediate requests are supported. Refuse scheduled presents,
        // region handles, CRTCs and fences instead of completing them early.
        if b[b.len() - 24..].iter().any(|&v| v != 0) {
            return fail(8, win);
        }
        let copy = b[1] == 1;
        let serial = id(b, if copy { 12 } else { 8 });
        if copy {
            let pixmap = id(b, 8);
            let Ok(source) = tree.get(pixmap) else {
                return fail(4, pixmap);
            };
            if source.parent != 0 {
                return fail(4, pixmap);
            }
            if source.depth != dest.depth
                || [16, 20, 28, 32, 36].iter().any(|&i| id(b, i) != 0)
                || id(b, 40) & !2 != 0
            {
                return fail(8, pixmap);
            }
            // Reuse core CopyArea clipping and source lifetime rules.
            let mut area = [0; 28];
            put32(&mut area, 4, pixmap);
            put32(&mut area, 8, win);
            put16(&mut area, 20, word(b, 24));
            put16(&mut area, 22, word(b, 26));
            put16(&mut area, 24, source.w);
            put16(&mut area, 26, source.h);
            if tree.copy_area(&area, &GraphicsContext::default()).is_err() {
                return fail(8, pixmap);
            }
            self.copies = self.copies.wrapping_add(1);
        }
        let mut out = self.events(seq, win, COMPLETE, |e| {
            e[10] = u8::from(!copy); // Pixmap or NotifyMSC
            put32(e, 20, serial);
            e[24..32].copy_from_slice(&ust.to_le_bytes());
            e[32..40].copy_from_slice(&self.copies.to_le_bytes());
        });
        if copy {
            out.extend(self.events(seq, win, IDLE, |e| {
                put32(e, 20, serial);
                put32(e, 24, id(b, 8));
            }));
        }
        (out, copy)
    }

    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Microseconds and the number of the current picture.
    fn now(&mut self, ms: u32) -> (u64, u64) {
        let passed = ms.wrapping_sub(self.clock as u32);
        self.clock += passed as u64;
        (self.clock * 1000, self.clock * RATE / 1000)
    }

    /// The same as request() for clients that share buffers of a card.
    pub fn local(
        &mut self,
        seq: u16,
        b: &[u8],
        base: u32,
        tree: &mut Drawables,
        shared: &Shared,
        ms: u32,
    ) -> (Vec<u8>, bool) {
        let fail = |code, value| {
            let mut e = error(seq, code, PRESENT, value);
            put16(&mut e, 8, b[1] as u16);
            (e.to_vec(), false)
        };
        let copy = b[1] == 1;
        match (b[1], b.len()) {
            (0, 12) => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, 1);
                put32(&mut out, 12, 2);
                return (out, false);
            }
            (4, 8) => {
                let mut out = reply(seq, 0);
                put32(&mut out, 8, 2); // PresentCapabilityFence
                return (out, false);
            }
            (1, 72) | (2, 40) => {}
            _ => return self.request(seq, b, base, tree, 0),
        }
        let win = id(b, 4);
        let depth = match tree.get(win) {
            Ok(s) if s.parent != 0 => s.depth,
            _ => return fail(3, win),
        };
        if copy {
            let pixmap = id(b, 8);
            match tree.get(pixmap) {
                Ok(s) if s.parent != 0 => return fail(4, pixmap),
                Ok(s) if s.depth != depth => return fail(8, pixmap),
                Ok(_) => {}
                Err(_) => return fail(4, pixmap),
            }
            for at in [32, 36] {
                let fence = id(b, at);
                if fence != 0 && shared.fence(fence).is_none() {
                    return fail(super::shared::SYNC_ERROR + 2, fence);
                }
            }
            if id(b, 40) & !15 != 0 {
                return fail(2, id(b, 40));
            }
        }
        if self.waiting.len() >= MAX_WAITING {
            return fail(11, win);
        }
        let (_, msc) = self.now(ms);
        let times = b.len() - 24;
        let (mut target, divisor, remainder) =
            (id64(b, times), id64(b, times + 8), id64(b, times + 16));
        if divisor != 0 && remainder >= divisor {
            return fail(2, remainder as u32);
        }
        if target <= msc {
            target = msc;
            if divisor != 0 {
                target += (remainder + divisor - msc % divisor) % divisor;
            }
        }
        // Behind everything with the same time.
        let at = self.waiting.iter().rposition(|w| w.target <= target).map_or(0, |i| i + 1);
        self.waiting.insert(at, Waiting { request: b.to_vec(), target });
        self.due(seq, tree, shared, ms)
    }

    /// Do what has become due. Returns events and whether a window changed.
    pub fn due(&mut self, seq: u16, tree: &mut Drawables, shared: &Shared, ms: u32) -> (Vec<u8>, bool) {
        let mut out = (Vec::new(), false);
        if self.waiting.is_empty() {
            return out;
        }
        let (_, msc) = self.now(ms);
        // Whoever waits for a fence holds back later pictures of its window.
        let mut held = Vec::new();
        let mut i = 0;
        while i < self.waiting.len() {
            let w = &self.waiting[i];
            let win = w.window();
            let blocked = tree.surfaces.contains_key(&win) && (w.target > msc || held.contains(&win)
                || (w.copy() && shared.fence(id(&w.request, 32)).is_some_and(|f| !f.triggered())));
            if blocked {
                held.push(win);
                i += 1;
            } else {
                let w = self.waiting.remove(i);
                self.finish(seq, &w, tree, shared, ms, &mut out);
            }
        }
        out
    }

    /// The pixmap is about to go, so its pictures cannot wait any longer.
    pub fn release(&mut self, seq: u16, pixmap: u32, tree: &mut Drawables, shared: &Shared, ms: u32) -> (Vec<u8>, bool) {
        let mut out = (Vec::new(), false);
        while let Some(i) = self.waiting.iter().position(|w| w.copy() && w.pixmap() == pixmap) {
            let w = self.waiting.remove(i);
            self.finish(seq, &w, tree, shared, ms, &mut out);
        }
        out
    }

    fn finish(&mut self, seq: u16, w: &Waiting, tree: &mut Drawables, shared: &Shared, ms: u32, out: &mut (Vec<u8>, bool)) {
        let (b, win, copy) = (&w.request, w.window(), w.copy());
        let mut mode = 0; // copied
        if copy {
            let pixmap = w.pixmap();
            let at = (word(b, 24) as i16 as i32, word(b, 26) as i16 as i32);
            let shown = if shared.has(pixmap) {
                shared.show(pixmap, win, at, tree)
            } else {
                let source = tree.surfaces.get(&pixmap).filter(|_| tree.surfaces.contains_key(&win));
                source.map(|s| (s.w, s.h)).is_some_and(|(width, height)| {
                    let mut area = [0; 28];
                    put32(&mut area, 4, pixmap);
                    put32(&mut area, 8, win);
                    area[20..24].copy_from_slice(&b[24..28]);
                    put16(&mut area, 24, width);
                    put16(&mut area, 26, height);
                    tree.copy_area(&area, &GraphicsContext::default()).is_ok()
                })
            };
            out.1 |= shown;
            if !shown {
                mode = 2; // skipped
            }
        }
        let (ust, msc) = self.now(ms);
        let serial = id(b, if copy { 12 } else { 8 });
        out.0.extend(self.events(seq, win, COMPLETE, |e| {
            e[10] = u8::from(!copy);
            e[11] = mode;
            put32(e, 20, serial);
            e[24..32].copy_from_slice(&ust.to_le_bytes());
            e[32..40].copy_from_slice(&msc.to_le_bytes());
        }));
        if copy {
            let fence = id(b, 36);
            if let Some(fence) = shared.fence(fence) {
                fence.trigger();
            }
            out.0.extend(self.events(seq, win, IDLE, |e| {
                put32(e, 20, serial);
                put32(e, 24, w.pixmap());
                put32(e, 28, fence);
            }));
        }
    }
}
