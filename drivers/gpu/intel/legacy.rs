// SPDX-License-Identifier: MIT
//! Sandy Bridge, Ivy Bridge and Haswell GT ownership. No power resets, takeover of
//! active rings, takeover of installed PTEs, or bus-master enable here.
use super::{
    bcs::{self, Layout, Lease},
    blt::{Legacy, Surface},
};
use crate::drivers::{framebuffer::FramebufferInfo, pci::PciDevice};
use core::sync::atomic::{fence, Ordering};

const FW: u32 = 0xa18c;
const ACK: u32 = 0x130090;
const MT: u32 = 0xa188;
const ACK_MT: u32 = 0x130040;
const ACK_HSW: u32 = 0x130044;
const ECOBUS: u32 = 0xa180;
const THREAD: u32 = 0x13805c;
const FIFO: u32 = 0x120008;
const FIFO_ERRORS: u32 = 0x120000;
const INVALIDATE: u32 = 0x101008;
const TABLE: u32 = 0x200000;
const PAGE: u32 = 4096;
// Use only the first 64 MiB common to the supported GMADR apertures.
// No BAR sizing writes on an active display.
const PREFIX: u32 = 64 << 20;
const PLANE_A: u32 = 0x70180;

pub(super) trait Hardware: Send {
    fn read(&self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, value: u32);
    fn micros(&self) -> u64;
    fn physical(&self) -> u64;
    fn valid(&self) -> bool;
    fn command(&mut self, i: usize, value: u32);
    fn scratch(&self, i: usize) -> u32;
    fn retain_pages(&mut self);
}

pub(super) struct Owner<H: Hardware> {
    io: H,
    layout: Layout,
    platform: Legacy,
    plane: u32,
    start: u32,
    length: u32,
    pitch: u32,
    wake: bool,
    installed: u32,
    held: bool,
}

fn pte(offset: u32) -> u32 {
    TABLE + offset / PAGE * 4
}

impl<H: Hardware> Owner<H> {
    fn gen7(&self) -> bool {
        self.platform != Legacy::Sandy
    }
    fn handshake(&self) -> (u32, u32, u32) {
        match self.platform {
            Legacy::Sandy => (FW, ACK, 0),
            Legacy::Ivy => (MT, ACK_MT, 1 << 16),
            Legacy::Haswell => (MT, ACK_HSW, 1 << 16),
        }
    }
    fn wait(&self, reg: u32, mask: u32, want: u32) -> bool {
        let start = self.io.micros();
        for _ in 0..50_000 {
            let value = self.io.read(reg);
            if value == u32::MAX {
                return false;
            }
            if value & mask == want {
                return true;
            }
            if self.io.micros().wrapping_sub(start) >= 5000 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }
    fn wake(&mut self) -> bool {
        let (req, ack, mask) = self.handshake();
        // Request bit zero only. No fallback reset if firmware owns a bit.
        if !self.io.valid() || self.io.read(ack) & 1 != 0 || self.io.read(req) & 1 != 0 {
            return false;
        }
        self.wake = true;
        self.io.write(req, mask | 1);
        self.wait(ack, 1, 1)
            && self.wait(THREAD, 7, 0)
            && (self.platform != Legacy::Ivy || self.io.read(ECOBUS) & (1 << 5) != 0)
    }
    fn awake(&self) -> bool {
        let (_, ack, _) = self.handshake();
        let value = self.io.read(ack);
        self.wake && self.io.valid() && value != u32::MAX && value & 1 != 0
    }
    fn panel(&self) -> bool {
        let plane = self.plane;
        // Enabled, 32-bit XRGB, RGB channel order, linear, no rotation.
        let control = self.io.read(plane);
        control & ((1 << 31) | (15 << 26) | (1 << 20) | (1 << 15) | (1 << 10))
            == ((1 << 31) | (6 << 26))
            && self.io.read(plane + 8) == self.pitch
            && if self.platform == Legacy::Haswell {
                // Check PRI_OFFSET and the read-only live address. Reading
                // PRI_SURF after a CS flip can undo that flip on Haswell.
                control & (1 << 9) == 0
                    && self.io.read(plane + 0x24) == 0
                    && self.io.read(plane + 0x2c) == self.start
            } else {
                self.io.read(plane + 4) == 0 && self.io.read(plane + 0x1c) == self.start
            }
    }
    fn global(&self) -> bool {
        // Haswell adds a separate VECS ring to the render and video rings.
        self.io.read(if self.gen7() { 0x2229c } else { 0x2520 }) & (1 << 9) == 0
            && self.io.read(0x203c) & 1 == 0 // render ring inactive
            && self.io.read(0x1203c) & 1 == 0 // video ring inactive
            && (self.platform != Legacy::Haswell || self.io.read(0x1a03c) & 1 == 0)
    }
    fn expected(&self, i: u32) -> u32 {
        // Dedicated low RAM, coherent CPU/GT LLC and present.
        (self.io.physical() as u32 + i * PAGE) | 5
    }
    fn invalidate(&mut self) -> bool {
        if !self.awake() {
            return false;
        }
        fence(Ordering::SeqCst);
        self.io.write(INVALIDATE, 1);
        self.io.read(INVALIDATE) != u32::MAX
    }

    fn reserve(&mut self) -> bool {
        let mut consecutive = 0;
        // Never assume a valid entry is disposable, even a repeated scratch
        // mapping. Require an untouched run with one invalid guard per side.
        let mut entries = alloc::vec::Vec::new();
        if entries
            .try_reserve_exact(self.length.div_ceil(PAGE) as usize)
            .is_err()
        {
            return false;
        }
        for offset in (0..PREFIX).step_by(PAGE as usize) {
            let entry = self.io.read(pte(offset));
            if entry == u32::MAX {
                return false;
            }
            let scanout = offset >= self.start && offset - self.start < self.length;
            if entry & 1 != 0 {
                // Haswell PTE bit 11 is part of the cache policy.
                let high = if self.platform == Legacy::Haswell {
                    0x7f0
                } else {
                    0xff0
                };
                let physical = (u64::from(entry & high) << 28) | u64::from(entry & !4095);
                if physical == 0 || physical.wrapping_sub(self.io.physical()) < 3 * 4096 {
                    return false;
                }
                if scanout {
                    entries.push(physical);
                }
            } else if scanout {
                return false;
            }
            if offset >= 1 << 20 && entry == 0 {
                consecutive += 1;
                if consecutive == 5 && self.layout.ring == 0 {
                    self.layout.ring = offset - 3 * PAGE;
                }
            } else {
                consecutive = 0;
            }
        }
        entries.sort_unstable();
        if entries.windows(2).any(|p| p[0] == p[1])
            || self.layout.ring == 0
            || !self.awake()
            || !self.panel()
            || !self.global()
            || !bcs::unclaimed(self, self.gen7())
        {
            return false;
        }
        for i in 0..3 {
            let reg = pte(self.layout.ring + i * PAGE);
            if self.io.read(reg) != 0 {
                return false;
            }
            let entry = self.expected(i);
            self.io.write(reg, entry);
            self.installed += 1;
            if self.io.read(reg) != entry {
                return false;
            }
        }
        self.invalidate()
    }
    fn unpin(&mut self) -> bool {
        if self.installed == 0 {
            return true;
        }
        if self.held
            || !self.awake()
            || !(0..self.installed)
                .all(|i| self.io.read(pte(self.layout.ring + i * PAGE)) == self.expected(i))
        {
            return false;
        }
        for i in 0..self.installed {
            let reg = pte(self.layout.ring + i * PAGE);
            self.io.write(reg, 0);
            if self.io.read(reg) != 0 {
                return false;
            }
        }
        self.invalidate()
    }
}

impl<H: Hardware> Drop for Owner<H> {
    fn drop(&mut self) {
        if !self.unpin() {
            self.io.retain_pages();
            crate::serial_println!("[intel] BCS memory retained until reset");
        }
        if self.wake {
            let (req, ack, mask) = self.handshake();
            self.io.write(req, mask);
            if !self.wait(ack, 1, 0) {
                crate::serial_println!("[intel] Forcewake release not acknowledged");
            }
        }
    }
}

impl<H: Hardware> Lease for Owner<H> {
    fn layout(&self) -> Layout {
        self.layout
    }
    fn owns(&self, start: u32, length: u32) -> bool {
        !self.held
            && start == self.start
            && length == self.length
            && self.installed == 3
            && self.awake()
            && self.panel()
            && self.global()
            && (0..3).all(|i| self.io.read(pte(self.layout.ring + i * PAGE)) == self.expected(i))
    }
    fn read(&self, r: u32) -> u32 {
        self.io.read(r)
    }
    fn write(&mut self, r: u32, value: u32) -> bool {
        if !self.awake() || self.io.read(FIFO_ERRORS) & 0x7f != 0 {
            return false;
        }
        let start = self.micros();
        for _ in 0..2000 {
            let fifo = self.io.read(FIFO);
            if fifo == u32::MAX {
                return false;
            }
            if fifo & 127 > 20 {
                self.io.write(r, value);
                return self.io.read(FIFO_ERRORS) & 0x7f == 0;
            }
            if self.micros().wrapping_sub(start) >= 1000 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }
    fn ring_word(&mut self, i: usize, word: u32) {
        self.io.command(i, word);
    }
    fn flush_writes(&mut self) {
        fence(Ordering::SeqCst);
    }
    fn scratch_word(&self, i: usize) -> u32 {
        self.io.scratch(i)
    }
    fn micros(&self) -> u64 {
        self.io.micros()
    }
    fn quarantine(&mut self) {
        self.held = true;
    }
}

pub(super) fn acquire<H: Hardware>(
    dev: &PciDevice,
    fb: &FramebufferInfo,
    io: H,
) -> Option<Owner<H>> {
    if dev.vendor_id != 0x8086
        || dev.class_code != 3
        || (dev.bus, dev.device, dev.function) != (0, 2, 0)
        || fb.gop_owner != Some((0, 2, 0))
        || fb.bpp != 32
        || dev.bars[2] & 15 != 12
        || io.physical() == 0
        || io.physical() % 4096 != 0
        || io.physical() > (1u64 << 32) - 3 * 4096
    {
        return None;
    }
    let platform = Legacy::for_id(dev.device_id)?;
    let aperture = (u64::from(dev.bars[3]) << 32) | u64::from(dev.bars[2] & !15);
    Surface::linear(
        aperture,
        PREFIX.into(),
        fb.addr,
        fb.pitch,
        fb.width,
        fb.height,
    )?;
    let mut owner = Owner {
        io,
        platform,
        layout: Layout {
            device_id: dev.device_id,
            aperture,
            bytes: PREFIX.into(),
            ring: 0,
        },
        plane: 0,
        start: (fb.addr - aperture) as u32,
        length: fb.pitch.checked_mul(fb.height)?,
        pitch: fb.pitch,
        wake: false,
        installed: 0,
        held: false,
    };
    if !owner.wake() || !owner.global() || !bcs::unclaimed(&owner, owner.gen7()) {
        return None;
    }
    for plane in 0..if owner.gen7() { 3 } else { 2 } {
        owner.plane = PLANE_A + plane * 4096;
        if owner.panel() && owner.reserve() {
            return Some(owner);
        }
        if owner.installed != 0 {
            break;
        }
    }
    None
}
