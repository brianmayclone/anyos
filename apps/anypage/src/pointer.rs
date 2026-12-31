// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The pointer on the pages: sets the caret, selects, resizes pictures.

use anyos_std::sys::uptime_ms;
use libanyui_client as ui;
use libdocument::edit::{Place, Selection};
use libdocument::length::{Length, POINT};
use libdocument::Object;

use crate::{app, refresh, view};

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Text,
    /// From where a corner was taken, with the size of the picture and the
    /// direction in which it grows.
    Corner { page: usize, x: i32, y: i32, size: (Length, Length), way: (i32, i32) },
}

static mut DRAG: Drag = Drag::None;
/// Time and place of the last click, and how many there were.
static mut CLICKS: (u32, i32, i32, u32) = (0, 0, 0, 0);

fn drag() -> Drag {
    unsafe { DRAG }
}
fn set_drag(drag: Drag) {
    unsafe { DRAG = drag }
}

/// 1, 2 or 3 for quick clicks at one place.
fn clicks(x: i32, y: i32) -> u32 {
    let now = uptime_ms();
    let (time, ox, oy, count) = unsafe { CLICKS };
    let quick = now.wrapping_sub(time) < ui::theme::double_click_ms() && (x - ox).abs() < 5 && (y - oy).abs() < 5;
    let count = if quick { count % 3 + 1 } else { 1 };
    unsafe { CLICKS = (now, x, y, count) };
    count
}

pub fn connect() {
    let pane = &app().view.pane;
    pane.canvas.on_mouse_down(down);
    pane.canvas.on_mouse_move(moved);
    pane.canvas.on_mouse_up(|_, _, _| up());
    pane.canvas.on_wheel(|delta| {
        let a = app();
        if ui::get_modifiers() & ui::MOD_CTRL != 0 {
            return crate::commands::zoom(-delta.signum(), Some(a.view.pane.canvas.get_mouse()).map(|m| (m.0, m.1)));
        }
        let (x, y) = a.view.pane.offset();
        a.view.pane.scroll_to(x, y + delta * 48);
        a.view.dirty = true;
    });
    pane.scroll.on_scroll(|_| {
        let a = app();
        a.view.dirty |= a.view.pane.stick();
    });
}

fn down(x: i32, y: i32, button: u32) {
    let a = app();
    // The wheel reports here too.
    if button > 1 {
        return;
    }
    a.view.focus();
    a.editor.pause();
    if let Some(corner) = corner(x, y) {
        return set_drag(corner);
    }
    let Some((page, px, py)) = a.view.at(x, y) else { return };
    let count = clicks(x, y);
    // Headers and notes are entered with a double click and left with a click into the text.
    let inside = a.view.layout.pages.get(page).is_some_and(|p| py >= p.text.y && py < p.text.bottom());
    let stories = count > 1 || a.editor.selection().caret.address.story != 0 && !inside;
    if count == 2 && !inside && crate::commands::enter_margin(page, py) {
        return;
    }
    a.view.chosen = None;
    if let Some((address, at, _)) = a.view.layout.picture(page, px, py) {
        a.editor.place(Place::new(address.clone(), at), false);
        a.view.chosen = Some((address, at));
        a.view.page = page;
        return refresh();
    }
    let Some((address, at)) = a.view.layout.hit(page, px, py, stories) else { return };
    a.view.page = page;
    let place = Place::new(address, at);
    match count {
        2 => a.editor.select_word(place),
        3 => a.editor.select_paragraph(place.address),
        _ => {
            a.editor.place(place, ui::get_modifiers() & ui::MOD_SHIFT != 0);
            set_drag(Drag::Text);
        }
    }
    refresh();
}

fn moved(x: i32, y: i32) {
    let a = app();
    match drag() {
        Drag::None => {}
        Drag::Text => {
            // Beyond the edge the pages follow.
            let height = a.view.pane.seen.1 as i32;
            let beyond = if y < 0 { y } else { (y - height).max(0) };
            if beyond != 0 {
                let (sx, sy) = a.view.pane.offset();
                a.view.pane.scroll_to(sx, sy + beyond.clamp(-60, 60));
                a.view.dirty = true;
            }
            let Some((page, px, py)) = a.view.at(x, y) else { return };
            let story = a.editor.selection().anchor.address.story;
            let Some((address, at)) = a.view.layout.hit(page, px, py, story != 0) else { return };
            if address.story != story {
                return;
            }
            let anchor = a.editor.selection().anchor.clone();
            a.view.page = page;
            a.editor.select(Selection { anchor, caret: Place::new(address, at) });
            refresh();
        }
        Drag::Corner { page, x: fx, y: fy, size, way } => {
            let scale = POINT as f64 / a.view.column.scale;
            // The proportions stay. The larger movement counts.
            let wide = size.0 as f64 + ((x - fx) * way.0) as f64 * scale;
            let high = size.1 as f64 + ((y - fy) * way.1) as f64 * scale;
            let factor = (wide / size.0.max(1) as f64).max(high / size.1.max(1) as f64);
            let most = a.view.layout.pages.get(page).map_or(1., |p| {
                (p.width as f64 / size.0.max(1) as f64).min(p.height as f64 / size.1.max(1) as f64)
            });
            let least = 6. * POINT as f64 / size.0.min(size.1).max(1) as f64;
            let factor = factor.max(least).min(most.max(least));
            a.view.pulled = Some(((size.0 as f64 * factor) as Length, (size.1 as f64 * factor) as Length));
            a.view.marked = true;
        }
    }
}

fn up() {
    let a = app();
    let last = drag();
    set_drag(Drag::None);
    if let (Drag::Corner { .. }, Some((width, height))) = (last, a.view.pulled.take()) {
        change_picture(|p| (p.width, p.height) = (width, height));
    }
}

/// Changes the picture that is selected, as one step for undoing.
pub fn change_picture(change: impl FnOnce(&mut libdocument::Picture)) {
    let a = app();
    let Some((address, at)) = a.view.chosen.clone() else { return };
    a.editor.change_object(&address, at, |object| {
        if let Object::Picture(picture) = object {
            change(alloc::rc::Rc::make_mut(picture));
        }
    });
    crate::changed();
}

fn corner(x: i32, y: i32) -> Option<Drag> {
    let view = &app().view;
    let (page, area) = view.chosen_area()?;
    let (left, top) = view.to_window(page, area.x, area.y);
    let (right, bottom) = view.to_window(page, area.right(), area.bottom());
    let near = |a: f64, b: i32| (a - b as f64).abs() <= view::HANDLE as f64;
    let across = if near(right, x) { 1 } else if near(left, x) { -1 } else { return None };
    let down = if near(bottom, y) { 1 } else if near(top, y) { -1 } else { return None };
    Some(Drag::Corner { page, x, y, size: (area.w, area.h), way: (across, down) })
}
