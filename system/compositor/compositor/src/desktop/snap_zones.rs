//! Where a window goes that is dropped at the edge of a screen, the frame that
//! shows this place beforehand, and the picture of a window on its way to the
//! Dock. Only arithmetic and pixels.
use crate::compositor::{corners::arc, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Zone {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// The whole work area. The window is maximized.
    Full,
}

/// How near the pointer has to be, in physical pixels.
#[derive(Clone, Copy)]
pub(crate) struct Reach {
    pub side: i32,
    pub top: i32,
    /// Length of the corners along the left and right edge
    pub corner: i32,
}

/// The zone under the pointer. An edge with another screen behind it is a way
/// through and no place to drop a window.
pub(crate) fn zone(screen: Rect, others: impl Iterator<Item = Rect> + Clone, (x, y): (i32, i32), reach: Reach) -> Option<Zone> {
    let open = |px: i32, py: i32| !others.clone().any(|o| o.contains(px, py));
    let left = x < screen.x + reach.side && open(screen.x - 1, y);
    let right = x >= screen.right() - reach.side && open(screen.right(), y);
    let upper = y < screen.y + reach.corner;
    let lower = y >= screen.bottom() - reach.corner;
    Some(match (left, right) {
        (true, _) if upper => Zone::TopLeft,
        (true, _) if lower => Zone::BottomLeft,
        (true, _) => Zone::Left,
        (_, true) if upper => Zone::TopRight,
        (_, true) if lower => Zone::BottomRight,
        (_, true) => Zone::Right,
        _ if y < screen.y + reach.top && open(x, screen.y - 1) => Zone::Full,
        _ => return None,
    })
}

/// The part of the work area a zone stands for.
pub(crate) fn place(area: Rect, zone: Zone) -> Rect {
    let (half_w, half_h) = (area.width / 2, area.height / 2);
    let (middle_x, middle_y) = (area.x + half_w as i32, area.y + half_h as i32);
    let (x, width) = match zone {
        Zone::Left | Zone::TopLeft | Zone::BottomLeft => (area.x, half_w),
        Zone::Right | Zone::TopRight | Zone::BottomRight => (middle_x, half_w),
        _ => (area.x, area.width),
    };
    let (y, height) = match zone {
        Zone::Top | Zone::TopLeft | Zone::TopRight => (area.y, half_h),
        Zone::Bottom | Zone::BottomLeft | Zone::BottomRight => (middle_y, half_h),
        _ => (area.y, area.height),
    };
    Rect::new(x, y, width, height)
}

/// The frame on its way, `t` from 0 to 1.
pub(crate) fn between(from: Rect, to: Rect, t: f32) -> Rect {
    let mix = |a: i32, b: i32| a + ((b - a) as f32 * t) as i32;
    let (x, y) = (mix(from.x, to.x), mix(from.y, to.y));
    let (right, bottom) = (mix(from.right(), to.right()), mix(from.bottom(), to.bottom()));
    Rect::new(x, y, (right - x).max(1) as u32, (bottom - y).max(1) as u32)
}

/// A rounded, translucent pane with an edge. Replaces all pixels.
pub(crate) fn paint(pixels: &mut [u32], (w, h): (u32, u32), radius: u32, edge: u32, fill: u32, line: u32) {
    let radius = radius.min(w / 2).min(h / 2) as i32;
    // Parts of 64 of a pixel that are inside, `inset` pixels from the edge
    let cover = |x: i32, y: i32, inset: i32| {
        let (x, y) = (x.min(w as i32 - 1 - x) - inset, y.min(h as i32 - 1 - y) - inset);
        let r = (radius - inset).max(0);
        match (x.min(y) < 0, x < r && y < r) {
            (true, _) => 0,
            (_, true) => arc::samples(x, y, r),
            _ => 64,
        }
    };
    let edge = edge as i32;
    let corner = radius.max(edge) as usize;
    for (y, row) in pixels.chunks_exact_mut(w.max(1) as usize).take(h as usize).enumerate() {
        let y = y as i32;
        let near = y.min(h as i32 - 1 - y);
        let at = |x: usize| {
            let outer = cover(x as i32, y, 0);
            let inner = cover(x as i32, y, edge).min(outer);
            let alpha = ((fill >> 24) * inner + (line >> 24) * (outer - inner) + 32) / 64;
            let colour = if inner * 2 >= outer { fill } else { line };
            colour & 0x00ff_ffff | alpha << 24
        };
        let count = row.len();
        let side = corner.min(count);
        row[side.min(count - side)..].fill(if near < edge { line } else { fill });
        for x in (0..side).chain(count - side..count) {
            row[x] = at(x);
        }
    }
}

/// A smaller copy. Four samples per pixel keep text from flickering.
pub(crate) fn shrink(from: &[u32], (w, h): (u32, u32), to: &mut [u32], (tw, th): (u32, u32)) {
    if w == 0 || h == 0 || tw == 0 || th == 0 || from.len() < w as usize * h as usize {
        return;
    }
    let at = |n: u32, quarter: u64, size: u32, target: u32| {
        ((n as u64 * 4 + quarter) * size as u64 / (target as u64 * 4)).min(size as u64 - 1) as usize
    };
    for (y, row) in to.chunks_exact_mut(tw as usize).take(th as usize).enumerate() {
        let rows = [1, 3].map(|q| &from[at(y as u32, q, h, th) * w as usize..][..w as usize]);
        for (x, out) in row.iter_mut().enumerate() {
            let columns = [1, 3].map(|q| at(x as u32, q, w, tw));
            let (mut even, mut odd) = (0x0002_0002, 0x0002_0002);
            for row in rows {
                for x in columns {
                    even += row[x] & 0x00FF_00FF;
                    odd += row[x] >> 8 & 0x00FF_00FF;
                }
            }
            *out = even >> 2 & 0x00FF_00FF | (odd >> 2 & 0x00FF_00FF) << 8;
        }
    }
}
