//! The menus, their numbers and their keys.
use crate::{app, charts, commands, ui};
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use ui::{MenuBarBuilder, MENU_FLAG_CHECKED, MENU_FLAG_DISABLED};

pub const NEW: u32 = 1;
pub const OPEN: u32 = 2;
pub const SAVE: u32 = 3;
pub const SAVE_AS: u32 = 4;
pub const QUIT: u32 = 5;
pub const UNDO: u32 = 10;
pub const REDO: u32 = 11;
pub const CUT: u32 = 12;
pub const COPY: u32 = 13;
pub const PASTE: u32 = 14;
pub const PASTE_VALUES: u32 = 15;
pub const CLEAR: u32 = 16;
pub const SELECT_ALL: u32 = 17;
pub const ADD_ROWS: u32 = 20;
pub const ADD_COLUMNS: u32 = 21;
pub const DELETE_ROWS: u32 = 22;
pub const DELETE_COLUMNS: u32 = 23;
pub const ADD_SHEET: u32 = 24;
pub const SUM: u32 = 25;
pub const BOLD: u32 = 30;
pub const ITALIC: u32 = 31;
pub const UNDERLINE: u32 = 32;
pub const STRIKE: u32 = 33;
pub const MERGE: u32 = 34;
pub const SPLIT: u32 = 35;
pub const WRAP: u32 = 36;
pub const FIT: u32 = 37;
pub const HIDE_ROWS: u32 = 38;
pub const HIDE_COLUMNS: u32 = 39;
pub const SHOW_HIDDEN: u32 = 40;
pub const CLEAR_LOOKS: u32 = 41;
pub const RULES: u32 = 42;
pub const SORT_UP: u32 = 50;
pub const SORT_DOWN: u32 = 51;
pub const INSPECTOR: u32 = 60;
pub const FREEZE: u32 = 61;
pub const ZOOM_IN: u32 = 62;
pub const ZOOM_OUT: u32 = 63;
pub const ZOOM_FULL: u32 = 64;

pub const FILTER: u32 = 52;
pub const FIND: u32 = 18;
pub const GRID: u32 = 65;
pub const FIT_PAGE: u32 = 7;
pub const PRINT: u32 = 6;
pub const PICTURE: u32 = 69;
pub const PIVOT: u32 = 67;
pub const REFRESH: u32 = 68;
/// The first of [`charts::KINDS`]
pub const CHART: u32 = 70;

/// The names of the keys in the language of the user.
fn keys(combination: &str) -> String {
    combination.split('+').map(t).collect::<Vec<_>>().join("+")
}

/// In other languages the kinds are short, such as "Lines", which says too little here.
fn chart(kind: &str) -> String {
    let name = t(kind);
    if name == kind { name.into() } else { tf("{}: {}", &[&t("Chart"), &name]) }
}

pub fn build() -> MenuBarBuilder {
    let bar = MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_keys(NEW, t("New"), &keys("Ctrl+N"), 0)
        .item_with_keys(OPEN, t("Open..."), &keys("Ctrl+O"), 0)
        .separator()
        .item_with_keys(SAVE, t("Save"), &keys("Ctrl+S"), 0)
        .item_with_keys(SAVE_AS, t("Save As..."), &keys("Ctrl+Shift+S"), 0)
        .separator()
        .item(FIT_PAGE, t("Print All Columns on One Page"), 0)
        .item_with_keys(PRINT, t("Print..."), &keys("Ctrl+P"), 0)
        .separator()
        .item_with_keys(QUIT, t("Quit"), &keys("Ctrl+Q"), 0)
        .end_menu()
        .menu(t("Edit"))
        .item_with_keys(UNDO, t("Undo"), &keys("Ctrl+Z"), 0)
        .item_with_keys(REDO, t("Redo"), &keys("Ctrl+Y"), 0)
        .separator()
        .item_with_keys(CUT, t("Cut"), &keys("Ctrl+X"), 0)
        .item_with_keys(COPY, t("Copy"), &keys("Ctrl+C"), 0)
        .item_with_keys(PASTE, t("Paste"), &keys("Ctrl+V"), 0)
        .item_with_keys(PASTE_VALUES, t("Paste Values Only"), &keys("Ctrl+Shift+V"), 0)
        .item_with_keys(CLEAR, t("Delete Contents"), t("Del"), 0)
        .separator()
        .item_with_keys(SELECT_ALL, t("Select All"), &keys("Ctrl+A"), 0)
        .separator()
        .item_with_keys(FIND, t("Find and Replace..."), &keys("Ctrl+F"), 0)
        .end_menu()
        .menu(t("Cells"))
        .item(ADD_ROWS, t("Insert Rows Above"), 0)
        .item(ADD_COLUMNS, t("Insert Columns Before"), 0)
        .item(DELETE_ROWS, t("Delete Rows"), 0)
        .item(DELETE_COLUMNS, t("Delete Columns"), 0)
        .separator()
        .item(HIDE_ROWS, t("Hide Rows"), 0)
        .item(HIDE_COLUMNS, t("Hide Columns"), 0)
        .item(SHOW_HIDDEN, t("Show Hidden"), 0)
        .item(FIT, t("Fit Column Width"), 0)
        .separator()
        .item(SUM, t("Sum"), 0)
        .item(SORT_UP, t("Sort Ascending"), 0)
        .item(SORT_DOWN, t("Sort Descending"), 0)
        .item(FILTER, t("Filter"), 0)
        .separator()
        .item(ADD_SHEET, t("New Sheet"), 0)
        .end_menu()
        .menu(t("Insert"));
    let bar = charts::KINDS.iter().enumerate().fold(bar, |bar, (n, kind)| bar.item(CHART + n as u32, &chart(kind.1), 0));
    bar.separator()
        .item(PICTURE, t("Picture…"), 0)
        .item(PIVOT, t("Pivot Table..."), 0)
        .item(REFRESH, t("Update Pivot Tables"), 0)
        .end_menu()
        .menu(t("Format"))
        .item_with_keys(BOLD, t("Bold"), &keys("Ctrl+B"), 0)
        .item_with_keys(ITALIC, t("Italic"), &keys("Ctrl+I"), 0)
        .item_with_keys(UNDERLINE, t("Underline"), &keys("Ctrl+U"), 0)
        .item(STRIKE, t("Strikethrough"), 0)
        .separator()
        .item(WRAP, t("Wrap Text"), 0)
        .item(MERGE, t("Merge Cells"), 0)
        .item(SPLIT, t("Split Cells"), 0)
        .separator()
        .item(RULES, t("Colors by Value..."), 0)
        .item(CLEAR_LOOKS, t("Clear formatting"), 0)
        .end_menu()
        .menu(t("View"))
        .item(INSPECTOR, t("Inspector"), MENU_FLAG_CHECKED)
        .item(FREEZE, t("Freeze Rows and Columns"), 0)
        .item(GRID, t("Grid lines"), MENU_FLAG_CHECKED)
        .separator()
        .item_with_keys(ZOOM_IN, t("Zoom In"), &(String::from(t("Ctrl")) + "++"), 0)
        .item_with_keys(ZOOM_OUT, t("Zoom Out"), &keys("Ctrl+-"), 0)
        .item_with_keys(ZOOM_FULL, t("Actual Size"), &keys("Ctrl+0"), 0)
        .end_menu()
}

pub fn refresh() {
    let a = app();
    let style = a.style();
    let on = |on: bool, flag: u32| if on { flag } else { 0 };
    let checked = |yes: bool| on(yes, MENU_FLAG_CHECKED);
    let embedded = on(a.file.embedded.is_some(), MENU_FLAG_DISABLED);
    for (id, flags) in [
        (NEW, embedded),
        (OPEN, embedded),
        (SAVE_AS, embedded),
        (UNDO, on(!a.doc.can_undo(), MENU_FLAG_DISABLED)),
        (REDO, on(!a.doc.can_redo(), MENU_FLAG_DISABLED)),
        (BOLD, checked(style.font.bold)),
        (ITALIC, checked(style.font.italic)),
        (UNDERLINE, checked(style.font.underline != libsheet::style::Underline::None)),
        (STRIKE, checked(style.font.strike)),
        (WRAP, checked(style.align.wrap)),
        (INSPECTOR, checked(a.inspector.open)),
        (GRID, checked(a.sheet().grid)),
        (FIT_PAGE, checked(a.sheet().paper.fit.is_some())),
        (FILTER, checked(a.sheet().filter.is_some())),
        (FREEZE, checked(a.sheet().frozen != (0, 0))),
    ] {
        a.menu.update_item(id, flags);
    }
}

/// The menu under the right button.
pub fn attach_context(canvas: &ui::Canvas) {
    const ITEMS: [(u32, &str); 11] = [
        (CUT, "Cut"),
        (COPY, "Copy"),
        (PASTE, "Paste"),
        (0, "-"),
        (ADD_ROWS, "Insert Rows Above"),
        (ADD_COLUMNS, "Insert Columns Before"),
        (DELETE_ROWS, "Delete Rows"),
        (DELETE_COLUMNS, "Delete Columns"),
        (0, "-"),
        (CLEAR, "Delete Contents"),
        (CLEAR_LOOKS, "Clear formatting"),
    ];
    let names: Vec<&str> = ITEMS.iter().map(|(id, name)| if *id == 0 { *name } else { t(name) }).collect();
    let menu = ui::ContextMenu::new(&names.join("|"));
    menu.on_item_click(|e| {
        if let Some((id, _)) = ITEMS.get(e.index as usize).filter(|i| i.0 != 0) {
            commands::run(*id);
        }
    });
    app().win.add(&menu);
    canvas.set_context_menu(&menu);
}
