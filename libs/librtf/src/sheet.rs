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
/// Parents that wait for their own parents.
const DEPTH: usize = 24;

impl Reader<'_> {
    pub(crate) fn sheet(&mut self, open: usize) {
        let before: State = self.state;
        let settings = self.document.settings.len();
        let mut waiting = prolog::children(self.data, self.groups, open);
        if waiting.len() > MOST_STYLES {
            self.document.losses.add(Losses::OTHER);
            waiting.truncate(MOST_STYLES);
        }
        // Parents first, as a style may take its values from them.
        for round in 0..DEPTH {
            waiting.retain(|(start, end)| {
                let ready = !self.by_style || round + 1 == DEPTH || self.parent_is_known(*start, *end);
                if ready {
                    self.state = before;
                    self.state.format = ParaFormat::default();
                    self.reset_style();
                    let style = self.sheet_style(*start, *end);
                    self.document.sheet.extend(style);
                }
                !ready
            });
        }
        // Words that only concern styles.
        self.document.settings.truncate(settings);
        self.state = before;
        self.reset_style();
    }

    fn parent_is_known(&self, open: usize, end: usize) -> bool {
        let based = Tokens::new(self.data, open + 1, end).find_map(|t| match t {
            Token::Word("sbasedon", value) => value,
            _ => None,
        });
        based.map_or(true, |n| n == NONE || self.document.sheet.iter().any(|s| s.number == n))
    }

    /// Begins with the formatting of a style.
    pub(crate) fn take_style(&mut self, number: i32) {
        if let Some(style) = self.document.sheet.iter().find(|s| s.number == number && s.kind == SheetKind::Paragraph) {
            let (format, letters) = (style.format, style.style);
            let link = self.state.style.link;
            self.state.style = Style { link, ..letters };
            self.state.format = ParaFormat { item: None, ..format };
            self.state.list = format.item.map(|i| i.list);
            self.state.level = format.item.map_or(0, |i| i.level);
            self.state.has_indent = format.left != 0 || format.first != 0;
            let font = letters.font as usize;
            if let Some(page) = font.checked_sub(1).and_then(|n| self.fonts.get(&self.document.fonts.get(n)?.number)) {
                self.state.page = page.1;
            }
        }
        self.keep_paragraph(Control::new("s", Some(number)));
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
                Token::Word("sbasedon", value) => {
                    based = value.filter(|n| *n != NONE && *n != number);
                    if let Some(parent) = based.filter(|_| self.by_style && kind == SheetKind::Paragraph) {
                        self.take_style(parent);
                    }
                }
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
        let name: String = name.split(';').next().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(200).collect();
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
