//! Regular expressions: finds and replaces parts of a text.

use anyos_std::{String, Vec};

pub(crate) fn regex_match(text: &str, pattern: &str) -> bool {
    // Simple regex: supports . * + ? ^ $ [] literal chars
    // For a basic AWK, this covers common cases
    if pattern.is_empty() {
        return true;
    }
    let pat_chars: Vec<char> = pattern.chars().collect();
    let text_chars: Vec<char> = text.chars().collect();

    // If pattern starts with ^, anchor at start
    if pat_chars[0] == '^' {
        return regex_match_at(&text_chars, 0, &pat_chars, 1);
    }

    // Try matching at every position
    for i in 0..=text_chars.len() {
        if regex_match_at(&text_chars, i, &pat_chars, 0) {
            return true;
        }
    }
    false
}

fn regex_match_at(text: &[char], ti: usize, pat: &[char], pi: usize) -> bool {
    if pi >= pat.len() {
        return true; // pattern exhausted = match
    }

    // Handle $ anchor at end
    if pat[pi] == '$' && pi + 1 >= pat.len() {
        return ti >= text.len();
    }

    // Check for quantifiers after current pattern element
    let has_star = pi + 1 < pat.len() && pat[pi + 1] == '*';
    let has_plus = pi + 1 < pat.len() && pat[pi + 1] == '+';
    let has_question = pi + 1 < pat.len() && pat[pi + 1] == '?';

    if has_star {
        // Match zero or more
        let mut t = ti;
        // Try matching zero first, then more
        if regex_match_at(text, t, pat, pi + 2) {
            return true;
        }
        while t < text.len() && char_matches(text[t], pat, pi) {
            t += 1;
            if regex_match_at(text, t, pat, pi + 2) {
                return true;
            }
        }
        return false;
    }

    if has_plus {
        // Match one or more
        let mut t = ti;
        while t < text.len() && char_matches(text[t], pat, pi) {
            t += 1;
            if regex_match_at(text, t, pat, pi + 2) {
                return true;
            }
        }
        return false;
    }

    if has_question {
        // Match zero or one
        if regex_match_at(text, ti, pat, pi + 2) {
            return true;
        }
        if ti < text.len() && char_matches(text[ti], pat, pi) {
            return regex_match_at(text, ti + 1, pat, pi + 2);
        }
        return false;
    }

    // Handle character class [...]
    if pat[pi] == '[' {
        let (matches, end_pi) = match_char_class(text.get(ti).copied(), pat, pi);
        if ti < text.len() && matches {
            return regex_match_at(text, ti + 1, pat, end_pi);
        }
        return false;
    }

    // Handle escape
    if pat[pi] == '\\' && pi + 1 < pat.len() {
        if ti < text.len() && text[ti] == pat[pi + 1] {
            return regex_match_at(text, ti + 1, pat, pi + 2);
        }
        return false;
    }

    // Handle . (any char)
    if pat[pi] == '.' {
        if ti < text.len() {
            return regex_match_at(text, ti + 1, pat, pi + 1);
        }
        return false;
    }

    // Literal match
    if ti < text.len() && text[ti] == pat[pi] {
        return regex_match_at(text, ti + 1, pat, pi + 1);
    }

    false
}

fn char_matches(ch: char, pat: &[char], pi: usize) -> bool {
    if pat[pi] == '.' {
        return true;
    }
    if pat[pi] == '[' {
        let (matches, _) = match_char_class(Some(ch), pat, pi);
        return matches;
    }
    if pat[pi] == '\\' && pi + 1 < pat.len() {
        return ch == pat[pi + 1];
    }
    ch == pat[pi]
}

fn match_char_class(ch: Option<char>, pat: &[char], pi: usize) -> (bool, usize) {
    // pi points to '['
    let ch = match ch {
        Some(c) => c,
        None => return (false, pi + 1),
    };
    let mut i = pi + 1;
    let negate = i < pat.len() && pat[i] == '^';
    if negate {
        i += 1;
    }
    let mut matched = false;
    while i < pat.len() && pat[i] != ']' {
        if i + 2 < pat.len() && pat[i + 1] == '-' {
            // Range a-z
            if ch >= pat[i] && ch <= pat[i + 2] {
                matched = true;
            }
            i += 3;
        } else {
            if ch == pat[i] {
                matched = true;
            }
            i += 1;
        }
    }
    let end = if i < pat.len() { i + 1 } else { i }; // skip ']'
    (if negate { !matched } else { matched }, end)
}

pub(crate) fn regex_sub(text: &str, pattern: &str, replacement: &str, global: bool) -> (String, u32) {
    let text_chars: Vec<char> = text.chars().collect();
    let pat_chars: Vec<char> = pattern.chars().collect();
    let mut result = String::new();
    let mut count = 0u32;
    let mut i = 0;

    while i <= text_chars.len() {
        // Try to match at position i
        let match_len = find_match_length(&text_chars, i, &pat_chars);
        if match_len > 0 {
            result.push_str(replacement);
            count += 1;
            i += match_len;
            if !global {
                // Append rest
                for j in i..text_chars.len() {
                    result.push(text_chars[j]);
                }
                return (result, count);
            }
        } else {
            if i < text_chars.len() {
                result.push(text_chars[i]);
            }
            i += 1;
        }
    }
    (result, count)
}

fn find_match_length(text: &[char], start: usize, pat: &[char]) -> usize {
    // Try to find the shortest match at position start
    if pat.is_empty() {
        return 0;
    }
    for len in 1..=(text.len() - start) {
        if regex_match_at(text, start, pat, 0) {
            // Check if the match ends at start+len
            let sub: String = text[start..start + len].iter().collect();
            if regex_match(&sub, &pat.iter().collect::<String>()) {
                return len;
            }
        }
    }
    if regex_match_at(text, start, pat, 0) {
        return 0; // zero-length match possible with some patterns, skip
    }
    0
}
