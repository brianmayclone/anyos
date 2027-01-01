//! Screens beside the primary one: their place on the desktop, their mode
//! and how the layers are painted on them.

use super::*;

/// Rounds of the box filter behind frosted glass. Each one reaches one radius
/// further.
const BLUR_PASSES: u32 = 3;

/// One output (display) the compositor scans out to.
///
/// Output 0 ("primary") is mirrored by the inline `fb_ptr / fb_width /
/// fb_height / fb_pitch / back_buffer / damage` fields of `Compositor`
/// — that representation is kept untouched so the existing single-output
/// render fast paths keep working without refactoring risk. Outputs ≥ 1
/// live in `Compositor::outputs` and own their own framebuffer mapping
/// (`SYS_DISPLAY_MAP_FB(id)` returns a per-output VA at
/// 0x2000_0000 + id*64 MiB), back buffer, and damage.
///
/// `virtual_x / virtual_y` is the output's top-left position in the
/// global virtual desktop. Windows live in virtual coordinates; per
/// output we compute the visible sub-rectangle by intersecting each
/// window's bbox with `(virtual_x, virtual_y, fb_width, fb_height)`.
pub struct Output {
    pub id: u32,
    pub virtual_x: i32,
    pub virtual_y: i32,
    pub fb_ptr: *mut u32,
    pub fb_width: u32,
    pub fb_height: u32,
    pub fb_pitch: u32,
    pub back_buffer: Vec<u32>,
    /// Part of this screen that has to be painted again, in its own
    /// coordinates. Stays empty for the primary.
    pub damage: Rect,
    pub primary: bool,
    pub mirror_of: Option<u32>,

    /// HiDPI scale factor in percent (100 = 1.0x, 200 = 2.0x). Apps
    /// query this via the Screen API (`Screen::list().scale_percent`)
    /// to scale fonts / padding / hit-targets on a per-output basis.
    /// The compositor itself currently uses it only for diagnostic
    /// purposes — full DPI-aware widget rendering is a larger anyui
    /// pipeline change saved for a separate phase.
    pub scale_percent: u16,

    /// Rotation applied when copying the back buffer to the hardware
    /// framebuffer. 0 = no rotation, 1 = 90° CCW, 2 = 180°, 3 = 270°.
    /// The back buffer is composed in logical (rotated) dimensions —
    /// `fb_width × fb_height` here is the *logical* size, while the
    /// hardware scanout uses the panel's native landscape resolution.
    /// `flush_back_to_fb_with_rotation` performs the coordinate
    /// transform on copy.
    pub rotation: u8,
}

impl Output {
    /// Build the Output entry that mirrors the primary fields of the
    /// containing Compositor. Used at construction time so callers don't
    /// have to repeat the field list.
    pub(super) fn primary_view(fb_ptr: *mut u32, w: u32, h: u32, pitch: u32) -> Self {
        Self {
            id: 0,
            virtual_x: 0,
            virtual_y: 0,
            fb_ptr,
            fb_width: w,
            fb_height: h,
            fb_pitch: pitch,
            // Output 0's back_buffer / damage live in the legacy inline
            // fields for now; this entry's stay empty so we
            // never accidentally render into a duplicate buffer.
            back_buffer: Vec::new(),
            damage: Rect::new(0, 0, 0, 0),
            primary: true,
            mirror_of: None,
            scale_percent: 100,
            rotation: 0,
        }
    }
}

impl Compositor {
    /// Total virtual-desktop bounding box across every output.
    pub fn virtual_desktop_bounds(&self) -> (i32, i32, i32, i32) {
        if self.outputs.is_empty() {
            return (0, 0, self.fb_width as i32, self.fb_height as i32);
        }
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for o in &self.outputs {
            min_x = min_x.min(o.virtual_x);
            min_y = min_y.min(o.virtual_y);
            max_x = max_x.max(o.virtual_x + o.fb_width as i32);
            max_y = max_y.max(o.virtual_y + o.fb_height as i32);
        }
        (min_x, min_y, max_x, max_y)
    }

    /// Find the output whose rectangle contains `(vx, vy)` in virtual
    /// desktop coordinates. Returns the primary output when no output
    /// covers the point (e.g. a window dragged into a gap).
    pub fn output_at(&self, vx: i32, vy: i32) -> &Output {
        for o in &self.outputs {
            if vx >= o.virtual_x
                && vy >= o.virtual_y
                && vx < o.virtual_x + o.fb_width as i32
                && vy < o.virtual_y + o.fb_height as i32
            {
                return o;
            }
        }
        // Fallback: outputs[0] is always the primary.
        &self.outputs[0]
    }

    /// Re-walk the kernel-reported output list, dropping any output
    /// that no longer appears (monitor unplugged, profile-switched
    /// to fewer screens) and adding new ones at the right of the
    /// virtual desktop. Returns the list of output ids that vanished
    /// in this refresh so the desktop layer can reflow windows that
    /// were on those outputs.
    ///
    /// Keeps `outputs[0]` (the primary, mirroring the inline fb_*
    /// fields) intact — we never remove it because that's the
    /// kernel's boot-time scanout 0. Re-allocating its framebuffer
    /// from user CR3 would hit the same page-fault problem the
    /// boot-time setup was designed to dodge.
    pub fn refresh_outputs(&mut self) -> alloc::vec::Vec<u32> {
        let mut vanished: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
        let infos = anyos_std::display::list(16);
        // Index by id for quick lookup.
        let connected_ids: alloc::vec::Vec<u32> = infos
            .iter()
            .filter(|i| i.is_connected())
            .map(|i| i.id)
            .collect();

        // Secondary outputs own separate logical buffers. Primary mode
        // changes and rotation are handled together by resize_fb.
        // A new mode can bring new image memory, so map it again. A mirror
        // keeps its entry until it shows an image of its own.
        for o in self.outputs.iter_mut().skip(1) {
            if !infos.iter().any(|i| i.id == o.id && i.is_connected() && !i.is_mirror()) {
                continue;
            }
            let Some(fb) = anyos_std::display::map_fb(o.id) else {
                continue;
            };
            o.fb_ptr = fb.fb_addr as *mut u32;
            o.fb_pitch = fb.pitch;
            o.rotation = anyos_std::display::get_rotation(o.id) as u8;
            let (logical_w, logical_h) = if o.rotation == 1 || o.rotation == 3 {
                (fb.height, fb.width)
            } else {
                (fb.width, fb.height)
            };
            if (logical_w, logical_h) != (o.fb_width, o.fb_height) {
                o.fb_width = logical_w;
                o.fb_height = logical_h;
                o.back_buffer = alloc::vec![0u32; (logical_w * logical_h) as usize];
            }
            o.damage = Rect::new(0, 0, logical_w, logical_h);
        }

        // Pass 1: mark vanished and drop their outputs entry. Skip
        // outputs[0] (primary, never removed at runtime).
        let mut i = 1;
        while i < self.outputs.len() {
            if !connected_ids.iter().any(|&id| id == self.outputs[i].id) {
                vanished.push(self.outputs[i].id);
                self.outputs.remove(i);
            } else {
                i += 1;
            }
        }

        // Pass 2: add any newly connected output that isn't yet in
        // self.outputs. Same code path as init_secondary_outputs
        // (map_fb + zero + flush), just guarded by "not already
        // tracked". For now we re-stack the entire virtual desktop
        // left-to-right starting at 0 so positions stay sane after
        // an output is removed; a richer policy (preserve saved
        // virtual_x/y from confd) belongs in displayd.
        let mut next_x = self.fb_width as i32;
        for o in &self.outputs[1..] {
            // Account for outputs we still have so the new one
            // doesn't collide with them. (Sequential walk; works
            // because we only ever stack to the right.)
            next_x = next_x.max(o.virtual_x + o.fb_width as i32);
        }
        for info in infos.iter().skip(1) {
            if !info.is_connected() {
                continue;
            }
            if self.outputs.iter().any(|o| o.id == info.id) {
                continue;
            }
            let (w, h) = if info.current_w > 0 && info.current_h > 0 {
                (info.current_w, info.current_h)
            } else if info.preferred_w > 0 && info.preferred_h > 0 {
                (info.preferred_w, info.preferred_h)
            } else {
                continue;
            };
            let fb_info = match anyos_std::display::map_fb(info.id) {
                Some(f) => f,
                None => continue,
            };
            unsafe {
                let pixels = (fb_info.height as usize) * (fb_info.pitch as usize / 4);
                core::ptr::write_bytes(fb_info.fb_addr as *mut u32, 0, pixels);
            }
            let scale_percent = if fb_info.width >= 2560 { 200 } else { 100 };
            // The kernel-cached rotation determines whether logical
            // dimensions (the values the rest of the compositor sees as
            // fb_width/fb_height) match the hardware scanout (landscape)
            // or are the swapped portrait size.
            let rotation = anyos_std::display::get_rotation(info.id) as u8;
            let (logical_w, logical_h) = if rotation == 1 || rotation == 3 {
                (fb_info.height, fb_info.width)
            } else {
                (fb_info.width, fb_info.height)
            };
            self.outputs.push(Output {
                id: info.id,
                virtual_x: next_x,
                virtual_y: 0,
                fb_ptr: fb_info.fb_addr as *mut u32,
                fb_width: logical_w,
                fb_height: logical_h,
                fb_pitch: fb_info.pitch,
                back_buffer: alloc::vec![0u32; (logical_w * logical_h) as usize],
                damage: Rect::new(0, 0, logical_w, logical_h),
                primary: false,
                mirror_of: None,
                scale_percent,
                rotation,
            });
            let _ = anyos_std::display::flush(info.id, 0, 0, fb_info.width, fb_info.height);
            next_x += logical_w as i32;
            let _ = w;
            let _ = h;
        }

        vanished
    }

    /// Discover and map secondary outputs reported by the kernel.
    ///
    /// Called once after `Compositor::new()` and `register_compositor()`.
    /// Walks `SYS_DISPLAY_LIST`; for each connected output beyond index 0
    /// it issues `SYS_DISPLAY_MAP_FB(id)`, places the output to the right
    /// of the previous one in the virtual desktop, and pushes an `Output`
    /// entry. Any failure for a single output (mode not set, mapping
    /// rejected) is logged and skipped — the compositor stays usable
    /// with the outputs it could map.
    ///
    /// Layout policy here is deliberately minimal — "stack to the right
    /// of primary in scanout-id order". The richer policy (persisted
    /// per-EDID layout, drag-to-arrange, primary selection) lives in the
    /// future `displayd` daemon (phase 5); this is what the compositor
    /// uses as a sane bootstrap fallback when no displayd is running yet.
    pub fn init_secondary_outputs(&mut self) {
        let infos = anyos_std::display::list(16);
        if infos.len() <= 1 {
            return;
        }
        // Cursor for stacking: start to the right of output 0.
        let mut next_x = self.fb_width as i32;
        for info in infos.iter().skip(1) {
            if !info.is_connected() {
                continue;
            }
            // The kernel may report current_w/h as 0 for a connected but
            // never-set-up scanout. In that case fall back to the
            // preferred mode; if that's also missing, skip.
            let (w, h) = if info.current_w > 0 && info.current_h > 0 {
                (info.current_w, info.current_h)
            } else if info.preferred_w > 0 && info.preferred_h > 0 {
                (info.preferred_w, info.preferred_h)
            } else {
                anyos_std::println!(
                    "[compositor] output {} reports no usable mode; skipping",
                    info.id
                );
                continue;
            };

            let fb_info = match anyos_std::display::map_fb(info.id) {
                Some(f) => f,
                None => {
                    anyos_std::println!(
                        "[compositor] SYS_DISPLAY_MAP_FB failed for output {} ({}x{})",
                        info.id,
                        w,
                        h
                    );
                    continue;
                }
            };

            // Zero the secondary's framebuffer so we don't show garbage
            // until the first composite reaches it.
            unsafe {
                let pixels = (fb_info.height as usize) * (fb_info.pitch as usize / 4);
                core::ptr::write_bytes(fb_info.fb_addr as *mut u32, 0, pixels);
            }

            // HiDPI heuristic: > 2.5K wide is typically a 4K-ish HiDPI
            // panel; default to 200% scale so fonts/padding are usable.
            // Users can override via display.conf later.
            let scale_percent = if fb_info.width >= 2560 { 200 } else { 100 };
            let rotation = anyos_std::display::get_rotation(info.id) as u8;
            let (logical_w, logical_h) = if rotation == 1 || rotation == 3 {
                (fb_info.height, fb_info.width)
            } else {
                (fb_info.width, fb_info.height)
            };
            self.outputs.push(Output {
                id: info.id,
                virtual_x: next_x,
                virtual_y: 0,
                fb_ptr: fb_info.fb_addr as *mut u32,
                fb_width: logical_w,
                fb_height: logical_h,
                fb_pitch: fb_info.pitch,
                back_buffer: alloc::vec![0u32; (logical_w * logical_h) as usize],
                damage: Rect::new(0, 0, logical_w, logical_h),
                primary: false,
                mirror_of: None,
                scale_percent,
                rotation,
            });

            // Tell the kernel to flush the now-zeroed framebuffer so the
            // host immediately stops showing whatever splash QEMU painted.
            let _ = anyos_std::display::flush(info.id, 0, 0, fb_info.width, fb_info.height);

            anyos_std::println!(
                "[compositor] output {} active at virt=({},{}), logical {}x{} (rot={}, hw {}x{}), fb_va={:#x}",
                info.id,
                next_x,
                0,
                logical_w,
                logical_h,
                rotation,
                fb_info.width,
                fb_info.height,
                fb_info.fb_addr
            );

            next_x += logical_w as i32;
        }
    }

    /// Note a change for the screens beside the primary one.
    pub(super) fn damage_beside(&mut self, rect: Rect) {
        for o in self.outputs.iter_mut().skip(1) {
            let local = Rect::new(rect.x - o.virtual_x, rect.y - o.virtual_y, rect.width, rect.height);
            o.damage = o.damage.union(&local.clip_to_screen(o.fb_width, o.fb_height));
        }
    }

    /// Repaint the screens beside the primary one completely.
    pub(super) fn damage_all_beside(&mut self) {
        for o in self.outputs.iter_mut().skip(1) {
            o.damage = Rect::new(0, 0, o.fb_width, o.fb_height);
        }
    }

    /// The part to paint again on screen `oi`, in its own coordinates.
    ///
    /// Frosted glass is made from the picture around it. A part that touches
    /// such a layer grows until all of the glass and its surroundings are in.
    fn part_to_paint(&self, oi: usize) -> Rect {
        let o = &self.outputs[oi];
        let mut part = o.damage;
        loop {
            let before = part;
            for layer in &self.layers {
                if !layer.visible || !layer.blur_behind || layer.blur_radius == 0 {
                    continue;
                }
                let glass = layer.bounds();
                let reach = Rect::new(glass.x - o.virtual_x, glass.y - o.virtual_y, glass.width, glass.height)
                    .expand((layer.blur_radius * BLUR_PASSES) as i32)
                    .clip_to_screen(o.fb_width, o.fb_height);
                if part.intersect(&reach).is_some() {
                    part = part.union(&reach);
                }
            }
            if part == before {
                return part;
            }
        }
    }

    /// Paint what changed on the screens beside the primary one.
    ///
    /// Called after the primary `compose()` pass, which also collects the
    /// changes. A screen can need this although the primary shows nothing
    /// new. For each one the function fills the changed part of its
    /// back-buffer with the wallpaper, blits any visible layer that overlaps
    /// it (translated into the output's local coordinates), copies it into
    /// the output's framebuffer, and finally requests a per-output
    /// `SYS_DISPLAY_FLUSH`.
    ///
    /// The hardware cursor stays on the primary.
    pub fn render_secondary_outputs(&mut self) {
        // Desktop-background colour (matches the wallpaper "fill" used on
        // the primary while the wallpaper image is loading). Anything that
        // wants the actual wallpaper to extend across outputs needs the
        // background-layer rendering path duplicated here, which is a
        // separate piece of work.
        const BG: u32 = 0xFF1A1A2E;

        // Visual parity with the primary's composite_rect:
        //
        //   * windows with `has_shadow == true` get a drop shadow drawn
        //     before the layer pixels, by the same routine and from the
        //     same cached corners as on the primary.
        //
        //   * layer pixels already contain straight-alpha edge coverage,
        //     including dock surfaces with their own radius.
        // Hardware cursors remain primary-only.

        // We need read access to layers (immutable borrow on self.layers)
        // and write access to outputs[idx].back_buffer / fb_ptr. Split via
        // indices to avoid the borrow checker fighting us.
        let n_outputs = self.outputs.len();
        let n_layers = self.layers.len();

        for oi in 1..n_outputs {
            if self.outputs[oi].damage.is_empty() {
                continue;
            }
            let part = self.part_to_paint(oi);
            self.outputs[oi].damage = Rect::new(0, 0, 0, 0);
            let (ox, oy, ow, oh, fb_ptr, fb_pitch) = {
                let o = &self.outputs[oi];
                (
                    o.virtual_x,
                    o.virtual_y,
                    o.fb_width,
                    o.fb_height,
                    o.fb_ptr,
                    o.fb_pitch,
                )
            };
            // Reusable per-output back buffer.
            {
                let bb = &mut self.outputs[oi].back_buffer;
                if bb.len() != (ow * oh) as usize {
                    bb.resize((ow * oh) as usize, 0);
                }
            }

            // Background fill: prefer the wallpaper from the bg layer
            // (always layer 0) — nearest-neighbour-scaled to the
            // secondary output's resolution so the desktop image
            // appears on every monitor instead of just the primary.
            // Falls back to the desktop background colour when the
            // wallpaper hasn't been drawn into the layer yet (early
            // boot, or wallpaper image still loading).
            //
            let used_wallpaper = if !self.layers.is_empty() {
                let bg = &self.layers[0];
                let sw = bg.width as usize;
                let sh = bg.height as usize;
                if sw > 0
                    && sh > 0
                    && bg.pixels.len() == sw * sh
                    && bg.pixels.iter().any(|&p| (p & 0x00FF_FFFF) != 0)
                {
                    let bb = &mut self.outputs[oi].back_buffer;
                    let dst_w = ow as usize;
                    let dst_h = oh as usize;
                    for y in part.y as usize..part.bottom() as usize {
                        let sy = y * sh / dst_h;
                        let row_off = y * dst_w;
                        let src_off = sy * sw;
                        for x in part.x as usize..part.right() as usize {
                            let sx = x * sw / dst_w;
                            bb[row_off + x] = bg.pixels[src_off + sx] | 0xFF00_0000;
                        }
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if !used_wallpaper {
                for row in self.outputs[oi].back_buffer.chunks_exact_mut(ow as usize)
                    .skip(part.y as usize).take(part.height as usize)
                {
                    row[part.x as usize..part.right() as usize].fill(BG);
                }
            }

            // The same part in virtual coordinates.
            let screen = Rect::new(ox + part.x, oy + part.y, part.width, part.height);

            // Shadow, backdrop and pixels of one layer after the other, as on
            // the primary: a window casts its shadow on the windows below.
            for li in 0..n_layers {
                if used_wallpaper && li == 0 {
                    // Already drawn as the scaled background; skipping
                    // avoids a redundant primary-rect blit (would also
                    // be a clip no-op since bg is sized to the primary,
                    // but cheaper to short-circuit).
                    continue;
                }
                if !self.layers[li].visible {
                    continue;
                }
                if self.layers[li].has_shadow {
                    let layer = &self.layers[li];
                    let area = layer.shadow_bounds();
                    let part = layer.clip.map_or(Some(area), |clip| area.intersect(&clip));
                    if let Some(overlap) = part.and_then(|part| part.intersect(&screen)) {
                        let focused = self.focused_layer_id == Some(layer.id);
                        self.layers[li].prepare_shadow();
                        compositing::draw_shadow(&self.layers[li], focused, area, overlap,
                            &mut self.outputs[oi].back_buffer, ox, oy, ow as usize);
                    }
                }
                let layer = &self.layers[li];
                let lx = layer.x;
                let ly = layer.y;

                let Some(shown) = layer.bounds().intersect(&screen) else {
                    continue;
                };
                let (ix, iy) = (shown.x, shown.y);
                let (ix2, iy2) = (shown.right(), shown.bottom());
                let blur_behind = layer.blur_behind;
                let blur_radius = layer.blur_radius;

                // Blur the back-buffer region behind a frosted-glass
                // layer before we composite the layer itself on top.
                // Same algorithm the primary uses (two-pass H+V box
                // blur, 3 passes ≈ Gaussian); the existing
                // `blur_back_buffer_region` already takes the buffer
                // and stride as parameters so no refactor is needed.
                if blur_behind && blur_radius > 0 {
                    let bx = (ix - ox) as i32;
                    let by = (iy - oy) as i32;
                    let bw = (ix2 - ix) as u32;
                    let bh = (iy2 - iy) as u32;
                    let saved = layer.save_outside(&self.outputs[oi].back_buffer, ow,
                        Rect::new(ix, iy, bw, bh), bx, by);
                    blur::blur_back_buffer_region(
                        &mut self.outputs[oi].back_buffer,
                        ow,
                        oh,
                        bx,
                        by,
                        bw,
                        bh,
                        blur_radius,
                        BLUR_PASSES,
                        &mut self.blur_temp,
                    );
                    saved.restore(&mut self.outputs[oi].back_buffer);
                }

                // Source row of pixels = SHM-backed for shm layers,
                // owned Vec otherwise.
                let src_w = layer.width as usize;
                let src_pixels: *const u32 = if !layer.shm_ptr.is_null() {
                    layer.shm_ptr as *const u32
                } else if !layer.pixels.is_empty() {
                    layer.pixels.as_ptr()
                } else {
                    continue;
                };

                let opacity = layer.opacity as u32;
                let bb = &mut self.outputs[oi].back_buffer;
                let dst_stride = ow as usize;
                // Defensive cap: an owned-pixels layer with width*height
                // larger than the actual Vec size means the layer was
                // resized without the buffer being grown — reading past
                // the Vec on a raw ptr below would OOB into unmapped
                // memory and page-fault. SHM layers can't be capped here
                // without tracking the SHM size separately; we trust the
                // shm_ptr was registered for the full layer.width*height.
                let src_cap: usize = if layer.shm_ptr.is_null() {
                    layer.pixels.len()
                } else {
                    src_w.saturating_mul(layer.height as usize)
                };
                for vy in iy..iy2 {
                    let layer_local_y = vy - ly; // 0..layer_h
                    let dst_y = (vy - oy) as usize;
                    for vx in ix..ix2 {
                        let layer_local_x = vx - lx; // 0..layer_w
                        let dst_x = (vx - ox) as usize;
                        let dst_idx = dst_y * dst_stride + dst_x;
                        let src_idx = (layer_local_y as usize) * src_w + (layer_local_x as usize);
                        if src_idx >= src_cap {
                            continue;
                        }
                        let mut p = unsafe { core::ptr::read(src_pixels.add(src_idx)) };
                        if opacity < 255 {
                            p = super::blend::fade(p, opacity);
                        }

                        let a = p >> 24;
                        bb[dst_idx] = if a == 0 {
                            bb[dst_idx]
                        } else if (!layer.opaque || opacity < 255) && a < 255 {
                            let inv = 255 - a;
                            let dr = (bb[dst_idx] >> 16) & 0xFF;
                            let dg = (bb[dst_idx] >> 8) & 0xFF;
                            let db = bb[dst_idx] & 0xFF;
                            let sr = (p >> 16) & 0xFF;
                            let sg = (p >> 8) & 0xFF;
                            let sb = p & 0xFF;
                            let r = (sr * a + dr * inv) / 255;
                            let g = (sg * a + dg * inv) / 255;
                            let b = (sb * a + db * inv) / 255;
                            0xFF000000 | (r << 16) | (g << 8) | b
                        } else {
                            p | 0xFF000000
                        };
                    }
                }
            }

            // Flush back_buffer to per-output framebuffer. When the
            // output is rotated, ow/oh are the logical (rotated)
            // dimensions; the hardware scanout still wants its native
            // landscape layout, so we apply the transform during the
            // copy. Identity (rotation == 0) is the fast row-memcpy path.
            let rotation = self.outputs[oi].rotation;
            let shown = unsafe {
                let bb = &self.outputs[oi].back_buffer;
                let dst_stride_px = fb_pitch / 4;
                copy_rotated_to_fb(
                    bb, ow, oh, fb_ptr, dst_stride_px, rotation, part,
                )
            };

            // Tell the GPU to transfer + flush this output. The flush
            // rect is in hardware-pixel coordinates, after the rotation.
            let output_id = self.outputs[oi].id;
            let _ = anyos_std::display::flush(
                output_id, shown.x as u32, shown.y as u32, shown.width, shown.height,
            );
        }
    }
}
