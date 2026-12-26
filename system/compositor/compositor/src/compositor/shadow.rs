//! Window shadows: light from above, a tight contact shadow and a hairline.
//! Only the corners differ between window sizes. Keep one patch and repeat
//! its middle row and column, so opening and resizing stay cheap.

use alloc::vec::Vec;

/// Everything that depends on the display scale and the theme.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Style {
    pub spread: i32,
    pub offset: i32,
    pub radius: i32,
    /// Width of the hairline in physical pixels; zero for client shapes.
    pub line: i32,
    pub light: bool,
}

pub(crate) struct Shadow {
    pub(crate) style: Style,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Mirrored horizontally: only the left part is stored.
    cols: i32,
    top: i32,
    bottom: i32,
    /// Straight ARGB for the focused and the unfocused window.
    pixels: [Vec<u32>; 2],
}

const FINE: i32 = 16;

fn isqrt(n: u32) -> i32 {
    if n == 0 { return 0; }
    let (mut x, mut y) = (n, n / 2 + 1);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x as i32
}

/// Distance of a pixel centre to a rounded box in 1/16 pixels.
fn distance(x: i32, y: i32, w: i32, h: i32, r: i32) -> i32 {
    let r = r.min(w / 2).min(h / 2) * FINE;
    let axis = |v: i32, len: i32| {
        let v = v * FINE + FINE / 2;
        (r - v).max(v - (len * FINE - r))
    };
    let (dx, dy) = (axis(x, w), axis(y, h));
    if dx > 0 && dy > 0 {
        isqrt((dx * dx + dy * dy) as u32) - r
    } else {
        dx.max(dy) - r
    }
}

/// Smooth falloff without a visible outer edge: peak * (1-t)^2 * (1+t/2).
fn soft(dist: i32, reach: i32, peak: i32) -> i32 {
    let reach = reach * FINE;
    let d = dist.clamp(0, reach) as i64;
    let rest = reach as i64 - d;
    let (r, p) = (reach as i64, peak as i64);
    (p * rest * rest * (2 * r + d) * 2 / (2 * r * r * r)) as i32 / 2
}

fn over(top: u32, alpha: i32) -> u32 {
    // A translucent line over black: straight colour, combined alpha.
    let a = (top >> 24) as i32;
    let total = a + alpha * (255 - a) / 255;
    if total == 0 { return 0; }
    let v = (top & 255) as i32 * a / total;
    (total as u32) << 24 | (v as u32) * 0x010101
}

impl Shadow {
    pub fn new(width: u32, height: u32, style: Style) -> Self {
        let (w, h) = (width as i32, height as i32);
        let Style { spread, offset, radius, line, light } = style;
        // A wide blur rounds its corners more than the window itself.
        let round = radius + spread / 3;
        let reach = spread + round + offset + 1;
        let full = h + 2 * spread;
        let cols = reach.min((w + 2 * spread + 1) / 2);
        let (top, bottom) = if full > 2 * reach { (reach, reach) } else { (full, 0) };
        let contact = (spread / 6).max(2);
        let mut pixels = [Vec::new(), Vec::new()];
        for (out, focused) in pixels.iter_mut().zip([true, false]) {
            let (key, near, edge) = match (focused, light) {
                (true, true) => (74, 30, 0x2a000000),
                (false, true) => (36, 20, 0x22000000),
                (true, false) => (120, 60, 0x3cffffff),
                (false, false) => (64, 40, 0x2affffff),
            };
            out.reserve_exact((cols * (top + bottom)) as usize);
            for row in 0..top + bottom {
                let y = if row < top { row } else { full - (top + bottom - row) };
                for x in 0..cols {
                    // The cache starts at the shadow, the window lies higher.
                    let ambient = distance(x - spread, y - spread, w, h, round);
                    let own = distance(x - spread, y - spread + offset, w, h, radius);
                    let far = soft(ambient, spread, key);
                    let close = soft(own, contact, near);
                    let mut alpha = far + close * (255 - far) / 255;
                    let mut color = 0;
                    if line > 0 {
                        // Coverage of a ring directly around the silhouette.
                        let c = (line * FINE + FINE / 2 - own).clamp(0, FINE)
                            .min((own + FINE / 2).clamp(0, FINE));
                        color = ((edge >> 24) * c as u32 / FINE as u32) << 24 | edge & 0xffffff;
                    }
                    alpha = alpha.clamp(0, 255);
                    out.push(over(color, alpha));
                }
            }
        }
        Self { style, width, height, cols, top, bottom, pixels }
    }

    pub fn matches(&self, width: u32, height: u32, style: Style) -> bool {
        self.width == width && self.height == height && self.style == style
    }

    /// Stored row for a line of the complete shadow.
    pub fn row(&self, y: i32, focused: bool) -> &[u32] {
        let full = self.height as i32 + 2 * self.style.spread;
        let row = if y < self.top {
            y
        } else if y >= full - self.bottom {
            y - full + self.top + self.bottom
        } else {
            self.top - 1
        };
        let start = (row * self.cols) as usize;
        &self.pixels[!focused as usize][start..start + self.cols as usize]
    }

    /// Pixels of a stored row from column `x` on. The right part mirrors the
    /// left one, the last stored pixel repeats in between.
    pub fn copy(&self, row: &[u32], x: i32, out: &mut [u32]) {
        let full = self.width as i32 + 2 * self.style.spread;
        let end = x + out.len() as i32;
        let left = self.cols.clamp(x, end);
        let right = (full - self.cols).clamp(left, end);
        let (start, rest) = out.split_at_mut((left - x) as usize);
        let (middle, mirrored) = rest.split_at_mut((right - left) as usize);
        if !start.is_empty() {
            start.copy_from_slice(&row[x as usize..left as usize]);
        }
        middle.fill(row[self.cols as usize - 1]);
        if !mirrored.is_empty() {
            let from = &row[(full - end) as usize..(full - right) as usize];
            for (to, &pixel) in mirrored.iter_mut().zip(from.iter().rev()) {
                *to = pixel;
            }
        }
    }

    /// One pixel of a stored row: what `copy` has to give for column `x`.
    #[cfg(test)]
    pub fn at(&self, row: &[u32], x: i32) -> u32 {
        let full = self.width as i32 + 2 * self.style.spread;
        row[x.min(full - 1 - x).min(self.cols - 1) as usize]
    }
}

#[test]
fn copied_rows_mirror_the_left_part() {
    for (width, height) in [(1, 1), (7, 9), (60, 40), (61, 41), (900, 700)] {
        for spread in [3, 24, 40] {
            let style = Style { spread, offset: 6, radius: 10, line: 1, light: false };
            let shadow = Shadow::new(width, height, style);
            let full = width as i32 + 2 * spread;
            for y in 0..height as i32 + 2 * spread {
                let row = shadow.row(y, y % 2 == 0);
                for (x, len) in [(0, full), (1, full - 1), (full / 2, full - full / 2), (full / 3, 2), (full - 1, 1), (2, 0)] {
                    let mut out = alloc::vec![0; len as usize];
                    shadow.copy(row, x, &mut out);
                    assert!(out.iter().zip(x..).all(|(&p, x)| p == shadow.at(row, x)), "{width}x{height} {spread} {y} {x} {len}");
                }
            }
        }
    }
}
