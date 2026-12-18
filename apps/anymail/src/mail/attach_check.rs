// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Forgotten-attachment check: does the text the user wrote mention an
//! attachment ("anbei die Zahlen", "please find attached", "ci-joint")?
//!
//! Only the user's own text counts: quoted lines (`> `), the signature
//! (after the `-- ` separator) and the quoted/forwarded original below an
//! attribution line are ignored, so a reply to a mail that had an
//! attachment does not trigger the warning.

use alloc::string::String;

/// A keyword and whether it must also end at a word boundary.
/// All keywords start at a word boundary; `false` allows suffixes
/// ("anhang" also matches "Anhangs", "attach" matches "attachment").
const KEYWORDS: &[(&str, bool)] = &[
    // German
    ("anbei", true),
    ("anhang", false),
    ("anhänge", false),
    ("angehängt", false),
    ("anhängend", false),
    ("hänge ich", false),
    ("beigefügt", false),
    ("beiliegend", false),
    ("beigelegt", false),
    ("in der anlage", true),
    ("als anlage", true),
    ("in anlage", true),
    // English
    ("attach", false),
    ("enclosed", true),
    ("i enclose", true),
    // French
    ("ci-joint", false),
    ("pièce jointe", false),
    ("pièces jointes", false),
];

/// Return the first attachment keyword found in the user's own text of
/// `subject` / `body`, or `None` when nothing refers to an attachment.
pub fn mentioned_attachment(subject: &str, body: &str) -> Option<&'static str> {
    if let Some(k) = find_keyword(subject) {
        return Some(k);
    }
    for line in own_lines(body) {
        if let Some(k) = find_keyword(line) {
            return Some(k);
        }
    }
    None
}

/// Lines written by the user: stops at the signature or the start of a
/// quoted/forwarded original, skips quoted lines.
fn own_lines(body: &str) -> impl Iterator<Item = &str> {
    body.split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .take_while(|l| !starts_original(l))
        .filter(|l| !l.trim_start().starts_with('>'))
}

fn starts_original(line: &str) -> bool {
    if line == "-- " || line == "--" {
        return true;
    }
    let t = line.trim();
    let lower = t.to_lowercase();
    if lower.starts_with("---") && (lower.contains("forward") || lower.contains("original") || lower.contains("weitergeleitet") || lower.contains("ursprüngliche")) {
        return true;
    }
    // Attribution lines: "On <date>, <name> wrote:" / "Am <date> schrieb <name>:"
    (lower.starts_with("on ") && lower.ends_with("wrote:"))
        || (lower.starts_with("am ") && lower.contains(" schrieb ") && lower.ends_with(':'))
        || (lower.starts_with("le ") && lower.ends_with("a écrit :"))
}

fn find_keyword(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        return None;
    }
    let lower: String = text.to_lowercase();
    for &(kw, whole) in KEYWORDS {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(kw) {
            let start = from + pos;
            let end = start + kw.len();
            let left_ok = lower[..start].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
            let right_ok = !whole || lower[end..].chars().next().map_or(true, |c| !c.is_alphanumeric());
            if left_ok && right_ok {
                return Some(kw);
            }
            from = end;
        }
    }
    None
}
