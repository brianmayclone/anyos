// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! From a document to RTF. A file has to say for each paragraph what it looks
//! like, as programs do not work it out from the styles.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::layout::shape as shape_of;
use libdocument::{Block, Colour, Document, Look, Object, Paragraph, Shape, StyleId, DEEPEST_TABLE, OBJECT};
use librtf::{CellPlace, Content, Control, ParaFormat, Run, Section, Style};

use crate::controls::to_argb;
use crate::{letters, lists, pages, shape, styles, Origin};

pub(crate) struct Writer<'a> {
    pub document: &'a Document,
    pub out: librtf::Document,
    colours: BTreeMap<u32, i32>,
    extras: BTreeMap<Vec<Control>, u32>,
    links: BTreeMap<Rc<str>, u32>,
    /// The numbers of the lists in the file.
    lists: Vec<i32>,
    depth: usize,
    /// Notes inside of notes and headers.
    pub parts: usize,
}

/// `origin` is what `read` gave if the document comes from an RTF file.
pub fn write(document: &Document, origin: Option<&Origin>) -> Vec<u8> {
    let mut out = origin.map(|o| o.shell.clone()).unwrap_or_default();
    if out.colors.is_empty() {
        out.colors.push(0);
    }
    let mut colours = BTreeMap::new();
    for (at, color) in out.colors.iter().enumerate().skip(1).filter(|c| *c.1 != 0) {
        colours.entry(*color).or_insert(at as i32);
    }
    let numbers = lists::numbers(&document.lists, origin.map(|o| &o.shell));
    lists::put(&document.lists, &numbers, &mut out);
    let mut writer = Writer {
        document,
        out,
        colours,
        extras: BTreeMap::new(),
        links: BTreeMap::new(),
        lists: numbers,
        depth: 0,
        parts: 0,
    };
    // The usual font has the number that unformatted text takes.
    let usual = document.styles.look(None);
    let font = writer.out.font_named(&usual.font);
    if let Some(font) = writer.out.font(font) {
        writer.out.default_font = font.number;
    }
    writer.sheet();
    writer.settings();
    writer.blocks(&document.body, None);
    writer.end_of_sections();
    librtf::write(&writer.out)
}

impl Writer<'_> {
    pub fn colour(&mut self, colour: Colour) -> i32 {
        let color = to_argb(colour);
        if color == 0 {
            return 0;
        }
        let colors = &mut self.out.colors;
        *self.colours.entry(color).or_insert_with(|| {
            colors.push(color);
            colors.len() as i32 - 1
        })
    }

    fn intern(&mut self, words: Vec<Control>) -> u32 {
        if words.is_empty() {
            return 0;
        }
        if let Some(known) = self.extras.get(&words) {
            return *known;
        }
        self.out.extras.push(words.clone());
        let number = self.out.extras.len() as u32;
        self.extras.insert(words, number);
        number
    }

    pub fn blocks(&mut self, blocks: &[Block], cell: Option<CellPlace>) {
        let mut after_table = false;
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    self.paragraph(paragraph, cell);
                    after_table = false;
                }
                Block::Table(table) if cell.is_none() => {
                    if after_table {
                        self.paragraph(&pages::small_gap(self.document.styles.usual), None);
                    }
                    self.table(table);
                    after_table = true;
                }
                // The text of a table inside of a cell stays, one paragraph after the other.
                Block::Table(table) if self.depth < DEEPEST_TABLE => {
                    self.depth += 1;
                    table.rows.iter().flat_map(|r| &r.cells).for_each(|c| self.blocks(&c.blocks, cell));
                    self.depth -= 1;
                }
                _ => {}
            }
        }
    }

    /// The content of a header, or of a note, whose last paragraph stays open.
    pub fn part(&mut self, blocks: &[Block], open: bool) -> Vec<u8> {
        let paragraphs = core::mem::take(&mut self.out.paragraphs);
        let rows = core::mem::take(&mut self.out.rows);
        let sections = core::mem::take(&mut self.out.sections);
        self.parts += 1;
        self.blocks(blocks, None);
        self.parts -= 1;
        self.out.paragraphs.iter_mut().for_each(|p| p.ends_section = false);
        let data = librtf::write_part(&self.out, open);
        self.out.paragraphs = paragraphs;
        self.out.rows = rows;
        self.out.sections = sections;
        data
    }

    pub fn para_format(&mut self, shape: &Shape, style: Option<StyleId>) -> ParaFormat {
        let (mut format, words) = shape::format(shape, |colour| self.colour(colour));
        let mut extra = Vec::new();
        styles::name(&mut extra, "s", &self.document.styles, style);
        extra.extend(words);
        format.extra = self.intern(extra);
        format.item = shape.item.and_then(|item| {
            self.document.lists.level(item)?;
            let list = *self.lists.get(item.list)?;
            let marker = self.out.lists.get(item.list)?.levels.get(item.level as usize)?.marker;
            Some(librtf::Item { marker, level: item.level, list })
        });
        format
    }

    pub fn letter_style(&mut self, look: &Look, named: Option<StyleId>) -> Style {
        let (mut style, words) = letters::style(look, &mut self.out);
        // Also puts them into the table of the file.
        self.colour(look.colour);
        self.colour(look.ground);
        let mut extra = Vec::new();
        styles::name(&mut extra, "cs", &self.document.styles, named);
        extra.extend(words);
        style.extra = self.intern(extra);
        style
    }

    fn paragraph(&mut self, paragraph: &Paragraph, cell: Option<CellPlace>) {
        let document = self.document;
        let shape = shape_of(document, paragraph);
        let format = self.para_format(&shape, paragraph.style.or(document.styles.usual));
        let below = document.styles.look(paragraph.style);
        let mut runs = Vec::new();
        let mut objects = paragraph.objects().iter();
        for (range, span) in paragraph.runs() {
            let mut look = below.clone();
            document.styles.over(&mut look, span.style);
            look.put(&span.own);
            let mut style = self.letter_style(&look, span.style);
            style.link = span.link.as_ref().map_or(0, |link| self.link(link));
            for (number, text) in paragraph.text()[range].split(OBJECT).enumerate() {
                if number > 0 {
                    if let Some(content) = objects.next().and_then(|o| self.content(o)) {
                        runs.push(Run { style, content });
                    }
                }
                if !text.is_empty() {
                    runs.push(Run { style, content: Content::Text(String::from(text)) });
                }
            }
        }
        let mut mark = below;
        mark.put(&paragraph.mark);
        let mark = self.letter_style(&mark, None);
        let ends_section = paragraph.section.is_some() && cell.is_none() && self.parts == 0;
        self.out.paragraphs.push(librtf::Paragraph { format, runs, mark, cell, ends_section });
    }

    fn content(&mut self, object: &Object) -> Option<Content> {
        self.object_out(object)
    }

    fn link(&mut self, address: &Rc<str>) -> u32 {
        if let Some(known) = self.links.get(address) {
            return *known;
        }
        self.out.links.push(String::from(&**address));
        let number = self.out.links.len() as u32;
        self.links.insert(address.clone(), number);
        number
    }

    /// Each section after the first one is written where the one before it ends.
    fn end_of_sections(&mut self) {
        let document = self.document;
        let ends = document.body.iter().filter_map(|b| match b {
            Block::Paragraph(p) => p.section.as_ref(),
            _ => None,
        });
        for section in ends.skip(1).chain([&document.section]) {
            let (controls, groups) = self.section(section);
            self.out.sections.push(Section { controls, groups });
        }
        if !self.out.paragraphs.iter().any(|p| p.ends_section) {
            self.out.sections.clear();
        }
    }
}
