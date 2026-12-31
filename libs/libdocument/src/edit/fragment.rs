// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Parts of a document that are copied, moved and pasted.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{Editor, Kind, Place, Selection};
use crate::layout::Address;
use crate::model::Block;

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
    pub fn paste(&mut self, blocks: Vec<Block>) {
        if blocks.is_empty() {
            return;
        }
        self.begin(Kind::Other);
        self.take_out();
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
        let mut blocks = blocks;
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
