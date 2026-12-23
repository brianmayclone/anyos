// SPDX-License-Identifier: MIT
//! Legacy Intel BCS packets for a linear 32-bpp GGTT surface.
//! The queue owner must supply an exclusive, pinned GGTT scratch page and
//! a GGTT-addressed blit context. A GOP framebuffer alone provides neither.

use super::super::firmware::Blitter;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Encoding {
    Gen6_7,
    Wide,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Legacy {
    Sandy,
    Ivy,
    Haswell,
}

impl Legacy {
    pub(super) fn for_id(id: u16) -> Option<Self> {
        match id {
            0x0102 | 0x0106 | 0x010a | 0x0112 | 0x0116 | 0x0122 | 0x0126 => Some(Self::Sandy),
            0x0152 | 0x0156 | 0x015a | 0x0162 | 0x0166 | 0x016a => Some(Self::Ivy),
            // GT1/GT2 desktop and mobile, excluding eDRAM and SDV variants.
            0x0402 | 0x0406 | 0x0412 | 0x0416 | 0x0a02 | 0x0a06 | 0x0a0e | 0x0a12 | 0x0a16
            | 0x0a1e => Some(Self::Haswell),
            _ => None,
        }
    }
}

/// Skylake to Comet Lake, whose planes share one display buffer.
pub(super) fn gen9(id: u16) -> bool {
    Encoding::for_id(id).is_some() && matches!(id >> 8, 0x19 | 0x59 | 0x3e | 0x9b)
}

impl Encoding {
    // Only documented integrated variants. Never infer a packet format
    // from an arbitrary prefix, especially not for Xe and discrete devices.
    pub(super) fn for_id(id: u16) -> Option<Self> {
        match id {
            id if Legacy::for_id(id).is_some() => Some(Self::Gen6_7),
            0x1602 | 0x1606 | 0x160b | 0x160e | 0x1612 | 0x1616 | 0x161b | 0x161e | 0x1622
            | 0x1626 | 0x162b | 0x162e | 0x1902 | 0x1906 | 0x190b | 0x190e | 0x1912 | 0x1913
            | 0x1915 | 0x1916 | 0x1917 | 0x191b | 0x191e | 0x1921 | 0x1923 | 0x1926 | 0x1927
            | 0x192b | 0x1932 | 0x193b | 0x5902 | 0x5906 | 0x5908 | 0x590b | 0x590e | 0x5912
            | 0x5913 | 0x5915 | 0x5916 | 0x5917 | 0x591b | 0x591c | 0x591e | 0x5921 | 0x5923
            | 0x5926 | 0x5927 | 0x3e90 | 0x3e91 | 0x3e92 | 0x3e93 | 0x3e94 | 0x3e96 | 0x3e98
            | 0x3e99 | 0x3e9b | 0x3ea0 | 0x3ea1 | 0x3ea2 | 0x3ea3 | 0x3ea4 | 0x3ea5 | 0x3ea6
            | 0x3ea7 | 0x3ea8 | 0x3ea9 | 0x9b21 | 0x9b41 | 0x9ba2 | 0x9ba4 | 0x9ba5 | 0x9ba8
            | 0x9bc2 | 0x9bc4 | 0x9bc5 | 0x9bc6 | 0x9bc8 | 0x9be6 | 0x9bf6 => Some(Self::Wide),
            id if ice_lake(id) => Some(Self::Wide),
            _ => None,
        }
    }
}

pub(super) fn ice_lake(id: u16) -> bool {
    matches!(
        id,
        0x8a51 | 0x8a52 | 0x8a53 | 0x8a56 | 0x8a58 | 0x8a5a | 0x8a5c
    )
}

#[derive(Clone, Copy)]
pub(super) struct Surface {
    aperture: u64,
    base: u32,
    pitch: u32,
    width: u32,
    height: u32,
}

impl Surface {
    /// Translate the CPU aperture address, never truncate a physical address
    /// into a BLT operand. Caller verifies GGTT residency and linear tiling.
    pub(super) fn linear(
        bar: u64,
        aperture: u64,
        addr: u64,
        pitch: u32,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let base = addr.checked_sub(bar)?;
        let end = base.checked_add(u64::from(pitch) * u64::from(height))?;
        if bar == 0
            || !aperture.is_power_of_two()
            || bar % aperture != 0
            || bar.checked_add(aperture).is_none()
            || aperture > 1 << 32
            || base % 4096 != 0
            || end > aperture
            || width == 0
            || height == 0
            || height > 32767
            || pitch % 4 != 0
            || pitch > 32767
            || width > pitch / 4
        {
            return None;
        }
        Some(Self {
            aperture,
            base: base as u32,
            pitch,
            width,
            height,
        })
    }

    fn fits(self, x: u32, y: u32, w: u32, h: u32) -> bool {
        w != 0
            && h != 0
            && w <= self.width
            && h <= self.height
            && x <= self.width - w
            && y <= self.height - h
    }
}

/// One in-order submission at a time. The owner handles ring wrap, idle
/// checks, CPU/GPU coherency, and retaining the mappings on a timeout.
pub(super) trait Queue: Send {
    fn submit(&mut self, commands: &[u32]) -> bool;
    fn completed(&self) -> u32;
    fn scratch_pixel(&self, x: u32) -> u32;
    fn idle(&self) -> bool;
    fn micros(&self) -> u64;
}

pub(super) struct Engine<Q> {
    queue: Q,
    encoding: Encoding,
    surface: Surface,
    fence: u32,
    sequence: u32,
    ready: core::cell::Cell<bool>,
}

impl<Q: Queue> Engine<Q> {
    pub(super) fn probe(queue: Q, id: u16, surface: Surface, scratch: u32) -> Option<Self> {
        Self::probe_checked(queue, id, surface, scratch, surface.aperture).ok()
    }

    pub(super) fn probe_checked(
        queue: Q,
        id: u16,
        surface: Surface,
        scratch: u32,
        scratch_limit: u64,
    ) -> Result<Self, &'static str> {
        let encoding = Encoding::for_id(id).ok_or("unsupported BCS encoding")?;
        let end = u64::from(surface.base) + u64::from(surface.pitch) * u64::from(surface.height);
        if scratch == 0
            || scratch % 4096 != 0
            || u64::from(scratch) + 4096 > scratch_limit
            || (u64::from(scratch) < end && u64::from(scratch) + 4096 > u64::from(surface.base))
        {
            return Err("invalid scratch allocation");
        }
        if !queue.idle() {
            return Err("BCS not idle before self-test");
        }
        // Verify both operations off-screen. Keep fence and pixels on
        // separate cache lines within the driver's reserved scratch page.
        let mut engine = Self {
            queue,
            encoding,
            surface: Surface {
                aperture: scratch_limit,
                base: scratch,
                pitch: 64,
                width: 16,
                height: 1,
            },
            fence: scratch + 64,
            sequence: 0,
            ready: core::cell::Cell::new(false),
        };
        let pattern = !(engine.queue.scratch_pixel(0) | 1);
        let other = !pattern;
        for (x, expected) in [(0, pattern), (1, other)] {
            if !engine.execute(x, 0, 1, 1, expected, None) {
                return Err("scratch fill did not complete");
            }
            if engine.queue.scratch_pixel(x) != expected {
                return Err("scratch fill readback mismatch");
            }
        }
        if !engine.execute(1, 0, 1, 1, 0, Some((0, 0))) {
            return Err("scratch copy did not complete");
        }
        if engine.queue.scratch_pixel(1) != pattern {
            return Err("scratch copy readback mismatch");
        }
        engine.surface = surface;
        engine.ready.set(true);
        Ok(engine)
    }

    fn execute(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: u32,
        src: Option<(u32, u32)>,
    ) -> bool {
        let s = self.surface;
        if !s.fits(x, y, w, h) {
            return false;
        }
        if let Some((sx, sy)) = src {
            // Software memmove handles overlap without assuming a BLT direction.
            if !s.fits(sx, sy, w, h) || (sx.abs_diff(x) < w && sy.abs_diff(y) < h) {
                return false;
            }
        }
        let wide = self.encoding == Encoding::Wide;
        let mut cmd = [0u32; 14];
        let count = if src.is_some() {
            8 + 2 * wide as usize
        } else {
            6 + wide as usize
        };
        let (opcode, rop) = if src.is_some() {
            (0x53, 0xcc)
        } else {
            (0x50, 0xf0)
        };
        cmd[0] = 2 << 29 | opcode << 22 | 3 << 20 | (count as u32 - 2);
        cmd[1] = 3 << 24 | rop << 16 | s.pitch;
        cmd[2] = y << 16 | x;
        cmd[3] = (y + h) << 16 | (x + w);
        cmd[4] = s.base;
        let pos = 5 + wide as usize;
        if let Some((sx, sy)) = src {
            cmd[pos] = sy << 16 | sx;
            cmd[pos + 1] = s.pitch;
            cmd[pos + 2] = s.base;
        } else {
            cmd[pos] = color;
        }

        // MI_FLUSH_DW with a post-sync write to GGTT. Never accept the
        // previous value (including the first submission or sequence wrap).
        self.sequence = self.sequence.wrapping_add(1).max(1);
        if self.sequence == self.queue.completed() {
            self.sequence = self.sequence.wrapping_add(1).max(1);
        }
        cmd[count] = 0x26 << 23 | 1 << 14 | (1 + wide as u32);
        cmd[count + 1] = self.fence | 4;
        cmd[count + 2 + wide as usize] = self.sequence;
        let words = (count + 3 + wide as usize + 1) & !1; // MI_NOOP padding
        if self.queue.idle() && self.queue.submit(&cmd[..words]) {
            let start = self.queue.micros();
            for _ in 0..100_000 {
                if self.queue.completed() == self.sequence && self.queue.idle() {
                    return true;
                }
                if self.queue.micros().wrapping_sub(start) >= 5000 {
                    break;
                }
                core::hint::spin_loop();
            }
        }
        self.invalidate("BCS submission or completion lost")
    }

    fn invalidate(&self, reason: &'static str) -> bool {
        // Preserve the first cause. A failed scratch test is reported by
        // probe_checked, before the engine has ever been advertised.
        if self.ready.replace(false) {
            super::lost_blitter(reason);
        }
        false
    }
}

impl<Q: Queue> Blitter for Engine<Q> {
    fn ready(&self) -> bool {
        // FirmwareGpu can drop the queue here without calling execute.
        // Never resume the old lease if the original plane later reappears.
        self.ready.get()
            && (self.queue.idle() || self.invalidate("BCS queue or scanout ownership lost"))
    }
    fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) -> bool {
        self.ready.get() && self.execute(x, y, w, h, color, None)
    }
    fn copy(&mut self, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) -> bool {
        self.ready.get() && self.execute(dx, dy, w, h, 0, Some((sx, sy)))
    }
}

#[cfg(test)]
#[path = "../../../tests/graphics/intel_blt.rs"]
mod tests;
