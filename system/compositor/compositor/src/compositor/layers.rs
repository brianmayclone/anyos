//! The z-ordered list of layers: add, remove, move, resize, show.

use super::*;

impl Compositor {
    /// Add a new layer at the top of the z-order.
    pub fn add_layer(&mut self, x: i32, y: i32, w: u32, h: u32, opaque: bool) -> u32 {
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let pixels = vec![0u32; (w * h) as usize];
        self.layers.push(Layer {
            clip: None,
            id,
            x,
            y,
            width: w,
            height: h,
            pixels,
            shm_ptr: core::ptr::null_mut(),
            shm_id: 0,
            opaque,
            visible: true,
            has_shadow: false,
            rounded_frame: false,
            dirty: true,
            #[cfg(not(test))]
            glass: None,
            blur_behind: false,
            blur_radius: 0,
            blur_cache: None,
            shadow_cache: None,
            opacity: 255,
            is_vram: false,
            vram_y: 0,
            dpi_aware: false,
        });
        id
    }

    /// Add a new layer with pre-allocated pixels (avoids allocation under lock).
    pub fn add_layer_with_pixels(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        opaque: bool,
        pixels: Vec<u32>,
    ) -> u32 {
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        self.layers.push(Layer {
            clip: None,
            id,
            x,
            y,
            width: w,
            height: h,
            pixels,
            shm_ptr: core::ptr::null_mut(),
            shm_id: 0,
            opaque,
            visible: true,
            has_shadow: false,
            rounded_frame: false,
            dirty: true,
            #[cfg(not(test))]
            glass: None,
            blur_behind: false,
            blur_radius: 0,
            blur_cache: None,
            shadow_cache: None,
            opacity: 255,
            is_vram: false,
            vram_y: 0,
            dpi_aware: false,
        });
        id
    }

    /// Add a new layer backed by a shared memory region (SHM).
    /// The compositor reads pixels from the SHM pointer during compositing.
    pub fn add_shm_layer(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        opaque: bool,
        shm_id: u32,
        shm_ptr: *mut u32,
    ) -> u32 {
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        self.layers.push(Layer {
            clip: None,
            id,
            x,
            y,
            width: w,
            height: h,
            pixels: Vec::new(), // empty — not used for SHM layers
            shm_ptr,
            shm_id,
            opaque,
            visible: true,
            has_shadow: false,
            rounded_frame: false,
            dirty: true,
            #[cfg(not(test))]
            glass: None,
            blur_behind: false,
            blur_radius: 0,
            blur_cache: None,
            shadow_cache: None,
            opacity: 255,
            is_vram: false,
            vram_y: 0,
            dpi_aware: false,
        });
        id
    }

    /// Remove a layer by ID.
    pub fn remove_layer(&mut self, id: u32) {
        if let Some(idx) = self.layer_index(id) {
            self.push_damage(self.layers[idx].damage_bounds());
            let layer = &self.layers[idx];
            self.blur_generation = self.blur_generation.wrapping_add(1);
            // Free off-screen VRAM allocation if this was a VRAM-direct layer
            if layer.is_vram {
                if let Some(ref mut alloc) = self.vram_allocator {
                    alloc.free(id);
                }
            }
            self.layers.remove(idx);
        }
    }

    /// Add a new layer backed by VRAM-direct surface.
    /// The app writes directly to off-screen VRAM; compositor uses GPU RECT_COPY
    /// to blit to the visible framebuffer (zero CPU pixel copies for opaque windows).
    /// Returns `Some(layer_id)` on success, `None` if VRAM allocation fails.
    pub fn add_vram_layer(&mut self, x: i32, y: i32, w: u32, h: u32) -> Option<u32> {
        let alloc = self
            .vram_allocator
            .as_mut()?
            .alloc(w, h, self.next_layer_id)?;
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        self.layers.push(Layer {
            clip: None,
            id,
            x,
            y,
            width: w,
            height: h,
            pixels: Vec::new(), // not used — app writes to VRAM directly
            shm_ptr: core::ptr::null_mut(),
            shm_id: 0,
            opaque: true, // VRAM surfaces are always opaque (GPU RECT_COPY)
            visible: true,
            has_shadow: false,
            rounded_frame: false,
            dirty: true,
            #[cfg(not(test))]
            glass: None,
            blur_behind: false,
            blur_radius: 0,
            blur_cache: None,
            shadow_cache: None,
            opacity: 255,
            is_vram: true,
            vram_y: alloc.vram_y,
            dpi_aware: false,
        });
        Some(id)
    }

    /// Initialize the off-screen VRAM allocator (called after GPU accel is enabled).
    pub fn init_vram_allocator(&mut self, vram_total: u32) {
        if vram_total > self.fb_pitch * self.fb_height {
            self.vram_allocator = Some(VramAllocator::new(
                self.fb_pitch,
                self.fb_height,
                vram_total,
            ));
        }
    }

    /// Whether VRAM-direct surfaces are available.
    pub fn has_vram_surfaces(&self) -> bool {
        self.vram_allocator.is_some()
    }

    /// Get the VRAM Y-offset for a layer (for RECT_COPY source).
    pub fn vram_layer_y(&self, layer_id: u32) -> Option<u32> {
        self.layers
            .iter()
            .find(|l| l.id == layer_id && l.is_vram)
            .map(|l| l.vram_y)
    }

    /// Get layer index by ID.
    pub fn layer_index(&self, id: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    /// Get immutable reference to a layer.
    pub fn get_layer(&self, id: u32) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// Get mutable reference to a layer.
    pub fn get_layer_mut(&mut self, id: u32) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// Get mutable reference to a layer's pixel buffer.
    pub fn layer_pixels(&mut self, id: u32) -> Option<&mut Vec<u32>> {
        self.layers
            .iter_mut()
            .find(|l| l.id == id)
            .map(|l| &mut l.pixels)
    }

    /// Move a layer to a new position.
    pub fn move_layer(&mut self, id: u32, new_x: i32, new_y: i32) {
        if let Some(idx) = self.layer_index(id) {
            // Give drag/move damage a 1px safety margin. Some window chrome and
            // shadow edges use anti-aliased pixels right at the boundary, and a
            // strict old/new bounds update can otherwise leave thin stale traces
            // behind until another damage pass repaints them.
            let old_bounds = self.layers[idx].damage_bounds().expand(1);
            self.layers[idx].x = new_x;
            self.layers[idx].y = new_y;
            self.layers[idx].blur_cache = None;
            let new_bounds = self.layers[idx].damage_bounds().expand(1);

            self.damage_above(idx + 1, old_bounds);
            self.damage_above(idx + 1, new_bounds);
        }
    }

    /// Show only the part of a layer inside `clip`. Damages both areas.
    pub(crate) fn clip_layer(&mut self, id: u32, clip: Option<Rect>) {
        if let Some(idx) = self.layer_index(id) {
            let old = self.layers[idx].damage_bounds();
            self.layers[idx].clip = clip;
            let new = self.layers[idx].damage_bounds();
            self.damage_above(idx + 1, old);
            self.damage_above(idx + 1, new);
        }
    }

    /// Insert the new shell surface above the wallpaper, even when apps
    /// finished launching before the desktop service. The first present
    /// will publish damage once the surface is ready.
    pub(crate) fn above_wallpaper(&mut self, id: u32, background: u32) {
        if let (Some(pos), Some(bg)) = (self.layer_index(id), self.layer_index(background)) {
            if pos > bg + 1 {
                let layer = self.layers.remove(pos);
                self.layers.insert(bg + 1, layer);
            }
        }
    }

    /// Put a layer directly under another one.
    pub(crate) fn place_below(&mut self, id: u32, other: u32) {
        let Some(from) = self.layer_index(id) else { return };
        let layer = self.layers.remove(from);
        let to = self.layer_index(other).unwrap_or(self.layers.len());
        self.layers.insert(to, layer);
        self.blur_generation = self.blur_generation.wrapping_add(1);
        self.push_damage(self.layers[to].damage_bounds());
    }

    /// Fade a layer together with its shadow. The caller moves it separately.
    pub(crate) fn set_layer_opacity(&mut self, id: u32, opacity: u8) {
        if let Some(idx) = self.layer_index(id) {
            if self.layers[idx].opacity != opacity {
                self.layers[idx].opacity = opacity;
                self.blur_generation = self.blur_generation.wrapping_add(1);
                self.push_damage(self.layers[idx].damage_bounds());
            }
        }
    }

    /// Bring a layer to the top of the z-order.
    pub fn raise_layer(&mut self, id: u32) {
        if let Some(idx) = self.layer_index(id) {
            if idx < self.layers.len() - 1 {
                let layer = self.layers.remove(idx);
                let bounds = layer.damage_bounds();
                self.layers.push(layer);
                self.blur_generation = self.blur_generation.wrapping_add(1);
                self.push_damage(bounds);
            }
        }
    }

    /// Set the focused layer (gets stronger shadow).
    pub fn set_focused_layer(&mut self, id: Option<u32>) {
        if self.focused_layer_id != id {
            self.blur_generation = self.blur_generation.wrapping_add(1);
            // Damage old and new focused layers (shadow intensity changed)
            if let Some(old_id) = self.focused_layer_id {
                if let Some(idx) = self.layer_index(old_id) {
                    let bounds = self.layers[idx].damage_bounds();
                    self.push_damage(bounds);
                }
            }
            if let Some(new_id) = id {
                if let Some(idx) = self.layer_index(new_id) {
                    let bounds = self.layers[idx].damage_bounds();
                    self.push_damage(bounds);
                }
            }
            self.focused_layer_id = id;
        }
    }

    /// Set layer visibility.
    pub fn set_layer_visible(&mut self, id: u32, visible: bool) {
        if let Some(idx) = self.layer_index(id) {
            if self.layers[idx].visible != visible {
                self.layers[idx].visible = visible;
                self.layers[idx].blur_cache = None;
                self.damage_above(idx + 1, self.layers[idx].damage_bounds());
            }
        }
    }

    /// Mark a layer as dirty (needs recomposition).
    pub fn mark_layer_dirty(&mut self, id: u32) {
        if let Some(idx) = self.layer_index(id) {
            self.layers[idx].dirty = true;
        }
    }

    /// Resize a layer (reallocates pixel buffer, preserving old content).
    pub fn resize_layer(&mut self, id: u32, new_w: u32, new_h: u32) {
        if let Some(idx) = self.layer_index(id) {
            let old_w = self.layers[idx].width;
            let old_h = self.layers[idx].height;

            if old_w == new_w && old_h == new_h {
                return;
            }

            let old_bounds = self.layers[idx].damage_bounds();
            self.push_damage(old_bounds);

            // Preserve old content — copy existing pixels into the new buffer
            // so the previous frame stays visible until the app redraws.
            // Newly exposed regions (right/bottom) are filled with a dark
            // background color to avoid transparent/black gaps.
            let bg = 0xFF1E_1E1E_u32; // dark neutral background
            let mut new_pixels = vec![bg; (new_w * new_h) as usize];
            let copy_w = old_w.min(new_w) as usize;
            let copy_h = old_h.min(new_h) as usize;
            let old_pixels = &self.layers[idx].pixels;
            for y in 0..copy_h {
                let src_off = y * old_w as usize;
                let dst_off = y * new_w as usize;
                new_pixels[dst_off..dst_off + copy_w]
                    .copy_from_slice(&old_pixels[src_off..src_off + copy_w]);
            }

            self.layers[idx].width = new_w;
            self.layers[idx].height = new_h;
            self.layers[idx].pixels = new_pixels;
            self.layers[idx].shadow_cache = None;
            self.layers[idx].blur_cache = None;
            self.blur_generation = self.blur_generation.wrapping_add(1);
            self.layers[idx].dirty = true;
        }
    }
}
