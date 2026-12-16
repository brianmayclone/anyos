//! Primary monitor placement in physical pixels. Only the resting dock bar
//! is reserved. The larger transparent tooltip/magnification surface is not
//! part of the work area calculation.
use crate::compositor::Rect;

pub(crate) fn primary(width: u32, height: u32, menu: u32, edge: u32, inset: u32) -> Rect {
    let top = menu.min(height.saturating_sub(1));
    let mut area = Rect::new(0, top as i32, width, height - top);
    match edge {
        0 => area.height = area.height.saturating_sub(inset).max(1),
        1 | 2 => {
            let reserve = inset.min(width.saturating_sub(1));
            if edge == 1 {
                area.x = reserve as i32;
            }
            area.width -= reserve;
        }
        _ => {}
    }
    area
}

/// Keep the usual centered location whenever the window already fits.
/// An oversized fixed-size window keeps its size and its title bar visible.
pub(crate) fn place(
    area: Rect,
    centered: (i32, i32),
    width: u32,
    height: u32,
    resize: bool,
) -> Rect {
    let (w, h) = if resize {
        (width.min(area.width), height.min(area.height))
    } else {
        (width, height)
    };
    let x = centered
        .0
        .clamp(area.x, (area.right() - w as i32).max(area.x));
    let y = centered
        .1
        .clamp(area.y, (area.bottom() - h as i32).max(area.y));
    Rect::new(x, y, w, h)
}
