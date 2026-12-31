// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! A paragraph: one string, spans of formatting over it, and the things that stand
//! between its letters. Places are bytes of the string.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::format::{Letters, Para};
use crate::model::Object;
use crate::page::Section;
use crate::style::StyleId;

/// Stands in the text for each entry of `Paragraph::objects`.
pub const OBJECT: char = '\u{FFFC}';
/// A new line in the same paragraph.
pub const LINE_BREAK: char = '\u{2028}';

/// Formatting from the end of the span before up to `end`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub end: usize,
    pub style: Option<StyleId>,
    pub own: Rc<Letters>,
    /// The address that the letters lead to.
    pub link: Option<Rc<str>>,
}

impl Span {
    fn same(&self, other: &Span) -> bool {
        self.style == other.style && self.link == other.link && (Rc::ptr_eq(&self.own, &other.own) || self.own == other.own)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paragraph {
    text: String,
    /// They cover the text without a gap. None for an empty text.
    spans: Vec<Span>,
    /// In the order of their letters.
    objects: Vec<Object>,
    pub style: Option<StyleId>,
    pub own: Para,
    /// Formatting of the end of the paragraph, and of an empty one.
    pub mark: Letters,
    /// The paragraph is the last one of this section.
    pub section: Option<Rc<Section>>,
}

impl Paragraph {
    pub fn new(text: &str) -> Self {
        let mut new = Self::default();
        new.push(text, Span::default());
        new
    }

    pub fn styled(text: &str, style: StyleId) -> Self {
        Self { style: Some(style), ..Self::new(text) }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }
    pub fn objects(&self) -> &[Object] {
        &self.objects
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Spans with their ranges.
    pub fn runs(&self) -> impl Iterator<Item = (Range<usize>, &Span)> {
        let mut start = 0;
        self.spans.iter().map(move |span| {
            let range = start..span.end;
            start = span.end;
            (range, span)
        })
    }

    /// Adds text at the end. Letters that have a meaning here are left out.
    pub fn push(&mut self, text: &str, span: Span) {
        let clean = text.chars().filter(|c| *c == '\t' || *c == LINE_BREAK || *c != OBJECT && !c.is_control());
        self.text.extend(clean);
        self.close(span);
    }

    pub fn push_object(&mut self, object: Object, span: Span) {
        self.text.push(OBJECT);
        self.objects.push(object);
        self.close(span);
    }

    /// Lets the span end where the text ends now.
    fn close(&mut self, mut span: Span) {
        span.end = self.text.len();
        match self.spans.last_mut() {
            Some(last) if last.end == span.end => {}
            Some(last) if last.same(&span) => last.end = span.end,
            None if span.end == 0 => {}
            _ => self.spans.push(span),
        }
    }

    /// The object whose letter is at this place.
    pub fn object_at(&self, at: usize) -> Option<&Object> {
        self.text.get(at..)?.starts_with(OBJECT).then(|| self.objects.get(self.objects_before(at)))?
    }
    pub fn objects_mut(&mut self) -> &mut [Object] {
        &mut self.objects
    }
    pub fn object_mut(&mut self, at: usize) -> Option<&mut Object> {
        if !self.text.get(at..)?.starts_with(OBJECT) {
            return None;
        }
        let number = self.objects_before(at);
        self.objects.get_mut(number)
    }
    fn objects_before(&self, at: usize) -> usize {
        self.text[..at].matches(OBJECT).count()
    }

    /// The span that a letter typed at this place belongs to.
    pub fn span_at(&self, at: usize) -> Option<&Span> {
        let number = self.spans.partition_point(|s| s.end < at);
        self.spans.get(number)
    }

    /// The nearest place at or before `at` that is not inside of a letter.
    pub fn bound(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// Lets a span end at `at` and gives the number of the span that begins there.
    fn cut(&mut self, at: usize) -> usize {
        let number = self.spans.partition_point(|s| s.end <= at);
        let begins = number.checked_sub(1).map_or(0, |n| self.spans[n].end);
        if at > begins && at < self.text.len() {
            let mut first = self.spans[number].clone();
            first.end = at;
            self.spans.insert(number, first);
            return number + 1;
        }
        number
    }

    /// Joins neighbours that say the same.
    fn tidy(&mut self) {
        let mut start = 0;
        self.spans.retain(|s| core::mem::replace(&mut start, s.end) != s.end);
        self.spans.dedup_by(|next, last| {
            let same = last.same(next);
            if same {
                last.end = next.end;
            }
            same
        });
    }

    /// The part of the paragraph with its formatting.
    pub fn slice(&self, range: Range<usize>) -> Paragraph {
        let (start, end) = (self.bound(range.start), self.bound(range.end));
        let mut part = Paragraph { style: self.style, own: self.own.clone(), mark: self.mark.clone(), ..Default::default() };
        if start >= end {
            return part;
        }
        part.text = String::from(&self.text[start..end]);
        let first = self.objects_before(start);
        part.objects = self.objects[first..first + part.text.matches(OBJECT).count()].to_vec();
        for (run, span) in self.runs().filter(|(run, _)| run.end > start && run.start < end) {
            part.spans.push(Span { end: run.end.min(end) - start, ..span.clone() });
        }
        part
    }

    /// Puts the text of `part` in place of `range`. The paragraph keeps its own format.
    pub fn replace(&mut self, range: Range<usize>, part: &Paragraph) {
        let (start, end) = (self.bound(range.start), self.bound(range.end));
        let end = end.max(start);
        let objects = self.objects_before(start)..self.objects_before(end);
        // From the back, as each cut moves what comes after it.
        self.cut(end);
        let first = self.cut(start);
        let behind = self.spans.partition_point(|s| s.end <= end).max(first);
        let grown = part.text.len() as isize - (end - start) as isize;
        for span in &mut self.spans[behind..] {
            span.end = (span.end as isize + grown) as usize;
        }
        self.spans.splice(first..behind, part.spans.iter().map(|s| Span { end: s.end + start, ..s.clone() }));
        self.text.replace_range(start..end, &part.text);
        self.objects.splice(objects, part.objects.iter().cloned());
        self.tidy();
    }

    /// Text typed at a place takes the formatting that is there.
    pub fn insert(&mut self, at: usize, text: &str) {
        let at = self.bound(at);
        let span = self.span_at(at).cloned().unwrap_or_else(|| Span { own: Rc::new(self.mark.clone()), ..Default::default() });
        let mut part = Paragraph::default();
        part.push(text, span);
        self.replace(at..at, &part);
    }

    pub fn remove(&mut self, range: Range<usize>) {
        self.replace(range, &Paragraph::default());
    }

    /// Changes the formatting of a part of the text.
    pub fn format(&mut self, range: Range<usize>, mut change: impl FnMut(&mut Span)) {
        let (start, end) = (self.bound(range.start), self.bound(range.end));
        if start >= end {
            return;
        }
        self.cut(end);
        let first = self.cut(start);
        for span in self.spans[first..].iter_mut().take_while(|s| s.end <= end) {
            let place = span.end;
            change(span);
            span.end = place;
        }
        self.tidy();
    }

    /// Takes away everything from `at` on and gives it as a paragraph after this one.
    pub fn split(&mut self, at: usize) -> Paragraph {
        let mut rest = self.slice(at..self.text.len());
        rest.section = self.section.take();
        self.remove(at..self.text.len());
        rest
    }

    /// Adds the text of the paragraph that comes after this one.
    pub fn join(&mut self, next: Paragraph) {
        let end = self.text.len();
        if self.text.is_empty() {
            self.style = next.style;
            self.own = next.own.clone();
        }
        self.mark = next.mark.clone();
        self.section = next.section.clone();
        self.replace(end..end, &next);
    }

    /// Whether text, spans and objects fit together.
    pub fn is_sound(&self) -> bool {
        let mut start = 0;
        let ordered = self.spans.iter().all(|s| {
            let good = s.end > start && self.text.is_char_boundary(s.end);
            start = s.end;
            good
        });
        ordered && start == self.text.len() && self.text.matches(OBJECT).count() == self.objects.len()
    }
}
