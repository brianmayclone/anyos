// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Writing in a shape. The editor is the one of anyPage, its text goes back into the
//! shape after each change.

use alloc::rc::Rc;

use alloc::vec::Vec;

use libdocument::edit::{Now, Place as Caret, Step};
use libdocument::layout::{Address, Measure, Rect};
use libdocument::{Editor, Length, Selection, StyleId};

use super::Desk;
use crate::lay::{lay, Laid};
use crate::shape::{Kind, Shape};
use crate::text::{level, Fit, Text, LEVELS};
use crate::whole::Whole;

/// Strokes of the same kind, one after the other, are undone together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Letter,
    Erase,
    Other,
}

pub struct Writing {
    pub shape: u32,
    pub editor: Editor,
    pub whole: Whole,
    /// Where the letters are. [`Desk::lay`] makes it.
    pub laid: Option<Laid>,
    last: Option<(Stroke, Caret)>,
}

/// Can text be written in the shape?
pub fn takes_text(shape: &Shape) -> bool {
    use crate::shape::RoleKind::*;
    matches!(shape.kind, Kind::Form(_)) && !shape.role.is_some_and(|r| matches!(r.kind, Picture | Table | Chart | Film))
}

impl Desk {
    pub fn writing(&self) -> Option<&Writing> {
        self.text.as_ref()
    }

    /// Begins to write, with the caret at the end.
    pub fn write_in(&mut self, id: u32) -> bool {
        let Some(shape) = self.shape(id).filter(|s| takes_text(s)).cloned() else { return false };
        let Some(whole) = self.whole(&shape) else { return false };
        let Some(mut editor) = self.editor(&shape) else { return false };
        let end = editor.selection().ends().1.clone();
        editor.select(Selection::at(end));
        self.text = Some(Writing { shape: id, editor, whole, laid: None, last: None });
        self.shapes = alloc::vec![id];
        true
    }

    /// A text box that was left empty goes away again.
    pub fn stop_writing(&mut self) {
        let Some(text) = self.text.take() else { return };
        let empty = |s: &Shape| s.role.is_none() && s.text.as_ref().is_none_or(Text::is_empty);
        let bare = |w: &Whole| w.fill == crate::Fill::None && w.line.ink.is_none();
        if self.shape(text.shape).is_some_and(|s| empty(s) && bare(&text.whole)) {
            self.touch();
            self.shapes.retain(|id| *id != text.shape);
            if let Some(slide) = self.slide_mut() {
                slide.shapes.retain(|s| s.id != text.shape);
            }
        }
    }

    /// Lets the editor change the text.
    pub fn write(&mut self, stroke: Stroke, change: impl FnOnce(&mut Editor)) {
        let Some(text) = &self.text else { return };
        let now = text.editor.selection();
        let goes_on = stroke != Stroke::Other && now.is_empty() && text.last.as_ref().is_some_and(|l| l.0 == stroke && l.1 == now.caret);
        if goes_on { self.touch() } else { self.begin() }
        let Some(text) = &mut self.text else { return };
        change(&mut text.editor);
        text.last = Some((stroke, text.editor.selection().caret.clone()));
        text.laid = None;
        let (id, blocks, lists) = (text.shape, text.editor.document().body.clone(), text.editor.document().lists.clone());
        self.deck.lists = lists;
        if let Some(slide) = self.slide_mut() {
            if let Some(shape) = slide.shapes.iter_mut().find(|s| s.id == id) {
                Rc::make_mut(shape).text.get_or_insert_with(Text::default).blocks = blocks;
            }
        }
    }

    /// Changes the selected text, or all texts of the chosen shapes as one step.
    pub fn change_text(&mut self, change: impl Fn(&mut Editor)) {
        if self.text.is_some() {
            return self.write(Stroke::Other, change);
        }
        let chosen: Vec<Rc<Shape>> = self.shapes.iter().filter_map(|id| self.shape(*id)).filter(|s| takes_text(s)).cloned().collect();
        let mut new = Vec::new();
        for shape in chosen {
            let Some(mut editor) = self.editor(&shape) else { continue };
            change(&mut editor);
            self.deck.lists = editor.document().lists.clone();
            new.push((shape.id, editor.document().body.clone()));
        }
        if new.is_empty() {
            return;
        }
        // The lists only grow, so the step before can do with the new ones.
        self.begin();
        self.update_shapes(|shape| {
            if let Some((_, blocks)) = new.iter().find(|n| n.0 == shape.id) {
                shape.text.get_or_insert_with(Text::default).blocks = blocks.clone();
            }
        });
    }

    /// An editor with the whole text of a shape selected.
    fn editor(&self, shape: &Shape) -> Option<Editor> {
        let blocks = shape.text.as_ref().map_or(&[][..], |t| &t.blocks);
        let mut editor = Editor::new(self.whole(shape)?.editable(blocks, &self.deck.lists));
        editor.select_all();
        Some(editor)
    }

    /// The looks of the selected text, or of the first chosen shape.
    pub fn now(&self) -> Option<Now> {
        match &self.text {
            Some(text) => Some(text.editor.now()),
            None => Some(self.editor(self.first().filter(|s| takes_text(s))?)?.now()),
        }
    }

    /// Moves the caret or selects, which is no change.
    pub fn select(&mut self, select: impl FnOnce(&mut Editor)) {
        if let Some(text) = &mut self.text {
            select(&mut text.editor);
            text.last = None;
        }
    }

    pub fn step(&mut self, step: Step, extend: bool) {
        if let Some(Writing { editor, laid: Some(laid), last, .. }) = &mut self.text {
            editor.go(step, extend, &laid.layout, 0);
            *last = None;
        }
    }

    /// The level of the paragraphs that are selected, deeper or less deep.
    pub fn indent(&mut self, by: i32) {
        let Some(text) = &self.text else { return };
        let caret = &text.editor.selection().caret.address;
        let now = text.editor.paragraph(caret).map_or(0, |p| level(p)) as i32;
        let new = (now + by).clamp(0, LEVELS as i32 - 1);
        if new != now {
            self.write(Stroke::Other, |editor| editor.set_style(StyleId(new as u32)));
        }
    }

    /// The values of the shape have changed while its text is open.
    pub(super) fn renew_writing(&mut self) {
        let Some(id) = self.text.as_ref().map(|t| t.shape) else { return };
        let whole = self.shape(id).and_then(|s| self.whole(s));
        match (whole, &mut self.text) {
            (Some(whole), Some(text)) => (text.whole, text.laid) = (whole, None),
            _ => self.text = None,
        }
    }

    /// Places the letters after a change. A shape that grows with its text gets its height.
    pub fn lay(&mut self, measure: &mut dyn Measure) {
        let Some(text) = &mut self.text else { return };
        if text.laid.is_some() {
            return;
        }
        let document = text.editor.document();
        let laid = lay(&text.whole, &document.body, &document.lists, measure);
        let high = laid.height + text.whole.inset[1] + text.whole.inset[3];
        if text.whole.fit == Fit::Grow && high != text.whole.place.area.h {
            let id = text.shape;
            let mut place = text.whole.place;
            place.area.h = high;
            if let Some(slide) = self.slide_mut() {
                if let Some(shape) = slide.shapes.iter_mut().find(|s| s.id == id) {
                    Rc::make_mut(shape).place = Some(place);
                }
            }
            if let Some(text) = &mut self.text {
                text.whole.place = place;
                let document = text.editor.document();
                text.laid = Some(lay(&text.whole, &document.body, &document.lists, measure));
            }
            return;
        }
        text.laid = Some(laid);
    }
}

impl Writing {
    /// The place on the page of the text for one on the slide.
    fn on_page(&self, at: (Length, Length)) -> Option<(Length, Length)> {
        let laid = self.laid.as_ref()?;
        let mut place = self.whole.place;
        if place.flip_v {
            place.turn += crate::shape::TURN / 2;
        }
        let (x, y) = super::grip::inside(&place, at);
        Some((x as Length + place.area.w / 2 - laid.x, y as Length + place.area.h / 2 - laid.y))
    }

    /// The letter that is closest to a place on the slide.
    pub fn hit(&self, at: (Length, Length)) -> Option<Caret> {
        let (x, y) = self.on_page(at)?;
        let (address, at) = self.laid.as_ref()?.layout.hit(0, x, y, false)?;
        Some(Caret::new(address, at))
    }

    /// The caret, from the corner of the shape.
    pub fn caret(&self) -> Option<Rect> {
        let laid = self.laid.as_ref()?;
        let place = &self.editor.selection().caret;
        let caret = laid.layout.caret(&place.address, place.at, 0)?;
        Some(Rect { x: laid.x + caret.x, y: laid.y + caret.y, w: 0, h: caret.height })
    }

    /// The selected letters, from the corner of the shape.
    pub fn marks(&self) -> Vec<Rect> {
        let Some(laid) = self.laid.as_ref().filter(|_| !self.editor.selection().is_empty()) else { return Vec::new() };
        let (start, end) = self.editor.selection().ends();
        let mut found = Vec::new();
        for (number, block) in self.editor.document().body.iter().enumerate() {
            let address = Address::body(number);
            let libdocument::Block::Paragraph(paragraph) = block else { continue };
            if address < start.address || address > end.address {
                continue;
            }
            let from = if address == start.address { start.at } else { 0 };
            let to = if address == end.address { end.at } else { paragraph.text().len() };
            found.extend(laid.layout.areas(&address, from, to, 0));
        }
        found.iter_mut().for_each(|a| (a.x, a.y) = (a.x + laid.x, a.y + laid.y));
        found
    }
}
