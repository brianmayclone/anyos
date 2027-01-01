//! How the fields of a file are separated.
use crate::read::Reader;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect {
    pub separator: char,
    pub quote: char,
}

/// In the order in which they win when a file fits more than one. The comma comes late
/// because `1,5;2,5` also looks like a table with commas.
const CANDIDATES: [char; 4] = ['\t', ';', ',', '|'];

/// Enough to know a file, little enough to be quick with a large one.
const SAMPLE_BYTES: usize = 64 * 1024;
const SAMPLE_ROWS: usize = 200;

impl Dialect {
    pub const COMMA: Dialect = Dialect { separator: ',', quote: '"' };
    pub const SEMICOLON: Dialect = Dialect { separator: ';', quote: '"' };
    pub const TAB: Dialect = Dialect { separator: '\t', quote: '"' };

    /// Finds the separator that gives most rows the same number of fields. A first line
    /// `sep=;`, as Excel knows it, decides alone; [`Reader`] skips it.
    pub fn detect(text: &str) -> Dialect {
        if let Some((separator, _)) = separator_line(text) {
            return Dialect { separator, quote: '"' };
        }
        let mut end = text.len().min(SAMPLE_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let cut = end < text.len();
        let mut best = Dialect::COMMA;
        // Rows that agree, of all rows; compared without dividing.
        let mut score = (0usize, 1usize);
        for separator in CANDIDATES {
            let dialect = Dialect { separator, quote: '"' };
            let Some(new) = agreement(&text[..end], dialect, cut) else { continue };
            if new.0 * score.1 > score.0 * new.1 {
                score = new;
                best = dialect;
            }
        }
        best
    }
}

/// How many rows have the most frequent number of fields, and how many rows there are.
fn agreement(sample: &str, dialect: Dialect, cut: bool) -> Option<(usize, usize)> {
    let mut reader = Reader::new(sample, dialect);
    let mut row = Vec::new();
    let mut widths = Vec::new();
    while widths.len() < SAMPLE_ROWS && reader.next_row(&mut row) {
        // An empty line says nothing about the separator.
        if row.len() > 1 || !row[0].text.is_empty() {
            widths.push(row.len());
        }
    }
    // The last row of a cut sample is not whole.
    if cut && widths.len() > 1 && widths.len() < SAMPLE_ROWS {
        widths.pop();
    }
    let mut counts = BTreeMap::new();
    for &width in &widths {
        *counts.entry(width).or_insert(0usize) += 1;
    }
    let (_, &rows) = counts.iter().filter(|(&width, _)| width > 1).max_by_key(|(_, &rows)| rows)?;
    Some((rows, widths.len()))
}

/// The separator named by a first line `sep=;`, and the length of that line.
pub(crate) fn separator_line(text: &str) -> Option<(char, usize)> {
    let head = text.get(..4)?;
    if !head.eq_ignore_ascii_case("sep=") {
        return None;
    }
    let separator = text[4..].chars().next().filter(|c| !matches!(c, '\r' | '\n' | '"'))?;
    let after = 4 + separator.len_utf8();
    let rest = &text[after..];
    let line_end = if rest.starts_with("\r\n") {
        2
    } else if rest.starts_with(['\r', '\n']) {
        1
    } else if rest.is_empty() {
        0
    } else {
        return None;
    };
    Some((separator, after + line_end))
}
