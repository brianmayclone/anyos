// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! From RTF to a document.

use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::layout::shape as shape_of;
use libdocument::{Block, Document, Letters, Loss, Paragraph, Span, StyleId};
use librtf::{Content, Losses};

use crate::controls::has;
use crate::lists::{self, Neighbours};
use crate::{letters, shape, styles, Error, Origin};

/// Tables that are copied for each header and note, in entries.
const MOST_COPIED: usize = 60_000_000;

pub(crate) struct Reader<'a> {
    pub source: &'a librtf::Document,
    pub out: Document,
    names: styles::Names,
    neighbours: Neighbours,
    letters: letters::Missed,
    shapes: shape::Missed,
    /// The last formats of letters, as neighbours often have the same.
    looks: Vec<(librtf::Style, Option<StyleId>, Option<StyleId>, Rc<Letters>)>,
    pub depth: usize,
    copied: usize,
}

pub fn read(bytes: &[u8]) -> Result<(Document, Origin), Error> {
    let mut source = librtf::read_whole(bytes)?;
    let (styles, names) = styles::read(&source);
    let out = Document { styles, lists: lists::lists(&source), ..Default::default() };
    let mut reader = Reader {
        source: &source,
        out,
        names,
        neighbours: Neighbours::default(),
        letters: Default::default(),
        shapes: Default::default(),
        looks: Vec::new(),
        depth: 0,
        copied: 0,
    };
    reader.settings();
    let mut body = reader.blocks(&source);
    reader.sections(&mut body);
    reader.name_losses();
    let mut document = reader.out;
    document.body = body;
    let groups = core::mem::take(&mut source.groups);
    source.groups = groups.into_iter().filter(|g| !crate::pages::is_own_group(g)).collect();
    source.paragraphs = Vec::new();
    source.rows = Vec::new();
    source.sheet = Vec::new();
    source.sections = Vec::new();
    source.extras = Vec::new();
    source.links = Vec::new();
    Ok((document, Origin { shell: source }))
}

impl Reader<'_> {
    pub fn blocks(&mut self, part: &librtf::Document) -> Vec<Block> {
        self.looks.clear();
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(paragraph) = part.paragraphs.get(at) {
            if paragraph.cell.is_some() {
                let rows = part.paragraphs[at..].iter().take_while(|p| p.cell.is_some()).count();
                self.tables(part, at..at + rows, &mut out);
                at += rows;
            } else {
                out.push(Block::Paragraph(Rc::new(self.paragraph(part, paragraph))));
                at += 1;
            }
        }
        out
    }

    /// The blocks of a header or a note. Nothing if it cannot be taken apart.
    pub fn part(&mut self, group: &[u8]) -> Option<Vec<Block>> {
        let source = self.source;
        let words: usize = source.lists.iter().map(|l| 1 + l.levels.len()).sum::<usize>() + source.sheet.len() + source.extras.len();
        self.copied += source.colors.len() + source.fonts.len() + source.settings.len() + words;
        if self.depth >= 3 || self.copied > MOST_COPIED {
            return None;
        }
        let mut part = librtf::read_part(source, group).ok()?;
        part.settings = source.settings.clone();
        self.lose(part.losses);
        self.depth += 1;
        let blocks = self.blocks(&part);
        self.depth -= 1;
        self.looks.clear();
        Some(blocks)
    }

    pub fn paragraph(&mut self, part: &librtf::Document, from: &librtf::Paragraph) -> Paragraph {
        let style = styles::of_paragraph(&self.names, part.extra(from.format.extra));
        let mut full = shape::shape(part, &from.format, &mut self.shapes);
        full.item = self.neighbours.place(from.format.item, self.source, &mut self.out.lists);
        let mut out = Paragraph::default();
        out.style = style;
        // What the paragraph would look like with nothing but its style and its list.
        if full.item != self.out.styles.shape(style).item {
            out.own.item = Some(full.item);
        }
        let below = shape_of(&self.out, &out);
        let item = out.own.item;
        out.own = full.beyond(&below);
        out.own.item = item;
        for run in &from.runs {
            let extra = part.extra(run.style.extra);
            if has(extra, "deleted") {
                self.out.lose(Loss::TrackedChanges);
                continue;
            }
            let letters = styles::of_letters(&self.names, extra);
            let link = (run.style.link != 0).then(|| Rc::from(part.link(run.style.link)));
            let own = self.own_letters(part, &run.style, style, letters);
            let span = Span { end: 0, style: letters, own, link };
            match &run.content {
                Content::Text(text) => out.push(text, span),
                Content::Picture(picture) => self.picture(picture, span, &mut out),
                Content::Object(object) => self.object(object, span, &mut out),
            }
        }
        out.mark = (*self.own_letters(part, &from.mark, style, None)).clone();
        out
    }

    fn own_letters(&mut self, part: &librtf::Document, from: &librtf::Style, paragraph: Option<StyleId>, letters: Option<StyleId>) -> Rc<Letters> {
        let from = librtf::Style { link: 0, ..*from };
        let known = self.looks.iter().find(|l| l.0 == from && l.1 == paragraph && l.2 == letters);
        if let Some(known) = known {
            return known.3.clone();
        }
        let mut below = self.out.styles.look(paragraph);
        self.out.styles.over(&mut below, letters);
        let own = Rc::new(letters::look(part, &from, &mut self.letters).beyond(&below));
        if self.looks.len() == 8 {
            self.looks.remove(0);
        }
        self.looks.push((from, paragraph, letters, own.clone()));
        own
    }

    fn lose(&mut self, losses: Losses) {
        for (what, loss) in [
            (Losses::NESTED_TABLES, Loss::DeepTables),
            (Losses::ENCODING, Loss::Encoding),
            (Losses::DAMAGED, Loss::Damaged),
            (Losses::OTHER, Loss::Other("Special features of other programs".into())),
        ] {
            if losses.has(what) {
                self.out.lose(loss);
            }
        }
    }

    fn name_losses(&mut self) {
        self.lose(self.source.losses);
        for (missed, loss) in [
            (self.letters.changes, Loss::TrackedChanges),
            (self.letters.effects, Loss::Other("Effects of letters".into())),
            (self.shapes.frames, Loss::Other("Text frames".into())),
            (self.shapes.lines, Loss::Other("Double and dotted lines".into())),
        ] {
            if missed {
                self.out.lose(loss);
            }
        }
    }

    pub fn missed_lines(&mut self) {
        self.shapes.lines = true;
    }
}
