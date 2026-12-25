//! Vector pictures drawn again in the size they are shown in. Their pixels in
//! the cache have the natural size, which decides the layout.

use super::ImageEntry;
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::cell::OnceCell;

/// Draws an SVG document into this many pixels.
pub type SvgRenderer = fn(&[u8], u32, u32) -> Option<Vec<u32>>;

/// Larger documents take too long to draw while painting.
const MAX_BYTES: usize = 24 * 1024;
const MAX_PIXELS: u64 = 768 * 768;
/// An animated size must not draw the picture anew for every frame.
const MAX_SIZES: usize = 4;

#[derive(Clone)]
pub struct Drawing {
    data: Arc<[u8]>,
    render: SvgRenderer,
}

impl Drawing {
    pub fn new(data: &[u8], render: SvgRenderer) -> Option<Self> {
        (data.len() <= MAX_BYTES).then(|| Self { data: data.into(), render })
    }
}

/// The sizes drawn so far, a list that only grows while painting.
#[derive(Default)]
pub(super) struct Sizes(OnceCell<Box<Drawn>>);

struct Drawn {
    size: (u32, u32),
    image: Option<ImageEntry>,
    next: Sizes,
}

impl ImageEntry {
    /// The picture for painting it in this size.
    pub(super) fn drawn_at(&self, w: i32, h: i32) -> &ImageEntry {
        let Some(drawing) = &self.drawing else { return self };
        let size = (w.max(0) as u32, h.max(0) as u32);
        let area = size.0 as u64 * size.1 as u64;
        // Stretched pictures would need more than a size.
        let skew = (size.0 as i64 * self.height as i64 - size.1 as i64 * self.width as i64).unsigned_abs();
        if size == (self.width, self.height) || area == 0 || area > MAX_PIXELS || skew > self.width.max(self.height) as u64 {
            return self;
        }
        let mut sizes = &self.sizes;
        for _ in 0..MAX_SIZES {
            let drawn = sizes.0.get_or_init(|| {
                let pixels = (drawing.render)(&drawing.data, size.0, size.1);
                let image = pixels.and_then(|pixels| ImageEntry::prepare(self.src.clone(), pixels, size.0, size.1));
                Box::new(Drawn { size, image, next: Sizes::default() })
            });
            if drawn.size == size {
                return drawn.image.as_ref().unwrap_or(self);
            }
            sizes = &drawn.next;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_drawn_once_in_each_size() {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static DRAWN: AtomicUsize = AtomicUsize::new(0);
        let render: SvgRenderer = |data, w, h| {
            DRAWN.fetch_add(1, Ordering::Relaxed);
            assert_eq!(data, b"<svg/>");
            Some(alloc::vec![7; (w * h) as usize])
        };
        let mut image = ImageEntry::prepare("a.svg".into(), alloc::vec![1; 4 * 2], 4, 2).unwrap();
        assert_eq!(image.drawn_at(8, 4).width, 4);
        image.drawing = Drawing::new(b"<svg/>", render);
        for (w, h, pixel) in [(4, 2, 1), (8, 4, 7), (8, 4, 7), (12, 6, 7), (8, 8, 1), (0, 0, 1)] {
            let drawn = image.drawn_at(w, h);
            assert_eq!(drawn.pixels[0], pixel, "{w}x{h}");
            assert_eq!(drawn.width as i32, if pixel == 7 { w } else { 4 });
        }
        assert_eq!(DRAWN.load(Ordering::Relaxed), 2);
        for w in 4..40 {
            image.drawn_at(2 * w, w);
        }
        assert_eq!(DRAWN.load(Ordering::Relaxed), MAX_SIZES);
        assert!(Drawing::new(&alloc::vec![b' '; MAX_BYTES + 1], render).is_none());
    }
}
