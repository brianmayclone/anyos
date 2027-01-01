// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! anyCal, the spreadsheet of anyOffice. `libsheet` calculates, `libsheetview` paints
//! the cells, and this program connects both with the window.
//!
//! Layout: toolbar and formula bar (DOCK_TOP) | inspector (DOCK_RIGHT) | cells
//! (DOCK_FILL) | tabs of the sheets and status bar (DOCK_BOTTOM).

#![no_std]
#![no_main]

mod bar;
mod board;
mod chart_panel;
mod charts;
mod clip;
mod commands;
mod embedded;
mod files;
mod filters;
mod finding;
mod fonts;
mod formats;
mod inspector;
mod keys;
mod menu;
mod numbers;
mod picture;
mod pictures;
mod pivots;
mod pointer;
mod printing;
mod question;
mod rules;
mod status;
mod tabs;
mod writing;

use anyos_std::{i18n, String};
use libanyui_client as ui;
use libsheet::{edit::Document, Area, At, Grammar, Sheet, SheetId, Style, Workbook};
use ui::Widget;

anyos_std::entry!(main);

/// The only place with the name of the program, next to `Info.conf`.
pub const NAME: &str = "anyCal";

pub struct App {
    pub win: ui::Window,
    pub menu: ui::MenuBar,
    pub doc: Document,
    /// The sheet that is shown
    pub sheet: SheetId,
    /// How the user writes formulas and numbers
    pub grammar: Grammar,
    pub language: &'static str,
    pub bar: bar::Bar,
    pub find: finding::FindBar,
    pub board: board::Board,
    pub tabs: tabs::Tabs,
    pub inspector: inspector::Inspector,
    pub charts: chart_panel::ChartPanel,
    pub status: status::Status,
    pub file: files::File,
    pub writing: Option<writing::Writing>,
    pub clip: Option<clip::Taken>,
    /// A copied chart, while the clipboard has this number
    pub chart_clip: Option<(libsheet::chart::Chart, Option<u32>)>,
    pub picture_clip: Option<(libsheet::picture::Picture, Option<u32>)>,
    pub drag: pointer::Drag,
    pub pivots: pivots::Watch,
    /// Bars, tabs and title do not show the newest state yet.
    pub bars_stale: bool,
}

static mut APP: Option<App> = None;

/// There is one window and one thread.
pub fn app() -> &'static mut App {
    #[allow(static_mut_refs)]
    unsafe { APP.as_mut().expect("not started") }
}

impl App {
    pub fn sheet(&self) -> &Sheet {
        self.doc.book().sheet(self.sheet).unwrap_or(&self.doc.book().sheets()[0])
    }
    pub fn active(&self) -> At {
        self.board.selection.active
    }
    pub fn areas(&self) -> &[Area] {
        &self.board.selection.areas
    }
    pub fn style(&self) -> &Style {
        self.doc.book().styles.get(self.sheet().style(self.active()))
    }
}

/// After the workbook became another one.
pub fn changed() {
    let a = app();
    a.board.stale = true;
    a.bars_stale = true;
    a.pivots.changed();
    // Formulas that this program cannot read could not follow the change
    let count = a.doc.take_unread();
    if count > 0 {
        question::complain(&i18n::tf("{} formulas are unknown to this program and could not follow. Their cells keep the last results as values. Undo brings the formulas back.", &[&count]));
    }
}

/// After something else was selected.
pub fn moved() {
    let a = app();
    a.board.dirty = true;
    a.bars_stale = true;
}

/// A workbook with one empty sheet.
pub fn empty_book() -> Workbook {
    let mut book = Workbook::new();
    book.locale = libnumfmt::Locale::of(i18n::lang());
    book.add_sheet(&i18n::tf("Sheet {}", &[&1]));
    set_clock(&mut book);
    book
}

/// The time for `TODAY()` and `NOW()`, and a start for `RAND()`.
pub fn set_clock(book: &mut Workbook) {
    let seconds = anyos_std::timezone::now().seconds();
    book.now = seconds as f64 / 86_400.0 + if book.from_1904 { 24_107.0 } else { 25_569.0 };
    book.seed = anyos_std::sys::uptime_ms() as u64 ^ (seconds as u64) << 20;
}

fn main() {
    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let path = String::from(anyos_std::process::args(&mut buffer).trim());
    if !ui::init() {
        anyos_std::println!("{} needs a graphical desktop.", NAME);
        return;
    }
    i18n::init();
    libfont_client::init();

    let (_, _, width, height) = ui::work_area();
    // A small screen, or a large one with a high scale, is used up to a narrow edge
    let size = |room: u32, most: u32| room.saturating_sub((room / 5).min(80)).min(most);
    let (width, height) = (size(width, 1180).max(480), size(height, 760).max(320));
    let win = ui::Window::new(NAME, -1, -1, width, height);
    win.set_min_size(480, 320);
    let doc = Document::new(empty_book());
    let sheet = doc.book().sheets()[0].id();
    // What fills the window comes last.
    let bar = bar::Bar::new(&win);
    let find = finding::FindBar::new(&win);
    let status = status::Status::new(&win);
    let tabs = tabs::Tabs::new(&win);
    let inspector = inspector::Inspector::new(&win, width >= 760);
    let charts = chart_panel::ChartPanel::new(&win);
    let board = board::Board::new(&win);
    let menu = ui::MenuBar::set(win.id(), menu::build().build());
    let language = i18n::lang();
    unsafe {
        APP = Some(App {
            win,
            menu,
            doc,
            sheet,
            grammar: Grammar::of_language(language),
            language,
            bar,
            find,
            board,
            tabs,
            inspector,
            charts,
            status,
            file: files::File::default(),
            writing: None,
            clip: None,
            chart_clip: None,
            picture_clip: None,
            drag: pointer::Drag::None,
            pivots: pivots::Watch::new(),
            bars_stale: true,
        });
    }
    app().menu.on_item(|e| commands::run(e.item_id));
    bar::connect();
    tabs::connect();
    pointer::connect();
    keys::connect();
    win.on_close_request(|_| files::unless_unsaved(ui::quit));
    win.on_resize(|_| app().bar.fit(app().win.get_size().0));
    app().bar.fit(win.get_size().0);
    win.on_theme_changed(|_| {
        app().inspector.colours();
        app().find.colours();
        moved();
    });
    app().board.canvas.focus();
    if let Some(path) = path.strip_prefix("--embedded ") {
        embedded::open(path.trim().into());
    } else if !path.is_empty() {
        files::open(path);
    }
    ui::set_timer(25, tick);
    ui::run();
}

/// Brings the window in line with the workbook, once for many events.
fn tick() {
    let a = app();
    pointer::pull();
    pivots::step();
    a.board.follow();
    if core::mem::take(&mut a.bars_stale) {
        bar::refresh();
        inspector::refresh();
        status::refresh();
        tabs::refresh();
        files::refresh_title();
        menu::refresh();
    }
    if core::mem::take(&mut a.board.dirty) {
        board::paint();
        writing::follow();
    } else {
        pictures::step();
    }
}
