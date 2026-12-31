// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages: paper, margins, headers and footers of a section.

use alloc::rc::Rc;
use alloc::string::String;

use super::{Editor, Kind, Place, Selection};
use crate::layout::{each_paragraph, Address};
use crate::model::{Block, Document, Field, FieldKind, NoteKind, Object, Story};
use crate::page::{Margins, Section};
use crate::style::{StyleId, StyleKind};
use crate::text::{Paragraph, Span};
use crate::Align;

impl Document {
    /// The section with this number, as `layout::Page` counts them.
    pub fn section_at(&self, number: usize) -> &Rc<Section> {
        let ends = self.body.iter().filter_map(|b| if let Block::Paragraph(p) = b { p.section.as_ref() } else { None });
        ends.chain([&self.section]).nth(number).unwrap_or(&self.section)
    }

    fn section_mut(&mut self, number: usize) -> &mut Section {
        let place = self.body.iter().enumerate().filter(|(_, b)| matches!(b, Block::Paragraph(p) if p.section.is_some())).nth(number).map(|p| p.0);
        if let Some(Block::Paragraph(paragraph)) = place.and_then(|n| self.body.get_mut(n)) {
            if let Some(section) = &mut Rc::make_mut(paragraph).section {
                return Rc::make_mut(section);
            }
        }
        Rc::make_mut(&mut self.section)
    }
}

impl Editor {
    pub fn change_section(&mut self, number: usize, change: impl FnOnce(&mut Section)) {
        self.begin(Kind::Other);
        change(self.document.section_mut(number));
        self.end(Kind::Other);
        self.settle();
    }

    /// The story of the header or footer that a section uses for most of its pages, also
    /// if it comes from a section before.
    pub fn margin(&self, section: usize, footer: bool) -> Option<usize> {
        let own = |s: &Section| if footer { s.footers.usual } else { s.headers.usual };
        (0..=section).rev().find_map(|n| own(self.document.section_at(n)))
    }

    /// The same, and makes an empty one if there is none.
    pub fn make_margin(&mut self, section: usize, footer: bool) -> usize {
        if let Some(story) = self.margin(section, footer) {
            return story;
        }
        self.begin(Kind::Other);
        let style = self.margin_style(footer);
        let mut paragraph = Paragraph::default();
        paragraph.style = style;
        self.document.stories.push(Story { blocks: alloc::vec![Block::Paragraph(Rc::new(paragraph))], ..Default::default() });
        let story = self.document.stories.len() - 1;
        let own = self.document.section_mut(section);
        let margins = if footer { &mut own.footers } else { &mut own.headers };
        margins.usual = Some(story);
        self.end(Kind::Other);
        story
    }

    pub fn remove_margin(&mut self, section: usize, footer: bool) {
        self.change_section(section, |own| *if footer { &mut own.footers } else { &mut own.headers } = Margins::default());
    }

    /// Puts a mark at the caret and the caret into the new note.
    pub fn insert_note(&mut self, kind: NoteKind) {
        self.document.stories.push(Story { blocks: alloc::vec![Block::Paragraph(Rc::default())], ..Default::default() });
        let story = self.document.stories.len() - 1;
        self.insert_object(Object::Note { kind, story });
        if let Some(address) = self.first_of(story) {
            self.selection = Selection::at(Place::new(address, 0));
        }
        self.last = None;
    }

    fn margin_style(&self, footer: bool) -> Option<StyleId> {
        let styles = &self.document.styles;
        let name = if footer { "footer" } else { "header" };
        styles.by_name(name).filter(|s| styles.get(*s).is_some_and(|s| s.kind == StyleKind::Paragraph))
    }

    /// The first paragraph of a story.
    pub fn first_of(&self, story: usize) -> Option<Address> {
        let mut found = None;
        each_paragraph(self.story(story + 1), story + 1, &[], &mut |address, _| {
            found.get_or_insert(address);
        });
        found
    }

    /// Does a header or footer of this section show the page number?
    pub fn has_numbers(&self, section: usize) -> bool {
        [false, true].iter().filter_map(|footer| self.margin(section, *footer)).any(|story| {
            let mut found = false;
            each_paragraph(self.story(story + 1), story + 1, &[], &mut |_, p| {
                found |= p.objects().iter().any(is_number);
            });
            found
        })
    }

    /// Puts the page number into the footer, below what is there.
    pub fn number_pages(&mut self, section: usize) {
        let story = self.make_margin(section, true);
        let style = self.margin_style(true);
        self.begin(Kind::Other);
        let mut paragraph = Paragraph::default();
        paragraph.style = style;
        paragraph.own.align = Some(Align::Centre);
        paragraph.push_object(Object::Field(Field { kind: FieldKind::PageNumber, shown: String::from("1") }), Span::default());
        let blocks = &mut self.document.stories[story].blocks;
        let empty = matches!(&blocks[..], [Block::Paragraph(p)] if p.is_empty());
        if empty {
            blocks.clear();
        }
        blocks.push(Block::Paragraph(Rc::new(paragraph)));
        self.settle();
        self.end(Kind::Other);
    }

    /// Takes page numbers out of the headers and footers.
    pub fn unnumber_pages(&mut self, section: usize) {
        self.begin(Kind::Other);
        for footer in [false, true] {
            let Some(story) = self.margin(section, footer) else { continue };
            let mut places = alloc::vec::Vec::new();
            each_paragraph(self.story(story + 1), story + 1, &[], &mut |address, p| {
                let marks = p.text().match_indices(crate::text::OBJECT).map(|m| m.0);
                places.extend(marks.zip(p.objects()).filter(|(_, o)| is_number(o)).map(|(at, _)| (address.clone(), at)));
            });
            for (address, at) in places.into_iter().rev() {
                if let Some(paragraph) = self.paragraph_mut(&address) {
                    paragraph.remove(at..at + crate::text::OBJECT.len_utf8());
                }
            }
        }
        self.settle();
        self.end(Kind::Other);
    }

    /// The text of the body, a line for each paragraph.
    pub fn all_text(&self) -> String {
        let mut text = String::new();
        each_paragraph(&self.document.body, 0, &[], &mut |_, p| {
            text.push_str(p.text());
            text.push('\n');
        });
        text
    }
}

fn is_number(object: &Object) -> bool {
    matches!(object, Object::Field(Field { kind: FieldKind::PageNumber, .. }))
}
