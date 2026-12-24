//! Finds text in the lines of an editor.
use super::text_pattern::Pattern;
use alloc::{string::String, vec::Vec};

/// Upper and lower case count as different.
pub const FIND_CASE: u32 = 1;
/// Only whole words.
pub const FIND_WORD: u32 = 2;
/// The text is a regular expression.
pub const FIND_PATTERN: u32 = 4;

pub(crate) struct Query {
    text: Vec<char>,
    flags: u32,
    pattern: Option<Pattern>,
}

impl Query {
    /// Looks for the first line of `text`. None if there is nothing to look
    /// for or the pattern is not valid.
    pub fn new(text: &[u8], flags: u32) -> Option<Self> {
        let line = text.split(|b| matches!(b, b'\n' | b'\r')).next()?;
        if flags & FIND_PATTERN != 0 {
            let text = core::str::from_utf8(line).ok().filter(|t| !t.is_empty())?;
            let pattern = Pattern::new(text, flags & FIND_CASE != 0)?;
            return Some(Self { text: Vec::new(), flags, pattern: Some(pattern) });
        }
        let (mut chars, mut at) = (Vec::new(), 0);
        while at < line.len() {
            let (c, len) = char_at(line, at);
            chars.push(fold(c, flags));
            at += len;
        }
        (!chars.is_empty()).then_some(Self { text: chars, flags, pattern: None })
    }

    /// The first match at or behind the byte `from`, as a range of bytes.
    fn next(&self, line: &[u8], from: usize) -> Option<(usize, usize)> {
        let mut at = from;
        while at < line.len() {
            if let Some(end) = self.end_of_match(line, at) {
                return Some((at, end));
            }
            at += char_at(line, at).1;
        }
        None
    }

    /// All matches of a line. They do not overlap.
    pub fn all<'a>(&'a self, line: &'a [u8]) -> impl Iterator<Item = (usize, usize)> + 'a {
        let mut from = 0;
        let plain = core::iter::from_fn(move || {
            let found = self.next(line, from)?;
            from = found.1;
            Some(found)
        });
        let pattern = self.pattern.as_ref();
        let found = pattern.zip(core::str::from_utf8(line).ok()).map_or(Vec::new(), |(p, line)| p.all(line));
        let found = found.into_iter().filter(|m| self.fits(line, *m));
        // Without a text to look for, the plain search would match everywhere.
        plain.take(if pattern.is_some() { 0 } else { usize::MAX }).chain(found)
    }

    /// The matches of a line and what takes their place.
    pub fn edits(&self, line: &[u8], new: &[u8]) -> Vec<(usize, usize, Vec<u8>)> {
        let Some(pattern) = &self.pattern else {
            return self.all(line).map(|(start, end)| (start, end, new.to_vec())).collect();
        };
        let Ok(line_text) = core::str::from_utf8(line) else { return Vec::new() };
        let edits = pattern.edits(line_text, &String::from_utf8_lossy(new)).into_iter();
        edits.filter(|e| self.fits(line, (e.0, e.1))).map(|e| (e.0, e.1, e.2.into_bytes())).collect()
    }

    fn fits(&self, line: &[u8], (start, end): (usize, usize)) -> bool {
        self.flags & FIND_WORD == 0 || self.is_word(line, start, end)
    }

    fn end_of_match(&self, line: &[u8], start: usize) -> Option<usize> {
        let mut at = start;
        for wanted in &self.text {
            if at >= line.len() {
                return None;
            }
            let (c, len) = char_at(line, at);
            if fold(c, self.flags) != *wanted {
                return None;
            }
            at += len;
        }
        self.fits(line, (start, at)).then_some(at)
    }

    /// Words end where a letter meets something else.
    fn is_word(&self, line: &[u8], start: usize, end: usize) -> bool {
        let before = |at: usize| (0..at).rev().find(|i| line[*i] & 0xC0 != 0x80).map(|i| char_at(line, i).0);
        let behind = |at: usize| (at < line.len()).then(|| char_at(line, at).0);
        let joined = |at: usize| before(at).is_some_and(in_word) && behind(at).is_some_and(in_word);
        !joined(start) && !joined(end)
    }
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn fold(c: char, flags: u32) -> char {
    if flags & FIND_CASE != 0 {
        c
    } else if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

/// The character at a byte and its length. Broken text counts byte by byte.
fn char_at(line: &[u8], at: usize) -> (char, usize) {
    let first = line[at];
    let len = match first {
        0..=0x7F => return (first as char, 1),
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    };
    let text = line.get(at..at + len).and_then(|b| core::str::from_utf8(b).ok());
    text.and_then(|t| t.chars().next()).map_or((char::REPLACEMENT_CHARACTER, 1), |c| (c, len))
}

/// Counts matches in reading order and picks one of them.
/// `at` are the start and the end of the selection, or twice the caret.
pub(crate) struct Search {
    at: ((usize, usize), (usize, usize)),
    step: Step,
    pub count: usize,
    first: Option<Place>,
    ahead: Option<Place>,
    behind: Option<Place>,
    last: Option<Place>,
}

/// Number of the match from 1, its row and its bytes.
pub(crate) type Place = (usize, usize, usize, usize);

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// The match that is selected, if any.
    Stay,
    /// The nearest one from the start of the selection on.
    Here,
    Next,
    Previous,
}

impl Search {
    pub fn new(at: ((usize, usize), (usize, usize)), step: Step) -> Self {
        Self { at, step, count: 0, first: None, ahead: None, behind: None, last: None }
    }

    pub fn add(&mut self, row: usize, (start, end): (usize, usize)) {
        self.count += 1;
        let place = (self.count, row, start, end);
        let ahead = match self.step {
            Step::Stay => self.at == ((row, start), (row, end)),
            Step::Here | Step::Previous => (row, start) >= self.at.0,
            Step::Next => (row, start) >= self.at.1,
        };
        self.first.get_or_insert(place);
        self.last = Some(place);
        if ahead {
            self.ahead.get_or_insert(place);
        } else {
            self.behind = Some(place);
        }
    }

    /// The chosen match. The search goes on at the other end of the text.
    pub fn result(&self) -> Option<Place> {
        match self.step {
            Step::Stay => self.ahead,
            Step::Here | Step::Next => self.ahead.or(self.first),
            Step::Previous => self.behind.or(self.last),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str, flags: u32, line: &str) -> Vec<(usize, usize)> {
        Query::new(text.as_bytes(), flags).map_or(Vec::new(), |q| q.all(line.as_bytes()).collect())
    }

    #[test]
    fn matches_of_a_line() {
        assert_eq!(all("aa", 0, "aAaaa"), [(0, 2), (2, 4)]);
        assert_eq!(all("aa", FIND_CASE, "aAaaa"), [(2, 4)]);
        assert_eq!(all("", 0, "abc"), []);
        assert_eq!(all("\nb", 0, "abc"), []);
        assert_eq!(all("b\nc", 0, "abc"), [(1, 2)]);
        assert_eq!(all("x", 0, ""), []);
    }

    #[test]
    fn letters_beyond_ascii() {
        assert_eq!(all("ÄPFEL", 0, "zwei Äpfel, äpfel"), [(5, 11), (13, 19)]);
        // Not in the middle of a character, and broken text does no harm.
        let query = Query::new("ü".as_bytes(), 0).unwrap();
        assert_eq!(query.all(&[0xC3, b'a', 0xC3, 0xBC, 0xC3]).collect::<Vec<_>>(), [(2, 4)]);
    }

    #[test]
    fn whole_words() {
        assert_eq!(all("id", FIND_WORD, "id id_2 pid (ID) üid"), [(0, 2), (13, 15)]);
        assert_eq!(all("->", FIND_WORD, "a->b"), [(1, 3)]);
    }

    #[test]
    fn walks_through_the_text() {
        let walk = |at, step| {
            let mut search = Search::new(at, step);
            for place in [(1, (0, 2)), (1, (4, 6)), (3, (0, 2))] {
                search.add(place.0, place.1);
            }
            (search.result().map_or(0, |p| p.0), search.count)
        };
        let second = ((1, 4), (1, 6));
        assert_eq!(walk(second, Step::Stay), (2, 3));
        assert_eq!(walk(second, Step::Here), (2, 3));
        assert_eq!(walk(second, Step::Next), (3, 3));
        assert_eq!(walk(second, Step::Previous), (1, 3));
        assert_eq!(walk(((1, 5), (1, 5)), Step::Stay), (0, 3));
        assert_eq!(walk(((3, 0), (3, 2)), Step::Next), (1, 3));
        assert_eq!(walk(((1, 0), (1, 2)), Step::Previous), (3, 3));
    }
}
