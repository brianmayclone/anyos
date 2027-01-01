// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What a shape looks like after its placeholders have been asked.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::{part, POINT, TWIP};
use libdocument::{
    Block, Colour, Document, Field, FieldKind, Letters, Lists, Object, PageSetup, Paragraph, Section, Style, StyleId, Styles,
};
use libdocument::{Length, LineHeight, Para};

use crate::ink::{Ink, Slot, Theme};
use crate::model::{Deck, Layout, LayoutId, Master, Slide};
use crate::shape::{Fill, Line, Place, RoleKind, Shadow, Shape};
use crate::text::{Anchor, Fit, Levels, LEVELS};

/// Room around a text if nothing sets it.
pub const INSET: [Length; 4] = [144 * TWIP, 72 * TWIP, 144 * TWIP, 72 * TWIP];

/// Where a list of shapes stands. Each one asks the next ones.
#[derive(Clone, Copy)]
pub enum Sheet<'a> {
    Slide(&'a Slide),
    Layout(LayoutId),
    Master(usize),
}

/// All values of a shape.
#[derive(Clone, Debug)]
pub struct Whole {
    pub place: Place,
    pub fill: Fill,
    pub line: Line,
    pub shadow: Option<Shadow>,
    pub inset: [Length; 4],
    pub anchor: Anchor,
    pub wrap: bool,
    pub fit: Fit,
    pub levels: Levels,
    pub theme: Theme,
    /// For the field with the number of the slide, from 1.
    pub number: usize,
}

/// The kind that stands for another one in layouts and masters.
fn family(kind: RoleKind) -> RoleKind {
    match kind {
        RoleKind::CentredTitle => RoleKind::Title,
        RoleKind::Date | RoleKind::Footer | RoleKind::Number | RoleKind::Header | RoleKind::Title => kind,
        _ => RoleKind::Body,
    }
}

/// The placeholder that `shape` takes its values from.
fn placeholder<'a>(shapes: &'a [Rc<Shape>], shape: &Shape, by_index: bool) -> Option<&'a Shape> {
    let role = shape.role?;
    let all = || shapes.iter().filter_map(|s| Some((&**s, s.role?)));
    let exact = all().find(|(_, r)| by_index && r.index == role.index && family(r.kind) == family(role.kind));
    exact.or_else(|| all().find(|(_, r)| r.kind == role.kind)).or_else(|| all().find(|(_, r)| family(r.kind) == family(role.kind))).map(|f| f.0)
}

impl Deck {
    fn sheets(&self, sheet: Sheet) -> (Option<&Layout>, Option<&Master>) {
        match sheet {
            Sheet::Slide(slide) => (self.layout(slide.layout).map(|l| &**l), self.master(slide.layout).map(|m| &**m)),
            Sheet::Layout(id) => (None, self.master(id).map(|m| &**m)),
            Sheet::Master(_) => (None, None),
        }
    }

    pub fn theme(&self, sheet: Sheet) -> Theme {
        let master = match sheet {
            Sheet::Slide(slide) => slide.layout.master,
            Sheet::Layout(id) => id.master,
            Sheet::Master(number) => number,
        };
        self.masters.get(master).map_or_else(Theme::default, |m| m.theme.clone())
    }

    /// The ground of a slide, layout or master.
    pub fn ground(&self, sheet: Sheet) -> Fill {
        let (layout, master) = self.sheets(sheet);
        let own = match sheet {
            Sheet::Slide(slide) => slide.ground.clone(),
            Sheet::Layout(id) => self.layout(id).and_then(|l| l.ground.clone()),
            Sheet::Master(number) => self.masters.get(number).map(|m| m.ground.clone()),
        };
        own.or_else(|| layout?.ground.clone()).or_else(|| Some(master?.ground.clone())).unwrap_or_default()
    }

    pub fn whole(&self, sheet: Sheet, shape: &Shape) -> Whole {
        let (layout, master) = self.sheets(sheet);
        let own_master = match sheet {
            Sheet::Master(number) => self.masters.get(number).map(|m| &**m),
            _ => master,
        };
        let layout = layout.and_then(|l| placeholder(&l.shapes, shape, true));
        // The layout may say more exactly what the shape is.
        let master = master.and_then(|m| placeholder(&m.shapes, layout.unwrap_or(shape), false));
        // From the shape itself to the master.
        let line = [Some(shape), layout, master];
        let chain = || line.iter().flatten();
        let texts = || chain().filter_map(|s| s.text.as_ref());

        let mut levels = self.levels.clone();
        let mut put = |above: &Levels| levels.iter_mut().zip(above).for_each(|(level, above)| {
            level.letters.put(&above.letters);
            level.para.put(&above.para);
        });
        if let Some(master) = own_master {
            put(match shape.role.map(|r| family(r.kind)) {
                Some(RoleKind::Title) => &master.title,
                Some(RoleKind::Body) => &master.body,
                _ => &master.other,
            });
        }
        line.iter().rev().flatten().filter_map(|s| s.text.as_ref()?.levels.as_ref()).for_each(|l| put(l));

        Whole {
            place: chain().find_map(|s| s.place).unwrap_or_default(),
            fill: chain().find_map(|s| s.fill.clone()).unwrap_or_default(),
            line: chain().find_map(|s| s.line.clone()).unwrap_or_default(),
            shadow: chain().find_map(|s| s.shadow).flatten(),
            inset: texts().find_map(|t| t.inset).unwrap_or(INSET),
            anchor: texts().find_map(|t| t.anchor).unwrap_or_default(),
            wrap: texts().find_map(|t| t.wrap).unwrap_or(true),
            fit: texts().find_map(|t| t.fit).unwrap_or_default(),
            levels,
            theme: self.theme(sheet),
            number: match sheet {
                Sheet::Slide(slide) => self.place_of(slide.id).map_or(1, |n| n + 1),
                _ => 1,
            },
        }
    }
}

impl Whole {
    /// The width that lines have, and the height for the text.
    pub fn room(&self) -> (Length, Length) {
        let [left, top, right, bottom] = self.inset;
        let wide = self.place.area.w - left - right;
        (if self.wrap { wide.max(POINT) } else { 150 * libdocument::length::INCH }, (self.place.area.h - top - bottom).max(0))
    }

    /// The text as a document with a single page that is as wide as the shape.
    /// Editing takes it as it is, with the colours of the theme.
    pub fn editable(&self, blocks: &[Block], lists: &Lists) -> Document {
        let mut styles = Styles { usual: Some(StyleId(0)), ..Default::default() };
        styles.letters.colour = Some(Ink::theme(Slot::Text).to_text());
        styles.letters.size = Some(36);
        for (number, level) in self.levels.iter().enumerate() {
            styles.add(Style {
                key: alloc::format!("{number}"), name: alloc::format!("{number}"), letters: level.letters.clone(), para: level.para.clone(), shown: true,
                ..Default::default()
            });
        }
        debug_assert!(styles.list.len() == LEVELS);
        let page = PageSetup {
            width: self.room().0, height: libdocument::length::LARGEST, top: 0, bottom: 0, left: 0, right: 0, header: 0, footer: 0, ..Default::default()
        };
        let body = if blocks.is_empty() { alloc::vec![Block::text("")] } else { blocks.to_vec() };
        Document { styles, lists: lists.clone(), body, section: Rc::new(Section { page, ..Default::default() }), ..Default::default() }
    }

    /// The same for the layout: colours and fonts of the theme are put in, and letters
    /// have `size` thousandths of their size.
    pub fn document(&self, blocks: &[Block], lists: &Lists, size: u32) -> Document {
        let mut document = self.editable(blocks, lists);
        self.finish(&mut document, size);
        document
    }

    /// Puts in what [`Whole::editable`] leaves open. Places in the text stay the same.
    pub fn finish(&self, document: &mut Document, size: u32) {
        let letters = |own: &mut Letters| {
            for colour in [&mut own.colour, &mut own.ground].into_iter().flatten() {
                if let Some(ink) = Ink::of_text(*colour) {
                    *colour = Colour::Rgb(ink.resolve(&self.theme));
                }
            }
            if let Some(font) = &mut own.font {
                let real = self.theme.font(font);
                if *real != **font {
                    *font = Rc::from(real);
                }
            }
            own.size = own.size.map(|s| (s as u32 * size / 1000).clamp(2, 3276) as u16);
        };
        let scaled = |length: &mut Option<Length>| *length = length.map(|l| part(l, size as i64, 1000));
        let para = |own: &mut Para| {
            scaled(&mut own.before);
            scaled(&mut own.after);
            if let Some(LineHeight::Exactly(high) | LineHeight::AtLeast(high)) = &mut own.line {
                *high = part(*high, size as i64, 1000);
            }
        };
        // An empty name stands for the font of the theme.
        document.styles.letters.font.get_or_insert_with(|| Rc::from(Theme::BODY));
        letters(&mut document.styles.letters);
        for style in &mut document.styles.list {
            letters(&mut style.letters);
            para(&mut style.para);
        }
        document.lists.shapes.iter_mut().flat_map(|s| &mut s.levels).for_each(|l| letters(&mut l.letters));
        for block in &mut document.body {
            let Block::Paragraph(shared) = block else { continue };
            let paragraph: &mut Paragraph = Rc::make_mut(shared);
            let end = paragraph.text().len();
            paragraph.format(0..end, |span| {
                if !span.own.is_empty() {
                    letters(Rc::make_mut(&mut span.own));
                }
            });
            letters(&mut paragraph.mark);
            para(&mut paragraph.own);
            for object in paragraph.objects_mut() {
                if let Object::Field(Field { kind: kind @ FieldKind::PageNumber, shown }) = object {
                    *shown = alloc::format!("{}", self.number);
                    *kind = FieldKind::Other(String::new());
                }
            }
        }
    }
}

/// The roles of a layout that a new slide gets an empty shape for.
pub fn fresh(layout: &Layout) -> Vec<Rc<Shape>> {
    let wanted = layout.shapes.iter().filter(|s| s.role.is_some_and(|r| {
        !matches!(r.kind, RoleKind::Date | RoleKind::Footer | RoleKind::Number | RoleKind::Header)
    }));
    wanted.enumerate().map(|(number, shape)| Rc::new(Shape {
        id: number as u32 + 1, name: shape.name.clone(), role: shape.role, text: Some(crate::Text::new("")), ..Default::default()
    })).collect()
}
