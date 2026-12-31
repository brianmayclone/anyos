// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lays out parts that do not know about pages: paragraphs, cells, headers, notes.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::line::{Broken, Facts, Prepared, Room};
use super::measure::{Measure, Rect};
use super::page::{Address, Item, Strip};
use crate::format::{Border, Borders, Colour, Shape, Shift};
use crate::length::Length;
use crate::list::{After, Level, NumberKind, Numbers};
use crate::model::{Block, Document, Float, From, NoteKind, Object, Picture, Spot, Wrap};
use crate::text::{Paragraph, OBJECT};

/// A paragraph as it was laid out the last time. It holds the paragraph, so its
/// address in memory belongs to nothing else.
pub struct Known {
    paragraph: Rc<Paragraph>,
    marker: Option<String>,
    shape: Rc<Shape>,
    broken: Rc<Broken>,
}

/// By the address of the paragraph and the width.
pub type Cache = BTreeMap<(usize, Length), Known>;

pub struct Builder<'a> {
    pub document: &'a Document,
    pub measure: &'a mut dyn Measure,
    pub old: Cache,
    pub new: Cache,
    markers: BTreeMap<Address, String>,
    /// How the number stands before the text of a note, and before one that begins with a tab.
    before_notes: [Level; 2],
    /// The number of each story that is a note.
    pub notes: Vec<Option<u32>>,
    /// The texts of the fields for the page.
    pub page: Option<String>,
    pub pages: Option<String>,
}

/// Areas that the areas of pictures belong to.
#[derive(Clone, Copy)]
pub struct Areas {
    pub page: Rect,
    pub margin: Rect,
    /// The column or cell; `y` is the top of the paragraph.
    pub text: Rect,
}

pub fn each_paragraph(blocks: &[Block], story: usize, before: &[u32], visit: &mut dyn FnMut(Address, &Rc<Paragraph>)) {
    for (number, block) in blocks.iter().enumerate() {
        let path: Vec<u32> = before.iter().copied().chain([number as u32]).collect();
        match block {
            Block::Paragraph(paragraph) => visit(Address { story, path: path.into() }, paragraph),
            Block::Table(table) => {
                for (r, row) in table.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        let path: Vec<u32> = path.iter().copied().chain([r as u32, c as u32]).collect();
                        each_paragraph(&cell.blocks, story, &path, visit);
                    }
                }
            }
            Block::Kept(_) => {}
        }
    }
}

/// The format of a paragraph from its styles, its list and its own values.
pub fn shape(document: &Document, paragraph: &Paragraph) -> Shape {
    let mut shape = document.styles.shape(paragraph.style);
    let item = paragraph.own.item.unwrap_or(shape.item);
    if let Some(level) = item.and_then(|item| document.lists.level(item)) {
        // A style with a list of its own may have its own indents too.
        if paragraph.own.item.is_some() || (shape.left, shape.first) == (0, 0) {
            (shape.left, shape.first) = (level.left, level.first);
        }
    }
    shape.put(&paragraph.own);
    shape
}

fn note_level(after: After) -> Level {
    let mut level = Level::new(NumberKind::Decimal, "%1", 0);
    level.after = after;
    level.letters.shift = Some(Shift::Super);
    level
}

impl<'a> Builder<'a> {
    pub fn new(document: &'a Document, measure: &'a mut dyn Measure, old: Cache) -> Self {
        let mut new = Builder {
            document,
            measure,
            old,
            new: Cache::new(),
            markers: BTreeMap::new(),
            before_notes: [After::Space, After::Nothing].map(note_level),
            notes: alloc::vec![None; document.stories.len()],
            page: None,
            pages: None,
        };
        let (mut foot, mut end) = (0, 0);
        let notes = &mut new.notes;
        let markers = &mut new.markers;
        for story in 0..=document.stories.len() {
            let mut numbers = Numbers::default();
            let blocks = if story == 0 { &document.body } else { &document.stories[story - 1].blocks };
            each_paragraph(blocks, story, &[], &mut |address, paragraph| {
                let item = paragraph.own.item.unwrap_or_else(|| document.styles.shape(paragraph.style).item);
                if let Some(text) = item.and_then(|item| numbers.next(&document.lists, item)) {
                    markers.insert(address, text);
                }
                for object in paragraph.objects() {
                    let Object::Note { kind, story } = object else { continue };
                    let count = match kind {
                        NoteKind::Foot => &mut foot,
                        NoteKind::End => &mut end,
                        NoteKind::Comment => continue,
                    };
                    *count += 1;
                    if let Some(note) = notes.get_mut(*story) {
                        *note = Some(*count);
                        markers.insert(Address { story: *story + 1, path: Rc::new([0]) }, count.to_string());
                    }
                }
            });
        }
        new
    }

    /// Lines of a paragraph without anything in their way.
    pub fn paragraph(&mut self, address: &Address, paragraph: &Rc<Paragraph>, width: Length) -> (Rc<Shape>, Rc<Broken>) {
        let key = (Rc::as_ptr(paragraph) as usize, width);
        let marker = self.markers.get(address);
        if let Some(known) = self.old.remove(&key) {
            self.new.entry(key).or_insert(known);
        }
        if let Some(known) = self.new.get(&key).filter(|k| Rc::ptr_eq(&k.paragraph, paragraph) && k.marker.as_ref() == marker) {
            return (known.shape.clone(), known.broken.clone());
        }
        let shape = Rc::new(shape(self.document, paragraph));
        let broken = Rc::new(self.broken(address, paragraph, &shape, width, 0, |room, _| room));
        if !broken.depends {
            let marker = self.markers.get(address).cloned();
            self.new.insert(key, Known { paragraph: paragraph.clone(), marker, shape: shape.clone(), broken: broken.clone() });
        }
        (shape, broken)
    }

    /// The same with room that changes from line to line, from `start` on.
    pub fn broken(&mut self, address: &Address, paragraph: &Paragraph, shape: &Shape, width: Length, start: usize, room: impl FnMut(Room, Length) -> Room) -> Broken {
        let level = shape.item.and_then(|item| self.document.lists.level(item));
        let level = level.unwrap_or(&self.before_notes[paragraph.text().starts_with('\t') as usize]);
        let marker = self.markers.get(address).map(|text| (text.as_str(), level));
        let facts = Facts {
            page: self.page.as_deref(),
            pages: self.pages.as_deref(),
            marker,
            notes: &self.notes,
        };
        let most = (width - shape.left - shape.right).max(crate::length::TWIP);
        Prepared::new(self.document, paragraph, shape, facts, most, self.measure).lines(width, start, room)
    }

    /// Blocks below each other, as in a cell or a header.
    pub fn strip(&mut self, blocks: &[Block], story: usize, before: &[u32], width: Length) -> Strip {
        let mut out = Strip::default();
        let mut y = 0;
        let mut last: Option<(Rc<Shape>, Option<crate::style::StyleId>)> = None;
        let mut taken: Vec<(Rect, Wrap)> = Vec::new();
        for (number, block) in blocks.iter().enumerate() {
            let path: Vec<u32> = before.iter().copied().chain([number as u32]).collect();
            let address = Address { story, path: path.into() };
            match block {
                Block::Paragraph(paragraph) => {
                    let (shape, mut broken) = self.paragraph(&address, paragraph, width);
                    let after = last.as_ref().map_or(0, |l| l.0.after);
                    let close = last.as_ref().is_some_and(|l| l.1 == paragraph.style && l.0.close && shape.close);
                    // The gap below the one before is already in `y`.
                    y += if close { -after } else { self.gap(after, shape.before) - after };
                    let here = Rect { x: 0, y, w: width, h: 0 };
                    let areas = Areas { page: Rect { y: 0, ..here }, margin: Rect { y: 0, ..here }, text: here };
                    let floats = self.floats(&address, paragraph, areas);
                    for (item, rect, wrap) in floats {
                        out.items.push(item);
                        taken.push((rect, wrap));
                    }
                    if hinders(&taken, here, broken.height) {
                        broken = Rc::new(self.broken(&address, paragraph, &shape, width, 0, |room, h| around(&taken, here, y, room, h)));
                    }
                    let lines = 0..broken.lines.len();
                    let joins = |other: Option<&Block>| matches!(other, Some(Block::Paragraph(p)) if same_box(&shape, &self.shape_of(p)));
                    let (above, below) = (number > 0 && joins(blocks.get(number - 1)), joins(blocks.get(number + 1)));
                    decorate(&shape, Rect { h: broken.height, ..here }, (!above, !below), &mut out.items);
                    let height = broken.height;
                    out.items.push(Item::Text { x: 0, y, broken, lines, address });
                    y += height + shape.after;
                    last = Some((shape, paragraph.style));
                }
                Block::Table(table) => {
                    for group in self.table(table, &address, width) {
                        let height = group.strip.height;
                        out.take(group.strip, 0, y);
                        y += height;
                    }
                    last = None;
                }
                Block::Kept(_) => {}
            }
        }
        // Pictures that stick out need their room.
        out.height = taken.iter().filter(|t| matches!(t.1, Wrap::Around | Wrap::Between)).fold(y, |y, t| y.max(t.0.bottom()));
        out
    }

    pub fn shape_of(&self, paragraph: &Paragraph) -> Shape {
        shape(self.document, paragraph)
    }

    pub fn gap(&self, after: Length, before: Length) -> Length {
        if self.document.gaps_collapse { after.max(before) } else { after + before }
    }

    /// Pictures of the paragraph that have a place of their own, with the room that they take.
    pub fn floats(&self, address: &Address, paragraph: &Paragraph, areas: Areas) -> Vec<(Item, Rect, Wrap)> {
        let mut found = Vec::new();
        for ((at, _), object) in paragraph.text().match_indices(OBJECT).zip(paragraph.objects()) {
            let picture: &Picture = match object {
                Object::Picture(picture) => picture,
                Object::Embedded(embedded) => &embedded.picture,
                _ => continue,
            };
            let Some(float) = &picture.float else { continue };
            let area = place(float, picture.width.max(1), picture.height.max(1), &areas);
            let [left, top, right, bottom] = float.gaps;
            let room = Rect { x: area.x - left, y: area.y - top, w: area.w + left + right, h: area.h + top + bottom };
            let item = Item::Picture { area, media: picture.media, crop: picture.crop, address: address.clone(), at, wrap: float.wrap };
            found.push((item, room, float.wrap));
        }
        found
    }
}

fn place(float: &Float, w: Length, h: Length, areas: &Areas) -> Rect {
    let from = |from: From| match from {
        From::Page => areas.page,
        From::Margin => areas.margin,
        From::Text => areas.text,
    };
    let spot = |spot: Spot, start: Length, room: Length, own: Length| match spot {
        Spot::At(at) => start + at,
        Spot::Start => start,
        Spot::Centre => start + (room - own) / 2,
        Spot::End => start + room - own,
    };
    let (across, down) = (from(float.across.0), from(float.down.0));
    // A picture stays on the paper.
    let x = spot(float.across.1, across.x, across.w, w);
    let y = spot(float.down.1, down.y, down.h, h);
    let lowest = areas.page.bottom() - h;
    let y = if areas.page.h > 0 && y > lowest { lowest.max(0) } else { y };
    Rect { x, y, w, h }
}

/// Is one of the pictures beside or in the text of this height?
pub fn hinders(taken: &[(Rect, Wrap)], at: Rect, height: Length) -> bool {
    taken.iter().any(|(r, wrap)| {
        matches!(wrap, Wrap::Around | Wrap::Between) && r.x < at.right() && r.right() > at.x && r.y < at.y + height && r.bottom() > at.y
    })
}

/// The widest free part for a line. `top` is where the paragraph begins.
pub fn around(taken: &[(Rect, Wrap)], column: Rect, top: Length, mut room: Room, height: Length) -> Room {
    let wanted = crate::length::INCH.min(room.right - room.left);
    // Each round passes at least one picture.
    for _ in 0..=taken.len() {
        let y = top + room.y;
        let mut free = alloc::vec![(room.left, room.right)];
        let mut lowest = Length::MAX;
        for (rect, wrap) in taken {
            if !matches!(wrap, Wrap::Around | Wrap::Between) || rect.y >= y + height || rect.bottom() <= y {
                continue;
            }
            let (left, right) = (rect.x - column.x, rect.right() - column.x);
            if left >= room.right || right <= room.left {
                continue;
            }
            lowest = lowest.min(rect.bottom());
            if *wrap == Wrap::Between {
                free.clear();
            }
            free = free.iter().flat_map(|&(a, b)| [(a, b.min(left)), (a.max(right), b)]).filter(|(a, b)| a < b).collect();
        }
        match free.iter().max_by_key(|(a, b)| (b - a, -a)) {
            Some(&(left, right)) if right - left >= wanted => return Room { left, right, y: room.y },
            _ if lowest == Length::MAX => break,
            _ => room.y = lowest - top,
        }
    }
    room
}

pub fn same_box(a: &Shape, b: &Shape) -> bool {
    !a.borders.is_none() && a.borders == b.borders && (a.left, a.right) == (b.left, b.right)
}

/// Ground and lines of a paragraph. `ends` says whether the upper and lower line are drawn.
pub fn decorate(shape: &Shape, column: Rect, ends: (bool, bool), out: &mut Vec<Item>) {
    if shape.borders.is_none() && shape.ground == Colour::Auto {
        return;
    }
    let left = shape.left.min(shape.left + shape.first);
    let gaps = |b: Border| if b.width > 0 { b.gap } else { 0 };
    let Borders { top, left: west, bottom, right: east } = shape.borders;
    let area = Rect {
        x: column.x + left - gaps(west),
        y: column.y - if ends.0 { gaps(top) } else { 0 },
        w: (column.w - left - shape.right + gaps(west) + gaps(east)).max(0),
        h: column.h + if ends.0 { gaps(top) } else { 0 } + if ends.1 { gaps(bottom) } else { 0 },
    };
    if let Colour::Rgb(colour) = shape.ground {
        out.push(Item::Fill { area, colour });
    }
    let none = Border::default();
    let borders = Borders { top: if ends.0 { top } else { none }, bottom: if ends.1 { bottom } else { none }, ..shape.borders };
    frame(area, &borders, out);
}

/// Lines around an area, each centred on its edge.
pub fn frame(area: Rect, borders: &Borders, out: &mut Vec<Item>) {
    let Borders { top, left, bottom, right } = *borders;
    let mut rule = |border: Border, x, y, w, h| {
        if border.width > 0 {
            out.push(Item::Rule { area: Rect { x, y, w, h }, border });
        }
    };
    // The corners belong to the horizontal lines.
    let (west, east) = (left.width / 2, right.width - right.width / 2);
    rule(top, area.x - west, area.y - top.width / 2, area.w + west + east, top.width);
    rule(bottom, area.x - west, area.bottom() - bottom.width / 2, area.w + west + east, bottom.width);
    rule(left, area.x - left.width / 2, area.y, left.width, area.h);
    rule(right, area.right() - right.width / 2, area.y, right.width, area.h);
}
