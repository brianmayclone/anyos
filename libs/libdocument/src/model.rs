// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The document: blocks one after the other, and what they refer to.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use crate::format::Colour;
use crate::length::Length;
use crate::list::Lists;
use crate::page::Section;
use crate::style::Styles;
use crate::table::Table;
use crate::text::Paragraph;

/// Tables inside of tables. Readers turn what lies deeper into paragraphs.
pub const DEEPEST_TABLE: usize = 8;

/// Shared, so that a copy of a document for undoing costs little and the layout
/// knows by the address what has not changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Rc<Paragraph>),
    Table(Rc<Table>),
    /// Nothing is shown for it.
    Kept(Rc<Kept>),
}

impl Block {
    pub fn text(text: &str) -> Self {
        Block::Paragraph(Rc::new(Paragraph::new(text)))
    }
}

/// Something of a file that has no meaning here. Only the format that it comes
/// from writes it back, for all others it is a loss.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// "docx", "odt" and so on.
    pub format: &'static str,
    /// What the user is told, "Formula" for example. Empty for what nobody misses.
    pub label: String,
    pub data: Vec<u8>,
}

/// Things between the letters of a paragraph.
#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Picture(Rc<Picture>),
    Field(Field),
    PageBreak,
    ColumnBreak,
    /// A mark in the text, and a story with the note itself.
    Note { kind: NoteKind, story: usize },
    BookmarkStart(Rc<str>),
    BookmarkEnd(Rc<str>),
    /// A spreadsheet or something else that another program edits.
    Embedded(Rc<Embedded>),
    Kept(Rc<Kept>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Foot,
    End,
    Comment,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub kind: FieldKind,
    /// The text that it had when the file was saved.
    pub shown: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    PageNumber,
    PageCount,
    /// Date or time, with the pattern of the file.
    Date(String),
    /// The page or the text of a bookmark.
    PageOf(Rc<str>),
    TextOf(Rc<str>),
    /// The instruction of the file. The saved text stays.
    Other(String),
}

/// A PNG or JPEG file, or another kind that is shown as an empty frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    /// "png", "jpeg", "gif", "emf" and so on.
    pub kind: String,
    pub data: Rc<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// Number in `Document::media`.
    pub media: usize,
    pub width: Length,
    pub height: Length,
    /// Cut away on the left, top, right and bottom, in thousandths.
    pub crop: [i32; 4],
    /// `None` stands in the line like a letter.
    pub float: Option<Float>,
    /// A description for people who do not see it.
    pub about: String,
    pub kept: Option<Rc<Kept>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From {
    Page,
    Margin,
    /// The column for the horizontal place, the paragraph for the vertical one.
    #[default]
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    At(Length),
    /// Left or top.
    Start,
    Centre,
    /// Right or bottom.
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    #[default]
    Around,
    /// Text only above and below.
    Between,
    InFront,
    Behind,
}

/// A picture with a place of its own, which moves with its paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Float {
    pub across: (From, Spot),
    pub down: (From, Spot),
    pub wrap: Wrap,
    /// Room to the text on the left, top, right and bottom.
    pub gaps: [Length; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Embedded {
    /// "xlsx" for a spreadsheet.
    pub kind: String,
    pub data: Rc<Vec<u8>>,
    /// A file that it follows. It is read only if the user asks for it.
    pub source: Option<String>,
    /// The visible part, "Sheet1!A1:C5" for example.
    pub part: String,
    /// Shows it without the other program.
    pub picture: Picture,
}

/// Text outside of the body: a header, a footer or a note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Story {
    pub blocks: Vec<Block>,
    pub author: String,
    pub date: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub keywords: String,
    pub comment: String,
    /// As in "2026-12-31T18:35:00Z".
    pub created: String,
    pub changed: String,
}

/// Parts of a file that are missing in the document. Two of the same count once.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    DeepTables,
    Shapes,
    Formulas,
    Charts,
    TrackedChanges,
    Comments,
    Notes,
    Macros,
    Forms,
    Fonts,
    Encoding,
    Damaged,
    /// Named by the format itself, in English.
    Other(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub styles: Styles,
    pub lists: Lists,
    pub body: Vec<Block>,
    /// Pages of the last part of the document, see `Paragraph::section`.
    pub section: Rc<Section>,
    pub stories: Vec<Story>,
    pub media: Vec<Media>,
    pub about: About,
    /// Even pages have their own headers and footers.
    pub even_differs: bool,
    /// The larger of two gaps between paragraphs counts, not their sum.
    pub gaps_collapse: bool,
    /// Distance of the tab stops that no paragraph sets, 0 for the usual one.
    pub tab: Length,
    pub ground: Colour,
    pub losses: Vec<Loss>,
}

impl Document {
    /// A document with one empty paragraph and the usual styles.
    pub fn new() -> Self {
        Self { styles: crate::usual::styles(), body: alloc::vec![Block::Paragraph(Rc::default())], ..Default::default() }
    }

    pub fn lose(&mut self, what: Loss) {
        if !self.losses.contains(&what) {
            self.losses.push(what);
        }
    }

    /// The number of this file, which is added if it is not there yet.
    pub fn add_media(&mut self, kind: &str, data: Vec<u8>) -> usize {
        let same = self.media.iter().position(|m| m.kind == kind && *m.data == data);
        same.unwrap_or_else(|| {
            self.media.push(Media { kind: String::from(kind), data: Rc::new(data) });
            self.media.len() - 1
        })
    }
}

impl Document {
    /// Names of the parts that only a file of `format` can hold.
    pub fn kept_of(&self, format: &str) -> Vec<String> {
        fn walk(blocks: &[Block], format: &str, found: &mut Vec<String>) {
            let mut add = |kept: &Kept| {
                if kept.format == format && !kept.label.is_empty() && !found.contains(&kept.label) {
                    found.push(kept.label.clone());
                }
            };
            for block in blocks {
                match block {
                    Block::Kept(kept) => add(kept),
                    Block::Paragraph(paragraph) => paragraph.objects().iter().for_each(|object| {
                        if let Object::Kept(kept) = object {
                            add(kept);
                        }
                    }),
                    Block::Table(_) => {}
                }
            }
            for table in blocks.iter().filter_map(|b| if let Block::Table(table) = b { Some(table) } else { None }) {
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    if let Some(kept) = cell.kept.as_ref().filter(|k| k.format == format && !k.label.is_empty() && !found.contains(&k.label)) {
                        found.push(kept.label.clone());
                    }
                    walk(&cell.blocks, format, found);
                }
            }
        }
        let mut found = Vec::new();
        for blocks in core::iter::once(&self.body).chain(self.stories.iter().map(|s| &s.blocks)) {
            walk(blocks, format, &mut found);
        }
        found
    }
}
