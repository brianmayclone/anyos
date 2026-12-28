//! Search patterns for the text of the terminal.


/// Match a single pattern "atom" at the given position.
/// Returns how many bytes were consumed, or None if no match.
fn regex_atom_match(pattern: &[u8], pi: usize, text: &[u8], ti: usize) -> Option<usize> {
    if pi >= pattern.len() {
        return Some(0);
    }
    if ti >= text.len() {
        if pattern[pi] == b'$' {
            return Some(0);
        }
        return None;
    }
    let ch = text[ti];
    match pattern[pi] {
        b'.' => Some(1),
        b'\\' if pi + 1 < pattern.len() => match pattern[pi + 1] {
            b'd' => {
                if ch >= b'0' && ch <= b'9' {
                    Some(1)
                } else {
                    None
                }
            }
            b'w' => {
                if ch.is_ascii_alphanumeric() || ch == b'_' {
                    Some(1)
                } else {
                    None
                }
            }
            b's' => {
                if ch == b' ' || ch == b'\t' {
                    Some(1)
                } else {
                    None
                }
            }
            b'D' => {
                if ch < b'0' || ch > b'9' {
                    Some(1)
                } else {
                    None
                }
            }
            b'W' => {
                if !ch.is_ascii_alphanumeric() && ch != b'_' {
                    Some(1)
                } else {
                    None
                }
            }
            b'S' => {
                if ch != b' ' && ch != b'\t' {
                    Some(1)
                } else {
                    None
                }
            }
            other => {
                if ch == other {
                    Some(1)
                } else {
                    None
                }
            }
        },
        b'[' => {
            // Character class [abc] or [a-z] or [^abc]
            let mut j = pi + 1;
            let negate = j < pattern.len() && pattern[j] == b'^';
            if negate {
                j += 1;
            }
            let mut matched = false;
            while j < pattern.len() && pattern[j] != b']' {
                if j + 2 < pattern.len() && pattern[j + 1] == b'-' {
                    if ch >= pattern[j] && ch <= pattern[j + 2] {
                        matched = true;
                    }
                    j += 3;
                } else {
                    if ch == pattern[j] {
                        matched = true;
                    }
                    j += 1;
                }
            }
            if negate {
                matched = !matched;
            }
            if matched {
                Some(1)
            } else {
                None
            }
        }
        literal => {
            let lc = if literal >= b'A' && literal <= b'Z' {
                literal + 32
            } else {
                literal
            };
            if ch == lc {
                Some(1)
            } else {
                None
            }
        }
    }
}

/// Get the size of a pattern atom (how many bytes it occupies in the pattern).
fn regex_atom_size(pattern: &[u8], pi: usize) -> usize {
    if pi >= pattern.len() {
        return 0;
    }
    match pattern[pi] {
        b'\\' => 2,
        b'[' => {
            let mut j = pi + 1;
            while j < pattern.len() && pattern[j] != b']' {
                j += 1;
            }
            j + 1 - pi
        }
        _ => 1,
    }
}

/// Try to match a simple regex pattern starting at position `start` in `text`.
/// Returns Some(match_length) on success.
pub(crate) fn simple_regex_match(pattern: &str, text: &[u8], start: usize) -> Option<usize> {
    let pat = pattern.as_bytes();
    let mut pi = 0;
    let mut ti = start;

    // Handle ^ anchor
    if pi < pat.len() && pat[pi] == b'^' {
        if start != 0 {
            return None;
        }
        pi += 1;
    }

    while pi < pat.len() {
        if pat[pi] == b'$' {
            if ti == text.len() {
                return Some(ti - start);
            }
            return None;
        }

        let atom_size = regex_atom_size(pat, pi);
        let next_pi = pi + atom_size;

        // Check for quantifier
        if next_pi < pat.len() {
            match pat[next_pi] {
                b'*' => {
                    // 0 or more
                    let mut count = 0;
                    while regex_atom_match(pat, pi, text, ti + count).is_some() {
                        count += 1;
                    }
                    // Try from most to least (greedy)
                    while count > 0 {
                        if let Some(rest) =
                            simple_regex_match_inner(pat, next_pi + 1, text, ti + count)
                        {
                            return Some(ti + count + rest - start);
                        }
                        count -= 1;
                    }
                    // Try with 0 matches
                    if let Some(rest) = simple_regex_match_inner(pat, next_pi + 1, text, ti) {
                        return Some(ti + rest - start);
                    }
                    return None;
                }
                b'+' => {
                    // 1 or more
                    let mut count = 0;
                    while regex_atom_match(pat, pi, text, ti + count).is_some() {
                        count += 1;
                    }
                    if count == 0 {
                        return None;
                    }
                    while count > 0 {
                        if let Some(rest) =
                            simple_regex_match_inner(pat, next_pi + 1, text, ti + count)
                        {
                            return Some(ti + count + rest - start);
                        }
                        count -= 1;
                    }
                    return None;
                }
                b'?' => {
                    // 0 or 1
                    if let Some(_) = regex_atom_match(pat, pi, text, ti) {
                        if let Some(rest) = simple_regex_match_inner(pat, next_pi + 1, text, ti + 1)
                        {
                            return Some(ti + 1 + rest - start);
                        }
                    }
                    if let Some(rest) = simple_regex_match_inner(pat, next_pi + 1, text, ti) {
                        return Some(ti + rest - start);
                    }
                    return None;
                }
                _ => {}
            }
        }

        // No quantifier — must match exactly once
        if let Some(consumed) = regex_atom_match(pat, pi, text, ti) {
            ti += consumed;
            pi = next_pi;
        } else {
            return None;
        }
    }

    Some(ti - start)
}

fn simple_regex_match_inner(pat: &[u8], pi: usize, text: &[u8], ti: usize) -> Option<usize> {
    if pi >= pat.len() {
        return Some(0);
    }
    let remaining = core::str::from_utf8(&pat[pi..]).unwrap_or("");
    simple_regex_match(remaining, text, ti).map(|len| len)
}
