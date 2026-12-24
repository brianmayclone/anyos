//! Patterns with `*`, `?` and `[...]`.

use crate::shell_line::{unmark, LITERAL};
use crate::{format, fs, String, Vec};

pub fn has_glob_chars(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if (b[i] == b'\\' || b[i] == LITERAL as u8) && i + 1 < b.len() {
            i += 2;
        } else if b[i] == b'*' || b[i] == b'?' || b[i] == b'[' {
            return true;
        } else {
            i += 1;
        }
    }
    false
}

pub fn glob_match(name: &str, pattern: &str) -> bool {
    let pat = pattern.as_bytes();
    let nam = name.as_bytes();
    let mut pi = 0;
    let mut ni = 0;
    let mut star_pi = usize::MAX;
    let mut star_ni: usize = 0;
    while ni < nam.len() {
        if pi < pat.len() && pat[pi] == b'*' {
            star_pi = pi;
            star_ni = ni;
            pi += 1;
        } else if pi < pat.len() && pat[pi] == b'?' {
            pi += 1;
            ni += 1;
        } else if pi < pat.len() && pat[pi] == b'[' {
            pi += 1;
            let negate = pi < pat.len() && (pat[pi] == b'!' || pat[pi] == b'^');
            if negate {
                pi += 1;
            }
            let mut matched = false;
            let ch = nam[ni];
            while pi < pat.len() && pat[pi] != b']' {
                if pi + 2 < pat.len() && pat[pi + 1] == b'-' {
                    if ch >= pat[pi] && ch <= pat[pi + 2] {
                        matched = true;
                    }
                    pi += 3;
                } else {
                    if ch == pat[pi] {
                        matched = true;
                    }
                    pi += 1;
                }
            }
            if pi < pat.len() {
                pi += 1;
            }
            if matched == negate {
                if star_pi != usize::MAX {
                    pi = star_pi + 1;
                    star_ni += 1;
                    ni = star_ni;
                } else {
                    return false;
                }
            } else {
                ni += 1;
            }
        } else if pi + 1 < pat.len() && pat[pi] == LITERAL as u8 && pat[pi + 1] == nam[ni] {
            pi += 2;
            ni += 1;
        } else if pi < pat.len() && pat[pi] == nam[ni] {
            pi += 1;
            ni += 1;
        } else if star_pi != usize::MAX {
            pi = star_pi + 1;
            star_ni += 1;
            ni = star_ni;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

fn expand_glob_token(token: &str, cwd: &str) -> Vec<String> {
    let (dir_to_read, pattern, user_prefix) = if let Some(pos) = token.rfind('/') {
        let dir_part = unmark(&token[..=pos]);
        let pat_part = &token[pos + 1..];
        let full_dir = if dir_part.starts_with('/') {
            dir_part.clone()
        } else if cwd == "/" {
            format!("/{}", dir_part)
        } else {
            format!("{}/{}", cwd, dir_part)
        };
        (full_dir, pat_part, dir_part)
    } else {
        (String::from(cwd), token, String::new())
    };
    if pattern.is_empty() {
        return Vec::new();
    }

    let mut matches: Vec<String> = Vec::new();
    let dir = match fs::read_dir(&dir_to_read) {
        Ok(dir) => dir,
        Err(_) => return matches,
    };
    for entry in dir {
        let name = entry.name.as_str();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        if !pattern.starts_with('.') && name.starts_with('.') {
            continue;
        }
        if glob_match(name, pattern) {
            if user_prefix.is_empty() && name.starts_with('-') {
                // A file must not become an option of the command.
                matches.push(format!("./{}", name));
            } else if user_prefix.is_empty() {
                matches.push(String::from(name));
            } else {
                matches.push(format!("{}{}", user_prefix, name));
            }
        }
    }
    matches.sort_unstable();
    matches
}

pub(super) fn expand_globs_vec(tokens: Vec<String>, cwd: &str) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for tok in tokens {
        if has_glob_chars(&tok) {
            let expanded = expand_glob_token(&tok, cwd);
            if expanded.is_empty() {
                result.push(tok);
            } else {
                result.extend(expanded);
            }
        } else {
            result.push(tok);
        }
    }
    result
}
