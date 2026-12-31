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

/// The longest side a window may ask for before it is fitted to the screen.
/// Programs choose their size without the scaling, so the limit grows with it.
pub(crate) fn largest(screen: u32, scale: u32) -> u32 {
    let limit = screen.saturating_mul(2).max(2048) as u64;
    (limit * scale.max(100) as u64 / 100).min(u32::MAX as u64) as u32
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

/// Where a dialog belongs that changed its height. One that was clear of the
/// Dock stays clear of it. One that someone moved further out stays there.
pub(crate) fn regrown(area: Rect, before: Rect, width: u32, height: u32) -> Option<(i32, i32)> {
    let inside = before.x >= area.x && before.y >= area.y
        && before.right() <= area.right() && before.bottom() <= area.bottom();
    let placed = place(area, (before.x, before.y), width, height, false);
    (inside && (placed.x, placed.y) != (before.x, before.y)).then_some((placed.x, placed.y))
}

/// Hidden notifications and panels wait to the left of the desktop or above it.
/// A smaller desktop never puts a visible window there.
pub(crate) fn parked(window: Rect) -> bool {
    window.right() <= 0 || window.bottom() <= 0
}

/// Where the content of a window was before the display scale changed. The
/// window returns there with the old scale, unless someone moved it since.
#[derive(Clone, Copy)]
pub(crate) struct Home {
    scale: u32,
    at: Rect,
    /// The place it got instead.
    pub(crate) fitted: Rect,
    /// The program has not answered the new scale yet.
    pub(crate) pending: bool,
}

impl Home {
    pub(crate) fn before(home: Option<Home>, now: Rect, scale: u32) -> Home {
        match home {
            Some(home) if home.fitted == now => Home { pending: true, ..home },
            _ => Home { scale, at: now, fitted: now, pending: true },
        }
    }

    /// The same content at another scale.
    pub(crate) fn at_scale(&self, scale: u32) -> Rect {
        let along = |size: u32| (size * scale + self.scale / 2) / self.scale.max(1);
        Rect::new(self.at.x, self.at.y, along(self.at.width), along(self.at.height))
    }
}
