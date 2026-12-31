// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What stands in `Kept::data` of this format. Everything a kept piece refers to is
//! named in it, so that it may move to another place of the document.

use crate::{FORMAT, NAMES};
use alloc::{collections::BTreeMap, collections::BTreeSet, format, rc::Rc, string::String, string::ToString, vec::Vec};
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

fn is_link(key: xml::Key) -> bool {
    key.0 == "r" || key == ("o", "relid")
}

/// Puts something else in the place of every number of a link.
fn each_number(xml: &str, mut put: impl FnMut(usize) -> String) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some((before, after)) = rest.split_once(LINK[0]) {
        out += before;
        rest = after;
        if let Some((number, after)) = after.split_once(LINK[1]) {
            if let Ok(number) = number.parse() {
                out += &put(number);
                rest = after;
            }
        }
    }
    out + rest
}

/// Calls `each` with the name and the place of the value of every attribute.
fn attributes<'a>(xml: &'a str, mut each: impl FnMut(&'a str, core::ops::Range<usize>)) {
    let mut at = 0;
    while let Some(start) = xml[at..].find('<').map(|n| at + n + 1) {
        let inside = &xml[start..];
        let other = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>")].into_iter().find(|(begin, _)| inside.starts_with(begin));
        if let Some((_, end)) = other {
            at = inside.find(end).map_or(xml.len(), |n| start + n + end.len());
            continue;
        }
        at = start;
        while let Some(next) = xml[at..].find(['=', '>']).map(|n| at + n) {
            let name = xml[at..next].trim_end();
            let value = next + 1 + xml[next + 1..].len() - xml[next + 1..].trim_start().len();
            at = next + 1;
            if xml[next..].starts_with('>') {
                break;
            }
            let Some(quote) = xml[value..].chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
            let Some(end) = xml[value + 1..].find(quote).map(|n| value + 1 + n) else { return };
            each(name.rsplit([' ', '\t', '\n', '\r']).next().unwrap_or(""), value + 1..end);
            at = end + 1;
        }
    }
}

/// The XML with the numbers of links in place of their ids.
fn with_numbers(xml: &str, ids: &BTreeMap<String, usize>) -> String {
    let mut prefixes: BTreeSet<&str> = BTreeSet::new();
    let mut found: Vec<(core::ops::Range<usize>, usize)> = Vec::new();
    attributes(xml, |name, value| {
        let space = NAMES.iter().any(|(short, uri)| matches!(*short, "r" | "o") && *uri == &xml[value.clone()]);
        if let (Some(prefix), true) = (name.strip_prefix("xmlns:"), space) {
            prefixes.insert(prefix);
        }
    });
    attributes(xml, |name, value| {
        let linked = name.split_once(':').is_some_and(|(prefix, _)| prefixes.contains(prefix));
        if let (true, Some(number)) = (linked, ids.get(&xml[value.clone()])) {
            found.push((value, *number));
        }
    });
    let mut out = String::with_capacity(xml.len());
    let mut at = 0;
    for (place, number) in found {
        out += &xml[at..place.start];
        out += &format!("{}{number}{}", LINK[0], LINK[1]);
        at = place.end;
    }
    out + &xml[at..]
}

impl Raw {
    /// Takes the element that was just started out of the file.
    pub fn capture(reader: &mut xml::Reader, links: &BTreeMap<String, Relationship>) -> Result<Raw, Error> {
        let mut raw = Raw { links: Vec::new(), xml: capture(reader)? };
        // These letters have a meaning here, those of the file are written as numbers.
        for letter in [LINK[0], LINK[1], NEXT] {
            if raw.xml.contains(letter) {
                raw.xml = raw.xml.replace(letter, &format!("&#x{:X};", letter as u32));
            }
        }
        if links.is_empty() {
            return Ok(raw);
        }
        let mut ids: BTreeMap<String, usize> = BTreeMap::new();
        let mut inner = xml::Reader::new(&raw.xml, NAMES);
        while let Some(event) = inner.more()? {
            let xml::Event::Start(tag) = event else { continue };
            for attr in &tag.attrs {
                if is_link(attr.key) && !ids.contains_key(&*attr.value) {
                    if let Some(link) = links.get(&*attr.value) {
                        ids.insert(link.id.clone(), raw.links.len());
                        raw.links.push(Link { uri: transitional(link.uri.clone()), target: link.target.clone(), external: link.external });
                    }
                }
            }
        }
        if !ids.is_empty() {
            raw.xml = with_numbers(&raw.xml, &ids);
        }
        Ok(raw)
    }

    pub fn add(&mut self, other: Raw) {
        let first = self.links.len();
        let xml = each_number(&other.xml, |number| format!("{}{}{}", LINK[0], first + number, LINK[1]));
        if !self.xml.is_empty() {
            self.xml.push(NEXT);
        }
        self.xml += &xml;
        self.links.extend(other.links);
    }

    /// The elements, one by one. `id` gives the id of a link in the new file.
    pub fn elements(&self, mut id: impl FnMut(&Link) -> String) -> Vec<String> {
        let mut ids: Vec<Option<String>> = alloc::vec![None; self.links.len()];
        let xml = each_number(&self.xml, |number| match (ids.get_mut(number), self.links.get(number)) {
            (Some(known), Some(link)) => known.get_or_insert_with(|| id(link)).clone(),
            _ => String::new(),
        });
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
