// SPDX-License-Identifier: MIT
//! RandR 1.3 discovery for the single, compositor-managed LXE root.
//! Report the active virtual mode. Changes to physical outputs belong to
//! the anyOS display settings, outside the private X server.
use super::{error, id, put16, put32, reply, screen_mm, word, ROOT};
use alloc::{collections::BTreeMap, format, vec::Vec};

pub(crate) const OPCODE: u8 = 154;
pub(crate) const EVENT: u8 = 94;
pub(crate) const ERROR: u8 = 184;
const CRTC: u32 = 0x41;
const OUTPUT: u32 = 0x42;
const MODE: u32 = 0x43;
const NAME: &[u8] = b"anyOS-0";
const NORMAL: u16 = 1; // RR_Rotate_0

#[derive(Default)]
pub(crate) struct Randr {
    size: [u16; 4],
    mhz: u32,
    changed: u32,
    selected: BTreeMap<u32, u16>,
}

impl Randr {
    pub(crate) fn retire(&mut self, valid: impl Fn(u32) -> bool) {
        self.selected.retain(|win, _| valid(*win));
    }

    fn dimensions(&self, out: &mut [u8]) {
        for (i, v) in self.size.iter().enumerate() {
            put16(out, i * 2, *v);
        }
    }

    pub(crate) fn configure(
        &mut self,
        seq: u16,
        now: u32,
        screen: (u32, u32),
        dpi: u32,
        mhz: u32,
    ) -> Vec<u8> {
        let (w, h) = screen;
        let size = [w, h, screen_mm(w, dpi.max(1)), screen_mm(h, dpi.max(1))]
            .map(|n| n.clamp(1, u16::MAX as u32) as u16);
        if self.size == size && self.mhz == mhz {
            return Vec::new();
        }
        self.size = size;
        self.mhz = mhz;
        self.changed = now;
        let mut events = Vec::new();
        for (&window, &mask) in &self.selected {
            let event = |kind, detail| {
                let mut e = [0u8; 32];
                e[0] = kind;
                e[1] = detail;
                put16(&mut e, 2, seq);
                put32(&mut e, 4, now);
                e
            };
            if mask & 1 != 0 {
                let mut e = event(EVENT, NORMAL as u8);
                put32(&mut e, 8, now);
                put32(&mut e, 12, ROOT);
                put32(&mut e, 16, window);
                self.dimensions(&mut e[24..]);
                events.extend_from_slice(&e);
            }
            if mask & 2 != 0 {
                let mut e = event(EVENT + 1, 0);
                put32(&mut e, 8, window);
                put32(&mut e, 12, CRTC);
                put32(&mut e, 16, MODE);
                put16(&mut e, 20, NORMAL);
                put16(&mut e, 28, size[0]);
                put16(&mut e, 30, size[1]);
                events.extend_from_slice(&e);
            }
            if mask & 4 != 0 {
                let mut e = event(EVENT + 1, 1);
                put32(&mut e, 8, now);
                put32(&mut e, 12, window);
                put32(&mut e, 16, OUTPUT);
                put32(&mut e, 20, CRTC);
                put32(&mut e, 24, MODE);
                put16(&mut e, 28, NORMAL);
                events.extend_from_slice(&e);
            }
        }
        events
    }

    fn resources(&self, seq: u16) -> Vec<u8> {
        let [w, h, ..] = self.size;
        let mode = format!("{w}x{h}");
        let mut out = reply(seq, 40 + mode.len());
        put32(&mut out, 8, self.changed);
        put32(&mut out, 12, self.changed);
        for i in [16, 18, 20] {
            put16(&mut out, i, 1);
        }
        put16(&mut out, 22, mode.len() as u16);
        put32(&mut out, 32, CRTC);
        put32(&mut out, 36, OUTPUT);
        put32(&mut out, 40, MODE);
        put16(&mut out, 44, w);
        put16(&mut out, 46, h);
        // The virtual output has no blanking intervals. An unknown refresh
        // remains zero rather than claiming a hardware scan frequency.
        let dot_clock = (u64::from(w) * u64::from(h) * u64::from(self.mhz)) / 1000;
        put32(&mut out, 48, dot_clock.min(u32::MAX as u64) as u32);
        for i in [52, 54, 56] {
            put16(&mut out, i, w);
        }
        for i in [60, 62, 64] {
            put16(&mut out, i, h);
        }
        put16(&mut out, 66, mode.len() as u16);
        out[72..72 + mode.len()].copy_from_slice(mode.as_bytes());
        out
    }

    pub(crate) fn request(&mut self, seq: u16, b: &[u8], valid_window: bool) -> Vec<u8> {
        let op = b.get(1).copied().unwrap_or(0);
        let fail = |code, value| {
            let mut out = error(seq, code, OPCODE, value);
            put16(&mut out, 8, op as u16);
            out.to_vec()
        };
        let len = match op {
            0 | 4 | 9 | 11 | 20 => 12,
            5 | 6 | 8 | 10 | 22 | 23 | 25 | 27 | 28 | 31 => 8,
            15 => 28,
            2 | 7 | 12..=14 | 16..=19 | 21 | 24 | 26 | 29 | 30 => return fail(10, 0),
            _ => return fail(1, 0),
        };
        if b.len() != len {
            return fail(16, 0);
        }
        let xid = id(b, 4);
        match op {
            4..=6 | 8 | 25 | 31 if !valid_window => return fail(3, xid),
            9..=11 | 15 if xid != OUTPUT => return fail(ERROR, xid),
            20 | 22 | 23 | 27 | 28 if xid != CRTC => return fail(ERROR + 1, xid),
            _ => {}
        }
        let [w, h, mm_w, mm_h] = self.size;
        let mut out = reply(
            seq,
            match op {
                5 => 12,
                9 => 12 + NAME.len(),
                20 => 8,
                27 => 64,
                28 => 4,
                8 | 25 => return self.resources(seq),
                _ => 0,
            },
        );
        match op {
            0 => {
                put32(&mut out, 8, 1);
                put32(&mut out, 12, 3);
            }
            4 => {
                let mask = word(b, 8);
                if mask & !15 != 0 {
                    return fail(2, mask as u32);
                }
                if mask == 0 {
                    self.selected.remove(&xid);
                } else {
                    self.selected.insert(xid, mask);
                }
                return Vec::new();
            }
            5 => {
                out[1] = NORMAL as u8;
                put32(&mut out, 8, ROOT);
                put32(&mut out, 12, self.changed);
                put32(&mut out, 16, self.changed);
                put16(&mut out, 20, 1);
                put16(&mut out, 24, NORMAL);
                let hz = (u64::from(self.mhz) + 500) / 1000;
                put16(&mut out, 26, hz as u16);
                put16(&mut out, 28, if hz == 0 { 1 } else { 2 });
                self.dimensions(&mut out[32..]);
                put16(&mut out, 40, u16::from(hz != 0));
                put16(&mut out, 42, hz as u16);
            }
            6 => {
                for (i, n) in [w, h, w, h].iter().enumerate() {
                    put16(&mut out, 8 + i * 2, *n);
                }
            }
            9 => {
                put32(&mut out, 8, self.changed);
                put32(&mut out, 12, CRTC);
                put32(&mut out, 16, mm_w as u32);
                put32(&mut out, 20, mm_h as u32);
                for i in [26, 28, 30] {
                    put16(&mut out, i, 1);
                }
                put16(&mut out, 34, NAME.len() as u16);
                put32(&mut out, 36, CRTC);
                put32(&mut out, 40, MODE);
                out[44..44 + NAME.len()].copy_from_slice(NAME);
            }
            10 | 15 => {} // Neither EDID nor physical connector properties.
            11 => return fail(5, id(b, 8)),
            20 => {
                put32(&mut out, 8, self.changed);
                put16(&mut out, 16, w);
                put16(&mut out, 18, h);
                put32(&mut out, 20, MODE);
                for i in [24, 26] {
                    put16(&mut out, i, NORMAL);
                }
                for i in [28, 30] {
                    put16(&mut out, i, 1);
                }
                put32(&mut out, 32, OUTPUT);
                put32(&mut out, 36, OUTPUT);
            }
            22 | 23 => {} // No gamma lookup table.
            27 => {
                // Pending and active identity matrices, X Render 16.16 fixed point.
                for i in [8, 24, 40, 48, 64, 80] {
                    put32(&mut out, i, 1 << 16);
                }
            }
            28 => put32(&mut out, 8, self.changed),
            31 => put32(&mut out, 8, OUTPUT),
            _ => return fail(1, 0),
        }
        out
    }
}
