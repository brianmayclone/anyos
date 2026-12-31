// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! RTF files as [`libdocument::Document`], and text files too.
//!
//! [`read`] gives the document and an [`Origin`]: fonts, colours and settings
//! that the parts kept in the document refer to. Give it back to [`write`] if the
//! document is saved as RTF again. [`losses`] says what RTF cannot hold.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod controls;
mod language;
mod letters;
mod lists;
mod losses;
mod object;
mod objects_out;
mod pages;
pub mod plain;
mod reader;
mod shape;
mod styles;
mod table;
mod table_out;
mod writer;

pub use librtf::{looks_like_rtf, Error};
pub use losses::losses;
pub use reader::read;
pub use writer::write;

/// The name in `libdocument::Kept::format`.
pub const FORMAT: &str = "rtf";

/// What is left of the file besides the document.
#[derive(Clone, Debug, Default)]
pub struct Origin {
    shell: librtf::Document,
}
