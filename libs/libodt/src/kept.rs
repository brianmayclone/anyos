// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What stands in `Kept::data` of this format.

use crate::FORMAT;
use alloc::{format, rc::Rc, string::String, vec::Vec};
use libdocument::Kept;
use libopc::{xml, Error};

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// Whole elements
    Xml(String),
    /// The start of an element whose text is in the document up to `Close`, and what
    /// stands before the text, such as the rules of a table of contents
    Open(String),
    Close,
    /// The end of the text that a comment is about, with the number of the story
    CommentEnd(usize),
    /// A picture as it was read, and how the file wrote it
    Picture(String, String),
    /// Attributes and elements that belong to the properties of something
    Rest(Vec<(String, String)>, String),
}

/// Files of the package that a kept element shows: pictures and folders of objects.
pub fn files(xml: &str) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    let mut reader = xml::Reader::new(xml, crate::NAMES);
    while let Some(event) = reader.more()? {
        let xml::Event::Start(tag) = event else { continue };
        if let Some(name) = tag.attr("xlink", "href").and_then(inside) {
            found.push(name.into());
        }
    }
    Ok(found)
}

/// Names of styles in the attributes of a piece of XML.
pub fn references(xml: &str) -> Vec<Rc<str>> {
    let mut found = Vec::new();
    let mut reader = xml::Reader::new(xml, crate::NAMES);
    while let Ok(Some(event)) = reader.more() {
        let xml::Event::Start(tag) = event else { continue };
        let names = tag.attrs.iter().filter(|a| a.key.1.ends_with("style-name") || a.key.1 == "style-override");
        found.extend(names.filter(|a| !a.value.is_empty()).map(|a| Rc::from(&*a.value)));
    }
    found
}

/// The name of a part if the address leads into the package.
pub fn inside(address: &str) -> Option<&str> {
    let name = address.strip_prefix("./").unwrap_or(address);
    let outside = name.is_empty() || name.starts_with(['#', '/', '.']) || name.contains(':');
    (!outside).then_some(name)
}

impl Mark {
    pub fn keep(&self, label: &str) -> Rc<Kept> {
        let line = |text: &str| text.replace('\n', " ");
        let data = match self {
            Mark::Xml(xml) => format!("xml\n{xml}"),
            Mark::Open(xml) => format!("open\n{xml}"),
            Mark::Close => "close\n".into(),
            Mark::CommentEnd(story) => format!("comment end\n{story}"),
            Mark::Picture(signature, xml) => format!("picture\n{}\n{xml}", line(signature)),
            Mark::Rest(attrs, xml) => {
                let mut data = format!("rest\n{}\n", attrs.len());
                attrs.iter().for_each(|(name, value)| data += &format!("{name}\n{}\n", line(value)));
                data + xml
            }
        };
        Rc::new(Kept { format: FORMAT, label: label.into(), data: data.into_bytes() })
    }

    /// None for another format.
    pub fn of(kept: &Kept) -> Option<Mark> {
        if kept.format != FORMAT {
            return None;
        }
        let (kind, rest) = core::str::from_utf8(&kept.data).ok()?.split_once('\n')?;
        Some(match kind {
            "xml" => Mark::Xml(rest.into()),
            "open" => Mark::Open(rest.into()),
            "close" => Mark::Close,
            "comment end" => Mark::CommentEnd(rest.parse().ok()?),
            "picture" => {
                let (signature, xml) = rest.split_once('\n')?;
                Mark::Picture(signature.into(), xml.into())
            }
            "rest" => {
                let (count, mut rest) = rest.split_once('\n')?;
                let mut attrs = Vec::new();
                for _ in 0..count.parse::<usize>().ok()? {
                    let (name, more) = rest.split_once('\n')?;
                    let (value, more) = more.split_once('\n')?;
                    attrs.push((name.into(), value.into()));
                    rest = more;
                }
                Mark::Rest(attrs, rest.into())
            }
            _ => return None,
        })
    }
}

/// The start tag of an element, or None if it is empty.
pub fn start_tag(xml: &str) -> Option<&str> {
    let mut quote = None;
    for (at, byte) in xml.bytes().enumerate() {
        match (quote, byte) {
            (Some(q), _) if q == byte => quote = None,
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'>') => return (!xml[..at].ends_with('/')).then(|| &xml[..=at]),
            _ => {}
        }
    }
    None
}

/// The end tag that belongs to a start tag.
pub fn end_tag(start: &str) -> String {
    let name = start.trim_start_matches('<').split([' ', '\t', '\n', '\r', '>', '/']).next().unwrap_or("");
    format!("</{name}>")
}
