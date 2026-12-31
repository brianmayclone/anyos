// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! PDF Editor — reads PDF files and changes them.
//!
//! Layout: Toolbar (DOCK_TOP) | thumbnails (DOCK_LEFT) | pages (DOCK_FILL) |
//! StatusBar (DOCK_BOTTOM). `libpages` shows the pages, `libpdfpages` knows
//! what mouse and keys do with them, and toolbar and menus are in `libpdfdesk`.

#![no_std]
#![no_main]

mod commands;
mod dialogs;
mod files;

use anyos_std::i18n::t;
use anyos_std::{format, String};
use commands::*;
use libanyui_client as ui;
use libpages::{Host, PageView, Reaction};
use libpdfdesk::{Bar, Desk, PdfPages};
use ui::Widget;

anyos_std::entry!(main);

const MIN_W: u32 = 760;
const MIN_H: u32 = 420;

/// The file that is open.
pub struct Doc {
    pub pdf: PdfPages,
    /// Empty for a file that has no place yet.
    pub path: String,
    pub name: String,
}

pub struct App {
    pub win: ui::Window,
    pub menu: ui::MenuBar,
    pub bar: Bar,
    pub status: ui::View,
    pub facts: ui::Label,
    pub percent: ui::Label,
    pub empty: ui::View,
    pub view: PageView,
    pub doc: Option<Doc>,
}

/// The view finds its document here.
pub const HOST: Host = Host {
    get: || {
        let a = app();
        Some((&mut a.view, &mut a.doc.as_mut()?.pdf))
    },
    after,
    window: || &app().win,
    clock: anyos_std::sys::uptime_ms,
};

pub const DESK: Desk = Desk {
    host: HOST,
    bar: || &mut app().bar,
    pdf: || {
        let a = app();
        Some((&mut a.view, &mut a.doc.as_mut()?.pdf))
    },
    path: || app().doc.as_ref().map_or(String::new(), |d| if d.path.is_empty() { d.name.clone() } else { d.path.clone() }),
    run: commands::run,
};

static mut APP: Option<App> = None;
pub fn app() -> &'static mut App {
    #[allow(static_mut_refs)]
    unsafe { APP.as_mut().unwrap() }
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut args_buf).trim();
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();
    let (_, _, area_w, area_h) = ui::work_area();
    let (w, h) = (area_w.saturating_sub(60).clamp(MIN_W, 1080), area_h.saturating_sub(70).clamp(MIN_H, 860));
    let win = ui::Window::new(t("PDF Editor"), -1, -1, w, h);
    win.set_min_size(MIN_W, MIN_H);
    build(win);
    commands::connect();
    HOST.connect(&mut app().view);
    if !path.is_empty() {
        files::open(path);
    }
    changed();
    ui::set_timer(25, tick);
    ui::run();
}

fn build(win: ui::Window) {
    let tc = ui::theme::colors();
    let bar = Bar::new(&win, DESK, commands::BUTTONS);
    bar.show(true);

    let status = ui::bars::status_bar(&win);
    let percent = ui::bars::status_text(&status, ui::DOCK_RIGHT, 60, ui::TEXT_ALIGN_RIGHT);
    let facts = ui::bars::status_text(&status, ui::DOCK_FILL, 300, ui::TEXT_ALIGN_LEFT);

    let view = PageView::new();
    view.thumbs.pane.scroll.set_visible(false);
    win.add(&view.thumbs.pane.scroll);

    // What the window says without a file.
    let empty = ui::View::new();
    empty.set_dock(ui::DOCK_FILL);
    empty.set_color(tc.window_bg);
    let sign = ui::IconButton::new("");
    sign.set_flat_style(true);
    sign.set_system_icon("file-type-pdf", ui::IconType::Outline, tc.text_secondary, 56);
    let hint = ui::Label::new(t("Open a PDF file to read and edit it."));
    hint.set_text_align(ui::TEXT_ALIGN_CENTER);
    hint.set_text_color(tc.text_secondary);
    let open = ui::Button::new(t("Open..."));
    open.on_click(|_| commands::run(OPEN));
    empty.set_size(400, 400);
    for (control, y, (w, h)) in [(sign.id(), 110, (72, 72)), (hint.id(), 196, (380, 24)), (open.id(), 234, (120, 32))] {
        let control = ui::Control::from_id(control);
        control.set_size(w, h);
        control.set_position((400 - w as i32) / 2, y);
        control.set_anchor(0);
        empty.add_child(control.id());
    }
    win.add(&empty);

    view.main.scroll.set_visible(false);
    win.add(&view.main.scroll);

    let menu = ui::MenuBar::set(win.id(), commands::menu().build());
    unsafe {
        APP = Some(App { win, menu, bar, status, facts, percent, empty, view, doc: None });
    }
}

fn tick() {
    let news = HOST.tick();
    if news.found {
        commands::show_state();
    }
    if news.found || news.status {
        status();
    }
}

/// After mouse and keys have changed something.
fn after(what: &Reaction) {
    if what.subject || what.pages {
        changed();
    }
    DESK.after(what);
}

/// After a change of the file or of what is chosen: names, buttons and menus.
pub fn changed() {
    let a = app();
    let mut title = String::from(t("PDF Editor"));
    if let Some(doc) = &a.doc {
        title = doc.name.clone();
        if doc.pdf.is_changed() {
            title = format!("{title} — {}", t("Edited"));
        }
    }
    a.win.set_title(&title);
    a.empty.set_visible(a.doc.is_none());
    a.status.set_visible(a.doc.is_some());
    a.view.main.scroll.set_visible(a.doc.is_some());
    commands::show_state();
    status();
}

pub fn status() {
    let (a, (facts, percent)) = (app(), DESK.facts());
    a.facts.set_text(&facts);
    a.percent.set_text(&percent);
}
