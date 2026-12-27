//! What grep looks for: the patterns of POSIX, basic and extended, with the
//! usual additions of GNU, on top of the regular expressions of `libregex`.
use anyos_std::{format, String, Vec};
use libregex::regexp::Regex;

#[derive(Clone, Copy, PartialEq)]
pub enum Syntax {
    Basic,
    Extended,
    /// The characters as they are
    Fixed,
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub ignore_case: bool,
    pub whole_word: bool,
    pub whole_line: bool,
}

/// Letters, digits and `_` for a set. `\\w` of `Regex` ends with ASCII.
const WORD: &str = "0-9A-Z_a-z\\u00AA\\u00B5\\u00BA\\u00C0-\\u00D6\\u00D8-\\u00F6\\u00F8-\\u02C1\\u0370-\\u1FFF\\u2C00-\\u2DFF\\u3040-\\uD7FF";

pub enum Pattern {
    /// Plain text needs no regular expression.
    Text(Vec<u8>),
    Expression(Regex),
}

impl Pattern {
    pub fn new(pattern: &str, syntax: Syntax, options: Options) -> Result<Self, String> {
        let special = |c: char| "\\[]*.^$".contains(c) || (syntax == Syntax::Extended && "+?(){}|".contains(c));
        let plain = syntax == Syntax::Fixed || !pattern.contains(special);
        if plain && !options.whole_word && !options.whole_line && !options.ignore_case {
            return Ok(Self::Text(Vec::from(pattern.as_bytes())));
        }
        let body = if plain { escaped(pattern) } else { translate(pattern, syntax == Syntax::Extended)? };
        Ok(Self::Expression(compile(&body, options)?))
    }

    pub fn matches(&self, line: &[u8]) -> bool {
        match self {
            Self::Text(text) => text.is_empty() || line.windows(text.len()).any(|part| part == &text[..]),
            Self::Expression(regex) => regex.test(&String::from_utf8_lossy(line), 0),
        }
    }
}

fn compile(body: &str, options: Options) -> Result<Regex, String> {
    let source = match (options.whole_line, options.whole_word) {
        (true, _) => format!("^(?:{body})$"),
        (_, true) => format!("(?<![{WORD}])(?:{body})(?![{WORD}])"),
        _ => String::from(body),
    };
    // `s`: a line has no line feed, but a carriage return is a character.
    Regex::new(&source, if options.ignore_case { "is" } else { "s" })
}

fn literal(out: &mut String, c: char) {
    if "\\^$.*+?()[]{}|/".contains(c) {
        out.push('\\');
    }
    out.push(c);
}

fn escaped(text: &str) -> String {
    let mut out = String::new();
    text.chars().for_each(|c| literal(&mut out, c));
    out
}

/// Turns a POSIX pattern into one for `Regex`.
fn translate(pattern: &str, extended: bool) -> Result<String, String> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    // Where the open groups begin in `out`, and what a repetition would repeat
    let mut groups: Vec<usize> = Vec::new();
    let mut closed = 0;
    let mut atom = 0;
    let mut repeated = false;
    // Nothing before that could be repeated: here `*` is a star.
    let mut start = true;
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        at += 1;
        let here = out.len();
        // An operator is written plainly in extended and with `\` in basic patterns.
        let operator = if c == '\\' {
            let Some(&next) = chars.get(at) else { return Err(String::from("Trailing backslash")) };
            at += 1;
            if "(){}|+?".contains(next) {
                if extended {
                    literal(&mut out, next);
                    (start, atom, repeated) = (false, here, false);
                    continue;
                }
                next
            } else {
                match next {
                    '<' => out.push_str(&format!("(?<![{WORD}])(?=[{WORD}])")),
                    '>' => out.push_str(&format!("(?<=[{WORD}])(?![{WORD}])")),
                    'b' => out.push_str(&format!("(?:(?<![{WORD}])(?=[{WORD}])|(?<=[{WORD}])(?![{WORD}]))")),
                    'B' => out.push_str(&format!("(?:(?<![{WORD}])(?![{WORD}])|(?<=[{WORD}])(?=[{WORD}]))")),
                    'w' => out.push_str(&format!("[{WORD}]")),
                    'W' => out.push_str(&format!("[^{WORD}]")),
                    '1'..='9' if next as usize - '0' as usize > closed => return Err(String::from("Invalid back reference")),
                    's' | 'S' | '1'..='9' => {
                        out.push('\\');
                        out.push(next);
                    }
                    _ => literal(&mut out, next),
                }
                (start, atom, repeated) = (false, here, false);
                continue;
            }
        } else if "(){}|+?".contains(c) {
            if !extended {
                literal(&mut out, c);
                (start, atom, repeated) = (false, here, false);
                continue;
            }
            c
        } else {
            match c {
                '[' => at = bracket(&chars, at, &mut out)?,
                '*' if start => {
                    // After `(`, `|` or `^` there is nothing to repeat.
                    if !extended {
                        out.push_str("\\*");
                    }
                }
                '*' => {
                    repeat(&mut out, atom, &mut repeated, "*");
                    continue;
                }
                '^' if extended || start && !out.ends_with('^') => {
                    out.push('^');
                    start = true;
                    continue;
                }
                '$' if extended || ends(&chars[at..]) => out.push('$'),
                '.' => out.push('.'),
                _ => literal(&mut out, c),
            }
            (start, atom, repeated) = (false, here, false);
            continue;
        };
        match operator {
            '(' => {
                groups.push(here);
                out.push('(');
                start = true;
                continue;
            }
            ')' if !groups.is_empty() => {
                out.push(')');
                atom = groups.pop().unwrap_or(0);
                closed += 1;
                (start, repeated) = (false, false);
                continue;
            }
            ')' if extended => out.push_str("\\)"),
            ')' => return Err(String::from("Unmatched ) or \\)")),
            '|' => {
                out.push('|');
                start = true;
                continue;
            }
            '{' => match interval(&chars, at, extended) {
                Some((text, next)) if !start => {
                    repeat(&mut out, atom, &mut repeated, &text);
                    at = next;
                    continue;
                }
                _ if extended => out.push_str("\\{"),
                _ => return Err(String::from("Invalid content of \\{\\}")),
            },
            '}' => out.push_str("\\}"),
            _ if start => literal(&mut out, operator),
            _ => {
                repeat(&mut out, atom, &mut repeated, if operator == '+' { "+" } else { "?" });
                continue;
            }
        }
        (start, atom, repeated) = (false, here, false);
    }
    if !groups.is_empty() {
        return Err(String::from("Unmatched ( or \\("));
    }
    Ok(out)
}

/// Repeats what begins at `atom`. `a**` and `a+?` repeat a repetition. For
/// `Regex` the second character would mean something else, so a group goes around.
fn repeat(out: &mut String, atom: usize, repeated: &mut bool, how: &str) {
    if *repeated {
        out.insert_str(atom, "(?:");
        out.push(')');
    }
    out.push_str(how);
    *repeated = true;
}

/// Whether `$` is the end of a basic pattern or of a part of it.
fn ends(rest: &[char]) -> bool {
    matches!(rest, [] | ['\\', ')' | '|', ..])
}

/// The numbers in `{2,3}` and the place behind them
fn interval(chars: &[char], from: usize, extended: bool) -> Option<(String, usize)> {
    let mut text = String::from("{");
    let mut at = from;
    while let Some(&c) = chars.get(at).filter(|c| c.is_ascii_digit() || **c == ',') {
        text.push(c);
        at += 1;
    }
    if !extended {
        if chars.get(at) != Some(&'\\') {
            return None;
        }
        at += 1;
    }
    let numbers = &text[1..];
    if chars.get(at) != Some(&'}') || numbers.is_empty() || numbers == "," || numbers.matches(',').count() > 1 {
        return None;
    }
    // `{,3}` starts at zero.
    if numbers.starts_with(',') {
        text.insert(1, '0');
    }
    text.push('}');
    Some((text, at + 1))
}

/// `[…]`, where `\` is a character and classes have names
fn bracket(chars: &[char], from: usize, out: &mut String) -> Result<usize, String> {
    let missing = || String::from("Unmatched [, [^, [:, [., or [=");
    let mut at = from;
    out.push('[');
    if chars.get(at) == Some(&'^') {
        out.push('^');
        at += 1;
    }
    let first = at;
    loop {
        let &c = chars.get(at).ok_or_else(missing)?;
        at += 1;
        match c {
            ']' if at - 1 > first => {
                out.push(']');
                return Ok(at);
            }
            '[' if chars.get(at) == Some(&':') => {
                let length = chars[at + 1..].iter().position(|&c| c == ':').ok_or_else(missing)?;
                let name: String = chars[at + 1..at + 1 + length].iter().collect();
                at += length + 2;
                if chars.get(at) != Some(&']') {
                    return Err(missing());
                }
                at += 1;
                out.push_str(match &name[..] {
                    "alpha" => "a-zA-Z\\u00AA-\\u024F",
                    "digit" => "0-9",
                    "alnum" => "a-zA-Z0-9\\u00AA-\\u024F",
                    "upper" => "A-Z\\u00C0-\\u00DE",
                    "lower" => "a-z\\u00DF-\\u00FF",
                    "space" => "\\s",
                    "blank" => " \\t",
                    "punct" => "!-\\/:-@\\[-`{-~",
                    "print" => " -~\\u00A0-\\uFFFF",
                    "graph" => "!-~\\u00A1-\\uFFFF",
                    "cntrl" => "\\x00-\\x1F\\x7F",
                    "xdigit" => "0-9A-Fa-f",
                    _ => return Err(String::from("Invalid character class name")),
                });
            }
            '\\' | '[' | ']' | '^' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
}
