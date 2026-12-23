// SPDX-License-Identifier: MIT
//! Core keyboard controls for one LXE display. Never change host LEDs,
//! click/bell controls or repeat preferences in other applications.
use super::{error, id, put16, put32, reply};
use alloc::vec::Vec;

#[derive(Clone, Copy)]
pub(super) struct Controls {
    leds: u32,
    click: u8,
    bell: u8,
    pitch: u16,
    duration: u16,
    global: bool,
    repeat: [u8; 32],
}

impl Default for Controls {
    fn default() -> Self {
        let mut repeat = [0xff; 32];
        repeat[0] = 0; // SetupSuccess advertises 8..=255.
        Self {
            leds: 0,
            click: 0,
            bell: 50,
            pitch: 400,
            duration: 100,
            global: true,
            repeat,
        }
    }
}

impl Controls {
    pub(super) fn global(&self) -> bool {
        self.global
    }

    pub(super) fn keys(&self) -> &[u8; 32] {
        &self.repeat
    }

    pub(super) fn repeats(&self, key: u8) -> bool {
        self.global && self.repeat[usize::from(key / 8)] & (1 << (key % 8)) != 0
    }

    pub(super) fn request(&mut self, seq: u16, b: &[u8]) -> Option<Vec<u8>> {
        let fail = |code, value| Some(error(seq, code, b[0], value).to_vec());
        if b[0] == 103 {
            if b.len() != 4 {
                return fail(16, 0);
            }
            let mut out = reply(seq, 20);
            out[1] = self.global as u8;
            put32(&mut out, 8, self.leds);
            out[12] = self.click;
            out[13] = self.bell;
            put16(&mut out, 14, self.pitch);
            put16(&mut out, 16, self.duration);
            out[20..].copy_from_slice(&self.repeat);
            return Some(out);
        }
        if b.len() < 8 {
            return fail(16, 0);
        }
        let mask = id(b, 4);
        if mask & !0xff != 0 {
            return fail(2, mask);
        }
        if b.len() != 8 + 4 * mask.count_ones() as usize {
            return fail(16, 0);
        }
        if mask & 0x30 == 0x10 || mask & 0xc0 == 0x40 {
            return fail(8, 0);
        }
        // Validate the entire value-list before committing any change.
        let mut next = *self;
        let defaults = Self::default();
        let mut leds = u32::MAX;
        let mut key = None;
        let mut offset = 8;
        for bit in 0..8 {
            if mask & (1 << bit) == 0 {
                continue;
            }
            let n = id(b, offset);
            offset += 4;
            match bit {
                0 | 1 => {
                    let v = n as i8;
                    if !(-1..=100).contains(&v) {
                        return fail(2, n);
                    }
                    if bit == 0 {
                        next.click = if v < 0 { defaults.click } else { v as u8 };
                    } else {
                        next.bell = if v < 0 { defaults.bell } else { v as u8 };
                    }
                }
                2 | 3 => {
                    let v = n as i16;
                    if v < -1 {
                        return fail(2, n);
                    }
                    if bit == 2 {
                        next.pitch = if v < 0 { defaults.pitch } else { v as u16 };
                    } else {
                        next.duration = if v < 0 { defaults.duration } else { v as u16 };
                    }
                }
                4 if (1..=32).contains(&(n as u8)) => leds = 1 << (n as u8 - 1),
                5 => match n as u8 {
                    0 => next.leds &= !leds,
                    1 => next.leds |= leds,
                    _ => return fail(2, n),
                },
                6 if n as u8 >= 8 => key = Some(n as u8),
                7 if n as u8 <= 2 => {
                    let enabled = match n as u8 {
                        2 => key.map_or(defaults.global, |k| defaults.repeats(k)),
                        v => v == 1,
                    };
                    if let Some(k) = key {
                        let bits = &mut next.repeat[(k / 8) as usize];
                        let flag = 1 << (k % 8);
                        if enabled {
                            *bits |= flag;
                        } else {
                            *bits &= !flag;
                        }
                    } else {
                        next.global = enabled;
                    }
                }
                _ => return fail(2, n),
            }
        }
        *self = next;
        None
    }
}
