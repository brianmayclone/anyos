// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Building blocks of the panels beside a document: groups, rows, buttons that stay
//! pressed, numbers. Call [`connect`] before the first one is made.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use ui::{IconType, Widget};

struct Program {
    run: Cell<fn(u32)>,
    focus: Cell<fn()>,
}
// There is one thread.
unsafe impl Sync for Program {}
static PROGRAM: Program = Program { run: Cell::new(|_| {}), focus: Cell::new(|| {}) };

/// How buttons run a command, and how the document gets the keys back.
pub fn connect(run: fn(u32), focus: fn()) {
    PROGRAM.run.set(run);
    PROGRAM.focus.set(focus);
}

pub const MARGIN: i32 = 14;
/// Width of what stands in a row.
pub const ROOM: u32 = 246;
const ROW: u32 = 36;

/// What the colour of a control stands for.
#[derive(Clone, Copy)]
pub enum Role {
    Ground,
    Text,
    Quiet,
    /// A symbol, marked or not.
    Icon(&'static str, bool),
    /// The cross that takes a colour away.
    Cross,
}

struct Painted(RefCell<Vec<(u32, Role)>>);
// There is one thread.
unsafe impl Sync for Painted {}
static PAINTED: Painted = Painted(RefCell::new(Vec::new()));

/// Gives a control its colour, now and whenever the user changes between light and dark.
pub fn paint(control: &impl Widget, role: Role) {
    let mut all = PAINTED.0.borrow_mut();
    match all.iter_mut().find(|p| p.0 == control.id()) {
        Some(known) => known.1 = role,
        None => all.push((control.id(), role)),
    }
    colour(control.id(), role);
}

pub fn repaint() {
    PAINTED.0.borrow().iter().for_each(|(id, role)| colour(*id, *role));
}

fn colour(id: u32, role: Role) {
    let tc = ui::theme::colors();
    let control = ui::Control::from_id(id);
    match role {
        Role::Ground => control.set_color(tc.sidebar_bg),
        Role::Text => control.set_text_color(tc.text),
        Role::Quiet => control.set_text_color(tc.text_secondary),
        Role::Icon(glyph, on) => ui::IconButton::from_id(id).set_system_icon(glyph, IconType::Outline, if on { tc.accent } else { tc.text }, 18),
        Role::Cross => ui::IconButton::from_id(id).set_system_icon("x", IconType::Outline, tc.text_secondary, 16),
    }
}

/// A page of the inspector that scrolls in a low window.
pub fn page(panel: &ui::View) -> (ui::ScrollView, ui::View) {
    let (scroll, body) = ui::form::scroll_page(panel);
    paint(&scroll, Role::Ground);
    paint(&body, Role::Ground);
    (scroll, body)
}

/// A part of a page with a title.
pub fn group(page: &ui::View, title: &str) -> ui::View {
    let group = ui::View::new();
    group.set_dock(ui::DOCK_TOP);
    group.set_auto_size(true);
    paint(&group, Role::Ground);
    let head = ui::Label::new(t(title));
    head.set_dock(ui::DOCK_TOP);
    head.set_size(ROOM, 20);
    head.set_margin(MARGIN, 10, MARGIN, 4);
    head.set_font_size(12);
    paint(&head, Role::Quiet);
    group.add(&head);
    page.add(&group);
    group
}

pub fn row(group: &ui::View) -> ui::View {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(ROOM + 2 * MARGIN as u32, ROW);
    paint(&row, Role::Ground);
    group.add(&row);
    row
}

pub fn place(row: &ui::View, control: &impl Widget, x: i32, width: u32) {
    let own = ui::Control::from_id(control.id());
    own.set_position(MARGIN + x, 3);
    own.set_size(width, 28);
    row.add(control);
}

/// A name on the left. The control beside it begins at `CONTROL`.
pub fn caption(row: &ui::View, text: &str) {
    let label = ui::Label::new(t(text));
    label.set_position(MARGIN, 9);
    label.set_size(CONTROL as u32 - 6, 18);
    label.set_font_size(13);
    paint(&label, Role::Text);
    label.set_tooltip(t(text));
    row.add(&label);
}

pub const CONTROL: i32 = 122;
pub const CONTROL_W: u32 = ROOM - CONTROL as u32;

pub fn choice(row: &ui::View, items: &[&str], x: i32, width: u32, chosen: impl Fn(usize) + 'static) -> Choice {
    let names: Vec<&str> = items.iter().map(|i| t(i)).collect();
    let control = ui::DropDown::new(&names.join("|"));
    place(row, &control, x, width);
    control.on_selection_changed(move |e| chosen(e.index as usize));
    Choice { control, shown: Cell::new(u32::MAX) }
}

/// A list that opens. Nothing is chosen if the selection has several values.
pub struct Choice {
    pub control: ui::DropDown,
    shown: Cell<u32>,
}

impl Choice {
    pub fn show(&self, index: Option<usize>) {
        let index = index.map_or(u32::MAX, |i| i as u32);
        if self.shown.replace(index) != index || self.control.selected_index() != index {
            self.control.set_selected_index(index);
        }
    }

    pub fn set_items(&self, items: &str) {
        self.control.set_items(items);
        self.shown.set(u32::MAX - 1);
    }
}

/// A button that is marked while its property is set.
pub struct Mark {
    button: ui::IconButton,
    glyph: &'static str,
    on: Cell<bool>,
}

pub fn mark(row: &ui::View, x: i32, glyph: &'static str, tip: &str, id: u32) -> Mark {
    let button = ui::IconButton::new("");
    button.set_flat_style(true);
    button.set_tooltip(t(tip));
    place(row, &button, x, 32);
    button.on_click(move |_| (PROGRAM.run.get())(id));
    paint(&button, Role::Icon(glyph, false));
    Mark { button, glyph, on: Cell::new(false) }
}

impl Mark {
    pub fn show(&self, on: bool) {
        if self.on.replace(on) != on {
            paint(&self.button, Role::Icon(self.glyph, on));
        }
    }
}

/// A number with a decimal place. It is taken over with Return and when the field is left.
pub struct Number {
    field: ui::TextField,
    slot: usize,
}

struct Slot {
    id: u32,
    shown: String,
    accept: Box<dyn Fn(f64)>,
}

struct Slots(RefCell<Vec<Slot>>);
// There is one thread.
unsafe impl Sync for Slots {}
static SLOTS: Slots = Slots(RefCell::new(Vec::new()));

pub fn number(row: &ui::View, x: i32, width: u32, accept: impl Fn(f64) + 'static) -> Number {
    let field = ui::TextField::new();
    place(row, &field, x, width);
    let mut slots = SLOTS.0.borrow_mut();
    slots.push(Slot { id: field.id(), shown: String::new(), accept: Box::new(accept) });
    let slot = slots.len() - 1;
    field.on_submit(move |_| {
        take(slot);
        (PROGRAM.focus.get())();
    });
    field.on_blur_raw(left, slot as u64);
    Number { field, slot }
}

extern "C" fn left(_: u32, _: u32, slot: u64) {
    take(slot as usize);
}

/// A command does not wait until a field is left.
pub fn take_all() {
    let count = SLOTS.0.borrow().len();
    (0..count).for_each(take);
}

/// Hands on what was typed, if it is another number.
fn take(slot: usize) {
    let mut slots = SLOTS.0.borrow_mut();
    let Some(own) = slots.get_mut(slot) else { return };
    let mut buffer = [0u8; 32];
    let length = ui::Control::from_id(own.id).get_text(&mut buffer) as usize;
    let text = core::str::from_utf8(&buffer[..length.min(32)]).unwrap_or("").trim();
    if text == own.shown {
        return;
    }
    let number: String = text.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '-' | ',' | '.')).collect();
    match number.replace(',', ".").parse::<f64>() {
        Ok(value) if value.is_finite() => {
            own.shown = text.into();
            (own.accept)(value);
        }
        _ => ui::Control::from_id(own.id).set_text(&own.shown),
    }
}

impl Number {
    /// `unit` is written behind it. Several values leave the field empty.
    pub fn show(&self, value: Option<f64>, unit: &str) {
        let text = value.map_or(String::new(), |value| {
            let hundredths = (value.abs() * 100. + 0.5) as i64;
            let sign = if value < 0. && hundredths > 0 { "-" } else { "" };
            let (whole, rest) = (hundredths / 100, hundredths % 100);
            let point = if anyos_std::i18n::decimal(5).contains(',') { ',' } else { '.' };
            let rest = match rest {
                0 => String::new(),
                r if r % 10 == 0 => format!("{point}{}", r / 10),
                r => format!("{point}{r:02}"),
            };
            format!("{sign}{whole}{rest} {unit}")
        });
        if self.field.has_focus() {
            return;
        }
        let mut slots = SLOTS.0.borrow_mut();
        if slots[self.slot].shown != text {
            self.field.set_text(&text);
            slots[self.slot].shown = text;
        }
    }
}

pub fn well(row: &ui::View, title: &str, palette: ui::Palette, chosen: impl Fn(u32) + 'static) -> Well {
    let well = ui::ColorWell::new();
    place(row, &well, CONTROL, 48);
    well.on_color_chosen(t(title), palette, move |colour| chosen(colour & 0xFF_FFFF));
    Well { well, shown: Cell::new(u32::MAX) }
}

/// Takes the colour of a well away again.
pub fn cross(row: &ui::View, tip: &str, clear: impl Fn() + 'static) {
    let cross = ui::IconButton::new("");
    cross.set_flat_style(true);
    paint(&cross, Role::Cross);
    cross.set_tooltip(t(tip));
    place(row, &cross, CONTROL + 54, 28);
    cross.on_click(move |_| clear());
}

pub struct Well {
    well: ui::ColorWell,
    shown: Cell<u32>,
}

impl Well {
    pub fn show(&self, colour: u32) {
        if self.shown.replace(colour) != colour {
            self.well.set_selected_color(0xFF00_0000 | colour);
        }
    }

    /// An empty frame. 0 would stand for the first colour of the control.
    pub fn show_none(&self) {
        const NOTHING: u32 = 0x01FF_FFFF;
        if self.shown.replace(NOTHING) != NOTHING {
            self.well.set_selected_color(NOTHING);
        }
    }
}

pub fn switch(group: &ui::View, title: &str, set: impl Fn(bool) + 'static) -> Switch {
    let row = row(group);
    let label = ui::Label::new(t(title));
    label.set_position(MARGIN, 9);
    label.set_size(ROOM - 50, 18);
    label.set_font_size(13);
    paint(&label, Role::Text);
    row.add(&label);
    let toggle = ui::Toggle::new(false);
    toggle.set_position(MARGIN + ROOM as i32 - 40, 6);
    toggle.set_size(40, 24);
    toggle.on_checked_changed(move |e| set(e.checked));
    row.add(&toggle);
    Switch { toggle, shown: Cell::new(None) }
}

pub struct Switch {
    toggle: ui::Toggle,
    shown: Cell<Option<bool>>,
}

impl Switch {
    pub fn show(&self, on: bool) {
        if self.shown.replace(Some(on)) != Some(on) || (self.toggle.get_state() != 0) != on {
            self.toggle.set_state(on as u32);
        }
    }
}

/// A plain button for something that is not a property.
pub fn action(row: &ui::View, x: i32, glyph: &'static str, tip: &str, id: u32) {
    mark(row, x, glyph, tip, id);
}
