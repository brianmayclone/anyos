//! RV100 fixed-function 2D engine, limited to QEMU's 1002:5159 model.
//! Other adapters must supply their own memory-controller setup. In particular
//! PCI BAR0 is a CPU aperture, not generally a valid GPU virtual address.
use super::super::firmware::Blitter;
use crate::drivers::framebuffer::FramebufferInfo;
use crate::drivers::pci::{pci_config_read32, PciDevice};
use crate::memory::{address::PhysAddr, virtual_mem};
use alloc::boxed::Box;
use core::ptr::{read_volatile, write_volatile};

const MEMSIZE: usize = 0xf8;
const APERTURE: usize = 0x100;
const RBBM_STATUS: usize = 0xe40;
const SRC_PITCH_OFFSET: usize = 0x1428;
const DST_PITCH_OFFSET: usize = 0x142c;
const SRC_Y_X: usize = 0x1434;
const DST_Y_X: usize = 0x1438;
const DST_HEIGHT_WIDTH: usize = 0x143c;
const GUI_MASTER: usize = 0x146c;
const BRUSH: usize = 0x147c;
const DIRECTION: usize = 0x16c0;
const WRITE_MASK: usize = 0x16cc;
const DEFAULT_SCISSOR: usize = 0x16e8;
const BUSY: u32 = 1 << 31;
// Explicit pitch and origin, ARGB8888, no color key, no auxiliary scissors.
const GUI_32: u32 = 3 | (6 << 8) | (3 << 12) | (3 << 28);
const PATCOPY: u32 = GUI_32 | (13 << 4) | (0xf0 << 16);
const SRCCOPY: u32 = GUI_32 | (15 << 4) | (0xcc << 16) | (2 << 24);

#[derive(Clone, Copy)]
struct Surface {
    width: u32,
    height: u32,
    pitch_offset: u32,
}

impl Surface {
    fn new(width: u32, height: u32, pitch: u32, offset: u32) -> Option<Self> {
        if width == 0
            || height == 0
            || height > 8192
            || width > 8192
            || pitch & 63 != 0
            || pitch / 64 > 255
            || pitch < width * 4
            || offset & 1023 != 0
        {
            return None;
        }
        Some(Self {
            width,
            height,
            pitch_offset: ((pitch / 64) << 22) | (offset >> 10),
        })
    }

    fn contains(self, x: u32, y: u32, w: u32, h: u32) -> bool {
        w != 0
            && h != 0
            && x < self.width
            && y < self.height
            && w <= self.width - x
            && h <= self.height - y
    }
}

struct Rv100 {
    regs: usize,
    dest: Surface,
    enabled: bool,
    mode: u32,
    direction: u32,
}

impl Rv100 {
    fn read(&self, reg: usize) -> u32 {
        // Only aligned register constants in the two mapped pages are used.
        unsafe { read_volatile((self.regs + reg) as *const u32) }
    }

    fn write(&self, reg: usize, value: u32) {
        unsafe { write_volatile((self.regs + reg) as *mut u32, value) }
    }

    fn wait_idle(&mut self) -> bool {
        for _ in 0..1024 {
            let status = self.read(RBBM_STATUS);
            if status & BUSY == 0 && (status & 0x7f) >= 10 {
                return true;
            }
            core::hint::spin_loop();
        }
        self.enabled = false;
        false
    }

    fn begin(&mut self, op: u32, dir: u32) -> bool {
        if !self.enabled {
            return false;
        }
        // Drain prior CPU write-combining stores before the blit can read them.
        unsafe { core::arch::x86_64::_mm_sfence() };
        // The fixed mode has one owner. Avoid repeated VM exits to write
        // unchanged pitch, scissors and raster-op registers. Destination
        // coordinates auto-increment and must always be written afresh.
        if self.mode == 0 {
            self.write(
                DEFAULT_SCISSOR,
                (self.dest.height - 1) << 16 | (self.dest.width - 1),
            );
            self.write(DST_PITCH_OFFSET, self.dest.pitch_offset);
            self.write(SRC_PITCH_OFFSET, self.dest.pitch_offset);
            self.write(WRITE_MASK, u32::MAX);
        }
        if self.mode != op {
            self.write(GUI_MASTER, op);
            self.mode = op;
        }
        if self.direction != dir {
            self.write(DIRECTION, dir);
            self.direction = dir;
        }
        true
    }

    fn execute(&mut self, x: u32, y: u32, w: u32, h: u32) -> bool {
        self.write(DST_Y_X, y << 16 | x);
        self.write(DST_HEIGHT_WIDTH, h << 16 | w);
        // QEMU executes synchronously and has no separate destination cache.
        // Read status after the trigger, draining posted writes and checking
        // there are enough FIFO slots for the next command.
        self.wait_idle()
    }

    /// Check every scratch pixel, including guards. Use one private offscreen
    /// page so the test cannot flash or damage the active boot framebuffer.
    fn verify(&mut self, scratch: usize) -> bool {
        const BG: u32 = 0xff1a3348;
        const FG: u32 = 0xffa99bd6;
        if !self.fill(0, 0, 16, 16, BG)
            || !self.fill(2, 1, 4, 3, FG)
            || !self.copy(1, 1, 3, 2, 6, 4)
            || !self.copy(3, 2, 0, 8, 6, 4)
        {
            return false;
        }
        (0..256).all(|i| {
            let x = i % 16;
            let y = i / 16;
            let original = (2..6).contains(&x) && (1..4).contains(&y) && (y == 1 || x == 2);
            let shifted = (4..8).contains(&x) && (2..5).contains(&y);
            let lower = (1..5).contains(&x) && (8..11).contains(&y);
            let actual = unsafe { read_volatile((scratch + i * 4) as *const u32) };
            actual == if original || shifted || lower { FG } else { BG }
        })
    }
}

impl Blitter for Rv100 {
    fn ready(&self) -> bool {
        self.enabled
    }
    fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) -> bool {
        if !self.dest.contains(x, y, w, h) || !self.begin(PATCOPY, 3) {
            return false;
        }
        self.write(BRUSH, color);
        self.execute(x, y, w, h)
    }

    fn copy(&mut self, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) -> bool {
        if !self.dest.contains(sx, sy, w, h) || !self.dest.contains(dx, dy, w, h) {
            return false;
        }
        // Overlapping copies start at the far corner in each reversed axis.
        let overlap = dx.abs_diff(sx) < w && dy.abs_diff(sy) < h;
        let rx = if overlap && dx > sx { w - 1 } else { 0 };
        let ry = if overlap && dy > sy { h - 1 } else { 0 };
        let dir = (rx == 0) as u32 | (((ry == 0) as u32) << 1);
        if !self.begin(SRCCOPY, dir) {
            return false;
        }
        self.write(SRC_Y_X, (sy + ry) << 16 | (sx + rx));
        self.execute(dx + rx, dy + ry, w, h)
    }
}

pub(super) fn probe(pci: &PciDevice, fb: &FramebufferInfo) -> Option<Box<dyn Blitter>> {
    if pci.device_id != 0x5159
        || pci.vendor_id != 0x1002
        || fb.bpp != 32
        || pci.bars[0] & 15 != 8
        || pci.bars[2] & 0x3fff != 0
        || pci.bars[2] == 0
        || (pci.bars[0] & !15) as u64 != fb.addr
    {
        return None;
    }
    let display = Surface::new(fb.width, fb.height, fb.pitch, 0)?;
    let cfg = |offset| pci_config_read32(pci.bus, pci.device, pci.function, offset);
    // Only the QEMU model has the tested zero-based VRAM layout.
    if cfg(0x2c) != 0x1100_1af4 || cfg(4) & 2 == 0 {
        return None;
    }
    let bytes = fb.pitch.checked_mul(fb.height)?;
    let offset = bytes.checked_add(4095)? & !4095;
    let end = offset.checked_add(4096)?;
    let regs = pci.bars[2] as u64;
    let limit = fb.addr.checked_add(end as u64)?;
    if limit > (1u64 << 32) || (regs < limit && fb.addr < regs + 0x4000) {
        return None;
    }
    let mut blit = Rv100 {
        regs: virtual_mem::map_mmio(PhysAddr::new(regs), 2)?.as_u64() as usize,
        dest: Surface::new(16, 16, 64, offset)?,
        enabled: true,
        mode: 0,
        direction: u32::MAX,
    };
    let vram = blit.read(MEMSIZE);
    if blit.read(APERTURE) as u64 != fb.addr
        || vram < end
        || vram > 256 << 20
        || bytes.checked_add(fb.pitch)? >= vram
    {
        return None;
    }
    let scratch = virtual_mem::map_mmio(PhysAddr::new(fb.addr + offset as u64), 1)?;
    if !blit.wait_idle() || !blit.verify(scratch.as_u64() as usize) {
        crate::serial_println!("RV100: 2D scratch readback failed");
        return None;
    }
    blit.dest = display;
    blit.mode = 0;
    Some(Box::new(blit))
}
