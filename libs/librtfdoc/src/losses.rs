// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What a document has that an RTF file cannot hold.

use alloc::string::String;
use alloc::vec::Vec;

use libdocument::{Block, Document, Kept, Loss, Object, Picture};

use crate::objects_out::kind_word;
use crate::FORMAT;

pub fn losses(document: &Document) -> Vec<Loss> {
    let mut found = Losses { document, list: document.losses.clone() };
    found.blocks(&document.body, false);
    document.stories.iter().for_each(|s| found.blocks(&s.blocks, false));
    if document.ground != libdocument::Colour::Auto {
        found.other("Colour of the pages");
    }
    found.list
}

struct Losses<'a> {
    document: &'a Document,
    list: Vec<Loss>,
}

impl Losses<'_> {
    fn add(&mut self, loss: Loss) {
        if !self.list.contains(&loss) {
            self.list.push(loss);
        }
    }

    fn other(&mut self, name: &str) {
        self.add(Loss::Other(String::from(name)));
    }

    fn kept(&mut self, kept: &Kept) {
        if kept.format != FORMAT && !kept.label.is_empty() {
            self.other(&kept.label);
        }
    }

    fn picture(&mut self, picture: &Picture) {
        let media = self.document.media.get(picture.media);
        let known = media.is_some_and(|m| matches!(m.kind.as_str(), "png" | "jpeg" | "jpg") || kind_word(&m.kind).is_some());
        if !known {
            self.other("Pictures in other formats");
        }
        if !picture.about.is_empty() {
            self.other("Descriptions of pictures");
        }
        if let Some(kept) = &picture.kept {
            self.kept(kept);
        }
    }

    fn blocks(&mut self, blocks: &[Block], in_cell: bool) {
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => paragraph.objects().iter().for_each(|o| self.object(o)),
                Block::Table(table) => {
                    if in_cell {
                        self.add(Loss::DeepTables);
                    }
                    if in_cell && table.rows.is_empty() {
                        continue;
                    }
                    table.rows.iter().flat_map(|r| &r.cells).for_each(|c| self.blocks(&c.blocks, true));
                }
                Block::Kept(kept) => self.kept(kept),
            }
        }
    }

    fn object(&mut self, object: &Object) {
        match object {
            Object::Picture(picture) => self.picture(picture),
            Object::Embedded(embedded) => {
                self.other("Embedded tables stay as pictures");
                self.picture(&embedded.picture);
            }
            Object::Kept(kept) => self.kept(kept),
            _ => {}
        }
    }
}
