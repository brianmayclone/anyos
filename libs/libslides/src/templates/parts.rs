// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What all templates have in common: places, levels of texts, placeholders.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::{points, INCH};
use libdocument::list::{Level as ListLevel, ListShape, NumberKind};
use libdocument::{Align, Field, FieldKind, Item, Length, Letters, LineHeight, Object, Para, Paragraph, Span};

use crate::ink::{Ink, Slot, Theme};
use crate::model::{Deck, Layout, LayoutKind};
use crate::shape::{Fill, Kind, Line, Outline, Place, Role, RoleKind, Shape};
use crate::text::{Anchor, Fit, Level, Levels, Text, LEVELS};

/// Hundredths of an inch, as all places here are written.
pub const fn at(hundredths: i64) -> Length {
    hundredths * INCH / 100
}
pub const fn place(x: i64, y: i64, w: i64, h: i64) -> (Length, Length, Length, Length) {
    (at(x), at(y), at(w), at(h))
}
pub fn boxed((x, y, w, h): (Length, Length, Length, Length)) -> Place {
    Place::new(x, y, w, h)
}

/// The list with the bullets of all body texts.
pub fn bullets(deck: &mut Deck) -> usize {
    let level = |n: usize| ListLevel {
        left: at(28) + n as Length * at(36), first: -at(28),
        letters: Letters { colour: Some(Ink::theme(Slot::Accent1).to_text()), ..Default::default() },
        ..ListLevel::new(NumberKind::Bullet, if n % 2 == 0 { "•" } else { "–" }, n)
    };
    deck.lists.add(ListShape { levels: (0..LEVELS).map(level).collect() })
}

pub fn base() -> Levels {
    core::array::from_fn(|_| Level {
        letters: Letters { font: Some(Rc::from(Theme::BODY)), size: Some(36), colour: Some(Ink::theme(Slot::Text).to_text()), ..Default::default() },
        para: Para { line: Some(LineHeight::Factor(240)), ..Default::default() },
    })
}

/// Sizes in points, from the first level down.
pub fn body(list: usize) -> Levels {
    core::array::from_fn(|n| Level {
        letters: Letters { size: Some([26, 22, 20, 18, 18, 18, 18, 18, 18][n] * 2), ..Default::default() },
        para: Para {
            item: Some(Some(Item { list, level: n as u8 })), before: Some(points(if n == 0 { 10 } else { 5 })), line: Some(LineHeight::Factor(252)),
            ..Default::default()
        },
    })
}

pub fn title(size: u16, bold: bool) -> Levels {
    let mut all = Levels::default();
    all[0] = Level {
        letters: Letters { font: Some(Rc::from(Theme::HEADING)), size: Some(size * 2), bold: Some(bold), ..Default::default() },
        para: Para { line: Some(LineHeight::Factor(216)), ..Default::default() },
    };
    all
}

/// The look of a first level, for a placeholder that differs from the master.
pub fn first(size: u16, ink: Option<Ink>, align: Option<Align>) -> Rc<Levels> {
    let mut all = Levels::default();
    all[0] = Level {
        letters: Letters { size: Some(size * 2), colour: ink.map(|i| i.to_text()), ..Default::default() },
        para: Para { align, ..Default::default() },
    };
    Rc::new(all)
}

/// The same without a bullet.
pub fn plain(size: u16, ink: Option<Ink>, align: Option<Align>) -> Rc<Levels> {
    let mut all = first(size, ink, align);
    let para = &mut Rc::make_mut(&mut all)[0].para;
    // Without a bullet the second line begins below the first one.
    (para.item, para.left, para.first) = (Some(None), Some(0), Some(0));
    all
}

pub struct Maker {
    next: u32,
    pub shapes: Vec<Rc<Shape>>,
}

impl Maker {
    pub fn new() -> Self {
        Self { next: 1, shapes: Vec::new() }
    }

    fn add(&mut self, shape: Shape) {
        self.shapes.push(Rc::new(Shape { id: self.next, ..shape }));
        self.next += 1;
    }

    pub fn hold(mut self, name: &str, kind: RoleKind, index: u32, area: Option<(Length, Length, Length, Length)>, text: Text) -> Self {
        self.add(Shape { name: String::from(name), role: Some(Role { kind, index }), place: area.map(boxed), text: Some(text), ..Default::default() });
        self
    }

    /// A plain area of the design.
    pub fn block(self, area: (Length, Length, Length, Length), fill: Fill) -> Self {
        self.form("rect", area, fill)
    }

    pub fn form(mut self, name: &str, area: (Length, Length, Length, Length), fill: Fill) -> Self {
        self.add(Shape { name: String::from("Design"), place: Some(boxed(area)), kind: Kind::Form(Outline::named(name)), fill: Some(fill), ..Default::default() });
        self
    }

    pub fn rule(mut self, area: (Length, Length, Length, Length), ink: Ink, width: Length) -> Self {
        let line = Line { ink: Some(ink), width, ..Default::default() };
        self.add(Shape { name: String::from("Design"), place: Some(boxed(area)), kind: Kind::Line(Outline::named("line")), line: Some(line), ..Default::default() });
        self
    }

    /// Date, footer and number in one row.
    pub fn foot(self, quiet: Ink, y: i64) -> Self {
        let text = |align, field: Option<FieldKind>| {
            let mut paragraph = Paragraph::default();
            if let Some(kind) = field {
                paragraph.push_object(Object::Field(Field { kind, shown: String::new() }), Span::default());
            }
            Text { blocks: alloc::vec![libdocument::Block::Paragraph(Rc::new(paragraph))], levels: Some(first(11, Some(quiet), Some(align))), anchor: Some(Anchor::Middle), ..Default::default() }
        };
        self.hold("Date", RoleKind::Date, 10, Some(place(83, y, 300, 35)), text(Align::Left, None))
            .hold("Footer", RoleKind::Footer, 11, Some(place(433, y, 467, 35)), text(Align::Centre, None))
            .hold("Number", RoleKind::Number, 12, Some(place(950, y, 300, 35)), text(Align::Right, Some(FieldKind::PageNumber)))
    }
}

pub fn text(levels: Option<Rc<Levels>>, anchor: Option<Anchor>) -> Text {
    Text { levels, anchor, ..Text::new("") }
}

/// A text that becomes smaller when it is too long.
pub fn fitting(anchor: Anchor) -> Text {
    Text { anchor: Some(anchor), fit: Some(Fit::Shrink), ..Text::new("") }
}

pub fn layout(name: &str, kind: LayoutKind, ground: Option<Fill>, with_master: bool, shapes: Maker) -> Rc<Layout> {
    Rc::new(Layout { name: String::from(name), kind, ground, shapes: shapes.shapes, with_master, kept: Vec::new() })
}
