// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! anyPage writes documents: pages in the middle, an inspector for what is selected on
//! the right, thumbnails on the left. The document is in `libdocument`, `libtypeset`
//! draws it.

#![no_std]
#![no_main]

mod bar;
mod commands;
mod dialogs;
mod files;
mod formats;
mod inspector;
mod keys;
mod pictures;
mod pointer;
mod thumbs;
mod view;

use alloc::string::String;
use anyos_std::i18n::{self, t, tf};
use libanyui_client as ui;
use libdocument::Editor;
use ui::Widget;

anyos_std::entry!(main);

/// The name of the program, the same in every language.
pub const NAME: &str = "anyPage";

pub struct App {
    pub win: ui::Window,
    pub menu: ui::MenuBar,
    pub bar: bar::Bar,
    pub find: ui::FindBar,
    pub inspector: inspector::Inspector,
    pub thumbs: thumbs::Thumbs,
    pub facts: ui::Label,
    pub percent: ui::Label,
    pub editor: Editor,
    pub view: view::View,
    pub file: files::File,
    /// What the title and the status bar are made of.
    titled: Option<(u64, bool)>,
    counted: Option<(u64, usize, bool)>,
}

static mut APP: Option<App> = None;

/// There is one window and one thread. No reference is kept over a call that waits.
#[allow(static_mut_refs)]
pub fn app() -> &'static mut App {
    unsafe { APP.as_mut().expect("not started") }
}

fn main() {
    if !ui::init() {
        anyos_std::println!("{} needs a graphical desktop.", NAME);
        return;
    }
    i18n::init();
    let Some(fonts) = libtypeset::Fonts::new() else {
        ui::MessageBox::show(ui::MessageBoxType::Alert, t("The fonts of the system are missing."), None);
        return;
    };

    let win = ui::Window::new(NAME, -1, -1, 1180, 760);
    win.set_min_size(560, 360);
    let bar = bar::Bar::new(&win);
    let status = ui::bars::status_bar(&win);
    let percent = ui::bars::status_text(&status, ui::DOCK_RIGHT, 80, ui::TEXT_ALIGN_RIGHT);
    let facts = ui::bars::status_text(&status, ui::DOCK_FILL, 300, ui::TEXT_ALIGN_LEFT);
    let find = ui::FindBar::new();
    win.add(&find);
    let inspector = inspector::Inspector::new(&win);
    let thumbs = thumbs::Thumbs::new(&win);
    let view = view::View::new(&win, fonts);
    let menu = commands::menu(&win);
    unsafe {
        APP = Some(App {
            win,
            menu,
            bar,
            find,
            inspector,
            thumbs,
            facts,
            percent,
            editor: Editor::new(formats::blank()),
            view,
            file: files::File::default(),
            titled: None,
            counted: None,
        });
    }
    pointer::connect();
    keys::connect();
    files::show(formats::blank(), files::File::default());

    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut buffer).trim();
    if !path.is_empty() {
        files::open(String::from(path));
    }

    let a = app();
    a.win.on_resize(|_| fit());
    a.win.on_close_request(|_| files::unless_unsaved(ui::quit));
    fit();
    ui::set_timer(15, tick);
    ui::set_timer(530, || app().view.blink());
    a.view.focus();
    ui::run();
}

/// What a small window has no room for goes away.
fn fit() {
    let a = app();
    let width = a.win.get_size().0;
    a.bar.fit(width);
    a.inspector.fit(width);
    a.thumbs.fit(width);
}

/// After every command: lays out what has changed and shows it.
pub fn changed() {
    let a = app();
    a.view.arrange();
    a.view.reveal();
    refresh();
    a.view.focus();
}

/// After a move of the caret or another selection.
pub fn refresh() {
    let a = app();
    a.view.marked = true;
    a.inspector.stale = true;
    a.thumbs.stale = true;
}

/// Draws at most once for all that happened since the last time.
fn tick() {
    let a = app();
    a.view.draw();
    if core::mem::take(&mut a.inspector.stale) {
        a.inspector.show();
        commands::show_state();
        a.find.refresh();
    }
    status();
    a.thumbs.step();
}

fn status() {
    let a = app();
    let (version, changed) = (a.editor.version(), files::is_changed());
    if a.titled != Some((version, changed)) {
        a.titled = Some((version, changed));
        let name = a.file.name();
        a.win.set_title(&if changed { tf("{} — Edited", &[&name]) } else { name });
    }
    let selected = !a.editor.selection().is_empty();
    let now = (version, a.view.page, selected);
    if a.counted != Some(now) || selected {
        a.counted = Some(now);
        let text = if selected { a.editor.text() } else { a.editor.all_text() };
        let page = tf("Page {} / {}", &[&(a.view.page + 1), &a.view.layout.pages.len()]);
        let words = text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
        let count = tf(if selected { "Selected words {}" } else { "Words {}" }, &[&words]);
        a.facts.set_text(&alloc::format!("{page}  ·  {count}"));
    }
    a.percent.set_text(&alloc::format!("{} %", a.view.percent()));
}
