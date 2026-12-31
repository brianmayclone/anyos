// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! PDF Editor — reads PDF files and changes them.
//!
//! Layout: Toolbar (DOCK_TOP) | thumbnails (DOCK_LEFT) | pages (DOCK_FILL) |
//! StatusBar (DOCK_BOTTOM). The work on the file is done by `libpdfedit`.

#![no_std]
#![no_main]

mod commands;
mod dialogs;
mod files;
mod layout;
mod paint;
mod pointer;
mod search;
mod thumbs;
mod writing;

use anyos_std::i18n::{t, tf};
use anyos_std::{format, String, Vec};
use commands::*;
use core::ops::Range;
use layout::{Layout, Zoom};
use libanyui_client as ui;
use libpdf::Lack;
use libpdfedit::{Editor, Kind, Style};
use libpages::Pane;
use ui::Widget;

anyos_std::entry!(main);

const MIN_W: u32 = 760;
const MIN_H: u32 = 420;
const SIDE: u32 = 176;

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Select,
    Text,
    Mark(Kind),
    Pen,
    Shape(Kind),
    Note,
}

/// The file that is open.
pub struct Doc {
    pub editor: Editor,
    /// Empty for a file that has no place yet.
    pub path: String,
    pub name: String,
    /// The user knows that a change ends the signature.
    pub agreed: bool,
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
    pub main: Pane,
    pub side: Pane,
    pub doc: Option<Doc>,
    pub zoom: Zoom,
    pub layout: Layout,
    pub paint: paint::Cache,
    pub thumbs: thumbs::Thumbs,
    pub tool: Tool,
    pub shape: Kind,
    /// Of text, marks (highlight, underline, strike), the pen, shapes and notes.
    pub styles: [Style; 7],
    /// The page the commands work on.
    pub page: usize,
    pub chosen: Option<(usize, Range<usize>)>,
    pub note: Option<(usize, usize)>,
    pub drag: pointer::Drag,
    pub field: Option<writing::Field>,
    pub search: search::Search,
    pub dirty: bool,
    pub side_dirty: bool,
    pub finish_soon: bool,
    /// A question about a change is open.
    pub asking: bool,
}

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
    pointer::connect();
    thumbs::connect();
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

    let side = Pane::new();
    side.scroll.set_dock(ui::DOCK_LEFT);
    side.scroll.set_size(SIDE, 300);
    side.scroll.set_color(tc.sidebar_bg);
    win.add(&side.scroll);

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

    let main = Pane::new();
    main.scroll.set_dock(ui::DOCK_FILL);
    main.scroll.set_color(tc.editor_bg);
    main.scroll.set_visible(false);
    win.add(&main.scroll);

    let menu = ui::MenuBar::set(win.id(), commands::menu().build());
    let ink = |colour| Style { colour, ..Style::default() };
    let styles = [
        ink([0.; 3]),
        ink([1., 0.87, 0.2]),
        ink([0.85, 0.15, 0.15]),
        ink([0.85, 0.15, 0.15]),
        ink([0.1, 0.3, 0.8]),
        ink([0.85, 0.15, 0.15]),
        ink([1., 0.85, 0.3]),
    ];
    unsafe {
        APP = Some(App {
            win, menu, tools, colour, find, status, facts, percent, empty, main, side,
            doc: None,
            zoom: Zoom::Width,
            layout: Layout::default(),
            paint: Default::default(),
            thumbs: Default::default(),
            tool: Tool::Select,
            shape: Kind::Square,
            styles,
            page: 0,
            chosen: None,
            note: None,
            drag: pointer::Drag::None,
            field: None,
            search: Default::default(),
            dirty: true,
            side_dirty: true,
            finish_soon: false,
            asking: false,
        });
    }
}

/// Everything that takes time happens here in small pieces, at most one
/// picture of the window for each turn.
fn tick() {
    let a = app();
    if a.doc.is_none() {
        return;
    }
    if core::mem::take(&mut a.finish_soon) {
        writing::finish();
        changed();
    }
    if a.layout.pages.is_empty() || a.main.scroll.get_size() != a.paint.window {
        a.paint.window = a.main.scroll.get_size();
        arrange(None);
    }
    a.dirty |= a.main.follow(a.layout.size);
    a.side_dirty |= a.side.follow(a.thumbs.size()) | a.side.stick();
    if core::mem::take(&mut a.dirty) {
        paint::draw();
        follow_page();
    }
    if core::mem::take(&mut a.side_dirty) {
        thumbs::draw();
    } else if !search::step() && !thumbs::step() {
        paint::ahead();
    }
}

/// Lays out the pages and keeps the same part of them in the middle, or the
/// place under the pointer.
pub fn arrange(at: Option<(i32, i32)>) {
    let a = app();
    let Some(doc) = &a.doc else { return };
    let room = a.main.room();
    if room.0 < 20 {
        return;
    }
    let (x, y) = a.main.offset();
    let (px, py) = at.map_or((a.main.seen.0 as f64 / 2., a.main.seen.1 as f64 / 2.), |p| (p.0 as f64, p.1 as f64));
    let page = a.layout.page_at(y as f64 + py);
    let part = a.layout.pages.get(page).map(|p| ((x as f64 + px - p.x) / p.w, (y as f64 + py - p.y) / p.h));
    a.layout = Layout::new(&layout::sizes(doc.editor.document()), a.zoom, room);
    a.main.follow(a.layout.size);
    if let (Some((u, v)), Some(p)) = (part, a.layout.pages.get(page)) {
        a.main.scroll_to((p.x + u * p.w - px) as i32, (p.y + v * p.h - py) as i32);
    }
    a.dirty = true;
    writing::follow();
    status();
}

/// The page in the middle of the window is the current one.
fn follow_page() {
    let a = app();
    let (_, y) = a.main.offset();
    let page = a.layout.page_at(y as f64 + a.main.seen.1 as f64 * 0.4);
    if page != a.page && a.drag == pointer::Drag::None {
        a.page = page;
        thumbs::reveal(page);
        status();
    }
}

pub fn go_to(page: usize) {
    let a = app();
    let Some(p) = a.layout.pages.get(page) else { return };
    let x = a.main.offset().0;
    a.main.scroll_to(x, (p.y - layout::GAP) as i32);
    a.page = page;
    a.dirty = true;
    a.side_dirty = true;
    status();
}

/// After a change of the file or of what is chosen: names, buttons and menus.
pub fn changed() {
    let a = app();
    let mut title = String::from(t("PDF Editor"));
    if let Some(doc) = &a.doc {
        title = doc.name.clone();
        if doc.editor.is_changed() {
            title = format!("{title} — {}", t("Edited"));
        }
        let count = doc.editor.document().pages().len();
        a.page = a.page.min(count.saturating_sub(1));
    }
    a.win.set_title(&title);
    a.empty.set_visible(a.doc.is_none());
    a.status.set_visible(a.doc.is_some());
    a.main.scroll.set_visible(a.doc.is_some());
    commands::show_state();
    a.dirty = true;
    a.side_dirty = true;
    status();
}

pub fn status() {
    let a = app();
    let mut facts = String::new();
    let mut percent = String::new();
    if let Some(doc) = &a.doc {
        facts = tf("Page {} / {}", &[&(a.page + 1), &doc.editor.document().pages().len()]);
        let more = match a.search.status() {
            Some(found) => Some(found),
            None => a.paint.lacks(doc, a.page).map(|l| String::from(t(l))),
        };
        if let Some(more) = more {
            facts.push_str("  ·  ");
            facts.push_str(&more);
        }
        percent = format!("{} %", (a.layout.scale / layout::FULL * 100. + 0.5) as u32);
    }
    a.facts.set_text(&facts);
    a.percent.set_text(&percent);
}

/// What a page does not show, in one sentence.
pub fn lack(all: &alloc::collections::BTreeSet<Lack>) -> Option<&'static str> {
    if all.contains(&Lack::Picture) {
        Some("A picture on this page has a format that cannot be shown.")
    } else if all.iter().any(|l| matches!(l, Lack::Gradient | Lack::Mask)) {
        Some("Some effects on this page are shown in a simpler way.")
    } else if all.contains(&Lack::Limit) {
        Some("This page is too large to be shown completely.")
    } else if all.contains(&Lack::Characters) {
        Some("Some characters on this page cannot be shown.")
    } else if all.iter().any(|l| matches!(l, Lack::Font(_))) {
        Some("A font is missing in this file and is replaced.")
    } else {
        None
    }
}
