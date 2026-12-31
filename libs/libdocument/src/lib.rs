// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Text documents with pages.
//!
//! A [`Document`] has paragraphs, tables and pictures, formatted by styles and
//! own values. [`layout::Layout`] breaks it into pages. The library knows no file
//! format, no window and no font file: readers and writers are libraries of their
//! own, widths of letters come from a [`layout::Measure`], and what is on a page
//! goes to a [`layout::Paper`], which may be a window, a printer or a PDF file.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod edit;
pub mod format;
pub mod layout;
pub mod length;
pub mod list;
pub mod model;
pub mod page;
pub mod style;
pub mod table;
pub mod text;
pub mod usual;

pub use edit::{Editor, Place, Search, Selection, Step};
pub use format::{Align, Border, Borders, Colour, Item, Letters, LineHeight, Look, Para, Shape, Shift, Tab, TabKind, Underline};
pub use length::Length;
pub use list::{Level, List, ListShape, Lists, NumberKind, Numbers};
pub use model::*;
pub use page::{Columns, Margins, PageSetup, Section, SectionStart};
pub use style::{Style, StyleId, StyleKind, Styles};
pub use table::{Cell, Merge, Row, Table, TableFormat, Upright};
pub use text::{Paragraph, Span, LINE_BREAK, OBJECT};
