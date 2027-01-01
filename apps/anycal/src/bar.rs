//! The bar of commands, and below it the name of the cell and its formula.
use core::sync::atomic::{AtomicBool, Ordering};
use crate::{app, commands, menu, question, ui, writing};
use alloc::{string::{String, ToString}, vec::Vec};
use anyos_std::i18n::t;
use libsheet::{formula, style::Underline, Style};

const HEIGHT: u32 = 38;

/// A button that is marked while the active cell has this look.
struct Toggle {
    button: ui::IconButton,
    glyph: &'static str,
    is: fn(&Style) -> bool,
    on: bool,
}

pub struct Bar {
    toggles: Vec<Toggle>,
    undo: ui::IconButton,
    redo: ui::IconButton,
    name: ui::TextField,
    pub formula: ui::TextField,
    /// Keeps the button of the inspector at the right
    space: ui::View,
    /// Everything else in the bar, in pixels
    used: u32,
    shown: (String, String),
}

/// Marks a button that is on, quietly, so that the cells stay the first thing to see.
pub fn mark(button: &ui::IconButton, glyph: &str, on: bool) {
    let c = ui::theme::colors();
    button.set_color(if on { c.control_hover } else { 0 });
    button.set_system_icon(glyph, ui::IconType::Outline, if on { c.accent } else { c.text }, 19);
}

impl Bar {
    pub fn new(win: &ui::Window) -> Self {
        let bar = ui::bars::toolbar(win);
        // The margins, two lines, the space and every button with their gaps
        let used = core::cell::Cell::new(18 + 2 * 5 + 4);
        let tool = |glyph: &str, tip: &str, id: u32| {
            used.set(used.get() + 36);
            let button = bar.add_tool(glyph, t(tip));
            button.on_click(move |_| commands::run(id));
            button
        };
        let undo = tool("arrow-back-up", "Undo", menu::UNDO);
        let redo = tool("arrow-forward-up", "Redo", menu::REDO);
        bar.add_separator();
        let mut toggles = Vec::new();
        let mut toggle = |glyph: &'static str, tip: &str, id: u32, is: fn(&Style) -> bool| {
            toggles.push(Toggle { button: tool(glyph, tip, id), glyph, is, on: false });
        };
        toggle("bold", "Bold (Ctrl+B)", menu::BOLD, |s| s.font.bold);
        toggle("italic", "Italic (Ctrl+I)", menu::ITALIC, |s| s.font.italic);
        toggle("underline", "Underline (Ctrl+U)", menu::UNDERLINE, |s| s.font.underline != Underline::None);
        bar.add_separator();
        tool("sum", "Sum", menu::SUM);
        tool("sort-ascending", "Sort Ascending", menu::SORT_UP);
        tool("filter", "Filter", menu::FILTER);
        tool("chart-bar", "Chart", menu::CHART);
        let space = ui::View::new();
        space.set_size(10, 10);
        bar.add(&space);
        tool("layout-sidebar-right", "Inspector", menu::INSPECTOR);

        let c = ui::theme::colors();
        let line = ui::View::new();
        line.set_dock(ui::DOCK_TOP);
        line.set_size(400, HEIGHT);
        line.set_color(c.toolbar_bg);
        line.set_padding(9, 4, 9, 4);
        let name = ui::TextField::new();
        name.set_dock(ui::DOCK_LEFT);
        name.set_size(110, ui::bars::FIELD_H);
        name.set_tooltip(t("Cell or area to go to"));
        line.add(&name);
        let formula = ui::TextField::new();
        formula.set_dock(ui::DOCK_FILL);
        formula.set_margin(8, 0, 0, 0);
        formula.set_size(300, ui::bars::FIELD_H);
        formula.set_placeholder(t("Value or formula, such as =A1+B1"));
        formula.set_capture_tab(true);
        line.add(&formula);
        win.add(&line);
        Bar { toggles, undo, redo, name, formula, space, used: used.get(), shown: Default::default() }
    }

    /// For a window of this width.
    pub fn fit(&self, width: u32) {
        self.space.set_size(width.saturating_sub(self.used).max(1), 10);
    }
}

/// The field for the cell just got the keys.
static ENTERED: AtomicBool = AtomicBool::new(false);

extern "C" fn entered(_: u32, _: u32, _: u64) {
    ENTERED.store(true, Ordering::Relaxed);
}
/// The first click selects everything, so that typing replaces it. What was selected with the
/// mouse stays.
extern "C" fn clicked(_: u32, _: u32, _: u64) {
    let name = &app().bar.name;
    if ENTERED.swap(false, Ordering::Relaxed) && name.selection().is_none_or(|(start, end)| start == end) {
        name.select_all();
    }
}

pub fn connect() {
    let a = app();
    a.bar.name.on_submit(|_| go());
    a.bar.name.on_focus_raw(entered, 0);
    a.bar.name.on_mouse_up_raw(clicked, 0);
    a.bar.formula.on_text_changed(|_| writing::typed(true));
    a.board.field.on_text_changed(|_| writing::typed(false));
}

/// Goes to the cell, the area or the name in the field.
fn go() {
    let a = app();
    let text = question::read(&a.bar.name);
    let text = text.trim();
    let book = a.doc.book();
    let named = || {
        let name = book.names.iter().filter(|n| n.sheet.is_none_or(|s| s == a.sheet)).find(|n| n.name.to_lowercase() == text.to_lowercase())?;
        let (sheet, area) = name.formula.tree()?.area()?;
        Some((sheet.unwrap_or(a.sheet), area))
    };
    let found = formula::read_area(book, a.sheet, text, a.grammar).or_else(named);
    let Some((sheet, area)) = found else {
        a.bar.shown.0.clear();
        refresh();
        return question::complain(t("There is no cell and no name like this."));
    };
    if !writing::finish() {
        return;
    }
    if sheet != a.sheet {
        crate::tabs::show(sheet);
    }
    a.board.selection = libsheetview::Selection::area(libsheetview::select::whole(a.sheet(), area));
    a.board.reveal(area.first);
    a.board.canvas.focus();
    crate::moved();
}

pub fn refresh() {
    let a = app();
    let last = a.board.selection.last();
    let single = a.board.selection.is_single(a.sheet());
    let name = if single { a.active().to_string() } else { last.to_string() };
    if name != a.bar.shown.0 {
        a.bar.name.set_text(&name);
        a.bar.shown.0 = name;
    }
    if a.writing.is_none() {
        let text = a.doc.typed(a.sheet, a.active(), a.grammar);
        // The field may hold something else after Escape
        if text != a.bar.shown.1 || question::read(&a.bar.formula) != text {
            a.bar.formula.set_text(&text);
            a.bar.shown.1 = text;
        }
    }
    let style = a.style().clone();
    for toggle in &mut a.bar.toggles {
        let on = (toggle.is)(&style);
        if toggle.on != on {
            toggle.on = on;
            mark(&toggle.button, toggle.glyph, on);
        }
    }
    a.bar.undo.set_enabled(a.doc.can_undo());
    a.bar.redo.set_enabled(a.doc.can_redo());
}
