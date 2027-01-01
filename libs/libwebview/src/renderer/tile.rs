use alloc::vec::Vec;

use libanyui_client as ui;

// ═══════════════════════════════════════════════════════════════════════════
// Tile cache (pixel data)
// ═══════════════════════════════════════════════════════════════════════════

pub(super) const TILE_HEIGHT: u32 = 256;
const MAX_CACHED_TILES: usize = 512;
// Limit raster memory per tab on long pages. At 1365px a fixed 512 slots
// alone used up to 682 MiB, before images, display lists and UI canvases.
const TILE_CACHE_BYTES: usize = 96 * 1024 * 1024;
pub(super) const BUFFER_ZONE: i32 = 2048;
pub(super) const MAX_TILE_CANVASES: usize = 128;
pub(super) const MAX_TILE_CANVAS_CREATES_PER_IDLE_TICK: usize = 16;
pub(super) const MAX_TILE_CANVAS_CREATES_PER_SCROLL_TICK: usize = 4;
pub(super) const MAX_TILES_PER_IDLE_TICK: usize = 24;
pub(super) const MAX_TILES_PER_SCROLL_TICK: usize = 2;
pub(super) const IDLE_PRERENDER_VIEWPORTS_BEFORE: i32 = 3;
pub(super) const IDLE_PRERENDER_VIEWPORTS_AFTER: i32 = 6;
pub(super) const IDLE_PRERENDER_CANVAS_VIEWPORTS_BEFORE: i32 = 2;
pub(super) const IDLE_PRERENDER_CANVAS_VIEWPORTS_AFTER: i32 = 3;
pub(super) const MAX_TILES_PER_IDLE_PRERENDER_TICK: usize = 8;
pub(super) const MAX_TILE_CANVAS_CREATES_PER_IDLE_PRERENDER_TICK: usize = 8;
pub(super) const INITIAL_VISIBLE_EXTRA_ROWS: u32 = 1;

struct CachedTile {
    row: u32,
    pixels: Vec<u32>,
    generation: u64,
    signature: u64,
    /// The page may have changed since, see `reuse`.
    stale: bool,
}

pub(super) struct TileCache {
    pub(super) tiles: Vec<CachedTile>,
    pub(super) generation: u64,
    pub(super) scaled_limit: Option<usize>,
    /// Pool of reusable pixel buffers (avoids alloc per tile).
    pub(super) free_bufs: Vec<Vec<u32>>,
}

impl TileCache {
    pub(super) fn new() -> Self {
        Self {
            tiles: Vec::new(),
            generation: 0,
            scaled_limit: None,
            free_bufs: Vec::new(),
        }
    }

    /// Extra density increases both dimensions. Limit speculative rows to
    /// the raster budget, but always retain the viewport and its neighbours.
    pub(super) fn configure(&mut self, density: super::density::TileDensity, w: u32, viewport_h: u32) {
        let scale = density.for_width(w);
        self.scaled_limit = if scale.percent() == 100 {
            None
        } else {
            let height = (TILE_HEIGHT * scale.percent()).div_ceil(100);
            let bytes = scale.width(w).max(1) as usize * height as usize * 4;
            let visible = viewport_h.div_ceil(TILE_HEIGHT) + 1 + 2 * INITIAL_VISIBLE_EXTRA_ROWS;
            Some((TILE_CACHE_BYTES / bytes).max(visible as usize).min(MAX_CACHED_TILES))
        };
    }

    pub(super) fn get(&self, row: u32) -> Option<&[u32]> {
        self.tiles
            .iter()
            .find(|t| t.row == row && !t.stale)
            .map(|t| t.pixels.as_slice())
    }

    pub(super) fn touch(&mut self, row: u32) {
        if let Some(tile) = self.tiles.iter_mut().find(|t| t.row == row) {
            self.generation += 1;
            tile.generation = self.generation;
        }
    }

    pub(super) fn invalidate_if(&mut self, dirty: impl Fn(u32) -> bool) {
        for tile in &mut self.tiles {
            tile.stale |= dirty(tile.row);
        }
    }

    /// Use the pixels of a row again if they still show what is described by
    /// the signature.
    pub(super) fn reuse(&mut self, row: u32, signature: u64) -> bool {
        let Some(tile) = self.tiles.iter_mut().find(|t| t.row == row && t.signature == signature) else {
            return false;
        };
        tile.stale = false;
        true
    }

    pub(super) fn signature(&self, row: u32) -> Option<u64> {
        self.tiles.iter().find(|t| t.row == row && !t.stale).map(|t| t.signature)
    }

    pub(super) fn insert(&mut self, row: u32, pixels: Vec<u32>, signature: u64) {
        self.generation += 1;
        let gen = self.generation;

        if let Some(tile) = self.tiles.iter_mut().find(|t| t.row == row) {
            // Return old buffer to pool before replacing.
            let old = core::mem::replace(&mut tile.pixels, pixels);
            if self.free_bufs.len() < 32 {
                self.free_bufs.push(old);
            }
            tile.generation = gen;
            tile.signature = signature;
            tile.stale = false;
            return;
        }

        // Keep enough rows for the visible viewport and both prefetch margins.
        let bytes = core::mem::size_of_val(pixels.as_slice()).max(1);
        let capacity = self.scaled_limit.unwrap_or_else(|| (TILE_CACHE_BYTES / bytes).clamp(32, MAX_CACHED_TILES));
        while self.tiles.len() >= capacity {
            let min_idx = self
                .tiles
                .iter()
                .enumerate()
                .min_by_key(|(_, t)| t.generation)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let evicted = self.tiles.swap_remove(min_idx);
            if self.free_bufs.len() < 32 && self.tiles.len() < capacity {
                self.free_bufs.push(evicted.pixels);
            }
        }

        self.tiles.push(CachedTile {
            row,
            pixels,
            generation: gen,
            signature,
            stale: false,
        });
    }

    pub(super) fn invalidate_all(&mut self) {
        for tile in self.tiles.drain(..) {
            if self.free_bufs.len() < 32 {
                self.free_bufs.push(tile.pixels);
            }
        }
        self.generation = 0;
    }

    /// Take a buffer from the pool or allocate a new one.
    pub(super) fn take_buf(&mut self, pixel_count: usize, clear_color: u32) -> Vec<u32> {
        if let Some(mut buf) = self.free_bufs.pop() {
            buf.clear();
            buf.resize(pixel_count, clear_color);
            buf
        } else {
            let mut buf = Vec::with_capacity(pixel_count);
            buf.resize(pixel_count, clear_color);
            buf
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Tile canvas
// ═══════════════════════════════════════════════════════════════════════════

pub(super) struct TileCanvas {
    pub(super) row: u32,
    pub(super) canvas: ui::Canvas,
    pub(super) active: bool,
    pub(super) dirty: bool,
    /// Of the pixels it shows.
    pub(super) signature: u64,
    pub(super) w: u32,
    pub(super) h: u32,
}
