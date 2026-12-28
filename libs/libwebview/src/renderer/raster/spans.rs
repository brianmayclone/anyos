//! Solid boxes and borders. Only the two edges of a row need circle tests.
//! Subtract the inner span before touching any pixels of a hollow border.
use super::{apply_alpha_to_argb, blend_src_over, isqrt_i64, DrawKind};
use crate::renderer::types::BorderSides;

type Rect = (i32, i32, i32, i32);

pub(super) struct RoundedBox {
    pub rect: Rect,
    pub radii: [i32; 4],
}

/// Corners that need more than a whole side all shrink by the same share
/// (CSS Backgrounds 3, section 4.5), so that a quarter of a circle or a tab
/// with two round corners keeps its shape.
pub(in crate::renderer) fn fit(radii: [i32; 4], w: i32, h: i32) -> [i32; 4] {
    let radii = radii.map(|radius| i64::from(radius.max(0)));
    let [tl, tr, br, bl] = radii;
    let (mut side, mut sum) = (1, 1);
    for (length, both) in [(w, tl + tr), (h, tr + br), (w, br + bl), (h, bl + tl)] {
        let length = i64::from(length.max(0));
        if length * sum < side * both {
            (side, sum) = (length, both);
        }
    }
    radii.map(|radius| (radius * side / sum) as i32)
}

impl RoundedBox {
    fn inner(&self, widths: [i32; 4]) -> Option<Self> {
        let (x, y, w, h) = self.rect;
        let [top, right, bottom, left] = widths;
        let top = top.clamp(0, h);
        let right = right.clamp(0, w);
        let bottom = bottom.clamp(0, h);
        let left = left.clamp(0, w);
        let width = w - left - right;
        let height = h - top - bottom;
        if width <= 0 || height <= 0 {
            return None;
        }
        let [tl, tr, br, bl] = self.radii;
        // Keep the original inner radii for unequal borders. A thick border
        // on the opposite edge can remove part of a corner, without resizing it.
        Some(Self {
            rect: (x.saturating_add(left), y.saturating_add(top), width, height),
            radii: [
                (tl - left.max(top)).max(0),
                (tr - right.max(top)).max(0),
                (br - right.max(bottom)).max(0),
                (bl - left.max(bottom)).max(0),
            ],
        })
    }

    // Scan at eight subpixel heights. Each interval describes all covered
    // horizontal sample centers, so even a nearly horizontal arc is smooth.
    pub fn span(&self, row: i32) -> Span {
        let (x, y, w, h) = self.rect;
        let top = row - y;
        let bottom = h - 1 - top;
        let [tl, tr, br, bl] = self.radii;
        let mut lines = [(i64::from(x) * 8, (i64::from(x) + i64::from(w)) * 8); 8];
        if top < tl.max(tr) || bottom < bl.max(br) {
            for (i, (l, r)) in lines.iter_mut().enumerate() {
                let t = i64::from(top) * 8 + i as i64;
                let b = i64::from(bottom) * 8 + 7 - i as i64;
                *l += if top < tl { inset(tl, t) } else { inset(bl, b) };
                *r -= if top < tr { inset(tr, t) } else { inset(br, b) };
            }
        }
        Span { lines }
    }
}

pub(super) struct Span {
    lines: [(i64, i64); 8],
}

impl Span {
    // At either side one of the extreme scanlines always reaches farthest.
    pub fn limits(&self) -> [i32; 4] {
        let (a, b) = self.lines[0];
        let (c, d) = self.lines[7];
        let px = |n: i64| (n >> 3).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        [
            px(a.min(c)),
            px(a.max(c) + 7),
            px(b.min(d)),
            px(b.max(d) + 7),
        ]
    }

    pub fn coverage(&self, x: i32) -> u32 {
        let x = i64::from(x) * 8;
        self.lines
            .iter()
            .map(|&(l, r)| (r.min(x + 8) - l.max(x)).max(0) as u32)
            .sum()
    }
}

pub(super) fn inset(radius: i32, edge: i64) -> i64 {
    let r = i64::from(radius) * 16;
    let dy = r - edge * 2 - 1;
    if dy <= 0 {
        return 0;
    }
    // Twice the subpixel resolution puts sample centers at odd coordinates.
    let extent = if r <= 3_037_000_499 {
        isqrt_i64(r * r - dy * dy)
    } else {
        ((r as i128 * r as i128 - dy as i128 * dy as i128) as u128).isqrt() as i64
    };
    (r - extent) / 2
}

/// Two 16-bit lanes hold weighted red/blue and alpha/green pairs.
const LANES: u32 = 0x00ff00ff;

pub(super) struct SolidColor {
    color: u32,
    inverse: u32,
    rb: u32,
    ag: u32,
}

impl SolidColor {
    pub fn new(color: u32, opacity: Option<u8>) -> Self {
        // Group opacity previously painted one solid source into a transparent
        // scratch image, then multiplied its premultiplied channels. Compute
        // that pixel once, retaining both rounding steps.
        let (color, weight) = match opacity {
            Some(a) => (apply_alpha_to_argb(blend_src_over(0, color), a as u32), 255),
            None => (color, color >> 24),
        };
        let alpha = color >> 24;
        Self {
            color,
            inverse: 255 - alpha,
            rb: (color & LANES) * weight,
            ag: ((alpha * 255) << 16) | (((color >> 8) & 255) * weight),
        }
    }

    #[inline]
    pub fn fill(&self, line: &mut [u32]) {
        if self.inverse == 0 {
            line.fill(self.color);
            return;
        }
        for dst in line {
            let rb = self.rb + (*dst & LANES) * self.inverse;
            let ag = self.ag + ((*dst >> 8) & LANES) * self.inverse;
            *dst = div_255(rb) | (div_255(ag) << 8);
        }
    }
}

/// For n in 0..=255², floor(n/255) = (n + 1 + (n >> 8)) >> 8.
/// The largest intermediate is 65280, so the two lanes never carry.
#[inline]
fn div_255(pair: u32) -> u32 {
    ((pair + 0x00010001 + ((pair >> 8) & LANES)) >> 8) & LANES
}

/// Paint a border side by side. Every pixel belongs to the side it is
/// nearest to, measured in widths of that side.
pub(super) fn paint_sides(buf: *mut u32, stride: u32, buf_h: u32, rect: Rect, clip: Rect, sides: &BorderSides) {
    let (x, y, w, h) = rect;
    let (x0, y0) = (x.max(clip.0).max(0), y.max(clip.1).max(0));
    let x1 = x.saturating_add(w).min(clip.0.saturating_add(clip.2)).min(stride as i32);
    let y1 = y.saturating_add(h).min(clip.1.saturating_add(clip.3)).min(buf_h as i32);
    if x0 >= x1 || y0 >= y1 || buf.is_null() {
        return;
    }
    let outer = RoundedBox { rect, radii: fit(sides.radii, w, h) };
    let inner = outer.inner(sides.widths);
    let paints = sides.colors.map(|color| SolidColor::new(color, None));
    for row in y0..y1 {
        let shape = outer.span(row);
        let [start, _, _, end] = shape.limits();
        let hole = inner.as_ref().filter(|b| row >= b.rect.1 && row < b.rect.1.saturating_add(b.rect.3)).map(|b| b.span(row));
        let [_, b, c, _] = hole.as_ref().map_or([end; 4], Span::limits);
        let mut column = start.max(x0);
        while column < end.min(x1) {
            if column >= b && column < c {
                column = c;
                continue;
            }
            let n = shape.coverage(column).saturating_sub(hole.as_ref().map_or(0, |h| h.coverage(column)));
            // Twice the distance of the pixel centre from each edge.
            let (dx, dy) = (2 * (column - x) + 1, 2 * (row - y) + 1);
            let distance = [dy, 2 * w - dx, 2 * h - dy, dx];
            let mut side = 4;
            for i in 0..4 {
                if sides.widths[i] > 0 && (side == 4 || i64::from(distance[i]) * i64::from(sides.widths[side])
                    < i64::from(distance[side]) * i64::from(sides.widths[i])) {
                    side = i;
                }
            }
            if n > 0 && side < 4 && sides.colors[side] >> 24 != 0 && sides.shows(side, column - x, row - y, w, h) {
                let color = sides.colors[side];
                let pixel = unsafe { &mut *buf.add(row as usize * stride as usize + column as usize) };
                if n == 64 {
                    paints[side].fill(core::slice::from_mut(pixel));
                } else {
                    let edge = (color & 0x00ffffff) | ((((color >> 24) * n + 32) / 64) << 24);
                    SolidColor::new(edge, None).fill(core::slice::from_mut(pixel));
                }
            }
            column += 1;
        }
    }
}

impl BorderSides {
    /// Whether a dash, rather than a gap, covers this point of a side. The
    /// pattern starts and ends with a dash.
    fn shows(&self, side: usize, x: i32, y: i32, w: i32, h: i32) -> bool {
        let (dash, gap) = self.dashes[side];
        if dash <= 0 {
            return true;
        }
        let (at, length) = if side % 2 == 0 { (x, w) } else { (y, h) };
        // Stretch the gaps so that a whole number of periods fits.
        let (rest, period) = (i64::from(length - dash), i64::from(dash + gap));
        let count = (rest + period / 2) / period;
        count <= 0 || i64::from(at) * count % rest < i64::from(dash) * count
    }
}

/// Source geometry and clip are in destination coordinates. Preserve the
/// source corners when a tile or ancestor clip cuts through the box.
pub(super) fn paint_solid(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    rect: Rect,
    clip: Rect,
    kind: &DrawKind,
    opacity: Option<u8>,
) -> bool {
    let (color, radii, border) = match *kind {
        DrawKind::Rect { color } => (color, [0; 4], None),
        DrawKind::RoundedRect { color, radii } => (color, radii, None),
        DrawKind::RoundedBorder {
            color,
            radii,
            widths,
        } => (color, radii, Some(widths)),
        _ => return false,
    };
    let (x, y, w, h) = rect;
    let (cx, cy, cw, ch) = clip;
    let x0 = x.max(cx).max(0);
    let y0 = y.max(cy).max(0);
    let x1 = x
        .saturating_add(w)
        .min(cx.saturating_add(cw))
        .min(stride as i32);
    let y1 = y
        .saturating_add(h)
        .min(cy.saturating_add(ch))
        .min(buf_h as i32);
    if x0 >= x1 || y0 >= y1 || buf.is_null() || color >> 24 == 0 {
        return true;
    }
    let paint = SolidColor::new(color, opacity);
    if paint.inverse == 255 {
        return true;
    }
    let outer = RoundedBox {
        rect,
        radii: fit(radii, w, h),
    };
    let inner = border.and_then(|widths| outer.inner(widths));
    for row in y0..y1 {
        let shape = outer.span(row);
        let [start, full_start, full_end, end] = shape.limits();
        let left = start.max(x0);
        let right = end.min(x1);
        if left >= right {
            continue;
        }
        let hole = inner
            .as_ref()
            .filter(|b| row >= b.rect.1 && row < b.rect.1.saturating_add(b.rect.3))
            .map(|b| b.span(row));
        let [a, b, c, d] = hole.as_ref().map(Span::limits).unwrap_or([right; 4]);
        // Only boundary pixels need fractional alpha. Never blend the outer
        // and inner arcs separately: a thin border can cross a pixel twice.
        let mut x = left;
        while x < right {
            if x >= b && x < c {
                x = c;
                continue;
            }
            if x >= full_start && x < full_end && (x < a || x >= d) {
                let stop = right.min(full_end).min(if x < a { a } else { right });
                let line = unsafe {
                    core::slice::from_raw_parts_mut(
                        buf.add(row as usize * stride as usize + x as usize),
                        (stop - x) as usize,
                    )
                };
                paint.fill(line);
                x = stop;
                continue;
            }
            let n = shape
                .coverage(x)
                .saturating_sub(hole.as_ref().map_or(0, |h| h.coverage(x)));
            if n > 0 {
                let edge = (color & 0x00ffffff) | ((((color >> 24) * n + 32) / 64) << 24);
                let pixel = unsafe { &mut *buf.add(row as usize * stride as usize + x as usize) };
                SolidColor::new(edge, opacity).fill(core::slice::from_mut(pixel));
            }
            x += 1;
        }
    }
    true
}
