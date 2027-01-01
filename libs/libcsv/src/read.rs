//! Fields, row by row.
use crate::dialect::{separator_line, Dialect};
use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field<'a> {
    pub text: Cow<'a, str>,
    /// It stood in quotes. Most programs treat `"007"` as a number all the same.
    pub quoted: bool,
}

/// Reads a text row by row and borrows from it, so a large file is not held twice.
///
/// Every text can be read. A quote inside a field without quotes is a letter, and what
/// follows a closing quote belongs to the field, as in Excel.
pub struct Reader<'a> {
    text: &'a str,
    dialect: Dialect,
    place: usize,
    open_quote: bool,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str, dialect: Dialect) -> Self {
        let place = separator_line(text).map_or(0, |(_, length)| length);
        Reader { text, dialect, place, open_quote: false }
    }

    /// Fills `row` with the next row, which has at least one field. `false` at the end.
    pub fn next_row(&mut self, row: &mut Vec<Field<'a>>) -> bool {
        row.clear();
        if self.place >= self.text.len() {
            return false;
        }
        loop {
            row.push(self.field());
            let rest = &self.text[self.place..];
            let Some(next) = rest.chars().next() else { return true };
            self.place += if rest.starts_with("\r\n") { 2 } else { next.len_utf8() };
            if next != self.dialect.separator {
                return true;
            }
            // A separator as the last letter of the file still has a field after it.
        }
    }

    /// A quote was never closed, so the last field holds the rest of the file.
    pub fn is_cut_off(&self) -> bool {
        self.open_quote
    }

    fn field(&mut self) -> Field<'a> {
        let quote = self.dialect.quote;
        let Some(inner) = self.text[self.place..].strip_prefix(quote) else {
            return Field { text: Cow::Borrowed(self.plain()), quoted: false };
        };
        self.place += quote.len_utf8();
        let mut owned: Option<String> = None;
        let mut rest = inner;
        loop {
            let Some(end) = rest.find(quote) else {
                self.open_quote = true;
                self.place = self.text.len();
                return Field { text: join(owned, rest), quoted: true };
            };
            let after = &rest[end + quote.len_utf8()..];
            self.place = self.text.len() - after.len();
            if after.starts_with(quote) {
                // Two quotes are one: keep the first, go on behind the second.
                owned.get_or_insert_with(String::new).push_str(&rest[..end + quote.len_utf8()]);
                rest = &after[quote.len_utf8()..];
                continue;
            }
            let text = join(owned, &rest[..end]);
            let tail = self.plain();
            let text = if tail.is_empty() { text } else { Cow::Owned(text.into_owned() + tail) };
            return Field { text, quoted: true };
        }
    }

    /// Everything up to the next separator or end of line.
    fn plain(&mut self) -> &'a str {
        let rest = &self.text[self.place..];
        let separator = self.dialect.separator;
        let end = rest.find(|c| c == separator || c == '\n' || c == '\r').unwrap_or(rest.len());
        self.place += end;
        &rest[..end]
    }
}

fn join(owned: Option<String>, part: &str) -> Cow<'_, str> {
    match owned {
        Some(mut text) => {
            text.push_str(part);
            Cow::Owned(text)
        }
        None => Cow::Borrowed(part),
    }
}
