//! Just enough XML for the lists inside installer packages.
use crate::plist::unescape;
use crate::read::{Error, Result};
use alloc::{string::String, vec::Vec};

const BAD: Error = Error::Damaged("XML");
const DEPTH: usize = 130;
const MOST: usize = 4 << 20;

pub struct Element {
    pub name: String,
    attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
}

impl Element {
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.all(name).next()
    }
    pub fn all<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Element> + use<'a> {
        let name = String::from(name);
        self.children.iter().filter(move |c| c.name == name)
    }
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
    /// Text of a child, without spaces around it.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.child(name).map(|c| c.text.trim())
    }
    pub fn number(&self, name: &str) -> Option<u64> {
        self.value(name)?.parse().ok()
    }
}

fn attributes(mut text: &str) -> Result<Vec<(String, String)>> {
    let mut list = Vec::new();
    while let Some(at) = text.find('=') {
        let rest = text[at + 1..].trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\'')).ok_or(BAD)?;
        let end = rest[1..].find(quote).ok_or(BAD)? + 1;
        list.push((text[..at].trim().into(), unescape(&rest[1..end])?));
        text = &rest[end + 1..];
    }
    Ok(list)
}

/// Where the tag ends that begins with `text`. Quoted values may contain `>`.
fn tag_end(text: &str) -> Result<usize> {
    let mut quote = None;
    for (at, b) in text.bytes().enumerate() {
        match (quote, b) {
            (None, b'>') => return Ok(at),
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), b) if q == b => quote = None,
            _ => {}
        }
    }
    Err(BAD)
}

/// Returns the outermost element.
pub fn parse(data: &[u8]) -> Result<Element> {
    let mut rest = core::str::from_utf8(data).map_err(|_| BAD)?;
    let mut open: Vec<Element> = Vec::new();
    let mut count = 0;
    loop {
        let start = rest.find('<').ok_or(BAD)?;
        if let Some(top) = open.last_mut() {
            top.text.push_str(&unescape(&rest[..start])?);
        }
        rest = &rest[start..];
        if let Some(tail) = rest.strip_prefix("<![CDATA[") {
            let end = tail.find("]]>").ok_or(BAD)?;
            open.last_mut().ok_or(BAD)?.text.push_str(&tail[..end]);
            rest = &tail[end + 3..];
            continue;
        }
        if rest.starts_with("<!--") {
            rest = &rest[rest.find("-->").ok_or(BAD)? + 3..];
            continue;
        }
        let end = tag_end(rest)?;
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        let done = if let Some(name) = tag.strip_prefix('/') {
            open.pop().filter(|e| e.name == name.trim()).ok_or(BAD)?
        } else {
            let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let (name, more) = tag.split_once(|c: char| c.is_ascii_whitespace()).unwrap_or((tag, ""));
            count += 1;
            if name.is_empty() || open.len() == DEPTH || count > MOST {
                return Err(BAD);
            }
            let element = Element { name: name.into(), attributes: attributes(more)?, text: String::new(), children: Vec::new() };
            if !empty {
                open.push(element);
                continue;
            }
            element
        };
        match open.last_mut() {
            Some(parent) => parent.children.push(done),
            None => return Ok(done),
        }
    }
}
