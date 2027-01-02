// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reading XML.

use crate::Error;
use alloc::{borrow::Cow, string::String, vec::Vec};

/// Elements inside each other
const MOST_DEPTH: usize = 512;
/// Namespaces that are known at one place
const MOST_SPACES: usize = 256;
/// Short name of a namespace that is not in the list of the caller
const UNKNOWN: &str = "?";

/// Short name of the namespace and the name itself, such as `("w", "p")`.
/// The first is "" without a namespace and "?" for one the caller did not list.
pub type Key<'a> = (&'a str, &'a str);

pub enum Event<'a> {
    Start(Tag<'a>),
    /// Comes for `<a/>` as well
    End(Key<'a>),
    /// One text may come in several pieces.
    Text(Cow<'a, str>),
    Eof,
}

pub struct Attr<'a> {
    pub key: Key<'a>,
    pub value: Cow<'a, str>,
}

pub struct Tag<'a> {
    key: Key<'a>,
    /// The name with the prefix that the file uses
    pub raw: &'a str,
    pub attrs: Vec<Attr<'a>>,
}

impl<'a> Tag<'a> {
    pub fn key(&self) -> Key<'a> {
        self.key
    }

    pub fn attr(&self, space: &str, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.key == (space, name)).map(|a| &*a.value)
    }
}

struct Space<'a> {
    prefix: &'a str,
    short: &'a str,
    uri: Cow<'a, str>,
}

struct Open<'a> {
    raw: &'a str,
    key: Key<'a>,
    /// Number of known namespaces outside of this element
    spaces: usize,
}

pub struct Reader<'a> {
    text: &'a str,
    at: usize,
    /// Where the last started element begins
    start: usize,
    names: &'a [(&'a str, &'a str)],
    open: Vec<Open<'a>>,
    spaces: Vec<Space<'a>>,
    /// The last tag was `<a/>`, its end still has to come
    empty: bool,
    had_root: bool,
}

pub(super) fn is_allowed(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{FFFD}' | '\u{10000}'..)
}

/// The text of an XML file in UTF-8 or UTF-16.
pub fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, Error> {
    let (rest, unit): (&[u8], fn([u8; 2]) -> u16) = match bytes {
        [0xFF, 0xFE, rest @ ..] => (rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => (rest, u16::from_be_bytes),
        [b'<', 0, ..] => (bytes, u16::from_le_bytes),
        [0, b'<', ..] => (bytes, u16::from_be_bytes),
        _ => {
            let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
            return core::str::from_utf8(bytes).map(Cow::Borrowed).map_err(|_| Error::Damaged);
        }
    };
    if rest.len() % 2 != 0 {
        return Err(Error::Damaged);
    }
    let units = rest.chunks_exact(2).map(|pair| unit([pair[0], pair[1]]));
    char::decode_utf16(units).collect::<Result<String, _>>().map(Cow::Owned).map_err(|_| Error::Damaged)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

/// Text with its references and line ends resolved.
fn resolve(raw: &str, attribute: bool) -> Result<Cow<'_, str>, Error> {
    let special = |b: u8| b == b'&' || b == b'\r' || attribute && (b == b'\n' || b == b'\t');
    let Some(first) = raw.bytes().position(special) else { return Ok(Cow::Borrowed(raw)) };
    let mut out = String::with_capacity(raw.len());
    out.push_str(&raw[..first]);
    let mut rest = &raw[first..];
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '&' => {
                // The longest reference is &#x10FFFF; but zeros may lead it.
                let end = rest.bytes().take(32).position(|b| b == b';').ok_or(Error::Damaged)?;
                out.push(reference(&rest[..end]).ok_or(Error::Damaged)?);
                rest = &rest[end + 1..];
            }
            '\r' => {
                rest = rest.strip_prefix('\n').unwrap_or(rest);
                out.push(if attribute { ' ' } else { '\n' });
            }
            '\n' | '\t' if attribute => out.push(' '),
            _ => out.push(c),
        }
    }
    Ok(Cow::Owned(out))
}

fn reference(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        // Entities of a DTD are never followed.
        _ => {
            let number = name.strip_prefix('#')?;
            let (digits, base) = number.strip_prefix('x').map_or((number, 10), |hex| (hex, 16));
            if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            char::from_u32(u32::from_str_radix(digits, base).ok()?).filter(|&c| is_allowed(c))?
        }
    })
}

impl<'a> Reader<'a> {
    /// `names` gives the namespaces short names. Several may share one.
    pub fn new(text: &'a str, names: &'a [(&'a str, &'a str)]) -> Reader<'a> {
        Reader { text, at: 0, start: 0, names, open: Vec::new(), spaces: Vec::new(), empty: false, had_root: false }
    }

    /// Number of open elements, with the one that was just started.
    pub fn depth(&self) -> usize {
        self.open.len()
    }

    /// Like [`Reader::next`], but None at the end.
    pub fn more(&mut self) -> Result<Option<Event<'a>>, Error> {
        Ok(match self.next()? {
            Event::Eof => None,
            event => Some(event),
        })
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Event<'a>, Error> {
        if core::mem::take(&mut self.empty) {
            return self.close();
        }
        loop {
            let rest = &self.text[self.at..];
            if rest.is_empty() {
                return if self.open.is_empty() && self.had_root { Ok(Event::Eof) } else { Err(Error::Damaged) };
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.at += end;
                if !self.open.is_empty() {
                    return resolve(&rest[..end], false).map(Event::Text);
                }
                if !rest[..end].bytes().all(is_space) {
                    return Err(Error::Damaged);
                }
            } else if let Some(tag) = rest.strip_prefix("</") {
                let end = tag.find('>').ok_or(Error::Damaged)?;
                let name = tag[..end].trim_end_matches([' ', '\t', '\r', '\n']);
                if self.open.last().is_none_or(|open| open.raw != name) {
                    return Err(Error::Damaged);
                }
                self.at += end + 3;
                return self.close();
            } else if rest.starts_with("<!--") {
                self.pass(4, "-->")?;
            } else if rest.starts_with("<?") {
                self.pass(2, "?>")?;
            } else if rest.starts_with("<![CDATA[") && !self.open.is_empty() {
                let from = self.at + 9;
                self.pass(9, "]]>")?;
                let data = &self.text[from..self.at - 3];
                return Ok(Event::Text(if data.contains('\r') {
                    Cow::Owned(data.replace("\r\n", "\n").replace('\r', "\n"))
                } else {
                    Cow::Borrowed(data)
                }));
            } else if rest.starts_with("<!DOCTYPE") && !self.had_root {
                self.pass_doctype()?;
            } else {
                return self.open_tag();
            }
        }
    }

    /// Moves behind `end`, which is searched `from` bytes further on.
    fn pass(&mut self, from: usize, end: &str) -> Result<(), Error> {
        let at = self.at + from;
        self.at = at + self.text[at..].find(end).ok_or(Error::Damaged)? + end.len();
        Ok(())
    }

    fn pass_doctype(&mut self) -> Result<(), Error> {
        let (mut quote, mut inner) = (None, false);
        for (at, byte) in self.text.bytes().enumerate().skip(self.at) {
            match (quote, byte) {
                (Some(q), _) if q == byte => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') => quote = Some(byte),
                (None, b'[') => inner = true,
                (None, b']') => inner = false,
                (None, b'>') if !inner => {
                    self.at = at + 1;
                    return Ok(());
                }
                _ => {}
            }
        }
        Err(Error::Damaged)
    }

    fn close(&mut self) -> Result<Event<'a>, Error> {
        let open = self.open.pop().ok_or(Error::Damaged)?;
        self.spaces.truncate(open.spaces);
        Ok(Event::End(open.key))
    }

    /// The name at the current place. Ends before white space, `=`, `/` and `>`.
    fn name(&mut self) -> Result<&'a str, Error> {
        let rest = &self.text[self.at..];
        let end = rest.bytes().position(|b| is_space(b) || matches!(b, b'=' | b'/' | b'>' | b'<' | b'"' | b'\'' | b'&'));
        let name = &rest[..end.ok_or(Error::Damaged)?];
        self.at += name.len();
        if name.is_empty() { Err(Error::Damaged) } else { Ok(name) }
    }

    fn pass_space(&mut self) -> bool {
        let count = self.text.as_bytes()[self.at..].iter().take_while(|&&b| is_space(b)).count();
        self.at += count;
        count > 0
    }

    fn open_tag(&mut self) -> Result<Event<'a>, Error> {
        if self.open.is_empty() && self.had_root {
            return Err(Error::Damaged);
        }
        if self.open.len() == MOST_DEPTH {
            return Err(Error::TooLarge);
        }
        self.start = self.at;
        self.at += 1;
        let raw = self.name()?;
        let outside = self.spaces.len();
        let mut found: Vec<(&'a str, Cow<'a, str>)> = Vec::new();
        loop {
            let spaced = self.pass_space();
            let rest = &self.text[self.at..];
            if rest.starts_with('>') {
                self.at += 1;
                break;
            }
            if rest.starts_with("/>") {
                self.at += 2;
                self.empty = true;
                break;
            }
            if !spaced {
                return Err(Error::Damaged);
            }
            let name = self.name()?;
            self.pass_space();
            if !self.text[self.at..].starts_with('=') {
                return Err(Error::Damaged);
            }
            self.at += 1;
            self.pass_space();
            let rest = &self.text[self.at..];
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\'')).ok_or(Error::Damaged)?;
            let end = rest[1..].find(quote).ok_or(Error::Damaged)?;
            let value = &rest[1..=end];
            if value.contains('<') {
                return Err(Error::Damaged);
            }
            self.at += end + 2;
            let value = resolve(value, true)?;
            match name.strip_prefix("xmlns") {
                Some("") => self.declare("", value)?,
                Some(prefix) if prefix.starts_with(':') => self.declare(&prefix[1..], value)?,
                _ => found.push((name, value)),
            }
        }
        let key = self.key(raw, true)?;
        let mut attrs = Vec::with_capacity(found.len());
        for (name, value) in found {
            attrs.push(Attr { key: self.key(name, false)?, value });
        }
        self.open.push(Open { raw, key, spaces: outside });
        self.had_root = true;
        Ok(Event::Start(Tag { key, raw, attrs }))
    }

    fn declare(&mut self, prefix: &'a str, uri: Cow<'a, str>) -> Result<(), Error> {
        if self.spaces.len() == MOST_SPACES {
            return Err(Error::TooLarge);
        }
        let known = self.names.iter().find(|(_, full)| *full == uri).map(|(short, _)| *short);
        let short = if uri.is_empty() { "" } else { known.unwrap_or(UNKNOWN) };
        self.spaces.push(Space { prefix, short, uri });
        Ok(())
    }

    /// Namespace bound to a prefix in the current element, including local
    /// declarations. Used for prefix lists in markup compatibility attributes.
    pub fn namespace(&self, prefix: &str) -> Option<&str> {
        self.spaces.iter().rev().find(|s| s.prefix == prefix).map(|s| s.uri.as_ref())
    }

    fn key(&self, raw: &'a str, element: bool) -> Result<Key<'a>, Error> {
        let (prefix, name) = raw.split_once(':').unwrap_or(("", raw));
        if prefix == "xml" {
            return Ok(("xml", name));
        }
        // An attribute without a prefix has no namespace.
        if prefix.is_empty() && !element {
            return Ok(("", name));
        }
        match self.spaces.iter().rev().find(|s| s.prefix == prefix) {
            Some(space) => Ok((space.short, name)),
            None if prefix.is_empty() => Ok(("", name)),
            None => Err(Error::Damaged),
        }
    }

    /// Passes over the rest of the element that was just started.
    pub fn skip(&mut self) -> Result<(), Error> {
        let inside = self.open.len();
        while self.open.len() >= inside {
            if let Event::Eof = self.next()? {
                return Err(Error::Damaged);
            }
        }
        Ok(())
    }

    /// Calls `each` for every child of the element that was just started, and moves
    /// behind its end. What `each` leaves unread of a child is passed over.
    pub fn children<E: From<Error>>(
        &mut self,
        mut each: impl FnMut(&mut Self, Tag<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        let inside = self.open.len();
        while self.open.len() >= inside {
            match self.next()? {
                Event::Start(tag) => {
                    each(self, tag)?;
                    while self.open.len() > inside {
                        self.next()?;
                    }
                }
                Event::Eof => return Err(Error::Damaged.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Moves into the first element of the file and returns it.
    pub fn root(&mut self) -> Result<Tag<'a>, Error> {
        loop {
            match self.next()? {
                Event::Start(tag) => return Ok(tag),
                Event::Eof => return Err(Error::Damaged),
                _ => {}
            }
        }
    }

    /// All text in the element that was just started, and moves behind its end.
    pub fn text(&mut self) -> Result<String, Error> {
        let inside = self.open.len();
        let mut all = String::new();
        while self.open.len() >= inside {
            match self.next()? {
                Event::Text(text) => all.push_str(&text),
                Event::Eof => return Err(Error::Damaged),
                _ => {}
            }
        }
        Ok(all)
    }

    /// The element that was just started as XML that stands on its own, with the
    /// namespaces it needs, and moves behind its end. Keeps what a program does
    /// not know, see [`super::Writer::raw`].
    pub fn capture(&mut self) -> Result<String, Error> {
        let (start, outside) = (self.start, self.open.last().map_or(0, |open| open.spaces));
        let raw = self.open.last().ok_or(Error::Damaged)?.raw;
        let own: Vec<&str> = self.spaces[outside..].iter().map(|s| s.prefix).collect();
        let mut needed: Vec<(&'a str, Cow<'a, str>)> = Vec::new();
        for space in self.spaces[..outside].iter().rev() {
            if !own.contains(&space.prefix) && needed.iter().all(|(prefix, _)| *prefix != space.prefix) {
                needed.push((space.prefix, space.uri.clone()));
            }
        }
        self.skip()?;
        let source = &self.text[start..self.at];
        let head = 1 + raw.len();
        let mut out = super::Writer::fragment();
        out.start(raw);
        // A prefix may also stand in a value, as in Requires="wps".
        let uses = |prefix: &str| {
            let words = ["\"#\"", "\"# ", " #\"", " # "];
            prefix.is_empty() || source.contains(&alloc::format!("{prefix}:")) || words.iter().any(|w| source.contains(&w.replace('#', prefix)))
        };
        for (prefix, uri) in needed.iter().filter(|(prefix, _)| uses(prefix)) {
            if prefix.is_empty() {
                out.attr("xmlns", uri);
            } else {
                out.attr(&alloc::format!("xmlns:{prefix}"), uri);
            }
        }
        Ok(out.into_open_tag() + &source[head..])
    }
}
