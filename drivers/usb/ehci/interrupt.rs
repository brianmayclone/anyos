//! Interrupt endpoints of keyboards, mice and the like at EHCI.
//!
//! They stay queued while their device has nothing to say. The controller asks
//! each of them every fourth millisecond, the processor only looks at the
//! result. Slower devices behind a fast hub are asked in two steps: the hub
//! gets the question in microframe 0 and is asked for the answer in 2, 3 and 4
//! (EHCI 1.0, 4.12.2).

use super::memory::Memory;
use super::queue::{ACTIVE, END, HALTED, IN};

const SLOTS: usize = 16;
const STRIDE: u32 = 256;
const DESCRIPTOR: u32 = 128;
const TOKEN: u32 = DESCRIPTOR + 8;
const BUFFERS: u32 = 4096;
const FRAMES: u32 = 8192;
pub const PAGES: usize = 3;
/// Longest packet
pub const PACKET: u16 = 256;
/// Nobody asks for a device that is gone.
const IDLE_MS: u32 = 1000;
/// The controller has left a removed entry after two milliseconds, but its
/// copy of the frame list may be older.
const SETTLE_MS: u32 = 4;

#[derive(Clone, Copy)]
enum Slot {
    Free,
    /// Taken out at this time
    Settling(u32),
    Queued { words: [u32; 2], length: u16, toggle: u8, polled: u32 },
}

pub struct Interrupts {
    memory: Memory,
    slots: [Slot; SLOTS],
}

impl Interrupts {
    /// Takes three pages: queue heads, buffers and the frame list.
    pub fn new(memory: Memory) -> Self {
        for offset in (0..FRAMES).step_by(4) {
            memory.put(offset, 0);
        }
        for i in 0..SLOTS as u32 {
            let at = i * STRIDE;
            memory.put(at, if i + 1 == SLOTS as u32 { END } else { memory.phys(at + STRIDE) | 2 });
            memory.put(at + 8, 1 << 30);
            memory.put(at + 16, END);
            memory.put(at + 20, END);
        }
        for frame in 0..1024 {
            memory.put(FRAMES + frame * 4, if frame % 4 == 0 { memory.phys(0) | 2 } else { END });
        }
        memory.fence();
        Self { memory, slots: [Slot::Free; SLOTS] }
    }
    pub fn frame_list(&self) -> u32 {
        self.memory.phys(FRAMES)
    }

    /// `fresh`: the slot is free, and the controller sees an idle queue head.
    fn queue(&mut self, i: usize, words: [u32; 2], length: u16, toggle: u8, now: u32, fresh: bool) {
        let (m, at) = (self.memory, i as u32 * STRIDE);
        if fresh {
            let fast = words[0] >> 12 & 3 == 2;
            // No reload counter and no control bit in this list
            m.put(at + 4, words[0] & !(15 << 28 | 1 << 27));
            m.put(at + 8, words[1] | if fast { 1 } else { 0x1c01 });
            m.put(at + 12, 0);
        }
        m.put(at + 16, END);
        m.put(at + 20, END);
        m.put(at + 24, 0);
        let buffer = m.phys(BUFFERS + i as u32 * u32::from(PACKET));
        m.put(at + DESCRIPTOR, END);
        m.put(at + DESCRIPTOR + 4, END);
        m.put(at + DESCRIPTOR + 12, buffer);
        m.put(at + TOKEN, u32::from(toggle) << 31 | u32::from(length) << 16 | 3 << 10 | IN | ACTIVE);
        m.fence();
        m.put(at + 16, m.phys(at + DESCRIPTOR));
        self.slots[i] = Slot::Queued { words, length, toggle, polled: now };
    }
    /// Take the queue head out of the queue, not out of the list.
    fn remove(&mut self, i: usize, now: u32) {
        let at = i as u32 * STRIDE;
        self.memory.put(at + 16, END);
        self.memory.put(at + TOKEN, 0);
        self.memory.put(at + 24, 0);
        self.slots[i] = Slot::Settling(now);
    }

    /// Number of bytes received, zero if the device has nothing new. Never
    /// waits. The caller keeps the toggle.
    pub fn poll(&mut self, now: u32, words: [u32; 2], length: u16, toggle: &mut u8, out: &mut [u8]) -> Result<usize, &'static str> {
        if !(1..=PACKET).contains(&length) {
            return Err("invalid EHCI interrupt packet size");
        }
        let endpoint = |w: [u32; 2]| w[0] & 0xf7f;
        let mut own = None;
        for i in 0..SLOTS {
            match self.slots[i] {
                Slot::Queued { words: w, length: l, toggle: t, polled } => {
                    if endpoint(w) == endpoint(words) {
                        // Another device got the address, or it was reset.
                        if (w, l, t) == (words, length, *toggle & 1) {
                            own = Some(i);
                        } else {
                            self.remove(i, now);
                        }
                    } else if now.wrapping_sub(polled) > IDLE_MS {
                        self.remove(i, now);
                    }
                }
                Slot::Settling(since) if now.wrapping_sub(since) >= SETTLE_MS => {
                    // It may have written its state back once more.
                    let at = i as u32 * STRIDE;
                    self.memory.put(at + 16, END);
                    self.memory.put(at + 24, 0);
                    self.slots[i] = Slot::Free;
                }
                _ => {}
            }
        }
        let Some(i) = own else {
            if let Some(i) = self.slots.iter().position(|s| matches!(s, Slot::Free)) {
                self.queue(i, words, length, *toggle & 1, now, true);
            } else if !self.slots.iter().any(|s| matches!(s, Slot::Settling(_))) {
                return Err("too many EHCI interrupt endpoints");
            }
            return Ok(0);
        };
        if let Slot::Queued { polled, .. } = &mut self.slots[i] {
            *polled = now;
        }
        let at = i as u32 * STRIDE;
        let token = self.memory.get(at + TOKEN);
        if token & HALTED != 0 {
            self.remove(i, now);
            return Err("interrupt transfer error");
        }
        if token & ACTIVE != 0 || self.memory.get(at + 24) & ACTIVE != 0 {
            return Ok(0);
        }
        self.memory.fence();
        let left = (token >> 16 & 0x7fff) as usize;
        let count = usize::from(length).saturating_sub(left).min(out.len());
        self.memory.read(BUFFERS + i as u32 * u32::from(PACKET), &mut out[..count]);
        *toggle = (*toggle & 1) ^ 1;
        self.queue(i, words, length, *toggle, now, false);
        Ok(count)
    }
}
