// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Texts: letters and other formatted texts as RTF, and plain text files.
//! The text itself is a `RichTextEditor`, the file format is in `librtf`.

#![no_std]
#![no_main]

mod commands;
mod dialogs;
mod file;
mod format_bar;

use alloc::string::String;
use anyos_std::i18n::{self, t, tf};
use core::cell::{Cell, RefCell};
use libanyui_client as anyui;
use anyui::{RichProp, Widget};

anyos_std::entry!(main);

pub struct App {
    win: anyui::Window,
    editor: anyui::RichTextEditor,
    find: anyui::FindBar,
    bar: format_bar::FormatBar,
    count: anyui::Label,
    kind: anyui::Label,
    menu: RefCell<Option<anyui::MenuBar>>,
    file: RefCell<file::File>,
    /// `RichProp::Version` of the text in the file.
    saved: Cell<i32>,
    /// What the title and the status bar show.
    shown: Cell<(i32, i32, i32)>,
    titled: Cell<Option<bool>>,
}

static mut APP: Option<App> = None;

/// There is one window and one thread.
fn app() -> &'static App {
    unsafe { (*core::ptr::addr_of!(APP)).as_ref().expect("not started") }
}

fn main() {
    if !anyui::init() {
        anyos_std::println!("Texts needs a graphical desktop.");
        return;
    }
    i18n::init();

    let win = anyui::Window::new(t("Untitled"), -1, -1, 880, 640);
    win.set_min_size(420, 280);
    let editor = anyui::RichTextEditor::new();
    let bar = format_bar::FormatBar::new(&win, editor);
    let status = anyui::bars::status_bar(&win);
    let kind = anyui::bars::status_text(&status, anyui::DOCK_RIGHT, 160, anyui::TEXT_ALIGN_RIGHT);
    let count = anyui::bars::status_text(&status, anyui::DOCK_FILL, 300, anyui::TEXT_ALIGN_LEFT);
    let find = anyui::FindBar::new();
    win.add(&find);
    editor.set_dock(anyui::DOCK_FILL);
    win.add(&editor);
    find.attach_rich(&editor);

    unsafe {
        APP = Some(App {
            win,
            editor,
            find,
            bar,
            count,
            kind,
            menu: RefCell::new(None),
            file: RefCell::default(),
            saved: Cell::new(0),
            shown: Cell::new((-1, 0, 0)),
            titled: Cell::new(None),
        });
    }
    commands::build_menu();
    file::show_new();

    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut buffer).trim();
    if !path.is_empty() {
        file::open(String::from(path));
    }

    win.on_key_down(commands::key);
    win.on_resize(|_| app().bar.fit(app().win.get_size().0));
    app().bar.fit(win.get_size().0);
    win.on_close_request(|_| file::unless_unsaved(anyui::quit));
    editor.on_text_changed(|_| {
        app().find.refresh();
        update();
    });
    anyui::set_timer(250, update);
    editor.focus();
    anyui::run();
}

/// Brings the bars and the title in line with the text.
fn update() {
    let s = app();
    s.bar.refresh();
    let version = s.editor.prop(RichProp::Version);
    let changed = version != s.saved.get();
    if s.titled.replace(Some(changed)) != Some(changed) {
        let name = s.file.borrow().name();
        s.win.set_title(&if changed { tf("{} — Edited", &[&name]) } else { name });
    }
    let selected = s.editor.has_selection();
    if !selected && s.shown.get() == (version, 0, 0) {
        return;
    }
    let (words, letters) = (s.editor.prop(RichProp::Words), s.editor.prop(RichProp::Letters));
    let now = if selected { (version, words, letters) } else { (version, 0, 0) };
    if s.shown.replace(now) != now || !selected {
        let words_text = tf(if words == 1 { "{} word" } else { "{} words" }, &[&words]);
        let letters_text = tf(if letters == 1 { "{} character" } else { "{} characters" }, &[&letters]);
        let text = alloc::format!("{words_text}, {letters_text}");
        s.count.set_text(&if selected { tf("Selected: {}", &[&text]) } else { text });
    }
}
