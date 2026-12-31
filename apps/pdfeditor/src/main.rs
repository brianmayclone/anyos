// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! PDF Editor — reads PDF files and changes them.
//!
//! Layout: Toolbar (DOCK_TOP) | thumbnails (DOCK_LEFT) | pages (DOCK_FILL) |
//! StatusBar (DOCK_BOTTOM). `libpages` shows the pages, `libpdfpages` knows
//! what mouse and keys do with them.

#![no_std]
#![no_main]

mod commands;
mod dialogs;
mod files;

use anyos_std::i18n::{t, tf};
use anyos_std::{format, String, Vec};
use commands::*;
use libanyui_client as ui;
use libpages::{Host, PageView, Paged, Reaction};
use libpdfpages::{Kind, PdfPages};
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
    pub tools: Vec<(u32, &'static str, ui::IconButton)>,
    pub colour: ui::ColorWell,
    pub find: ui::SearchField,
    pub status: ui::View,
    pub facts: ui::Label,
    pub percent: ui::Label,
    pub empty: ui::View,
    pub view: PageView,
    pub doc: Option<Doc>,
    /// The shape that the button of the toolbar draws.
    pub shape: Kind,
    /// A command that waits for the answer to a question.
    pub again: Option<u32>,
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
    let bar = ui::bars::toolbar(&win);
    let mut tools = Vec::new();
    for (id, glyph, tip) in commands::TOOLBAR {
        if *id == 0 {
            bar.add_separator();
            continue;
        }
        let button = bar.add_tool(glyph, t(tip));
        button.on_click(move |_| commands::run(*id));
        tools.push((*id, *glyph, button));
    }
    let colour = ui::ColorWell::new();
    colour.set_size(34, ui::bars::FIELD_H);
    colour.set_tooltip(t("Color"));
    bar.add(&colour);
    let find = ui::SearchField::new();
    find.set_dock(ui::DOCK_RIGHT);
    find.set_size(170, ui::bars::FIELD_H);
    find.set_placeholder(t("Search"));
    bar.add(&find);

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
        APP = Some(App { win, menu, tools, colour, find, status, facts, percent, empty, view, doc: None, shape: Kind::Square, again: None });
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
    let a = app();
    if what.subject || what.pages {
        changed();
    }
    if !a.view.is_asking() {
        // After a no the file is still signed, or the field is open again.
        let agreed = !a.view.has_field() && a.doc.as_ref().is_some_and(|d| !d.pdf.has_to_ask());
        if let Some(id) = a.again.take().filter(|_| agreed) {
            commands::run(id);
        }
    }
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
    let a = app();
    let mut facts = String::new();
    let mut percent = String::new();
    if let Some(doc) = &a.doc {
        facts = tf("Page {} / {}", &[&(a.view.page() + 1), &doc.pdf.pages()]);
        let more = match doc.pdf.found() {
            _ if !doc.pdf.is_looking() => doc.pdf.hint(a.view.page()).map(String::from),
            (count, Some(now)) => Some(tf("Match {} of {}", &[&(now + 1), &count])),
            _ => Some(t(if a.view.is_searching() { "Searching…" } else { "Nothing found" }).into()),
        };
        if let Some(more) = more {
            facts.push_str("  ·  ");
            facts.push_str(&more);
        }
        percent = format!("{} %", a.view.percent());
    }
    a.facts.set_text(&facts);
    a.percent.set_text(&percent);
}
