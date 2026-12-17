// SPDX-License-Identifier: MIT
//! X11 Present for a local, copy-only display. Mesa's software Vulkan WSI
//! registers Present events even when it sends pixels using core PutImage.
//! Handle immediate copies and event selection without exposing DRI3,
//! shared-memory fences, page flips or a hardware refresh clock.
use super::{
    drawable::{Drawables, GraphicsContext, Surface},
    protocol::{error, id, put16, put32, reply, word, PRESENT, RESOURCE_MASK},
};
use alloc::{collections::BTreeMap, vec::Vec};

const CONFIGURE: u16 = 0;
const COMPLETE: u16 = 1;
const IDLE: u16 = 2;

#[derive(Default)]
pub(super) struct Present {
    // Per-connection Present event IDs are independent of core event masks.
    selections: BTreeMap<u32, (u32, u32)>,
    copies: u64,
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
}
