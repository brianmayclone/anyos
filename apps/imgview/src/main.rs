// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Image Viewer — shows pictures one after the other.
//!
//! Layout: Toolbar (DOCK_TOP) | Canvas (DOCK_FILL) | StatusBar (DOCK_BOTTOM)
//! A picture larger than the window is made to fit until the user zooms.

#![no_std]
#![no_main]

mod picture;
mod view;

use anyos_std::i18n::t;
use anyos_std::{format, String, Vec};
use anyui::{IconType, Widget};
use libanyui_client as anyui;
use picture::Picture;
use view::View;

anyos_std::entry!(main);

const TOOLBAR_H: u32 = 46;
const STATUS_H: u32 = 28;
const MIN_W: u32 = 480;
const MIN_H: u32 = 280;
const CHECKER: usize = 8;
const SCROLL: i32 = 48;

struct AppState {
    win: anyui::Window,
    canvas: anyui::Canvas,
    facts: anyui::Label,
    percent: anyui::Label,
    back: anyui::IconButton,
    next: anyui::IconButton,
    /// Need a picture.
    tools: Vec<anyui::IconButton>,
    folder: Vec<String>,
    at: usize,
    picture: Option<Picture>,
    problem: &'static str,
    view: View,
    /// The smaller copy and its size, shown below 100 %.
    small: (Vec<u32>, (usize, usize)),
    /// Pointer and scroll position at the start of a drag.
    drag: Option<((i32, i32), (i32, i32))>,
    frame: Vec<u32>,
    dirty: bool,
}

static mut APP: Option<AppState> = None;
fn app() -> &'static mut AppState {
    unsafe { APP.as_mut().unwrap() }
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut args_buf).trim();
    if !anyui::init() {
        return;
    }
    anyos_std::i18n::init();
    // Started without a picture, for example from Applications: ask for one.
    let path = if path.is_empty() {
        match anyui::FileDialog::open_file() {
            Some(file) => file,
            None => return,
        }
    } else {
        String::from(path)
    };
    let picture = match picture::load(&path) {
        Ok(picture) => picture,
        Err(why) => {
            anyui::MessageBox::show(anyui::MessageBoxType::Warning, t(why), None);
            return;
        }
    };

    // As large as the picture. A larger one gets a window of its shape that
    // leaves the menu bar and the Dock free.
    let scale = anyui::theme::get_scale_factor().max(100);
    let logical = |n: usize| n * 100 / scale as usize;
    let (_, _, area_w, area_h) = anyui::work_area();
    let room = (area_w.max(MIN_W + 40) - 40, area_h.max(MIN_H + 60) - 60 - TOOLBAR_H - STATUS_H);
    let (w, h) = view::fitted((logical(picture.w), logical(picture.h)), (room.0 as usize, room.1 as usize));
    let (w, h) = ((w as u32).max(MIN_W), (h as u32 + TOOLBAR_H + STATUS_H).max(MIN_H));
    let win = anyui::Window::new("", -1, -1, w, h);
    win.set_min_size(MIN_W, MIN_H);
    let tc = anyui::theme::colors();

    // ── Toolbar, with the measures of the Finder ──
    let toolbar = anyui::Toolbar::new();
    toolbar.set_dock(anyui::DOCK_TOP);
    toolbar.set_size(w, TOOLBAR_H);
    toolbar.set_color(tc.toolbar_bg);
    toolbar.set_padding(9, 8, 9, 8);
    win.add(&toolbar);
    let tool = |glyph: &str, tip: &str, action: fn()| {
        let button = toolbar.add_icon_button("");
        button.set_size(32, 30);
        button.set_system_icon(glyph, IconType::Outline, tc.text, 19);
        button.set_tooltip(t(tip));
        button.on_click(move |_| action());
        button
    };
    tool("folder-open", "Open (Ctrl+O)", open);
    toolbar.add_separator();
    let back = tool("chevron-left", "Previous picture", || turn_page(-1));
    let next = tool("chevron-right", "Next picture", || turn_page(1));
    toolbar.add_separator();
    let mut tools = Vec::new();
    tools.push(tool("zoom-out", "Zoom out", || step(false, None)));
    tools.push(tool("zoom-in", "Zoom in", || step(true, None)));
    tools.push(tool("arrows-maximize", "Fit to window", || zoom(None, None)));
    tools.push(tool("relation-one-to-one", "Actual Size", || zoom(Some(100), None)));
    toolbar.add_separator();
    tools.push(tool("rotate", "Rotate left", || rotate(false)));
    tools.push(tool("rotate-clockwise", "Rotate right", || rotate(true)));
    toolbar.add_separator();
    tools.push(tool("printer", "Print (Ctrl+P)", print));

    // ── Status bar ──
    let status_bar = anyui::View::new();
    status_bar.set_dock(anyui::DOCK_BOTTOM);
    status_bar.set_size(w, STATUS_H);
    status_bar.set_color(tc.card_bg);
    win.add(&status_bar);
    let status = |dock, width, align| {
        let label = anyui::Label::new("");
        label.set_dock(dock);
        label.set_size(width, STATUS_H);
        label.set_padding(0, 6, 0, 0);
        label.set_margin(16, 0, 16, 0);
        label.set_font_size(12);
        label.set_text_color(tc.text_secondary);
        label.set_text_align(align);
        status_bar.add(&label);
        label
    };
    let percent = status(anyui::DOCK_RIGHT, 60, anyui::TEXT_ALIGN_RIGHT);
    let facts = status(anyui::DOCK_FILL, 300, anyui::TEXT_ALIGN_LEFT);

    let canvas = anyui::Canvas::new(w, h - TOOLBAR_H - STATUS_H);
    canvas.set_dock(anyui::DOCK_FILL);
    canvas.set_interactive(true);
    win.add(&canvas);

    unsafe {
        APP = Some(AppState {
            win, canvas, facts, percent, back, next, tools,
            folder: Vec::new(),
            at: 0,
            picture: None,
            problem: "",
            view: View { picture: (1, 1), area: (0, 0), zoom: None, scroll: (0, 0) },
            small: (Vec::new(), (0, 0)),
            drag: None,
            frame: Vec::new(),
            dirty: true,
        });
    }
    (app().folder, app().at) = picture::neighbours(&path);
    show(Ok(picture));

    // ── Menu bar ──
    let mut menu = anyui::MenuBarBuilder::new()
        .menu(t("File"))
        .item(1, t("Open..."), 0)
        .item(2, t("Print…"), 0)
        .separator()
        .item(3, t("Quit"), 0)
        .end_menu()
        .menu(t("View"))
        .item(10, t("Previous picture"), 0)
        .item(11, t("Next picture"), 0)
        .separator()
        .item(12, t("Zoom in"), 0)
        .item(13, t("Zoom out"), 0)
        .item(14, t("Fit to window"), 0)
        .item(15, t("Actual Size"), 0)
        .separator()
        .item(16, t("Rotate left"), 0)
        .item(17, t("Rotate right"), 0)
        .end_menu();
    anyui::MenuBar::set(app().win.id(), menu.build()).on_item(|e| match e.item_id {
        1 => open(),
        2 => print(),
        3 => anyui::quit(),
        10 | 11 => turn_page(if e.item_id == 10 { -1 } else { 1 }),
        12 | 13 => step(e.item_id == 12, None),
        14 => zoom(None, None),
        15 => zoom(Some(100), None),
        16 | 17 => rotate(e.item_id == 17),
        _ => {}
    });

    // ── Pointer: drag to move, wheel to zoom ──
    let canvas = &app().canvas;
    canvas.on_mouse_down(|x, y, _| app().drag = Some(((x, y), app().view.scroll)));
    canvas.on_mouse_up(|_, _, _| app().drag = None);
    canvas.on_draw(|x, y, _| {
        let a = app();
        let Some((from, scroll)) = a.drag else { return };
        let (dx, dy) = (to_display(x - from.0), to_display(y - from.1));
        scroll_to((scroll.0 - dx, scroll.1 - dy));
    });
    canvas.on_wheel(|delta| {
        let (x, y, _) = app().canvas.get_mouse();
        if delta != 0 {
            step(delta < 0, Some((to_display(x), to_display(y))));
        }
    });

    app().win.on_key_down(|key| {
        let (x, y) = app().view.scroll;
        match key.keycode {
            _ if key.ctrl() && key.char_code == 0x70 => print(),
            _ if key.ctrl() && key.char_code == 0x6f => open(),
            anyui::KEY_ESCAPE => anyui::quit(),
            anyui::KEY_UP => scroll_to((x, y - SCROLL)),
            anyui::KEY_DOWN => scroll_to((x, y + SCROLL)),
            anyui::KEY_LEFT if app().view.can_scroll() => scroll_to((x - SCROLL, y)),
            anyui::KEY_RIGHT if app().view.can_scroll() => scroll_to((x + SCROLL, y)),
            anyui::KEY_LEFT | anyui::KEY_PAGE_UP => turn_page(-1),
            anyui::KEY_RIGHT | anyui::KEY_PAGE_DOWN => turn_page(1),
            _ => match char::from_u32(key.char_code) {
                Some('+') => step(true, None),
                Some('-') => step(false, None),
                Some('0') => zoom(None, None),
                Some('1') => zoom(Some(100), None),
                _ => {}
            },
        }
    });
    app().win.on_theme_changed(|_| app().dirty = true);
    app().win.on_close(|_| anyui::quit());

    // Follows the size of the window and draws at most once per turn.
    anyui::set_timer(30, || {
        let a = app();
        let area = (a.canvas.get_stride() as usize, a.canvas.get_height() as usize);
        if a.view.area != area {
            a.view.area = area;
            changed();
        }
        if core::mem::take(&mut a.dirty) {
            draw();
        }
    });
    anyui::run();
}

/// From the coordinates of the pointer to pixels of the display.
fn to_display(n: i32) -> i32 {
    n * anyui::theme::get_scale_factor().max(100) as i32 / 100
}

fn open() {
    if let Some(path) = anyui::FileDialog::open_file() {
        (app().folder, app().at) = picture::neighbours(&path);
        show(picture::load(&path));
    }
}

fn turn_page(by: isize) {
    let a = app();
    let Some(at) = a.at.checked_add_signed(by).filter(|at| *at < a.folder.len()) else { return };
    a.at = at;
    show(picture::load(&a.folder[at]));
}

fn show(result: Result<Picture, &'static str>) {
    let a = app();
    (a.picture, a.problem) = match result {
        Ok(picture) => (Some(picture), ""),
        Err(why) => (None, why),
    };
    a.view.zoom = None;
    let path = &a.folder[a.at];
    a.win.set_title(path.rsplit('/').next().unwrap_or(path));
    a.back.set_enabled(a.at > 0);
    a.next.set_enabled(a.at + 1 < a.folder.len());
    for tool in &a.tools {
        tool.set_enabled(a.picture.is_some());
    }
    new_shape();
}

fn rotate(clockwise: bool) {
    if let Some(picture) = &mut app().picture {
        picture.turn(clockwise);
        new_shape();
    }
}

fn new_shape() {
    let a = app();
    a.view.picture = a.picture.as_ref().map_or((1, 1), |p| (p.w, p.h));
    a.view.scroll = (0, 0);
    a.small = (Vec::new(), (0, 0));
    a.drag = None;
    changed();
}

fn zoom(to: Option<u32>, at: Option<(i32, i32)>) {
    let a = app();
    let middle = (a.view.area.0 as i32 / 2, a.view.area.1 as i32 / 2);
    a.view.zoom_at(to, at.unwrap_or(middle));
    changed();
}

fn step(closer: bool, at: Option<(i32, i32)>) {
    let to = app().view.step(closer);
    zoom(Some(to), at);
}

fn scroll_to(place: (i32, i32)) {
    let a = app();
    a.view.scroll = place;
    a.view.clamp();
    a.dirty = true;
}

/// The size of the picture on the display may be another one now.
fn changed() {
    let a = app();
    a.view.clamp();
    a.dirty = true;
    let mut facts = String::new();
    if let Some(p) = &a.picture {
        facts = format!("{} × {}  ·  {}", p.w, p.h, p.format);
    } else {
        facts.push_str(t(a.problem));
    }
    if a.folder.len() > 1 {
        facts.push_str("  ·  ");
        facts.push_str(&anyos_std::i18n::tf("{} of {}", &[&(a.at + 1), &a.folder.len()]));
    }
    a.facts.set_text(&facts);
    a.percent.set_text(&if a.picture.is_some() { format!("{} %", a.view.percent()) } else { String::new() });

    let Some(p) = &a.picture else { return };
    let size = a.view.size();
    if size.0 >= p.w || size.1 >= p.h {
        a.small = (Vec::new(), (0, 0));
    } else if a.small.1 != size && a.view.area.0 > 0 {
        a.small.0.clear();
        a.small.0.resize(size.0 * size.1, 0);
        let done = libimage_client::scale_image(&p.pixels, p.w as u32, p.h as u32,
            &mut a.small.0, size.0 as u32, size.1 as u32, libimage_client::MODE_SCALE);
        a.small.1 = if done { size } else { (0, 0) };
    }
}

fn draw() {
    let a = app();
    let (w, h) = a.view.area;
    if w == 0 || h == 0 {
        return;
    }
    let tc = anyui::theme::colors();
    a.frame.clear();
    a.frame.resize(w * h, tc.window_bg | 0xff00_0000);
    if let Some(p) = &a.picture {
        let size = a.view.size();
        let origin = a.view.origin();
        // The smaller copy has the size of the display already.
        let (pixels, pw, ph) = if a.small.1 == size { (&a.small.0, size.0, size.1) } else { (&p.pixels, p.w, p.h) };
        let span = |origin: i32, size: usize, area: usize| {
            origin.max(0) as usize..((origin + size as i32).max(0) as usize).min(area)
        };
        for y in span(origin.1, size.1, h) {
            let sy = (y as i32 - origin.1) as usize * ph / size.1;
            let source = &pixels[sy * pw..(sy + 1) * pw];
            let row = &mut a.frame[y * w..(y + 1) * w];
            for x in span(origin.0, size.0, w) {
                let pixel = source[(x as i32 - origin.0) as usize * pw / size.0];
                row[x] = if !p.clear || pixel >> 24 == 0xff {
                    pixel | 0xff00_0000
                } else {
                    let field = if (x / CHECKER + y / CHECKER) % 2 == 0 { tc.card_bg } else { tc.control_bg };
                    blend(pixel, field)
                };
            }
        }
    }
    a.canvas.copy_pixels_from(&a.frame);
}

fn blend(src: u32, dst: u32) -> u32 {
    let alpha = src >> 24;
    let mix = |shift: u32| (((src >> shift & 0xff) * alpha + (dst >> shift & 0xff) * (255 - alpha)) / 255) << shift;
    0xff00_0000 | mix(16) | mix(8) | mix(0)
}

fn print() {
    let a = app();
    if a.picture.is_none() {
        return;
    }
    let path = &a.folder[a.at];
    libprint::print(Some(&a.win), path.rsplit('/').next().unwrap_or(path), |options| {
        let a = app();
        let path = &a.folder[a.at];
        let name = path.rsplit('/').next().unwrap_or(path);
        let p = a.picture.as_ref().unwrap();
        libprint::picture(name, &p.pixels, p.w, p.h, options)
    });
}
