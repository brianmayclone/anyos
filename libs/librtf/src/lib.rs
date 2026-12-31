// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! RTF documents for every program of anyOS.
//!
//! [`read`] turns a file into a [`Document`], [`write`] makes a file of it. What
//! the document has no field for is kept as it stands in the file and written
//! back: styles, headers, notes, fields, foreign pictures and more. What cannot
//! be kept is named in [`Document::losses`], so that a program can tell before
//! it saves. Files are not trusted: sizes are bounded, damage never panics.
//! [`read_whole`] is for programs with pages, that also know styles and sections.
//! [`plain`] reads and writes text files in their own encoding.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod codepage;
mod inline;
pub mod list;
pub mod model;
pub mod plain;
pub mod prolog;
mod read;
mod sheet;
mod table;
pub mod token;
mod words;
mod write;

pub use model::*;
pub use read::{looks_like_rtf, read, read_part, read_whole, Error};
pub use words::describes_section;
pub use write::{dimensions, escaped, item_indent, raw_picture, write, write_part};
