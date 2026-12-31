// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The file that a document came from.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use crate::kept::Raw;
use libdocument::{Border, Borders, TableFormat, Length, List, ListShape, NoteKind, Style, StyleId, StyleKind, Letters, Para};
use libopc::Package;

/// What was read, together with how the file wrote it. As long as the first is
/// unchanged, the second goes back to the file.
pub struct Known<T> {
    pub value: T,
    pub xml: String,
}

/// Lines around a table, between rows and between columns, and the room in its cells
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableLines {
    pub borders: Borders,
    pub between: [Border; 2],
    pub padding: [Length; 4],
}

impl TableLines {
    pub fn of(format: &TableFormat) -> Self {
        TableLines { borders: format.borders, between: [format.between_rows, format.between_columns], padding: format.padding }
    }
}

/// Keeps the file for [`crate::write`].
pub struct Origin {
    pub(crate) package: Package,
    /// Name of the main part
    pub(crate) main: String,
    /// By their key
    pub(crate) styles: BTreeMap<(u8, String), Known<Style>>,
    pub(crate) defaults: Option<Known<(Letters, Para)>>,
    /// The list of built-in styles
    pub(crate) latent: String,
    /// By the number in `Lists::shapes`, with the id
    pub(crate) shapes: Vec<(Known<ListShape>, i64)>,
    /// With the id
    pub(crate) lists: Vec<(Known<List>, i64)>,
    /// Pictures that stand as bullets
    pub(crate) bullets: Raw,
    /// Ids of the notes by story
    pub(crate) notes: BTreeMap<usize, i64>,
    /// The lines above footnotes and endnotes, which are notes in the file
    pub(crate) lines: [String; 3],
    /// Properties of the file that are not in `About`
    pub(crate) about: Raw,
    /// What tables have from their style, by the number of the style
    pub(crate) tables: BTreeMap<u32, TableLines>,
    pub(crate) even_differs: bool,
    pub(crate) tab: Length,
}

impl Origin {
    /// The file has macros. They stay in it, so it has to be saved as DOCM.
    pub fn has_macros(&self) -> bool {
        self.package.content_type(&self.main).is_some_and(|kind| kind.contains("macroEnabled"))
    }

    pub(crate) fn style(&self, style: &Style) -> Option<&Known<Style>> {
        self.styles.get(&(kind_number(style.kind), style.key.clone()))
    }
}

pub(crate) fn kind_number(kind: StyleKind) -> u8 {
    match kind {
        StyleKind::Paragraph => 0,
        StyleKind::Letters => 1,
        StyleKind::Table => 2,
        StyleKind::List => 3,
    }
}

pub(crate) fn note_number(kind: NoteKind) -> usize {
    match kind {
        NoteKind::Foot => 0,
        NoteKind::End => 1,
        NoteKind::Comment => 2,
    }
}

/// Style numbers by kind and key
pub(crate) type StyleMap = BTreeMap<(u8, String), StyleId>;
