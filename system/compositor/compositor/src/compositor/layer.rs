//! Layer and shadow data structures for the compositor.

use super::rect::Rect;
use super::shadow::{Shadow, Style};
use alloc::vec::Vec;

/// Vertical shadow offset in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn shadow_offset_y() -> i32 {
    crate::desktop::theme::scale_i32(10)
}

/// Reach of the soft shadow on every side (DPI-scaled).
#[inline(always)]
pub(crate) fn shadow_spread() -> i32 {
    crate::desktop::theme::scale_i32(30)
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
    /// Visible part in desktop coordinates, for windows inside other windows.
    pub(crate) clip: Option<Rect>,
    pub visible: bool,
    pub has_shadow: bool,
    /// The compositor masks all four corners of decorated windows.
    pub(crate) rounded_frame: bool,
    pub dirty: bool,
    /// Blur the back buffer behind this layer before compositing.
    #[cfg(not(test))]
    pub(super) glass: Option<super::glass::Request>,
    pub blur_behind: bool,
    pub blur_radius: u32,
    /// Cached blur-behind output. Reused while lower scene content is unchanged.
    pub(crate) blur_cache: Option<BlurCache>,
    /// Corners of the shadow (computed lazily, invalidated on resize).
    pub(crate) shadow_cache: Option<Shadow>,
    /// Coverage of the whole layer including its shadow while it fades.
    pub(crate) opacity: u8,
    /// VRAM-direct surface: app writes directly to off-screen VRAM, compositor
    /// uses GPU RECT_COPY instead of CPU pixel copy during compositing.
    pub is_vram: bool,
    /// Y-coordinate of this layer's surface in off-screen VRAM (for RECT_COPY source).
    pub vram_y: u32,
    /// DPI-aware flag: true if the app renders at physical resolution (libanyui windows).
    /// false if the app renders at logical resolution and compositor must upscale.
    pub dpi_aware: bool,
}

/// Only store an offset per run. A transparent margin can span thousands
/// of pixels on a large output. Keep one color per pixel and no more.
pub(super) struct SavedMargins {
    runs: Vec<core::ops::Range<usize>>,
    colors: Vec<u32>,
}

impl SavedMargins {
    pub(super) fn restore(self, bb: &mut [u32]) {
        let mut colors = self.colors.as_slice();
        for run in self.runs {
            let (src, rest) = colors.split_at(run.len());
            bb[run].copy_from_slice(src);
            colors = rest;
        }
    }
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
        if !self.visible || self.opacity < 255 || !self.bounds().fully_contains(rect) {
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

    pub(super) fn backdrop_radius(&self) -> u32 {
        #[cfg(not(test))]
        if self.glass.as_ref().is_some_and(|r| r.active.is_some()) {
            return 8;
        }
        // Bound client requests to the largest full-resolution box kernel.
        // Both composition paths must use the same radius for cached backdrops.
        if self.blur_behind { self.blur_radius.min(32) } else { 0 }
    }

    pub(super) fn backdrop_bounds(&self) -> Rect {
        #[cfg(not(test))]
        if let Some(area) = self.glass.as_ref().and_then(|r| r.active) {
            return area;
        }
        self.bounds()
    }

    /// Visible area of the surface. Pixels are still addressed from x and y.
    pub fn bounds(&self) -> Rect {
        let full = Rect::new(self.x, self.y, self.width, self.height);
        match self.clip {
            Some(clip) => full.intersect(&clip).unwrap_or(Rect::new(self.x, self.y, 0, 0)),
            None => full,
        }
    }

    /// Exclude the transparent ends of a row from backdrop effects. Search
    /// and other frameless clients supply their own radius in the alpha mask.
    /// Keep the interior intact even when a client has transparent holes.
    pub(super) fn surface_span(&self, row: u32) -> (u32, u32) {
        if row >= self.height || self.is_vram || self.opaque {
            return (0, self.width);
        }
        let start = (row * self.width) as usize;
        let Some(pixels) = self.pixel_slice().get(start..start + self.width as usize) else {
            return (0, self.width);
        };
        let Some(first) = pixels.iter().position(|p| p >> 24 != 0) else {
            return (0, 0);
        };
        let last = pixels.iter().rposition(|p| p >> 24 != 0).unwrap_or(first);
        (first as u32, last as u32 + 1)
    }

    /// In-place blur must leave uncovered pixels (including shadows) intact.
    /// area is in desktop coordinates; offsets refer to the current output.
    pub(super) fn save_outside(&self, bb: &[u32], stride: u32, area: Rect,
                               bx: i32, by: i32) -> SavedMargins {
        let mut saved = SavedMargins { runs: Vec::new(), colors: Vec::new() };
        for row in 0..area.height {
            let (l, r) = self.surface_span((area.y - self.y) as u32 + row);
            let base = (by as usize + row as usize) * stride as usize + bx as usize;
            let x = (area.x - self.x) as u32;
            let left = l.saturating_sub(x).min(area.width);
            let right = r.saturating_sub(x).min(area.width);
            for margin in [0..left, right..area.width] {
                if margin.is_empty() {
                    continue;
                }
                let run = base + margin.start as usize..base + margin.end as usize;
                saved.colors.extend_from_slice(&bb[run.clone()]);
                saved.runs.push(run);
            }
        }
        saved
    }

    /// The shadow continues below the partly covered pixels of a round corner.
    /// Without it the background shines through as a bright rim. Rows with a
    /// translucent middle are glass and keep their cutout.
    fn solid_span(&self, row: u32, span: (u32, u32)) -> (u32, u32) {
        let start = (row * self.width) as usize;
        match self.pixel_slice().get(start..start + self.width as usize) {
            Some(pixels) if !self.is_vram && !self.opaque => {
                super::corners::solid(pixels, span, super::corners::radius())
            }
            _ => span,
        }
    }

    /// The window can only occlude the shadow within its visible silhouette.
    #[inline]
    pub(crate) fn shadow_span(&self, row: u32) -> (u32, u32) {
        if !self.rounded_frame || row >= self.height {
            // An empty row has no contour to follow. Preserve the cutout
            // of deliberately transparent rectangular windows.
            let span = self.surface_span(row);
            return if span.0 == span.1 { (0, self.width) } else { self.solid_span(row, span) };
        }
        let r = super::corners::radius().min(self.width / 2).min(self.height / 2);
        let y = row.min(self.height - 1 - row);
        if y >= r {
            return (0, self.width);
        }
        let dy = r - y;
        let mut x = 0;
        while (r - x) * (r - x) + dy * dy > r * r {
            x += 1;
        }
        (x, self.width - x)
    }

    pub(crate) fn shadow_style(&self) -> Style {
        Style {
            spread: shadow_spread(),
            offset: shadow_offset_y(),
            radius: super::corners::radius() as i32,
            // Clients that shape their own surface also draw its outline.
            line: if self.rounded_frame { crate::desktop::theme::scale_i32(1) } else { 0 },
            light: crate::desktop::theme::is_light(),
        }
    }

    pub(crate) fn prepare_shadow(&mut self) {
        let style = self.shadow_style();
        if !self.shadow_cache.as_ref().is_some_and(|c| c.matches(self.width, self.height, style)) {
            self.shadow_cache = Some(Shadow::new(self.width, self.height, style));
        }
    }

    /// Bounds including shadow (spread on all sides + vertical offset).
    pub fn shadow_bounds(&self) -> Rect {
        if self.has_shadow {
            let s = shadow_spread();
            Rect::new(
                self.x - s,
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
