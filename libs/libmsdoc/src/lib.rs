// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! DOC files of Word 97 to 2003 (MS-DOC) as documents of `libdocument`.
//!
//! They are only read. To keep a changed document, it is saved as DOCX or ODT.
//! What is not taken over is in `Document::losses`. Macros are never run.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod about;
mod bytes;
mod drawing;
mod file;
mod letters;
mod lists;
mod para;
mod section;
mod styles;
mod table;
mod text;

pub use text::read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A container, but not one of Word
    NotADocument,
    /// Word 95 and older
    TooOld,
    /// It has a password
    Encrypted,
    Damaged,
    Container(libole::Error),
}

impl From<libole::Error> for Error {
    fn from(error: libole::Error) -> Self {
        Error::Container(error)
    }
}
