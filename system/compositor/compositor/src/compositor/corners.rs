//! Apply window coverage to the compositor's copy, never to client SHM.
//! The CPU, GPU and all outputs then see the same straight-alpha pixels.

#[path = "../../../../../libs/librender/src/coverage.rs"]
pub(crate) mod arc;
use crate::compositor::{changed_pixels, Rect};

#[inline]
pub(crate) fn radius() -> u32 {
    crate::desktop::theme::scale_i32(10) as u32
}

#[inline]
fn mask(pixel: u32, x: u32, y: u32, r: u32) -> u32 {
    let n = arc::samples(x as i32, y as i32, r as i32);
    let alpha = ((pixel >> 24) * n + 32) / 64;
    if alpha == 0 {
        0
    } else {
        (pixel & 0x00ff_ffff) | (alpha << 24)
    }
}

/// Leave out partly covered pixels at both ends of `span`, at most `radius`.
pub(crate) fn solid(row: &[u32], span: (u32, u32), radius: u32) -> (u32, u32) {
    let full = |x: u32| row[x as usize] >> 24 == 255;
    let (mut left, mut right) = span;
    if right - left <= 2 * radius || !full((left + right) / 2) {
        return span;
    }
    while left < span.0 + radius && !full(left) {
        left += 1;
    }
    while right > span.1 - radius && !full(right - 1) {
        right -= 1;
    }
    (left, right)
}

/// Replace the row, including transparent pixels left by previous frames.
pub(crate) fn title_row(row: &mut [u32], y: u32, radius: u32, color: u32) {
    row.fill(color);
    let r = radius.min(row.len() as u32 / 2);
    if y < r {
        for x in 0..r {
            let p = mask(color, x, y, r);
            row[x as usize] = p;
            row[row.len() - 1 - x as usize] = p;
        }
    }
}

/// Content-local coordinates. Pass only freshly copied pixels: multiplying
/// an untouched, already masked pixel again would make the edge fade away.
pub(crate) fn bottom(content: &mut [u32], width: u32, height: u32, radius: u32, update: Rect) {
    let r = radius.min(width / 2).min(height);
    let x0 = update.x.max(0) as u32;
    let x1 = width.min(update.right().max(0) as u32);
    if r == 0 || (x0 >= r && x1 <= width - r) {
        return;
    }
    let y0 = (height - r).max(update.y.max(0) as u32);
    let y1 = height.min(update.bottom().max(0) as u32);
    for y in y0..y1 {
        let start = (y * width) as usize;
        let Some(row) = content.get_mut(start..start + width as usize) else {
            break;
        };
        for x in (x0..r.min(x1)).chain((width - r).max(x0)..x1) {
            let pixel = &mut row[x as usize];
            *pixel = mask(*pixel, x.min(width - 1 - x), height - 1 - y, r);
        }
    }
}

/// The same at the upper edge, for windows without a title bar
pub(crate) fn top(content: &mut [u32], width: u32, height: u32, radius: u32, update: Rect) {
    let r = radius.min(width / 2).min(height / 2);
    let x0 = update.x.max(0) as u32;
    let x1 = width.min(update.right().max(0) as u32);
    for y in update.y.max(0) as u32..r.min(update.bottom().max(0) as u32) {
        let start = (y * width) as usize;
        let Some(row) = content.get_mut(start..start + width as usize) else {
            break;
        };
        for x in (x0..r.min(x1)).chain((width - r).max(x0)..x1) {
            let pixel = &mut row[x as usize];
            *pixel = mask(*pixel, x.min(width - 1 - x), y, r);
        }
    }
}

/// Compare the owned (masked) layer with raw SHM. Retain the fast path
/// for rows outside the arc and for all borderless windows. Otherwise an
/// unchanged full-frame present would still damage both bottom corners.
pub(crate) fn changed(
    old: &[u32],
    new: &[u32],
    width: u32,
    height: u32,
    y: u32,
    radius: u32,
) -> Option<Rect> {
    let r = radius.min(width / 2).min(height);
    let stride = width as usize;
    let split = old
        .len()
        .min((height - r).saturating_sub(y) as usize * stride);
    let mut bounds = changed_pixels(&old[..split], &new[..split], stride);
    for i in split / stride..old.len() / stride {
        let a = &old[i * stride..(i + 1) * stride];
        let b = &new[i * stride..(i + 1) * stride];
        let inset = r as usize;
        let mut left = width;
        let mut right = 0;
        if width > 2 * r {
            if let Some(mid) = changed_pixels(
                &a[inset..stride - inset],
                &b[inset..stride - inset],
                stride - 2 * inset,
            ) {
                left = r + mid.x as u32;
                right = left + mid.width;
            }
        }
        let dy = height - 1 - y - i as u32;
        for x in (0..r).chain(width - r..width) {
            if a[x as usize] != mask(b[x as usize], x.min(width - 1 - x), dy, r) {
                left = left.min(x);
                right = right.max(x + 1);
            }
        }
        if right > left {
            let line = Rect::new(left as i32, i as i32, right - left, 1);
            bounds = Some(bounds.map_or(line, |prev| prev.union(&line)));
        }
    }
    bounds
}
