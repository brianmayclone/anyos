//! What one row means, below the list: first in words, then on request the
//! original text.
use crate::{app, commands, list, tr};
use alloc::format;
use anyos_std::{i18n, String};
use libanyui_client as ui;
use libsyslog::{crash, export, Key, Level, Note, Origin, Record};
use ui::Widget;

/// So many messages of one row are listed with their original text.
const MOST_ORIGINALS: usize = 50;
/// Percent of the height for the list, without and with the original text.
pub const LIST_SHARE: [u32; 2] = [68, 45];

pub struct Details {
    empty: ui::Label,
    page: ui::View,
    title: ui::Label,
    facts: ui::Label,
    reason: ui::Label,
    toggle: ui::Button,
    copy: ui::Button,
    original: ui::TextArea,
    open: bool,
    /// The row that is shown and its number of messages.
    shown: Option<(Key, u32)>,
}

pub fn source_name(record: &Record) -> &'static str {
    match record.origin() {
        Origin::System => "System",
        Origin::Kernel => "Kernel",
        Origin::Services => "Services",
        Origin::Programs => "Applications",
        Origin::Linux => "Linux programs",
        Origin::Windows => "Windows programs",
        Origin::Mac => "Mac programs",
        Origin::Android => "Android programs",
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Technical => "Technical detail",
        Level::Info => "Information",
        Level::Warning => "Warning",
        Level::Error => "Error",
    }
}

impl Details {
    pub fn new(parent: &ui::SplitView) -> Self {
        let colors = ui::theme::colors();
        let root = ui::View::new();
        root.set_dock(ui::DOCK_FILL);
        root.set_color(colors.card_bg);
        parent.add(&root);
        let empty = ui::Label::new(i18n::t("Select a message to see what it means."));
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(400, 80);
        empty.set_padding(0, 34, 0, 0);
        empty.set_text_align(ui::TEXT_ALIGN_CENTER);
        empty.set_text_color(colors.text_secondary);
        root.add(&empty);

        let page = ui::View::new();
        page.set_dock(ui::DOCK_FILL);
        page.set_color(colors.card_bg);
        page.set_padding(18, 12, 18, 12);
        root.add(&page);
        let line = |height: u32, size: u32, color: u32| {
            let label = ui::Label::new("");
            label.set_dock(ui::DOCK_TOP);
            label.set_size(400, height);
            label.set_font_size(size);
            label.set_text_color(color);
            page.add(&label);
            label
        };
        let title = line(26, 15, colors.text);
        title.set_font(1);
        let facts = line(22, 12, colors.text_secondary);
        let reason = line(24, 13, colors.text);

        let bar = ui::View::new();
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(400, 38);
        bar.set_color(colors.card_bg);
        page.add(&bar);
        let button = |width: u32| {
            let button = ui::Button::new("");
            button.set_dock(ui::DOCK_LEFT);
            button.set_size(width, 28);
            button.set_margin(0, 5, 8, 5);
            bar.add(&button);
            button
        };
        let toggle = button(200);
        toggle.on_click(|_| {
            let d = &mut app().details;
            d.open = !d.open;
            app().split.set_split_ratio(LIST_SHARE[d.open as usize]);
            refresh_original();
        });
        let copy = button(150);
        copy.on_click(|_| commands::copy());

        let original = ui::TextArea::new();
        original.set_dock(ui::DOCK_FILL);
        original.set_margin(0, 6, 0, 0);
        original.set_font(4);
        original.set_font_size(12);
        original.set_read_only(true);
        page.add(&original);
        Details { empty, page, title, facts, reason, toggle, copy, original, open: false, shown: None }
    }
}

pub fn show(row: Option<usize>) {
    let a = app();
    let group = row.and_then(|row| a.view.groups().get(row)).copied();
    let shown = group.map(|g| (a.store.records()[g.last as usize].key(), g.count));
    a.list.chosen = shown.map(|(key, _)| key);
    a.details.empty.set_visible(group.is_none());
    a.details.page.set_visible(group.is_some());
    let Some(group) = group else {
        a.details.shown = None;
        return;
    };
    let record = &a.store.records()[group.last as usize];
    let d = &mut a.details;
    d.title.set_mark(list::mark(record));
    d.title.set_text(&list::summary(&a.store, record));
    let mut facts = format!("{}  ·  {}  ·  {}", list::time_text(record), i18n::t(level_name(record.level())), i18n::t(source_name(record)));
    let program = a.store.program(record);
    a.list.set_has_program(!program.is_empty());
    if !program.is_empty() {
        facts.push_str(&format!("  ·  {program}"));
    }
    if group.count > 1 {
        let first = &a.store.records()[group.first as usize];
        facts.push_str(&format!("  ·  {}", i18n::tf("{} times since {}", &[&group.count, &list::time_text(first)])));
    }
    d.facts.set_text(&facts);
    d.reason.set_visible(record.is_crash());
    if record.is_crash() {
        d.reason.set_text(i18n::t(crash::reason(a.store.text(record)).text()));
    }
    d.copy.set_text(i18n::t(if record.is_crash() { "Copy report" } else { "Copy" }));
    // A click on the same row must not move the text that somebody reads.
    if core::mem::replace(&mut d.shown, shown) != shown {
        refresh_original();
    }
}

fn refresh_original() {
    let a = app();
    let d = &a.details;
    d.original.set_visible(d.open);
    d.toggle.set_text(i18n::t(if d.open { "Hide original text" } else { "Show original text" }));
    if d.open {
        d.original.set_text(&original());
        d.original.set_cursor(0);
    }
}

/// The messages of the chosen row as the log has them, the newest first.
fn original() -> String {
    let a = app();
    let Some(group) = a.view.groups().get(a.list.grid.selected_row() as usize).copied() else { return String::new() };
    let mut out = String::new();
    for record in a.view.members(&a.store, &a.filter, group).take(MOST_ORIGINALS) {
        if record.is_crash() {
            out.push_str(a.store.text(record));
        } else {
            export::text_entry(&a.store, record, &mut out);
        }
    }
    if group.count as usize > MOST_ORIGINALS {
        out.push_str(&i18n::tf("Only the newest {} are listed here.", &[&MOST_ORIGINALS]));
    }
    out
}

/// What "Copy" takes: a report of a crash, or the explanation and the original.
pub fn clipboard() -> Option<String> {
    let a = app();
    let group = a.view.groups().get(a.list.grid.selected_row() as usize).copied()?;
    let record = &a.store.records()[group.last as usize];
    if record.is_crash() {
        return Some(crash::readable(a.store.program(record), &list::time_text(record), a.store.text(record), &tr));
    }
    let mut out = String::new();
    if record.note() != Note::None {
        out = list::summary(&a.store, record);
        out.push('\n');
    }
    out.push_str(&original());
    Some(out)
}
