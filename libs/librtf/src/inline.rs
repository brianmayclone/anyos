// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Things inside the text: links, pictures, notes, and objects that are only
//! kept.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codepage;
use crate::model::*;
use crate::prolog;
use crate::read::Reader;
use crate::token::{Token, Tokens};
use crate::words;

const LONGEST_LABEL: usize = 80;

impl Reader<'_> {
    /// Nothing if the group is none of these things. True if it is dealt with,
    /// false if its content follows as text.
    pub(crate) fn inline(&mut self, word: &str, open: usize, end: usize) -> Option<bool> {
        let raw = self.raw(open, end);
        let kind = match word {
            "pict" => {
                if let Some(content) = self.picture(open, end) {
                    self.insert(content);
                }
                return Some(true);
            }
            "field" => return Some(self.field(open, end)),
            "fldrslt" => return Some(false),
            "object" => ObjectKind::Embedded,
            "shp" | "shpgrp" | "do" => ObjectKind::Shape,
            "footnote" => {
                let mut kept = b"\\chftn ".to_vec();
                kept.extend_from_slice(raw?);
                let label = self.label(open, end);
                self.object(Object { kind: ObjectKind::Note, label, raw: kept });
                return Some(true);
            }
            "atnid" | "atnauthor" => {
                self.note.extend_from_slice(raw?);
                return Some(true);
            }
            "annotation" => {
                let mut kept = core::mem::take(&mut self.note);
                kept.extend_from_slice(b"\\chatn ");
                kept.extend_from_slice(raw?);
                let label = self.label(open, end);
                self.object(Object { kind: ObjectKind::Comment, label, raw: kept });
                return Some(true);
            }
            // Entries of an index or a table of contents are not seen either.
            "xe" | "tc" | "tcn" => {
                let raw = raw?.to_vec();
                self.object(Object { kind: ObjectKind::Field, label: String::new(), raw });
                return Some(true);
            }
            "bkmkstart" | "bkmkend" => {
                let idle = self.label(open, end).starts_with("_GoBack");
                if self.whole && !idle {
                    let raw = raw?.to_vec();
                    self.object(Object { kind: ObjectKind::Field, label: String::new(), raw });
                } else if !idle {
                    self.document.losses.add(Losses::BOOKMARKS);
                }
                return Some(true);
            }
            "pn" => {
                self.state.old_list = self.old_list(open, end);
                return Some(true);
            }
            "nesttableprops" => {
                self.nested(LINE_BREAK);
                return Some(true);
            }
            _ => return None,
        };
        let raw = raw?.to_vec();
        let label = self.label(open, end);
        self.object(Object { kind, label, raw });
        Some(true)
    }

    fn old_list(&self, open: usize, end: usize) -> Option<Marker> {
        let mut marker = None;
        for token in Tokens::new(self.data, open + 1, end) {
            let Token::Word(word, _) = token else { continue };
            match word {
                "pnlvlblt" => return Some(Marker::Bullet),
                "pnlvlcont" => return None,
                "pnlvl" | "pnlvlbody" => marker = marker.or(Some(Marker::Decimal)),
                "pndec" => marker = Some(Marker::Decimal),
                "pnlcltr" => marker = Some(Marker::LowerLetter),
                "pnucltr" => marker = Some(Marker::UpperLetter),
                "pnlcrm" => marker = Some(Marker::LowerRoman),
                "pnucrm" => marker = Some(Marker::UpperRoman),
                _ => {}
            }
        }
        marker
    }

    /// A link stays text with an address, every other field a box.
    fn field(&mut self, open: usize, end: usize) -> bool {
        let children = prolog::children(self.data, self.groups, open);
        let named = |name| children.iter().find(|g| prolog::destination(self.data, g.0, g.1).0 == name);
        let code = named("fldinst").map(|g| self.plain(g.0, g.1, 4096)).unwrap_or_default();
        let result = named("fldrslt").copied();
        if let (Some(address), Some(_)) = (address(&code), result) {
            // The link ends with the group of the field.
            let link = self.link(address);
            self.pending_link = Some(link);
            return false;
        }
        if self.whole && result.is_some_and(|g| self.has_paragraphs(g.0, g.1)) {
            self.document.losses.add(Losses::OTHER);
            return false;
        }
        let label = result.map(|g| self.label(g.0, g.1)).unwrap_or_default();
        let Some(raw) = self.raw(open, end) else { return false };
        self.object(Object { kind: ObjectKind::Field, label, raw: raw.to_vec() });
        true
    }

    fn has_paragraphs(&self, open: usize, end: usize) -> bool {
        Tokens::new(self.data, open + 1, end).any(|t| matches!(t, Token::Word("par" | "cell" | "pict" | "shp", _)))
    }

    /// PNG and JPEG are shown, other formats are kept.
    fn picture(&self, open: usize, end: usize) -> Option<Content> {
        let mut data = Vec::new();
        let mut shown = false;
        let mut half: Option<u8> = None;
        let (mut size, mut scale) = ([0i32; 2], [100i32; 2]);
        let mut controls = Vec::new();
        let mut tokens = Tokens::new(self.data, open + 1, end);
        while let Some(token) = tokens.next() {
            match token {
                Token::Open => tokens.at = self.groups.end(tokens.at - 1).saturating_add(1).max(tokens.at),
                Token::Binary(bytes) => data.extend_from_slice(bytes),
                Token::Text(text) => {
                    for digit in text.iter().filter_map(|b| (*b as char).to_digit(16)) {
                        match half.take() {
                            Some(high) => data.push(high << 4 | digit as u8),
                            None => half = Some(digit as u8),
                        }
                    }
                }
                Token::Word(word, value) => {
                    let number = value.unwrap_or(0);
                    match word {
                        "pngblip" | "jpegblip" => shown = true,
                        "picwgoal" => size[0] = number,
                        "pichgoal" => size[1] = number,
                        "picscalex" => scale[0] = number,
                        "picscaley" => scale[1] = number,
                        _ if word.starts_with("piccrop") && number != 0 => controls.push(Control::new(word, value)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        let known = data.starts_with(b"\x89PNG\r\n\x1a\n") || data.starts_with(b"\xff\xd8\xff");
        if !shown || !known {
            let raw = self.raw(open, end)?.to_vec();
            return Some(Content::Object(Object { kind: ObjectKind::Picture, label: String::new(), raw }));
        }
        let [width, height] = [0, 1].map(|n| (size[n].max(0) as i64 * scale[n].clamp(1, 10000) as i64 / 100).min(100_000) as u32);
        Some(Content::Picture(Picture { data, width, height, controls }))
    }

    fn label(&self, open: usize, end: usize) -> String {
        let text = self.plain(open, end, LONGEST_LABEL);
        text.trim().chars().filter(|c| !c.is_control()).collect()
    }

    /// The visible text of a group, at most `most` characters.
    fn plain(&self, open: usize, end: usize, most: usize) -> String {
        let mut out = String::new();
        let mut count = 0;
        let mut skip = 0;
        let mut tokens = Tokens::new(self.data, open + 1, end);
        // The group itself may be marked as optional.
        if prolog::destination(self.data, open, end).1 {
            tokens.next();
        }
        while let Some(token) = tokens.next() {
            if count >= most {
                break;
            }
            let before = out.len();
            match token {
                Token::Open => {
                    let start = tokens.at - 1;
                    let close = self.groups.end(start);
                    let (word, optional) = prolog::destination(self.data, start, close);
                    let hidden = optional && !matches!(word, "shpinst" | "ud") || words::idle_group(word)
                        || matches!(word, "pict" | "sp");
                    if hidden && word != "fldinst" {
                        tokens.at = close.saturating_add(1).max(tokens.at);
                    }
                    skip = 0;
                }
                Token::Text(bytes) => {
                    let page = self.document.codepage;
                    out.extend(bytes.iter().skip(skip).take(most).map(|b| codepage::decode(page, *b)));
                    skip = skip.saturating_sub(bytes.len());
                }
                Token::Hex(_) if skip > 0 => skip -= 1,
                Token::Hex(byte) => out.push(codepage::decode(self.document.codepage, byte)),
                Token::Word("u", Some(value)) => {
                    out.extend(char::from_u32(value as u16 as u32));
                    skip = 1;
                }
                Token::Word("par" | "cell" | "row", _) => out.push(' '),
                Token::Word(word, _) => out.extend(words::character(word)),
                Token::Symbol(sign @ (b'\\' | b'{' | b'}')) => out.push(sign as char),
                Token::Symbol(b'~') => out.push('\u{a0}'),
                Token::Symbol(b'-') => out.push('\u{ad}'),
                Token::Symbol(b'_') => out.push('\u{2011}'),
                _ => {}
            }
            count += out[before..].chars().count();
        }
        out
    }
}

/// The address in the code of a link, such as `HYPERLINK "https://…"`.
fn address(code: &str) -> Option<String> {
    let code = code.trim_start();
    let rest = code.get(..9).filter(|w| w.eq_ignore_ascii_case("HYPERLINK")).map(|_| &code[9..])?;
    let mut out = String::new();
    let mut place = String::new();
    let mut to_place = false;
    let mut letters = rest.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => {
                let switch = letters.next();
                to_place = switch == Some('l');
                // The other switches have a text that is not needed.
                if matches!(switch, Some('o' | 't')) {
                    let mut quotes = 0;
                    while quotes < 2 {
                        match letters.next() {
                            Some('"') => quotes += 1,
                            None => break,
                            _ => {}
                        }
                    }
                }
            }
            '"' => {
                let target = if to_place { &mut place } else { &mut out };
                while let Some(letter) = letters.next().filter(|c| *c != '"') {
                    target.push(if letter == '\\' { letters.next().unwrap_or('\\') } else { letter });
                }
                to_place = false;
            }
            letter if letter.is_whitespace() => {}
            letter if out.is_empty() && !to_place => {
                out.push(letter);
                while let Some(letter) = letters.next_if(|c| !c.is_whitespace()) {
                    out.push(letter);
                }
            }
            _ => {}
        }
    }
    if !place.is_empty() {
        out.push('#');
        out.push_str(&place);
    }
    (!out.is_empty()).then_some(out)
}
