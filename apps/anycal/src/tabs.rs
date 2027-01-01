//! The sheets at the bottom of the window.
use crate::{app, changed, moved, question, ui, writing};
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libsheet::{SheetId, Workbook};

pub struct Tabs {
    bar: ui::TabBar,
    menu: ui::ContextMenu,
    /// The sheets that are not hidden, as they stand in the bar
    sheets: Vec<SheetId>,
    names: String,
    active: usize,
}

impl Tabs {
    pub fn new(win: &ui::Window) -> Self {
        let bar = ui::TabBar::new("");
        bar.set_dock(ui::DOCK_BOTTOM);
        bar.set_size(400, 32);
        win.add(&bar);
        let menu = ui::ContextMenu::new(&[t("Rename..."), t("Move Left"), t("Move Right"), "-", t("Delete Sheet")].join("|"));
        win.add(&menu);
        bar.set_context_menu(&menu);
        Tabs { bar, menu, sheets: Vec::new(), names: String::new(), active: usize::MAX }
    }
}

pub fn connect() {
    let tabs = &app().tabs;
    tabs.bar.on_active_changed(|e| {
        let a = app();
        let Some(&sheet) = a.tabs.sheets.get(e.index as usize) else { return };
        if sheet == a.sheet {
            return back_to_cells();
        }
        // A formula can take cells of another sheet
        writing::read_cursor();
        if a.writing.is_some() && !writing::wants_cell() && !writing::finish() {
            a.tabs.bar.set_state(a.tabs.active as u32);
            return;
        }
        a.tabs.active = e.index as usize;
        show(sheet);
        back_to_cells();
    });
    tabs.bar.on_new_tab(add);
    tabs.bar.on_double_click(|_| rename(app().sheet));
    tabs.menu.on_item_click(|e| {
        let a = app();
        let pressed = a.tabs.bar.pressed_tab().and_then(|n| a.tabs.sheets.get(n).copied()).unwrap_or(a.sheet);
        if !writing::finish() {
            return;
        }
        match e.index {
            0 => rename(pressed),
            1 => shift(pressed, false),
            2 => shift(pressed, true),
            4 => delete(pressed),
            _ => {}
        }
    });
}

/// Keys belong to the cells again after a click into the bar. A formula that is being
/// written keeps its field.
fn back_to_cells() {
    let a = app();
    if a.writing.is_none() {
        a.board.canvas.focus();
    }
}

/// Shows another sheet.
pub fn show(sheet: SheetId) {
    let a = app();
    if sheet == a.sheet {
        return;
    }
    let Some(to) = a.doc.book().sheet(sheet) else { return };
    a.board.switch(Some(a.sheet.0), to);
    a.sheet = sheet;
    a.board.home = None;
    moved();
}

/// To the next or the last sheet.
pub fn step(forward: bool) {
    let a = app();
    let at = a.tabs.sheets.iter().position(|s| *s == a.sheet).unwrap_or(0);
    let to = if forward { at + 1 } else { at.wrapping_sub(1) };
    if let Some(&sheet) = a.tabs.sheets.get(to) {
        if writing::finish() {
            show(sheet);
        }
    }
}

fn free_name(book: &Workbook) -> String {
    (1u32..).map(|n| tf("Sheet {}", &[&n])).find(|name| book.sheet_named(name).is_none()).unwrap_or_default()
}

pub fn add() {
    let a = app();
    if !writing::finish() {
        return;
    }
    let name = free_name(a.doc.book());
    if let Some(sheet) = a.doc.add_sheet(&name) {
        show(sheet);
        changed();
    }
    a.board.canvas.focus();
}

fn rename(sheet: SheetId) {
    let a = app();
    let Some(name) = a.doc.book().sheet(sheet).map(|s| s.name()) else { return };
    question::line(t("Rename Sheet"), name, t("Rename"), move |name| {
        let book = app().doc.book();
        if !Workbook::name_fits(name) {
            question::complain(t("A name has 1 to 31 characters and none of these: [ ] : * ? / \\"));
            return false;
        }
        if book.sheet_named(name).is_some_and(|s| s.id() != sheet) || !app().doc.rename_sheet(sheet, name) {
            question::complain(t("Another sheet has this name already."));
            return false;
        }
        changed();
        true
    });
}

fn shift(sheet: SheetId, right: bool) {
    let a = app();
    // Over hidden sheets too, so the place is the one of the neighbour in the bar
    let at = a.tabs.sheets.iter().position(|s| *s == sheet).unwrap_or(0);
    let neighbour = if right { at + 1 } else { at.wrapping_sub(1) };
    let place = a.tabs.sheets.get(neighbour).and_then(|n| a.doc.book().sheets().iter().position(|s| s.id() == *n));
    if let Some(place) = place {
        a.doc.move_sheet(sheet, place);
        changed();
    }
}

fn delete(sheet: SheetId) {
    let a = app();
    if a.tabs.sheets.len() < 2 {
        return question::complain(t("A workbook needs at least one sheet."));
    }
    let run = move || {
        let a = app();
        let at = a.tabs.sheets.iter().position(|s| *s == sheet).unwrap_or(0);
        let next = a.tabs.sheets.get(at + 1).or(a.tabs.sheets.get(at.wrapping_sub(1))).copied();
        if let Some(next) = next.filter(|_| sheet == a.sheet) {
            show(next);
        }
        a.doc.delete_sheet(sheet);
        changed();
    };
    let Some(old) = a.doc.book().sheet(sheet) else { return };
    if old.used().is_none() {
        return run();
    }
    question::ask(&tf("Delete the sheet {}?", &[&old.name()]), t("Formulas on other sheets lose what they take from it."), &[t("Delete Sheet"), t("Cancel")], move |answer| {
        if answer == 0 {
            run();
        }
    });
}

pub fn refresh() {
    let a = app();
    let shown = a.doc.book().sheets().iter().filter(|s| !s.hidden || s.id() == a.sheet);
    let mut names = Vec::new();
    a.tabs.sheets.clear();
    for sheet in shown {
        a.tabs.sheets.push(sheet.id());
        // The bar takes its names with this sign between them
        names.push(sheet.name().replace('|', "¦"));
    }
    let names = names.join("|");
    if names != a.tabs.names {
        a.tabs.bar.set_text(&names);
        a.tabs.names = names;
        a.tabs.active = usize::MAX;
    }
    let active = a.tabs.sheets.iter().position(|s| *s == a.sheet).unwrap_or(0);
    if active != a.tabs.active {
        a.tabs.bar.set_state(active as u32);
        a.tabs.active = active;
    }
}
