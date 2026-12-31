//! Event Viewer: the messages of the system for people.
//!
//! This file builds the window and connects its parts. `libsyslog` reads and
//! sorts the messages, `sources` opens the files with the rights of the user,
//! `sidebar`, `list` and `details` show them, `commands` copies and exports.

#![no_std]
#![no_main]

use anyos_std::{i18n, String, Vec};
use libanyui_client as ui;
use libsyslog::{Filter, Level, Stamp, Store, View};
use ui::Widget;

mod commands;
mod details;
mod list;
mod sidebar;
mod sources;

anyos_std::entry!(main);

/// How often the size of the log is looked at. Nothing is read if it is the same.
const LOOK_MS: u32 = 2000;
const LEVELS: [Level; 4] = [Level::Info, Level::Warning, Level::Error, Level::Technical];

pub struct App {
    win: ui::Window,
    store: Store,
    view: View,
    filter: Filter,
    /// Index of the chosen time: any, last hour, today, 24 hours, 7 days.
    period: u32,
    reader: sources::Reader,
    paused: bool,
    readable: bool,
    sidebar: sidebar::Sidebar,
    split: ui::SplitView,
    list: list::List,
    details: details::Details,
    pause: ui::IconButton,
    level: ui::DropDown,
    period_box: ui::DropDown,
    program: ui::DropDown,
    /// Numbers of the programs in the order of the box.
    programs: Vec<u16>,
    search: ui::SearchField,
    status: ui::Label,
    menu: Option<ui::MenuBar>,
}

anyos_std::global_app_state!(App);

/// The translation as a text of its own, for `libsyslog`.
pub fn tr(text: &str) -> String {
    i18n::t(text).into()
}

pub fn now() -> Stamp {
    let t = anyos_std::timezone::now();
    Stamp::new(t.year as u32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32, t.second as u32).unwrap_or_default()
}

/// The start of the chosen time, seen from now.
fn since(period: u32) -> Option<Stamp> {
    let now = now();
    match period {
        1 => Some(now.minus(3600)),
        2 => Some(now.day_start()),
        3 => Some(now.minus(libsyslog::stamp::DAY)),
        4 => Some(now.minus(7 * libsyslog::stamp::DAY)),
        _ => None,
    }
}

/// The chosen filter changed: look through all messages again.
fn refilter() {
    app().filter.since = since(app().period);
    filtered(false);
}

fn filtered(stay: bool) {
    let a = app();
    a.view.clear();
    a.view.update(&a.store, &a.filter);
    list::rebuilt(stay);
    refresh_status();
}

/// "Last hour" and "Today" move on while the window is open.
fn time_passes() {
    let a = app();
    let since = since(a.period);
    if let (Some(new), Some(old)) = (since, a.filter.since) {
        if new.0.abs_diff(old.0) >= 60 {
            a.filter.since = since;
            filtered(true);
        }
    }
}

/// Shows what the store has got since the last call.
fn show_new() {
    let a = app();
    // Messages have new numbers after the oldest were left out or a report was
    // put between them. All rows are then others.
    let moved = a.store.generation() != a.list.generation;
    a.view.update(&a.store, &a.filter);
    if moved { list::rebuilt(true) } else { list::grown() }
    a.sidebar.update(&a.store);
    fill_programs();
    refresh_status();
}

/// The names in the box follow the messages.
fn fill_programs() {
    let a = app();
    let known = a.store.programs();
    if known.len() == a.programs.len() && !a.programs.is_empty() {
        return;
    }
    let mut items = tr("All programs");
    a.programs.clear();
    for (number, name) in known {
        items.push('|');
        items.push_str(&name.replace('|', "/"));
        a.programs.push(number);
    }
    a.program.set_items(&items);
    let at = a.filter.program.and_then(|p| a.programs.iter().position(|&q| q == p)).map_or(0, |i| i as u32 + 1);
    a.program.set_selected_index(at);
}

fn refresh_status() {
    let a = app();
    let shown = a.view.messages() as u64;
    let mut text = i18n::count(shown, "1 message", "{} messages [few]", "{} messages");
    let rows = a.view.groups().len() as u64;
    if rows != shown {
        let rows = i18n::count(rows, "1 entry", "{} entries [few]", "{} entries");
        text = i18n::tf("{}, {}", &[&rows, &text]);
    }
    if a.paused {
        text.push_str(" · ");
        text.push_str(i18n::t("Paused"));
    }
    a.status.set_text(&text);
    a.list.grid.set_empty_text(i18n::t(if !a.readable {
        "The system log cannot be read."
    } else if a.filter.section == libsyslog::Section::Crashes && !a.filter.searches() {
        "No program crashed."
    } else {
        "No messages match this selection."
    }));
}

fn look() {
    let a = app();
    if a.paused {
        return;
    }
    match a.reader.poll(&mut a.store) {
        libsyslog::follow::Outcome::New => {
            a.readable = true;
            show_new();
        }
        libsyslog::follow::Outcome::Nothing | libsyslog::follow::Outcome::Missing => {}
    }
    time_passes();
}

/// Reads everything anew.
pub fn reload() {
    let a = app();
    a.store = Store::default();
    a.readable = a.reader.start(&mut a.store) != libsyslog::follow::Outcome::Missing;
    // Numbers of programs belong to the former store.
    a.filter.program = None;
    a.programs.clear();
    a.sidebar.update(&a.store);
    fill_programs();
    refilter();
}

pub fn set_paused(paused: bool) {
    let a = app();
    if a.paused == paused {
        return;
    }
    a.paused = paused;
    let (glyph, tip) = if paused { ("player-play", "Continue (Ctrl+P)") } else { ("player-pause", "Pause (Ctrl+P)") };
    a.pause.set_system_icon(glyph, ui::IconType::Outline, ui::theme::colors().text, 19);
    a.pause.set_tooltip(i18n::t(tip));
    commands::check(commands::PAUSE, paused);
    if paused { refresh_status() } else { look(); refresh_status() }
}

pub fn set_level(index: u32) {
    let a = app();
    a.filter.least = LEVELS[index as usize % LEVELS.len()];
    for (i, item) in commands::LEVEL_ITEMS.enumerate() {
        commands::check(item, i as u32 == index);
    }
    if a.level.selected_index() != index {
        a.level.set_selected_index(index);
    }
    refilter();
}

fn main() {
    if !ui::init() {
        anyos_std::println!("eventviewer: failed to load libanyui.so");
        return;
    }
    i18n::init();
    let t = i18n::t;

    let win = ui::Window::new(t("Event Viewer"), -1, -1, 1040, 660);
    win.set_min_size(760, 420);

    let toolbar = ui::bars::toolbar(&win);
    let pause = toolbar.add_tool("player-pause", t("Pause (Ctrl+P)"));
    pause.on_click(|_| set_paused(!app().paused));
    toolbar.add_tool("arrow-bar-to-down", t("Newest message (Ctrl+End)")).on_click(|_| list::newest());
    toolbar.add_separator();
    toolbar.add_tool("copy", t("Copy (Ctrl+C)")).on_click(|_| commands::copy());
    toolbar.add_tool("table-export", t("Export (Ctrl+S)")).on_click(|_| commands::export());
    toolbar.add_separator();
    let choice = |items: &[&str], width: u32| {
        let items: Vec<&str> = items.iter().map(|item| t(item)).collect();
        let choice = ui::DropDown::new(&items.join("|"));
        choice.set_size(width, ui::bars::FIELD_H);
        toolbar.add(&choice);
        choice
    };
    let level = choice(&["Without technical details", "Warnings and errors", "Only errors", "With technical details"], 208);
    level.on_selection_changed(|e| set_level(e.index));
    let period_box = choice(&["Any time", "Last hour", "Today", "Last 24 hours", "Last 7 days"], 156);
    period_box.on_selection_changed(|e| {
        app().period = e.index;
        refilter();
    });
    let program = choice(&["All programs"], 160);
    program.on_selection_changed(|e| {
        let a = app();
        a.filter.program = (e.index as usize).checked_sub(1).and_then(|i| a.programs.get(i)).copied();
        refilter();
    });
    // An empty label takes the free width, so the search is at the right edge.
    toolbar.add(&ui::Label::new(""));
    let search = ui::SearchField::new();
    search.set_placeholder(t("Search"));
    search.set_size(190, ui::bars::FIELD_H);
    search.on_text_changed(|e| {
        app().filter.search(&e.text(), &tr);
        refilter();
    });
    toolbar.add(&search);

    let status_bar = ui::bars::status_bar(&win);
    let status = ui::bars::status_text(&status_bar, ui::DOCK_FILL, 600, ui::TEXT_ALIGN_LEFT);

    let sidebar = sidebar::Sidebar::new(&win);
    // The list takes what the details leave. The user can move the border.
    let split = ui::SplitView::new();
    split.set_dock(ui::DOCK_FILL);
    split.set_orientation(ui::ORIENTATION_VERTICAL);
    split.set_split_ratio(details::LIST_SHARE[0]);
    split.set_min_split(30);
    split.set_max_split(85);
    win.add(&split);
    let list = list::List::new(&split);
    let details = details::Details::new(&split);

    unsafe {
        APP = Some(App {
            win, store: Store::default(), view: View::default(), filter: Filter::default(), period: 0,
            reader: sources::Reader::default(), paused: false, readable: true, sidebar, split, list, details, pause, level, period_box, program,
            programs: Vec::new(), search, status, menu: None,
        });
    }
    commands::menu();
    details::show(None);
    reload();

    ui::set_timer(LOOK_MS, look);
    app().list.grid.focus();
    ui::run();
}
