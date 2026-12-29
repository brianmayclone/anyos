// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Suggestions while typing in the address bar or in the search field of the
//! start page: known pages at once, then searches of the chosen engine. The
//! field keeps the keyboard all the time.

use alloc::{string::String, vec::Vec};
use libanyui_client as ui;
use ui::Widget;

mod rows;
mod web;
use rows::{Kind, Row};

/// The engine is asked once the user pauses this long.
const PAUSE_MS: u32 = 160;

struct Shown {
    list: ui::SuggestionList,
    /// The field that was typed in last.
    field: ui::TextField,
    typed: String,
    rows: Vec<Row>,
    searches: Vec<String>,
    /// Number of the latest question, older answers are dropped.
    question: u32,
    timer: u32,
    /// The pointer is on the list. A click there must not close it first.
    pointed: bool,
}

static mut SHOWN: Option<Shown> = None;

fn shown() -> &'static mut Option<Shown> {
    // SAFETY: only the thread of the window comes here.
    unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) }
}

pub(crate) fn init(win: &ui::Window, bar: &ui::TextField) {
    let list = ui::SuggestionList::new();
    win.add(&list);
    list.on_open(|e| open(e.index as usize));
    list.on_mouse_enter(|_| pointed(true));
    list.on_mouse_leave(|_| pointed(false));
    attach(bar);
    *shown() = Some(Shown {
        list, field: bar.clone(), typed: String::new(), rows: Vec::new(), searches: Vec::new(), question: 0, timer: 0, pointed: false,
    });
}

/// Offer suggestions below this field.
pub(crate) fn attach(field: &ui::TextField) {
    let own = field.clone();
    field.on_text_changed(move |_| typed(&own));
    field.on_blur_raw(left, 0);
}

fn pointed(on: bool) {
    if let Some(shown) = shown() {
        shown.pointed = on;
    }
}

extern "C" fn left(_: u32, _: u32, _: u64) {
    if shown().as_ref().is_some_and(|shown| !shown.pointed) {
        close();
    }
}

/// Hide the list and forget all questions.
pub(crate) fn close() {
    let Some(shown) = shown() else { return };
    shown.question = shown.question.wrapping_add(1);
    crate::defer_kill_timer(core::mem::take(&mut shown.timer));
    shown.searches.clear();
    if !shown.rows.is_empty() {
        shown.rows.clear();
        shown.list.set_visible(false);
    }
}

/// The user changed the text of a field.
fn typed(field: &ui::TextField) {
    let Some(shown) = shown() else { return };
    shown.field = field.clone();
    shown.typed = crate::ui::text_of(&shown.field);
    // Until the answer comes, only those stay that still fit.
    let begin = shown.typed.trim().to_lowercase();
    shown.searches.retain(|words| words.to_lowercase().starts_with(&begin));
    shown.question = shown.question.wrapping_add(1);
    crate::defer_kill_timer(core::mem::take(&mut shown.timer));
    if question(&shown.typed).is_some() {
        shown.timer = ui::set_timer(PAUSE_MS, ask);
    } else {
        shown.searches.clear();
    }
    fill();
}

/// The address that asks the engine, if it may see this text.
fn question(text: &str) -> Option<String> {
    let config = &crate::state().config;
    let template = crate::address::suggestions(&config.search_engine).filter(|_| config.search_suggestions)?;
    let address = !matches!(crate::address::read(text), crate::address::Entry::Words);
    rows::may_ask(text, address).then(|| crate::address::search_url(template, text))
}

fn ask() {
    let Some(shown) = shown() else { return };
    crate::defer_kill_timer(core::mem::take(&mut shown.timer));
    if let Some(url) = question(&shown.typed) {
        web::ask(shown.question, url);
    }
}

pub(super) extern "C" fn answered(_: u64) {
    let (Some((number, searches)), Some(shown)) = (web::answer(), shown()) else { return };
    // Rows must not change below a choice.
    if number == shown.question && shown.list.chosen().is_none() {
        shown.searches = searches;
        fill();
    }
}

/// Show what fits now.
fn fill() {
    let Some(shown) = shown() else { return };
    let st = crate::state();
    let mut pages = Vec::new();
    bookmarks(&st.bookmarks.roots, &mut pages);
    crate::start_page::known(|title, url| pages.push(Row { kind: Kind::Visited, text: title.into(), url: url.into() }));
    shown.rows = rows::rows(&shown.typed, pages.into_iter(), &shown.searches);

    let field = &shown.field;
    let ((x, y), (w, h)) = (field.get_abs_position(), field.get_size());
    let margin = ui::SuggestionList::MARGIN;
    shown.list.set_position(x - margin as i32, y + h as i32 + 4);
    shown.list.set_size(w + 2 * margin, shown.list.get_size().1);
    shown.list.show(&shown.typed, shown.rows.iter().map(|row| ui::Suggestion {
        icon: match row.kind {
            Kind::Bookmark => "bookmark",
            Kind::Visited => "world",
            Kind::Search => "search",
        },
        text: &row.text,
        remark: rows::short(&row.url),
    }));
}

fn bookmarks(items: &[crate::config::BookmarkItem], pages: &mut Vec<Row>) {
    for item in items {
        if item.is_folder {
            bookmarks(&item.children, pages);
        } else if !item.url.is_empty() {
            pages.push(Row { kind: Kind::Bookmark, text: item.title.clone(), url: item.url.clone() });
        }
    }
}

/// Keys that belong to the list while its field has the keyboard.
pub(crate) fn key(key: u32) -> bool {
    let Some(shown) = shown().as_mut().filter(|shown| !shown.rows.is_empty()) else { return false };
    let field = &shown.field;
    if !field.has_focus() {
        return false;
    }
    match key {
        ui::KEY_UP | ui::KEY_DOWN => {
            let row = shown.list.step(key == ui::KEY_DOWN, shown.rows.len()).map(|row| &shown.rows[row]);
            let text = row.map_or(shown.typed.as_str(), |row| if row.url.is_empty() { &row.text } else { &row.url });
            field.set_text(text);
            field.set_cursor(text.len() as u32);
        }
        ui::KEY_ESCAPE => {
            field.set_text(&shown.typed);
            field.set_cursor(shown.typed.len() as u32);
            close();
        }
        _ => return false,
    }
    true
}

/// Enter in the field. `false` if no row was chosen.
pub(crate) fn submit() -> bool {
    let chosen = shown().as_ref().filter(|shown| !shown.rows.is_empty() && !shown.pointed).and_then(|shown| shown.list.chosen());
    match chosen {
        Some(row) => open(row),
        None => close(),
    }
    chosen.is_some()
}

fn open(row: usize) {
    let Some(row) = shown().as_ref().and_then(|shown| shown.rows.get(row)).cloned() else { return };
    close();
    pointed(false);
    if row.kind == Kind::Search {
        crate::tab::search(&row.text);
    } else {
        crate::tab::open_typed(&row.url);
    }
}
