// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Parts of a document that are copied, moved and pasted.

use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{Editor, Kind, Place, Selection};
use crate::layout::Address;
use crate::model::{Block, Document, Object, Story, DEEPEST_TABLE};

impl Editor {
    /// The selected part. Rows and cells that are touched come as a whole table.
    pub fn copy(&self) -> Vec<Block> {
        let (start, end) = self.selection.ends();
        if start.address == end.address {
            let part = self.paragraph(&start.address).map(|p| p.slice(start.at..end.at));
            return part.into_iter().map(|p| Block::Paragraph(Rc::new(p))).collect();
        }
        // The deepest list of blocks that holds both ends.
        let common = start.address.path.iter().zip(end.address.path.iter()).take_while(|(a, b)| a == b).count() / 3 * 3;
        let (first, last) = (start.address.path[common] as usize, end.address.path[common] as usize);
        let Some(blocks) = self.blocks(start.address.story, &start.address.path[..common]) else { return Vec::new() };
        blocks.iter().enumerate().take(last + 1).skip(first).map(|(n, block)| match block {
            Block::Paragraph(p) => {
                let from = if n == first && start.address.path.len() == common + 1 { start.at } else { 0 };
                let to = if n == last && end.address.path.len() == common + 1 { end.at } else { p.text().len() };
                let mut part = p.slice(from..to);
                part.section = None;
                Block::Paragraph(Rc::new(part))
            }
            other => other.clone(),
        }).collect()
    }

    /// Puts blocks in place of the selection. They use styles and pictures of this document.
    /// False if they do not fit there, as tables would be too deep inside of each other.
    pub fn paste(&mut self, blocks: Vec<Block>) -> bool {
        if blocks.is_empty() || !self.has_depth_for(&blocks) {
            return false;
        }
        self.begin(Kind::Other);
        self.put_in(blocks);
        true
    }

    /// Like `paste` with blocks that bring lists or pictures, as one step.
    pub fn paste_from(&mut self, make: impl FnOnce(&mut Document) -> Vec<Block>) -> bool {
        self.begin(Kind::Other);
        let blocks = make(&mut self.document);
        self.restyled();
        if blocks.is_empty() || !self.has_depth_for(&blocks) {
            self.undo();
            self.redo.clear();
            return false;
        }
        self.put_in(blocks);
        true
    }

    fn has_depth_for(&self, blocks: &[Block]) -> bool {
        self.selection.ends().0.address.path.len() / 3 + depth(blocks) <= DEEPEST_TABLE
    }

    /// Each mark of a note needs a note of its own, or one text would stand at two places
    /// and be saved only once. What was cut out keeps its note.
    fn own_notes(&mut self, blocks: &mut [Block]) {
        let mut taken = BTreeSet::new();
        let document = &self.document;
        for blocks in core::iter::once(&document.body).chain(document.stories.iter().map(|s| &s.blocks)) {
            crate::layout::each_paragraph(blocks, 0, &[], &mut |_, paragraph| {
                taken.extend(paragraph.objects().iter().filter_map(|o| match o {
                    Object::Note { story, .. } => Some(*story),
                    _ => None,
                }));
            });
        }
        self.renumber(blocks, &mut taken, 0);
    }

    fn renumber(&mut self, blocks: &mut [Block], taken: &mut BTreeSet<usize>, depth: usize) {
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) if paragraph.objects().iter().any(|o| matches!(o, Object::Note { .. })) => {
                    for object in Rc::make_mut(paragraph).objects_mut() {
                        let Object::Note { story, .. } = object else { continue };
                        if *story < self.document.stories.len() && taken.insert(*story) {
                            continue;
                        }
                        let mut copy = self.document.stories.get(*story).cloned().unwrap_or_else(|| Story { blocks: alloc::vec![Block::Paragraph(Rc::default())], ..Default::default() });
                        // Notes in notes. A damaged file can have a circle of them.
                        if depth < 4 {
                            self.renumber(&mut copy.blocks, taken, depth + 1);
                        }
                        *story = self.document.stories.len();
                        taken.insert(*story);
                        self.document.stories.push(copy);
                    }
                }
                Block::Table(table) => {
                    let cells = Rc::make_mut(table).rows.iter_mut().flat_map(|r| &mut r.cells);
                    cells.for_each(|cell| self.renumber(&mut cell.blocks, taken, depth));
                }
                _ => {}
            }
        }
    }

    fn put_in(&mut self, mut blocks: Vec<Block>) {
        self.take_out();
        self.own_notes(&mut blocks);
        let Place { address, at } = self.selection.caret.clone();
        if let [Block::Paragraph(only)] = &blocks[..] {
            if let Some(paragraph) = self.paragraph_mut(&address) {
                if paragraph.is_empty() && paragraph.style.is_none() {
                    (paragraph.style, paragraph.own) = (only.style, only.own.clone());
                }
                paragraph.replace(at..at, only);
                self.selection = Selection::at(Place { address, at: at + only.text().len() });
            }
            return self.end(Kind::Other);
        }
        let number = address.number();
        let mut rest = match self.paragraph_mut(&address) {
            Some(paragraph) => paragraph.split(at),
            None => return,
        };
        // The first paragraph goes on in the line of the caret.
        if let Some(Block::Paragraph(first)) = blocks.first().cloned() {
            if let Some(paragraph) = self.paragraph_mut(&address) {
                let section = paragraph.section.take();
                paragraph.join((*first).clone());
                paragraph.section = section;
            }
            blocks.remove(0);
        }
        let mut end = 0;
        // The last one takes the text behind the caret.
        if let Some(Block::Paragraph(last)) = blocks.last() {
            let mut last = (**last).clone();
            end = last.text().len();
            let section = rest.section.take();
            let (style, own) = (last.style, last.own.clone());
            last.join(rest);
            (last.style, last.own, last.section) = (style, own, section);
            rest = last;
            blocks.pop();
        }
        blocks.push(Block::Paragraph(Rc::new(rest)));
        let last = number + blocks.len();
        if let Some(own) = self.blocks_mut(address.story, address.parent()) {
            own.splice(number + 1..number + 1, blocks);
        }
        self.selection = Selection::at(Place { address: address.beside(last), at: end });
        self.settle();
        self.end(Kind::Other);
    }

    /// Changes an object in the text, a picture for example.
    pub fn change_object(&mut self, address: &Address, at: usize, change: impl FnOnce(&mut crate::model::Object)) {
        self.begin(Kind::Other);
        if let Some(object) = self.paragraph_mut(address).and_then(|p| p.object_mut(at)) {
            change(object);
        }
        self.end(Kind::Other);
    }
}

/// How many tables are inside of each other.
fn depth(blocks: &[Block]) -> usize {
    blocks.iter().map(|block| match block {
        Block::Table(table) => 1 + table.rows.iter().flat_map(|r| &r.cells).map(|c| depth(&c.blocks)).max().unwrap_or(0),
        _ => 0,
    }).max().unwrap_or(0)
}
