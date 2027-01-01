//! Finds and replaces texts in the cells of a sheet.
use super::Document;
use crate::{formula::Grammar, place::{Area, At}, show, sheet::{Sheet, SheetId}, workbook::Workbook};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub text: String,
    /// Large and small letters differ
    pub case: bool,
    /// The cell says nothing else
    pub whole: bool,
}

impl Query {
    fn places(&self, text: &str) -> Vec<(usize, usize)> {
        if self.text.is_empty() {
            return Vec::new();
        }
        let same = |a: char, b: char| if self.case { a == b } else { a == b || a.to_lowercase().eq(b.to_lowercase()) };
        let mut out = Vec::new();
        let mut from = 0;
        while from < text.len() {
            let mut rest = text[from..].chars();
            if self.text.chars().all(|w| rest.next().is_some_and(|c| same(c, w))) {
                let end = text.len() - rest.as_str().len();
                out.push((from, end));
                from = end;
            } else {
                from += text[from..].chars().next().map_or(1, char::len_utf8);
            }
        }
        if self.whole {
            out.retain(|p| *p == (0, text.len()));
        }
        out
    }
    fn is_in(&self, text: &str) -> bool {
        !self.places(text).is_empty()
    }
    fn replaced(&self, text: &str, with: &str) -> Option<String> {
        let places = self.places(text);
        let mut out = String::new();
        let mut from = 0;
        for (start, end) in &places {
            out += &text[from..*start];
            out += with;
            from = *end;
        }
        (!places.is_empty()).then(|| out + &text[from..])
    }
}

/// All cells that show the text, or have it in their formula, row by row. Hidden rows do
/// not count.
pub fn find(book: &Workbook, sheet: &Sheet, query: &Query, grammar: Grammar, language: &str) -> Vec<At> {
    if query.text.is_empty() {
        return Vec::new();
    }
    let seen = |at: At| !sheet.row(at.row).is_some_and(|r| r.hidden || r.filtered) && !sheet.column(at.column).is_some_and(|c| c.hidden);
    let has = |at: At, formula: bool| query.is_in(&show::cell(book, sheet, at, language).text) || formula && query.is_in(&show::typed(book, sheet, at, grammar));
    sheet.cells(Area::all()).filter(|(at, c)| !c.is_blank() && seen(*at) && has(*at, c.formula.is_some())).map(|c| c.0).collect()
}

impl Document {
    /// Changes what is typed in these cells, as one step. Returns how many were changed: a
    /// formula that would be wrong afterwards stays, and so does a date or number that only
    /// looks as if it had the text.
    pub fn replace(&mut self, sheet: SheetId, cells: &[At], query: &Query, with: &str, grammar: Grammar) -> usize {
        self.together(|doc| {
            let mut count = 0;
            for &at in cells {
                let old = doc.typed(sheet, at, grammar);
                if let Some(new) = query.replaced(&old, with).filter(|n| *n != old) {
                    count += doc.type_in(sheet, at, &new, grammar).is_ok() as usize;
                }
            }
            count
        })
    }
}
