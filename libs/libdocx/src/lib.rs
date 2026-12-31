// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! DOCX files (ECMA-376, WordprocessingML) as documents of `libdocument`.
//!
//! [`read`] gives the document and its [`Origin`], the file it came from. [`write`]
//! takes both and puts back unchanged what nobody touched and what is not known
//! here. What cannot be kept is in `Document::losses`. Macros are never run.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod kept;
mod origin;
mod read;
mod value;
mod write;

pub use origin::Origin;
pub use read::read;
pub use write::{losses, write};

/// What DOC files have in common with this format
pub mod office {
    pub use crate::read::drawing::kind as picture_kind;
    pub use crate::read::fields::{Fields, Step};
    pub use crate::value::symbol;
}

/// The name in `Kept::format`.
pub const FORMAT: &str = "docx";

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

/// Namespaces of the Transitional and of the Strict variant.
const NAMES: &[(&str, &str)] = &[
    ("w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
    ("w", "http://purl.oclc.org/ooxml/wordprocessingml/main"),
    ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("r", "http://purl.oclc.org/ooxml/officeDocument/relationships"),
    ("wp", "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"),
    ("wp", "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing"),
    ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    ("a", "http://purl.oclc.org/ooxml/drawingml/main"),
    ("pic", "http://schemas.openxmlformats.org/drawingml/2006/picture"),
    ("pic", "http://purl.oclc.org/ooxml/drawingml/picture"),
    ("m", "http://schemas.openxmlformats.org/officeDocument/2006/math"),
    ("m", "http://purl.oclc.org/ooxml/officeDocument/math"),
    ("mc", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
    ("v", "urn:schemas-microsoft-com:vml"),
    ("o", "urn:schemas-microsoft-com:office:office"),
    ("cp", "http://schemas.openxmlformats.org/package/2006/metadata/core-properties"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("dcterms", "http://purl.org/dc/terms/"),
];
