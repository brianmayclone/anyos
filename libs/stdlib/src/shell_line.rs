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

/// Marks the next character as quoted: no variable, `~`, `*`, `?` or `[`.
/// Only used between [`split_marked`] and [`unmark`].
pub(crate) const LITERAL: char = '\u{1}';

/// Tokenize a shell command line respecting POSIX quoting rules.
///
/// - Single quotes `'...'`: literal content, no escaping.
/// - Double quotes `"..."`: supports `\"` and `\\` inside.
/// - Backslash outside quotes: escapes the next character.
/// - Whitespace separates tokens.
pub fn tokenize(input: &str) -> Vec<String> {
    split(input, false)
}

/// Like [`tokenize`], but quoted characters that an expansion would replace
/// have a [`LITERAL`] in front. Double quotes still allow `$` and `` ` ``.
pub(crate) fn split_marked(input: &str) -> Vec<String> {
    split(input, true)
}

/// Remove the marks after all expansions.
pub(crate) fn unmark(token: &str) -> String {
    token.chars().filter(|&c| c != LITERAL).collect()
}

fn split(input: &str, mark: bool) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut chars = input.chars().filter(|&c| !mark || c != LITERAL).peekable();
    let mut token = String::new();
    let mut quote = None;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        // A command to insert is one piece with its spaces and quotes.
        if mark && quote != Some('\'') && (c == '`' || (c == '$' && next == Some('('))) {
            token.push(c);
            let backquote = c == '`';
            let mut depth = 0;
            for c in chars.by_ref() {
                token.push(c);
                match c {
                    '`' if backquote => break,
                    '(' if !backquote => depth += 1,
                    ')' if !backquote => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        let (c, special) = match quote {
            None if c == ' ' || c == '\t' => {
                if !token.is_empty() {
                    tokens.push(core::mem::take(&mut token));
                }
                continue;
            }
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                continue;
            }
            Some(q) if c == q => {
                quote = None;
                continue;
            }
            // A backslash at the end of the line stands for itself.
            None if c == '\\' && next.is_some() => (chars.next().unwrap_or(c), "$`~*?["),
            None => (c, ""),
            Some('"') if c == '\\' && next.is_some_and(|n| n == '"' || n == '\\' || (mark && (n == '$' || n == '`'))) => {
                (chars.next().unwrap_or(c), "$`~*?[")
            }
            Some('"') => (c, "~*?["),
            Some(_) => (c, "$`~*?["),
        };
        if mark && special.contains(c) {
            token.push(LITERAL);
        }
        token.push(c);
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    tokens
}

/// Per byte: whether it is outside of quotes and inserted commands and not
/// after a backslash. Only there an operator or a space has its meaning.
pub fn unquoted(line: &str) -> Vec<bool> {
    let bytes = line.as_bytes();
    let mut plain = alloc::vec![false; bytes.len()];
    let (mut quote, mut i) = (0u8, 0);
    while i < bytes.len() {
        let c = bytes[i];
        if quote != b'\'' {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if let Some(end) = inserted_command_end(bytes, i) {
                i = end;
                continue;
            }
        }
        if quote == 0 && (c == b'"' || c == b'\'') {
            quote = c;
        } else if c == quote {
            quote = 0;
        } else {
            plain[i] = quote == 0;
        }
        i += 1;
    }
    plain
}

/// The end of `$(command)` or `` `command` `` that begins at `at`.
fn inserted_command_end(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes[at] == b'`' {
        return bytes[at + 1..].iter().position(|&c| c == b'`').map(|len| at + len + 2);
    }
    if bytes[at] != b'$' || bytes.get(at + 1) != Some(&b'(') {
        return None;
    }
    let mut depth = 0;
    for (i, c) in bytes.iter().enumerate().skip(at + 1) {
        match c {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(i + 1);
        }
    }
    None
}

/// What decides whether a command of a line runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicalOp {
    /// The first command.
    None,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `;`
    Semicolon,
}

/// Split a command line on `&&`, `||` and `;`. None if there is no operator.
pub fn split_logical_operators(line: &str) -> Option<Vec<(LogicalOp, String)>> {
    let bytes = line.as_bytes();
    let plain = unquoted(line);
    let mut result: Vec<(LogicalOp, String)> = Vec::new();
    let (mut op, mut start, mut i) = (LogicalOp::None, 0, 0);
    while i < bytes.len() {
        let double = bytes.get(i + 1) == Some(&bytes[i]);
        let (next, len) = match bytes[i] {
            _ if !plain[i] => (LogicalOp::None, 1),
            b'&' if double => (LogicalOp::And, 2),
            b'|' if double => (LogicalOp::Or, 2),
            b';' => (LogicalOp::Semicolon, 1),
            _ => (LogicalOp::None, 1),
        };
        if next != LogicalOp::None {
            result.push((op, String::from(line[start..i].trim())));
            op = next;
            start = i + len;
        }
        i += len;
    }
    if op == LogicalOp::None {
        return None;
    }
    let tail = line[start..].trim();
    if !tail.is_empty() {
        result.push((op, String::from(tail)));
    }
    Some(result)
}

/// Split on unquoted `|` characters.
pub fn split_pipe_segments(line: &str) -> Vec<&str> {
    let plain = unquoted(line);
    let mut segments = Vec::new();
    let mut start = 0;
    for (i, _) in line.match_indices('|').filter(|&(i, _)| plain[i]) {
        segments.push(&line[start..i]);
        start = i + 1;
    }
    segments.push(&line[start..]);
    segments
}

fn find_unquoted(line: &str, pattern: &str) -> Option<usize> {
    let plain = unquoted(line);
    line.match_indices(pattern).map(|(pos, _)| pos).find(|&pos| plain[pos])
}

/// Split "file rest". The name of the file can have quotes.
fn split_target(text: &str) -> (String, &str) {
    let plain = unquoted(text);
    let end = text
        .char_indices()
        .find(|&(i, c)| c.is_whitespace() && plain[i])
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
    fn quoted_characters_are_marked() {
        let marked = |line: &str| split_marked(line).join("|").replace(LITERAL, "^");
        assert_eq!(marked("a '$x' \"$x\" $x \\$x"), "a|^$x|$x|$x|^$x");
        assert_eq!(marked("-name '*.rs' \"*.rs\" *.rs \\*.rs"), "-name|^*.rs|^*.rs|*.rs|^*.rs");
        assert_eq!(marked("'~/a' ~/a \"\\$x \\n\" 'a'*"), "^~/a|~/a|^$x \\n|a*");
        assert_eq!(marked("\"it's\" 'say \"$x\"' `a` '`a`'"), "it's|say \"^$x\"|`a`|^`a^`");
        assert_eq!(marked("a $(echo 'b c' (d) e) \"$(f g)\" `h i`j '$(k l)'"), "a|$(echo 'b c' (d) e)|$(f g)|`h i`j|^$(k l)");
        assert_eq!(split_marked("'$ä' ü\\*").iter().map(|t| unmark(t)).collect::<Vec<_>>(), ["$ä", "ü*"]);
        assert_eq!(tokenize("'$a' \"\\$b\" end\\"), ["$a", "\\$b", "end\\"]);
    }

    #[test]
    fn operators_split_only_outside_of_quotes_and_inserted_commands() {
        use LogicalOp::*;
        let split = |line| split_logical_operators(line).unwrap_or_default();
        let list = |items: &[(LogicalOp, &str)]| items.iter().map(|&(op, s)| (op, s.into())).collect::<Vec<(_, String)>>();
        assert_eq!(split("a && b || ü; d;"), list(&[(None, "a"), (And, "b"), (Or, "ü"), (Semicolon, "d")]));
        assert_eq!(split("x '&& ;' \"||\" \\; $(a; b || c) `d; e` | f & g"), []);
        assert_eq!(split("x=$(a; (b); c); d"), list(&[(None, "x=$(a; (b); c)"), (Semicolon, "d")]));
        assert_eq!(split("echo $(a; b"), list(&[(None, "echo $(a"), (Semicolon, "b")]));
        assert_eq!(split_pipe_segments("a '|' \"$(b | c)\" | d \\| e|"), ["a '|' \"$(b | c)\" ", " d \\| e", ""]);
        assert!(parse_redirects("echo $(ls > a) `ls 2> b`", "/").1.is_none());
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
