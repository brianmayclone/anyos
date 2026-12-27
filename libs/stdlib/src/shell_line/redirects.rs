//! `<`, `>`, `>>` and `2>`.

use super::words::unquoted;
use alloc::format;
use alloc::string::String;

/// Output redirect descriptor.
#[derive(Clone)]
pub struct Redirect {
    pub target: String,
    pub append: bool,
    /// `2>`: only the errors go to the file.
    pub errors: bool,
    /// `> file 2>&1`: the errors go to the file too.
    pub both: bool,
    /// The open file after the first output.
    pub(crate) file: Option<alloc::rc::Rc<crate::fs::File>>,
    /// Some output could not be written.
    pub(crate) lost: Option<crate::error::Error>,
}

/// Input redirect descriptor.
#[derive(Clone)]
pub struct InputRedirect {
    pub source: String,
}

fn find_unquoted(line: &str, pattern: &str) -> Option<usize> {
    let plain = unquoted(line);
    line.match_indices(pattern).map(|(pos, _)| pos).find(|&pos| plain[pos])
}

/// Split "file rest". `expand` makes the name of the file out of the word.
fn split_target<'a>(text: &'a str, expand: &dyn Fn(&str) -> String) -> (String, &'a str) {
    let plain = unquoted(text);
    let end = text
        .char_indices()
        .find(|&(i, c)| c.is_whitespace() && plain[i])
        .map_or(text.len(), |(i, _)| i);
    (expand(&text[..end]), text[end..].trim())
}

/// Strip output redirect operators from `line` and return (clean_cmd, redirect).
///
/// Handles: `>`, `>>`, `2>`, `2>>`, `1>`, `1>>`, `2>&1` (merged to stdout).
/// Relative paths are resolved against `cwd`.
pub(crate) fn parse_redirects(line: &str, cwd: &str, expand: &dyn Fn(&str) -> String) -> (String, Option<Redirect>) {
    // Check longer patterns first to avoid partial matches
    let patterns: &[(&str, bool)] = &[
        ("2>>", true),
        ("1>>", true),
        ("2>&1", false), // merge stderr to stdout → /dev/null redirect
        ("2>", false),
        ("1>", false),
        (">>", true),
        (">", false),
    ];

    for &(pattern, is_append) in patterns {
        if let Some(pos) = find_unquoted(line, pattern) {
            let cmd_part = line[..pos].trim();
            let after = line[pos + pattern.len()..].trim_start();

            // 2>&1: errors go where the output goes at this point. In
            // `2>&1 > file` that is still the terminal.
            if pattern == "2>&1" {
                let behind = parse_redirects(cmd_part, cwd, expand).1.is_some_and(|r| !r.errors);
                let line = format!("{} {}", cmd_part, after);
                let (line, mut redirect) = parse_redirects(line.trim_end(), cwd, expand);
                if let Some(redirect) = &mut redirect {
                    redirect.both = behind && !redirect.errors;
                }
                return (line, redirect);
            }

            let (target, rest) = split_target(after, expand);
            if target.is_empty() {
                continue;
            }

            // Anything after "operator target" is part of cmd (shouldn't happen but handle it)
            let abs_target = resolve_redirect_path(&target, cwd);
            let clean = if rest.is_empty() {
                String::from(cmd_part)
            } else {
                format!("{} {}", cmd_part, rest)
            };
            return (
                clean,
                Some(Redirect {
                    target: abs_target,
                    append: is_append,
                    errors: pattern.starts_with('2'),
                    both: false,
                    file: None,
                    lost: None,
                }),
            );
        }
    }
    (String::from(line), None)
}

/// Strip input redirect `< file` from `line`. Returns (clean_cmd, redirect).
pub(crate) fn parse_input_redirect(line: &str, cwd: &str, expand: &dyn Fn(&str) -> String) -> (String, Option<InputRedirect>) {
    let bytes = line.as_bytes();
    let plain = unquoted(line);
    for i in 0..bytes.len() {
        if bytes[i] != b'<' || !plain[i] {
            continue;
        }
        // Skip `<<` (here-doc) and `<(`
        if i + 1 < bytes.len() && (bytes[i + 1] == b'<' || bytes[i + 1] == b'(') {
            continue;
        }
        // Skip `2<` etc.
        if i > 0 && bytes[i - 1] >= b'0' && bytes[i - 1] <= b'9' {
            continue;
        }

        let cmd_part = line[..i].trim();
        let (target, rest) = split_target(line[i + 1..].trim(), expand);
        if target.is_empty() {
            continue;
        }
        let abs = resolve_redirect_path(&target, cwd);
        let clean = if rest.is_empty() {
            String::from(cmd_part)
        } else {
            format!("{} {}", cmd_part, rest)
        };
        return (clean, Some(InputRedirect { source: abs }));
    }
    (String::from(line), None)
}

fn resolve_redirect_path(target: &str, cwd: &str) -> String {
    if target.starts_with('/') {
        String::from(target)
    } else if cwd == "/" {
        format!("/{}", target)
    } else {
        format!("{}/{}", cwd, target)
    }
}

#[cfg(test)]
mod tests {
    use super::super::words::tokenize;
    use super::*;

    fn parse_redirects(line: &str, cwd: &str) -> (String, Option<Redirect>) {
        super::parse_redirects(line, cwd, &|word| tokenize(word).concat())
    }

    fn parse_input_redirect(line: &str, cwd: &str) -> (String, Option<InputRedirect>) {
        super::parse_input_redirect(line, cwd, &|word| tokenize(word).concat())
    }

    #[test]
    fn redirects_ignore_quoted_operators() {
        for line in ["echo \"a < b > c\"", "echo 'a < b > c'", "echo a \\< b \\> c"] {
            assert!(parse_input_redirect(line, "/").1.is_none(), "{line}");
            assert!(parse_redirects(line, "/").1.is_none(), "{line}");
        }
    }

    #[test]
    fn redirects_take_quoted_names() {
        let (line, input) = parse_input_redirect("wc \"<\" < \"my file\" -l", "/tmp");
        assert_eq!(line, "wc \"<\" -l");
        assert_eq!(input.unwrap().source, "/tmp/my file");
        let (line, output) = parse_redirects("echo \"a > b\" >> 'my file'", "/");
        let output = output.unwrap();
        assert_eq!((line.as_str(), output.target.as_str(), output.append), ("echo \"a > b\"", "/my file", true));
        assert!(!output.errors);
        let (line, output) = parse_redirects("make 2> log", "/");
        assert!(line == "make" && output.unwrap().errors);
    }

    #[test]
    fn errors_follow_the_output() {
        for (line, both) in [
            ("make -k > log 2>&1", true),
            ("make -k >> log 2>&1", true),
            ("make -k 2>&1 > log", false),
            ("make -k > log", false),
        ] {
            let (command, output) = parse_redirects(line, "/");
            let output = output.unwrap();
            assert_eq!((command.as_str(), output.target.as_str(), output.both, output.errors), ("make -k", "/log", both, false), "{line}");
        }
        let (line, output) = parse_redirects("make 2>&1 | more", "/");
        assert!(line == "make | more" && output.is_none());
    }
}
