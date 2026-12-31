// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The formats of files that can be opened and saved.

use alloc::string::String;
use alloc::vec::Vec;
use libdocument::{Block, Document};

pub enum Refused {
    /// Not a file of this kind, or damaged.
    Damaged,
    TooLarge,
    /// Needs a password.
    Locked,
}

pub struct Format {
    /// Endings of its files. The first one is used for new files.
    pub endings: &'static [&'static str],
    /// In English.
    pub name: &'static str,
    pub looks_like: fn(&[u8]) -> bool,
    pub read: fn(&[u8]) -> Result<Document, Refused>,
    /// Formats without this are only read.
    pub write: Option<fn(&Document) -> Vec<u8>>,
    /// Holds nothing but text.
    pub plain: bool,
}

/// The first one is offered for new documents.
pub static FORMATS: &[Format] = &[
    Format { endings: &["txt"], name: "Plain text", looks_like: is_text, read: read_text, write: Some(write_text), plain: true },
];

/// A new document.
pub fn blank() -> Document {
    Document::new()
}

/// By what is in the file, not by its name.
pub fn of(data: &[u8]) -> Option<&'static Format> {
    FORMATS.iter().find(|f| (f.looks_like)(data))
}

pub fn by_path(path: &str) -> Option<&'static Format> {
    let ending = path.rsplit_once('.')?.1.to_ascii_lowercase();
    FORMATS.iter().find(|f| f.endings.contains(&ending.as_str()))
}

fn is_text(data: &[u8]) -> bool {
    !data[..data.len().min(4096)].contains(&0)
}

fn read_text(data: &[u8]) -> Result<Document, Refused> {
    let text = String::from_utf8_lossy(data);
    let mut document = blank();
    document.body = text.trim_start_matches('\u{FEFF}').lines().map(Block::text).collect();
    Ok(document)
}

fn write_text(document: &Document) -> Vec<u8> {
    libdocument::Editor::new(document.clone()).all_text().replace(['\u{FFFC}'], "").replace('\u{2028}', "\n").into_bytes()
}
