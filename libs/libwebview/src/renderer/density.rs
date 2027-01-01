//! Layout, input, tile indices and snapshots use CSS pixels. A tile backing
//! owns the physical pixels between its two rounded document edges.
use super::{ui, Renderer, TileCache, TILE_HEIGHT};
use libpixel::dpi;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct TileDensity(u32);

impl Default for TileDensity {
    fn default() -> Self {
        Self(100)
    }
}

impl Renderer {
    // Raster and canvas prefetch must agree. Otherwise idle ticks could
    // continually evict the rows they have just finished painting.
    pub(super) fn limit_prefetch(
        &mut self,
        mut rows: alloc::vec::Vec<u32>,
        mut first: u32,
        mut last: u32,
        viewport_h: u32,
    ) -> alloc::vec::Vec<u32> {
        if let Some(limit) = self.tile_cache.scaled_limit {
            if rows.len() > limit {
                // A tie around the centre row can otherwise displace the
                // lower neighbour when the viewport starts mid-tile.
                let (top, bottom) =
                    Self::visible_tile_row_range(self.last_scroll_y, viewport_h, self.doc_h);
                rows.sort_by_key(|row| !(top..=bottom).contains(row));
                rows.truncate(limit);
            }
            if let (Some(&lo), Some(&hi)) = (rows.iter().min(), rows.iter().max()) {
                first = lo;
                last = hi;
            }
        }
        self.deactivate_distant_tile_canvases(first, last);
        rows
    }

    pub(crate) fn set_tile_density(&mut self, percent: u32) {
        let next = if self.headless {
            TileDensity::default()
        } else {
            TileDensity(percent.clamp(100, 300))
        };
        if self.density != next {
            self.density = next;
            // Do not keep a pool full of buffers from a larger display.
            self.tile_cache = TileCache::new();
            for tile in &mut self.tile_canvases {
                tile.dirty = true;
            }
        }
    }
}

impl TileDensity {
    pub(super) fn for_width(self, width: u32) -> Self {
        // Match the native canvas backing limit, including very wide pages.
        if self.width(width) > 16384 {
            Self::default()
        } else {
            self
        }
    }

    pub(super) fn percent(self) -> u32 {
        self.0
    }

    pub(super) fn width(self, width: u32) -> u32 {
        dpi::scale_size(width, self.0)
    }

    pub(super) fn height(self, row: u32, height: u32) -> u32 {
        dpi::span((row * TILE_HEIGHT) as i32, height, self.0).1
    }

    /// The same logical display list can produce different pixel buffers.
    pub(super) fn signature(self, signature: u64) -> u64 {
        signature ^ (u64::from(self.0 - 100) << 48)
    }

    /// Sample the centre of each CSS pixel for logical-size previews.
    pub(super) fn copy_row(self, row: u32, width: u32, pixels: &[u32], y: usize, out: &mut [u32]) {
        let stride = self.width(width) as usize;
        let sample = |n: usize| ((2 * n + 1) * self.0 as usize) / 200;
        let base = row * TILE_HEIGHT;
        let offset = dpi::scale_size(base, self.0) as usize;
        let start = sample(base as usize + y).saturating_sub(offset) * stride;
        let Some(line) = pixels.get(start..start + stride) else {
            return;
        };
        if self.0 == 100 {
            out.copy_from_slice(&line[..out.len()]);
        } else {
            for (x, pixel) in out.iter_mut().enumerate() {
                *pixel = line[sample(x).min(stride - 1)];
            }
        }
    }

    pub(super) fn upload(self, canvas: &ui::Canvas, row: u32, w: u32, h: u32, pixels: &[u32]) {
        #[cfg(not(feature = "host"))]
        {
            if self.0 == 100 {
                // Return a reused canvas to automatic sizing.
                canvas.set_pixel_size(0, 0);
            } else if canvas.set_pixel_size(self.width(w), self.height(row, h)) {
                canvas.copy_pixels_from(pixels);
                return;
            } else {
                canvas.set_pixel_size(0, 0);
            }
        }
        if self.0 == 100 {
            canvas.copy_pixels_from(pixels);
        } else {
            // A runtime without fixed backing support still needs the
            // correct stride. Never reinterpret physical rows as logical.
            let mut logical = alloc::vec![0; w as usize * h as usize];
            for (y, line) in logical.chunks_mut(w as usize).enumerate() {
                self.copy_row(row, w, pixels, y, line);
            }
            canvas.copy_pixels_from(&logical);
        }
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::renderer::ImageCache;

    #[test]
    fn scale_only_change_replaces_the_backing_and_keeps_css_snapshots() {
        let mut renderer = Renderer::new();
        let images = ImageCache::new();
        renderer.doc_w = 7;
        renderer.doc_h = 260;
        for (percent, stride, rows) in
            [(100, 7, 256), (150, 11, 384), (200, 14, 512), (100, 7, 256)]
        {
            renderer.set_tile_density(percent);
            for row in 0..2 {
                assert!(renderer.tile_cache.get(row).is_none());
                renderer.rasterize_tile_dl(&images, 7, row, 260, 0xff101010 + row);
                assert_eq!(renderer.tile_cache.get(row).unwrap().len(), stride * rows);
            }
            let mut out = [0; 7 * 4];
            renderer.copy_viewport_pixels(&mut out, 7, 4, 254, 0);
            assert_eq!(out[..14], [0xff101010; 14]);
            assert_eq!(out[14..], [0xff101011; 14]);
        }
    }

    #[test]
    fn prefetch_at_double_density_fits_the_budget_and_keeps_the_viewport() {
        let mut renderer = Renderer::new();
        renderer.set_tile_density(200);
        renderer.tile_cache.configure(renderer.density, 1920, 1080);
        assert_eq!(renderer.tile_cache.scaled_limit, Some(12));
        renderer.doc_h = 25600;
        for (height, count) in [(1080, 8), (768, 6)] {
            renderer.tile_cache.configure(renderer.density, 8192, height);
            for scroll in [0, 255, 2561, 3300, 22000] {
                renderer.last_scroll_y = scroll;
                let rows = Renderer::prioritized_tile_rows(0, 99, scroll, height);
                let kept = renderer.limit_prefetch(rows, 0, 99, height);
                assert_eq!(kept.len(), count);
                let (start, end) = Renderer::visible_tile_row_range(scroll, height, renderer.doc_h);
                assert!((start..=end).all(|row| kept.contains(&row)));
            }
        }
    }

    #[test]
    fn headless_and_oversize_tiles_keep_the_logical_stride() {
        let mut renderer = Renderer::new();
        renderer.set_headless();
        renderer.set_tile_density(200);
        assert_eq!(renderer.density.width(160), 160);
        assert_eq!(TileDensity(200).for_width(8200).width(8200), 8200);
    }
}
