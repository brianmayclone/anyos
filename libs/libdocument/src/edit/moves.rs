// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Where the caret goes: letters, words, lines and pages.

use alloc::vec::Vec;

use super::{Editor, Place, Selection};
use crate::layout::{each_paragraph, Address, Layout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Up,
    Down,
    PageUp,
    PageDown,
    ParagraphUp,
    ParagraphDown,
    Start,
    End,
}

/// Marks that belong to the letter before them.
fn joins(letter: char) -> bool {
    matches!(letter as u32, 0x300..=0x36F | 0x200D | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0x20D0..=0x20FF)
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '\''
}

impl Editor {
    fn addresses(&self) -> Vec<Address> {
        let story = self.selection.caret.address.story;
        let mut all = Vec::new();
        each_paragraph(self.story(story), story, &[], &mut |address, _| all.push(address));
        all
    }

    fn neighbour(&self, address: &Address, by: isize) -> Option<Address> {
        let all = self.addresses();
        let at = all.iter().position(|a| a == address)?;
        all.get(at.checked_add_signed(by)?).cloned()
    }

    pub(super) fn before(&self, place: &Place) -> Option<Place> {
        let text = self.paragraph(&place.address)?.text();
        let mut at = place.at;
        while let Some(letter) = text[..at].chars().next_back() {
            at -= letter.len_utf8();
            let glued = text[..at].ends_with('\u{200D}');
            if !joins(letter) && !glued {
                return Some(Place { at, ..place.clone() });
            }
        }
        if at < place.at {
            return Some(Place { at, ..place.clone() });
        }
        let address = self.neighbour(&place.address, -1)?;
        let at = self.paragraph(&address)?.text().len();
        Some(Place { address, at })
    }

    pub(super) fn after(&self, place: &Place) -> Option<Place> {
        let text = self.paragraph(&place.address)?.text();
        let mut letters = text[place.at..].chars();
        let Some(first) = letters.next() else {
            return Some(Place { address: self.neighbour(&place.address, 1)?, at: 0 });
        };
        let mut at = place.at + first.len_utf8();
        let mut last = first;
        for letter in letters {
            if !joins(letter) && last != '\u{200D}' {
                break;
            }
            at += letter.len_utf8();
            last = letter;
        }
        Some(Place { at, ..place.clone() })
    }

    pub(super) fn word_before(&self, place: &Place) -> Option<Place> {
        let text = self.paragraph(&place.address)?.text();
        if place.at == 0 {
            return self.before(place);
        }
        let part = text[..place.at].trim_end_matches(|c: char| !is_word(c));
        let at = part.trim_end_matches(is_word).len();
        Some(Place { at, ..place.clone() })
    }

    pub(super) fn word_after(&self, place: &Place) -> Option<Place> {
        let text = self.paragraph(&place.address)?.text();
        if place.at == text.len() {
            return self.after(place);
        }
        let rest = &text[place.at..];
        let word = rest.trim_start_matches(is_word);
        let next = word.trim_start_matches(|c: char| !is_word(c));
        Some(Place { at: text.len() - next.len(), ..place.clone() })
    }

    pub fn erase_word(&mut self, back: bool) {
        self.erase(|e| if back { e.word_before(&e.selection.caret) } else { e.word_after(&e.selection.caret) });
    }

    /// Moves the caret. `page` is the one on which it is shown.
    pub fn go(&mut self, step: Step, extend: bool, layout: &Layout, page: usize) {
        let caret = self.selection.caret.clone();
        if !extend && !self.selection.is_empty() && matches!(step, Step::Left | Step::Right) {
            let (start, end) = self.selection.ends();
            let to = if step == Step::Left { start.clone() } else { end.clone() };
            return self.place(to, false);
        }
        let mut column = None;
        let to = match step {
            Step::Left => self.before(&caret),
            Step::Right => self.after(&caret),
            Step::WordLeft => self.word_before(&caret),
            Step::WordRight => self.word_after(&caret),
            Step::Start => self.addresses().first().map(|a| Place::new(a.clone(), 0)),
            Step::End => self.addresses().last().and_then(|a| Some(Place::new(a.clone(), self.paragraph(a)?.text().len()))),
            Step::ParagraphUp if caret.at > 0 => Some(Place { at: 0, ..caret }),
            Step::ParagraphUp => self.neighbour(&caret.address, -1).map(|a| Place::new(a, 0)),
            Step::ParagraphDown => self.neighbour(&caret.address, 1).map(|a| Place::new(a, 0)).or_else(|| {
                let at = self.paragraph(&caret.address)?.text().len();
                Some(Place { at, ..caret })
            }),
            Step::LineStart | Step::LineEnd => layout.line_ends(&caret.address, caret.at, page).map(|(start, end)| {
                Place { at: if step == Step::LineStart { start } else { end }, ..caret }
            }),
            Step::Up | Step::Down | Step::PageUp | Step::PageDown => {
                let Some(now) = layout.caret(&caret.address, caret.at, page) else { return };
                let x = self.column.unwrap_or(now.x);
                column = Some(x);
                let down = matches!(step, Step::Down | Step::PageDown);
                let far = matches!(step, Step::PageUp | Step::PageDown);
                layout.vertical(&caret.address, now, x, down, far).map(|(a, at)| Place::new(a, at)).or_else(|| {
                    let at = if down { self.paragraph(&caret.address)?.text().len() } else { 0 };
                    Some(Place { at, ..caret })
                })
            }
        };
        if let Some(to) = to {
            self.place(to, extend);
        }
        self.column = column;
    }

    pub fn select_all(&mut self) {
        let all = self.addresses();
        if let (Some(first), Some(last)) = (all.first(), all.last()) {
            let end = self.paragraph(last).map_or(0, |p| p.text().len());
            self.select(Selection { anchor: Place::new(first.clone(), 0), caret: Place::new(last.clone(), end) });
        }
    }

    /// The word at a place, or what stands there instead of one.
    pub fn select_word(&mut self, place: Place) {
        let Some(paragraph) = self.paragraph(&place.address) else { return };
        let text = paragraph.text();
        let at = paragraph.bound(place.at);
        let kind = |c: char| if is_word(c) { 1 } else if c == ' ' { 2 } else { 3 };
        let Some(own) = text[at..].chars().next().or(text[..at].chars().next_back()).map(kind) else { return self.place(place, false) };
        let start = text[..at].trim_end_matches(|c| kind(c) == own).len();
        let end = text.len() - text[at..].trim_start_matches(|c| kind(c) == own).len();
        let at = |at| Place { at, address: place.address.clone() };
        self.select(Selection { anchor: at(start), caret: at(end) });
    }

    pub fn select_paragraph(&mut self, address: Address) {
        let Some(end) = self.paragraph(&address).map(|p| p.text().len()) else { return };
        self.select(Selection { anchor: Place::new(address.clone(), 0), caret: Place::new(address, end) });
    }
}
