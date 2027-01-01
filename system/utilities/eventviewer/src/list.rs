//! The list in the middle. It knows how many rows there are, but only the
//! visible ones have texts, so a full log costs no more than a short one.
use crate::{app, details};
use alloc::format;
use anyos_std::{i18n, String, Vec};
use core::ops::Range;
use libanyui_client as ui;
use libsyslog::{Key, Level, Note, Record, Store};
use ui::Widget;

const ROW_H: u32 = 26;
const HEAD_H: u32 = 28;
const COLUMNS: usize = 5;

pub struct List {
    pub grid: ui::DataGrid,
    menu: ui::ContextMenu,
    /// Rows that have texts now.
    filled: Range<usize>,
    /// Stay at the newest message when others arrive.
    follow: bool,
    /// The chosen message.
    pub chosen: Option<Key>,
    /// Height and rows at the last look, to tell scrolling from growing.
    size: (u32, usize),
    pub generation: u32,
}

/// Time for people, with the seconds.
pub fn time_text(record: &Record) -> String {
    let text = record.time.text();
    format!("{}{}", i18n::stored_time(&text), text.get(16..19).unwrap_or(""))
}

/// The explanation if there is one, otherwise the message on one line.
pub fn summary(store: &Store, record: &Record) -> String {
    let note = record.note();
    if note == Note::None {
        return store.text(record).trim().into();
    }
    if record.is_crash() {
        return i18n::tf(libsyslog::crash::sentence(store.program(record)), &[&store.program(record)]);
    }
    let args = note.args(store.program(record), store.text(record));
    let args: Vec<&dyn core::fmt::Display> = args.iter().map(|a| a as &dyn core::fmt::Display).collect();
    i18n::tf(note.text(), &args)
}

pub fn mark(record: &Record) -> ui::Mark {
    match record.level() {
        Level::Error => ui::Mark::Error,
        Level::Warning => ui::Mark::Warning,
        Level::Info | Level::Technical => ui::Mark::None,
    }
}

/// `\u{1d}` greys an item out.
fn menu_items(has_program: bool) -> String {
    let mark = if has_program { "" } else { "\u{1d}" };
    format!("{}|-|{mark}{}", i18n::t("Copy"), i18n::t("Only this program"))
}

impl List {
    pub fn new(parent: &ui::SplitView) -> Self {
        let grid = ui::DataGrid::new(800, 400);
        grid.set_dock(ui::DOCK_FILL);
        grid.set_row_height(ROW_H);
        grid.set_header_height(HEAD_H);
        grid.set_font_size(13);
        grid.set_columns(&[
            ui::ColumnDef::new("").width(38),
            ui::ColumnDef::new(i18n::t("Time")).width(158),
            ui::ColumnDef::new(i18n::t("Source")).width(130),
            ui::ColumnDef::new(i18n::t("Message")).width(260).fill(),
            ui::ColumnDef::new("").width(84).align(ui::ALIGN_RIGHT),
        ]);
        // The order is that of the time. The rows have no texts to sort by.
        grid.set_manual_sort(true);
        parent.add(&grid);
        grid.on_selection_changed(|e| {
            let a = app();
            if a.list.grid.sort_order().is_some() {
                a.list.grid.sort(0, ui::SORT_NONE);
            }
            let row = if e.index < a.view.groups().len() as u32 { Some(e.index as usize) } else { None };
            details::show(row);
        });
        grid.on_rows_shown(shown);
        let menu = ui::ContextMenu::new(&menu_items(false));
        menu.on_item_click(|e| match e.index {
            0 => crate::commands::copy(),
            2 => crate::commands::only_this_program(),
            _ => {}
        });
        grid.set_context_menu(&menu);
        List { grid, menu, filled: 0..0, follow: true, chosen: None, size: (0, 0), generation: 0 }
    }

    /// A message of the kernel can be without a program to choose.
    pub fn set_has_program(&self, has: bool) {
        self.menu.set_text(&menu_items(has));
    }

    fn visible_height(&self) -> u32 {
        self.grid.get_size().1.saturating_sub(HEAD_H)
    }

    fn bottom(&self, rows: usize) -> u32 {
        (rows as u32 * ROW_H).saturating_sub(self.visible_height())
    }
}

/// Before other rows become visible: after scrolling, and after a new size.
fn shown() {
    let list = &mut app().list;
    let rows = app().view.groups().len();
    let size = (list.visible_height(), rows);
    if core::mem::replace(&mut list.size, size) == size {
        // Only the user can have scrolled. At the end the list follows again.
        list.follow = list.grid.scroll_offset() + ROW_H / 2 >= list.bottom(rows);
    } else if list.follow {
        list.grid.set_scroll_offset(list.bottom(rows));
    }
    fill(false);
}

fn fill(again: bool) {
    let a = app();
    let rows = a.view.groups().len();
    let first = (a.list.grid.scroll_offset() / ROW_H) as usize;
    let count = (a.list.visible_height() / ROW_H) as usize + 2;
    let wanted = first.min(rows)..(first + count).min(rows);
    let before = core::mem::replace(&mut a.list.filled, wanted.clone());
    for row in before.clone().filter(|row| !wanted.contains(row) && *row < rows) {
        (0..COLUMNS).for_each(|column| a.list.grid.set_cell(row as u32, column as u32, ""));
    }
    for row in wanted.filter(|row| again || !before.contains(row)) {
        let group = a.view.groups()[row];
        let record = &a.store.records()[group.last as usize];
        let program = a.store.program(record);
        let grid = &a.list.grid;
        grid.set_cell(row as u32, 1, &time_text(record));
        grid.set_cell(row as u32, 2, if program.is_empty() { i18n::t(details::source_name(record)) } else { program });
        grid.set_cell(row as u32, 3, &summary(&a.store, record));
        let times = if group.count > 1 { i18n::tf("{}×", &[&group.count]) } else { String::new() };
        grid.set_cell(row as u32, 4, &times);
    }
}

fn set_rows() {
    let a = app();
    let groups = a.view.groups();
    a.list.grid.set_row_count(groups.len() as u32);
    let mut marks = alloc::vec![ui::Mark::None; groups.len() * COLUMNS];
    for (row, group) in groups.iter().enumerate() {
        marks[row * COLUMNS] = mark(&a.store.records()[group.last as usize]);
    }
    a.list.grid.set_cell_marks(&marks);
    a.list.size = (a.list.visible_height(), groups.len());
    if a.list.follow {
        a.list.grid.set_scroll_offset(a.list.bottom(groups.len()));
    }
    fill(true);
}

/// Messages were added at the end, or a row counts more of them.
pub fn grown() {
    set_rows();
    // The chosen row may have a new number.
    let row = app().list.grid.selected_row() as usize;
    if row < app().view.groups().len() {
        details::show(Some(row));
    }
}

/// All rows are new. The chosen message stays chosen if it is still there.
/// With `stay` the visible part does not move, as the user has changed nothing.
pub fn rebuilt(stay: bool) {
    let a = app();
    let (key, follow, offset) = (a.list.chosen, a.list.follow, a.list.grid.scroll_offset());
    let before = a.list.grid.selected_row();
    a.list.generation = a.store.generation();
    a.list.grid.set_selected_row(u32::MAX);
    // Texts of the former rows.
    a.list.grid.set_row_count(0);
    a.list.filled = 0..0;
    let row = key.and_then(|key| a.view.row_of(&a.store, key));
    a.list.follow = if stay { follow } else { row.is_none() };
    set_rows();
    if let Some(row) = row {
        a.list.grid.set_selected_row(row as u32);
    }
    if stay {
        let bottom = a.list.bottom(a.view.groups().len());
        let place = match row {
            _ if follow => bottom,
            Some(row) => (row as u32 * ROW_H + offset).saturating_sub(before * ROW_H),
            None => offset,
        };
        a.list.grid.set_scroll_offset(place.min(bottom));
    }
    fill(true);
    details::show(row);
}

pub fn newest() {
    let a = app();
    crate::set_paused(false);
    a.list.follow = true;
    a.list.grid.set_scroll_offset(a.list.bottom(a.view.groups().len()));
    fill(false);
}
