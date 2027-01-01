// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What the list below the address bar offers, and what may be asked for it.

use alloc::string::String;
use alloc::vec::Vec;

/// Known pages come first, at most so many.
const PAGES: usize = 4;
const ROWS: usize = 9;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bookmark,
    Visited,
    Search,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    /// The title of a page or the words to search for.
    pub text: String,
    /// Empty for a search.
    pub url: String,
}

/// The address as people read it.
pub fn short(url: &str) -> &str {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    rest.strip_prefix("www.").unwrap_or(rest).trim_end_matches('/')
}

/// How well a page fits: 0 best, `None` not at all. All words have to occur.
fn fit(typed: &str, row: &Row) -> Option<u32> {
    let (title, url) = (row.text.to_lowercase(), short(&row.url).to_lowercase());
    let starts = |text: &str, word: &str| {
        text.match_indices(word).any(|(at, _)| at == 0 || text[..at].chars().next_back().is_some_and(|c| !c.is_alphanumeric()))
    };
    if url.starts_with(short(typed)) && !short(typed).is_empty() {
        return Some(0);
    }
    let mut worst = 0;
    for word in typed.split_whitespace() {
        worst = worst.max(match word {
            _ if starts(&title, word) || starts(&url, word) => 1,
            // Two letters in the middle of a word are chance.
            _ if word.chars().count() > 2 && (title.contains(word) || url.contains(word)) => 2,
            _ => return None,
        });
    }
    Some(worst)
}

/// `pages` in the order of their use, `searches` as the engine sent them.
pub fn rows(typed: &str, pages: impl Iterator<Item = Row>, searches: &[String]) -> Vec<Row> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut fitting: Vec<(u32, Row)> = Vec::new();
    for row in pages {
        let Some(fit) = fit(&typed, &row) else { continue };
        if !fitting.iter().any(|(_, other)| short(&other.url) == short(&row.url)) {
            fitting.push((fit, row));
        }
    }
    fitting.sort_by_key(|(fit, _)| *fit);
    let mut rows: Vec<Row> = fitting.into_iter().take(PAGES).map(|(_, row)| row).collect();
    for words in searches {
        // What was typed is searched for with Enter anyway.
        if rows.len() < ROWS && words.to_lowercase() != typed {
            rows.push(Row { kind: Kind::Search, text: words.clone(), url: String::new() });
        }
    }
    rows
}

/// Whether the engine may see this. Nothing that looks like an address, a
/// file, a number of a computer, a mail address or a password leaves here.
/// `address` tells whether the address bar would open it.
pub fn may_ask(text: &str, address: bool) -> bool {
    let text = text.trim();
    let length = text.chars().count();
    !address && (2..=80).contains(&length)
        && !text.contains(['@', '\\', '/'])
        && !text.starts_with(['~', '.'])
        && text.chars().any(char::is_alphabetic)
        && !text.split_whitespace().any(secret)
        // The beginning of an address: a dot or colon inside the only word.
        && (text.contains(char::is_whitespace) || !text.contains(['.', ':']))
}

fn secret(word: &str) -> bool {
    let has = |class: fn(char) -> bool| word.chars().any(class) as u32;
    let letters = (has(char::is_lowercase), has(char::is_uppercase));
    let kinds = letters.0 + letters.1 + has(char::is_numeric)
        + has(|c| !c.is_alphanumeric() && !matches!(c, '-' | '\'' | '’' | '.' | ',' | '"' | '?' | '!' | ':' | '(' | ')'));
    let length = word.chars().count();
    // Long numbers are cards, accounts and phones.
    length > 30 || length >= 6 && kinds >= 3
        || word.chars().filter(|c| c.is_ascii_digit()).count() >= 7
}
