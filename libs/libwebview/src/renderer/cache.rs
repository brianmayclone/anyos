use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

// ═══════════════════════════════════════════════════════════════════════════
// Image cache
// ═══════════════════════════════════════════════════════════════════════════

/// Maximum total decoded image bytes in the cache.
///
/// Surf is a desktop browser and should use available RAM to avoid decoding
/// and re-fetching images while scrolling image-heavy pages.
const IMAGE_CACHE_MAX_BYTES: usize = 384 * 1024 * 1024;
/// When we cross the hard cap, trim to a softer target so we do not thrash
/// around the limit by evicting only one entry per insertion.
const IMAGE_CACHE_TRIM_TARGET_BYTES: usize = 288 * 1024 * 1024;
/// Small UI images and inline SVG logos are cheap but visually important.
/// Prefer evicting article-sized images before dropping these.
const IMAGE_CACHE_SMALL_IMAGE_PROTECT_BYTES: usize = 2 * 1024 * 1024;
pub const PROGRESSIVE_BAND_VIEWPORTS_BEFORE: i32 = 1;
pub const PROGRESSIVE_BAND_VIEWPORTS_AFTER: i32 = 3;

// Derived pixels are allocated during paint, independently of decoded-image
// insertion. Bound them across all tabs and release the charge with the entry.
use core::sync::atomic::{AtomicUsize, Ordering};
static SCALED_WORDS: AtomicUsize = AtomicUsize::new(0);
const MAX_SCALED_WORDS: usize = 16 * 1024 * 1024 / 4;

pub(super) struct ScaledRows {
    width: usize,
    // The last word of each row marks completion. A clipped first paint
    // must never expose unpainted rows on a later scroll.
    data: Vec<u32>,
}

impl ScaledRows {
    pub(super) fn prepare(slot: &mut Option<Self>, width: usize, height: usize) -> Option<&mut Self> {
        let words = width.checked_add(1)?.checked_mul(height)?;
        if !(4096..=MAX_SCALED_WORDS / 8).contains(&words) { return None; }
        if !slot.as_ref().is_some_and(|s| s.width == width && s.data.len() == words) {
            *slot = None;
            SCALED_WORDS.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                (used + words <= MAX_SCALED_WORDS).then_some(used + words)
            }).ok()?;
            let mut data = Vec::new();
            if data.try_reserve_exact(words).is_err() {
                SCALED_WORDS.fetch_sub(words, Ordering::Relaxed);
                return None;
            }
            data.resize(words, 0);
            *slot = Some(Self { width, data });
        }
        slot.as_mut()
    }

    pub(super) fn row(&mut self, y: usize) -> (&mut [u32], &mut u32) {
        let start = y * (self.width + 1);
        let (pixels, marker) = self.data[start..].split_at_mut(self.width);
        (pixels, &mut marker[0])
    }
}

impl Drop for ScaledRows {
    fn drop(&mut self) {
        SCALED_WORDS.fetch_sub(self.data.len(), Ordering::Relaxed);
    }
}

/// What the pixels of an image say about its natural size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extent {
    /// They have it.
    Fixed,
    /// Vector viewport with an intrinsic ratio but no intrinsic CSS size.
    Ratio,
    /// A vector picture with neither: it takes any size, one unit a pixel.
    Free,
}

/// Image cache entry (decoded pixel data).
pub struct ImageEntry {
    pub src: String,
    /// Shared with the scripts of the page, which may paint them on a canvas.
    pub pixels: Arc<Vec<u32>>,
    pub width: u32,
    pub height: u32,
    pub(crate) extent: Extent,
    /// Every step of loading it stayed at the origin of the document.
    pub(crate) own_origin: bool,
    /// Independent of URL, tab, allocator address and LRU touches.
    pub(super) revision: u64,
    pub(super) opaque: bool,
    pub(super) scaled_rows: RefCell<Option<ScaledRows>>,
    /// Set for vector pictures that can be drawn in other sizes.
    pub(super) drawing: Option<super::Drawing>,
    pub(super) sizes: super::drawing::Sizes,
    /// LRU generation (higher = more recently used).
    generation: Cell<u64>,
}

impl ImageEntry {
    /// Compute the per-pixel metadata while the producer still owns the
    /// image. Only the cache's owner assigns the LRU generation.
    pub(crate) fn prepare(src: String, pixels: Vec<u32>, width: u32, height: u32) -> Option<Self> {
        let expected = (width as usize).checked_mul(height as usize)?;
        if expected == 0 || pixels.len() < expected {
            return None;
        }
        let revision = Self::next_revision();
        let opaque = pixels[..expected].iter().all(|p| p >> 24 == 255);
        Some(Self { src, pixels: Arc::new(pixels), width, height, extent: Extent::Fixed, own_origin: false, revision, opaque, scaled_rows: RefCell::new(None), drawing: None, sizes: Default::default(), generation: Cell::new(0) })
    }

    /// The same picture under another name, without a copy of the pixels.
    pub(crate) fn alias(&self, src: String) -> Self {
        Self {
            src,
            pixels: self.pixels.clone(),
            width: self.width,
            height: self.height,
            extent: self.extent,
            own_origin: self.own_origin,
            revision: Self::next_revision(),
            opaque: self.opaque,
            scaled_rows: RefCell::new(None),
            drawing: self.drawing.clone(),
            sizes: Default::default(),
            generation: Cell::new(0),
        }
    }

    fn next_revision() -> u64 {
        static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
        NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
    }

    /// Size in bytes of the decoded pixel data.
    fn byte_size(&self) -> usize {
        self.pixels.len() * 4
    }

    pub(crate) fn has_pixels(&self) -> bool {
        !self.pixels.is_empty() && self.width > 0 && self.height > 0
    }
}

/// iframe snapshot pseudo-images are produced by the snapshot renderer, not
/// fetched from the network; once evicted they cannot be re-decoded on
/// demand. They must never be auto-evicted (see `iframe_snapshot_key`).
fn is_iframe_snapshot_src(src: &str) -> bool {
    src.starts_with("__iframe_") || src.starts_with("__canvas_") || src.starts_with("__video_")
}

/// LRU cache of decoded images with a total byte-size cap.
pub struct ImageCache {
    pub entries: Vec<ImageEntry>,
    generation: Cell<u64>,
    total_bytes: usize,
    /// Sources whose pixels were evicted but were looked up again during
    /// rasterization. Drained by the embedder to re-fetch/re-decode them.
    evicted_misses: RefCell<Vec<String>>,
}

impl ImageCache {
    pub fn new() -> Self {
        ImageCache {
            entries: Vec::new(),
            generation: Cell::new(0),
            total_bytes: 0,
            evicted_misses: RefCell::new(Vec::new()),
        }
    }

    /// What a layout needs to know about the images.
    pub(crate) fn sizes(&self) -> Vec<(String, u32, u32, Extent)> {
        self.entries.iter().map(|e| (e.src.clone(), e.width, e.height, e.extent)).collect()
    }

    pub(crate) fn has_sizes(&self, sizes: &[(String, u32, u32, Extent)]) -> bool {
        self.entries.len() == sizes.len()
            && self.entries.iter().zip(sizes).all(|(e, size)| (&e.src, e.width, e.height, e.extent) == (&size.0, size.1, size.2, size.3))
    }

    pub(crate) fn with_sizes(sizes: &[(String, u32, u32, Extent)]) -> Self {
        let mut cache = Self::new();
        cache.entries.extend(sizes.iter().map(|(src, width, height, extent)| ImageEntry {
            src: src.clone(),
            pixels: Arc::default(),
            width: *width,
            height: *height,
            extent: *extent,
            own_origin: false,
            revision: ImageEntry::next_revision(),
            opaque: false,
            scaled_rows: RefCell::new(None),
            drawing: None,
            sizes: Default::default(),
            generation: Cell::new(0),
        }));
        cache
    }

    fn note_evicted_miss(&self, src: &str) {
        let mut misses = self.evicted_misses.borrow_mut();
        if misses.len() >= 64 || misses.iter().any(|s| s == src) {
            return;
        }
        misses.push(String::from(src));
    }

    /// Drain the evicted-but-needed sources recorded during rasterization.
    pub fn take_evicted_misses(&mut self) -> Vec<String> {
        core::mem::take(&mut *self.evicted_misses.borrow_mut())
    }

    fn bump_generation(&self) -> u64 {
        let next = self.generation.get().saturating_add(1);
        self.generation.set(next);
        next
    }

    /// Look up a cached image by URL.  Bumps the LRU generation on hit.
    pub fn get(&mut self, src: &str) -> Option<&ImageEntry> {
        let gen = self.bump_generation();
        if let Some(entry) = self.entries.iter().find(|e| e.src == src) {
            entry.generation.set(gen);
            if !entry.has_pixels() {
                self.note_evicted_miss(src);
            }
            return Some(entry);
        }
        None
    }

    /// Read-only lookup. Bumps the LRU generation so painted images stay hot.
    pub fn get_ref(&self, src: &str) -> Option<&ImageEntry> {
        if let Some(entry) = self.entries.iter().find(|e| e.src == src) {
            let gen = self.bump_generation();
            entry.generation.set(gen);
            if !entry.has_pixels() {
                // Pixels were evicted under memory pressure but the painter
                // still needs them: ask the embedder to re-fetch.
                self.note_evicted_miss(src);
            }
            return Some(entry);
        }
        None
    }

    /// A dimension or readiness query is not a request to paint. Scanning
    /// the entire DOM must neither change LRU order nor queue network work.
    pub(crate) fn peek(&self, src: &str) -> Option<&ImageEntry> {
        self.entries.iter().find(|e| e.src == src)
    }

    pub fn has_pixels_for(&self, src: &str) -> bool {
        self.peek(src).is_some_and(|e| e.has_pixels())
    }

    /// Exchange opaque decoder buffers with the cache. A video update must
    /// invalidate GPU textures even if allocation addresses are reused.
    pub(crate) fn swap_video_frame(&mut self, src: String, frame: &mut Vec<u32>, w: u32, h: u32) {
        if (w as usize).checked_mul(h as usize) != Some(frame.len()) || frame.is_empty() {
            return;
        }
        let generation = self.bump_generation();
        if let Some(entry) = self.entries.iter_mut().find(|e| e.src == src) {
            if entry.width == w && entry.height == h && entry.pixels.len() == frame.len() {
                match Arc::get_mut(&mut entry.pixels) {
                    Some(pixels) => core::mem::swap(frame, pixels),
                    None => entry.pixels = Arc::new(frame.clone()),
                }
                entry.generation.set(generation);
                entry.scaled_rows.get_mut().take();
                entry.opaque = true;
                entry.revision = ImageEntry::next_revision();
                return;
            }
        }
        self.add(src, frame.clone(), w, h);
    }

    /// Add a decoded image.  Evicts LRU entries if the cache exceeds the byte cap.
    pub fn add(&mut self, src: String, pixels: Vec<u32>, width: u32, height: u32) {
        if let Some(entry) = ImageEntry::prepare(src, pixels, width, height) {
            self.add_prepared(entry);
        }
    }

    pub(crate) fn add_prepared(&mut self, entry: ImageEntry) {
        self.add_for_view(entry, BTreeSet::new);
    }

    pub(crate) fn add_for_view<'a>(
        &mut self,
        entry: ImageEntry,
        visible: impl FnOnce() -> BTreeSet<&'a str>,
    ) {
        entry.generation.set(self.bump_generation());
        self.total_bytes += entry.byte_size();
        if let Some(previous) = self.entries.iter_mut().find(|old| old.src == entry.src) {
            self.total_bytes -= previous.byte_size();
            *previous = entry;
        } else {
            self.entries.push(entry);
        }
        if self.total_bytes > IMAGE_CACHE_MAX_BYTES {
            self.trim_to(IMAGE_CACHE_TRIM_TARGET_BYTES, IMAGE_CACHE_MAX_BYTES, &visible());
        }
    }

    /// Give a vector picture its document.
    pub(crate) fn set_drawing(&mut self, src: &str, drawing: super::Drawing) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.src == src) {
            if drawing.is_free() {
                entry.extent = Extent::Free;
            }
            entry.drawing = Some(drawing);
        }
    }

    pub(crate) fn set_own_origin(&mut self, src: &str, own: bool) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.src == src) {
            entry.own_origin = own;
        }
    }

    pub(crate) fn drawing(&self, src: &str) -> Option<super::Drawing> {
        self.peek(src)?.drawing.clone()
    }

    /// Drop an obsolete synthetic image when a DOM subtree is replaced.
    pub(crate) fn remove(&mut self, src: &str) {
        if let Some(index) = self.entries.iter().position(|e| e.src == src) {
            self.total_bytes -= self.entries.swap_remove(index).byte_size();
        }
    }

    /// Drop all cached images (called on page navigation).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
        self.evicted_misses.borrow_mut().clear();
    }

    /// Give back the pixels of all pictures that can be fetched again. Their
    /// sizes stay, so nothing moves on the page.
    pub(crate) fn release(&mut self) -> usize {
        let before = self.total_bytes;
        for entry in &mut self.entries {
            if entry.src.starts_with("__") || !entry.has_pixels() {
                continue;
            }
            self.total_bytes -= entry.byte_size();
            entry.scaled_rows.get_mut().take();
            entry.sizes = Default::default();
            entry.pixels = Arc::default();
        }
        before - self.total_bytes
    }

    fn trim_to(&mut self, target: usize, limit: usize, visible: &BTreeSet<&str>) {
        // Rank once per trim. Background loads can be newer than the photo
        // on screen, even when it has not moved for several seconds.
        let mut candidates: Vec<_> = self.entries.iter().enumerate()
            .filter(|(_, e)| e.has_pixels() && !is_iframe_snapshot_src(&e.src))
            .map(|(i, e)| (
                visible.contains(e.src.as_str()),
                e.byte_size() <= IMAGE_CACHE_SMALL_IMAGE_PROTECT_BYTES,
                e.generation.get(),
                i,
            ))
            .collect();
        candidates.sort_unstable();
        for (on_screen, _, _, i) in candidates {
            if self.total_bytes <= target || (on_screen && self.total_bytes <= limit) {
                break;
            }
            let entry = &mut self.entries[i];
            self.total_bytes -= entry.byte_size();
            // clear() would retain the entire allocation for an empty image.
            entry.scaled_rows.get_mut().take();
            entry.sizes = Default::default();
            entry.pixels = Arc::default();
        }
    }
}

#[cfg(test)]
mod prepared_image_tests {
    use super::*;

    #[test]
    fn background_decode_does_not_displace_visible_photo_or_queue_layout_misses() {
        let mut cache = ImageCache::new();
        cache.add("visible".into(), alloc::vec![1; 8], 4, 2);
        cache.add("later".into(), alloc::vec![2; 4], 2, 2);
        cache.trim_to(24, 32, &BTreeSet::from(["visible"]));
        assert_eq!(cache.total_bytes, 32);
        assert!(cache.has_pixels_for("visible"));
        assert!(!cache.has_pixels_for("later"));
        let metadata = cache.peek("later").unwrap();
        assert_eq!((metadata.width, metadata.height, metadata.pixels.capacity()), (2, 2, 0));
        assert!(cache.take_evicted_misses().is_empty());
        cache.get_ref("later");
        assert_eq!(cache.take_evicted_misses(), ["later"]);
        cache.trim_to(8, 16, &BTreeSet::from(["visible"]));
        assert_eq!(cache.total_bytes, 0);
    }

    #[test]
    fn released_pictures_keep_their_size_and_are_asked_for_again() {
        let mut cache = ImageCache::new();
        cache.add("photo.jpg".into(), alloc::vec![1; 8], 4, 2);
        cache.add("__svg_7__".into(), alloc::vec![2; 4], 2, 2);
        assert_eq!(cache.release(), 32);
        assert_eq!(cache.release(), 0);
        assert_eq!(cache.total_bytes, 16);
        assert!(cache.has_pixels_for("__svg_7__"));
        assert_eq!(cache.sizes()[0], ("photo.jpg".into(), 4, 2, Extent::Fixed));
        assert!(cache.take_evicted_misses().is_empty());
        cache.get_ref("photo.jpg");
        assert_eq!(cache.take_evicted_misses(), ["photo.jpg"]);
        cache.add("photo.jpg".into(), alloc::vec![1; 8], 4, 2);
        assert_eq!(cache.total_bytes, 48);
    }

    #[test]
    fn prepared_replacement_keeps_alpha_lru_and_memory_accounting() {
        let mut cache = ImageCache::new();
        cache.add("frame".into(), alloc::vec![0xff000000; 4], 2, 2);
        let before = cache.get_ref("frame").unwrap();
        let revision = before.revision;
        let old_generation = before.generation.get();
        assert!(before.opaque);
        let next = ImageEntry::prepare("frame".into(), alloc::vec![0, 0xff000000], 2, 1).unwrap();
        assert_ne!(next.revision, revision);
        cache.add_prepared(next);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.total_bytes, 8);
        let current = &cache.entries[0];
        assert!(!current.opaque);
        assert!(current.generation.get() > old_generation);
        assert!(ImageEntry::prepare("frame".into(), alloc::vec![1], 2, 1).is_none());
        assert!(ImageEntry::prepare("frame".into(), Vec::new(), 0, 0).is_none());
    }
}
