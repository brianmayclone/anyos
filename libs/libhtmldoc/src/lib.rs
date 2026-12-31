// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! HTML of the clipboard as blocks of a [`libdocument::Document`], and back.
//!
//! [`read`] takes what browsers, mail and office programs copy: paragraphs,
//! headings, letters, lists, tables, links and pictures inside of the text.
//! Nothing is ever loaded: a picture that is only named by an address is left out
//! and told in [`Pasted::losses`]. Scripts and forms are skipped, and links lead
//! only to the web, to mail and to telephone numbers.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod css;
mod image;
mod lists;
mod read;
mod state;
mod table;
mod tokens;
mod words;
mod write;

use alloc::vec::Vec;
use libdocument::{Block, Document, Loss};

/// Longer HTML is cut. Pictures are part of it.
pub const LONGEST: usize = 32 << 20;

/// What was read, for `Editor::paste`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pasted {
    pub blocks: Vec<Block>,
    pub losses: Vec<Loss>,
}

/// Lists and pictures are added to the document, styles are only looked up in it.
pub fn read(html: &str, document: &mut Document) -> Pasted {
    read::run(html, document)
}

/// The blocks as HTML without `<html>` and `<body>`. Formatting of styles is
/// written out, since the other program does not know them. Notes, comments and
/// hidden text are left out.
pub fn write(blocks: &[Block], document: &Document) -> alloc::string::String {
    write::run(blocks, document)
}
