// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The tables before the text: fonts, colours and lists.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codepage;
use crate::model::*;
use crate::token::{Groups, Token, Tokens};

/// The word a group begins with, and whether `\*` marks it as optional.
/// `open` is the place of the opening brace.
pub fn destination<'a>(data: &'a [u8], open: usize, end: usize) -> (&'a str, bool) {
    let mut tokens = Tokens::new(data, open + 1, end);
    match tokens.next() {
        Some(Token::Word(word, _)) => (word, false),
        Some(Token::Symbol(b'*')) => match tokens.next() {
            Some(Token::Word(word, _)) => (word, true),
            _ => ("", true),
        },
        _ => ("", false),
    }
}

/// The groups directly inside of the group at `open`.
pub fn children(data: &[u8], groups: &Groups, open: usize) -> Vec<(usize, usize)> {
    let end = groups.end(open);
    let mut tokens = Tokens::new(data, open + 1, end);
    let mut out = Vec::new();
    while let Some(token) = tokens.next() {
        if token == Token::Open {
            let start = tokens.at - 1;
            let close = groups.end(start);
            out.push((start, close));
            tokens.at = close.saturating_add(1).max(tokens.at);
        }
    }
    out
}

pub fn fonts(data: &[u8], groups: &Groups, open: usize, document: &mut Document) {
    let mut entry = Entry::default();
    let mut tokens = Tokens::new(data, open + 1, groups.end(open));
    while let Some(token) = tokens.next() {
        match token {
            Token::Open => {
                let start = tokens.at - 1;
                let end = groups.end(start);
                let (word, optional) = destination(data, start, end);
                if !optional && word != "fonttbl" {
                    let mut own = Entry::default();
                    let mut inner = Tokens::new(data, start + 1, end);
                    while let Some(token) = inner.next() {
                        if token == Token::Open {
                            inner.at = groups.end(inner.at - 1).saturating_add(1).max(inner.at);
                        } else {
                            own.take(token, document.codepage);
                        }
                    }
                    own.raw = data.get(start..end + 1).map(<[u8]>::to_vec).unwrap_or_default();
                    own.finish(document);
                }
                tokens.at = end.saturating_add(1).max(tokens.at);
            }
            // The old notation separates the fonts only with semicolons.
            Token::Word("f", _) if entry.number.is_some() => {
                core::mem::take(&mut entry).finish(document);
                entry.take(token, document.codepage);
            }
            _ => entry.take(token, document.codepage),
        }
    }
    entry.finish(document);
}

#[derive(Default)]
struct Entry {
    number: Option<i32>,
    charset: i32,
    name: String,
    raw: Vec<u8>,
}

impl Entry {
    fn take(&mut self, token: Token, page: u16) {
        let page = codepage::of_charset(self.charset).filter(|p| codepage::known(*p)).unwrap_or(page);
        match token {
            Token::Word("f", value) => self.number = value,
            Token::Word("fcharset", value) => self.charset = value.unwrap_or(0),
            Token::Word("u", Some(value)) => self.name.extend(char::from_u32(value as u16 as u32)),
            Token::Hex(byte) => self.name.push(codepage::decode(page, byte)),
            Token::Text(text) => self.name.extend(text.iter().map(|b| codepage::decode(page, *b))),
            _ => {}
        }
    }

    fn finish(self, document: &mut Document) {
        let Some(number) = self.number else { return };
        if document.fonts.len() >= 4096 || document.fonts.iter().any(|f| f.number == number) {
            return;
        }
        let name = String::from(self.name.split(';').next().unwrap_or("").trim());
        document.fonts.push(Font { number, name, charset: self.charset, raw: self.raw });
    }
}

pub fn colors(data: &[u8], end: usize, open: usize) -> Vec<u32> {
    let mut out = Vec::new();
    let mut parts: [Option<u32>; 3] = [None; 3];
    for token in Tokens::new(data, open + 1, end) {
        match token {
            Token::Word("red", v) => parts[0] = v.map(|v| v as u32 & 255),
            Token::Word("green", v) => parts[1] = v.map(|v| v as u32 & 255),
            Token::Word("blue", v) => parts[2] = v.map(|v| v as u32 & 255),
            Token::Text(text) => {
                for _ in text.iter().filter(|b| **b == b';') {
                    if out.len() == 65536 {
                        return out;
                    }
                    let set = parts.iter().any(Option::is_some);
                    let [r, g, b] = parts.map(|p| p.unwrap_or(0));
                    out.push(if set { 0xFF00_0000 | r << 16 | g << 8 | b } else { 0 });
                    parts = [None; 3];
                }
            }
            _ => {}
        }
    }
    out
}

/// Lists by the numbers the overrides give them.
pub fn lists(data: &[u8], groups: &Groups, tables: Option<usize>, overrides: Option<usize>) -> Vec<List> {
    let mut known: Vec<(i32, Vec<Level>)> = Vec::new();
    for (start, end) in tables.map(|t| children(data, groups, t)).unwrap_or_default() {
        if destination(data, start, end).0 != "list" || known.len() >= 4096 {
            continue;
        }
        let inner = children(data, groups, start);
        let levels = inner.iter().filter(|g| destination(data, g.0, g.1).0 == "listlevel").take(9);
        let levels = levels.map(|g| level(data, groups, g.0)).collect();
        known.push((own_word(data, groups, start, "listid").unwrap_or(0), levels));
    }
    let mut out: Vec<List> = Vec::new();
    for (start, end) in overrides.map(|t| children(data, groups, t)).unwrap_or_default() {
        if destination(data, start, end).0 != "listoverride" || out.len() >= 4096 {
            continue;
        }
        let Some(number) = own_word(data, groups, start, "ls") else { continue };
        let id = own_word(data, groups, start, "listid");
        let mut levels = known.iter().find(|l| Some(l.0) == id).map(|l| l.1.clone()).unwrap_or_default();
        let changes = children(data, groups, start);
        for (n, change) in changes.iter().filter(|g| destination(data, g.0, g.1).0 == "lfolevel").enumerate() {
            let Some(target) = levels.get_mut(n) else { break };
            if let Some(whole) = children(data, groups, change.0).first() {
                *target = level(data, groups, whole.0);
            }
            if let Some(from) = own_word(data, groups, change.0, "levelstartat") {
                target.start = from;
            }
        }
        out.push(List { number, levels });
    }
    out
}

/// The value of a word that stands in the group itself.
fn own_word(data: &[u8], groups: &Groups, open: usize, name: &str) -> Option<i32> {
    let mut tokens = Tokens::new(data, open + 1, groups.end(open));
    let mut found = None;
    while let Some(token) = tokens.next() {
        match token {
            Token::Open => tokens.at = groups.end(tokens.at - 1).saturating_add(1).max(tokens.at),
            Token::Word(word, value) if word == name => found = value,
            _ => {}
        }
    }
    found
}

fn level(data: &[u8], groups: &Groups, open: usize) -> Level {
    let get = |name| own_word(data, groups, open, name);
    let marker = marker_of(get("levelnfcn").or(get("levelnfc")).unwrap_or(0));
    let mut text = String::new();
    for (start, end) in children(data, groups, open) {
        if destination(data, start, end).0 != "leveltext" {
            continue;
        }
        // The first byte is the length, the bytes below 9 are levels.
        let mut counted = false;
        let mut skip = 0usize;
        for token in Tokens::new(data, start + 1, end) {
            match token {
                Token::Hex(_) if !counted => counted = true,
                Token::Hex(byte) if skip == 0 => text.push(codepage::decode(1252, byte)),
                Token::Word("u", Some(value)) => {
                    text.extend(char::from_u32(value as u16 as u32));
                    skip = 1;
                    continue;
                }
                Token::Text(bytes) => {
                    text.extend(bytes.iter().skip(skip).filter(|b| **b != b';').map(|b| codepage::decode(1252, *b)))
                }
                Token::Symbol(b'~') => text.push('\u{a0}'),
                _ => continue,
            }
            skip = 0;
        }
        text = text.chars().take(32).collect();
    }
    Level {
        marker,
        start: get("levelstartat").unwrap_or(1),
        text,
        left: get("li").or(get("lin")).unwrap_or(0),
        first: get("fi").unwrap_or(0),
        follow: get("levelfollow").unwrap_or(0).clamp(0, 2) as u8,
    }
}

fn marker_of(format: i32) -> Marker {
    match format {
        1 => Marker::UpperRoman,
        2 => Marker::LowerRoman,
        3 => Marker::UpperLetter,
        4 => Marker::LowerLetter,
        23 | 255 => Marker::Bullet,
        _ => Marker::Decimal,
    }
}
