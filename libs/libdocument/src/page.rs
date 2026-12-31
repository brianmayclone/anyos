// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Paper, margins, columns, and which header belongs to a page.

use alloc::rc::Rc;

use crate::format::Borders;
use crate::length::{Length, CENTIMETRE, TWIP};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Columns {
    pub count: u8,
    pub gap: Length,
    /// A line between them.
    pub line: bool,
}

impl Default for Columns {
    fn default() -> Self {
        Self { count: 1, gap: 720 * TWIP, line: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageSetup {
    pub width: Length,
    pub height: Length,
    pub top: Length,
    pub bottom: Length,
    pub left: Length,
    pub right: Length,
    /// Added on the side where the pages are bound.
    pub gutter: Length,
    /// From the edge of the paper to the header, and to the footer.
    pub header: Length,
    pub footer: Length,
    pub borders: Borders,
}

impl Default for PageSetup {
    /// A4 with margins of 2.5 centimetres.
    fn default() -> Self {
        let margin = CENTIMETRE / 2 * 5;
        Self {
            width: 21 * CENTIMETRE,
            height: 297 * (CENTIMETRE / 10),
            top: margin,
            bottom: margin,
            left: margin,
            right: margin,
            gutter: 0,
            header: CENTIMETRE / 4 * 5,
            footer: CENTIMETRE / 4 * 5,
            borders: Borders::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SectionStart {
    #[default]
    NewPage,
    /// On the same page.
    Continuous,
    EvenPage,
    OddPage,
    NewColumn,
}

/// Numbers of stories in `Document::stories`. `None` takes the one of the section before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Margins {
    pub usual: Option<usize>,
    pub first: Option<usize>,
    pub even: Option<usize>,
}

/// A part of the document with its own pages. It ends with the paragraph that has
/// it in `Paragraph::section`, the last one with the document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub start: SectionStart,
    pub page: PageSetup,
    pub columns: Columns,
    pub headers: Margins,
    pub footers: Margins,
    /// The first page has its own header and footer.
    pub first_differs: bool,
    /// The number of the first page. `None` goes on counting.
    pub number: Option<i32>,
    pub number_kind: crate::list::NumberKind,
    /// Settings of the format that are not known here.
    pub kept: Option<Rc<crate::model::Kept>>,
}
