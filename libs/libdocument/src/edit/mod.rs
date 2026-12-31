// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Changes of a document by its user: caret, selection, typing, formatting, undo.
//!
//! [`Editor`] owns the document. A copy for undoing shares all blocks that have not
//! changed. Moving by lines needs a layout, everything else works without one.

mod change;
mod fragment;
mod looks;
mod moves;
mod pages;
mod search;
mod tables;

pub use looks::Now;
pub use moves::Step;
pub use search::Search;

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::ops::Range;

use crate::layout::Address;
use crate::list::Lists;
use crate::model::{Block, Document, Media, Story};
use crate::page::Section;
use crate::style::Styles;
use crate::text::Paragraph;
use crate::Letters;

/// Steps that can be undone.
const STEPS: usize = 200;

/// A place in the text, in bytes of its paragraph.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub address: Address,
    pub at: usize,
}

impl Place {
    pub fn new(address: Address, at: usize) -> Self {
        Self { address, at }
    }
}

/// From the place where it began to the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Place,
    pub caret: Place,
}

impl Selection {
    pub fn at(place: Place) -> Self {
        Self { anchor: place.clone(), caret: place }
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.caret
    }
    pub fn ends(&self) -> (&Place, &Place) {
        if self.anchor <= self.caret { (&self.anchor, &self.caret) } else { (&self.caret, &self.anchor) }
    }
}

/// Neighbouring changes of the same kind are undone together.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing,
    Erasing,
    Other,
}

struct State {
    body: Vec<Block>,
    stories: Vec<Story>,
    section: Rc<Section>,
    media: usize,
    styles: Rc<Styles>,
    lists: Rc<Lists>,
    selection: Selection,
    version: u64,
}

pub struct Editor {
    document: Document,
    selection: Selection,
    undo: VecDeque<State>,
    redo: Vec<State>,
    /// Copies of what seldom changes, shared by all states.
    styles: Rc<Styles>,
    lists: Rc<Lists>,
    last: Option<(Kind, Place)>,
    /// Another number for each state of the document.
    version: u64,
    newest: u64,
    /// Lines of all paragraphs are out of date, not only of changed ones.
    stale: bool,
    /// Formatting for the next letters, chosen without a selection.
    pending: Option<Letters>,
    /// The x that moving up and down tries to keep.
    column: Option<crate::Length>,
}

impl Editor {
    pub fn new(mut document: Document) -> Self {
        sound(&mut document.body);
        document.stories.iter_mut().for_each(|s| sound(&mut s.blocks));
        let start = first(&document.body).unwrap_or_default();
        let place = Place { address: Address { story: 0, path: start.into() }, at: 0 };
        Self {
            styles: Rc::new(document.styles.clone()),
            lists: Rc::new(document.lists.clone()),
            document,
            selection: Selection::at(place),
            undo: VecDeque::new(),
            redo: Vec::new(),
            last: None,
            version: 1,
            newest: 1,
            stale: true,
            pending: None,
            column: None,
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Says once whether the layout has to forget all lines.
    pub fn take_stale(&mut self) -> bool {
        core::mem::take(&mut self.stale)
    }

    pub fn select(&mut self, selection: Selection) {
        let fix = |place: Place| match self.paragraph(&place.address) {
            Some(paragraph) => Some(Place { at: paragraph.bound(place.at), ..place }),
            None => None,
        };
        if let (Some(anchor), Some(caret)) = (fix(selection.anchor), fix(selection.caret)) {
            if self.selection.anchor != anchor || self.selection.caret != caret {
                self.pending = None;
            }
            self.selection = Selection { anchor, caret };
        }
        self.last = None;
        self.column = None;
    }

    pub fn place(&mut self, place: Place, extend: bool) {
        let anchor = if extend { self.selection.anchor.clone() } else { place.clone() };
        // A selection stays in the body, or in one header or note.
        let anchor = if anchor.address.story == place.address.story { anchor } else { place.clone() };
        self.select(Selection { anchor, caret: place });
    }

    pub fn story(&self, story: usize) -> &[Block] {
        match story {
            0 => &self.document.body,
            n => self.document.stories.get(n - 1).map_or(&[], |s| &s.blocks),
        }
    }

    /// The blocks that a path leads into, without its last number.
    fn blocks(&self, story: usize, path: &[u32]) -> Option<&[Block]> {
        let mut blocks = self.story(story);
        for step in path.chunks_exact(3) {
            let Block::Table(table) = blocks.get(step[0] as usize)? else { return None };
            blocks = &table.rows.get(step[1] as usize)?.cells.get(step[2] as usize)?.blocks;
        }
        Some(blocks)
    }

    fn blocks_mut(&mut self, story: usize, path: &[u32]) -> Option<&mut Vec<Block>> {
        let mut blocks = match story {
            0 => &mut self.document.body,
            n => &mut self.document.stories.get_mut(n - 1)?.blocks,
        };
        for step in path.chunks_exact(3) {
            let Block::Table(table) = blocks.get_mut(step[0] as usize)? else { return None };
            blocks = &mut Rc::make_mut(table).rows.get_mut(step[1] as usize)?.cells.get_mut(step[2] as usize)?.blocks;
        }
        Some(blocks)
    }

    pub fn paragraph(&self, address: &Address) -> Option<&Rc<Paragraph>> {
        let (last, path) = address.path.split_last()?;
        match self.blocks(address.story, path)?.get(*last as usize)? {
            Block::Paragraph(paragraph) => Some(paragraph),
            _ => None,
        }
    }

    fn paragraph_mut(&mut self, address: &Address) -> Option<&mut Paragraph> {
        let (last, path) = address.path.split_last()?;
        match self.blocks_mut(address.story, path)?.get_mut(*last as usize)? {
            Block::Paragraph(paragraph) => Some(Rc::make_mut(paragraph)),
            _ => None,
        }
    }

    /// Paragraphs of the selection with the part that is selected.
    pub fn selected(&self) -> Vec<(Address, Range<usize>)> {
        let (start, end) = self.selection.ends();
        let mut found = Vec::new();
        crate::layout::each_paragraph(self.story(start.address.story), start.address.story, &[], &mut |address, paragraph| {
            if address < start.address || address > end.address {
                return;
            }
            let from = if address == start.address { start.at } else { 0 };
            let to = if address == end.address { end.at } else { paragraph.text().len() };
            found.push((address, from..to));
        });
        found
    }

    // ── History ──────────────────────────────────────────────────────

    fn state(&self) -> State {
        State {
            body: self.document.body.clone(),
            stories: self.document.stories.clone(),
            section: self.document.section.clone(),
            media: self.document.media.len(),
            styles: self.styles.clone(),
            lists: self.lists.clone(),
            selection: self.selection.clone(),
            version: self.version,
        }
    }

    /// Before each change. A run of letters is one step.
    fn begin(&mut self, kind: Kind) {
        let goes_on = kind != Kind::Other && self.last.as_ref().is_some_and(|(last, at)| *last == kind && *at == self.selection.caret);
        if !goes_on || self.undo.is_empty() {
            if self.undo.len() == STEPS {
                self.undo.pop_front();
            }
            let state = self.state();
            self.undo.push_back(state);
        }
        self.redo.clear();
        self.newest += 1;
        self.version = self.newest;
        self.column = None;
    }

    /// After each change.
    fn end(&mut self, kind: Kind) {
        self.last = Some((kind, self.selection.caret.clone()));
    }

    /// The next letter begins a new step.
    pub fn pause(&mut self) {
        self.last = None;
    }

    /// After a change of styles or lists.
    fn restyled(&mut self) {
        self.styles = Rc::new(self.document.styles.clone());
        self.lists = Rc::new(self.document.lists.clone());
        self.stale = true;
    }

    fn restore(&mut self, state: State) {
        self.stale |= !Rc::ptr_eq(&self.styles, &state.styles) || !Rc::ptr_eq(&self.lists, &state.lists);
        self.document.body = state.body;
        self.document.stories = state.stories;
        self.document.section = state.section;
        self.document.styles = (*state.styles).clone();
        self.document.lists = (*state.lists).clone();
        self.styles = state.styles;
        self.lists = state.lists;
        self.selection = state.selection;
        self.version = state.version;
        self.last = None;
        self.pending = None;
        self.column = None;
        // Pictures stay, a later step may bring them back.
        debug_assert!(state.media <= self.document.media.len());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(state) = self.undo.pop_back() else { return false };
        let now = self.state();
        self.redo.push(now);
        self.restore(state);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(state) = self.redo.pop() else { return false };
        let now = self.state();
        self.undo.push_back(now);
        self.restore(state);
        true
    }

    // ── Things beside the text ───────────────────────────────────────

    /// Changes pages, styles or information about the document as one step.
    pub fn change(&mut self, change: impl FnOnce(&mut Document)) {
        self.begin(Kind::Other);
        change(&mut self.document);
        self.restyled();
        self.end(Kind::Other);
        self.settle();
    }

    pub fn add_media(&mut self, kind: &str, data: Vec<u8>) -> usize {
        self.document.add_media(kind, data)
    }

    pub fn media(&self, number: usize) -> Option<&Media> {
        self.document.media.get(number)
    }

    /// Brings the selection back to a place that exists.
    fn settle(&mut self) {
        let valid = |place: &Place| self.paragraph(&place.address).is_some_and(|p| place.at <= p.text().len() && p.text().is_char_boundary(place.at));
        if valid(&self.selection.anchor) && valid(&self.selection.caret) {
            return;
        }
        let story = self.selection.caret.address.story;
        let story = if first(self.story(story)).is_some() { story } else { 0 };
        // The nearest paragraph at or before the old place.
        let mut best: Option<Address> = None;
        crate::layout::each_paragraph(self.story(story), story, &[], &mut |address, _| {
            if best.is_none() || address <= self.selection.caret.address {
                best = Some(address);
            }
        });
        if let Some(address) = best {
            let at = self.paragraph(&address).map_or(0, |p| p.bound(self.selection.caret.at));
            self.selection = Selection::at(Place { address, at });
        }
    }
}

/// The path to the first paragraph.
fn first(blocks: &[Block]) -> Option<Vec<u32>> {
    let mut found = None;
    crate::layout::each_paragraph(blocks, 0, &[], &mut |address, _| {
        found.get_or_insert_with(|| address.path.to_vec());
    });
    found
}

/// Each cell and story ends with a paragraph, so that the caret can stand there.
fn sound(blocks: &mut Vec<Block>) {
    for block in blocks.iter_mut() {
        if let Block::Table(table) = block {
            let table = Rc::make_mut(table);
            table.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| sound(&mut c.blocks));
        }
    }
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        blocks.push(Block::Paragraph(Rc::default()));
    }
}
