//! The two values that a failed test compared.
use alloc::string::String;

#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    pub left: String,
    pub right: String,
    /// The left one is what the test expected. Else only the sides are known.
    pub expected: bool,
}

/// Longer values are written over several lines.
const LONG: usize = 60;

/// Reads them from what the test said.
pub fn find(message: &str) -> Option<Values> {
    // Of several, the last one ended the test.
    rust(message).or_else(|| google(message)).or_else(|| named(message))
}

/// "  left: 1" and " right: 2", as `assert_eq!` tells them.
fn rust(message: &str) -> Option<Values> {
    let start = message.rfind("\n  left: ")? + 9;
    let (left, right) = message[start..].split_once("\n right: ")?;
    Some(Values { left: plain(left), right: plain(right), expected: false })
}

/// "Expected equality of these values:", then both, each with "Which is:" if it was an expression.
fn google(message: &str) -> Option<Values> {
    let (_, rest) = message.rsplit_once("Expected equality of these values:\n")?;
    let mut values: [Option<&str>; 2] = [None, None];
    let mut at = 0;
    for line in rest.lines() {
        if let Some(value) = line.strip_prefix("    Which is: ") {
            *values.get_mut(at.max(1) - 1)? = Some(value);
        } else if let Some(value) = line.strip_prefix("  ").filter(|v| at < 2 && !v.starts_with(' ')) {
            values[at] = Some(value);
            at += 1;
        } else {
            break;
        }
    }
    Some(Values { left: plain(values[0]?), right: plain(values[1]?), expected: false })
}

/// "expected: 1" and "actual  : 2" on lines of their own.
fn named(message: &str) -> Option<Values> {
    let value = |name: &str| {
        message.lines().rev().find_map(|line| {
            let rest = line.trim_start().strip_prefix(name)?.trim_start();
            rest.strip_prefix(':').map(|v| plain(v.trim()))
        })
    };
    let left = value("expected").or_else(|| value("Expected"))?;
    let right = value("actual").or_else(|| value("Actual")).or_else(|| value("Received"))?;
    Some(Values { left, right, expected: true })
}

/// A text as it is, other long values with one part on each line.
fn plain(value: &str) -> String {
    let value = value.trim_end();
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
    match inner.and_then(text) {
        Some(text) => text,
        None if value.len() > LONG && !value.contains('\n') => spread(value),
        None => value.into(),
    }
}

/// The text between quotes. None if it is not a single one.
fn text(inner: &str) -> Option<String> {
    let mut out = String::new();
    let mut signs = inner.chars();
    while let Some(sign) = signs.next() {
        match sign {
            '"' => return None,
            '\\' => match signs.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                same @ ('"' | '\\' | '\'') => out.push(same),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            },
            _ => out.push(sign),
        }
    }
    Some(out)
}

fn spread(value: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut signs = value.chars().peekable();
    let line = |out: &mut String, depth: usize| {
        out.truncate(out.trim_end_matches(' ').len());
        out.push('\n');
        (0..depth).for_each(|_| out.push_str("    "));
    };
    while let Some(sign) = signs.next() {
        if quoted {
            out.push(sign);
            match sign {
                '\\' => out.extend(signs.next()),
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match sign {
            '"' => {
                quoted = true;
                out.push(sign);
            }
            '{' | '[' | '(' => {
                out.push(sign);
                while signs.next_if_eq(&' ').is_some() {}
                match signs.next_if(|s| matches!(s, '}' | ']' | ')')) {
                    Some(end) => out.push(end),
                    None => {
                        depth += 1;
                        line(&mut out, depth);
                    }
                }
            }
            '}' | ']' | ')' => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth);
                out.push(sign);
            }
            ',' if depth > 0 => {
                out.push(sign);
                while signs.next_if_eq(&' ').is_some() {}
                line(&mut out, depth);
            }
            _ => out.push(sign),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(message: &str) -> Option<(String, String, bool)> {
        find(message).map(|v| (v.left, v.right, v.expected))
    }

    fn some(left: &str, right: &str, expected: bool) -> Option<(String, String, bool)> {
        Some((left.into(), right.into(), expected))
    }

    #[test]
    fn values_are_found_in_messages() {
        assert_eq!(found("assertion `left == right` failed: wrong\n  left: 3\n right: 4"), some("3", "4", false));
        assert_eq!(found("assertion `left == right` failed\n  left: \"a\\nb \\\"c\\\"\"\n right: \"\""), some("a\nb \"c\"", "", false));
        assert_eq!(
            found("a.cc:3: Failure\nExpected equality of these values:\n  area(2)\n    Which is: 5\n  4\n\nmore"),
            some("5", "4", false)
        );
        assert_eq!(found("Expected equality of these values:\n  1\n  b\n    Which is: 2"), some("1", "2", false));
        assert_eq!(found("Error: Not equal:\n   expected: 5\n   actual  : 3"), some("5", "3", true));
        assert_eq!(found("expect(received)\n\nExpected: 1\nReceived: 2"), some("1", "2", true));
        for nothing in ["", "x is not true", "expected: 1", "Expected equality of these values:\n  1", "\n  left: 1"] {
            assert_eq!(found(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn long_values_are_spread() {
        let value = r#"Shape { name: "a, {b", points: [(1, 2), (3, 4)], none: [], next: Some(Shape { name: "c" }) }"#;
        let wanted = "Shape {\n    name: \"a, {b\",\n    points: [\n        (\n            1,\n            2\n        ),\n        (\n            3,\n            4\n        )\n    ],\n    none: [],\n    next: Some(\n        Shape {\n            name: \"c\"\n        }\n    )\n}";
        assert_eq!(plain(value), wanted);
        assert_eq!(plain("[1, 2]"), "[1, 2]");
        assert_eq!(plain("\"a\" and \"b\""), "\"a\" and \"b\"");
    }
}
