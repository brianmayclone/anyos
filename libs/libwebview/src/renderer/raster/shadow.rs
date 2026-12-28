//! Box shadows (CSS Backgrounds 3, section 6.1). The blur is a Gaussian whose
//! standard deviation is half the blur radius. It is computed per pixel from
//! its integral: a straight edge needs one difference, a round corner the sum
//! of a few slices.
use alloc::vec::Vec;

use super::spans::{fit, inset, RoundedBox, SolidColor, Span};

type Rect = (i32, i32, i32, i32);

/// All areas are relative to the corner of the draw command.
#[derive(Clone, Copy, Debug)]
pub(in crate::renderer) struct Shadow {
    pub color: u32,
    pub blur: i32,
    /// What casts the shadow, for an inner one the hole in it.
    pub shape: Rect,
    pub radii: [i32; 4],
    /// The box itself: outer shadows leave it out, inner ones stay in it.
    pub around: Rect,
    pub around_radii: [i32; 4],
    pub inner: bool,
}

/// How far a blur reaches beyond the edge.
pub(in crate::renderer) fn reach(blur: i32) -> i32 {
    blur.saturating_mul(3).saturating_add(1) / 2
}

/// Integral of the normal distribution from its middle on, in steps of a
/// sixteenth of the standard deviation. One is 65536.
const INTEGRAL: [i32; 49] = [
    32768, 34401, 36028, 37642, 39237, 40807, 42347, 43852, 45316, 46735,
    48104, 49422, 50684, 51888, 53033, 54116, 55138, 56099, 56997, 57835,
    58612, 59331, 59994, 60602, 61158, 61664, 62123, 62537, 62911, 63245,
    63544, 63810, 64045, 64253, 64435, 64595, 64735, 64856, 64961, 65051,
    65129, 65195, 65252, 65300, 65341, 65375, 65404, 65428, 65536,
];

/// Slices of a round corner.
const SLICES: i32 = 6;

/// Lengths are in eighths of a pixel.
struct Blur {
    scale: i64,
    reach: i32,
}

/// Rows of the shape with the same width: their weight, left and right edge.
type Slice = (i32, i32, i32);

impl Blur {
    fn new(blur: i32) -> Self {
        Self { scale: (1024 << 16) / i64::from(blur), reach: reach(blur) * 8 }
    }

    /// Share of the blur before a point at this distance from its middle.
    fn before(&self, distance: i32) -> i32 {
        let at = (i64::from(distance.unsigned_abs()) * self.scale) >> 16;
        let step = (at >> 8) as usize;
        let value = match INTEGRAL.get(step + 1) {
            Some(next) => INTEGRAL[step] + (((next - INTEGRAL[step]) * (at & 255) as i32) >> 8),
            None => 65536,
        };
        if distance < 0 { 65536 - value } else { value }
    }

    fn between(&self, from: i32, to: i32) -> i32 {
        self.before(to) - self.before(from)
    }

    /// The parts of the shape that this row sees.
    fn slices(&self, shape: &RoundedBox, row: i32, out: &mut Vec<Slice>) {
        out.clear();
        let (x, y, w, h) = shape.rect;
        if w <= 0 || h <= 0 {
            return;
        }
        let [tl, tr, br, bl] = shape.radii;
        let middle = row * 8 + 4;
        let (left, right) = (x * 8, (x + w) * 8);
        let (top, bottom) = (y * 8, (y + h) * 8);
        let (round, straight) = (top + tl.max(tr) * 8, bottom - bl.max(br) * 8);
        let mut add = |from: i32, to: i32, edges: (i32, i32)| {
            let weight = self.between(from - middle, to - middle);
            if weight > 0 {
                out.push((weight, left + edges.0, right - edges.1));
            }
        };
        add(round, straight, (0, 0));
        for (from, to) in [(top, round), (straight.max(round), bottom)] {
            let (from, to) = (from.max(middle - self.reach), to.min(middle + self.reach));
            if from >= to {
                continue;
            }
            let count = ((to - from + 7) / 8).min(SLICES);
            for i in 0..count {
                let (a, b) = (from + (to - from) * i / count, from + (to - from) * (i + 1) / count);
                let centre = (a + b) / 2;
                // A corner may reach past the middle of its side.
                let cut = |upper: i32, lower: i32| {
                    let (above, below) = (i64::from(centre - top), i64::from(bottom - 1 - centre));
                    if above < i64::from(upper) * 8 {
                        inset(upper, above) as i32
                    } else if below < i64::from(lower) * 8 {
                        inset(lower, below) as i32
                    } else {
                        0
                    }
                };
                add(a, b, (cut(tl, bl), cut(tr, br)));
            }
        }
    }

    fn coverage(&self, slices: &[Slice], x: i32) -> i32 {
        let middle = x * 8 + 4;
        slices.iter().map(|&(weight, left, right)| {
            ((i64::from(weight) * i64::from(self.between(left - middle, right - middle))) >> 16) as i32
        }).sum()
    }
}

pub(super) fn paint(buf: *mut u32, stride: u32, buf_h: u32, rect: Rect, clip: Rect, shadow: &Shadow) {
    let (x, y, w, h) = rect;
    let (x0, y0) = (x.max(clip.0).max(0), y.max(clip.1).max(0));
    let x1 = x.saturating_add(w).min(clip.0.saturating_add(clip.2)).min(stride as i32);
    let y1 = y.saturating_add(h).min(clip.1.saturating_add(clip.3)).min(buf_h as i32);
    let opacity = shadow.color >> 24;
    if x0 >= x1 || y0 >= y1 || buf.is_null() || opacity == 0 {
        return;
    }
    let place = |(left, top, width, height): Rect, radii: [i32; 4]| RoundedBox {
        rect: (x + left, y + top, width.max(0), height.max(0)),
        radii: fit(radii, width, height),
    };
    let shape = place(shadow.shape, shadow.radii);
    let around = place(shadow.around, shadow.around_radii);
    let holds = |area: &RoundedBox, row: i32| row >= area.rect.1 && row < area.rect.1 + area.rect.3 && area.rect.2 > 0;
    let blur = (shadow.blur > 0).then(|| Blur::new(shadow.blur));
    let mut slices = Vec::new();
    for row in y0..y1 {
        let own = holds(&around, row).then(|| around.span(row));
        let [start, full_start, full_end, end] = own.as_ref().map_or([0; 4], Span::limits);
        // An outer shadow skips the box, an inner one paints nothing else.
        let (from, to) = if shadow.inner { (x0.max(start), x1.min(end)) } else { (x0, x1) };
        if from >= to {
            continue;
        }
        let sharp = blur.is_none().then(|| holds(&shape, row).then(|| shape.span(row))).flatten();
        // Between these columns no side edge has an influence.
        let (flat_start, flat_end) = match (&blur, &sharp) {
            (Some(blur), _) => {
                blur.slices(&shape, row, &mut slices);
                let left = slices.iter().map(|slice| slice.1).max().unwrap_or(i32::MIN / 2);
                let right = slices.iter().map(|slice| slice.2).min().unwrap_or(i32::MAX / 2);
                ((left + blur.reach + 7) >> 3, (right - blur.reach) >> 3)
            }
            (None, Some(sharp)) => (sharp.limits()[1], sharp.limits()[2]),
            (None, None) => (i32::MIN, i32::MAX),
        };
        let shade = |column: i32| {
            let covered = match (&blur, &sharp) {
                (Some(blur), _) => blur.coverage(&slices, column).clamp(0, 65536) as u32,
                (None, Some(sharp)) => sharp.coverage(column) * 1024,
                (None, None) => 0,
            };
            if shadow.inner { 65536 - covered } else { covered }
        };
        let paint = |share: u32| {
            let alpha = (opacity * share + 32768) >> 16;
            (alpha > 0).then(|| SolidColor::new((shadow.color & 0x00ff_ffff) | alpha << 24, None))
        };
        // SAFETY: the row and `from..to` lie within the buffer.
        let line = unsafe {
            core::slice::from_raw_parts_mut(buf.add(row as usize * stride as usize), stride as usize)
        };
        let mut column = from;
        while column < to {
            let inside = column >= full_start && column < full_end;
            if inside && !shadow.inner {
                column = full_end;
                continue;
            }
            let clear = inside || own.is_none() || column < start || column >= end;
            if clear && column >= flat_start && column < flat_end {
                let stop = match () {
                    _ if inside => full_end,
                    _ if own.is_some() && column < start => start,
                    _ => to,
                }.min(flat_end).min(to);
                if let Some(paint) = paint(shade(column)) {
                    paint.fill(&mut line[column as usize..stop as usize]);
                }
                column = stop;
                continue;
            }
            let own = if clear { 0 } else { own.as_ref().map_or(0, |span| span.coverage(column)) };
            let share = if shadow.inner && !clear { own } else { 64 - own };
            if let Some(paint) = paint(shade(column) * share / 64) {
                paint.fill(core::slice::from_mut(&mut line[column as usize]));
            }
            column += 1;
        }
    }
}
