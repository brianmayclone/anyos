//! The bar to find and replace, below the formula bar.
use crate::{app, changed, keys, question, ui};
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libsheet::{edit::{self, Query}, At};

const HEIGHT: u32 = 40;

pub struct FindBar {
    bar: ui::View,
    query: ui::SearchField,
    with: ui::TextField,
    count: ui::Label,
    pub open: bool,
}

impl FindBar {
    pub fn new(win: &ui::Window) -> Self {
        let bar = ui::View::new();
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(700, HEIGHT);
        bar.set_padding(9, 5, 9, 5);
        bar.set_visible(false);
        let query = ui::SearchField::new();
        query.set_placeholder(t("Find"));
        query.set_dock(ui::DOCK_LEFT);
        query.set_size(190, 30);
        bar.add(&query);
        let tool = |glyph: &str, tip: &str, run: fn()| {
            let button = ui::IconButton::new("");
            button.set_flat_style(true);
            button.set_system_icon(glyph, ui::IconType::Outline, ui::theme::colors().text, 18);
            button.set_tooltip(t(tip));
            button.set_dock(ui::DOCK_LEFT);
            button.set_size(32, 30);
            button.on_click(move |_| run());
            bar.add(&button);
            button
        };
        tool("arrow-up", "Previous match (Shift+Enter)", || step(true)).set_margin(6, 0, 0, 0);
        tool("arrow-down", "Next match (Enter)", || step(false));
        let count = ui::Label::new("");
        count.set_dock(ui::DOCK_LEFT);
        count.set_size(104, 30);
        count.set_margin(8, 7, 0, 0);
        count.set_font_size(12);
        bar.add(&count);
        let with = ui::TextField::new();
        with.set_placeholder(t("Replace with"));
        with.set_dock(ui::DOCK_LEFT);
        with.set_size(150, 30);
        bar.add(&with);
        for (text, run) in [("Replace", replace as fn()), ("Replace All", replace_all)] {
            let button = ui::Button::new(t(text));
            button.set_dock(ui::DOCK_LEFT);
            button.set_margin(8, 0, 0, 0);
            button.set_size(ui::measure_text(t(text), 0, 13).0 + 28, 30);
            button.on_click(move |_| run());
            bar.add(&button);
        }
        tool("x", "Close", close).set_dock(ui::DOCK_RIGHT);
        win.add(&bar);
        query.on_text_changed(|_| tell(None));
        query.on_submit(|_| step(ui::get_modifiers() & ui::MOD_SHIFT != 0));
        with.on_submit(|_| replace());
        let bar = FindBar { bar, query, with, count, open: false };
        bar.colours();
        bar
    }
    pub fn colours(&self) {
        let c = ui::theme::colors();
        self.bar.set_color(c.toolbar_bg);
        self.count.set_text_color(c.text_secondary);
    }
    pub fn has_focus(&self) -> bool {
        self.query.has_focus() || self.with.has_focus()
    }
    fn query(&self) -> Query {
        let mut buffer = [0u8; 1024];
        let length = (self.query.get_text(&mut buffer) as usize).min(buffer.len());
        Query { text: String::from(core::str::from_utf8(&buffer[..length]).unwrap_or("")), ..Query::default() }
    }
}

pub fn open() {
    let a = app();
    a.find.open = true;
    a.find.bar.set_visible(true);
    a.find.query.focus();
    tell(None);
}

pub fn close() {
    let a = app();
    a.find.open = false;
    a.find.bar.set_visible(false);
    a.board.canvas.focus();
}

fn matches() -> Vec<At> {
    let a = app();
    edit::find(a.doc.book(), a.sheet(), &a.find.query(), a.grammar, a.language)
}

/// How many there are, and the number of the one that is selected.
fn tell(at: Option<(usize, usize)>) {
    let a = app();
    let text = match at {
        Some((n, count)) => tf("{} of {}", &[&n, &count]),
        None if a.find.query().text.is_empty() => String::new(),
        None => match matches().len() {
            0 => t("Not found").into(),
            count => tf("{} found", &[&count]),
        },
    };
    a.find.count.set_text(&text);
}

fn step(back: bool) {
    let found = matches();
    let now = app().active();
    let next = if back { found.iter().rposition(|at| *at < now).or(found.len().checked_sub(1)) } else { found.iter().position(|at| *at > now).or((!found.is_empty()).then_some(0)) };
    let Some(n) = next else { return tell(None) };
    keys::to(found[n], false);
    tell(Some((n + 1, found.len())));
}

/// Changes the selected cell if it is one of them, and goes on.
fn replace() {
    let a = app();
    let at = a.active();
    if matches().contains(&at) {
        a.doc.replace(a.sheet, &[at], &a.find.query(), &question::read(&a.find.with), a.grammar);
        changed();
    }
    step(false);
}

fn replace_all() {
    let a = app();
    let found = matches();
    let count = a.doc.replace(a.sheet, &found, &a.find.query(), &question::read(&a.find.with), a.grammar);
    changed();
    a.find.count.set_text(&if count == 0 { t("Not found").into() } else { tf("{} replaced", &[&count]) });
}
