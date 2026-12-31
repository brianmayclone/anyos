//! Drawing into the pixels of a window.
use libpdf::Rect;

pub fn blend(below: u32, colour: u32, alpha: u32) -> u32 {
    let mix = |shift: u32| (((colour >> shift & 255) * alpha + (below >> shift & 255) * (255 - alpha)) / 255) << shift;
    0xff00_0000 | mix(16) | mix(8) | mix(0)
}
/// Fills a box, given in pixels.
pub fn fill(frame: &mut [u32], size: (usize, usize), a: [i32; 4], colour: u32, alpha: u32) {
    let limit = |v: i32, most: usize| v.clamp(0, most as i32) as usize;
    let (l, r) = (limit(a[0], size.0), limit(a[2], size.0));
    for y in limit(a[1], size.1)..limit(a[3], size.1) {
        if l < r {
            for p in &mut frame[y * size.0 + l..y * size.0 + r] {
                *p = blend(*p, colour, alpha);
            }
        }
    }
}
pub fn frame_box(frame: &mut [u32], size: (usize, usize), a: [i32; 4], colour: u32, thick: i32) {
    let [l, t, r, b] = a;
    for part in [[l, t, r, t + thick], [l, b - thick, r, b], [l, t + thick, l + thick, b - thick], [r - thick, t + thick, r, b - thick]] {
        fill(frame, size, part, colour, 255);
    }
}

/// Copies the picture of a page to its place.
pub fn copy(frame: &mut [u32], size: (usize, usize), pixels: &[u32], w: usize, h: usize, x: i32, y: i32) {
    let left = x.max(0) as usize;
    let right = (x + w as i32).clamp(0, size.0 as i32) as usize;
    if left >= right {
        return;
    }
    let from = (left as i32 - x) as usize;
    for row in y.max(0)..(y + h as i32).min(size.1 as i32) {
        let source = (row - y) as usize * w + from;
        let to = row as usize * size.0;
        frame[to + left..to + right].copy_from_slice(&pixels[source..source + right - left]);
    }
}

/// Handles of a note at its corners, in pixels.
pub fn handles(b: Rect) -> [[f64; 2]; 4] {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

/// The matrix that takes one box to another.
pub fn between(from: Rect, to: Rect) -> [f64; 6] {
    let part = |i: usize| if from[i + 2] - from[i] > 1e-6 { (to[i + 2] - to[i]) / (from[i + 2] - from[i]) } else { 1. };
    let (x, y) = (part(0), part(1));
    [x, 0., 0., y, to[0] - from[0] * x, to[1] - from[1] * y]
}
pub fn rgb(colour: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| (colour >> s & 255) as f64 / 255.)
}
