//! Solid boxes and borders. Only the two edges of a row need circle tests.
//! Subtract the inner span before touching any pixels of a hollow border.
use super::{apply_alpha_to_argb, blend_src_over, isqrt_i64, DrawKind};

type Rect = (i32, i32, i32, i32);

struct RoundedBox {
    rect: Rect,
    radii: [i32; 4],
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

    fn span(&self, row: i32) -> (i32, i32) {
        let (x, y, w, h) = self.rect;
        let top = row - y;
        let bottom = h - 1 - top;
        let [tl, tr, br, bl] = self.radii;
        let left = if top < tl {
            inset(tl, top)
        } else {
            inset(bl, bottom)
        };
        let right = if top < tr {
            inset(tr, top)
        } else {
            inset(br, bottom)
        };
        (x.saturating_add(left), x.saturating_add(w - right))
    }
}

/// Solve dx² + dy² <= r² with the same integer edge positions on both
/// sides. Use the existing exact square root and wide products for big boxes.
#[inline]
fn inset(radius: i32, edge: i32) -> i32 {
    if edge >= radius {
        return 0;
    }
    let r = i64::from(radius);
    let dy = r - i64::from(edge);
    radius - isqrt_i64(r * r - dy * dy) as i32
}

/// Two 16-bit lanes hold weighted red/blue and alpha/green pairs.
const LANES: u32 = 0x00ff00ff;

struct SolidColor {
    color: u32,
    inverse: u32,
    rb: u32,
    ag: u32,
}

impl SolidColor {
    fn new(color: u32, opacity: Option<u8>) -> Self {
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
    fn fill(&self, line: &mut [u32]) {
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
        radii: radii.map(|r| r.clamp(0, w.min(h) / 2)),
    };
    let inner = border.and_then(|widths| outer.inner(widths));
    for row in y0..y1 {
        let (start, end) = outer.span(row);
        let (left, right) = (start.max(x0), end.min(x1));
        if left >= right {
            continue;
        }
        // Both limits are clipped to the buffer above. Borrow exactly the
        // visible part of this row, including when the tile starts mid-box.
        let dst = unsafe {
            core::slice::from_raw_parts_mut(
                buf.add(row as usize * stride as usize + left as usize),
                (right - left) as usize,
            )
        };
        if let Some(inner) = &inner {
            let (_, top, _, height) = inner.rect;
            if row >= top && row < top.saturating_add(height) {
                let (l, r) = inner.span(row);
                let (l, r) = (l.max(left), r.min(right));
                if l < r {
                    paint.fill(&mut dst[..(l - left) as usize]);
                    paint.fill(&mut dst[(r - left) as usize..]);
                    continue;
                }
            }
        }
        paint.fill(dst);
    }
    true
}
