//! Textured composition and per-layer mesh transforms. Back-buffer contents
//! stay authoritative for capture, cursors and fallbacks. Only publish a
//! complete draw after successful readback of *all* its pixels.
use super::{Compositor, Layer, Rect};
use alloc::vec::Vec;
use anyos_std::sys::uptime_ms;
use super::card::Renderer;
use libgpu::{Device2d, Strip, Vertex};

const MAX_CACHED_PIXELS: usize = 16 * 1024 * 1024;
const MAX_TARGET: usize = 4096 * 2160;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Pixels(u32),
    Blur(u32),
    Shadow(u32, bool, u64),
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
        self.device = device;
        self.textures.clear();
        self.mesh = None;
        self.frame_us = None;
    }

    pub(super) fn begin(&mut self) {
        if let Some(device) = self.device.as_mut() { device.begin(); }
        self.frame_us = None;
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
            if layer.opacity < 255 || layer.clip.is_some() || layer.is_vram || !layer.shm_ptr.is_null() || layer.width == 0 || layer.height == 0 {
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

    fn shadow(&mut self, layer: &mut Layer, focused: bool) -> Option<u32> {
        let b = layer.shadow_bounds();
        // Resizing is not the only way a borderless silhouette can change.
        let mut shape = 0u64;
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
        image.try_reserve_exact(b.width as usize * b.height as usize).ok()?;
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
            image.get_mut(start + left as usize..start + right as usize)?.fill(0);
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
            mode: if opaque { libgpu::MODE_COPY } else { libgpu::MODE_OVER },
        });
    }

    fn render(&mut self, area: Rect, layers: &mut [Layer], focused: Option<u32>) -> Option<()> {
        self.vertices.clear();
        self.strips.clear();
        for t in &mut self.textures {
            t.used = false;
        }
        let n = area.width as usize * area.height as usize;
        if n > MAX_TARGET {
            return None;
        }
        self.pixels
            .try_reserve(n.saturating_sub(self.pixels.len()))
            .ok()?;
        self.pixels.resize(n, 0);
        for layer in layers.iter_mut().filter(|l| l.visible) {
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
            if !mesh && area.intersect(&bounds).is_none() {
                continue;
            }
            if !mesh && layer.blur_behind && layer.blur_radius > 0 {
                let c = layer.blur_cache.as_ref()?;
                let blur = Rect::new(c.x, c.y, c.width, c.height);
                let mut masked = Vec::new();
                for row in 0..c.height {
                    let (l, r) = layer.surface_span((c.y - bounds.y) as u32 + row);
                    let x = (c.x - bounds.x) as u32;
                    let left = l.saturating_sub(x).min(c.width) as usize;
                    let right = r.saturating_sub(x).min(c.width) as usize;
                    if left == 0 && right == c.width as usize { continue; }
                    if masked.is_empty() {
                        masked.try_reserve_exact(c.pixels.len()).ok()?;
                        masked.extend_from_slice(&c.pixels);
                    }
                    let base = (row * c.width) as usize;
                    masked.get_mut(base..base + left)?.fill(0);
                    masked.get_mut(base + right..base + c.width as usize)?.fill(0);
                }
                let opaque = masked.is_empty();
                let pixels = if opaque { &c.pixels } else { &masked };
                let texture = self.texture(Source::Blur(layer.id), blur, area, pixels)?;
                self.strip(area, blur, texture, opaque, false);
            }
            let texture = self.texture(
                Source::Pixels(layer.id),
                bounds,
                if mesh { bounds } else { area },
                &layer.pixels,
            )?;
            self.strip(area, bounds, texture, layer.opaque, mesh);
        }
        let device = self.device.as_mut()?;
        self.textures.retain(|t| {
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
            .render(area, &mut self.layers[first..end], self.focused_layer_id)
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
        if scene.draws <= 3 || scene.draws % 120 == 0 || (scene.mesh_active() && scene.mesh_draws <= 3) {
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
