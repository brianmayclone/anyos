// SPDX-License-Identifier: MIT
//! The user gives the keys to a native control with a click. The program learns
//! it, so that GetFocus names this control and the window that had the focus
//! before is told. Tab is left out: the program receives this key as well and
//! moves the focus itself, so a report would make it go on by two controls.
use alloc::{boxed::Box, rc::Rc};
use core::cell::Cell;
use libanyui_client as ui;
use libwxeui::{Surface, WM_SETFOCUS};

struct Follower {
    focus: Rc<Cell<u32>>,
    surface: &'static Surface,
    hwnd: u32,
}

/// The toolkit keeps its callbacks as long as the program runs, like those of
/// all other events.
pub fn follow(control: &ui::Control, focus: &Rc<Cell<u32>>, surface: &'static Surface, hwnd: u32) {
    let follower = Box::new(Follower { focus: focus.clone(), surface, hwnd });
    control.on_mouse_down_raw(pressed, Box::into_raw(follower) as u64);
}

extern "C" fn pressed(_: u32, _: u32, follower: u64) {
    // SAFETY: `follow` made this pointer and never frees it.
    let f = unsafe { &*(follower as *const Follower) };
    if f.focus.replace(f.hwnd) != f.hwnd {
        f.surface.push(WM_SETFOCUS, 0, f.hwnd);
    }
}
