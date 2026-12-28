//! The screens beside the primary one.
//!
//! The compositor puts the screens next to each other, from left to right and
//! in the order of their numbers. Menus and dialogs use this to stay on the
//! screen of the window they belong to. Menu bar and Dock are on the primary
//! screen only, so all of another screen is free.

use crate::theme;

/// A screen in device pixels: left, top, width and height.
pub(crate) type Area = (i32, i32, i32, i32);

/// The screen beside the primary one that shows this point, in device pixels.
/// `None` stands for the primary screen, also if no screen shows the point.
pub(crate) fn beside(x: i32, y: i32) -> Option<Area> {
    let (width, _) = crate::compositor::screen_size();
    let mut left = width as i32;
    // Most computers have one screen. Do not ask the kernel for a list then.
    if x < left || y < 0 {
        return None;
    }
    for screen in anyos_std::display::list(16).iter().skip(1) {
        if !screen.is_connected() {
            continue;
        }
        let (w, h) = if screen.current_w > 0 && screen.current_h > 0 {
            (screen.current_w as i32, screen.current_h as i32)
        } else {
            (screen.preferred_w as i32, screen.preferred_h as i32)
        };
        let turned = anyos_std::display::get_rotation(screen.id) & 1 != 0;
        let (w, h) = if turned { (h, w) } else { (w, h) };
        if x < left + w {
            return (y < h).then_some((left, 0, w, h));
        }
        left += w;
    }
    None
}

/// Room for dialogs around a point, both in logical pixels.
pub(crate) fn work_area_at(x: i32, y: i32) -> crate::dialogs::layout::WorkArea {
    match beside(theme::scale_i32(x), theme::scale_i32(y)) {
        Some((left, top, w, h)) => (
            theme::unscale(left) as u32,
            theme::unscale(top) as u32,
            theme::unscale(w) as u32,
            theme::unscale(h) as u32,
        ),
        None => crate::dialogs::work_area(),
    }
}
