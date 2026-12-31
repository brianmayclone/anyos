//! Finds text in all pages, a few of them in each step.
use crate::PdfPages;
use alloc::{string::String, vec::Vec};
use core::ops::Range;
use libpages::{Paged, Progress, Reaction, Rect, Search};
use libpdf::Letter;
use libpdfedit::words;

/// Letters that are looked at in one step.
const STEP: usize = 6000;
/// A large file with a frequent letter would fill the memory.
const MOST: usize = 100_000;

#[derive(Default)]
pub(crate) struct Find {
    what: Search,
    /// The next page to look at.
    next: usize,
    hits: Vec<(usize, Range<usize>)>,
    now: Option<usize>,
    /// It goes on after a change and does not move the window.
    quiet: bool,
}

impl Find {
    pub fn new(what: &Search) -> Self {
        Find { what: what.clone(), ..Default::default() }
    }
    fn is_empty(&self) -> bool {
        self.what.text.trim().is_empty()
    }
    pub fn on(&self, page: usize) -> Vec<(Range<usize>, bool)> {
        let first = self.hits.partition_point(|h| h.0 < page);
        self.hits[first..].iter().enumerate().take_while(|h| h.1 .0 == page).map(|(i, h)| (h.1.clone(), self.now == Some(first + i))).collect()
    }
    fn in_page(&self, letters: &[Letter]) -> Vec<Range<usize>> {
        let mut all = words::find(letters, &self.what.text);
        let word = |i: Option<usize>| i.and_then(|i| letters.get(i)).is_some_and(|l| l.text.chars().any(char::is_alphanumeric));
        if self.what.exact {
            let wanted: Vec<&str> = self.what.text.split_whitespace().collect();
            all.retain(|r| {
                let found: String = words::text(letters, r.clone());
                found.split_whitespace().eq(wanted.iter().copied())
            });
        }
        if self.what.words {
            let gap = |a: usize, b: usize| !words::text(letters, a..b + 1).chars().any(char::is_whitespace);
            all.retain(|r| {
                let before = r.start > 0 && word(r.start.checked_sub(1)) && gap(r.start - 1, r.start);
                let after = word(Some(r.end)) && gap(r.end - 1, r.end);
                !before && !after
            });
        }
        all
    }
}

impl PdfPages {
    fn place_of_hit(&self) -> Option<(usize, Rect)> {
        let (page, range) = self.find.hits.get(self.find.now?)?.clone();
        let q = *self.quads(page, range).first()?;
        Some((page, libpages::layout::around(q[0], q[2])))
    }
    /// After the text or the pages changed.
    pub(crate) fn search_again(&mut self) {
        let what = core::mem::take(&mut self.find.what);
        self.find = Find { what, quiet: true, ..Default::default() };
    }

    pub(crate) fn search_on(&mut self) -> Progress {
        let mut seen = 0;
        let mut reveal = None;
        while !self.find.is_empty() && self.find.next < self.pages() && seen < STEP {
            let page = self.find.next;
            self.find.next += 1;
            let shown = self.document().show(page);
            seen += shown.letters.len() + 300;
            let found = self.find.in_page(&shown.letters);
            if self.find.hits.len() < MOST {
                self.find.hits.extend(found.into_iter().map(|r| (page, r)));
            }
            if self.find.now.is_none() && page >= self.find.what.from {
                self.find.now = self.find.hits.iter().position(|h| h.0 >= self.find.what.from);
                reveal = self.place_of_hit();
            }
        }
        let done = self.find.is_empty() || self.find.next >= self.pages();
        if done && self.find.now.is_none() && !self.find.hits.is_empty() {
            self.find.now = Some(0);
            reveal = self.place_of_hit();
        }
        Progress { done, found: self.find.hits.len(), now: self.find.now, reveal: reveal.filter(|_| !self.find.quiet) }
    }

    pub(crate) fn next_place(&mut self, back: bool) -> Reaction {
        let count = self.find.hits.len();
        if count == 0 {
            return Reaction::default();
        }
        self.find.now = Some(match (self.find.now, back) {
            (None, _) => 0,
            (Some(n), false) => (n + 1) % count,
            (Some(n), true) => (n + count - 1) % count,
        });
        Reaction { reveal: self.place_of_hit(), ..Reaction::redraw() }
    }
    /// Says whether there is something to look for.
    pub fn is_looking(&self) -> bool {
        !self.find.is_empty()
    }
    /// How many places were found, and which of them is the current one.
    pub fn found(&self) -> (usize, Option<usize>) {
        (self.find.hits.len(), self.find.now)
    }
}
