// SPDX-License-Identifier: MIT
//! GP108 offscreen COPY_B on a dedicated, already scheduled GPFIFO_A.
//! Field definitions from NVIDIA open-gpu-doc classes/host/clc06f.h and
//! classes/dma-copy/clc1b5.h. No physical-address or display operations.
use core::{
    ptr::{read_volatile, write_volatile},
    sync::atomic::{fence, Ordering},
};
const PAGE: usize = 4096;
const PUSH: usize = PAGE;
const SIGNAL: usize = 2 * PAGE;
pub const SOURCE: usize = 3 * PAGE;
const GET: usize = 0x88;
const PUT: usize = 0x8c;
const ENTRIES: u32 = 512;

#[derive(Clone, Copy)]
pub struct Mapping {
    pub pci: u32,
    pub location: u32,
    pub fifo: u16,
    pub class: u16,
    pub userd: usize,
    /// CPU base and per-channel VA of private linear allocations. Order:
    /// FIFO, push, semaphore, input surface, output surface. No aliases.
    pub cpu: usize,
    pub va: u64,
    pub bytes: usize,
    pub pitch: u32,
    pub rows: u32,
}

/// # Safety
/// The owner has identified GP108 in D0, holds the exclusive power and DMA
/// leases and has installed C06F with exactly 512 entries and C1B5 object
/// on subchannel 0. No second producer, previous commands or CPU aliases.
/// Coherent mappings, including USERD, must remain live through teardown.
/// FIFO, push and input are read-only to the GPU. Only semaphore and output
/// may receive engine writes. Faults latch. quarantine() blocks DMA or
/// preserves *all* pins until confirmed shutdown, even on drop.
pub unsafe trait Owner {
    fn mapping(&self) -> Mapping;
    fn micros(&self) -> u64;
    fn faulted(&self) -> bool;
    fn quarantine(&mut self);
}
impl Mapping {
    pub fn plane(&self) -> Option<usize> {
        if self.pci != 0x1d34_10de
            || self.fifo != 0xc06f
            || self.class != 0xc1b5
            || !(64..=32768).contains(&self.pitch)
            || self.pitch % 64 != 0
            || !(4..=8192).contains(&self.rows)
        {
            return None;
        }
        let n = (self.pitch as usize * self.rows as usize).next_multiple_of(PAGE);
        let end = self.cpu.checked_add(self.bytes)?;
        let ctrl_end = self.userd.checked_add(PAGE)?;
        if self.bytes != SOURCE + 2 * n
            || self.cpu == 0
            || self.cpu % PAGE != 0
            || self.va == 0
            || self.va % 4096 != 0
            || self.va.checked_add(self.bytes as u64)? > 1 << 40
            || self.userd == 0
            || self.userd % PAGE != 0
            || self.cpu < ctrl_end && self.userd < end
        {
            return None;
        }
        Some(n)
    }
}
#[derive(Clone, Copy)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
pub struct Engine<C: Owner> {
    owner: C,
    map: Mapping,
    plane: usize,
    seq: u32,
    lost: bool,
}

fn method(addr: u32, count: u32) -> u32 {
    0x20000000 | (count << 16) | (addr >> 2)
}

impl<C: Owner> Engine<C> {
    /// Validate copy, constant fill and untouched margins before returning
    /// the queue. The private images have not yet been given to a caller.
    pub fn verify(owner: C, location: u32) -> Option<Self> {
        let map = owner.mapping();
        let plane = map.plane()?;
        if map.location != location || owner.faulted() {
            return None;
        }
        let mut engine = Self {
            owner,
            map,
            plane,
            seq: 0,
            lost: false,
        };
        // SAFETY: fresh owner promises a zeroed, unscheduled producer and
        // private offscreen planes. Never reset a nonempty ring.
        if unsafe {
            read_volatile((map.userd + GET) as *const u32) != 0
                || read_volatile((map.userd + PUT) as *const u32) != 0
        } {
            return None;
        }
        let rect = Rect {
            x: 2,
            y: 1,
            width: 7,
            height: 2,
        };
        let input = map.cpu + SOURCE;
        let output = input + plane;
        for color in [None, Some(0xff29_54a7u32)] {
            for y in 0..4 {
                for x in 0..12 {
                    let at = y * map.pitch as usize + x * 4;
                    unsafe {
                        write_volatile((input + at) as *mut u32, 0xff00_0000 | at as u32);
                        write_volatile((output + at) as *mut u32, 0xdead_beef);
                    }
                }
            }
            if !engine.transfer(rect, color) {
                return None;
            }
            for y in 0..4 {
                for x in 0..12 {
                    let at = y * map.pitch as usize + x * 4;
                    let pattern = 0xff00_0000 | at as u32;
                    let expected = if (1..3).contains(&y) && (2..9).contains(&x) {
                        color.unwrap_or(pattern)
                    } else {
                        0xdead_beef
                    };
                    if unsafe {
                        read_volatile((output + at) as *const u32) != expected
                            || read_volatile((input + at) as *const u32) != pattern
                    } {
                        engine.fail();
                        return None;
                    }
                }
            }
        }
        Some(engine)
    }
    fn fail(&mut self) -> bool {
        if !self.lost {
            self.lost = true;
            self.owner.quarantine()
        }
        false
    }

    /// Same rectangle on the two disjoint surfaces. CPU clients must
    /// finish writing the input first. Wait for the semaphore on return.
    pub fn transfer(&mut self, r: Rect, fill: Option<u32>) -> bool {
        if self.lost
            || r.width == 0
            || r.height == 0
            || r.x
                .checked_add(r.width)
                .is_none_or(|n| n > self.map.pitch / 4)
            || r.y.checked_add(r.height).is_none_or(|n| n > self.map.rows)
        {
            return false;
        }
        let m = self.map;
        let index = self.seq & (ENTRIES - 1);
        let seq = self.seq.wrapping_add(1);
        let next = seq & (ENTRIES - 1);
        let get = (m.userd + GET) as *const u32;
        let put = (m.userd + PUT) as *mut u32;
        if self.owner.faulted()
            || unsafe { read_volatile(get) != index || read_volatile(put) != index }
        {
            return self.fail();
        }
        let src = m.va + SOURCE as u64 + u64::from(r.y * m.pitch + r.x * 4);
        let dst = src + self.plane as u64;
        let sem = m.va + SIGNAL as u64;
        // Transfer in bytes, or in one-component 32-bit pixels when
        // remapping to CONST_A. Non-pipelined, pitch, multi-line, flush,
        // one-word release. Source and destination use virtual addressing.
        let (width, launch) = if fill.is_some() {
            (r.width, 0x78e)
        } else {
            (r.width * 4, 0x38e)
        };
        let words = [
            method(0, 1),
            0xc1b5,
            method(0x240, 3),
            (sem >> 32) as u32,
            sem as u32,
            seq,
            method(0x400, 8),
            (src >> 32) as u32,
            src as u32,
            (dst >> 32) as u32,
            dst as u32,
            m.pitch,
            m.pitch,
            width,
            r.height,
            method(0x700, 3),
            fill.unwrap_or(0),
            0,
            0x30004,
            method(0x300, 1),
            launch,
        ];
        let signal = (m.cpu + SIGNAL) as *mut u32;
        let entry = m.va + PUSH as u64 | (words.len() as u64) << 42;
        // SAFETY: validated private, idle channel. Never publish before
        // the complete push buffer, completion sentinel and FIFO entry.
        unsafe {
            write_volatile(signal, !seq);
            for (i, &word) in words.iter().enumerate() {
                write_volatile(((m.cpu + PUSH) as *mut u32).add(i), word)
            }
            write_volatile((m.cpu as *mut u64).add(index as usize), entry);
            fence(Ordering::SeqCst);
            if self.owner.faulted() {
                return self.fail();
            }
            write_volatile(put, next);
            fence(Ordering::SeqCst)
        }
        let start = self.owner.micros();
        for _ in 0..2_000_000 {
            if self.owner.faulted() || self.owner.micros().wrapping_sub(start) >= 50_000 {
                break;
            }
            if unsafe { read_volatile(signal) == seq && read_volatile(get) == next } {
                fence(Ordering::Acquire);
                if self.owner.faulted() || unsafe { read_volatile(put) != next } {
                    break;
                }
                self.seq = seq;
                return true;
            }
            core::hint::spin_loop();
        }
        self.fail()
    }
}
