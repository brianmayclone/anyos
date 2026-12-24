//! `&&`, `||`, `;` and `|` between commands.

use super::words::unquoted;
use alloc::string::String;
use alloc::vec::Vec;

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

#[cfg(test)]
mod tests {
    use super::super::redirects::parse_redirects;
    use super::*;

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
        assert!(parse_redirects("echo $(ls > a) `ls 2> b`", "/", &|word| word.into()).1.is_none());
    }
}
