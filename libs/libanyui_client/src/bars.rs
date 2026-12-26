//! The bar of commands and the status bar of a window, with the measures of
//! the Finder. Programs use these instead of measures of their own.

use crate::{theme, Container, IconButton, IconType, Label, Toolbar, View, Widget};
use crate::{DOCK_BOTTOM, DOCK_TOP};

/// Height of the bar of commands.
pub const TOOLBAR_H: u32 = 46;
/// Height of controls inside it, such as a search field.
pub const FIELD_H: u32 = 30;
/// Height of the status bar.
pub const STATUS_H: u32 = 28;

/// The bar of commands at the top. Add it before the controls that fill the window.
pub fn toolbar(win: &Container) -> Toolbar {
    let bar = Toolbar::new();
    bar.set_dock(DOCK_TOP);
    bar.set_size(400, TOOLBAR_H);
    bar.set_color(theme::colors().toolbar_bg);
    bar.set_padding(9, 8, 9, 8);
    win.add(&bar);
    bar
}

/// The bar at the bottom that says what is shown. Fill it with [`status_text`].
pub fn status_bar(win: &Container) -> View {
    let bar = View::new();
    bar.set_dock(DOCK_BOTTOM);
    bar.set_size(400, STATUS_H);
    bar.set_color(theme::colors().card_bg);
    win.add(&bar);
    bar
}

/// One text of the status bar. Add the one with `DOCK_FILL` last.
pub fn status_text(bar: &View, dock: u32, width: u32, align: u32) -> Label {
    let label = Label::new("");
    label.set_dock(dock);
    label.set_size(width, STATUS_H);
    label.set_padding(0, 6, 0, 0);
    label.set_margin(16, 0, 16, 0);
    label.set_font_size(12);
    label.set_text_color(theme::colors().text_secondary);
    label.set_text_align(align);
    bar.add(&label);
    label
}

impl Toolbar {
    /// A command with a symbol. The tip names it, already translated.
    pub fn add_tool(&self, glyph: &str, tip: &str) -> IconButton {
        let button = self.add_icon_button("");
        button.set_size(32, FIELD_H);
        button.set_system_icon(glyph, IconType::Outline, theme::colors().text, 19);
        button.set_tooltip(tip);
        button
    }
}
