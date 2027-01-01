//! Textured composition and per-layer mesh transforms. Back-buffer contents
//! stay authoritative for capture, cursors and fallbacks. Only publish a
//! complete draw after successful readback of *all* its pixels.
use super::card::Renderer;
use super::{Compositor, Layer, Rect};
use alloc::vec::Vec;
use anyos_std::sys::uptime_ms;
use libgpu::{Device2d, Strip, Vertex};

const MAX_CACHED_PIXELS: usize = 16 * 1024 * 1024;
const MAX_TARGET: usize = 4096 * 2160;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Clear,
    Overlay(super::pointer::Kind),
    Pixels(u32),
    Blur(u32),
    Shadow(u32, bool, u64),
}

struct CardPass<'a> {
    fb: *mut u32,
    pitch: u32,
    // A backdrop includes the shadow of the last layer, but neither
    // that layer's contents nor anything floating above the scene.
    pointer: Option<&'a super::pointer::Pointer>,
}

struct Texture {
    source: Source,
    w: u32,
    h: u32,
    key: u32,
    handle: u32,
    snapshot: Vec<u32>,
    used: bool,
}

pub(super) struct Scene {
    pub(super) discovery: super::card::Discovery,
    pub(super) device: Option<Renderer>,
    mesh: Option<(u32, Vec<[f32; 4]>)>,
    frame_us: Option<u32>,
    complete: bool,
    pub(crate) switched: bool,
    textures: Vec<Texture>,
    next_key: u32,
    vertices: Vec<Vertex>,
    strips: Vec<Strip>,
    pixels: Vec<u32>,
    draws: u32,
    mesh_draws: u32,
    uploads: u32,
    patches: u32,
}

impl Scene {
    pub fn new() -> Self {
        let device = Device2d::open().map(Renderer::Native);
        if device.is_some() {
            anyos_std::println!("compositor: GPU source-over pixel test passed");
        }
        Self {
            discovery: Default::default(),
            device,
            mesh: None,
            frame_us: None,
            complete: false,
            switched: false,
            textures: Vec::new(),
            next_key: 3,
            vertices: Vec::new(),
            strips: Vec::new(),
            pixels: Vec::new(),
            draws: 0,
            mesh_draws: 0,
            uploads: 0,
            patches: 0,
        }
    }

    pub(super) fn reset(&mut self, device: Option<Renderer>) {
        self.switched |= device.as_ref().is_some_and(Renderer::uses_vulkan);
        self.device = device;
        self.textures.clear();
        self.mesh = None;
        self.frame_us = None;
        self.complete = false;
    }

    pub(super) fn begin(&mut self) {
        if let Some(device) = self.device.as_mut() {
            device.begin();
        }
        self.frame_us = None;
        self.complete = false;
    }

    // Secondary passes can touch disjoint parts of the scene. Retain
    // textures between dirty rectangles and drop unused layers on removal.
    fn trim(&mut self, layers: &[Layer]) {
        let Some(device) = self.device.as_mut() else {
            return;
        };
        let mut budget = MAX_CACHED_PIXELS;
        self.textures.retain_mut(|t| {
            let exists = match t.source {
                Source::Shadow(id, ..) | Source::Pixels(id) | Source::Blur(id) => {
                    layers.iter().any(|l| l.visible && l.id == id)
                }
                _ => t.used,
            };
            let n = t.w as usize * t.h as usize;
            if !exists || (!t.used && (budget < n || matches!(t.source, Source::Shadow(..)))) {
                device.release(t.key);
                return false;
            }
            budget = budget.saturating_sub(n);
            t.used = false;
            true
        });
    }

    pub(super) fn mesh_active(&self) -> bool {
        self.mesh.is_some()
    }

    fn transformed(&self, id: u32) -> bool {
        self.mesh.as_ref().is_some_and(|(target, _)| id == *target)
    }

    fn eligible(&self, area: Rect, layers: &[Layer]) -> bool {
        if self.device.is_none() {
            return false;
        }
        // Leave small updates and opaque client blits in cacheable memory.
        // On a virtual GPU they cost less than the readback round trip.
        if self.mesh.is_none() && area.width.saturating_mul(area.height) < 128 * 128 {
            return false;
        }
        let mut useful = self.mesh.is_some();
        let mut budget = 0usize;
        for layer in layers.iter().filter(|l| l.visible) {
            if !self.transformed(layer.id) && area.intersect(&layer.damage_bounds()).is_none() {
                continue;
            }
            // Fades change every pixel of a texture, and a clipped layer shows
            // only a part of it. The CPU blends them.
            if layer.opacity < 255
                || layer.clip.is_some()
                || layer.is_vram
                || !layer.shm_ptr.is_null()
                || layer.width == 0
                || layer.height == 0
            {
                return false;
            }
            let n = layer.width as usize * layer.height as usize;
            if layer.pixels.len() != n || n > MAX_TARGET {
                return false;
            }
            budget = budget.saturating_add(n);
            if layer.has_shadow {
                let b = layer.shadow_bounds();
                let n = b.width as usize * b.height as usize;
                if n > MAX_TARGET {
                    return false;
                }
                budget = budget.saturating_add(n);
            }
            // The lens uses the same device, but requires a complete capture
            // of lower layers first. Do not bypass its rounded coverage.
            if layer.glass.as_ref().is_some_and(|r| r.active.is_some()) {
                return false;
            }
            if layer.blur_behind && layer.blur_radius > 0 {
                budget = budget.saturating_add(n);
            }
            if budget > MAX_CACHED_PIXELS {
                return false;
            }
            useful |= !layer.opaque || layer.has_shadow;
        }
        useful
    }

    /// Retain the uploaded image across moves and repeated animation frames.
    /// The layer's owned pixels are the source of truth even if an old caller
    /// edited them directly without going through a damage-generation counter.
    fn texture(&mut self, source: Source, bounds: Rect, area: Rect, pixels: &[u32]) -> Option<u32> {
        let (w, h) = (bounds.width, bounds.height);
        if w.checked_mul(h)? as usize != pixels.len() {
            return None;
        }
        let device = self.device.as_mut()?;
        if let Some(i) = self.textures.iter().position(|t| t.source == source) {
            let item = &mut self.textures[i];
            if item.w == w && item.h == h {
                // One-to-one quads sample only their visible texels. Meshes
                // can sample the entire source, including previously hidden edits.
                if !matches!(source, Source::Shadow(..)) {
                    if let Some(delta) =
                        super::rect::changed_samples(&item.snapshot, pixels, bounds, area)
                    {
                        let rect = libgpu::Update2d {
                            width: w,
                            height: h,
                            x: delta.x as u32,
                            y: delta.y as u32,
                            w: delta.width,
                            h: delta.height,
                        };
                        if device.prefers_rect(&rect) {
                            if !device.replace_rect(item.handle, pixels, &rect) {
                                return None;
                            }
                            for y in rect.y..rect.y + rect.h {
                                let start = (y * w + rect.x) as usize;
                                let end = start + rect.w as usize;
                                item.snapshot[start..end].copy_from_slice(&pixels[start..end]);
                            }
                            self.patches = self.patches.wrapping_add(1);
                        } else {
                            if !device.replace(item.handle, pixels, w, h) {
                                return None;
                            }
                            item.snapshot.copy_from_slice(pixels);
                        }
                        self.uploads = self.uploads.wrapping_add(1);
                    }
                }
                item.used = true;
                return Some(item.handle);
            }
            device.release(item.key);
            self.textures.swap_remove(i);
        }
        let key = self.next_key;
        self.next_key = key.wrapping_add(1).max(3);
        let mut snapshot = Vec::new();
        if !matches!(source, Source::Shadow(..)) {
            snapshot.try_reserve_exact(pixels.len()).ok()?;
            snapshot.extend_from_slice(pixels);
        }
        let handle = device.upload(key, pixels, w, h);
        if handle == 0 {
            return None;
        }
        self.uploads = self.uploads.wrapping_add(1);
        self.textures.push(Texture {
            source,
            w,
            h,
            key,
            handle,
            snapshot,
            used: true,
        });
        Some(handle)
    }

    /// Keep a full snapshot for the driver but read only the exposed
    /// part of a shared window. Meshes have no one-to-one source mapping.
    fn window_patch(
        &mut self,
        index: usize,
        bounds: Rect,
        clip: Rect,
        pixels: &[u32],
    ) -> Option<u32> {
        let t = &mut self.textures[index];
        let stride = t.w as usize;
        let width = clip.width as usize;
        let x = (clip.x - bounds.x) as usize;
        let y = (clip.y - bounds.y) as usize;
        let start = y * stride;
        let end = start + stride * clip.height as usize;
        let rows = t.snapshot[start..end]
            .chunks_exact(stride)
            .map(|row| &row[x..x + width])
            .zip(pixels.chunks_exact(width));
        if let Some(delta) = super::rect::diff_rows(rows, width) {
            let rect = libgpu::Update2d {
                width: t.w,
                height: t.h,
                x: x as u32 + delta.x as u32,
                y: y as u32 + delta.y as u32,
                w: delta.width,
                h: delta.height,
            };
            for (dst, src) in t.snapshot[start..end]
                .chunks_exact_mut(stride)
                .zip(pixels.chunks_exact(width))
            {
                dst[x..x + width].copy_from_slice(src);
            }
            if !self
                .device
                .as_mut()?
                .replace_rect(t.handle, &t.snapshot, &rect)
            {
                return None;
            }
            self.patches = self.patches.wrapping_add(1);
            self.uploads = self.uploads.wrapping_add(1);
        }
        t.used = true;
        Some(t.handle)
    }

    fn shadow(&mut self, layer: &mut Layer, focused: bool) -> Option<u32> {
        let b = layer.shadow_bounds();
        // Resizing is not the only way a borderless silhouette can change.
        let mut shape = u64::from(layer.opacity);
        for row in 0..layer.height {
            let (left, right) = layer.shadow_span(row);
            shape = shape.wrapping_mul(0x100000001b3) ^ ((left as u64) << 32 | right as u64);
        }
        shape = shape.wrapping_mul(0x100000001b3) ^ layer.shadow_style().light as u64;
        let source = Source::Shadow(layer.id, focused, shape);
        if let Some(t) = self
            .textures
            .iter_mut()
            .find(|t| t.source == source && t.w == b.width && t.h == b.height)
        {
            t.used = true;
            return Some(t.handle);
        }
        layer.prepare_shadow();
        let cache = layer.shadow_cache.as_ref()?;
        let mut image = Vec::new();
        image
            .try_reserve_exact(b.width as usize * b.height as usize)
            .ok()?;
        for y in 0..b.height as i32 {
            let row = cache.row(y, focused);
            let from = image.len();
            image.resize(from + b.width as usize, 0);
            cache.copy(row, 0, &mut image[from..]);
        }
        // The CPU shadow routine omits the window interior, including
        // translucent pixels. Clip at the actual window, not the offset mask.
        let stride = b.width as usize;
        let x = (layer.x - b.x) as usize;
        let y = (layer.y - b.y) as usize;
        for row in y..y + layer.height as usize {
            let (left, right) = layer.shadow_span((row - y) as u32);
            let start = row * stride + x;
            image
                .get_mut(start + left as usize..start + right as usize)?
                .fill(0);
        }
        if layer.opacity != 255 {
            for pixel in &mut image {
                *pixel = super::blend::fade(*pixel, layer.opacity as u32);
            }
        }
        self.texture(source, b, b, &image)
    }

    fn strip(&mut self, area: Rect, bounds: Rect, texture: u32, opaque: bool, mesh: bool) {
        let first = self.vertices.len();
        let sx = 2.0 / area.width as f32;
        let sy = 2.0 / area.height as f32;
        let mut row = |left: f32, right: f32, y: f32, v: f32| {
            let y = 1.0 - (y - area.y as f32) * sy;
            self.vertices
                .push([(left - area.x as f32) * sx - 1.0, y, 0.0, v]);
            self.vertices
                .push([(right - area.x as f32) * sx - 1.0, y, 1.0, v]);
        };
        if let Some((_, rows)) = self.mesh.as_ref().filter(|_| mesh) {
            for &[left, right, y, v] in rows {
                row(left, right, y, v);
            }
        } else {
            row(bounds.x as f32, bounds.right() as f32, bounds.y as f32, 0.0);
            row(
                bounds.x as f32,
                bounds.right() as f32,
                bounds.bottom() as f32,
                1.0,
            );
        }
        self.strips.push(Strip {
            texture,
            first: first as u32,
            count: (self.vertices.len() - first) as u32,
            mode: if opaque {
                libgpu::MODE_COPY
            } else {
                libgpu::MODE_OVER
            },
        });
    }

    fn render(
        &mut self,
        area: Rect,
        layers: &mut [Layer],
        focused: Option<u32>,
        pass: Option<CardPass>,
    ) -> Option<()> {
        self.vertices.clear();
        self.strips.clear();
        if pass.is_none() {
            for t in &mut self.textures {
                t.used = false;
            }
        }
        let n = area.width as usize * area.height as usize;
        if n > MAX_TARGET {
            return None;
        }
        self.pixels
            .try_reserve(n.saturating_sub(self.pixels.len()))
            .ok()?;
        self.pixels.resize(n, 0);
        let backdrop = pass.as_ref().is_some_and(|p| p.pointer.is_none());
        let count = layers.len();
        let mut scratch = Vec::new();
        for (index, layer) in layers.iter_mut().enumerate().filter(|(_, l)| l.visible) {
            let bounds = layer.bounds();
            let mesh = self.transformed(layer.id);
            if !mesh
                && layer.has_shadow
                && !layer.covers_opaque(&area)
                && area.intersect(&layer.shadow_bounds()).is_some()
            {
                let texture = self.shadow(layer, Some(layer.id) == focused)?;
                self.strip(area, layer.shadow_bounds(), texture, false, false);
            }
            if backdrop && index + 1 == count {
                break;
            }
            if !mesh && area.intersect(&bounds).is_none() {
                continue;
            }
            if !mesh
                && layer.backdrop_radius() > 0
                && area.intersect(&layer.backdrop_bounds()).is_some()
            {
                let c = layer.blur_cache.as_ref()?;
                let blur = Rect::new(c.x, c.y, c.width, c.height);
                let mut masked = Vec::new();
                for row in 0..c.height {
                    let (l, r) = layer.surface_span((c.y - layer.y) as u32 + row);
                    let x = (c.x - layer.x) as u32;
                    let left = l.saturating_sub(x).min(c.width) as usize;
                    let right = r.saturating_sub(x).min(c.width) as usize;
                    if left == 0 && right == c.width as usize {
                        continue;
                    }
                    if masked.is_empty() {
                        masked.try_reserve_exact(c.pixels.len()).ok()?;
                        masked.extend_from_slice(&c.pixels);
                    }
                    let base = (row * c.width) as usize;
                    masked.get_mut(base..base + left)?.fill(0);
                    masked
                        .get_mut(base + right..base + c.width as usize)?
                        .fill(0);
                }
                let opaque =
                    masked.is_empty() && !layer.glass.as_ref().is_some_and(|g| g.active.is_some());
                let pixels = if masked.is_empty() {
                    &c.pixels
                } else {
                    &masked
                };
                let texture = self.texture(Source::Blur(layer.id), blur, area, pixels)?;
                self.strip(area, blur, texture, opaque, false);
            }
            let mut opaque = layer.opaque && layer.opacity == 255;
            if let Some(p) = pass
                .as_ref()
                .filter(|_| !mesh && !area.fully_contains(&bounds))
            {
                if let Some(index) = self.textures.iter().position(|t| {
                    t.source == Source::Pixels(layer.id)
                        && (t.w, t.h) == (bounds.width, bounds.height)
                }) {
                    let clip = area.intersect(&bounds)?;
                    let pixels = super::samples::patch(layer, p.fb, p.pitch, &mut scratch, clip)?;
                    let texture = self.window_patch(index, bounds, clip, pixels)?;
                    self.strip(area, bounds, texture, opaque, false);
                    continue;
                }
            }
            let mut bounds = bounds;
            let pixels = match &pass {
                None => layer.pixels.as_slice(),
                Some(p) if mesh => {
                    bounds = Rect::new(layer.x, layer.y, layer.width, layer.height);
                    opaque &= layer.clip.is_none();
                    super::samples::prepare_mesh(layer, p.fb, p.pitch, &mut scratch)?
                }
                Some(p) => super::samples::prepare(layer, p.fb, p.pitch, &mut scratch)?,
            };
            let texture = self.texture(
                Source::Pixels(layer.id),
                bounds,
                if mesh { bounds } else { area },
                pixels,
            )?;
            self.strip(area, bounds, texture, opaque, mesh);
        }
        if let Some(pointer) = pass.as_ref().and_then(|p| p.pointer) {
            pointer.append(area, |kind, bounds, pixels| {
                let key = self.texture(Source::Overlay(kind), bounds, bounds, pixels)?;
                self.strip(area, bounds, key, false, false);
                Some(())
            })?;
        }
        if pass.is_some() && self.strips.is_empty() {
            let unit = Rect::new(0, 0, 1, 1);
            let key = self.texture(Source::Clear, unit, unit, &[0xff1e1e1e])?;
            self.strip(area, area, key, true, false);
        }
        let device = self.device.as_mut()?;
        self.textures.retain(|t| {
            if pass.is_some() {
                return true;
            }
            if !t.used {
                device.release(t.key);
            }
            t.used
        });
        if self.strips.is_empty()
            || self.strips.len() > 128
            || self.vertices.len() > 2048
            || !device.resize(area.width, area.height)
            || !device.render(&self.strips, &self.vertices, &mut self.pixels)
        {
            return None;
        }
        self.draws = self.draws.wrapping_add(1);
        if self.mesh_active() {
            self.mesh_draws = self.mesh_draws.wrapping_add(1);
        }
        Some(())
    }
}

impl Compositor {
    pub fn gpu_available(&self) -> bool {
        self.gpu_scene.device.is_some()
    }
    pub fn gpu_frame_us(&self) -> Option<u32> {
        self.gpu_scene.frame_us
    }

    /// Left X, right X, Y and texture V for each row in screen pixels.
    pub fn set_layer_mesh(&mut self, id: u32, rows: &[[f32; 4]]) {
        self.gpu_scene.mesh = if self.gpu_available()
            && (2..=512).contains(&rows.len())
            && rows.iter().all(|r| {
                r.iter().all(|x| x.is_finite()) && r[0] <= r[1] && (0.0..=1.0).contains(&r[3])
            }) {
            Some((id, rows.to_vec()))
        } else {
            None
        };
    }

    pub(crate) fn card_scene(&self) -> bool {
        self.gpu_scene
            .device
            .as_ref()
            .is_some_and(Renderer::uses_vulkan)
    }

    #[cfg(feature = "desktop-proof")]
    pub(crate) fn card_switched(&self) -> bool {
        self.gpu_scene.switched
    }

    pub(crate) fn card_composed(&self) -> bool {
        self.gpu_scene.complete
    }

    /// Build a missing filter input from the layers below it. A cache miss
    /// expands damage before composition, so no partly blurred edge is visible.
    fn card_backdrop(&mut self, area: Rect, first: usize, i: usize) -> Option<()> {
        let layer = &self.layers[i];
        let radius = layer.backdrop_radius();
        let b = layer
            .backdrop_bounds()
            .clip_to_screen(self.fb_width, self.fb_height);
        if !layer.visible
            || radius == 0
            || self.gpu_scene.transformed(layer.id)
            || area.intersect(&b).is_none()
        {
            return Some(());
        }
        if layer.blur_cache.as_ref().is_some_and(|c| {
            c.generation == self.blur_generation
                && c.radius == radius
                && (c.x, c.y, c.width, c.height) == (b.x, b.y, b.width, b.height)
        }) {
            return Some(());
        }
        if !area.fully_contains(&b) {
            return None;
        }
        let glass = layer.glass.as_ref().is_some_and(|g| g.active.is_some());
        let pass = CardPass {
            fb: self.fb_ptr,
            pitch: self.fb_pitch,
            pointer: None,
        };
        self.gpu_scene.render(
            b,
            &mut self.layers[first..=i],
            self.focused_layer_id,
            Some(pass),
        )?;
        let source = core::mem::take(&mut self.gpu_scene.pixels);
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(source.len()).ok()?;
        pixels.extend_from_slice(&source);
        if !self
            .gpu_scene
            .device
            .as_mut()?
            .blur(&mut pixels, b.width, b.height, radius)
        {
            return None;
        }
        if glass && !self.draw_glass_from(i, b, &mut pixels, Some(&source)) {
            return None;
        }
        self.gpu_scene.pixels = source;
        self.layers[i].blur_cache = Some(super::layer::BlurCache {
            pixels,
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
            radius,
            generation: self.blur_generation,
        });
        Some(())
    }

    fn card_region(&mut self, area: Rect) -> Option<()> {
        let first = if self.gpu_scene.mesh_active() {
            0
        } else {
            self.layers
                .iter()
                .rposition(|l| l.covers_opaque(&area) && l.backdrop_radius() == 0)
                .unwrap_or(0)
        };
        for i in first..self.layers.len() {
            self.card_backdrop(area, first, i)?;
        }
        let pass = CardPass {
            fb: self.fb_ptr,
            pitch: self.fb_pitch,
            pointer: Some(&self.pointer),
        };
        let scene = &mut self.gpu_scene;
        scene.render(
            area,
            &mut self.layers[first..],
            self.focused_layer_id,
            Some(pass),
        )?;
        #[cfg(feature = "desktop-proof")]
        let _copy = super::cost::BACK_COPY_MS.start();
        for (row, pixels) in scene.pixels.chunks_exact(area.width as usize).enumerate() {
            let at = (area.y as usize + row) * self.fb_width as usize + area.x as usize;
            self.back_buffer[at..at + pixels.len()].copy_from_slice(pixels);
        }
        Some(())
    }

    pub(super) fn compose_card(&mut self) -> bool {
        let start = uptime_ms();
        #[cfg(feature = "desktop-proof")]
        let _compose = super::cost::COMPOSE_MS.start();
        self.gpu_scene.trim(&self.layers);
        for i in 0..self.compositing_damage.len() {
            #[cfg(feature = "desktop-proof")]
            super::cost::REGIONS.add(1);
            if self.card_region(self.compositing_damage[i]).is_none() {
                if !self.gpu_scene.discovery.draining() {
                    anyos_std::println!(
                        "compositor: GPU draw failed at region {}, reverting to CPU",
                        i
                    );
                }
                self.glass.revoke(&mut self.layers);
                self.gpu_scene.discovery.draw_failed();
                self.gpu_scene.reset(None);
                return false;
            }
        }
        let elapsed = uptime_ms().wrapping_sub(start);
        self.gpu_scene.frame_us = Some(elapsed.saturating_mul(1000));
        self.gpu_scene.complete = true;
        true
    }

    pub(super) fn try_gpu_region(&mut self, area: Rect, opaque: Option<usize>) -> Option<usize> {
        let first = opaque.unwrap_or(0);
        // Keep opaque client presents on the CPU. A mostly empty overlay
        // (e.g. the dock hover area) must not force a full GPU round trip.
        if self.gpu_scene.mesh.is_none()
            && opaque.is_some()
            && (first > 0
                || !self.layers[first + 1..]
                    .iter()
                    .any(|l| l.visible && area.intersect(&l.damage_bounds()).is_some()))
        {
            return None;
        }
        let start = uptime_ms();
        let mut end = self.layers.len();
        let mut rebuild = None;
        let mut mesh_seen = self.gpu_scene.mesh.is_none();
        for (i, layer) in self.layers.iter().enumerate().skip(first) {
            if !layer.visible {
                continue;
            }
            if self.gpu_scene.transformed(layer.id) {
                mesh_seen = true;
                continue;
            }
            if !layer.blur_behind
                || layer.blur_radius == 0
                || area.intersect(&layer.bounds()).is_none()
            {
                continue;
            }
            let clip = layer.bounds().clip_to_screen(self.fb_width, self.fb_height);
            if layer.blur_cache.as_ref().is_some_and(|c| {
                c.generation == self.blur_generation
                    && c.radius == layer.blur_radius
                    && c.x == clip.x
                    && c.y == clip.y
                    && c.width == clip.width
                    && c.height == clip.height
            }) {
                continue;
            }
            if mesh_seen {
                end = i;
                break;
            }
            // A filter *below* the mesh can be rebuilt using the unchanged
            // lower layers. Restrict its CPU pass to the filter's input.
            if !area.fully_contains(&clip) {
                return None;
            }
            rebuild = Some(i + 1);
        }
        if !self.gpu_scene.eligible(area, &self.layers[first..end]) {
            return None;
        }
        if let Some(count) = rebuild {
            self.paint_cpu(&area, first, count, opaque, opaque.is_none());
        }
        let scene = &mut self.gpu_scene;
        if scene
            .render(
                area,
                &mut self.layers[first..end],
                self.focused_layer_id,
                None,
            )
            .is_none()
        {
            if !scene.discovery.draining() {
                anyos_std::println!("compositor: GPU draw failed, reverting to CPU");
            }
            self.glass.revoke(&mut self.layers);
            scene.discovery.draw_failed();
            scene.reset(None);
            return None;
        }
        let w = area.width as usize;
        for (row, pixels) in scene.pixels.chunks_exact(w).enumerate() {
            let ofs = (row + area.y as usize) * self.fb_width as usize + area.x as usize;
            self.back_buffer[ofs..ofs + w].copy_from_slice(pixels);
        }
        let us = uptime_ms().wrapping_sub(start).saturating_mul(1000);
        scene.frame_us = Some(scene.frame_us.unwrap_or(0).saturating_add(us));
        if scene.draws <= 3
            || scene.draws % 120 == 0
            || (scene.mesh_active() && scene.mesh_draws <= 3)
        {
            anyos_std::println!(
                "compositor: GPU draw={} area={}x{} strips={} uploads={} ms={} mesh={} partial={}",
                scene.draws,
                area.width,
                area.height,
                scene.strips.len(),
                scene.uploads,
                us / 1000,
                scene.mesh.is_some(),
                scene.patches
            );
        }
        Some(end)
    }
}
