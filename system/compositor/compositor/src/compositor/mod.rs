//! Layer-based compositor engine.
//!
//! Manages z-ordered layers, tracks damage regions, and composites
//! visible layers onto a back buffer, then flushes to the framebuffer.

pub(crate) mod blend;
pub(crate) mod blur;
#[cfg(all(feature = "desktop-proof", not(test)))]
pub(crate) mod photo;
mod buffer;
use buffer::BackBuffer;
mod compositing;
mod region;
pub(crate) mod corners;
pub(crate) mod gpu;
mod layer;
mod layers;
mod outputs;
mod rect;
mod scanout;
pub(crate) mod shadow;
#[cfg(not(test))]
mod scene;
mod pointer;
mod samples;
#[cfg(not(test))]
mod card;
#[cfg(feature = "desktop-proof")]
pub(crate) mod cost;
#[cfg(not(test))]
mod glass;
#[cfg(not(test))]
mod glassy_policy;
use scanout::copy_rotated_to_fb;
pub mod vram_alloc;

pub use blend::alpha_blend;
pub use layer::Layer;
pub use outputs::Output;
pub(crate) use layer::shadow_spread;
pub use rect::Rect;
pub(crate) use rect::changed_pixels;

use alloc::vec;
use alloc::vec::Vec;
use vram_alloc::VramAllocator;

// ── Compositor ──────────────────────────────────────────────────────────────

/// Pixels + geometry for the drag-image overlay rendered during a cross-
/// window drag. The compositor maps the source-allocated SHM read-only and
/// blends `image` under the cursor each compose pass.
pub struct DragImageOverlay {
    /// Source-allocated SHM region holding ARGB8888 pixels. Owned by source.
    pub shm_id: u32,
    /// Read-only mapping of the SHM in compositor address space.
    pub pixels: *const u32,
    pub image_w: u32,
    pub image_h: u32,
    pub hot_x: i32,
    pub hot_y: i32,
    /// Last drawn screen position (top-left); used so we can damage the
    /// previous spot on the next compose.
    pub last_x: i32,
    pub last_y: i32,
    pub last_drawn: bool,
}

impl DragImageOverlay {
    /// Hotspots are signed offsets supplied by the source. Keep even a
    /// completely off-screen overlay representable through right()/bottom().
    pub(crate) fn bounds(&self, x: i32, y: i32) -> Rect {
        Rect::new(
            x.saturating_sub(self.hot_x).min(i32::MAX - self.image_w as i32),
            y.saturating_sub(self.hot_y).min(i32::MAX - self.image_h as i32),
            self.image_w,
            self.image_h,
        )
    }
}

// Output is accessed only from the compositor thread; the raw fb_ptr is
// not Send/Sync by default but the rest of the compositor already
// asserts the same invariant for its own fb_ptr field.
unsafe impl Send for Output {}

pub struct Compositor {
    #[cfg(not(test))]
    pub(crate) glass: glass::Glass,
    #[cfg(not(test))]
    gpu_scene: scene::Scene,
    pointer: pointer::Pointer,
    /// Framebuffer pointer (MMIO VRAM mapped at 0x20000000)
    pub(crate) fb_ptr: *mut u32,
    pub(crate) fb_width: u32,
    pub(crate) fb_height: u32,
    /// Framebuffer pitch in bytes (may differ from width*4)
    pub(crate) fb_pitch: u32,

    /// All display outputs. `outputs[0]` is always the primary and
    /// mirrors the inline `fb_*` fields above. Additional outputs are
    /// appended by `init_secondary_outputs()` after construction.
    pub outputs: Vec<Output>,

    /// Back buffer for compositing (contiguous, stride = fb_width)
    pub(crate) back_buffer: BackBuffer,

    /// Layers in z-order (index 0 = bottom, last = top)
    pub layers: Vec<Layer>,
    pub(crate) next_layer_id: u32,

    /// Damage regions to recompose this frame
    pub(crate) damage: Vec<Rect>,

    #[cfg(all(feature = "desktop-proof", not(test)))]
    photo: photo::Photo,
    /// Hardware double-buffering
    pub(crate) hw_double_buffer: bool,
    pub(crate) current_page: u32,
    pub(crate) prev_damage: Vec<Rect>,

    /// GPU command batch
    pub(crate) gpu_cmds: Vec<[u32; 9]>,

    /// Hardware cursor
    pub(crate) hw_cursor: bool,

    /// Resize outline (drawn as overlay during resize operations)
    pub resize_outline: Option<Rect>,

    /// Drag-image overlay (drawn under the cursor during cross-window
    /// drag-and-drop). Pixels are ARGB8888 in `image`, sized `image_w` ×
    /// `image_h`, and the top-left of the rendered position is
    /// `(cursor_x - hot_x, cursor_y - hot_y)`. `None` while no drag image
    /// is set.
    pub drag_image: Option<DragImageOverlay>,

    /// The currently focused layer (gets stronger shadow)
    pub focused_layer_id: Option<u32>,

    /// Off-screen VRAM allocator for VRAM-direct surfaces.
    /// None if GPU accel not available or VRAM too small.
    pub(crate) vram_allocator: Option<VramAllocator>,

    /// Packed scratch space for one direct-scanout window edge.
    edge_pixels: Vec<u32>,
    /// Reusable scratch buffer for blur operations (avoids per-frame heap allocation).
    pub(crate) blur_temp: Vec<u32>,

    /// Incremented whenever scene content below blur-behind layers may have changed.
    pub(crate) blur_generation: u64,

    /// Reusable Vec for compositing loop (swap with self.damage to avoid drain+collect alloc).
    pub(crate) compositing_damage: Vec<Rect>,

    /// Tracks whether VRAM was written since the last sfence.
    pub(crate) vram_dirty: bool,
    /// Firmware display scans out our WC stores without a GPU notification.
    pub(crate) live_scanout: bool,
    pub(crate) live_blits: bool,

    /// GPU DMA mode: back_buffer is registered as a GMR, no memcpy to VRAM needed.
    pub(crate) gmr_active: bool,
}

impl Compositor {
    /// Create a new compositor with the given framebuffer parameters.
    pub fn new(fb_ptr: *mut u32, width: u32, height: u32, pitch: u32) -> Self {
        // The kernel may already have a cached rotation for output 0
        // (e.g. boot-time displayd applied a layout before the
        // compositor came up). Honour it so the very first composite
        // pass produces correctly rotated pixels. `width × height`
        // here is the hardware scanout size; logical sizes are swapped
        // for portrait orientations.
        let rotation = anyos_std::display::get_rotation(0) as u8;
        let (logical_w, logical_h) = if rotation == 1 || rotation == 3 {
            (height, width)
        } else {
            (width, height)
        };
        let mut primary = Output::primary_view(fb_ptr, logical_w, logical_h, pitch);
        primary.rotation = rotation;
        let live_scanout = pitch.checked_mul(height).is_some_and(anyos_std::ipc::gpu_live_scanout);
        Compositor {
            #[cfg(not(test))]
            glass: glass::Glass::new(),
            #[cfg(not(test))]
            gpu_scene: scene::Scene::new(),
            pointer: pointer::Pointer::default(),
            fb_ptr,
            fb_width: logical_w,
            fb_height: logical_h,
            fb_pitch: pitch,
            outputs: alloc::vec![primary],
            back_buffer: unsafe { BackBuffer::new(fb_ptr, logical_w, logical_h, pitch, rotation) },
            layers: Vec::with_capacity(32),
            next_layer_id: 1,
            damage: Vec::with_capacity(32),
            #[cfg(all(feature = "desktop-proof", not(test)))]
            photo: Default::default(),
            hw_double_buffer: false,
            current_page: 0,
            prev_damage: Vec::with_capacity(32),
            gpu_cmds: Vec::with_capacity(32),
            hw_cursor: false,
            resize_outline: None,
            drag_image: None,
            focused_layer_id: None,
            vram_allocator: None,
            edge_pixels: Vec::new(),
            blur_temp: Vec::with_capacity(logical_w.max(logical_h) as usize),
            blur_generation: 1,
            compositing_damage: Vec::with_capacity(32),
            vram_dirty: false,
            live_scanout,
            live_blits: live_scanout && anyos_std::ui::window::gpu_has_accel(),
            gmr_active: false,
        }
    }

    pub fn width(&self) -> u32 {
        self.fb_width
    }
    pub fn height(&self) -> u32 {
        self.fb_height
    }

    // ── Damage Tracking ─────────────────────────────────────────────────

    /// A change to a layer affects the background of filters above it.
    /// Propagate through overlapping filters in z-order. Cursor and drag
    /// overlays are drawn last and never affect cached background pixels.
    fn damage_above(&mut self, first: usize, rect: Rect) {
        self.damage_beside(rect);
        let mut affected = rect.clip_to_screen(self.fb_width, self.fb_height);
        if affected.is_empty() {
            return;
        }
        self.damage.push(affected);
        for layer in &mut self.layers[first..] {
            if layer.visible && layer.backdrop_radius() != 0 {
                let bounds = layer.bounds().clip_to_screen(self.fb_width, self.fb_height);
                if affected.intersect(&bounds).is_some() {
                    layer.blur_cache = None;
                    affected = affected.union(&bounds);
                }
            }
        }
    }

    /// Repaint this part of the desktop, on whichever screen it is.
    fn push_damage(&mut self, rect: Rect) {
        self.damage_beside(rect);
        self.damage.push(rect);
    }

    pub fn add_damage(&mut self, rect: Rect) {
        self.damage_above(0, rect);
    }

    pub fn add_layer_damage(&mut self, id: u32, rect: Rect) {
        let above = self.layer_index(id).map_or(0, |idx| idx + 1);
        self.damage_above(above, rect);
    }

    pub fn add_overlay_damage(&mut self, rect: Rect) {
        self.damage_above(self.layers.len(), rect);
    }

    // ── Framebuffer I/O ─────────────────────────────────────────────────

    /// Physical height of one scanout page, including portrait modes.
    fn page_height(&self) -> u32 {
        if self.outputs.first().is_some_and(|o| o.rotation & 1 != 0) {
            self.fb_width
        } else {
            self.fb_height
        }
    }

    /// Copy logical pixels to scanout and return the physical update region.
    pub(crate) fn flush_region(&mut self, rect: &Rect, y_offset: u32) -> Rect {
        // Both DMA paths require an unrotated, packed single framebuffer.
        if self.gmr_active || self.back_buffer.direct() {
            return rect.clip_to_screen(self.fb_width, self.fb_height);
        }
        let rotation = self.outputs.first().map_or(0, |o| o.rotation);
        let stride = self.fb_pitch / 4;
        if self.live_blits && rotation == 0 && !self.hw_double_buffer && y_offset == 0 {
            let clipped = rect.clip_to_screen(self.fb_width, self.fb_height);
            if self.try_live_blit(clipped) {
                return clipped;
            }
        }
        let output = unsafe {
            copy_rotated_to_fb(
                &self.back_buffer,
                self.fb_width,
                self.fb_height,
                self.fb_ptr.add(y_offset as usize * stride as usize),
                stride,
                rotation,
                *rect,
            )
        };
        self.vram_dirty |= !output.is_empty();
        output
    }

    /// Full-screen damage (force recomposition of everything).
    pub fn damage_all(&mut self) {
        self.damage_all_beside();
        self.damage
            .push(Rect::new(0, 0, self.fb_width, self.fb_height));
        self.blur_generation = self.blur_generation.wrapping_add(1);
    }

    /// Resize the compositor for a new screen resolution.
    /// Reallocates the back buffer and updates dimensions. Layers are NOT touched.
    pub fn resize_fb(&mut self, new_width: u32, new_height: u32, new_pitch: u32, rotation: u8) {
        // Release the DMA mapping before Vec::drop can recycle its pages. A card
        // that hangs may still read there, so then they stay allocated.
        let keep = self.gmr_active && anyos_std::ipc::gpu_register_backbuffer(0, 0) != 0;
        self.gmr_active = false;
        let primary = &mut self.outputs[0];
        primary.rotation = rotation;
        primary.fb_width = new_width;
        primary.fb_height = new_height;
        primary.fb_pitch = new_pitch;
        self.fb_width = new_width;
        self.fb_height = new_height;
        self.fb_pitch = new_pitch;
        let native_height = if rotation & 1 == 0 { new_height } else { new_width };
        self.live_scanout = new_pitch.checked_mul(native_height).is_some_and(anyos_std::ipc::gpu_live_scanout);
        self.live_blits = self.live_scanout && anyos_std::ui::window::gpu_has_accel();
        let old = core::mem::replace(&mut self.back_buffer, unsafe {
            BackBuffer::new(self.fb_ptr, new_width, new_height, new_pitch, rotation)
        });
        if keep {
            anyos_std::println!("compositor: the card keeps the old frame");
            core::mem::forget(old);
        }
        self.blur_temp = Vec::with_capacity(new_width.max(new_height) as usize);
        self.blur_generation = self.blur_generation.wrapping_add(1);
        self.damage.clear();
        self.try_enable_gmr();
        // Invalidate VRAM allocations — resolution changed so off-screen layout is invalid.
        // Mark all VRAM layers as non-VRAM (they'll fall back to SHM compositing).
        for layer in &mut self.layers {
            if layer.is_vram {
                layer.is_vram = false;
                layer.vram_y = 0;
            }
        }
        if let Some(ref mut alloc) = self.vram_allocator {
            let native_height = if rotation & 1 == 0 { new_height } else { new_width };
            alloc.update_fb(new_pitch, native_height, anyos_std::ipc::gpu_vram_size());
        }
    }
}
