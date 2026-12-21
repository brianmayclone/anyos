// SPDX-License-Identifier: MIT
//! Gen6/7 legacy BCS submission. Gen8+ logical contexts must never be driven
//! by writing the legacy ring tail. No register or GGTT page is borrowed from
//! firmware, another queue or the scanout.
use super::super::firmware::Blitter;
use super::blt::{Encoding, Engine, Queue, Surface};
use crate::drivers::{framebuffer::FramebufferInfo, pci::PciDevice};
use alloc::boxed::Box;

const TAIL: u32 = 0x22030;
const HEAD: u32 = 0x22034;
const START: u32 = 0x22038;
const CTL: u32 = 0x2203c;
const MODE: u32 = 0x2209c;
const INSTPM: u32 = 0x220c0;
const IDLE: u32 = 1 << 9;
const STOP: u32 = 1 << 8;
const INVALIDATE: u32 = 1 << 9;
const SYNC: u32 = 1 << 5;
const PAGE: u32 = 4096;

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub device_id: u16,
    pub aperture: u64,
    pub bytes: u64,
    /// Three consecutive, dedicated GGTT pages: ring, HW status, scratch.
    pub ring: u32,
}

/// Private PCI owner interface. A lease holds forcewake and GT FIFO access
/// for 00:02.0, pins three distinct zeroed pages, and verifies that the GOP
/// range maps a linear, coherent, non-aliased GGTT surface. The command
/// streamer must be using the global address space. A failed posted write
/// or an uncertain completion must retain all mappings until device reset.
pub(crate) trait Lease: Send {
    fn layout(&self) -> Layout;
    fn owns(&self, scanout: u32, length: u32) -> bool;
    fn read(&self, offset: u32) -> u32;
    fn write(&mut self, offset: u32, value: u32) -> bool;
    fn ring_word(&mut self, index: usize, value: u32);
    fn flush_writes(&mut self);
    fn scratch_word(&self, index: usize) -> u32;
    fn micros(&self) -> u64;
    fn quarantine(&mut self);
}

struct Ring<L: Lease> {
    lease: L,
    page: u32,
    hws: u32,
    tail: u32,
    scanout: u32,
    length: u32,
    active: bool,
}
fn status_reg(ivy: bool) -> u32 {
    if ivy {
        0x4280
    } else {
        0x24080
    }
}

pub(super) fn unclaimed(lease: &impl Lease, ivy: bool) -> bool {
    lease.read(MODE) & (IDLE | STOP) == IDLE
        && [CTL, HEAD, TAIL, START, status_reg(ivy)]
            .iter()
            .all(|&r| lease.read(r) == 0)
}

impl<L: Lease> Ring<L> {
    fn owns(&self) -> bool {
        self.lease.owns(self.scanout, self.length)
    }
    fn idle_mode(&self) -> bool {
        let mode = self.lease.read(MODE);
        mode & (IDLE | STOP) == IDLE
    }

    fn pristine(&self) -> bool {
        // Only a pristine disabled ring is eligible. In particular do not
        // reset, drain, or resume a stream previously started by firmware.
        self.owns() && unclaimed(&self.lease, self.hws == status_reg(true))
    }

    fn program(&mut self) -> bool {
        let bits = INVALIDATE | SYNC;
        if !self.lease.write(self.hws, self.page + PAGE)
            || self.lease.read(self.hws) != self.page + PAGE
            || !self.lease.write(INSTPM, bits << 16 | bits)
        {
            return false;
        }
        let start = self.micros();
        for _ in 0..100_000 {
            if self.lease.read(INSTPM) & SYNC == 0 {
                if !self.owns()
                    || !self.idle_mode()
                    || self.lease.read(CTL) != 0
                    || self.lease.read(HEAD) != 0
                    || self.lease.read(TAIL) != 0
                    || self.lease.read(START) != 0
                    || self.lease.read(self.hws) != self.page + PAGE
                    || !self.lease.write(START, self.page)
                    || self.lease.read(START) != self.page
                    || !self.lease.write(CTL, 1)
                {
                    return false;
                }
                self.active = true;
                return self.idle();
            }
            if self.micros().wrapping_sub(start) >= 2000 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }
}

impl<L: Lease> Queue for Ring<L> {
    fn idle(&self) -> bool {
        self.active
            && self.owns()
            && self.idle_mode()
            && self.lease.read(CTL) == 1
            && self.lease.read(START) == self.page
            && self.lease.read(self.hws) == self.page + PAGE
            && self.lease.read(TAIL) == self.tail
            && self.lease.read(HEAD) & 0x1ffffc == self.tail
    }

    fn submit(&mut self, commands: &[u32]) -> bool {
        if commands.is_empty() || commands.len() > 14 || commands.len() % 2 != 0 || !self.idle() {
            return false;
        }
        let mut pos = self.tail;
        let size = commands.len() as u32 * 4;
        if pos + size > PAGE {
            while pos < PAGE {
                self.lease.ring_word((pos / 4) as usize, 0); // MI_NOOP
                pos += 4;
            }
            pos = 0;
        }
        for word in commands {
            self.lease.ring_word((pos / 4) as usize, *word);
            pos += 4;
        }
        self.lease.flush_writes();
        if !self.idle() {
            return false;
        }
        self.tail = pos % PAGE;
        self.lease.write(TAIL, self.tail) && self.lease.read(TAIL) == self.tail
    }

    fn completed(&self) -> u32 {
        self.lease.scratch_word(16)
    }
    fn scratch_pixel(&self, x: u32) -> u32 {
        self.lease.scratch_word(x as usize)
    }
    fn micros(&self) -> u64 {
        self.lease.micros()
    }
}

impl<L: Lease> Drop for Ring<L> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if !self.idle()
            || !self.lease.write(CTL, 0)
            || self.lease.read(CTL) != 0
            || !self.lease.write(HEAD, 0)
            || !self.lease.write(TAIL, 0)
            || !self.lease.write(START, 0)
            || !self.lease.write(self.hws, 0)
            || [HEAD, TAIL, START, self.hws]
                .iter()
                .any(|&r| self.lease.read(r) != 0)
        {
            self.lease.quarantine();
        }
    }
}

pub(super) fn probe<L: Lease + 'static>(
    dev: &PciDevice,
    fb: &FramebufferInfo,
    lease: L,
) -> Option<Box<dyn Blitter>> {
    let l = lease.layout();
    if (dev.bus, dev.device, dev.function) != (0, 2, 0)
        || fb.gop_owner != Some((0, 2, 0))
        || dev.class_code != 3
        || dev.vendor_id != 0x8086
        || dev.device_id != l.device_id
        || Encoding::for_id(l.device_id) != Some(Encoding::Gen6_7)
        || dev.bars[2] & 0xf != 0xc
        || (u64::from(dev.bars[3]) << 32 | u64::from(dev.bars[2] & !15)) != l.aperture
        || fb.bpp != 32
        || l.ring == 0
        || l.ring % PAGE != 0
        || u64::from(l.ring) + 3 * u64::from(PAGE) > l.bytes
    {
        return None;
    }
    let surface = Surface::linear(l.aperture, l.bytes, fb.addr, fb.pitch, fb.width, fb.height)?;
    let scanout = (fb.addr - l.aperture) as u32;
    let length = fb.pitch.checked_mul(fb.height)?;
    if u64::from(l.ring) < u64::from(scanout) + u64::from(length)
        && u64::from(scanout) < u64::from(l.ring) + 3 * u64::from(PAGE)
    {
        return None;
    }
    let hws = status_reg(l.device_id >= 0x0150);
    let mut ring = Ring {
        lease,
        page: l.ring,
        hws,
        tail: 0,
        scanout,
        length,
        active: false,
    };
    if !ring.pristine() {
        return None;
    }
    if !ring.program() {
        ring.active = false;
        ring.lease.quarantine();
        return None;
    }
    Some(Box::new(Engine::probe(
        ring,
        l.device_id,
        surface,
        l.ring + 2 * PAGE,
    )?))
}

#[cfg(test)]
#[path = "../../../tests/graphics/intel_bcs.rs"]
mod tests;
