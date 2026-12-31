//! Formulas of ODS files (OpenFormula) and the English form of Excel, in both directions.
//!
//! `of:=SUM([.A1:.B2];1)` is `SUM(A1:B2,1)`. The translation works on the text and gives
//! `None` when it meets something without a counterpart: the caller then keeps the stored
//! value and the original text. A guess could give a wrong number.
mod from_excel;
mod names;
mod to_excel;

pub use from_excel::from_excel;
pub use to_excel::to_excel;

/// Longer than Excel allows (8192), short enough to be harmless.
const LONGEST: usize = 64 * 1024;

/// Error values as both forms write them.
const ERRORS: [&str; 7] = ["#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A"];

fn error(text: &str) -> Option<&'static str> {
    ERRORS.into_iter().find(|e| text.get(..e.len()).is_some_and(|t| t.eq_ignore_ascii_case(e)))
}

fn is_name_start(letter: char) -> bool {
    letter.is_alphabetic() || letter == '_'
}

fn is_name_part(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '.'
}

/// The length of a text in quotes at the start, with the quotes. Two quotes are one inside.
fn quoted(text: &str, quote: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 1;
    while at < bytes.len() {
        if bytes[at] == quote {
            if bytes.get(at + 1) != Some(&quote) {
                return Some(at + 1);
            }
            at += 1;
        }
        at += 1;
    }
    None
}

/// The length of a number without sign at the start.
fn number(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let mut end = digits(0);
    if bytes.get(end) == Some(&b'.') {
        end += 1 + digits(end + 1);
    }
    if end > 0 && matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let power = digits((end + 1 + sign).min(bytes.len()));
        if power > 0 {
            end += 1 + sign + power;
        }
    }
    end
}

/// What stands after the dot or the `!`: a cell, a column or a row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Corner {
    Cell,
    Column,
    Row,
}

/// Reads `$A$1`, `$A` or `$1` and returns its length.
fn corner(text: &str) -> Option<(Corner, usize)> {
    let bytes = text.as_bytes();
    let dollar = |at: usize| usize::from(bytes.get(at) == Some(&b'$'));
    let letters_from = dollar(0);
    let letters = bytes[letters_from..].iter().take_while(|b| b.is_ascii_alphabetic()).count();
    if letters > 3 {
        return None;
    }
    let digits_from = if letters == 0 { letters_from } else { letters_from + letters + dollar(letters_from + letters) };
    let digits = bytes[digits_from..].iter().take_while(|b| b.is_ascii_digit()).count();
    match (letters, digits) {
        (0, 0) => None,
        (_, 0) => Some((Corner::Column, letters_from + letters)),
        (0, 1..=7) => Some((Corner::Row, digits_from + digits)),
        (_, 1..=7) => Some((Corner::Cell, digits_from + digits)),
        _ => None,
    }
}
