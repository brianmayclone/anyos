//! Conditions of COUNTIF and its relatives, and patterns with `*` and `?`.
use super::{compare, Machine};
use crate::{sheet::Compare, value::Value};
use alloc::{string::String, vec::Vec};
use core::cmp::Ordering;

#[derive(Clone, Debug)]
pub(crate) struct Criterion {
    how: Compare,
    with: Value,
    pattern: Option<Vec<Piece>>,
    /// The condition as it was written, if it is a number
    typed: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Letter(char),
    Any,
    All,
}

impl Criterion {
    pub fn new(machine: &Machine, value: &Value) -> Criterion {
        let Value::Text(text) = value else {
            // A condition that points to an empty cell means 0
            let with = if value.is_empty() { Value::Number(0.0) } else { value.clone() };
            return Criterion { how: Compare::Equal, with, pattern: None, typed: None };
        };
        let (how, rest) = [("<>", Compare::Not), ("<=", Compare::LessEqual), (">=", Compare::GreaterEqual), ("=", Compare::Equal), ("<", Compare::Less), (">", Compare::Greater)]
            .into_iter()
            .find_map(|(sign, how)| Some((how, text.strip_prefix(sign)?)))
            .unwrap_or((Compare::Equal, text));
        let typed = Value::text(rest);
        let mut kept = None;
        let with = if rest.is_empty() {
            // `=` and `<>` ask for empty cells, `""` for empty texts too
            if text.is_empty() { typed } else { Value::Empty }
        } else if let Some(error) = crate::Error::from_code(rest) {
            Value::Error(error)
        } else if let Ok(number) = machine.number(&typed) {
            kept = Some(typed);
            Value::Number(number)
        } else if let Ok(truth) = machine.truth(&typed) {
            Value::Bool(truth)
        } else {
            typed
        };
        let pattern = match (&with, how) {
            (Value::Text(text), Compare::Equal | Compare::Not) if text.contains(['*', '?', '~']) => Some(pattern(text)),
            _ => None,
        };
        Criterion { how, with, pattern, typed: kept }
    }

    pub fn fits(&self, machine: &Machine, value: &Value) -> bool {
        let equal = || match (&self.with, value) {
            (Value::Empty, _) => value.is_empty(),
            (Value::Text(text), Value::Empty) => text.is_empty(),
            (Value::Text(_), Value::Text(found)) if self.pattern.is_some() => self.pattern.as_ref().is_some_and(|p| matches(p, found)),
            (Value::Number(_), Value::Number(_)) | (Value::Bool(_), Value::Bool(_)) | (Value::Text(_), Value::Text(_)) => compare(value, &self.with) == Ordering::Equal,
            (Value::Error(a), Value::Error(b)) => a == b,
            // Texts that are numbers, such as post codes. With more than 15 digits, as in the
            // number of an account, different ones would become the same number
            (Value::Number(number), Value::Text(found)) => {
                self.typed.as_ref().is_some_and(|typed| compare(value, typed) == Ordering::Equal)
                    || found.bytes().filter(u8::is_ascii_digit).count() <= 15 && machine.number(value).is_ok_and(|n| n == *number)
            }
            _ => false,
        };
        let order = |fits: fn(Ordering) -> bool| match (&self.with, value) {
            (Value::Number(_), Value::Number(_)) | (Value::Text(_), Value::Text(_)) | (Value::Bool(_), Value::Bool(_)) => fits(compare(value, &self.with)),
            _ => false,
        };
        match self.how {
            Compare::Equal => equal(),
            Compare::Not => !equal(),
            Compare::Less => order(Ordering::is_lt),
            Compare::LessEqual => order(Ordering::is_le),
            Compare::Greater => order(Ordering::is_gt),
            Compare::GreaterEqual => order(Ordering::is_ge),
            _ => false,
        }
    }
}

/// `~` takes away the meaning of the next letter.
fn pattern(text: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut letters = text.chars().flat_map(char::to_lowercase).peekable();
    while let Some(c) = letters.next() {
        pieces.push(match c {
            '*' => Piece::All,
            '?' => Piece::Any,
            '~' if letters.peek().is_some_and(|n| matches!(n, '*' | '?' | '~')) => Piece::Letter(letters.next().unwrap_or('~')),
            c => Piece::Letter(c),
        });
    }
    // Several stars mean the same as one
    pieces.dedup_by(|a, b| *a == Piece::All && *b == Piece::All);
    pieces
}

fn matches(pattern: &[Piece], text: &str) -> bool {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let (mut p, mut t) = (0, 0);
    let mut back = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(Piece::All) => {
                back = Some((p, t));
                p += 1;
            }
            Some(Piece::Any) => (p, t) = (p + 1, t + 1),
            Some(Piece::Letter(c)) if *c == text[t] => (p, t) = (p + 1, t + 1),
            _ => match back {
                Some((star, from)) => {
                    back = Some((star, from + 1));
                    (p, t) = (star + 1, from + 1);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|p| *p == Piece::All)
}

/// Whether a text fits a pattern, for lookups.
pub(crate) fn fits(wanted: &str, text: &str) -> bool {
    matches(&pattern(wanted), text)
}

/// The first place in a text where a pattern begins, for SEARCH. In letters from 0.
pub(crate) fn search(wanted: &str, text: &str, from: usize) -> Option<usize> {
    let mut pieces = pattern(wanted);
    pieces.push(Piece::All);
    let letters: Vec<char> = text.chars().collect();
    (from..=letters.len()).find(|&start| matches(&pieces, &letters[start..].iter().collect::<String>()))
}

pub(crate) fn has_pattern(text: &str) -> bool {
    text.contains(['*', '?', '~'])
}
