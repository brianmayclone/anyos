//! Layer and shadow data structures for the compositor.

use super::rect::Rect;
use alloc::vec::Vec;

// ── Shadow Constants ────────────────────────────────────────────────────────

pub(crate) const SHADOW_OFFSET_X: i32 = 0;

/// Vertical shadow offset in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn shadow_offset_y() -> i32 {
    crate::desktop::theme::scale_i32(6)
}

/// Total spread (number of concentric rings) for the soft shadow (DPI-scaled).
#[inline(always)]
pub(crate) fn shadow_spread() -> i32 {
    crate::desktop::theme::scale_i32(16)
}
/// Shadow alpha for the focused window (innermost ring).
pub(crate) const SHADOW_ALPHA_FOCUSED: u32 = 50;
/// Shadow alpha for unfocused windows (innermost ring).
pub(crate) const SHADOW_ALPHA_UNFOCUSED: u32 = 25;

// ── Shadow Cache ────────────────────────────────────────────────────────────

/// Pre-computed shadow alpha values for a given layer size.
/// Stores two pre-baked alpha arrays (focused + unfocused) so the per-pixel
/// `div255(cache_a * base_alpha)` is eliminated at render time.
pub(crate) struct ShadowCache {
    /// Pre-baked alpha values for focused shadow (base_alpha=50 already applied).
    pub(crate) focused_alphas: Vec<u8>,
    /// Pre-baked alpha values for unfocused shadow (base_alpha=25 already applied).
    pub(crate) unfocused_alphas: Vec<u8>,
    pub(crate) cache_w: u32,
    pub(crate) cache_h: u32,
    /// Layer dimensions this was computed for (invalidated on resize).
    pub(crate) layer_w: u32,
    pub(crate) layer_h: u32,
}

/// Cached blurred pixels for a static blur-behind layer.
pub(crate) struct BlurCache {
    pub(crate) pixels: Vec<u32>,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) radius: u32,
    pub(crate) generation: u64,
}

// ── Layer ───────────────────────────────────────────────────────────────────

pub struct Layer {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Owned pixel buffer (for compositor-managed layers like bg, menubar)
    pub pixels: Vec<u32>,
    /// SHM-backed pixel buffer (for app windows). If non-null, compositing reads from here.
    pub shm_ptr: *mut u32,
    pub shm_id: u32,
    pub opaque: bool,
    pub visible: bool,
    pub has_shadow: bool,
    /// The compositor masks all four corners of decorated windows.
    pub(crate) rounded_frame: bool,
    pub dirty: bool,
    /// Blur the back buffer behind this layer before compositing.
    pub blur_behind: bool,
    pub blur_radius: u32,
    /// Cached blur-behind output. Reused while lower scene content is unchanged.
    pub(crate) blur_cache: Option<BlurCache>,
    /// Cached shadow alpha bitmap (computed lazily, invalidated on resize).
    pub(crate) shadow_cache: Option<ShadowCache>,
    /// VRAM-direct surface: app writes directly to off-screen VRAM, compositor
    /// uses GPU RECT_COPY instead of CPU pixel copy during compositing.
    pub is_vram: bool,
    /// Y-coordinate of this layer's surface in off-screen VRAM (for RECT_COPY source).
    pub vram_y: u32,
    /// DPI-aware flag: true if the app renders at physical resolution (libanyui windows).
    /// false if the app renders at logical resolution and compositor must upscale.
    pub dpi_aware: bool,
}

impl Layer {
    /// Get the pixel slice for compositing. Uses SHM if available, else owned Vec.
    pub fn pixel_slice(&self) -> &[u32] {
        if !self.shm_ptr.is_null() {
            let count = (self.width * self.height) as usize;
            unsafe { core::slice::from_raw_parts(self.shm_ptr, count) }
        } else {
            &self.pixels
        }
    }

    /// Identify an opaque viewport even on a window with rounded corners.
    /// The compositor owns these pixels until compositing ends. Never infer
    /// opacity from a client mapping that can change after the check.
    pub(super) fn covers_opaque(&self, rect: &Rect) -> bool {
        if !self.visible || !self.bounds().fully_contains(rect) {
            return false;
        }
        if self.opaque {
            return true;
        }
        if self.is_vram || !self.shm_ptr.is_null() || self.blur_behind {
            return false;
        }
        let x = (rect.x - self.x) as usize;
        let y = (rect.y - self.y) as usize;
        let stride = self.width as usize;
        for row in y..y + rect.height as usize {
            let start = row * stride + x;
            let Some(pixels) = self.pixels.get(start..start + rect.width as usize) else {
                return false;
            };
            // LLVM vectorizes the reduction. Check chunks separately so
            // translucent layers usually fail on their first cache lines.
            for chunk in pixels.chunks(128) {
                if chunk.iter().fold(u32::MAX, |a, p| a & *p) >> 24 != 255 {
                    return false;
                }
            }
        }
        true
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }

    /// Skip only the fully covered part of a row. At the rounded edges the
    /// antialiased window pixels will blend over the shadow on both paths.
    /// A borderless layer can have transparent content anywhere, so it
    /// retains a rectangular cutout even when it requests a shadow.
    #[inline]
    pub(crate) fn shadow_inset(&self, row: u32) -> u32 {
        if !self.rounded_frame || row >= self.height {
            return 0;
        }
        let r = super::corners::radius().min(self.width / 2).min(self.height / 2);
        let y = row.min(self.height - 1 - row);
        if y >= r {
            return 0;
        }
        let dy = r - y;
        let mut x = 0;
        while (r - x) * (r - x) + dy * dy > r * r {
            x += 1;
        }
        x
    }

    /// Bounds including shadow (spread on all sides + vertical offset).
    pub fn shadow_bounds(&self) -> Rect {
        if self.has_shadow {
            let s = shadow_spread();
            Rect::new(
                self.x + SHADOW_OFFSET_X - s,
                self.y + shadow_offset_y() - s,
                (self.width as i32 + s * 2) as u32,
                (self.height as i32 + s * 2) as u32,
            )
        } else {
            self.bounds()
        }
    }

    /// Effective bounds for damage (includes shadow if present).
    pub fn damage_bounds(&self) -> Rect {
        if self.has_shadow {
            self.shadow_bounds()
        } else {
            self.bounds()
        }
    }
}
