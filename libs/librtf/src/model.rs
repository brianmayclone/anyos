// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What an RTF document consists of here: paragraphs of runs, plus everything
//! the reader has only stored to write it back unchanged. References are
//! numbers from 1 into the tables of the document, 0 stands for none.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// A control word that is kept as it was read.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Control {
    pub word: String,
    pub value: Option<i32>,
}

impl Control {
    pub fn new(word: &str, value: Option<i32>) -> Self {
        Self { word: String::from(word), value }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    /// The number in the file.
    pub number: i32,
    pub name: String,
    pub charset: i32,
    /// The entry of the file, with everything it says besides the name.
    pub raw: Vec<u8>,
}

/// Formatting of characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub shift: Shift,
    /// Number in `Document::fonts`.
    pub font: u16,
    /// Size in half points, 0 is the usual one of 12 points.
    pub half_points: u16,
    /// `0xFFRRGGBB`, 0 is automatic.
    pub color: u32,
    pub background: u32,
    /// Number in `Document::links`.
    pub link: u32,
    /// Number in `Document::extras`.
    pub extra: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shift {
    #[default]
    None,
    Super,
    Sub,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Marker {
    #[default]
    Bullet,
    Decimal,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
}

/// The place of a paragraph in a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub marker: Marker,
    /// From 0 to 8.
    pub level: u8,
    /// The number of a list in `Document::lists`. With 0 the neighbouring
    /// items without a number form a list of their own.
    pub list: i32,
}

/// Lengths are in twips, 1440 to the inch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParaFormat {
    pub align: Align,
    pub left: i32,
    pub right: i32,
    /// Additional indent of the first line, often negative.
    pub first: i32,
    pub before: i32,
    pub after: i32,
    /// In 240ths of a line with `line_factor`, else in twips: at least this
    /// height, or exactly this one if negative. 0 is automatic.
    pub line: i32,
    pub line_factor: bool,
    pub item: Option<Item>,
    /// Number in `Document::extras`.
    pub extra: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellPlace {
    /// Index into `Document::rows`.
    pub row: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paragraph {
    pub format: ParaFormat,
    pub runs: Vec<Run>,
    /// Style of the paragraph mark, which gives an empty paragraph its height.
    pub mark: Style,
    pub cell: Option<CellPlace>,
    /// The next section begins after this paragraph. Only from `read_whole`.
    pub ends_section: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub style: Style,
    pub content: Content,
}

/// In texts, U+2028 is a line break inside the paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Picture(Picture),
    Object(Object),
}

pub const LINE_BREAK: char = '\u{2028}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// A PNG or JPEG file.
    pub data: Vec<u8>,
    /// Shown size in twips, 0 if the file does not say.
    pub width: u32,
    pub height: u32,
    /// Cut edges and the like.
    pub controls: Vec<Control>,
}

/// Something in the text that is shown as a box and written back as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub kind: ObjectKind,
    pub label: String,
    pub raw: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    PageBreak,
    Field,
    Note,
    Comment,
    Picture,
    Shape,
    Embedded,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub controls: Vec<Control>,
    pub cells: Vec<CellFormat>,
}

impl Row {
    /// How much there is to keep and to write.
    pub(crate) fn words(&self) -> usize {
        self.controls.len() + self.cells.iter().map(|c| 1 + c.controls.len()).sum::<usize>()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellFormat {
    /// Right edge in twips.
    pub right: i32,
    pub controls: Vec<Control>,
}

/// A list of the file that items refer to with `Item::list`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub number: i32,
    pub levels: Vec<Level>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub marker: Marker,
    pub start: i32,
    /// The characters U+0000 to U+0008 stand for the numbers of the levels.
    pub text: String,
    pub left: i32,
    pub first: i32,
    /// After the number comes 0 a tab, 1 a space, 2 nothing.
    pub follow: u8,
}

/// The pages of a part of the document, as `read_whole` gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    pub controls: Vec<Control>,
    /// Its headers and footers.
    pub groups: Vec<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    Paragraph,
    Letters,
}

/// A style of the file. Paragraphs name it in `extras` with `s`, letters with `cs`.
/// Its formatting is complete, with what comes from its parents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetStyle {
    pub number: i32,
    pub kind: SheetKind,
    pub name: String,
    pub based: Option<i32>,
    pub next: Option<i32>,
    pub format: ParaFormat,
    pub style: Style,
}

/// Parts of a file that a later `write` would not contain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Losses(pub u32);

impl Losses {
    /// Tables inside of tables become text.
    pub const NESTED_TABLES: u32 = 1;
    /// Sections with their own columns, margins or headers.
    pub const SECTIONS: u32 = 2;
    pub const BOOKMARKS: u32 = 4;
    /// Text in a character set that is not known here.
    pub const ENCODING: u32 = 8;
    /// The end of the file is missing or its groups do not match.
    pub const DAMAGED: u32 = 16;
    pub const OTHER: u32 = 32;

    pub fn add(&mut self, what: u32) {
        self.0 |= what;
    }
    pub fn has(self, what: u32) -> bool {
        self.0 & what != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub codepage: u16,
    pub default_font: i32,
    pub fonts: Vec<Font>,
    /// In the order of the file. 0 is the automatic colour.
    pub colors: Vec<u32>,
    pub links: Vec<String>,
    pub extras: Vec<Vec<Control>>,
    pub lists: Vec<List>,
    pub rows: Vec<Rc<Row>>,
    pub paragraphs: Vec<Paragraph>,
    /// Groups before the text: styles, title and author, headers and footers.
    pub groups: Vec<Vec<u8>>,
    /// The lists of the file, without the braces around the tables.
    pub raw_lists: Vec<u8>,
    pub raw_overrides: Vec<u8>,
    /// Paper, margins and other settings of the whole document.
    pub settings: Vec<Control>,
    /// The sections after the first one, whose pages are in `settings` and `groups`.
    pub sections: Vec<Section>,
    /// Styles from `read_whole`. Otherwise they are one of the `groups`.
    pub sheet: Vec<SheetStyle>,
    /// Paragraphs of the file only say how they differ from their style.
    pub by_style: bool,
    pub losses: Losses,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            codepage: 1252,
            default_font: 0,
            fonts: Vec::new(),
            colors: Vec::new(),
            links: Vec::new(),
            extras: Vec::new(),
            lists: Vec::new(),
            rows: Vec::new(),
            paragraphs: Vec::new(),
            groups: Vec::new(),
            raw_lists: Vec::new(),
            raw_overrides: Vec::new(),
            settings: Vec::new(),
            sections: Vec::new(),
            sheet: Vec::new(),
            by_style: false,
            losses: Losses::default(),
        }
    }
}

impl Document {
    pub fn link(&self, number: u32) -> &str {
        entry(&self.links, number).map_or("", String::as_str)
    }

    pub fn extra(&self, number: u32) -> &[Control] {
        entry(&self.extras, number).map_or(&[], Vec::as_slice)
    }

    pub fn font(&self, number: u16) -> Option<&Font> {
        entry(&self.fonts, number as u32)
    }

    /// The number of the font with this name, which is added if necessary.
    pub fn font_named(&mut self, name: &str) -> u16 {
        if name.is_empty() {
            return 0;
        }
        if let Some(at) = self.fonts.iter().position(|f| f.name == name && f.charset != 2) {
            return at as u16 + 1;
        }
        if self.fonts.len() >= u16::MAX as usize {
            return 0;
        }
        let number = self.fonts.iter().map(|f| f.number).max().map_or(0, |n| n.saturating_add(1));
        self.fonts.push(Font { number, name: String::from(name), charset: 0, raw: Vec::new() });
        self.fonts.len() as u16
    }
}

fn entry<T>(table: &[T], number: u32) -> Option<&T> {
    table.get((number as usize).checked_sub(1)?)
}
