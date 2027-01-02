// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! anyPresenter makes and shows presentations: slides on the left, the slide in the
//! middle with the notes below it, an inspector on the right. `libslides` holds and
//! changes the presentation, `libtypeset` gives it its letters.

#![no_std]
#![no_main]

mod bar;
mod board;
mod clip;
mod commands;
mod dialogs;
mod files;
mod insert;
mod inspector;
mod keys;
mod list;
mod notes;
mod paint;
mod pace;
mod play;
mod safety;
mod show;
mod speaker;
mod start;

use alloc::string::String;
use anyos_std::i18n::{self, t, tf};
use libanyui_client as ui;
use libslides::{templates, Desk, RoleKind};
use libtypeset::slides::Slides;

anyos_std::entry!(main);

/// The name of the program, the same in every language.
pub const NAME: &str = "anyPresenter";

/// A narrower window has no room for the list of slides.
const FOR_LIST: u32 = 860;

pub struct App {
    pub win: ui::Window,
    pub menu: ui::MenuBar,
    pub bar: bar::Bar,
    pub inspector: inspector::Inspector,
    facts: ui::Label,
    percent: ui::Label,
    pub list: list::List,
    pub board: board::Board,
    pub notes: notes::Notes,
    pub desk: Desk,
    pub supply: Slides,
    pub file: files::File,
    pub show: Option<show::Show>,
    pub safety: safety::Safety,
    /// What the title and the status bar were made of.
    titled: Option<(u64, bool)>,
    counted: Option<(usize, usize, u32)>,
}

impl App {
    pub fn focus(&self) {
        self.board.pane.canvas.focus();
    }
}

static mut APP: Option<App> = None;

/// There is one window and one thread. No reference is kept over a call that waits.
#[allow(static_mut_refs)]
pub fn app() -> &'static mut App {
    unsafe { APP.as_mut().expect("not started") }
}

/// What stands in an empty placeholder.
fn prompt(kind: RoleKind) -> Option<&'static str> {
    Some(t(match kind {
        RoleKind::Title | RoleKind::CentredTitle => "Click to add a title",
        RoleKind::Subtitle => "Click to add a subtitle",
        RoleKind::Body | RoleKind::Object => "Click to add text",
        RoleKind::Picture => "Double-click to add a picture",
        _ => return None,
    }))
}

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
    let mut supply = Slides::new(fonts, libtypeset::decode::decode);
    supply.prompts = Some(prompt);
    supply.edited = true;

    let (_, _, area_w, area_h) = ui::work_area();
    let win = ui::Window::new(NAME, -1, -1, area_w.saturating_sub(60).clamp(560, 1360), area_h.saturating_sub(70).clamp(360, 860));
    win.set_min_size(560, 360);
    let bar = bar::Bar::new(&win);
    let status = ui::bars::status_bar(&win);
    let percent = ui::bars::status_text(&status, ui::DOCK_RIGHT, 80, ui::TEXT_ALIGN_RIGHT);
    let facts = ui::bars::status_text(&status, ui::DOCK_FILL, 300, ui::TEXT_ALIGN_LEFT);
    let inspector = inspector::Inspector::new(&win);
    let list = list::List::new(&win);
    let notes = notes::Notes::new(&win);
    let board = board::Board::new(&win);
    let menu = commands::menu(&win);
    unsafe {
        APP = Some(App {
            win, menu, bar, inspector, facts, percent, list, board, notes,
            desk: Desk::new(templates::deck(0)),
            supply,
            file: files::File::default(),
            show: None,
            safety: safety::Safety::default(),
            titled: None,
            counted: None,
        });
    }
    let a = app();
    board::connect();
    list::connect();
    keys::connect();
    files::open_new(templates::deck(0));

    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let path = String::from(anyos_std::process::args(&mut buffer).trim());
    let from_file = !path.is_empty();
    if from_file {
        files::open(path);
    }
    a.win.on_resize(|_| fit());
    a.win.on_theme_changed(|_| {
        let a = app();
        a.inspector.theme_changed();
        a.list.theme_changed();
        a.board.dirty = true;
        a.notes.theme_changed();
    });
    a.win.on_close_request(|_| commands::run(commands::QUIT));
    fit();
    ui::set_timer(15, tick);
    a.focus();
    if !safety::offer() && !from_file {
        start::choose(false);
    }
    ui::run();
}

/// What a small window has no room for goes away.
fn fit() {
    let a = app();
    let width = a.win.get_size().0;
    a.bar.fit(width);
    a.inspector.fit(width);
    a.list.fit(width >= FOR_LIST);
}

/// After everything that changes the presentation, the selection or the slide.
pub fn changed() {
    let a = app();
    a.board.dirty = true;
    a.list.dirty = true;
    a.inspector.stale = true;
}

fn tick() {
    let a = app();
    if a.show.is_some() {
        return show::tick();
    }
    a.desk.lay(&mut a.supply);
    a.board.draw(&a.desk, &mut a.supply);
    a.list.draw(&a.desk, &mut a.supply);
    if core::mem::take(&mut a.inspector.stale) {
        a.notes.show(&a.desk);
        a.inspector.show();
        commands::show_state();
    }
    status();
    safety::tick();
}

fn status() {
    let a = app();
    let now = (a.desk.version(), files::is_changed());
    if a.titled != Some(now) {
        a.titled = Some(now);
        let name = a.file.name();
        a.win.set_title(&if now.1 { tf("{} — Edited", &[&name]) } else { name });
    }
    let now = (a.desk.place(), a.desk.deck().slides.len(), a.board.percent());
    if a.counted != Some(now) {
        a.counted = Some(now);
        a.facts.set_text(&tf("Slide {} of {}", &[&(now.0 + 1), &now.1]));
        a.percent.set_text(&alloc::format!("{} %", now.2));
    }
}
