// SPDX-License-Identifier: MIT
//! Mouse pointer drawn by the display engine of Gen9 Core. The picture of the
//! firmware stays as it is. The pointer needs a share of the display buffer,
//! which is taken from its free part or, if there is none, from the plane.
//! Intel SKL PRM, vol. 12, "Cursor Plane" and "Display Buffer Programming".
use super::{super::firmware::Pointer, execlists::LogicalIo};
use crate::drivers::{framebuffer::FramebufferInfo, pci::PciDevice};
use alloc::boxed::Box;
use core::ops::Range;

const PAGE: usize = 4096;
/// Two shapes of 64x64 pixels: one on the screen, one to draw the next.
pub(super) const PAGES: usize = 2 * SLOT;
const SLOT: usize = 4;
const SIDE: usize = 64;

// Offsets from the first pipe. Each further one follows after 0x1000.
const FRAMES: u32 = 0x70040;
const CONTROL: u32 = 0x70080;
const BASE: u32 = 0x70084;
const POSITION: u32 = 0x70088;
const HEIGHT: u32 = 0x700a0;
const LIVE: u32 = 0x700ac;
const LEVELS: u32 = 0x70140;
const CHANGE_LEVEL: u32 = 0x70168;
const BUFFER: u32 = 0x7017c;
const PLANE: u32 = 0x70180;
const PLANE_SURFACE: u32 = 0x7019c;
const PLANE_LIVE: u32 = 0x701ac;
const PLANE_LEVELS: u32 = 0x70240;
const PLANE_CHANGE_LEVEL: u32 = 0x70268;
const PLANE_BUFFER_Y: u32 = 0x70278;
const PLANE_BUFFER: u32 = 0x7027c;
const SOURCE: u32 = 0x6001c;
const SCALER: u32 = 0x68180;
/// Panel self refresh, versions 1 and 2, of the first and the built-in output
const SELF_REFRESH: [u32; 4] = [0x60800, 0x60900, 0x6f800, 0x6f900];
const INVALIDATE: u32 = 0x101008;

const ON: u32 = 1 << 31;
const MODE: u32 = 0x27; // 64x64, premultiplied alpha
/// Blocks of 512 bytes. Four more serve the bypass path.
const BLOCKS: u32 = 892;
const SHARE: u32 = 32; // two complete shapes, as i915 gives a single screen
const LEAST: u32 = 16;

struct Overlay<H: LogicalIo> {
    io: H,
    pipe: u32,
    control: u32,
    /// GPU address of the first shape
    base: u32,
    mapped: usize,
    touched: bool,
    /// What the plane had before it gave us a part of the display buffer
    before: Option<u32>,
    slot: usize,
    hot: (i32, i32),
    at: (i32, i32),
    shown: bool,
}

fn blocks(value: u32) -> Range<u32> {
    (value & 0xfff)..(value >> 16 & 0xfff) + 1
}

fn apart(a: &Range<u32>, b: &Range<u32>) -> bool {
    a.end <= b.start || b.end <= a.start
}

fn premultiply(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    let part = |shift: u32| ((pixel >> shift & 255) * alpha + 127) / 255 << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}

fn coordinate(value: i32) -> u32 {
    value.unsigned_abs().min(0x7fff) | if value < 0 { 0x8000 } else { 0 }
}

impl<H: LogicalIo> Overlay<H> {
    fn read(&self, reg: u32) -> u32 {
        self.io.read(reg + self.pipe * 0x1000)
    }

    fn write(&mut self, reg: u32, value: u32) {
        self.io.write(reg + self.pipe * 0x1000, value);
    }

    /// Changes take effect with the next frame. The second one is certain to
    /// have begun after them.
    fn frames(&self) -> bool {
        let (first, start) = (self.read(FRAMES), self.io.micros());
        while self.io.micros().wrapping_sub(start) < 100_000 {
            let now = self.read(FRAMES);
            if now != u32::MAX && now.wrapping_sub(first) >= 2 {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    /// The one screen that is on, showing one plain picture.
    fn screen(&mut self, fb: &FramebufferInfo) -> Result<(), &'static str> {
        let mut found = None;
        for pipe in 0..3 {
            for plane in 0..3 {
                let control = self.io.read(PLANE + pipe * 0x1000 + plane * 0x100);
                if control & ON == 0 {
                    continue;
                }
                if control == u32::MAX || plane != 0 || found.is_some() {
                    return Err("more than one screen or plane");
                }
                found = Some((pipe, control));
            }
        }
        let (pipe, control) = found.ok_or("no screen")?;
        self.pipe = pipe;
        if control & 3 != 0 {
            return Err("rotated picture");
        }
        if self.read(SOURCE) != (fb.width - 1) << 16 | (fb.height - 1) {
            return Err("other screen size");
        }
        // The scaler of the pipe takes the pointer along, that of a plane not.
        let scaled = (0..2).any(|n| {
            let v = self.io.read(SCALER + pipe * 0x800 + n * 0x100);
            v & ON != 0 && v & 7 << 25 != 0
        });
        if scaled {
            return Err("scaled plane");
        }
        if SELF_REFRESH.iter().any(|&reg| self.io.read(reg) & ON != 0) {
            return Err("self-refreshing panel");
        }
        if self.read(CONTROL) & MODE != 0 {
            return Err("already in use");
        }
        // Same colours as the picture
        self.control = MODE | (control >> 30 & 1) << 26 | (control >> 23 & 1) << 24;
        Ok(())
    }

    /// Finds room in the display buffer, which nothing else may use.
    fn buffer(&mut self) -> Result<Range<u32>, &'static str> {
        let value = self.read(PLANE_BUFFER);
        let plane = blocks(value);
        if value == 0 || plane.is_empty() || plane.end > BLOCKS {
            return Err("unknown use of the display buffer");
        }
        if self.read(PLANE_BUFFER_Y) != 0 {
            return Err("divided display buffer");
        }
        let given = self.read(BUFFER);
        let ours = blocks(given);
        if given != 0 && ours.end <= BLOCKS && ours.len() >= LEAST as usize && apart(&ours, &plane) {
            return Ok(ours);
        }
        let last = BLOCKS - SHARE..BLOCKS;
        for part in [last.clone(), 0..SHARE] {
            if apart(&part, &plane) {
                return Ok(part);
            }
        }
        // The plane has everything. It must keep more than it asks for.
        let less = plane.start..last.start;
        let enough = (0..8)
            .map(|n| PLANE_LEVELS + 4 * n)
            .chain([PLANE_CHANGE_LEVEL])
            .map(|reg| self.read(reg))
            .all(|v| v & ON == 0 || (v & 0xfff) + 1 < less.len() as u32);
        if less.len() < 256 || !enough {
            return Err("no room in the display buffer");
        }
        let surface = self.read(PLANE_SURFACE);
        // The address is in bits 31:12. A P15s has bit 5 of SURFLIVE set.
        let shown = |live: u32| (surface ^ live) & !(PAGE as u32 - 1) == 0;
        if !shown(self.read(PLANE_LIVE)) {
            return Err("pending flip");
        }
        self.before = Some(value);
        self.write(PLANE_BUFFER, less.start | (less.end - 1) << 16);
        self.write(PLANE_SURFACE, surface);
        if self.frames() && shown(self.read(PLANE_LIVE)) {
            return Ok(last);
        }
        Err("the plane keeps its display buffer")
    }

    fn map(&mut self) -> Result<(), &'static str> {
        let count = super::execlists::PTE_COUNT;
        let ours = self.io.physical()..self.io.physical() + (PAGES * PAGE) as u64;
        let mut free = 0;
        let mut first = None;
        for i in 256..2 * count {
            if i == count {
                if first.is_some() {
                    break;
                }
                if !self.io.extend_ggtt() {
                    return Err("no GPU addresses");
                }
                free = 0;
            }
            let entry = self.io.pte(i);
            if entry == u64::MAX || entry & 1 != 0 && ours.contains(&(entry & !4095)) {
                return Err("unreadable address table");
            }
            free = if entry == 0 { free + 1 } else { 0 };
            if free == PAGES + 2 && first.is_none() {
                first = Some(i - PAGES); // one empty page on both sides
            }
        }
        let first = first.ok_or("no GPU addresses")?;
        self.base = (first * PAGE) as u32;
        for page in 0..PAGES {
            let entry = self.io.physical() + (page * PAGE) as u64 | 1;
            self.io.map(first + page, entry);
            self.mapped += 1;
            if self.io.pte(first + page) != entry {
                return Err("address table is read-only");
            }
        }
        self.io.write(INVALIDATE, 1);
        self.io.read(INVALIDATE);
        Ok(())
    }

    fn surface(&self) -> u32 {
        self.base + (self.slot * SLOT * PAGE) as u32
    }

    /// The address comes last, it makes the others count.
    fn update(&mut self) {
        let (x, y) = (self.at.0 - self.hot.0, self.at.1 - self.hot.1);
        self.write(CONTROL, if self.shown { self.control } else { 0 });
        self.write(POSITION, coordinate(y) << 16 | coordinate(x));
        self.write(BASE, self.surface());
    }

    fn start(&mut self, fb: &FramebufferInfo) -> Result<(), &'static str> {
        self.screen(fb)?;
        if !self.frames() {
            return Err("no frames");
        }
        self.map()?;
        (0..PAGES).for_each(|page| self.io.flush(page));
        let part = self.buffer()?;
        self.touched = true;
        // The level for normal operation. Without the others the memory never
        // sleeps longer than the pointer can bear.
        self.write(LEVELS, ON | part.len() as u32 / 2);
        for level in 1..8 {
            self.write(LEVELS + 4 * level, 0);
        }
        self.write(CHANGE_LEVEL, 0);
        self.write(BUFFER, part.start | (part.end - 1) << 16);
        self.write(HEIGHT, 0);
        self.shown = true;
        self.update();
        if !self.frames()
            || self.read(LIVE) & !4095 != self.surface()
            || self.read(CONTROL) & MODE != MODE
        {
            return Err("the display ignores it");
        }
        crate::serial_println!(
            "Intel pointer: pipe {}, address {:x}, buffer {}-{}, plane {:08x}",
            self.pipe,
            self.base,
            part.start,
            part.end - 1,
            self.read(PLANE_BUFFER)
        );
        Ok(())
    }
}

impl<H: LogicalIo> Drop for Overlay<H> {
    fn drop(&mut self) {
        if self.touched {
            self.shown = false;
            self.write(CONTROL, 0);
            self.write(BASE, 0);
            if !self.frames() || self.read(LIVE) != 0 {
                return self.io.retain_pages(); // perhaps still read
            }
        }
        if let Some(value) = self.before {
            let surface = self.read(PLANE_SURFACE);
            self.write(PLANE_BUFFER, value);
            self.write(PLANE_SURFACE, surface);
        }
        for page in 0..self.mapped {
            self.io.map(self.base as usize / PAGE + page, 0);
        }
        self.io.write(INVALIDATE, 1);
        self.io.read(INVALIDATE);
    }
}

impl<H: LogicalIo + Send> Pointer for Overlay<H> {
    fn define(&mut self, width: u32, height: u32, hot: (u32, u32), pixels: &[u32]) {
        let (width, height) = (width as usize, height as usize);
        if width == 0 || pixels.len() != width * height {
            return;
        }
        self.slot ^= 1;
        let first = self.slot * SLOT;
        for i in 0..SIDE * SIDE {
            let (x, y) = (i % SIDE, i / SIDE);
            let inside = x < width && y < height;
            let pixel = if inside { premultiply(pixels[y * width + x]) } else { 0 };
            self.io.store(first + i / 1024, i % 1024, pixel);
        }
        (first..first + SLOT).for_each(|page| self.io.flush(page));
        self.hot = (hot.0.min(63) as i32, hot.1.min(63) as i32);
        self.update();
    }

    fn place(&mut self, x: i32, y: i32) {
        self.at = (x, y);
        self.update();
    }

    fn show(&mut self, visible: bool) {
        self.shown = visible;
        self.update();
    }
}

pub(super) fn probe<H: LogicalIo + Send + 'static>(
    dev: &PciDevice,
    fb: &FramebufferInfo,
    io: H,
) -> Result<Box<dyn Pointer>, &'static str> {
    if !super::blt::gen9(dev.device_id) {
        return Err("only for Gen9");
    }
    let mut overlay = Overlay {
        io,
        pipe: 0,
        control: 0,
        base: 0,
        mapped: 0,
        touched: false,
        before: None,
        slot: 0,
        hot: (0, 0),
        at: (0, 0),
        shown: false,
    };
    overlay.start(fb)?;
    Ok(Box::new(overlay))
}

#[cfg(test)]
#[path = "../../../tests/graphics/intel_cursor.rs"]
mod tests;
