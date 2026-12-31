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
mod find;
mod formats;
mod inspector;
mod keys;
mod pictures;
mod writing;

use alloc::rc::Rc;
use alloc::string::String;
use anyos_std::i18n::{self, t, tf};
use libanyui_client as ui;
use libpages::{Host, PageView, Paged, Reaction, Zoom};
use ui::Widget;

anyos_std::entry!(main);

/// The name of the program, the same in every language.
pub const NAME: &str = "anyPage";

/// A window that is narrower has no room for the thumbnails.
const FOR_THUMBS: u32 = 960;

pub struct App {
    pub win: ui::Window,
    pub menu: ui::MenuBar,
    pub bar: bar::Bar,
    pub find: ui::FindBar,
    pub inspector: inspector::Inspector,
    facts: ui::Label,
    percent: ui::Label,
    pub view: PageView,
    pub text: writing::Writing,
    pub file: files::File,
    /// The user wants to see thumbnails.
    pub wanted: bool,
    /// What the title and the status bar are made of.
    titled: Option<(u64, bool)>,
    counted: Option<(u64, usize, usize, bool)>,
}

impl App {
    pub fn focus(&self) {
        self.view.main.canvas.focus();
    }
}

static mut APP: Option<App> = None;

/// There is one window and one thread. No reference is kept over a call that waits.
#[allow(static_mut_refs)]
pub fn app() -> &'static mut App {
    unsafe { APP.as_mut().expect("not started") }
}

/// Brings mouse and keys from the window to the document.
pub const HOST: Host = Host {
    get: || {
        let a = app();
        Some((&mut a.view, &mut a.text as &mut dyn Paged))
    },
    after: |reaction| {
        if reaction.subject {
            app().inspector.stale = true;
        }
    },
    window: || &app().win,
    clock: anyos_std::sys::uptime_ms,
};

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

    // A page of A4 fits beside the thumbnails and the inspector.
    let (_, _, area_w, area_h) = ui::work_area();
    let win = ui::Window::new(NAME, -1, -1, area_w.saturating_sub(60).clamp(560, 1320), area_h.saturating_sub(70).clamp(360, 940));
    win.set_min_size(560, 360);
    let bar = bar::Bar::new(&win);
    let status = ui::bars::status_bar(&win);
    let percent = ui::bars::status_text(&status, ui::DOCK_RIGHT, 80, ui::TEXT_ALIGN_RIGHT);
    let facts = ui::bars::status_text(&status, ui::DOCK_FILL, 300, ui::TEXT_ALIGN_LEFT);
    let find = ui::FindBar::new();
    win.add(&find);
    let inspector = inspector::Inspector::new(&win);
    let view = PageView::new();
    win.add(&view.thumbs.pane.scroll);
    win.add(&view.main.scroll);
    let menu = commands::menu(&win);
    unsafe {
        APP = Some(App {
            win,
            menu,
            bar,
            find,
            inspector,
            facts,
            percent,
            view,
            text: writing::Writing::new(libdocument::Document::new(), fonts),
            file: files::File::default(),
            wanted: true,
            titled: None,
            counted: None,
        });
    }
    let a = app();
    HOST.connect(&mut a.view);
    keys::connect();
    a.find.attach_own(Rc::new(find::Finder));
    files::show(libdocument::Document::new(), files::File::default());

    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut buffer).trim();
    if !path.is_empty() {
        files::open(String::from(path));
    }

    a.win.on_resize(|_| fit());
    a.win.on_close_request(|_| files::unless_unsaved(ui::quit));
    fit();
    ui::set_timer(15, tick);
    a.focus();
    ui::run();
}

/// What a small window has no room for goes away.
fn fit() {
    let a = app();
    let width = a.win.get_size().0;
    a.bar.fit(width);
    a.inspector.fit(width);
    let on = a.wanted && width >= FOR_THUMBS;
    if a.view.thumbs.is_visible() != on {
        a.view.thumbs.show(on);
    }
}

/// After every command that changes the document.
pub fn changed() {
    let done = app().text.changed();
    HOST.react(done);
    app().focus();
}

/// After a move of the caret by a command.
pub fn moved() {
    let done: Reaction = app().text.moved();
    HOST.react(done);
}

fn tick() {
    if app().counted.is_none() {
        // As large as on paper, or smaller in a small window.
        commands::zoom_to(Zoom::Width);
        if app().view.percent() > 100 {
            commands::zoom_to(Zoom::Percent(100));
        }
    }
    HOST.tick();
    let a = app();
    if core::mem::take(&mut a.inspector.stale) {
        a.inspector.show();
        commands::show_state();
        a.find.refresh();
    }
    status();
}

fn status() {
    let a = app();
    let editor = &a.text.editor;
    let (version, changed) = (editor.version(), files::is_changed());
    if a.titled != Some((version, changed)) {
        a.titled = Some((version, changed));
        let name = a.file.name();
        a.win.set_title(&if changed { tf("{} — Edited", &[&name]) } else { name });
    }
    let selected = !editor.selection().is_empty();
    let now = (version, a.view.page(), a.text.layout.pages.len(), selected);
    if a.counted != Some(now) || selected {
        a.counted = Some(now);
        let text = if selected { editor.text() } else { editor.all_text() };
        let page = tf("Page {} / {}", &[&(now.1 + 1), &now.2]);
        let words = text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
        let count = tf(if selected { "Selected words {}" } else { "Words {}" }, &[&words]);
        a.facts.set_text(&alloc::format!("{page}  ·  {count}"));
    }
    a.percent.set_text(&alloc::format!("{} %", a.view.percent()));
}
