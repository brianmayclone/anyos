//! Reads the code of a number format into parts.
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// A letter that is shown as it is
    Letter(char),
    /// `0`, `#` or `?`
    Digit(char),
    Point,
    /// Only counts between digits, elsewhere it divides by 1000
    Comma,
    Percent,
    /// `E+` or `E-`
    Exponent(bool),
    Slash,
    /// `@`
    Text,
    General,
    /// How many letters each
    Year(usize),
    Month(usize),
    Day(usize),
    Hour(usize),
    Minute(usize),
    Second(usize),
    /// `.0`, `.00` or `.000` after seconds
    Parts(usize),
    /// `[h]`, `[m]`, `[s]`: more than a day
    AllHours(usize),
    AllMinutes(usize),
    AllSeconds(usize),
    /// `AM/PM`, or `A/P` if short
    Half(bool),
    /// Fills the rest of the cell with this letter
    Fill(char),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Test {
    Less(f64),
    LessEqual(f64),
    Equal(f64),
    Not(f64),
    Greater(f64),
    GreaterEqual(f64),
}

impl Test {
    /// Whether a number meets the condition.
    pub fn fits(self, number: f64) -> bool {
        match self {
            Test::Less(n) => number < n,
            Test::LessEqual(n) => number <= n,
            Test::Equal(n) => number == n,
            Test::Not(n) => number != n,
            Test::Greater(n) => number > n,
            Test::GreaterEqual(n) => number >= n,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub parts: Vec<Part>,
    pub colour: Option<u32>,
    pub test: Option<Test>,
}

impl Section {
    pub fn is_date(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Part::Year(_) | Part::Month(_) | Part::Day(_) | Part::Hour(_) | Part::Minute(_) | Part::Second(_) | Part::AllHours(_) | Part::AllMinutes(_) | Part::AllSeconds(_) | Part::Half(_)))
    }
}

const LONGEST: usize = 1024;

const COLOURS: &[(&str, u32)] = &[
    ("black", 0x000000), ("blue", 0x0000FF), ("cyan", 0x00FFFF), ("green", 0x00FF00), ("magenta", 0xFF00FF), ("red", 0xFF0000), ("white", 0xFFFFFF), ("yellow", 0xFFFF00),
];

/// Whether a number with this format is a date or a time.
pub fn is_date(code: &str) -> bool {
    parse(code).first().is_some_and(Section::is_date)
}

/// How many digits after the point the first part of a format has.
pub fn decimals(code: &str) -> Option<usize> {
    let sections = parse(code);
    let parts = &sections.first()?.parts;
    if parts.contains(&Part::General) || sections[0].is_date() {
        return None;
    }
    let point = parts.iter().position(|p| *p == Part::Point);
    Some(point.map_or(0, |at| parts[at..].iter().take_while(|p| !matches!(p, Part::Exponent(_))).filter(|p| matches!(p, Part::Digit(_))).count()))
}

/// Formats inside TEXT are written in the language of the user, `TT.MM.JJJJ` or `#.##0,00`.
/// English letters are understood as well.
pub fn from_local(code: &str, locale: &crate::Locale) -> String {
    let (day, year) = match locale.language {
        "de" | "gsw" => ('t', 'j'),
        "fr" => ('j', 'a'),
        "it" => ('g', 'a'),
        "es" => ('d', 'a'),
        "pl" => ('d', 'r'),
        _ => return String::from(code),
    };
    let mut quoted = false;
    let mut bare = code.chars().filter(|c| {
        quoted ^= *c == '"';
        !quoted
    });
    let digits = bare.any(|c| matches!(c, '0' | '#'));
    let mut result = String::new();
    let mut quoted = false;
    let mut letters = code.chars().peekable();
    while let Some(c) = letters.next() {
        quoted ^= c == '"';
        let lower = c.to_ascii_lowercase();
        if c == '\\' {
            result.push(c);
            result.extend(letters.next());
        } else if quoted {
            result.push(c);
        } else if digits && c == locale.decimal {
            result.push('.');
        } else if digits && (c == locale.group || c == ' ' && locale.group == '\u{a0}' && letters.peek().is_some_and(|n| matches!(n, '0' | '#'))) {
            result.push(',');
        } else if lower == day {
            result.push('d');
        } else if lower == year && !letters.peek().is_some_and(|n| matches!(n, '/' | 'M')) {
            result.push('y');
        } else {
            result.push(c);
        }
    }
    result
}

/// The parts of a format, one section for each `;`, at most four.
pub fn parse(code: &str) -> Vec<Section> {
    let code: String = code.chars().take(LONGEST).collect();
    let mut sections = Vec::new();
    let mut section = Section::default();
    let mut rest = code.as_str();
    while let Some(c) = rest.chars().next() {
        let mut length = c.len_utf8();
        let lower = c.to_ascii_lowercase();
        let run = rest.chars().take_while(|n| n.to_ascii_lowercase() == lower).count();
        let starts = |word: &str| rest.get(..word.len()).is_some_and(|r| r.eq_ignore_ascii_case(word));
        match c {
            ';' => {
                finish(&mut section);
                sections.push(core::mem::take(&mut section));
                if sections.len() == 4 {
                    return sections;
                }
            }
            '"' => {
                let end = rest[1..].find('"').map_or(rest.len(), |at| at + 1);
                section.parts.extend(rest[1..end].chars().map(Part::Letter));
                length = (end + 1).min(rest.len());
            }
            '\\' | '_' | '*' => {
                if let Some(next) = rest[1..].chars().next() {
                    section.parts.push(match c {
                        '\\' => Part::Letter(next),
                        '_' => Part::Letter(' '),
                        _ => Part::Fill(next),
                    });
                    length += next.len_utf8();
                }
            }
            '[' => {
                let end = rest.find(']').unwrap_or(rest.len());
                bracket(&rest[1..end], &mut section);
                length = end + 1;
            }
            '0' | '#' | '?' => section.parts.push(Part::Digit(c)),
            '.' => {
                // Parts of seconds
                let zeros = rest[1..].bytes().take_while(|b| *b == b'0').count().min(3);
                let after_seconds = section.parts.iter().rev().find(|p| !matches!(p, Part::Letter(_))).is_some_and(|p| matches!(p, Part::Second(_) | Part::AllSeconds(_)));
                if zeros > 0 && after_seconds {
                    section.parts.push(Part::Parts(zeros));
                    length += zeros;
                } else {
                    section.parts.push(Part::Point);
                }
            }
            ',' => section.parts.push(Part::Comma),
            '%' => section.parts.push(Part::Percent),
            '/' => section.parts.push(Part::Slash),
            '@' => section.parts.push(Part::Text),
            _ if starts("General") => {
                section.parts.push(Part::General);
                length = 7;
            }
            _ if starts("Standard") => {
                section.parts.push(Part::General);
                length = 8;
            }
            _ if starts("AM/PM") => {
                section.parts.push(Part::Half(false));
                length = 5;
            }
            _ if starts("A/P") => {
                section.parts.push(Part::Half(true));
                length = 3;
            }
            _ if starts("E+") || starts("E-") => {
                section.parts.push(Part::Exponent(rest.as_bytes()[1] == b'+'));
                length = 2;
            }
            _ if matches!(lower, 'y' | 'm' | 'd' | 'h' | 's') => {
                section.parts.push(match lower {
                    'y' => Part::Year(run),
                    'm' => Part::Month(run),
                    'd' => Part::Day(run),
                    'h' => Part::Hour(run),
                    _ => Part::Second(run),
                });
                length = run;
            }
            _ => section.parts.push(Part::Letter(c)),
        }
        rest = &rest[length.min(rest.len())..];
    }
    finish(&mut section);
    sections.push(section);
    sections
}

fn bracket(text: &str, section: &mut Section) {
    let lower = text.to_lowercase();
    let all = |letter: char| !lower.is_empty() && lower.chars().all(|c| c == letter);
    if let Some(symbol) = text.strip_prefix('$') {
        // `[$€-407]`: the sign and the language, which is not needed
        section.parts.extend(symbol.split('-').next().unwrap_or("").chars().map(Part::Letter));
    } else if all('h') {
        section.parts.push(Part::AllHours(lower.len()));
    } else if all('m') {
        section.parts.push(Part::AllMinutes(lower.len()));
    } else if all('s') {
        section.parts.push(Part::AllSeconds(lower.len()));
    } else if let Some(colour) = COLOURS.iter().find(|c| c.0 == lower) {
        section.colour = Some(colour.1);
    } else {
        let split = text.find(|c: char| !matches!(c, '<' | '>' | '=')).unwrap_or(text.len());
        if let Ok(number) = text[split..].trim().parse::<f64>() {
            section.test = match &text[..split] {
                "<" => Some(Test::Less(number)),
                "<=" => Some(Test::LessEqual(number)),
                "=" => Some(Test::Equal(number)),
                "<>" => Some(Test::Not(number)),
                ">" => Some(Test::Greater(number)),
                ">=" => Some(Test::GreaterEqual(number)),
                _ => None,
            };
        }
    }
}

/// `m` means minutes after hours or before seconds.
fn finish(section: &mut Section) {
    let parts = &mut section.parts;
    let is_time = |p: &Part| matches!(p, Part::Hour(_) | Part::AllHours(_) | Part::Second(_) | Part::AllSeconds(_));
    let is_date = |p: &Part| matches!(p, Part::Year(_) | Part::Month(_) | Part::Day(_) | Part::Minute(_)) || is_time(p);
    for at in 0..parts.len() {
        if let Part::Month(length @ 1..=2) = parts[at] {
            let before = parts[..at].iter().rev().find(|p| is_date(p));
            let after = parts[at + 1..].iter().find(|p| is_date(p));
            if matches!(before, Some(Part::Hour(_) | Part::AllHours(_))) || matches!(after, Some(Part::Second(_) | Part::AllSeconds(_))) {
                parts[at] = Part::Minute(length);
            }
        }
    }
}
