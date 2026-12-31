// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The styles of a file, and its sections, for programs that know them.

use alloc::string::String;

use crate::codepage;
use crate::model::*;
use crate::prolog;
use crate::read::{Reader, State};
use crate::token::{Token, Tokens};

const MOST_STYLES: usize = 4096;
/// This number stands for a style without a parent.
const NONE: i32 = 222;

impl Reader<'_> {
    pub(crate) fn sheet(&mut self, open: usize) {
        let before: State = self.state;
        for (start, end) in prolog::children(self.data, self.groups, open) {
            if self.document.sheet.len() >= MOST_STYLES {
                self.document.losses.add(Losses::OTHER);
                break;
            }
            self.state = before;
            self.state.format = ParaFormat::default();
            self.reset_style();
            if let Some(style) = self.sheet_style(start, end) {
                self.document.sheet.push(style);
            }
        }
        self.state = before;
        self.reset_style();
    }

    fn sheet_style(&mut self, open: usize, end: usize) -> Option<SheetStyle> {
        let (mut number, mut kind) = (0, SheetKind::Paragraph);
        let (mut based, mut next) = (None, None);
        let mut name = String::new();
        let mut skip = 0usize;
        let page = self.document.codepage;
        let mut tokens = Tokens::new(self.data, open + 1, end);
        while let Some(token) = tokens.next() {
            match token {
                Token::Open => tokens.at = self.groups.end(tokens.at - 1).saturating_add(1).max(tokens.at),
                Token::Word("s", value) => number = value.unwrap_or(0),
                Token::Word("cs", value) => (number, kind) = (value.unwrap_or(0), SheetKind::Letters),
                // Styles of tables and sections.
                Token::Word("ts" | "tsrowd" | "ds", _) => return None,
                Token::Word("sbasedon", value) => based = value.filter(|n| *n != NONE),
                Token::Word("snext", value) => next = value,
                Token::Word("u", Some(value)) => {
                    name.extend(char::from_u32(value as u16 as u32));
                    skip = 1;
                    continue;
                }
                Token::Word(word, value) => self.word(word, value),
                Token::Hex(byte) if skip == 0 => name.push(codepage::decode(page, byte)),
                Token::Text(text) => name.extend(text.iter().skip(skip).map(|b| codepage::decode(page, *b))),
                _ => {}
            }
            skip = 0;
        }
        let name: String = name.split(';').next().unwrap_or("").trim().chars().take(200).collect();
        let format = self.listed_format();
        Some(SheetStyle { number, kind, name, based, next, format, style: self.state.style })
    }

    /// The last paragraph closes its section. One that ends in a table needs a
    /// paragraph for it.
    pub(crate) fn begin_section(&mut self) {
        self.finish_row();
        let usable = self.document.paragraphs.last().is_some_and(|p| p.cell.is_none() && !p.ends_section);
        if !usable {
            self.document.paragraphs.push(Paragraph::default());
        }
        if let Some(last) = self.document.paragraphs.last_mut() {
            last.ends_section = true;
        }
        let controls = self.document.sections.last().map_or_else(Default::default, |s| s.controls.clone());
        self.document.sections.push(Section { controls, groups: Default::default() });
        // Many empty sections are no way to fill the memory.
        self.stored += 64;
        self.too_large |= self.stored > crate::read::MOST_STORED;
    }
}
