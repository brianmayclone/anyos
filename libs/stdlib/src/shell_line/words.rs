//! Words, quotes and inserted commands of a line.

use alloc::string::String;
use alloc::vec::Vec;

/// Marks the next character as quoted: no variable, `~`, `*`, `?` or `[`.
/// Only used between [`split_marked`] and [`unmark`].
pub(crate) const LITERAL: char = '\u{1}';

/// Stands before `$` or a backquote inside of double quotes: what is inserted
/// there stays one word.
pub(crate) const QUOTED: char = '\u{2}';

/// The word `""`. Unlike an empty variable it stays an argument.
pub(crate) const EMPTY: char = '\u{4}';

fn is_mark(c: char) -> bool {
    matches!(c, LITERAL | QUOTED | EMPTY)
}

/// Tokenize a shell command line respecting POSIX quoting rules.
///
/// - Single quotes `'...'`: literal content, no escaping.
/// - Double quotes `"..."`: supports `\"` and `\\` inside.
/// - Backslash outside quotes: escapes the next character.
/// - Whitespace separates tokens.
pub fn tokenize(input: &str) -> Vec<String> {
    split(input, false)
}

/// The command of a line without its quotes, and everything behind it.
/// `"/Applications/Font Viewer.app" a.ttf` is `/Applications/Font Viewer.app`
/// and `a.ttf`.
pub fn split_command(line: &str) -> (String, &str) {
    let mut quote = None;
    let mut escaped = false;
    let end = line
        .char_indices()
        .find(|&(_, c)| {
            if escaped {
                escaped = false;
                return false;
            }
            match (quote, c) {
                (Some('\''), '\\') => {}
                (_, '\\') => escaped = true,
                (Some(q), _) if q == c => quote = None,
                (None, '"' | '\'') => quote = Some(c),
                (None, ' ' | '\t') => return true,
                _ => {}
            }
            false
        })
        .map_or(line.len(), |(at, _)| at);
    let word = tokenize(&line[..end]).into_iter().next().unwrap_or_default();
    (word, line[end..].trim_start_matches([' ', '\t']))
}

/// Like [`tokenize`], but quoted characters that an expansion would replace
/// have a [`LITERAL`] in front. Double quotes still allow `$` and `` ` ``.
pub(crate) fn split_marked(input: &str) -> Vec<String> {
    split(input, true)
}

/// Remove the marks after all expansions.
pub(crate) fn unmark(token: &str) -> String {
    token.chars().filter(|&c| !is_mark(c)).collect()
}

fn split(input: &str, mark: bool) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut chars = input.chars().filter(|&c| !mark || !is_mark(c)).peekable();
    let mut token = String::new();
    let mut quote = None;
    let mut had_quotes = false;
    let mut end = |token: &mut String, had_quotes: &mut bool| {
        if token.is_empty() && *had_quotes && mark {
            token.push(EMPTY);
        }
        if !token.is_empty() || *had_quotes {
            tokens.push(core::mem::take(token));
        }
        *had_quotes = false;
    };
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if mark && quote == Some('"') && matches!(c, '$' | '`') {
            token.push(QUOTED);
        }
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
                end(&mut token, &mut had_quotes);
                continue;
            }
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                had_quotes = true;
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
    end(&mut token, &mut had_quotes);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_keep_characters() {
        assert_eq!(tokenize("cat 'Größe 1' \"日本\" ä\\ö"), ["cat", "Größe 1", "日本", "äö"]);
    }

    #[test]
    fn quoted_commands() {
        let check = |line: &str, command: &str, rest: &str| assert_eq!(split_command(line), (command.into(), rest));
        check("ls -l  a", "ls", "-l  a");
        check("\"/Applications/Font Viewer.app\" 'a b.ttf'", "/Applications/Font Viewer.app", "'a b.ttf'");
        check("/a/Font\\ Viewer.app  x", "/a/Font Viewer.app", "x");
        check("'it\\' x", "it\\", "x");
        check("", "", "");
        check("\"open end", "open end", "");
        check("Grö'ß e' ä", "Größ e", "ä");
    }

    #[test]
    fn quoted_characters_are_marked() {
        let marked = |line: &str| split_marked(line).join("|").replace(LITERAL, "^").replace(QUOTED, "\"");
        assert_eq!(marked("a '$x' \"$x\" $x \\$x"), "a|^$x|\"$x|$x|^$x");
        assert_eq!(marked("-name '*.rs' \"*.rs\" *.rs \\*.rs"), "-name|^*.rs|^*.rs|*.rs|^*.rs");
        assert_eq!(marked("'~/a' ~/a \"\\$x \\n\" 'a'*"), "^~/a|~/a|^$x \\n|a*");
        assert_eq!(marked("\"it's\" 'say \"$x\"' `a` '`a`'"), "it's|say \"^$x\"|`a`|^`a^`");
        assert_eq!(marked("a $(echo 'b c' (d) e) \"$(f g)\" `h i`j '$(k l)'"), "a|$(echo 'b c' (d) e)|\"$(f g)|`h i`j|^$(k l)");
        assert_eq!(split_marked("'$ä' ü\\*").iter().map(|t| unmark(t)).collect::<Vec<_>>(), ["$ä", "ü*"]);
        assert_eq!(tokenize("a '' \"\" b''"), ["a", "", "", "b"]);
        assert_eq!(marked("a \"\" '' ").replace(EMPTY, "0"), "a|0|0");
        assert_eq!(tokenize("'$a' \"\\$b\" end\\"), ["$a", "\\$b", "end\\"]);
    }
}
