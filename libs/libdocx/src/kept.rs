// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What stands in `Kept::data` of this format. Everything a kept piece refers to is
//! named in it, so that it may move to another place of the document.

use crate::{FORMAT, NAMES};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::Kept;
use libopc::{xml, Error, Relationship};

/// Around the number of a link that stands for its id
const LINK: [char; 2] = ['\u{E000}', '\u{E001}'];
/// Between several elements
const NEXT: char = '\u{E002}';

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub uri: String,
    pub target: String,
    pub external: bool,
}

/// Elements as they were in the file, with numbers in place of relationship ids.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub links: Vec<Link>,
    xml: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Run,
    Line,
    Block,
    /// Properties of a table, a row, a cell or a section
    Properties,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Xml(Place, Raw),
    /// A field whose result is ordinary text up to `FieldEnd`
    FieldStart(String),
    FieldEnd,
    /// With the number of the story
    CommentStart(usize),
    CommentEnd(usize),
    /// A picture as it was read, and how the file wrote it
    Picture(String, Raw),
}

/// The writer uses the Transitional variant, and both cannot be mixed.
fn transitional(text: String) -> String {
    const STRICT: &str = "http://purl.oclc.org/ooxml/";
    if !text.contains(STRICT) {
        return text;
    }
    let mut text = text;
    for (strict, usual) in [
        ("wordprocessingml/main", "wordprocessingml/2006/main"),
        ("drawingml/main", "drawingml/2006/main"),
        ("drawingml/wordprocessingDrawing", "drawingml/2006/wordprocessingDrawing"),
        ("drawingml/picture", "drawingml/2006/picture"),
        ("drawingml/chart", "drawingml/2006/chart"),
        ("drawingml/diagram", "drawingml/2006/diagram"),
        ("officeDocument/math", "officeDocument/2006/math"),
        ("officeDocument/relationships", "officeDocument/2006/relationships"),
    ] {
        text = text.replace(&format!("{STRICT}{strict}"), &format!("http://schemas.openxmlformats.org/{usual}"));
    }
    text
}

/// The element that was just started, for parts without links.
pub fn capture(reader: &mut xml::Reader) -> Result<String, Error> {
    reader.capture().map(transitional)
}

impl Raw {
    /// Takes the element that was just started out of the file.
    pub fn capture(reader: &mut xml::Reader, links: &BTreeMap<String, Relationship>) -> Result<Raw, Error> {
        let mut raw = Raw { links: Vec::new(), xml: capture(reader)? };
        if links.is_empty() {
            return Ok(raw);
        }
        let mut ids: Vec<String> = Vec::new();
        let mut inner = xml::Reader::new(&raw.xml, NAMES);
        while let Some(event) = inner.more()? {
            let xml::Event::Start(tag) = event else { continue };
            for attr in &tag.attrs {
                if (attr.key.0 == "r" || attr.key == ("o", "relid")) && !ids.iter().any(|id| **id == *attr.value) {
                    if let Some(link) = links.get(&*attr.value) {
                        ids.push(link.id.clone());
                        raw.links.push(Link { uri: transitional(link.uri.clone()), target: link.target.clone(), external: link.external });
                    }
                }
            }
        }
        for (number, id) in ids.iter().enumerate() {
            let token = format!("=\"{}{number}{}\"", LINK[0], LINK[1]);
            raw.xml = raw.xml.replace(&format!("=\"{id}\""), &token).replace(&format!("='{id}'"), &token);
        }
        Ok(raw)
    }

    pub fn add(&mut self, other: Raw) {
        let first = self.links.len();
        let mut xml = other.xml;
        // From the back, so that a new number is never taken for an old one.
        for number in (0..other.links.len()).rev().filter(|_| first > 0) {
            xml = xml.replace(&format!("{}{number}{}", LINK[0], LINK[1]), &format!("{}{}{}", LINK[0], first + number, LINK[1]));
        }
        if !self.xml.is_empty() {
            self.xml.push(NEXT);
        }
        self.xml += &xml;
        self.links.extend(other.links);
    }

    /// The elements, one by one. `id` gives the id of a link in the new file.
    pub fn elements(&self, mut id: impl FnMut(&Link) -> String) -> Vec<String> {
        let mut xml = self.xml.clone();
        for (number, link) in self.links.iter().enumerate() {
            xml = xml.replace(&format!("{}{number}{}", LINK[0], LINK[1]), &id(link));
        }
        xml.split(NEXT).filter(|x| !x.is_empty()).map(String::from).collect()
    }

    /// The first link that a value of an attribute stands for.
    pub fn link(&self, value: &str) -> Option<&Link> {
        self.links.get(value.strip_prefix(LINK[0])?.strip_suffix(LINK[1])?.parse::<usize>().ok()?)
    }

    pub fn xml(&self) -> &str {
        &self.xml
    }

    pub fn is_empty(&self) -> bool {
        self.xml.is_empty()
    }

    fn encode(&self, out: &mut String) {
        *out += &format!("{}\n", self.links.len());
        for link in &self.links {
            // Line feeds cannot be in an address.
            *out += &format!("{}{}\n{}\n", if link.external { '1' } else { '0' }, link.uri.replace('\n', ""), link.target.replace('\n', ""));
        }
        *out += &self.xml;
    }

    fn decode(text: &str) -> Option<Raw> {
        let (count, mut rest) = text.split_once('\n')?;
        let mut raw = Raw::default();
        for _ in 0..count.parse::<usize>().ok()? {
            let (uri, more) = rest.split_once('\n')?;
            let (target, more) = more.split_once('\n')?;
            raw.links.push(Link { uri: uri.get(1..)?.into(), target: target.into(), external: uri.starts_with('1') });
            rest = more;
        }
        raw.xml = rest.into();
        Some(raw)
    }
}

impl Mark {
    pub fn keep(&self, label: &str) -> Rc<Kept> {
        let mut data = String::new();
        match self {
            Mark::Xml(place, raw) => {
                data += match place {
                    Place::Run => "run\n",
                    Place::Line => "line\n",
                    Place::Block => "block\n",
                    Place::Properties => "properties\n",
                };
                raw.encode(&mut data);
            }
            Mark::FieldStart(instruction) => data += &format!("field\n{instruction}"),
            Mark::FieldEnd => data += "field end\n",
            Mark::CommentStart(story) => data += &format!("comment\n{story}"),
            Mark::CommentEnd(story) => data += &format!("comment end\n{story}"),
            Mark::Picture(signature, raw) => {
                data += &format!("picture\n{}\n", signature.replace('\n', " "));
                raw.encode(&mut data);
            }
        }
        Rc::new(Kept { format: FORMAT, label: label.to_string(), data: data.into_bytes() })
    }

    /// None for another format.
    pub fn of(kept: &Kept) -> Option<Mark> {
        if kept.format != FORMAT {
            return None;
        }
        let (kind, rest) = core::str::from_utf8(&kept.data).ok()?.split_once('\n')?;
        let xml = |place| Some(Mark::Xml(place, Raw::decode(rest)?));
        match kind {
            "run" => xml(Place::Run),
            "line" => xml(Place::Line),
            "block" => xml(Place::Block),
            "properties" => xml(Place::Properties),
            "field" => Some(Mark::FieldStart(rest.into())),
            "field end" => Some(Mark::FieldEnd),
            "comment" => Some(Mark::CommentStart(rest.parse().ok()?)),
            "comment end" => Some(Mark::CommentEnd(rest.parse().ok()?)),
            "picture" => {
                let (signature, raw) = rest.split_once('\n')?;
                Some(Mark::Picture(signature.into(), Raw::decode(raw)?))
            }
            _ => None,
        }
    }
}
