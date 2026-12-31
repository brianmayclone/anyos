//! The places of the pages of a PDF file.
use libpages::layout::LARGEST;
pub use libpages::layout::{around, from_page, to_page, Layout, Zoom, FULL, GAP};
use anyos_std::Vec;
use libpdf::Document;

pub fn sizes(document: &Document) -> Vec<(f64, f64)> {
    (0..document.pages().len()).map(|i| size(document, i)).collect()
}
/// The size of a page as it is shown.
pub fn size(document: &Document, page: usize) -> (f64, f64) {
    let p = &document.pages()[page];
    let (w, h) = ((p.crop[2] - p.crop[0]).clamp(1., LARGEST), (p.crop[3] - p.crop[1]).clamp(1., LARGEST));
    if p.rotation % 180 == 90 { (h, w) } else { (w, h) }
}

/// From the page to a picture of it at `x` and `y`.
pub fn view(document: &Document, page: usize, x: f64, y: f64, w: f64, h: f64) -> [f64; 6] {
    let p = &document.pages()[page];
    let mut m = libpdfraster::view(p, p.rotation, w, h);
    m[4] += x;
    m[5] += y;
    m
}
