//! Compositing — layer blending, shadow rendering, and damage-based recomposition.
//!
//! Performance-critical hot path. Key optimizations:
//!   - div255() bit trick replaces all `/ 255` divisions (~10x faster per blend)
//!   - shadow_blend() specialized for R=G=B=0 (halves multiplies)
//!   - Blur uses fixed-point reciprocal instead of `/ kernel`
//!   - Reusable scratch buffers (no per-frame heap allocations)
//!   - Exact opacity tests and four-pixel alpha blending
//!   - fill() for background clear (LLVM vectorizes to rep stosd)

use super::blend::{blend_row, blur_back_buffer_region, compute_shadow_cache, shadow_blend};
use super::gpu::GPU_FLIP;
use super::layer::{shadow_offset_y, shadow_spread, BlurCache, SHADOW_OFFSET_X};
use super::rect::Rect;
use super::Compositor;

impl Compositor {
    /// Collect damage from all dirty layers.
    /// Any dirty layer (visible or invisible) gets its bounds added as damage.
    /// This ensures that resized, moved, or content-updated layers always
    /// trigger recomposition of their region.
    fn collect_dirty_damage(&mut self) {
        for i in 0..self.layers.len() {
            if self.layers[i].dirty {
                self.layers[i].dirty = false;
                self.damage_above(i + 1, self.layers[i].damage_bounds());
            }
        }
    }

    /// Blur samples adjacent pixels. Rebuilding a cropped filter changes
    /// its boundary conditions and leaves old pixels just outside damage.
    /// Include the full visible filter input, including overlapping filters
    /// below it, before drawing any part of an invalid cache.
    fn expand_blur_damage(&mut self) {
        loop {
            let mut expanded = false;
            for rect in &mut self.damage {
                for layer in &self.layers {
                    if !layer.visible || layer.backdrop_radius() == 0 {
                        continue;
                    }
                    if layer.blur_cache.as_ref().is_some_and(|cache| {
                        cache.generation == self.blur_generation && cache.radius == layer.backdrop_radius()
                    }) {
                        continue;
                    }
                    let area = layer.backdrop_bounds().clip_to_screen(self.fb_width, self.fb_height);
                    if !rect.fully_contains(&area) && rect.intersect(&area).is_some() {
                        *rect = rect.union(&area);
                        expanded = true;
                    }
                }
            }
            if !expanded {
                break;
            }
            // A union can touch another filter, so re-check the compacted
            // rectangles. Each expansion fully includes at least one layer.
            let count = super::rect::compact_damage(&mut self.damage);
            self.damage.truncate(count);
        }
    }

    /// Merge damage rects if there are too many (prevents performance explosion).
    /// Uses a smarter two-pass strategy: first coalesce overlapping/adjacent rects,
    /// then fall back to full merge only if count still exceeds threshold.
    fn merge_damage_if_needed(&mut self) {
        if self.damage.len() <= 512 {
            return;
        }
        // Pass 1: Coalesce overlapping and nearby rects (within 32px gap).
        // Sort by Y then X for better spatial locality.
        self.damage
            .sort_unstable_by(|a, b| a.y.cmp(&b.y).then(a.x.cmp(&b.x)));
        // dedup_by passes the later element first. Retain the output
        // vec and its capacity, even during sustained high event rates.
        self.damage.dedup_by(|r, last| {
            if r.x <= last.right() + 32
                && r.y <= last.bottom() + 32
                && r.right() >= last.x - 32
                && r.y >= last.y - 32
            {
                *last = last.union(r);
                true
            } else {
                false
            }
        });

        // Pass 2: If still too many, fall back to full union (rare)
        if self.damage.len() > 512 {
            let merged = self.damage.iter().copied().reduce(|a, b| a.union(&b));
            self.damage.clear();
            if let Some(r) = merged {
                let clipped = r.clip_to_screen(self.fb_width, self.fb_height);
                if !clipped.is_empty() {
                    self.damage.push(clipped);
                }
            }
        }
    }

    /// Main compositing function. Composites all dirty regions.
    /// Returns `true` if any damage was processed (screen content changed).
    pub fn compose(&mut self) -> bool {
        #[cfg(not(test))]
        self.gpu_scene.begin();
        #[cfg(not(test))]
        self.update_glass();
        self.collect_dirty_damage();

        if self.damage.is_empty() {
            return false;
        }

        // Clip all damage to screen bounds in-place, remove empty rects
        let fb_w = self.fb_width;
        let fb_h = self.fb_height;
        for r in &mut self.damage {
            *r = r.clip_to_screen(fb_w, fb_h);
        }
        let count = super::rect::compact_damage(&mut self.damage);
        self.damage.truncate(count);
        self.merge_damage_if_needed();
        self.expand_blur_damage();

        if self.damage.is_empty() {
            return false;
        }

        // Swap damage into compositing_damage (avoids drain+collect heap allocation).
        // self.damage keeps its capacity for next frame's pushes.
        core::mem::swap(&mut self.damage, &mut self.compositing_damage);

        // A moved layer contributes old and new bounds like any other
        // damage. A separate VRAM copy would be overwritten by the
        // composited result, including translucent edges and occluders.
        // Standard SW compositing path
        let damage_len = self.compositing_damage.len();
        for i in 0..damage_len {
            let rect = self.compositing_damage[i];
            self.composite_rect(&rect);
        }

        if let Some(outline) = self.resize_outline {
            self.draw_outline_to_bb(&outline);
        }

        if self.hw_double_buffer {
            let back_offset = if self.current_page == 0 {
                self.page_height()
            } else {
                0
            };
            for i in 0..self.prev_damage.len() {
                let rect = self.prev_damage[i];
                // Consecutive animation frames often have identical bounds.
                if !self.compositing_damage.iter().take(12).any(|r| r.fully_contains(&rect)) {
                    self.flush_region(&rect, back_offset);
                }
            }
            for i in 0..self.compositing_damage.len() {
                let rect = self.compositing_damage[i];
                self.flush_region(&rect, back_offset);
            }
            self.gpu_cmds.push([GPU_FLIP, 0, 0, 0, 0, 0, 0, 0, 0]);
            self.current_page = 1 - self.current_page;
            // Move compositing_damage into prev_damage (swap to reuse allocation)
            core::mem::swap(&mut self.compositing_damage, &mut self.prev_damage);
            self.compositing_damage.clear();
        } else {
            for i in 0..self.compositing_damage.len() {
                let rect = self.compositing_damage[i];
                self.flush_visible_region(&rect);
            }
            self.compositing_damage.clear();
        }

        // Issue sfence for any VRAM writes done above.  The actual GPU command
        // submission (ipc::gpu_command) is intentionally deferred: callers that
        // hold the compositor lock must drain gpu_cmds and submit outside the
        // lock (via Desktop::compose_deferred + Compositor::submit_cmds) so that
        // a potentially-blocking kernel call never stalls the management thread.
        // For callers that do not use the deferred pattern, Desktop::compose()
        // calls flush_gpu() after this returns, which submits all queued commands.
        self.prepare_flush();
        true
    }

    /// Composite all layers within a damage rect into the back buffer.
    fn composite_rect(&mut self, rect: &Rect) {
        // A drop shadow carries no guarantee about the client's alpha.
        // Probe the actual damaged viewport of owned surfaces once.
        let opaque = self
            .layers
            .iter()
            .rposition(|layer| layer.covers_opaque(rect));
        // Rounded windows can expose lower layers at the corners even
        // when their entire central viewport is opaque. Avoid uploading
        // and reading back the whole scene for those narrow margins.
        #[cfg(not(test))]
        let transformed = self.gpu_scene.mesh_active();
        #[cfg(test)]
        let transformed = false;
        if !transformed && self.paint_opaque_center(rect, opaque) {
            return;
        }
        #[cfg(not(test))]
        if self.gpu_available() {
            let candidate = if self.gpu_scene.mesh_active() { None } else { opaque };
            if let Some(end) = self.try_gpu_region(*rect, candidate) {
                // A frosted layer above an animated window must sample the
                // transformed pixels. Continue on the CPU at that exact layer.
                self.paint_cpu(rect, end, self.layers.len(), None, false);
                return;
            }
        }
        self.paint_cpu(rect, opaque.unwrap_or(0), self.layers.len(), opaque, opaque.is_none());
    }

    fn paint_opaque_center(&mut self, rect: &Rect, opaque: Option<usize>) -> bool {
        const EDGE: u32 = 24;
        if rect.width < 512 || rect.height < 256 {
            return false;
        }
        if opaque.is_some_and(|i| self.layers[i].backdrop_radius() != 0) {
            return false;
        }
        let first = opaque.map_or(0, |i| i + 1);
        let center = Rect::new(rect.x + EDGE as i32, rect.y, rect.width - 2 * EDGE, rect.height);
        // Keep backdrop sampling on the original, unsplit damage region.
        let mut candidate = None;
        for i in (first..self.layers.len()).rev() {
            let layer = &self.layers[i];
            if !layer.visible || layer.damage_bounds().intersect(rect).is_none() {
                continue;
            }
            if layer.backdrop_radius() != 0 {
                return false;
            }
            if candidate.is_none() && layer.covers_opaque(&center) {
                candidate = Some(i);
            }
        }
        let Some(i) = candidate else { return false };
        let end = self.layers.len();
        self.paint_cpu(&center, i, end, Some(i), false);
        // A direct framebuffer can be sampled while we blend. Never publish
        // the wallpaper or the shadow as a temporary full-height side strip.
        // Backdrop filters were excluded above, so each strip is independent.
        let mut scratch = core::mem::take(&mut self.edge_pixels);
        let direct = self.back_buffer.direct();
        if direct {
            scratch.resize(EDGE as usize * rect.height as usize, 0);
        }
        for x in [rect.x, center.right()] {
            let edge = Rect::new(x, rect.y, EDGE, rect.height);
            if direct {
                self.paint_cpu_into(&edge, opaque.unwrap_or(0), end, opaque,
                    opaque.is_none(), Some(&mut scratch));
                for (row, pixels) in scratch.chunks_exact(EDGE as usize).enumerate() {
                    let start = (rect.y as usize + row) * self.fb_width as usize + x as usize;
                    self.back_buffer[start..start + pixels.len()].copy_from_slice(pixels);
                }
            } else {
                self.paint_cpu(&edge, opaque.unwrap_or(0), end, opaque, opaque.is_none());
            }
        }
        self.edge_pixels = scratch;
        true
    }

    pub(super) fn paint_cpu(&mut self, rect: &Rect, first: usize, end: usize,
        opaque: Option<usize>, clear: bool) {
        self.paint_cpu_into(rect, first, end, opaque, clear, None);
    }

    fn paint_cpu_into(&mut self, rect: &Rect, first: usize, end: usize,
        opaque: Option<usize>, clear: bool, mut strip: Option<&mut [u32]>) {
        let (ox, oy, bb_stride) = if strip.is_some() {
            (rect.x, rect.y, rect.width as usize)
        } else {
            (0, 0, self.fb_width as usize)
        };
        let rx = (rect.x - ox) as usize;
        let ry = (rect.y - oy) as usize;
        let rw = rect.width as usize;
        let rh = rect.height as usize;

        // Background fill — uses fill() which LLVM compiles to rep stosd (vectorized)
        if clear {
            let bb = strip.as_deref_mut().unwrap_or(&mut self.back_buffer);
            for row in 0..rh {
                let y = ry + row;
                if y >= self.fb_height as usize {
                    break;
                }
                let off = y * bb_stride + rx;
                let end = (off + rw).min(bb.len());
                bb[off..end].fill(0xFF1E1E1E);
            }
        }

        // Composite layers from base upward (skip everything below)
        let pitch_stride = (self.fb_pitch / 4) as usize;

        for li in first..end {
            if !self.layers[li].visible {
                continue;
            }

            // Early intersection test: skip layers that don't overlap this damage rect
            let layer_damage = self.layers[li].damage_bounds();
            if rect.intersect(&layer_damage).is_none() {
                continue;
            }

            // Draw shadow before the layer itself
            let has_shadow = self.layers[li].has_shadow;
            if has_shadow && opaque != Some(li) {
                self.draw_shadow_to_bb(rect, li, strip.as_deref_mut());
            }

            // Blur the back buffer behind this layer (frosted glass effect)
            let blur_radius = self.layers[li].backdrop_radius();
            if blur_radius > 0 {
                debug_assert!(strip.is_none());
                let lb = self.layers[li].backdrop_bounds();
                if let Some(blur_area) = rect.intersect(&lb) {
                    self.apply_blur_behind(rect, li, lb, blur_area, blur_radius);
                }
            }

            let layer_rect = self.layers[li].bounds();
            let layer_x = self.layers[li].x;
            let layer_y = self.layers[li].y;
            let layer_opaque = self.layers[li].opaque || opaque == Some(li);
            let is_vram = self.layers[li].is_vram;

            let (pixels_ptr, lp_len, lw): (*const u32, usize, usize) = if is_vram {
                let vram_y = self.layers[li].vram_y as usize;
                let ptr = unsafe { self.fb_ptr.add(vram_y * pitch_stride) as *const u32 };
                let len = self.layers[li].height as usize * pitch_stride;
                (ptr, len, pitch_stride)
            } else {
                let ps = self.layers[li].pixel_slice();
                (ps.as_ptr(), ps.len(), self.layers[li].width as usize)
            };

            if let Some(overlap) = rect.intersect(&layer_rect) {
                let sx = (overlap.x - layer_x) as usize;
                let sy = (overlap.y - layer_y) as usize;

                let layer_pixels = unsafe { core::slice::from_raw_parts(pixels_ptr, lp_len) };

                let w = overlap.width as usize;
                let bb = strip.as_deref_mut().unwrap_or(&mut self.back_buffer);
                for row in 0..overlap.height as usize {
                    let src = (sy + row) * lw + sx;
                    let dst = ((overlap.y - oy) as usize + row) * bb_stride + (overlap.x - ox) as usize;
                    let count = w
                        .min(lp_len.saturating_sub(src))
                        .min(bb.len().saturating_sub(dst));
                    if count == 0 {
                        continue;
                    }
                    let from = &layer_pixels[src..src + count];
                    let to = &mut bb[dst..dst + count];
                    if layer_opaque {
                        to.copy_from_slice(from);
                    } else {
                        blend_row(from, to);
                    }
                }
            }
        }
    }

    fn apply_blur_behind(
        &mut self,
        damage: &Rect,
        layer_idx: usize,
        layer_bounds: Rect,
        blur_area: Rect,
        radius: u32,
    ) {
        if self.copy_blur_cache_to_bb(layer_idx, blur_area) {
            return;
        }

        let layer_clip = layer_bounds.clip_to_screen(self.fb_width, self.fb_height);
        if !layer_clip.is_empty() && damage.fully_contains(&layer_clip) {
            self.rebuild_blur_cache(layer_idx, layer_clip, radius);
            if self.copy_blur_cache_to_bb(layer_idx, blur_area) {
                return;
            }
        }

        // A failed hardware draw must not blur a Dock that requested
        // no blur at all. Never paint a cropped rectangular substitute.
        if !self.layers[layer_idx].blur_behind {
            return;
        }

        // Fallback for partial first paints or changing below-content.
        let saved = self.layers[layer_idx].save_outside(&self.back_buffer, self.fb_width,
            blur_area, blur_area.x, blur_area.y);
        let mut blur_temp = core::mem::take(&mut self.blur_temp);
        blur_back_buffer_region(
            &mut self.back_buffer,
            self.fb_width,
            self.fb_height,
            blur_area.x,
            blur_area.y,
            blur_area.width,
            blur_area.height,
            radius,
            2,
            &mut blur_temp,
        );
        self.blur_temp = blur_temp;
        saved.restore(&mut self.back_buffer);
    }

    fn copy_blur_cache_to_bb(&mut self, layer_idx: usize, area: Rect) -> bool {
        let generation = self.blur_generation;
        let Some(cache) = self.layers[layer_idx].blur_cache.as_ref() else {
            return false;
        };
        if cache.generation != generation || cache.radius != self.layers[layer_idx].backdrop_radius() {
            return false;
        }
        let cache_rect = Rect::new(cache.x, cache.y, cache.width, cache.height);
        let Some(overlap) = area.intersect(&cache_rect) else {
            return false;
        };

        let bb_stride = self.fb_width as usize;
        let cache_stride = cache.width as usize;
        for row in 0..overlap.height as usize {
            let src_y = (overlap.y - cache.y) as usize + row;
            let src_x = (overlap.x - cache.x) as usize;
            let dst_y = overlap.y as usize + row;
            let dst_x = overlap.x as usize;
            let w = overlap.width as usize;
            let src = src_y * cache_stride + src_x;
            let dst = dst_y * bb_stride + dst_x;
            let safe = w
                .min(cache.pixels.len().saturating_sub(src))
                .min(self.back_buffer.len().saturating_sub(dst));
            if safe > 0 {
                let layer = &self.layers[layer_idx];
                let (l, r) = layer.surface_span((dst_y as i32 - layer.y) as u32);
                let offset = overlap.x - layer.x;
                let start = (l as i32 - offset).max(0) as usize;
                let end = safe.min((r as i32 - offset).max(0) as usize);
                if start < end {
                    self.back_buffer[dst + start..dst + end]
                        .copy_from_slice(&cache.pixels[src + start..src + end]);
                }
            }
        }
        true
    }

    fn rebuild_blur_cache(&mut self, layer_idx: usize, area: Rect, radius: u32) {
        let w = area.width as usize;
        let h = area.height as usize;
        if w == 0 || h == 0 {
            return;
        }

        if radius >= 8 && w.saturating_mul(h) >= 240_000 {
            self.rebuild_blur_cache_downsampled(layer_idx, area, radius);
            return;
        }

        let mut pixels = alloc::vec![0u32; w * h];
        let bb_stride = self.fb_width as usize;
        for row in 0..h {
            let src = (area.y as usize + row) * bb_stride + area.x as usize;
            let dst = row * w;
            let safe = w
                .min(self.back_buffer.len().saturating_sub(src))
                .min(pixels.len().saturating_sub(dst));
            if safe > 0 {
                pixels[dst..dst + safe].copy_from_slice(&self.back_buffer[src..src + safe]);
            }
        }

        let mut blur_temp = core::mem::take(&mut self.blur_temp);
        blur_back_buffer_region(
            &mut pixels,
            area.width,
            area.height,
            0,
            0,
            area.width,
            area.height,
            radius,
            2,
            &mut blur_temp,
        );
        self.blur_temp = blur_temp;

        self.publish_backdrop(layer_idx, area, radius, pixels);
    }

    fn rebuild_blur_cache_downsampled(&mut self, layer_idx: usize, area: Rect, radius: u32) {
        let w = area.width as usize;
        let h = area.height as usize;
        let dw = (w + 1) / 2;
        let dh = (h + 1) / 2;
        if dw == 0 || dh == 0 {
            return;
        }

        let mut small = alloc::vec![0u32; dw * dh];
        let bb_stride = self.fb_width as usize;
        for sy in 0..dh {
            for sx in 0..dw {
                let src_x = area.x as usize + sx * 2;
                let src_y = area.y as usize + sy * 2;
                let mut a = 0u32;
                let mut r = 0u32;
                let mut g = 0u32;
                let mut b = 0u32;
                let mut n = 0u32;
                for oy in 0..2 {
                    let y = src_y + oy;
                    if y >= area.y as usize + h || y >= self.fb_height as usize {
                        continue;
                    }
                    for ox in 0..2 {
                        let x = src_x + ox;
                        if x >= area.x as usize + w || x >= self.fb_width as usize {
                            continue;
                        }
                        let idx = y * bb_stride + x;
                        if idx >= self.back_buffer.len() {
                            continue;
                        }
                        let px = self.back_buffer[idx];
                        a += (px >> 24) & 0xFF;
                        r += (px >> 16) & 0xFF;
                        g += (px >> 8) & 0xFF;
                        b += px & 0xFF;
                        n += 1;
                    }
                }
                if n > 0 {
                    small[sy * dw + sx] =
                        ((a / n) << 24) | ((r / n) << 16) | ((g / n) << 8) | (b / n);
                }
            }
        }

        let mut blur_temp = core::mem::take(&mut self.blur_temp);
        blur_back_buffer_region(
            &mut small,
            dw as u32,
            dh as u32,
            0,
            0,
            dw as u32,
            dh as u32,
            radius.div_ceil(2),
            2,
            &mut blur_temp,
        );
        self.blur_temp = blur_temp;

        let mut pixels = alloc::vec![0u32; w * h];
        for y in 0..h {
            let sy = (y / 2).min(dh - 1);
            let sy1 = (sy + 1).min(dh - 1);
            let fy = (y & 1) as u32;
            for x in 0..w {
                let sx = (x / 2).min(dw - 1);
                let sx1 = (sx + 1).min(dw - 1);
                let fx = (x & 1) as u32;
                let c00 = small[sy * dw + sx];
                let c10 = small[sy * dw + sx1];
                let c01 = small[sy1 * dw + sx];
                let c11 = small[sy1 * dw + sx1];
                let top = mix_px(c00, c10, fx);
                let bot = mix_px(c01, c11, fx);
                pixels[y * w + x] = mix_px(top, bot, fy);
            }
        }

        self.publish_backdrop(layer_idx, area, radius, pixels);
    }

    /// Refract at output resolution even if the diffuse input used a
    /// downsampled blur. The source scene is still intact at this point.
    fn publish_backdrop(
        &mut self, layer_idx: usize, area: Rect, radius: u32, pixels: alloc::vec::Vec<u32>,
    ) {
        #[cfg(not(test))]
        let mut pixels = pixels;
        #[cfg(not(test))]
        if self.layers[layer_idx].glass.as_ref().is_some_and(|r| r.active.is_some())
            && !self.draw_glass(layer_idx, area, &mut pixels)
        {
            return;
        }
        self.layers[layer_idx].blur_cache = Some(BlurCache {
            pixels,
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            radius,
            generation: self.blur_generation,
        });
    }

    /// Draw a soft gradient shadow for a layer into the back buffer (within damage rect).
    /// Uses pre-baked alpha arrays (focused/unfocused) to skip per-pixel div255 multiply.
    fn draw_shadow_to_bb(&mut self, rect: &Rect, layer_idx: usize, strip: Option<&mut [u32]>) {
        let layer_id = self.layers[layer_idx].id;
        let layer_w = self.layers[layer_idx].width;
        let layer_h = self.layers[layer_idx].height;
        let lx = self.layers[layer_idx].x + SHADOW_OFFSET_X;
        let ly = self.layers[layer_idx].y + shadow_offset_y();
        let spread = shadow_spread();

        // Ensure shadow cache exists and matches current layer dimensions
        let needs_recompute = match &self.layers[layer_idx].shadow_cache {
            Some(c) => c.layer_w != layer_w || c.layer_h != layer_h,
            None => true,
        };
        if needs_recompute {
            let cache = compute_shadow_cache(layer_w, layer_h);
            self.layers[layer_idx].shadow_cache = Some(cache);
        }

        // Pick focused or unfocused pre-baked alpha array
        let is_focused = self.focused_layer_id == Some(layer_id);

        let shadow_rect = Rect::new(
            lx - spread,
            ly - spread,
            (layer_w as i32 + spread * 2) as u32,
            (layer_h as i32 + spread * 2) as u32,
        );

        if let Some(overlap) = rect.intersect(&shadow_rect) {
            let (ox, oy, bb_stride) = if strip.is_some() {
                (rect.x, rect.y, rect.width as usize)
            } else {
                (0, 0, self.fb_width as usize)
            };
            let shadow_ox = lx - spread;
            let shadow_oy = ly - spread;

            // Split borrow: read all layer data first, then take mutable ref to back_buffer
            let Some(cache) = self.layers[layer_idx].shadow_cache.as_ref() else {
                return;
            };
            let cache_w = cache.cache_w as usize;
            let alphas = if is_focused {
                &cache.focused_alphas
            } else {
                &cache.unfocused_alphas
            };
            let cache_alphas = alphas.as_ptr();
            let cache_len = alphas.len();

            // Interior skip: use the ACTUAL window rect (not the shadow's offset position).
            // With shadow_offset_y()>0, using the shadow offset would incorrectly skip
            // the 6px strip below the window where shadow should be visible.
            let win_abs_x0 = self.layers[layer_idx].x;
            let win_abs_y0 = self.layers[layer_idx].y;
            let win_abs_y1 = self.layers[layer_idx].y + layer_h as i32;

            let bb = strip.unwrap_or(&mut self.back_buffer);
            let bb_len = bb.len();

            for row in 0..overlap.height as usize {
                let py = overlap.y + row as i32;
                let cy = (py - shadow_oy) as usize;
                let cache_row_off = cy * cache_w;
                let bb_row_off = (py - oy) as usize * bb_stride;

                let ol_x0 = overlap.x;
                let ol_x1 = overlap.x + overlap.width as i32;
                let in_window_y = py >= win_abs_y0 && py < win_abs_y1;

                if in_window_y {
                    let (left, right) = self.layers[layer_idx].shadow_span((py - win_abs_y0) as u32);
                    let left_end = (win_abs_x0 + left as i32).min(ol_x1);
                    if ol_x0 < left_end {
                        Self::shadow_span(
                            bb,
                            bb_len,
                            bb_row_off, ox,
                            cache_alphas,
                            cache_len,
                            cache_row_off,
                            shadow_ox,
                            ol_x0,
                            left_end,
                        );
                    }
                    let right_start = (win_abs_x0 + right as i32).max(ol_x0);
                    if right_start < ol_x1 {
                        Self::shadow_span(
                            bb,
                            bb_len,
                            bb_row_off, ox,
                            cache_alphas,
                            cache_len,
                            cache_row_off,
                            shadow_ox,
                            right_start,
                            ol_x1,
                        );
                    }
                } else {
                    Self::shadow_span(
                        bb,
                        bb_len,
                        bb_row_off, ox,
                        cache_alphas,
                        cache_len,
                        cache_row_off,
                        shadow_ox,
                        ol_x0,
                        ol_x1,
                    );
                }
            }
        }
    }

    /// Process a horizontal span of shadow pixels with pre-baked alpha (no per-pixel div255 multiply).
    #[inline(always)]
    fn shadow_span(
        bb: &mut [u32],
        bb_len: usize,
        bb_row_off: usize,
        ox: i32,
        cache_alphas: *const u8,
        cache_len: usize,
        cache_row_off: usize,
        shadow_ox: i32,
        x_start: i32,
        x_end: i32,
    ) {
        for px in x_start..x_end {
            let cx = (px - shadow_ox) as usize;
            let cache_idx = cache_row_off + cx;
            if cache_idx >= cache_len {
                break;
            }
            let a = unsafe { *cache_alphas.add(cache_idx) } as u32;
            if a == 0 {
                continue;
            }
            let di = bb_row_off + (px - ox) as usize;
            if di < bb_len {
                bb[di] = shadow_blend(a, bb[di]);
            }
        }
    }

    /// Draw resize outline rectangle into back buffer.
    fn draw_outline_to_bb(&mut self, outline: &Rect) {
        let bb_stride = self.fb_width as usize;
        let color = 0xFF4A9EFF; // Blue outline
        let thickness = 2i32;

        // Top edge
        for t in 0..thickness {
            let y = outline.y + t;
            if y >= 0 && y < self.fb_height as i32 {
                for x in outline.x.max(0)..outline.right().min(self.fb_width as i32) {
                    let di = y as usize * bb_stride + x as usize;
                    if di < self.back_buffer.len() {
                        self.back_buffer[di] = color;
                    }
                }
            }
        }
        // Bottom edge
        for t in 0..thickness {
            let y = outline.bottom() - 1 - t;
            if y >= 0 && y < self.fb_height as i32 {
                for x in outline.x.max(0)..outline.right().min(self.fb_width as i32) {
                    let di = y as usize * bb_stride + x as usize;
                    if di < self.back_buffer.len() {
                        self.back_buffer[di] = color;
                    }
                }
            }
        }
        // Left edge
        for t in 0..thickness {
            let x = outline.x + t;
            if x >= 0 && x < self.fb_width as i32 {
                for y in outline.y.max(0)..outline.bottom().min(self.fb_height as i32) {
                    let di = y as usize * bb_stride + x as usize;
                    if di < self.back_buffer.len() {
                        self.back_buffer[di] = color;
                    }
                }
            }
        }
        // Right edge
        for t in 0..thickness {
            let x = outline.right() - 1 - t;
            if x >= 0 && x < self.fb_width as i32 {
                for y in outline.y.max(0)..outline.bottom().min(self.fb_height as i32) {
                    let di = y as usize * bb_stride + x as usize;
                    if di < self.back_buffer.len() {
                        self.back_buffer[di] = color;
                    }
                }
            }
        }
    }

    /// Alpha-blend the drag-image overlay onto the back buffer at the given
    /// screen position (pre-clipped to fb bounds; expects ARGB8888 source
    /// pixels). Used by the cross-window drag pipeline. Pixels with alpha=0
    /// are skipped.
    pub(crate) fn blend_drag_image(
        &mut self,
        pixels: *const u32,
        img_w: u32,
        img_h: u32,
        dst_x: i32,
        dst_y: i32,
    ) {
        if pixels.is_null() || img_w == 0 || img_h == 0 {
            return;
        }
        let bb_stride = self.fb_width as usize;
        for sy in 0..img_h as i32 {
            let py = dst_y + sy;
            if py < 0 || (py as u32) >= self.fb_height {
                continue;
            }
            for sx in 0..img_w as i32 {
                let px = dst_x + sx;
                if px < 0 || (px as u32) >= self.fb_width {
                    continue;
                }
                let src_off = (sy as usize) * (img_w as usize) + (sx as usize);
                let src = unsafe { *pixels.add(src_off) };
                let sa = (src >> 24) & 0xFF;
                if sa == 0 {
                    continue;
                }
                let di = py as usize * bb_stride + px as usize;
                if di >= self.back_buffer.len() {
                    continue;
                }
                if sa == 0xFF {
                    self.back_buffer[di] = src;
                } else {
                    let dst = self.back_buffer[di];
                    let inv = 255 - sa;
                    let sr = (src >> 16) & 0xFF;
                    let sg = (src >> 8) & 0xFF;
                    let sb = src & 0xFF;
                    let dr = (dst >> 16) & 0xFF;
                    let dg = (dst >> 8) & 0xFF;
                    let db = dst & 0xFF;
                    let r = ((sr * sa + dr * inv) / 255) & 0xFF;
                    let g = ((sg * sa + dg * inv) / 255) & 0xFF;
                    let b = ((sb * sa + db * inv) / 255) & 0xFF;
                    self.back_buffer[di] = 0xFF000000 | (r << 16) | (g << 8) | b;
                }
            }
        }
    }
}

fn mix_px(a: u32, b: u32, t: u32) -> u32 {
    if t == 0 {
        return a;
    }
    let ia = 2 - t;
    let aa = ((a >> 24) & 0xFF) * ia + ((b >> 24) & 0xFF) * t;
    let rr = ((a >> 16) & 0xFF) * ia + ((b >> 16) & 0xFF) * t;
    let gg = ((a >> 8) & 0xFF) * ia + ((b >> 8) & 0xFF) * t;
    let bb = (a & 0xFF) * ia + (b & 0xFF) * t;
    ((aa / 2) << 24) | ((rr / 2) << 16) | ((gg / 2) << 8) | (bb / 2)
}
