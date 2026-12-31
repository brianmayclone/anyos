// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! ODT files (OpenDocument 1.2 to 1.4) as documents of `libdocument`.
//!
//! [`read`] gives the document and its [`Origin`], the file it came from. [`write`]
//! takes both and puts back unchanged what nobody touched and what is not known
//! here. What cannot be kept is in `Document::losses`. Macros are never run.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod image;
mod kept;
mod origin;
mod read;
mod value;
mod write;

pub use origin::Origin;
pub use read::read;
pub use write::{losses, write};

/// Places in all tables of a document. More than this is no text.
const MOST_CELLS: usize = 1 << 22;

/// The name in `Kept::format`.
pub const FORMAT: &str = "odt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A package, but no text document
    NotADocument,
    Package(libopc::Error),
}

impl From<libopc::Error> for Error {
    fn from(error: libopc::Error) -> Self {
        Error::Package(error)
    }
}

/// Short names of the namespaces, which are also the ones that are written.
const NAMES: &[(&str, &str)] = &[
    ("office", "urn:oasis:names:tc:opendocument:xmlns:office:1.0"),
    ("style", "urn:oasis:names:tc:opendocument:xmlns:style:1.0"),
    ("text", "urn:oasis:names:tc:opendocument:xmlns:text:1.0"),
    ("table", "urn:oasis:names:tc:opendocument:xmlns:table:1.0"),
    ("draw", "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"),
    ("fo", "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"),
    ("svg", "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"),
    ("number", "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0"),
    ("meta", "urn:oasis:names:tc:opendocument:xmlns:meta:1.0"),
    ("config", "urn:oasis:names:tc:opendocument:xmlns:config:1.0"),
    ("xlink", "http://www.w3.org/1999/xlink"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("loext", "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0"),
];
