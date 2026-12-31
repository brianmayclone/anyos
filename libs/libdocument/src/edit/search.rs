// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Finds and replaces text.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use super::{Editor, Kind, Place, Selection};
use crate::layout::{each_paragraph, Address};
use crate::text::Paragraph;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub text: String,
    /// Capital letters differ from small ones.
    pub case: bool,
    /// Whole words only.
    pub words: bool,
}

fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase)
}

impl Search {
    /// Parts of a text that match, without overlap.
    pub fn all(&self, text: &str) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        let wanted: Vec<char> = if self.case { self.text.chars().collect() } else { folded(&self.text).collect() };
        let Some(first) = wanted.first() else { return found };
        let mut from = 0;
        for (at, letter) in text.char_indices() {
            let near = letter == *first || !self.case && letter.to_lowercase().next() == Some(*first);
            if at < from || !near {
                continue;
            }
            let Some(end) = self.matches(&text[at..], &wanted).map(|n| at + n) else { continue };
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            if self.words && !(edge(text[..at].chars().next_back()) && edge(text[end..].chars().next())) {
                continue;
            }
            found.push(at..end);
            from = end;
        }
        found
    }

    fn matches(&self, text: &str, wanted: &[char]) -> Option<usize> {
        let mut done = 0;
        for (at, letter) in text.char_indices() {
            if done == wanted.len() {
                return Some(at);
            }
            if self.case {
                if letter != wanted[done] {
                    return None;
                }
                done += 1;
            } else {
                for part in letter.to_lowercase() {
                    if wanted.get(done) != Some(&part) {
                        return None;
                    }
                    done += 1;
                }
            }
        }
        (done == wanted.len()).then_some(text.len())
    }
}

impl Editor {
    /// All matches of the body.
    pub fn find(&self, search: &Search) -> Vec<(Address, Range<usize>)> {
        let mut found = Vec::new();
        each_paragraph(&self.document.body, 0, &[], &mut |address, paragraph| {
            found.extend(search.all(paragraph.text()).into_iter().map(|range| (address.clone(), range)));
        });
        found
    }

    /// Selects the next match, or the one before, and begins again at the end.
    pub fn find_next(&mut self, search: &Search, back: bool) -> bool {
        let all = self.find(search);
        let (start, end) = self.selection.ends();
        let place = |f: &(Address, Range<usize>)| Place::new(f.0.clone(), f.1.start);
        let next = if back {
            all.iter().rev().find(|f| place(f) < *start).or(all.last())
        } else {
            all.iter().find(|f| if start == end { place(f) >= *start } else { place(f) > *start }).or(all.first())
        };
        let Some((address, range)) = next.cloned() else { return false };
        self.select(Selection { anchor: Place::new(address.clone(), range.start), caret: Place::new(address, range.end) });
        true
    }

    /// Replaces the selection if it is a match, and goes on.
    pub fn replace(&mut self, search: &Search, with: &str) -> bool {
        let (start, end) = self.selection.ends();
        let hit = start.address == end.address
            && self.paragraph(&start.address).is_some_and(|p| search.all(p.text()).contains(&(start.at..end.at)));
        let (address, range) = (start.address.clone(), start.at..end.at);
        if hit {
            self.begin(Kind::Other);
            let at = range.start + self.put(&address, range, with);
            self.selection = Selection::at(Place::new(address, at));
            self.end(Kind::Other);
        }
        self.find_next(search, false)
    }

    /// How many matches were replaced. One step for undoing.
    pub fn replace_all(&mut self, search: &Search, with: &str) -> usize {
        let all = self.find(search);
        if all.is_empty() {
            return 0;
        }
        self.begin(Kind::Other);
        for (address, range) in all.iter().rev() {
            self.put(address, range.clone(), with);
        }
        self.settle();
        self.end(Kind::Other);
        all.len()
    }

    /// The new text has the formatting of the first letter that it replaces.
    fn put(&mut self, address: &Address, range: Range<usize>, with: &str) -> usize {
        let Some(paragraph) = self.paragraph_mut(address) else { return 0 };
        let mut part = Paragraph::default();
        let span = paragraph.runs().find(|(r, _)| r.end > range.start).map(|r| r.1.clone()).unwrap_or_default();
        part.push(with, span);
        paragraph.replace(range, &part);
        part.text().len()
    }
}
