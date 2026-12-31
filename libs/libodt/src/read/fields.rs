// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Fields of the text, and patterns of dates.

use super::styles::Source;
use super::State;
use crate::{Error, NAMES};
use alloc::{format, rc::Rc, string::String};
use libdocument::{Field, FieldKind};
use libopc::xml::{Reader, Tag};

/// Elements of the text that show a value of their own
fn is_field(name: &str) -> bool {
    matches!(name, "time" | "chapter" | "sheet-name" | "title" | "subject" | "keywords" | "description" | "initial-creator" | "creator"
        | "author-name" | "author-initials" | "file-name" | "template-name" | "sequence" | "sequence-ref" | "note-ref" | "reference-ref"
        | "bookmark-ref" | "page-continuation" | "page-variable-set" | "page-variable-get" | "variable-set" | "variable-get" | "variable-input"
        | "user-field-get" | "user-field-input" | "expression" | "text-input" | "placeholder" | "conditional-text" | "hidden-text"
        | "hidden-paragraph" | "database-display" | "database-name" | "database-row-number" | "dde-connection" | "measure" | "drop-down"
        | "creation-date" | "creation-time" | "modification-date" | "modification-time" | "print-date" | "print-time" | "printed-by"
        | "editing-cycles" | "editing-duration" | "paragraph-count" | "word-count" | "character-count" | "table-count" | "image-count"
        | "object-count" | "table-formula" | "date")
        || name.starts_with("sender-") || name.starts_with("user-defined")
}

/// Reads an element if it is a field.
pub fn read(reader: &mut Reader, tag: &Tag, state: &mut State) -> Result<Option<Field>, Error> {
    let text = |name: &str| tag.attr("text", name);
    let (space, name) = tag.key();
    let named = || text("ref-name").map(Rc::from);
    let kind = match (space, name) {
        ("text", "page-number") if text("page-adjust").is_none() && matches!(text("select-page"), None | Some("current")) => {
            Some(FieldKind::PageNumber)
        }
        ("text", "page-count") => Some(FieldKind::PageCount),
        ("text", "bookmark-ref") => match text("reference-format") {
            Some("page") => named().map(FieldKind::PageOf),
            Some("text") => named().map(FieldKind::TextOf),
            _ => None,
        },
        ("text", "date") if text("fixed") != Some("true") && text("date-adjust").is_none() => {
            let pattern = tag.attr("style", "data-style-name").and_then(|name| state.patterns.get(name)).cloned();
            Some(FieldKind::Date(pattern.unwrap_or_default()))
        }
        ("text", "page-number") => None,
        ("text", name) if is_field(name) => None,
        _ => return Ok(None),
    };
    Ok(Some(match kind {
        Some(kind) => Field { kind, shown: reader.text()? },
        None => {
            let xml = reader.capture()?;
            let mut inner = Reader::new(&xml, NAMES);
            inner.root()?;
            Field { shown: inner.text()?, kind: FieldKind::Other(xml) }
        }
    }))
}

/// `number:date-style` as a pattern such as "dd.MM.yyyy"
pub fn pattern(source: &Source, state: &mut State) -> Result<(), Error> {
    let mut out = String::new();
    let mut reader = Reader::new(&source.xml, NAMES);
    reader.root()?;
    reader.children(|reader, tag| {
        let long = tag.attr("number", "style") == Some("long");
        let month_name = tag.attr("number", "textual") == Some("true");
        let piece = match (tag.key().1, long) {
            ("day", false) => "d",
            ("day", true) => "dd",
            ("month", false) if month_name => "MMM",
            ("month", true) if month_name => "MMMM",
            ("month", false) => "M",
            ("month", true) => "MM",
            ("year", false) => "yy",
            ("year", true) => "yyyy",
            ("day-of-week", false) => "ddd",
            ("day-of-week", true) => "dddd",
            ("hours", false) => "H",
            ("hours", true) => "HH",
            ("minutes", false) => "m",
            ("minutes", true) => "mm",
            ("seconds", false) => "s",
            ("seconds", true) => "ss",
            ("am-pm", _) => "AM/PM",
            ("text", _) => {
                let text = reader.text()?;
                let quoted = text.contains(char::is_alphabetic);
                out += &if quoted { format!("'{}'", text.replace('\'', "")) } else { text };
                ""
            }
            _ => "",
        };
        out += piece;
        Ok::<(), Error>(())
    })?;
    state.patterns.insert(source.name.clone(), out);
    Ok(())
}
