//! Settings-like forms: titled cards with one line per value, and a footer
//! with the actions. Everything follows the width of the window.

use crate::{theme, Button, Card, Container, Divider, Label, ScrollView, TextField, Toggle, View, Widget};
use crate::{DOCK_BOTTOM, DOCK_FILL, DOCK_RIGHT, DOCK_TOP};

const CAPTION_W: i32 = 170;

/// The scrolling body of a window or a part of it. Add docked bars before.
pub fn page(win: &Container) -> View {
    scroll_page(win).1
}

/// Like [`page`], with the control that scrolls it. A page that is shown again
/// for something else should start at its top.
pub fn scroll_page(win: &Container) -> (ScrollView, View) {
    let tc = theme::colors();
    let scroll = ScrollView::new();
    scroll.set_dock(DOCK_FILL);
    scroll.set_color(tc.window_bg);
    let body = View::new();
    body.set_dock(DOCK_TOP);
    body.set_auto_size(true);
    body.set_color(tc.window_bg);
    scroll.add(&body);
    win.add(&scroll);
    (scroll, body)
}

/// A card below its caption. Hide or show both together.
pub fn section(page: &View, title: &str) -> (Label, Card) {
    let caption = note(page, title);
    caption.set_font_size(13);
    caption.set_margin(38, 12, 24, 0);
    let card = Card::new();
    card.set_dock(DOCK_TOP);
    card.set_size(400, 0);
    card.set_margin(24, 6, 24, 8);
    card.set_auto_size(true);
    page.add(&card);
    (caption, card)
}

/// Quiet explanation below a card.
pub fn note(page: &View, text: &str) -> Label {
    let label = Label::new(text);
    label.set_dock(DOCK_TOP);
    label.set_size(400, 18);
    label.set_margin(38, 0, 24, 10);
    label.set_font_size(12);
    label.set_text_color(theme::colors().text_secondary);
    page.add(&label);
    label
}

/// One line of a card. Every line but the last carries a separator.
pub fn line(card: &Card, title: &str, last: bool) -> View {
    let row = View::new();
    row.set_dock(DOCK_TOP);
    row.set_size(400, 45);
    row.set_margin(16, 0, 16, 0);
    if !last {
        let rule = Divider::new();
        rule.set_dock(DOCK_BOTTOM);
        rule.set_size(400, 1);
        row.add(&rule);
    }
    let caption = Label::new(title);
    caption.set_position(0, 14);
    caption.set_size(CAPTION_W as u32 - 8, 20);
    caption.set_font_size(13);
    caption.set_text_color(theme::colors().text);
    row.add(&caption);
    card.add(&row);
    row
}

pub fn field(card: &Card, title: &str, hint: &str, last: bool) -> TextField {
    let field = TextField::new();
    field.set_dock(DOCK_FILL);
    field.set_margin(CAPTION_W, 8, 0, 8);
    field.set_font_size(13);
    field.set_placeholder(hint);
    line(card, title, last).add(&field);
    field
}

pub fn toggle(card: &Card, title: &str, on: bool, last: bool) -> Toggle {
    let toggle = Toggle::new(on);
    toggle.set_dock(DOCK_RIGHT);
    toggle.set_size(40, 24);
    toggle.set_margin(8, 10, 0, 11);
    let row = line(card, "", last);
    row.add(&toggle);
    // The caption may use the whole line next to the small switch.
    let caption = Label::new(title);
    caption.set_dock(DOCK_FILL);
    caption.set_margin(0, 14, 0, 10);
    caption.set_font_size(13);
    caption.set_text_color(theme::colors().text);
    row.add(&caption);
    toggle
}

/// Bar for the actions at the lower edge of a window or a part of it.
pub fn footer(win: &Container) -> View {
    let bar = View::new();
    bar.set_dock(DOCK_BOTTOM);
    bar.set_size(400, 56);
    bar.set_color(theme::colors().window_bg);
    bar.set_padding(20, 0, 20, 0);
    win.add(&bar);
    bar
}

/// A button in a footer. Add the outermost one first.
pub fn action(bar: &View, title: &str, width: u32, dock: u32) -> Button {
    let button = Button::new(title);
    button.set_dock(dock);
    button.set_size(width, 30);
    button.set_margin(4, 13, 4, 13);
    bar.add(&button);
    button
}

/// Marks the one action a window is there for.
pub fn primary(button: &Button) {
    button.set_color(theme::colors().accent);
    button.set_text_color(0xFFFFFFFF);
}

/// The rest of a footer: a short message next to the buttons.
pub fn status(bar: &View) -> Label {
    let label = Label::new("");
    label.set_dock(DOCK_FILL);
    label.set_margin(8, 20, 8, 16);
    label.set_font_size(12);
    label.set_text_color(theme::colors().text_secondary);
    bar.add(&label);
    label
}

/// Look four times a second whether something has happened, at most `seconds`
/// long, and tell the outcome. The window can be used meanwhile.
pub fn until(seconds: u32, mut check: impl FnMut() -> bool + 'static, done: impl FnOnce(bool) + 'static) {
    let timer = alloc::rc::Rc::new(core::cell::Cell::new(0));
    let (own, mut left, mut done) = (timer.clone(), seconds * 4, Some(done));
    timer.set(crate::set_timer(250, move || {
        left = left.saturating_sub(1);
        let reached = check();
        if reached || left == 0 {
            crate::kill_timer(own.get());
            if let Some(done) = done.take() {
                done(reached);
            }
        }
    }));
}
