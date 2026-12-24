//! Splitting a command line. Used through `shell`; needs no system calls.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Output redirect descriptor.
#[derive(Clone)]
pub struct Redirect {
    pub target: String,
    pub append: bool,
    /// `2>`: only the errors go to the file.
    pub errors: bool,
    /// The open file after the first output.
    pub(crate) file: Option<alloc::rc::Rc<crate::fs::File>>,
}

/// Input redirect descriptor.
#[derive(Clone)]
pub struct InputRedirect {
    pub source: String,
}

/// Tokenize a shell command line respecting POSIX quoting rules.
///
/// - Single quotes `'...'`: literal content, no escaping.
/// - Double quotes `"..."`: supports `\"` and `\\` inside.
/// - Backslash outside quotes: escapes the next character.
/// - Whitespace separates tokens.
pub fn tokenize(input: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == b' ' || bytes[i] == b'\t' {
            i += 1;
            continue;
        }

        let mut token: Vec<u8> = Vec::new();
        while i < len && bytes[i] != b' ' && bytes[i] != b'\t' {
            if bytes[i] == b'\'' {
                i += 1;
                while i < len && bytes[i] != b'\'' {
                    token.push(bytes[i]);
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            } else if bytes[i] == b'"' {
                i += 1;
                while i < len && bytes[i] != b'"' {
                    if bytes[i] == b'\\' && i + 1 < len {
                        let next = bytes[i + 1];
                        if next == b'"' || next == b'\\' {
                            token.push(next);
                            i += 2;
                            continue;
                        }
                    }
                    token.push(bytes[i]);
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            } else if bytes[i] == b'\\' && i + 1 < len {
                i += 1;
                token.push(bytes[i]);
                i += 1;
            } else {
                token.push(bytes[i]);
                i += 1;
            }
        }
        if !token.is_empty() {
            tokens.push(String::from_utf8_lossy(&token).into_owned());
        }
    }
    tokens
}

/// Whether the character at `pos` is inside quotes or after a backslash.
fn is_quoted(line: &str, pos: usize) -> bool {
    let (mut quote, mut escaped) = (0u8, false);
    for &c in &line.as_bytes()[..pos] {
        if escaped {
            escaped = false;
        } else if c == b'\\' && quote != b'\'' {
            escaped = true;
        } else if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        }
    }
    quote != 0 || escaped
}

fn find_unquoted(line: &str, pattern: &str) -> Option<usize> {
    line.match_indices(pattern).map(|(pos, _)| pos).find(|&pos| !is_quoted(line, pos))
}

/// Split "file rest". The name of the file can have quotes.
fn split_target(text: &str) -> (String, &str) {
    let end = text
        .char_indices()
        .find(|&(i, c)| c.is_whitespace() && !is_quoted(text, i))
        .map_or(text.len(), |(i, _)| i);
    (tokenize(&text[..end]).concat(), text[end..].trim())
}

/// Strip output redirect operators from `line` and return (clean_cmd, redirect).
///
/// Handles: `>`, `>>`, `2>`, `2>>`, `1>`, `1>>`, `2>&1` (merged to stdout).
/// Relative paths are resolved against `cwd`.
pub fn parse_redirects(line: &str, cwd: &str) -> (String, Option<Redirect>) {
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

            // 2>&1: errors already go the same way as the output.
            if pattern == "2>&1" {
                return parse_redirects(format!("{} {}", cmd_part, after).trim_end(), cwd);
            }

            let (target, rest) = split_target(after);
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
                    file: None,
                }),
            );
        }
    }
    (String::from(line), None)
}

/// Strip input redirect `< file` from `line`. Returns (clean_cmd, redirect).
pub fn parse_input_redirect(line: &str, cwd: &str) -> (String, Option<InputRedirect>) {
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] != b'<' || is_quoted(line, i) {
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
        let (target, rest) = split_target(line[i + 1..].trim());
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
    use super::*;

    #[test]
    fn tokens_keep_characters() {
        assert_eq!(tokenize("cat 'Größe 1' \"日本\" ä\\ö"), ["cat", "Größe 1", "日本", "äö"]);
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
}
