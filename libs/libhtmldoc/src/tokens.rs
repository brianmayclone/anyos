// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Breaks HTML into tags and text. Every input gives something, as in a browser.

use alloc::string::String;
use alloc::vec::Vec;

use crate::words::entities;

#[derive(Debug, PartialEq)]
pub enum Token {
    Open { name: String, attrs: Attrs },
    Close(String),
    Text(String),
    /// The text of a `<style>` element.
    Rules(String),
}

#[derive(Debug, Default, PartialEq)]
pub struct Attrs(Vec<(String, String)>);

impl Attrs {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
    pub fn number(&self, name: &str) -> Option<i32> {
        let text = self.get(name)?.trim();
        let end = text.bytes().position(|b| !b.is_ascii_digit()).unwrap_or(text.len());
        text[..end.min(9)].parse().ok()
    }
}

/// Attributes of one element that are looked at.
const MOST: usize = 64;

pub struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    pub fn new(html: &'a str) -> Self {
        Self { rest: html }
    }

    /// Text up to the end tag of an element that has no tags inside.
    fn raw(&mut self, name: &str) -> &'a str {
        let bytes = self.rest.as_bytes();
        let ends = |at: usize| {
            let tag = bytes.get(at + 2..at + 2 + name.len());
            bytes[at..].starts_with(b"</") && tag.is_some_and(|t| t.eq_ignore_ascii_case(name.as_bytes()))
        };
        let end = (0..bytes.len()).find(|at| bytes[*at] == b'<' && ends(*at)).unwrap_or(bytes.len());
        let text = &self.rest[..end];
        self.rest = &self.rest[end..];
        text
    }

    fn after(&mut self, mark: &str) {
        self.rest = self.rest.find(mark).map_or("", |at| &self.rest[at + mark.len()..]);
    }

    /// Reads `name="value"` pairs up to the end of the tag.
    fn attrs(&mut self) -> Attrs {
        let mut found = Vec::new();
        loop {
            self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
            if self.rest.is_empty() {
                break;
            }
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                break;
            }
            // A sign of equality at the start belongs to the name.
            let end = self.rest.char_indices().skip(1).find(|(_, c)| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'));
            let (name, rest) = self.rest.split_at(end.map_or(self.rest.len(), |e| e.0));
            self.rest = rest;
            let mut value = "";
            if let Some(rest) = rest.trim_ascii_start().strip_prefix('=') {
                let rest = rest.trim_ascii_start();
                let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
                let (inner, end) = match quote {
                    Some(quote) => (&rest[1..], rest[1..].find(quote)),
                    None => (rest, rest.find(|c: char| c.is_ascii_whitespace() || c == '>')),
                };
                let end = end.unwrap_or(inner.len());
                value = &inner[..end];
                self.rest = &inner[(end + quote.is_some() as usize).min(inner.len())..];
            }
            if found.len() < MOST {
                found.push((name.to_ascii_lowercase(), entities(value)));
            }
        }
        Attrs(found)
    }
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        loop {
            let next = self.rest.as_bytes();
            let first = *next.first()?;
            let second = next.get(1).copied().unwrap_or(0);
            if first != b'<' || !(second.is_ascii_alphabetic() || matches!(second, b'/' | b'!' | b'?')) {
                let end = next.iter().skip(1).position(|b| *b == b'<').map_or(next.len(), |n| n + 1);
                let (text, rest) = self.rest.split_at(end);
                self.rest = rest;
                return Some(Token::Text(entities(text)));
            }
            if self.rest.starts_with("<!--") {
                self.rest = &self.rest[4..];
                self.after("-->");
                continue;
            }
            // Also `<![if !supportLists]>` of Word: what is inside is shown.
            if !second.is_ascii_alphabetic() && !(second == b'/' && next.get(2).is_some_and(u8::is_ascii_alphabetic)) {
                self.after(">");
                continue;
            }
            let from = if second == b'/' { 2 } else { 1 };
            let inner = &self.rest[from..];
            let end = inner.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/')).unwrap_or(inner.len());
            let name = inner[..end].to_ascii_lowercase();
            self.rest = &inner[end..];
            let attrs = self.attrs();
            if second == b'/' {
                return Some(Token::Close(name));
            }
            match name.as_str() {
                "style" => return Some(Token::Rules(self.raw(&name).into())),
                "script" | "title" | "textarea" | "noscript" | "iframe" | "xmp" | "noframes" => {
                    self.raw(&name);
                }
                _ => return Some(Token::Open { name, attrs }),
            }
        }
    }
}
