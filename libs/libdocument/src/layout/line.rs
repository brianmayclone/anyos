// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Breaks a paragraph into lines. First each letter gets its width, then lines take
//! as many of them as fit into the room that they are given.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::measure::{Face, Measure, EM};
use crate::format::{Align, LineHeight, Look, Shape, Shift, TabKind};
use crate::length::{part, Length, TWIP};
use crate::list::{After, Level};
use crate::model::{Document, FieldKind, NoteKind, Object};
use crate::text::{Paragraph, LINE_BREAK, OBJECT};

/// Room beside a picture that is too narrow for text.
const NARROW: Length = crate::length::INCH;
const USUAL_TAB: Length = 720 * TWIP;

/// What fields show, and what stands before the paragraph.
#[derive(Clone, Copy, Default)]
pub struct Facts<'a> {
    pub page: Option<&'a str>,
    pub pages: Option<&'a str>,
    pub marker: Option<(&'a str, &'a Level)>,
    pub notes: &'a [Option<u32>],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    Page,
    Column,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Letters { text: Box<str>, places: Box<[Length]> },
    Picture { media: usize, crop: [i32; 4], height: Length },
    Frame { label: String, height: Length },
}

/// A part of a line that is drawn at once.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub x: Length,
    pub width: Length,
    pub face: Face,
    pub em: Length,
    pub look: Rc<Look>,
    pub link: bool,
    pub content: Content,
}

/// Places are from the left edge of the column and the top of the paragraph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub y: Length,
    pub height: Length,
    /// From the top of the line to the baseline.
    pub ascent: Length,
    pub pieces: Vec<Piece>,
    /// Where the caret can stand: bytes of the text and x.
    pub stops: Vec<(usize, Length)>,
    pub then: Option<Break>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Broken {
    pub lines: Vec<Line>,
    pub height: Length,
    /// Fields with the number of the page make it differ from page to page.
    pub depends: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Letter(char),
    Tab,
    NewLine(Option<Break>),
    /// Number in `Prepared::things`.
    Thing(usize),
    /// Takes no room.
    Nothing,
}

struct Unit {
    at: usize,
    what: What,
    width: Length,
    style: usize,
}

struct Style {
    look: Rc<Look>,
    face: Face,
    em: Length,
    above: Length,
    below: Length,
    link: bool,
}

/// A paragraph whose letters have widths.
pub struct Prepared<'a> {
    units: Vec<Unit>,
    styles: Vec<Style>,
    things: Vec<Content>,
    shape: &'a Shape,
    facts: Facts<'a>,
    marker: Option<(Vec<Unit>, Align, After)>,
    length: usize,
    tab: Length,
    pub depends: bool,
}

/// The free part of a line: left and right edge, and how far down it is.
pub struct Room {
    pub left: Length,
    pub right: Length,
    pub y: Length,
}

pub fn style(measure: &mut dyn Measure, look: &Rc<Look>, small: bool, link: bool) -> (Face, Length, Length, Length, bool) {
    let face = measure.face(&look.font, look.bold, look.italic);
    let full = look.size.clamp(2, 3276) as Length * crate::length::HALF_POINT;
    let em = if small { part(look.em(), 4, 5) } else { look.em() };
    let (above, below) = measure.height(face);
    let raised = if look.shift == Shift::Super { full / 3 } else { 0 };
    let lowered = if look.shift == Shift::Sub { full / 8 } else { 0 };
    let up = part(em, above as i64, EM as i64) + raised - lowered;
    (face, em, up.max(0), (part(em, below as i64, EM as i64) - raised + lowered).max(0), link)
}

/// How far letters stand above the line.
pub fn lift(look: &Look) -> Length {
    let full = look.size.clamp(2, 3276) as Length * crate::length::HALF_POINT;
    match look.shift {
        Shift::None => 0,
        Shift::Super => full / 3,
        Shift::Sub => -(full / 8),
    }
}

impl<'a> Prepared<'a> {
    /// `width` bounds pictures.
    pub fn new(document: &Document, paragraph: &Paragraph, shape: &'a Shape, facts: Facts<'a>, width: Length, measure: &mut dyn Measure) -> Self {
        let mut new = Prepared {
            units: Vec::with_capacity(paragraph.text().len()),
            styles: Vec::new(),
            things: Vec::new(),
            shape,
            facts,
            marker: None,
            length: paragraph.text().len(),
            tab: if document.tab > 0 { document.tab } else { USUAL_TAB },
            depends: false,
        };
        let base = document.styles.look(paragraph.style);
        let mut mark = base.clone();
        mark.put(&paragraph.mark);
        // Number 0 gives an empty paragraph its height.
        new.style(measure, Rc::new(mark.clone()), false, false);
        if let Some((text, level)) = facts.marker {
            let mut look = mark;
            look.put(&level.letters);
            look.underline = level.letters.underline.unwrap_or_default();
            let style = new.style(measure, Rc::new(look), false, false);
            let units = core::mem::take(&mut new.units);
            new.letters(measure, 0, text, style, style);
            let units = core::mem::replace(&mut new.units, units);
            new.marker = Some((units, level.align, level.after));
        }
        let mut objects = paragraph.objects().iter();
        for (range, span) in paragraph.runs() {
            let mut look = base.clone();
            document.styles.over(&mut look, span.style);
            look.put(&span.own);
            let look = Rc::new(look);
            let link = span.link.is_some();
            let usual = new.style(measure, look.clone(), false, link);
            let small = if look.small_caps { new.style(measure, look.clone(), true, link) } else { usual };
            let (begin, mut from) = (range.start, range.start);
            let text = &paragraph.text()[range];
            for (n, letter) in text.char_indices().filter(|(_, c)| *c == OBJECT || *c == LINE_BREAK || *c == '\t') {
                let at = begin + n;
                new.letters_of(measure, from, &paragraph.text()[from..at], usual, small, look.hidden);
                from = at + letter.len_utf8();
                match letter {
                    '\t' => new.units.push(Unit { at, what: What::Tab, width: 0, style: usual }),
                    LINE_BREAK => new.units.push(Unit { at, what: What::NewLine(None), width: 0, style: usual }),
                    _ => {
                        if let Some(object) = objects.next() {
                            new.object(object, at, usual, width, measure);
                        }
                    }
                }
            }
            let end = begin + text.len();
            new.letters_of(measure, from, &paragraph.text()[from..end], usual, small, look.hidden);
        }
        new
    }

    fn style(&mut self, measure: &mut dyn Measure, look: Rc<Look>, small: bool, link: bool) -> usize {
        let (face, em, above, below, link) = style(measure, &look, small, link);
        self.styles.push(Style { look, face, em, above, below, link });
        self.styles.len() - 1
    }

    fn letters_of(&mut self, measure: &mut dyn Measure, at: usize, text: &str, usual: usize, small: usize, hidden: bool) {
        if !hidden {
            self.letters(measure, at, text, usual, small);
        }
    }

    fn letters(&mut self, measure: &mut dyn Measure, at: usize, text: &str, usual: usize, small: usize) {
        let caps = self.styles[usual].look.caps;
        let spacing = self.styles[usual].look.spacing;
        let mut last: Option<(char, usize)> = None;
        for (n, original) in text.char_indices() {
            let mut letter = original;
            let mut style = usual;
            if caps || small != usual && original.is_lowercase() {
                letter = capital(original);
                style = if caps { usual } else { small };
            }
            let (face, em) = (self.styles[style].face, self.styles[style].em);
            if let (Some((left, _)), Some(before)) = (last.filter(|l| l.1 == style), self.units.last_mut()) {
                before.width += part(em, measure.kern(face, left, letter) as i64, EM as i64);
            }
            // Places for a break count as letters, other marks take no part.
            let (what, width) = match letter {
                '\u{200B}' | '\u{AD}' => (What::Letter(letter), 0),
                '\u{200C}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}' => (What::Nothing, 0),
                _ => (What::Letter(letter), part(em, measure.advance(face, letter) as i64, EM as i64) + spacing),
            };
            self.units.push(Unit { at: at + n, what, width, style });
            last = Some((letter, style));
        }
    }

    /// A text of the layout that stands for one letter.
    fn stands_for(&mut self, measure: &mut dyn Measure, at: usize, text: &str, style: usize) {
        let first = self.units.len();
        self.letters(measure, at, text, style, style);
        self.units[first..].iter_mut().for_each(|u| u.at = at);
        if first == self.units.len() {
            self.units.push(Unit { at, what: What::Nothing, width: 0, style });
        }
    }

    fn thing(&mut self, at: usize, style: usize, width: Length, content: Content) {
        self.things.push(content);
        self.units.push(Unit { at, what: What::Thing(self.things.len() - 1), width, style });
    }

    fn object(&mut self, object: &Object, at: usize, style: usize, most: Length, measure: &mut dyn Measure) {
        let nothing = Unit { at, what: What::Nothing, width: 0, style };
        match object {
            Object::PageBreak => self.units.push(Unit { what: What::NewLine(Some(Break::Page)), ..nothing }),
            Object::ColumnBreak => self.units.push(Unit { what: What::NewLine(Some(Break::Column)), ..nothing }),
            Object::Picture(picture) if picture.float.is_none() => self.picture(picture, at, style, most),
            Object::Embedded(embedded) if embedded.picture.float.is_none() => self.picture(&embedded.picture, at, style, most),
            Object::Field(field) => {
                let text = match &field.kind {
                    FieldKind::PageNumber => {
                        self.depends = true;
                        self.facts.page.unwrap_or(&field.shown)
                    }
                    FieldKind::PageCount => {
                        self.depends = true;
                        self.facts.pages.unwrap_or(&field.shown)
                    }
                    _ => &field.shown,
                };
                let text = String::from(text);
                self.stands_for(measure, at, &text, style);
            }
            Object::Note { kind: NoteKind::Foot | NoteKind::End, story } => {
                self.depends = true;
                let number = self.facts.notes.get(*story).copied().flatten().unwrap_or(1).to_string();
                let mut look = (*self.styles[style].look).clone();
                look.shift = Shift::Super;
                let raised = self.style(measure, Rc::new(look), false, false);
                self.stands_for(measure, at, &number, raised);
            }
            Object::Kept(kept) if !kept.label.is_empty() => {
                let label = measure.name(&kept.label);
                let (face, em) = (self.styles[style].face, self.styles[style].em);
                let letters: i64 = label.chars().map(|c| measure.advance(face, c) as i64).sum();
                let width = (part(em, letters, EM as i64) + em).min(most);
                self.thing(at, style, width, Content::Frame { label, height: em / 4 * 5 });
            }
            _ => self.units.push(nothing),
        }
    }

    fn picture(&mut self, picture: &crate::model::Picture, at: usize, style: usize, most: Length) {
        let (mut width, mut height) = (picture.width.max(1), picture.height.max(1));
        if width > most && most > 0 {
            height = part(height, most as i64, width as i64).max(1);
            width = most;
        }
        self.thing(at, style, width, Content::Picture { media: picture.media, crop: picture.crop, height });
    }

    /// Breaks the paragraph. `room` gives the free part for a line at a height, or
    /// moves it down; it is asked with the edges of the text and the height of the line.
    /// It begins with the letter at `start`.
    pub fn lines(&self, width: Length, start: usize, mut room: impl FnMut(Room, Length) -> Room) -> Broken {
        let mut out = Broken { depends: self.depends, ..Default::default() };
        let mut from = self.units.partition_point(|u| u.at < start);
        let mut y = 0;
        loop {
            let first = out.lines.is_empty() && start == 0;
            let left = self.shape.left + if first { self.shape.first } else { 0 };
            let right = (width - self.shape.right).max(left + TWIP);
            let guess = self.height(from..(from + 1).min(self.units.len()));
            let mut free = room(Room { left, right, y }, guess.0);
            if free.right - free.left < NARROW.min(right - left) {
                free = Room { left, right, y: free.y };
            }
            let (mut line, mut next) = self.line(from, first, &free);
            if line.height > guess.0 {
                // A tall letter may reach a picture that a small one passes.
                let again = room(Room { left, right, y }, line.height);
                if (again.left, again.right, again.y) != (free.left, free.right, free.y) && again.right - again.left >= NARROW.min(right - left) {
                    free = again;
                    (line, next) = self.line(from, first, &free);
                }
            }
            line.y = free.y;
            y = line.y + line.height;
            let then = line.then;
            let new_line = next > from && matches!(self.units.get(next - 1), Some(Unit { what: What::NewLine(_), .. }));
            out.lines.push(line);
            from = next;
            // After a break of the page nothing of an ended paragraph is left.
            if from >= self.units.len() && !(new_line && then.is_none()) {
                break;
            }
        }
        out.height = y;
        out
    }

    /// Height and ascent of a line.
    fn height(&self, units: core::ops::Range<usize>) -> (Length, Length) {
        let (mut above, mut below) = (0, 0);
        let mut any = false;
        for unit in &self.units[units] {
            let style = &self.styles[unit.style];
            let (up, down) = match unit.what {
                What::Thing(n) => match &self.things[n] {
                    Content::Picture { height, .. } => (*height, 0),
                    Content::Frame { height, .. } => (*height, style.below),
                    Content::Letters { .. } => (0, 0),
                },
                What::Nothing => continue,
                _ => (style.above, style.below),
            };
            any = true;
            (above, below) = (above.max(up), below.max(down));
        }
        if !any {
            (above, below) = (self.styles[0].above, self.styles[0].below);
        }
        let natural = above + below;
        let height = match self.shape.line {
            LineHeight::Factor(factor) => part(natural, factor.clamp(24, 24_000) as i64, 240),
            LineHeight::AtLeast(least) => natural.max(least),
            LineHeight::Exactly(exact) => exact.max(TWIP),
        };
        (height, height - below.min(height))
    }

    fn may_break(&self, at: usize) -> bool {
        let (What::Letter(this), Some(next)) = (self.units[at].what, self.units.get(at + 1)) else {
            return matches!(self.units[at].what, What::Tab | What::Thing(_));
        };
        let next = match next.what {
            What::Letter(' ') => return false,
            What::Letter(next) => next,
            _ => return this == ' ' || this == '-',
        };
        match this {
            ' ' | '\u{200B}' | '\u{AD}' => true,
            '-' | '\u{2010}' => {
                let before = at.checked_sub(1).map(|n| self.units[n].what);
                next.is_alphabetic() && matches!(before, Some(What::Letter(b)) if b.is_alphanumeric())
            }
            '\u{2013}' | '\u{2014}' => !next.is_ascii_digit() && !",.;:!?)".contains(next),
            _ => (wide(this) || wide(next)) && !closes(next) && !opens(this) && !",.;:!?)]}%".contains(next) && !"([{".contains(this),
        }
    }

    fn line(&self, from: usize, first: bool, free: &Room) -> (Line, usize) {
        let mut x = free.left;
        let mut line = Line::default();
        let mut marker = None;
        if let (true, Some((units, align, after))) = (first, &self.marker) {
            let width: Length = units.iter().map(|u| u.width).sum();
            let start = match align {
                Align::Right => x - width,
                Align::Centre => x - width / 2,
                _ => x,
            };
            marker = Some((units, start));
            x = start + width;
            match after {
                After::Tab => {
                    let shift = free.left - (self.shape.left + self.shape.first);
                    let own = self.shape.left + shift;
                    x = if x <= own { own } else { self.stop(x, free.left - shift).0 };
                }
                After::Space => x += self.styles[units.last().map_or(0, |u| u.style)].em / 4,
                After::Nothing => {}
            }
        }
        let text_left = x;
        let mut places: Vec<Length> = Vec::new();
        let mut best = None;
        let mut end = self.units.len();
        // Spaces are stretched only behind the last tab.
        let mut stretch_from = from;
        for at in from..self.units.len() {
            let unit = &self.units[at];
            let mut width = unit.width;
            match unit.what {
                What::NewLine(then) => {
                    places.push(x);
                    line.then = then;
                    end = at + 1;
                    break;
                }
                What::Tab => {
                    let (stop, kind) = self.stop(x, 0);
                    let start = match kind {
                        TabKind::Right | TabKind::Centre | TabKind::Decimal => {
                            let behind = self.behind(at + 1, kind);
                            (stop - behind).max(x)
                        }
                        _ => stop,
                    };
                    width = start - x;
                    if x + width > free.right && at > from {
                        end = at;
                        break;
                    }
                    stretch_from = at + 1;
                }
                _ => {}
            }
            let hangs = matches!(unit.what, What::Letter(' ') | What::Nothing | What::Letter('\u{200B}') | What::Tab);
            if x + width > free.right && !hangs && at > from {
                end = best.unwrap_or(at);
                break;
            }
            places.push(x);
            x += width;
            if self.may_break(at) {
                best = Some(at + 1);
            }
        }
        places.truncate(end - from);
        // The end of the visible part.
        let shown = (from..end).rev().find(|n| !matches!(self.units[*n].what, What::Letter(' ') | What::NewLine(_) | What::Nothing)).map_or(from, |n| n + 1);
        let hyphen = end > from && end < self.units.len() && matches!(self.units[end - 1].what, What::Letter('\u{AD}'));
        let edge = |n: usize| {
            let place = places.get(n - from).copied();
            place.unwrap_or_else(|| places.last().map_or(text_left, |p| p + if n > from { self.width_at(n - 1, x, &places, from) } else { 0 }))
        };
        let right = edge(shown);
        let spare = (free.right - right).max(0);
        let last = end >= self.units.len() || matches!(self.units[end - 1].what, What::NewLine(_));
        let mut shift = 0;
        match self.shape.align {
            Align::Centre => shift = spare / 2,
            Align::Right => shift = spare,
            Align::Justify if !last => {
                let gaps = (stretch_from..shown).filter(|n| self.units[*n].what == What::Letter(' ')).count() as i64;
                if gaps > 0 {
                    let mut passed = 0;
                    for n in stretch_from..end {
                        places[n - from] += part(spare, passed.min(gaps), gaps);
                        passed += (self.units[n].what == What::Letter(' ')) as i64;
                    }
                }
            }
            _ => {}
        }
        places.iter_mut().for_each(|p| *p += shift);
        let ends_at = places.last().map_or(text_left + shift, |p| p + self.own_width(end - 1, x + shift, *p));
        if let Some((units, start)) = marker {
            let mut at = start + shift;
            let spots: Vec<Length> = units.iter().map(|u| (at, at += u.width).0).collect();
            self.pieces(units, &spots, at, &mut line.pieces);
        }
        self.pieces(&self.units[from..end], &places, ends_at, &mut line.pieces);
        if hyphen {
            self.hyphen(&self.units[end - 1], ends_at, &mut line.pieces);
        }
        line.start = self.units.get(from).map_or(self.length, |u| u.at);
        line.end = self.units.get(end).map_or(self.length, |u| u.at);
        for (unit, place) in self.units[from..end].iter().zip(&places) {
            if line.stops.last().is_none_or(|s| s.0 < unit.at) {
                line.stops.push((unit.at, *place));
            }
        }
        let closed = end > from && matches!(self.units[end - 1].what, What::NewLine(_));
        if !closed && (end >= self.units.len() || line.stops.is_empty()) {
            line.stops.push((line.end, ends_at));
        }
        (line.height, line.ascent) = self.height(from..end);
        (line, end)
    }

    fn own_width(&self, at: usize, reached: Length, place: Length) -> Length {
        match self.units[at].what {
            What::Tab => (reached - place).max(0),
            What::NewLine(_) => 0,
            _ => self.units[at].width,
        }
    }

    fn width_at(&self, at: usize, reached: Length, places: &[Length], from: usize) -> Length {
        self.own_width(at, reached, places[at - from])
    }

    /// The next tab stop behind `x`, measured from the left edge of the column.
    fn stop(&self, x: Length, origin: Length) -> (Length, TabKind) {
        let own = self.shape.tabs.iter().filter(|t| t.kind != TabKind::Clear && t.at + origin > x).min_by_key(|t| t.at);
        let hanging = (self.shape.first < 0 && self.shape.left > x).then_some(self.shape.left);
        match (own, hanging) {
            (Some(tab), Some(left)) if left < tab.at => (left, TabKind::Left),
            (Some(tab), _) => (tab.at + origin, tab.kind),
            (None, Some(left)) => (left, TabKind::Left),
            (None, None) => ((x.div_euclid(self.tab) + 1) * self.tab, TabKind::Left),
        }
    }

    fn leader(&self, stop: Length) -> Option<char> {
        self.shape.tabs.iter().find(|t| (t.at - stop).abs() <= TWIP).and_then(|t| t.leader)
    }

    /// Width of the text after a tab that is aligned at its stop.
    fn behind(&self, from: usize, kind: TabKind) -> Length {
        let mut width = 0;
        for unit in &self.units[from..] {
            match unit.what {
                What::Tab | What::NewLine(_) => break,
                What::Letter(',' | '.') if kind == TabKind::Decimal => break,
                _ => width += unit.width,
            }
        }
        if kind == TabKind::Centre { width / 2 } else { width }
    }

    fn pieces(&self, units: &[Unit], places: &[Length], end: Length, out: &mut Vec<Piece>) {
        let mut at = 0;
        while at < units.len() {
            let style = &self.styles[units[at].style];
            let x = places[at];
            let piece = |width, content| Piece { x, width, face: style.face, em: style.em, look: style.look.clone(), link: style.link, content };
            let next = |n: usize| places.get(n).copied().unwrap_or(end);
            match units[at].what {
                What::Letter(_) => {
                    let same = |u: &Unit| matches!(u.what, What::Letter(_)) && u.style == units[at].style;
                    let stop = at + units[at..].iter().take_while(|u| same(u)).count();
                    let mut text = String::new();
                    let mut spots = Vec::new();
                    for n in at..stop {
                        if let What::Letter(letter) = units[n].what {
                            if letter != '\u{AD}' && letter != '\u{200B}' {
                                text.push(letter);
                                spots.push(places[n] - x);
                            }
                        }
                    }
                    if !text.is_empty() {
                        out.push(piece(next(stop) - x, Content::Letters { text: text.into(), places: spots.into() }));
                    }
                    at = stop;
                    continue;
                }
                What::Tab => {
                    let width = next(at + 1) - x;
                    let leader = self.leader_over(x + width);
                    let mut text = String::new();
                    let mut spots = Vec::new();
                    if let Some(letter) = leader {
                        let step = (style.em / 3).max(TWIP);
                        // On a common grid, so that the dots of all lines meet.
                        let mut dot = (x / step + 1) * step;
                        while dot + step <= x + width && spots.len() < 2000 {
                            text.push(letter);
                            spots.push(dot - x);
                            dot += step;
                        }
                    }
                    let lined = style.look.underline != Default::default() || style.look.ground != Default::default();
                    if !text.is_empty() || lined {
                        out.push(piece(width, Content::Letters { text: text.into(), places: spots.into() }));
                    }
                }
                What::Thing(n) => out.push(piece(units[at].width, self.things[n].clone())),
                What::Nothing | What::NewLine(_) => {}
            }
            at += 1;
        }
    }

    /// The leader of the stop that a gap leads to. Text may end before a right stop.
    fn leader_over(&self, end: Length) -> Option<char> {
        self.leader(end).or_else(|| {
            let next = self.shape.tabs.iter().filter(|t| t.at >= end && t.kind != TabKind::Left && t.kind != TabKind::Clear).min_by_key(|t| t.at)?;
            next.leader
        })
    }

    fn hyphen(&self, unit: &Unit, x: Length, out: &mut Vec<Piece>) {
        let style = &self.styles[unit.style];
        let content = Content::Letters { text: "-".into(), places: Box::new([0]) };
        out.push(Piece { x, width: style.em / 3, face: style.face, em: style.em, look: style.look.clone(), link: style.link, content });
    }
}

fn capital(letter: char) -> char {
    if letter == 'ß' {
        return 'ẞ';
    }
    let mut upper = letter.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) => one,
        _ => letter,
    }
}

/// Letters of East Asian scripts, between which a line may end.
fn wide(letter: char) -> bool {
    matches!(letter as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF)
}
fn closes(letter: char) -> bool {
    "、。，．」』】）〉》〕！？：；ー々".contains(letter)
}
fn opens(letter: char) -> bool {
    "「『【（〈《〔".contains(letter)
}
