//! A panel owns its transparent layer. Resolve the one-pixel stroke and
//! interior together so coverage is applied only once at the silhouette.
#[allow(dead_code)]
#[path = "../../../../libs/librender/src/coverage.rs"]
mod arc;

pub(super) fn paint(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    radius: u32,
    fill: u32,
    stroke: u32,
) {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || pixels.len() < w * h {
        return;
    }
    for (y, row) in pixels[..w * h].chunks_exact_mut(w).enumerate() {
        if y == 0 || y == h - 1 {
            row.fill(stroke);
        } else {
            row.fill(fill);
            row[0] = stroke;
            row[w - 1] = stroke;
        }
    }
    let r = radius.min(width / 2).min(height / 2) as i32;
    for y in 0..r {
        for x in 0..r {
            let outer = arc::samples(x, y, r);
            let inner = if x == 0 || y == 0 {
                0
            } else {
                arc::samples(x - 1, y - 1, r - 1)
            };
            // Accumulate in premultiplied form, store straight ARGB for the compositor.
            let a = inner * (fill >> 24);
            let b = (outer - inner) * (stroke >> 24);
            let total = a + b;
            let color = if total == 0 {
                0
            } else {
                let channel = |shift: u32| {
                    (((fill >> shift) & 255) * a + ((stroke >> shift) & 255) * b + total / 2)
                        / total
                };
                ((total + 32) / 64) << 24 | channel(16) << 16 | channel(8) << 8 | channel(0)
            };
            for row in [y as usize, h - 1 - y as usize] {
                pixels[row * w + x as usize] = color;
                pixels[row * w + w - 1 - x as usize] = color;
            }
        }
    }
}
