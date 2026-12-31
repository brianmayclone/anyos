//! Where the pages lie. All numbers are points of the window.
use anyos_std::Vec;
use libpdf::draw::{at, inverse};
use libpdf::{Document, Rect};

/// Points of the window for a point of a page at 100 %.
pub const FULL: f64 = 96. / 72.;
pub const GAP: f64 = 14.;
/// The largest page that the file format knows, in points.
const LARGEST: f64 = 14400.;

#[derive(Clone, Copy, PartialEq)]
pub enum Zoom {
    Width,
    Page,
    Percent(u32),
}

/// Place and size of a page.
#[derive(Clone, Copy)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Default)]
pub struct Layout {
    pub pages: Vec<Place>,
    pub scale: f64,
    pub size: (u32, u32),
}

/// The size of a page as it is shown.
pub fn size(document: &Document, page: usize) -> (f64, f64) {
    let p = &document.pages()[page];
    let (w, h) = ((p.crop[2] - p.crop[0]).clamp(1., LARGEST), (p.crop[3] - p.crop[1]).clamp(1., LARGEST));
    if p.rotation % 180 == 90 { (h, w) } else { (w, h) }
}

impl Layout {
    pub fn new(document: &Document, zoom: Zoom, room: (u32, u32)) -> Self {
        let sizes: Vec<(f64, f64)> = (0..document.pages().len()).map(|i| size(document, i)).collect();
        let widest = sizes.iter().fold(1f64, |m, s| m.max(s.0));
        let highest = sizes.iter().fold(1f64, |m, s| m.max(s.1));
        let across = (room.0 as f64 - 2. * GAP).max(40.) / widest;
        let scale = match zoom {
            // Small pages do not become huge.
            Zoom::Width => across.min(1.5 * FULL),
            Zoom::Page => across.min((room.1 as f64 - 2. * GAP).max(40.) / highest),
            Zoom::Percent(p) => p as f64 / 100. * FULL,
        };
        // Pictures of pages need memory for every pixel.
        let scale = scale.min(5000. / widest.max(highest)).max(0.02);
        Self::place(&sizes, scale, room.0 as f64, GAP, 0.)
    }
    /// A column of pages. `below` is left free under each of them.
    pub fn place(sizes: &[(f64, f64)], scale: f64, room: f64, gap: f64, below: f64) -> Self {
        let widest = sizes.iter().fold(0f64, |m, s| m.max(s.0)) * scale + 2. * gap;
        let across = room.max(widest);
        let mut y = gap;
        let pages = sizes.iter().map(|s| {
            let (w, h) = ((s.0 * scale + 0.5) as i64 as f64, (s.1 * scale + 0.5) as i64 as f64);
            let place = Place { x: ((across - w) / 2.) as i64 as f64, y, w, h };
            y += h + below + gap;
            place
        }).collect();
        Layout { pages, scale, size: (widest as u32, y as u32) }
    }
    /// Pages that lie between two heights.
    pub fn between(&self, top: f64, bottom: f64) -> core::ops::Range<usize> {
        let first = self.pages.partition_point(|p| p.y + p.h < top);
        first..self.pages.partition_point(|p| p.y < bottom).max(first)
    }
    /// The page at a place, or the one that is closest.
    pub fn page_at(&self, y: f64) -> usize {
        self.pages.partition_point(|p| p.y + p.h + GAP / 2. < y).min(self.pages.len().saturating_sub(1))
    }
}

/// From the page to a picture of it at `x` and `y`.
pub fn view(document: &Document, page: usize, x: f64, y: f64, w: f64, h: f64) -> [f64; 6] {
    let p = &document.pages()[page];
    let mut m = libpdfraster::view(p, p.rotation, w, h);
    m[4] += x;
    m[5] += y;
    m
}
/// A box of the window on the page.
pub fn to_page(view: [f64; 6], a: Rect) -> Rect {
    let Some(back) = inverse(view) else { return [0.; 4] };
    around(at(back, [a[0], a[1]]), at(back, [a[2], a[3]]))
}
pub fn from_page(view: [f64; 6], a: Rect) -> Rect {
    around(at(view, [a[0], a[1]]), at(view, [a[2], a[3]]))
}
pub fn around(a: [f64; 2], b: [f64; 2]) -> Rect {
    [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
}
