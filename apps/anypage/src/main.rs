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
mod pdf;
mod pictures;
mod side;
mod tables;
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

/// A window that is narrower has no room for the column on the left.
const FOR_SIDE: u32 = 960;

pub struct App {
    pub win: ui::Window,
    pub menu: ui::MenuBar,
    context: ui::ContextMenu,
    pub bar: bar::Bar,
    pub find: ui::FindBar,
    pub inspector: inspector::Inspector,
    facts: ui::Label,
    percent: ui::Label,
    pub view: PageView,
    pub side: side::Side,
    pub text: writing::Writing,
    pub tables: tables::Tables,
    /// Shown in place of the text.
    pub pdf: Option<libpdfdesk::PdfPages>,
    pub pdf_bar: libpdfdesk::Bar,
    pub file: files::File,
    /// The user wants to see the column on the left.
    pub wanted: bool,
    /// What the title and the status bar are made of.
    titled: Option<(u64, bool)>,
    /// The window has the bar and the menus for PDF files.
    dressed: bool,
    /// The zoom fits the first window.
    sized: bool,
    counted: Option<(u64, usize, usize, bool)>,
    /// The version of the text when it was last looked at, and since when it is the same.
    rests: (u64, u32),
    /// The words of the whole text at some version.
    words: Option<(u64, usize)>,
    /// The selection whose words are shown.
    marked: Option<libdocument::edit::Selection>,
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
        Some((&mut a.view, match &mut a.pdf {
            Some(pdf) => pdf as &mut dyn Paged,
            None => &mut a.text,
        }))
    },
    after: |reaction| {
        if reaction.subject {
            app().inspector.stale = true;
        }
        if app().pdf.is_some() {
            pdf::DESK.after(reaction);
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
    let Some(mut fonts) = libtypeset::Fonts::new() else {
        ui::MessageBox::show(ui::MessageBoxType::Alert, t("The fonts of the system are missing."), None);
        return;
    };
    fonts.translate = t;

    // A page of A4 fits beside the thumbnails and the inspector.
    let (_, _, area_w, area_h) = ui::work_area();
    let win = ui::Window::new(NAME, -1, -1, area_w.saturating_sub(60).clamp(560, 1320), area_h.saturating_sub(70).clamp(320, 940));
    win.set_min_size(560, 320);
    let bar = bar::Bar::new(&win);
    let pdf_bar = libpdfdesk::Bar::new(&win, pdf::DESK, pdf::BUTTONS);
    let status = ui::bars::status_bar(&win);
    let percent = ui::bars::status_text(&status, ui::DOCK_RIGHT, 80, ui::TEXT_ALIGN_RIGHT);
    let facts = ui::bars::status_text(&status, ui::DOCK_FILL, 300, ui::TEXT_ALIGN_LEFT);
    let find = ui::FindBar::new();
    win.add(&find);
    let inspector = inspector::Inspector::new(&win);
    let view = PageView::new();
    let side = side::Side::new(&win, &view.thumbs.pane.scroll);
    win.add(&view.main.scroll);
    let menu = commands::menu(&win, false);
    let context = commands::context(&win);
    unsafe {
        APP = Some(App {
            win,
            menu,
            context,
            bar,
            find,
            inspector,
            facts,
            percent,
            view,
            side,
            text: writing::Writing::new(libdocument::Document::new(), fonts),
            tables: tables::Tables::default(),
            pdf: None,
            pdf_bar,
            file: files::File::default(),
            wanted: true,
            titled: None,
            dressed: false,
            sized: false,
            counted: None,
            rests: (0, 0),
            words: None,
            marked: None,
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
    a.win.on_theme_changed(|_| {
        app().view.theme_changed();
        app().inspector.theme_changed();
    });
    // The command also ends what is still being written in a PDF file.
    a.win.on_close_request(|_| commands::run(commands::QUIT));
    fit();
    ui::set_timer(15, tick);
    a.focus();
    ui::run();
}

/// Bar, menus and inspector for the kind of the document.
pub fn dress() {
    let a = app();
    let is_pdf = a.pdf.is_some();
    a.titled = None;
    a.counted = None;
    a.words = None;
    if a.dressed != is_pdf {
        a.dressed = is_pdf;
        a.menu = commands::menu(&a.win, is_pdf);
        a.bar.show(!is_pdf);
        a.pdf_bar.show(is_pdf);
        a.inspector.for_text(!is_pdf);
        fit();
    }
    a.side.opened();
    a.inspector.stale = true;
    // In a text the tabulator goes to the next stop or cell, and not to the inspector.
    match is_pdf {
        true => {
            a.view.main.canvas.set_interactive(true);
            a.view.main.canvas.set_context_menu(&ui::Control::from_id(0));
        }
        false => {
            a.view.main.canvas.set_console_input();
            a.view.main.canvas.set_context_menu(&a.context);
        }
    }
}

/// What a small window has no room for goes away.
fn fit() {
    let a = app();
    let width = a.win.get_size().0;
    if a.pdf.is_some() {
        return;
    }
    a.bar.fit(width);
    a.inspector.fit(width);
    let on = a.wanted && width >= FOR_SIDE;
    if a.side.is_shown() != on {
        a.side.set(on);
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
    if !core::mem::replace(&mut app().sized, true) {
        // As large as on paper, or smaller in a small window.
        commands::zoom_to(Zoom::Width);
        if app().view.percent() > 100 {
            commands::zoom_to(Zoom::Percent(100));
        }
    }
    let news = HOST.tick();
    app().tables.tick();
    let a = app();
    if a.pdf.is_some() {
        if core::mem::take(&mut a.inspector.stale) || news.found {
            pdf::show_state();
        }
        a.side.follow_pages();
    } else if core::mem::take(&mut a.inspector.stale) {
        a.inspector.show();
        commands::show_state();
        a.find.refresh();
    }
    status();
}

fn status() {
    let a = app();
    let editor = &a.text.editor;
    let version = if a.pdf.is_some() { 0 } else { editor.version() };
    let changed = files::is_changed();
    if a.titled != Some((version, changed)) {
        a.titled = Some((version, changed));
        let name = a.file.name();
        a.win.set_title(&if changed { tf("{} — Edited", &[&name]) } else { name });
    }
    if a.pdf.is_some() {
        let (facts, percent) = pdf::DESK.facts();
        a.facts.set_text(&facts);
        a.percent.set_text(&percent);
        return;
    }
    let selected = !editor.selection().is_empty();
    // Counting takes a while in a long text, so it waits for a pause in the writing.
    let time = anyos_std::sys::uptime_ms();
    if a.rests.0 != version {
        a.rests = (version, time);
    }
    let rests = time.wrapping_sub(a.rests.1) > 300;
    a.side.refresh(rests);
    let count = |text: String| text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    if a.words.is_none_or(|w| w.0 != version && rests) {
        a.words = Some((version, count(editor.all_text())));
        a.counted = None;
    }
    let now = (version, a.view.page(), a.text.layout.pages.len(), selected);
    if a.counted != Some(now) || selected && a.marked.as_ref() != Some(editor.selection()) {
        a.counted = Some(now);
        a.marked = Some(editor.selection().clone());
        let page = tf("Page {} / {}", &[&(now.1 + 1), &now.2]);
        let words = match a.words {
            Some((_, 1)) if !selected => tf("{} word", &[&1]),
            Some((_, all)) if !selected => tf("{} words", &[&all]),
            _ => match count(editor.text()) {
                1 => tf("{} word selected", &[&1]),
                some => tf("{} words selected", &[&some]),
            },
        };
        a.facts.set_text(&alloc::format!("{page}  ·  {words}"));
    }
    a.percent.set_text(&alloc::format!("{} %", a.view.percent()));
}
