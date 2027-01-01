//! GPU command dispatch and framebuffer I/O.

use super::rect::Rect;
use super::Compositor;
use anyos_std::ipc;

// ── GPU Command Types ───────────────────────────────────────────────────────

pub(crate) const GPU_UPDATE: u32 = 1;
const GPU_RECT_FILL: u32 = 2;
const GPU_RECT_COPY: u32 = 3;
pub(crate) const GPU_CURSOR_MOVE: u32 = 4;
pub(crate) const GPU_CURSOR_SHOW: u32 = 5;
pub(crate) const GPU_DEFINE_CURSOR: u32 = 6;
// Multi-monitor cursor commands — the kernel forwards these to the
// per-output cursor methods on the GpuDriver trait.
pub(crate) const GPU_CURSOR_MOVE_OUTPUT: u32 = 11;
pub(crate) const GPU_CURSOR_SHOW_OUTPUT: u32 = 12;
pub(crate) const GPU_FLIP: u32 = 7;

impl Compositor {
    /// Recheck the mapping at startup and after each mode change.
    pub fn try_enable_gmr(&mut self) {
        self.hw_double_buffer = false;
        self.current_page = 0;
        self.prev_damage.clear();
        if self.back_buffer.direct() {
            return;
        }
        if let Some(size) = self.fb_pitch.checked_mul(self.page_height()).filter(|&n| n != 0) {
            if let page @ 3..=4 = ipc::gpu_register_backbuffer(0, size) {
                self.current_page = page - 3;
                self.hw_double_buffer = true;
                self.damage_all();
                return;
            }
        }
        if self.outputs.first().is_some_and(|o| o.rotation != 0) {
            return;
        }
        let ptr = self.back_buffer.as_ptr() as u64;
        let size = (self.back_buffer.len() * 4) as u32;
        let result = ipc::gpu_register_backbuffer(ptr, size);
        if result == 0 {
            self.gmr_active = true;
        }
    }

    pub fn enable_hw_cursor(&mut self) {
        self.hw_cursor = true;
        self.gpu_cmds
            .push([GPU_CURSOR_SHOW, 1, 0, 0, 0, 0, 0, 0, 0]);
    }

    pub fn has_hw_cursor(&self) -> bool {
        self.hw_cursor
    }

    pub fn move_hw_cursor(&mut self, x: i32, y: i32) {
        if self.hw_cursor {
            self.gpu_cmds
                .push([GPU_CURSOR_MOVE, x as u32, y as u32, 0, 0, 0, 0, 0, 0]);
        }
    }

    /// Multi-monitor: move the HW cursor on a specific output, with
    /// `x` / `y` in the output's *local* coordinates. The kernel
    /// forwards to `GpuDriver::move_cursor_for_output`.
    pub fn move_hw_cursor_on_output(&mut self, output_id: u32, x: i32, y: i32) {
        if self.hw_cursor {
            self.gpu_cmds.push([
                GPU_CURSOR_MOVE_OUTPUT,
                output_id,
                x as u32,
                y as u32,
                0,
                0,
                0,
                0,
                0,
            ]);
        }
    }

    /// Multi-monitor: show / hide the HW cursor on a specific output.
    /// Used by the compositor to make the cursor "follow" the user
    /// across output boundaries (hide on the previous output, show
    /// on the new one).
    pub fn set_hw_cursor_visible_on_output(&mut self, output_id: u32, visible: bool) {
        if self.hw_cursor {
            self.gpu_cmds.push([
                GPU_CURSOR_SHOW_OUTPUT,
                output_id,
                if visible { 1 } else { 0 },
                0,
                0,
                0,
                0,
                0,
                0,
            ]);
        }
    }

    /// Define HW cursor shape from ARGB pixel data.
    /// The pixel data must remain valid until flush_gpu() completes.
    pub fn define_hw_cursor(&mut self, w: u32, h: u32, hotx: u32, hoty: u32, pixels: &[u32]) {
        let ptr = pixels.as_ptr() as u64;
        let ptr_lo = ptr as u32;
        let ptr_hi = (ptr >> 32) as u32;
        let count = pixels.len() as u32;
        self.gpu_cmds.push([
            GPU_DEFINE_CURSOR,
            w,
            h,
            hotx,
            hoty,
            ptr_lo,
            ptr_hi,
            count,
            0,
        ]);
    }

    pub fn queue_gpu_update(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if !self.live_scanout || self.gmr_active {
            self.gpu_cmds.push([GPU_UPDATE, x, y, w, h, 0, 0, 0, 0]);
        }
    }

    pub fn flush_gpu(&mut self) {
        self.prepare_flush();
        if !self.gpu_cmds.is_empty() {
            Self::submit_cmds(&self.gpu_cmds);
            self.gpu_cmds.clear();
        }
    }

    /// Step 1 of the deferred-flush pattern: issue sfence for any VRAM writes done so far.
    ///
    /// Call this under the compositor lock after all compositing work is complete
    /// and before `drain_gpu_cmds()`. The sfence must happen while the lock is held
    /// (while the compositor still owns the VRAM write-combining buffers).
    pub fn prepare_flush(&mut self) {
        if self.vram_dirty && !self.gmr_active {
            #[cfg(target_arch = "x86_64")]
            unsafe {
                core::arch::asm!("sfence", options(nostack, preserves_flags));
            }
            #[cfg(target_arch = "aarch64")]
            unsafe {
                core::arch::asm!("dsb st", options(nostack, preserves_flags));
            }
            self.vram_dirty = false;
        }
    }

    /// Step 2 of the deferred-flush pattern: extract all pending GPU commands.
    ///
    /// Call this under the compositor lock after `prepare_flush()`.
    /// Reuse storage from the previous batch. An empty drain must leave
    /// the compositor's allocation intact (most IPC calls queue no commands).
    pub fn drain_gpu_cmds(&mut self, out: &mut alloc::vec::Vec<[u32; 9]>) {
        out.clear();
        if !self.gpu_cmds.is_empty() {
            core::mem::swap(out, &mut self.gpu_cmds);
        }
    }

    /// Step 3 of the deferred-flush pattern: submit pre-extracted GPU commands.
    ///
    /// Call this *outside* the compositor lock. `ipc::gpu_command()` may block
    /// briefly if the VirtIO GPU ring is full; keeping it outside the lock prevents
    /// the management thread from spinning (busy-wait on `acquire_lock()`) during
    /// that wait, which would waste 100% CPU and stall input processing.
    pub fn submit_cmds(cmds: &[[u32; 9]]) {
        // SYS_GPU_COMMAND caps each call. Never drop a trailing flip or
        // damage region when many clients present in the same frame.
        for batch in cmds.chunks(256) {
            ipc::gpu_command(batch);
        }
    }

    /// Keep CPU composition authoritative. Only offload a verified solid
    /// area or a pair of identical, disjoint rows of pixels. Reading the
    /// WC aperture to discover duplicates would be much slower than copying.
    pub(super) fn try_live_blit(&mut self, r: Rect) -> bool {
        let (w, h) = (r.width, r.height);
        if w < 64
            || h < 2
            || u64::from(w) * u64::from(h) < 32768
            || self.fb_pitch / 4 < self.fb_width
            || self.fb_ptr.is_null()
        {
            return false;
        }
        let (x, y) = (r.x as u32, r.y as u32);
        let stride = self.fb_width as usize;
        let row = |i: u32| {
            let p = (y + i) as usize * stride + x as usize;
            &self.back_buffer[p..p + w as usize]
        };
        let first = row(0)[0];
        let probes = [0, h / 2, h - 1];
        let solid = probes.iter().all(|&i| {
            let pixels = row(i);
            [0, w / 2, w - 1]
                .iter()
                .all(|&j| pixels[j as usize] == first)
        }) && (0..h).all(|i| row(i).iter().all(|&p| p == first));
        let cmd = if solid {
            [GPU_RECT_FILL, x, y, w, h, first, 0, 0, 1]
        } else if h % 2 == 0
            && row(0) == row(h / 2)
            && row(h / 2 - 1) == row(h - 1)
            && (1..h / 2 - 1).all(|i| row(i) == row(i + h / 2))
        {
            // Upload the first half once. The second half's source is
            // now known even if a cursor or overlay changed last frame.
            unsafe {
                super::scanout::copy_rotated_to_fb(
                    &self.back_buffer,
                    self.fb_width,
                    self.fb_height,
                    self.fb_ptr,
                    self.fb_pitch / 4,
                    0,
                    Rect::new(r.x, r.y, w, h / 2),
                );
            }
            self.vram_dirty = true;
            [GPU_RECT_COPY, x, y, x, y + h / 2, w, h / 2, 0, 1]
        } else {
            return false;
        };
        // Flush earlier CPU writes, including the freshly uploaded source.
        // On contention or a rejected/failed operation flush_region writes
        // the complete rectangle itself before publishing the frame.
        self.prepare_flush();
        match ipc::gpu_command(&[cmd]) {
            1 => true,
            u32::MAX => {
                self.live_blits = false;
                false
            }
            _ => false,
        }
    }

    /// Flush a region from back buffer to the visible framebuffer (no offset).
    pub fn flush_region_pub(&mut self, rect: &Rect) {
        self.flush_region(rect, 0);
    }

    /// Translate logical damage to native coordinates before GPU_UPDATE.
    pub(super) fn flush_visible_region(&mut self, rect: &Rect) {
        let physical = self.flush_region(rect, 0);
        if !physical.is_empty() {
            self.queue_gpu_update(
                physical.x as u32,
                physical.y as u32,
                physical.width,
                physical.height,
            );
        }
    }

    /// The cursor belongs to the same image as the layers under it.
    pub fn flush_cursor_region(&mut self, rect: &Rect) {
        if self.hw_double_buffer {
            self.compositing_damage.push(*rect);
        } else {
            self.flush_visible_region(rect);
            self.prepare_flush();
        }
    }
}
