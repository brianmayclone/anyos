//! A group of an inspector: a title that folds it, and one line per value.

use alloc::rc::Rc;
use core::cell::Cell;

use super::amount::Range;
use super::Number;
use crate::{theme, ColorWell, Control, DropDown, Expander, Label, Toggle, View, Widget, DOCK_FILL, DOCK_RIGHT, DOCK_TOP};

/// Room for the name of a value. The rest of the line is for the control.
const CAPTION: i32 = 104;
const CONTROL: u32 = 132;
const LINE: u32 = 34;

#[derive(Clone)]
pub struct Group {
    header: Expander,
    body: View,
    rule: View,
    shown: Rc<Cell<bool>>,
}

impl Group {
    pub(super) fn new(page: &View, title: &str, open: bool, first: bool) -> Self {
        let header = Expander::new(title);
        header.set_dock(DOCK_TOP);
        header.set_size(200, 32);
        header.set_margin(4, 4, 8, 0);
        header.set_font_size(13);
        header.set_expanded(open);
        let body = View::new();
        body.set_dock(DOCK_TOP);
        body.set_auto_size(true);
        body.set_padding(16, 0, 16, 8);
        body.set_color(theme::colors().window_bg);
        body.set_visible(open);
        let rule = View::new();
        rule.set_dock(DOCK_TOP);
        rule.set_size(200, !first as u32);
        rule.set_margin(16, if first { 0 } else { 4 }, 16, 0);
        rule.set_color(theme::colors().separator);
        // It parts this group from the one before.
        page.add(&rule);
        page.add(&header);
        page.add(&body);
        let shown = Rc::new(Cell::new(true));
        let (own, still) = (body.clone(), shown.clone());
        header.on_toggled(move |event| own.set_visible(event.checked && still.get()));
        Self { header, body, rule, shown }
    }

    /// Hides the whole group if it says nothing about the selection.
    pub fn set_visible(&self, visible: bool) {
        self.shown.set(visible);
        self.header.set_visible(visible);
        self.rule.set_visible(visible);
        self.body.set_visible(visible && self.header.is_expanded());
    }

    pub fn set_open(&self, open: bool) {
        self.header.set_expanded(open);
        self.body.set_visible(open && self.shown.get());
    }

    pub fn is_open(&self) -> bool {
        self.header.is_expanded()
    }

    fn line(&self, title: &str, caption: i32) -> View {
        let line = View::new();
        line.set_dock(DOCK_TOP);
        line.set_size(200, LINE);
        let label = Label::new(title);
        label.set_position(0, 9);
        label.set_size(caption as u32 - 6, 18);
        label.set_font_size(12);
        label.set_text_color(theme::colors().text_secondary);
        line.add(&label);
        self.body.add(&line);
        line
    }

    /// The control stands behind the name of its value.
    pub fn row(&self, title: &str, control: &impl Widget) {
        let line = self.line(title, CAPTION);
        line.add(control);
        let control = Control::from_id(control.id());
        control.set_dock(DOCK_FILL);
        control.set_margin(CAPTION, 3, 0, 3);
        control.set_font_size(12);
    }

    /// The control takes the whole line.
    pub fn wide(&self, control: &impl Widget, height: u32) {
        self.body.add(control);
        let control = Control::from_id(control.id());
        control.set_dock(DOCK_TOP);
        control.set_size(200, height);
        control.set_margin(0, 4, 0, 4);
        control.set_font_size(12);
    }

    pub fn number(&self, title: &str, unit: &str, least: i32, most: i32, step: i32) -> Number {
        let number = Number::new(unit, Range { least, most, step });
        self.row(title, number.row());
        number
    }

    /// `items` are separated by `|`.
    pub fn choice(&self, title: &str, items: &str) -> DropDown {
        let choice = DropDown::new(items);
        self.row(title, &choice);
        choice
    }

    pub fn toggle(&self, title: &str) -> Toggle {
        let toggle = Toggle::new(false);
        toggle.set_dock(DOCK_RIGHT);
        toggle.set_size(40, 24);
        toggle.set_margin(0, 5, 0, 5);
        // The switch is small, so the name has more room.
        self.line(title, CAPTION + CONTROL as i32 - 48).add(&toggle);
        toggle
    }

    pub fn colour(&self, title: &str) -> ColorWell {
        let well = ColorWell::new();
        well.set_dock(DOCK_RIGHT);
        well.set_size(44, 24);
        well.set_margin(0, 5, 0, 5);
        self.line(title, CAPTION + CONTROL as i32 - 52).add(&well);
        well
    }

    /// A quiet sentence that explains something.
    pub fn note(&self, text: &str) {
        let label = Label::new(text);
        label.set_dock(DOCK_TOP);
        label.set_auto_size(true);
        label.set_font_size(12);
        label.set_margin(0, 4, 0, 4);
        label.set_text_color(theme::colors().text_secondary);
        self.body.add(&label);
    }
}
