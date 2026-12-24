//! Size and position of the window and of what it shows at the start.
use super::protocol::event;
use super::{app, send};
use libanyui_client::{self as ui, dpi};

/// Edge of the icon while an app starts.
pub(super) const PICTURE: u32 = 96;

/// Logical position and size of the usable part of the screen.
pub(super) fn work_area(scale: u32) -> (u32, u32, u32, u32) {
    let (mut w, mut h) = (0, 0);
    libsyscall::screen_size(&mut w, &mut h);
    let (w, h) = (dpi::logical_size(w, scale), dpi::logical_size(h, scale));
    anyos_std::display::primary_work_area(w, h).unwrap_or((0, 0, w, h))
}

/// Size of the window for an upright app or for one in landscape.
pub(super) fn shape(wide: bool, (_, _, w, h): (u32, u32, u32, u32)) -> (u32, u32) {
    let h = h.saturating_sub(40).max(320);
    if !wide {
        return (420.min(w), 800.min(h));
    }
    let w = 1120.min(w.saturating_sub(40)).min(h * 16 / 9).max(320);
    (w, w * 9 / 16)
}

/// The app asks for the other orientation. The middle of the window stays.
pub(super) fn reshape(wide: bool) {
    let a = app();
    if a.closing {
        return;
    }
    let (w, h) = a.window.get_size();
    if wide == (w > h) {
        return;
    }
    let area = work_area(a.scale);
    let (nw, nh) = shape(wide, area);
    let (x, y) = a.window.get_position();
    let inside = |at: i32, old: u32, new: u32, start: u32, room: u32| {
        (at + (old as i32 - new as i32) / 2).min((start + room) as i32 - new as i32).max(start as i32)
    };
    a.window.move_to(inside(x, w, nw, area.0, area.2), inside(y, h, nh, area.1, area.3.saturating_sub(40)));
    a.window.resize(nw, nh);
    resized();
}

/// The icon in the middle of the window, the hint below it.
pub(super) fn place(picture: &ui::ImageView, label: &ui::Label, w: u32, h: u32) {
    let top = (h as i32 - PICTURE as i32) / 2;
    picture.set_position((w as i32 - PICTURE as i32) / 2, top);
    label.set_position(0, top + PICTURE as i32 + 20);
    label.set_size(w, 24);
}

pub(super) fn resized() {
    let a = app();
    let (w, h) = a.window.get_size();
    place(&a.picture, &a.label, w, h);
    if w > 0 && h > 0 {
        send(event::RESIZE, dpi::scale_size(w, a.scale) as i32, dpi::scale_size(h, a.scale) as i32, 0, 0);
    }
}
