// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Typing, erasing, and splitting and joining paragraphs.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{sound, Editor, Kind, Place, Selection};
use crate::layout::Address;
use crate::model::{Block, Object};
use crate::style::StyleId;
use crate::text::{Paragraph, Span};

impl Address {
    /// The paragraph with another number beside this one.
    pub(super) fn beside(&self, number: usize) -> Address {
        let mut path = self.path.to_vec();
        if let Some(last) = path.last_mut() {
            *last = number as u32;
        }
        Address { story: self.story, path: path.into() }
    }
    pub(super) fn number(&self) -> usize {
        self.path.last().map_or(0, |n| *n as usize)
    }
    pub(super) fn parent(&self) -> &[u32] {
        &self.path[..self.path.len().saturating_sub(1)]
    }
}

impl Editor {
    /// Puts text in place of the selection. New lines begin paragraphs.
    pub fn insert(&mut self, text: &str) {
        let single = !text.contains(['\n', '\r']) && self.selection.is_empty();
        let kind = if single && text.chars().count() == 1 { Kind::Typing } else { Kind::Other };
        self.begin(kind);
        self.take_out();
        for (n, line) in text.split('\n').enumerate() {
            if n > 0 {
                self.break_paragraph();
            }
            self.type_in(line.trim_end_matches('\r'));
        }
        self.pending = None;
        self.end(kind);
    }

    fn type_in(&mut self, text: &str) {
        let Place { address, at } = self.selection.caret.clone();
        let pending = self.pending.clone();
        let Some(paragraph) = self.paragraph_mut(&address) else { return };
        let before = paragraph.text().len();
        let mut span = paragraph.span_at(at).cloned();
        // A link and a mark of a note end where they end.
        let ends = paragraph.span_at(at).is_some_and(|s| s.end == at) || at == paragraph.text().len();
        if let Some(span) = span.as_mut().filter(|_| ends) {
            span.link = None;
        }
        let mut span = span.unwrap_or_else(|| Span { own: Rc::new(paragraph.mark.clone()), ..Default::default() });
        if let Some(pending) = &pending {
            Rc::make_mut(&mut span.own).put(pending);
            if paragraph.is_empty() {
                paragraph.mark.put(pending);
            }
        }
        let mut part = Paragraph::default();
        part.push(text, span);
        paragraph.replace(at..at, &part);
        let at = at + paragraph.text().len() - before;
        self.selection = Selection::at(Place { address, at });
    }

    pub fn insert_object(&mut self, object: Object) {
        self.begin(Kind::Other);
        self.take_out();
        let Place { address, at } = self.selection.caret.clone();
        if let Some(paragraph) = self.paragraph_mut(&address) {
            let mut span = paragraph.span_at(at).cloned().unwrap_or_default();
            span.link = None;
            let mut part = Paragraph::default();
            part.push_object(object, span);
            paragraph.replace(at..at, &part);
            self.selection = Selection::at(Place { address, at: at + part.text().len() });
        }
        self.end(Kind::Other);
    }

    /// The return key.
    pub fn enter(&mut self) {
        self.begin(Kind::Other);
        self.take_out();
        let caret = &self.selection.caret;
        let empty_item = self.paragraph(&caret.address).is_some_and(|p| p.is_empty() && self.shape(p).item.is_some());
        if empty_item {
            // An empty item ends its list.
            let address = caret.address.clone();
            if let Some(paragraph) = self.paragraph_mut(&address) {
                paragraph.own.item = Some(None);
                (paragraph.own.left, paragraph.own.first) = (None, None);
            }
        } else {
            self.break_paragraph();
        }
        self.end(Kind::Other);
    }

    fn break_paragraph(&mut self) {
        let Place { address, at } = self.selection.caret.clone();
        let Some(paragraph) = self.paragraph(&address) else { return };
        let ends = at == paragraph.text().len();
        let next: Option<StyleId> = paragraph.style.or(self.document.styles.usual).and_then(|s| self.document.styles.get(s)?.next);
        let next = next.filter(|_| ends && !paragraph.is_empty());
        let Some(paragraph) = self.paragraph_mut(&address) else { return };
        if ends {
            if let Some(span) = paragraph.span_at(at) {
                paragraph.mark = (*span.own).clone();
            }
        }
        let mut rest = paragraph.split(at);
        rest.own.page_before = None;
        if next.is_some() && rest.style != next {
            // After a heading comes text, without what was set for the heading.
            let section = rest.section.take();
            rest = Paragraph::default();
            (rest.style, rest.section) = (next, section);
        }
        let number = address.number();
        if let Some(blocks) = self.blocks_mut(address.story, address.parent()) {
            blocks.insert(number + 1, Block::Paragraph(Rc::new(rest)));
        }
        self.selection = Selection::at(Place { address: address.beside(number + 1), at: 0 });
    }

    /// Erases the selection, or up to the place that `to` gives.
    pub fn erase(&mut self, to: impl FnOnce(&Self) -> Option<Place>) {
        if !self.selection.is_empty() {
            self.begin(Kind::Other);
            self.take_out();
            return self.end(Kind::Other);
        }
        let caret = self.selection.caret.clone();
        let Some(to) = to(self).filter(|to| *to != caret) else { return };
        // Nothing is joined over the edge of a cell.
        if to.address.parent() != caret.address.parent() || to.address.story != caret.address.story {
            return;
        }
        self.begin(Kind::Erasing);
        self.selection.anchor = to;
        self.take_out();
        self.end(Kind::Erasing);
    }

    pub fn backspace(&mut self) {
        let caret = self.selection.caret.clone();
        let at_start = self.selection.is_empty() && caret.at == 0;
        let shape = self.paragraph(&caret.address).filter(|_| at_start).map(|p| self.shape(p));
        if shape.is_some_and(|s| s.item.is_some()) {
            // First the item becomes text, then it joins the paragraph above.
            self.begin(Kind::Other);
            if let Some(paragraph) = self.paragraph_mut(&caret.address) {
                paragraph.own.item = Some(None);
            }
            return self.end(Kind::Other);
        }
        let number = caret.address.number();
        let above = number.checked_sub(1).filter(|_| at_start).map(|n| caret.address.beside(n));
        if let Some(above) = above.filter(|a| self.paragraph(a).is_none()) {
            return self.remove_block(&above, &caret);
        }
        self.erase(|e| e.before(&e.selection.caret));
    }

    pub fn delete(&mut self) {
        self.erase(|e| e.after(&e.selection.caret));
    }

    /// Erasing at the start of a paragraph below a table removes only what is empty.
    fn remove_block(&mut self, above: &Address, caret: &Place) {
        let number = above.number();
        let kept = self.blocks(above.story, above.parent()).and_then(|b| b.get(number)).is_some_and(|b| matches!(b, Block::Kept(_)));
        let alone = self.blocks(above.story, above.parent()).is_some_and(|b| number + 2 >= b.len());
        let empty = self.paragraph(&caret.address).is_some_and(|p| p.is_empty() && p.section.is_none());
        if kept || !empty || alone {
            return;
        }
        self.begin(Kind::Other);
        if let Some(blocks) = self.blocks_mut(above.story, above.parent()) {
            blocks.remove(number + 1);
        }
        self.settle();
        self.end(Kind::Other);
    }

    /// Removes the selected text. The caret stays where it began.
    pub(super) fn take_out(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let (start, end) = self.selection.ends();
        let (start, end) = (start.clone(), end.clone());
        let same = start.address.parent() == end.address.parent();
        if start.address == end.address {
            if let Some(paragraph) = self.paragraph_mut(&start.address) {
                paragraph.remove(start.at..end.at);
            }
        } else if same {
            let (first, last) = (start.address.number(), end.address.number());
            let rest = self.paragraph(&end.address).map(|p| {
                let mut rest = (**p).clone();
                rest.remove(0..end.at);
                rest
            });
            if let (Some(rest), Some(blocks)) = (rest, self.blocks_mut(start.address.story, start.address.parent())) {
                blocks.drain(first + 1..=last);
                if let Some(Block::Paragraph(paragraph)) = blocks.get_mut(first) {
                    let paragraph = Rc::make_mut(paragraph);
                    paragraph.remove(start.at..paragraph.text().len());
                    let (style, own) = (paragraph.style, paragraph.own.clone());
                    let whole = start.at == 0;
                    paragraph.join(rest);
                    if !whole {
                        (paragraph.style, paragraph.own) = (style, own);
                    }
                }
            }
        } else {
            self.empty_cells(&start, &end);
        }
        self.selection = Selection::at(start);
        self.settle();
    }

    /// A selection that begins or ends in a table: cells stay, their text goes.
    fn empty_cells(&mut self, start: &Place, end: &Place) {
        let paragraphs = self.selected();
        // Blocks beside each other that are selected as a whole are removed.
        for (address, range) in paragraphs.iter().rev() {
            let whole = *address != start.address && *address != end.address;
            let number = address.number();
            let story = address.story;
            let alone = self.blocks(story, address.parent()).is_none_or(|b| b.len() < 2 || number + 1 == b.len());
            if whole && !alone {
                if let Some(blocks) = self.blocks_mut(story, address.parent()) {
                    blocks.remove(number);
                }
            } else if let Some(paragraph) = self.paragraph_mut(address) {
                paragraph.remove(range.clone());
            }
        }
        if let Some(blocks) = self.blocks_mut(start.address.story, &[]) {
            sound(blocks);
        }
    }

    /// The text of the selection, a line for each paragraph.
    pub fn text(&self) -> alloc::string::String {
        let parts: Vec<_> = self.selected().iter().filter_map(|(address, range)| {
            let paragraph = self.paragraph(address)?;
            Some(paragraph.text()[range.clone()].replace(crate::text::OBJECT, "").replace(crate::text::LINE_BREAK, "\n"))
        }).collect();
        parts.join("\n")
    }
}
