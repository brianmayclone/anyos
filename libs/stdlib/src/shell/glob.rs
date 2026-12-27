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

/// Files that fit a pattern. Every part of the path can have wildcards.
fn expand_glob_token(token: &str, cwd: &str) -> Vec<String> {
    let mut found = Vec::new();
    collect(String::new(), token, cwd, &mut found);
    found.sort_unstable();
    found
}

/// `before` is a part of the path that exists, as the user wrote it.
fn collect(mut before: String, token: &str, cwd: &str, found: &mut Vec<String>) {
    let mut rest = token;
    // Parts without wildcards need no look into their folder.
    let (pattern, after) = loop {
        let (part, after) = match rest.find('/') {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        if has_glob_chars(part) {
            break (part, after);
        }
        before.push_str(&unmark(part));
        if after.is_empty() {
            if fs::lstat(&absolute(&before, cwd), &mut [0; 7]) != u32::MAX {
                found.push(before);
            }
            return;
        }
        before.push('/');
        rest = &after[1..];
    };
    let Ok(folder) = fs::read_dir(&absolute(&before, cwd)) else { return };
    for entry in folder {
        let name = entry.name.as_str();
        if matches!(name, "" | "." | "..") || (name.starts_with('.') && !pattern.starts_with('.')) || !glob_match(name, pattern) {
            continue;
        }
        // A file must not become an option of the command.
        let option = before.is_empty() && name.starts_with('-');
        let path = format!("{}{}{}", if option { "./" } else { "" }, before, name);
        if after.is_empty() {
            found.push(path);
        } else if is_folder(&absolute(&path, cwd)) {
            // The rest starts with the slash.
            collect(path, after, cwd, found);
        }
    }
}

fn is_folder(path: &str) -> bool {
    let mut data = [0; 7];
    fs::stat(path, &mut data) != u32::MAX && data[0] == 1
}

fn absolute(path: &str, cwd: &str) -> String {
    match path.starts_with('/') {
        true => String::from(path),
        false => format!("{}/{}", cwd.trim_end_matches('/'), path),
    }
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

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::super::expand_args;

    #[test]
    fn wildcards_in_every_part_of_a_path() {
        let root = std::env::temp_dir().join(crate::format!("anyos-glob-{}", std::process::id()));
        for folder in ["a/repo", "b/repo", "c", ".hidden/repo", "x y/repo"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["a/repo/1.txt", "b/repo/2.txt", "b/repo/3.md", "file", "-n"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let cwd = root.to_str().unwrap();
        for (words, names) in [
            ("*/repo", "a/repo|b/repo|x y/repo"),
            ("*/repo/*.txt", "a/repo/1.txt|b/repo/2.txt"),
            ("./?/repo/[23]*", "./b/repo/2.txt|./b/repo/3.md"),
            (".h*/repo", ".hidden/repo"),
            ("[ab]/", "a/|b/"),
            ("f*", "file"),
            ("f*/", "f*/"),
            ("*n", "./-n"),
            ("'x y'/r*", "x y/repo"),
            ("*/none", "*/none"),
            ("'*'/repo", "*/repo"),
        ] {
            assert_eq!(expand_args(words, cwd).join("|"), names, "{words}");
        }
        let full = crate::format!("{cwd}/*/repo/*.md");
        assert_eq!(expand_args(&full, "/"), [crate::format!("{cwd}/b/repo/3.md")]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
