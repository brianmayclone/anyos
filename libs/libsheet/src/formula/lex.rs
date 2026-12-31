//! Splits the text of a formula into words.
use super::{names, File, Grammar, Operator, Wrong};
use crate::{place::Point, value::Error};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Token {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(Error),
    /// A word before `(`
    Function(String),
    Name(String),
    Cell(Point),
    /// `A` or `1` of `A:C` and `1:3`
    Column(Point),
    Row(Point),
    /// `Sheet1!`
    Sheet(String),
    Operator(Operator),
    Percent,
    Open,
    Close,
    ArrayOpen,
    ArrayClose,
    /// `,` or `;` between arguments
    Next,
    /// Inside `{ }`
    NextColumn,
    NextRow,
    Colon,
    Space,
    End,
}

pub(super) struct Lexed {
    pub tokens: Vec<(Token, usize)>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | '$')
}

pub(super) fn lex(text: &str, grammar: Grammar) -> Result<Lexed, Wrong> {
    let mut tokens: Vec<(Token, usize)> = Vec::new();
    let mut at = 0;
    let mut array = false;
    while at < text.len() {
        let rest = &text[at..];
        let first = rest.chars().next().unwrap_or(' ');
        let wrong = Wrong { at };
        let (token, length) = match first {
            ' ' | '\n' | '\r' | '\t' | '\u{a0}' => (Token::Space, first.len_utf8()),
            '"' => quoted(rest, '"').map(|(t, n)| (Token::Text(t), n)).ok_or(wrong)?,
            '(' => (Token::Open, 1),
            ')' => (Token::Close, 1),
            '{' => {
                array = true;
                (Token::ArrayOpen, 1)
            }
            '}' => {
                array = false;
                (Token::ArrayClose, 1)
            }
            '+' => (Token::Operator(Operator::Add), 1),
            '-' => (Token::Operator(Operator::Subtract), 1),
            '*' => (Token::Operator(Operator::Multiply), 1),
            '/' => (Token::Operator(Operator::Divide), 1),
            '^' => (Token::Operator(Operator::Power), 1),
            '&' => (Token::Operator(Operator::Join), 1),
            '=' => (Token::Operator(Operator::Equal), 1),
            '%' => (Token::Percent, 1),
            '<' if rest.starts_with("<>") => (Token::Operator(Operator::Not), 2),
            '<' if rest.starts_with("<=") => (Token::Operator(Operator::LessEqual), 2),
            '<' => (Token::Operator(Operator::Less), 1),
            '>' if rest.starts_with(">=") => (Token::Operator(Operator::GreaterEqual), 2),
            '>' => (Token::Operator(Operator::Greater), 1),
            '~' if grammar.file == File::Ods => (Token::Operator(Operator::Union), 1),
            '!' if grammar.file == File::Ods => (Token::Operator(Operator::Common), 1),
            ':' => (Token::Colon, 1),
            '[' if grammar.file == File::Ods => {
                let end = bracket(rest).ok_or(wrong)?;
                ods_reference(&rest[1..end], at + 1, &mut tokens)?;
                at += end + 1;
                continue;
            }
            '#' => error(rest, grammar).map(|(e, n)| (Token::Error(e), n)).ok_or(wrong)?,
            '\'' => {
                let (name, length) = quoted(rest, '\'').ok_or(wrong)?;
                if !rest[length..].starts_with('!') || name.contains('[') {
                    return Err(wrong);
                }
                (Token::Sheet(name), length + 1)
            }
            // Between the columns of an array: `.` in German, `;` in ODS is an argument
            _ if array && separator_in_array(first, grammar).is_some() => (separator_in_array(first, grammar).unwrap_or(Token::Next), 1),
            _ if first == grammar.separator => (Token::Next, 1),
            _ if first.is_ascii_digit() || first == grammar.decimal => word_or_number(rest, matches!(tokens.last(), Some((Token::Colon, _))), grammar).ok_or(wrong)?,
            _ if is_word(first) => word(rest, grammar).ok_or(wrong)?,
            _ => return Err(wrong),
        };
        tokens.push((token, at));
        at += length;
    }
    tokens.push((Token::End, text.len()));
    Ok(Lexed { tokens })
}

fn separator_in_array(c: char, grammar: Grammar) -> Option<Token> {
    let (column, row) = match (grammar.file, grammar.separator) {
        (File::Ods, _) => (';', '|'),
        (_, ',') => (',', ';'),
        _ => ('.', ';'),
    };
    (c == column).then_some(Token::NextColumn).or((c == row).then_some(Token::NextRow))
}

/// Text between quotes, a double quote stands for one. Returns how long it was.
fn quoted(text: &str, quote: char) -> Option<(String, usize)> {
    let mut found = String::new();
    let mut letters = text.char_indices().skip(1).peekable();
    while let Some((at, c)) = letters.next() {
        if c != quote {
            found.push(c);
        } else if letters.peek().is_some_and(|n| n.1 == quote) {
            found.push(quote);
            letters.next();
        } else {
            return Some((found, at + 1));
        }
    }
    None
}

fn error(text: &str, grammar: Grammar) -> Option<(Error, usize)> {
    names::ERRORS.iter().find_map(|&(error, english, german)| {
        [english, german]
            .into_iter()
            .take(if grammar.words == super::Words::German { 2 } else { 1 })
            .find(|code| text.get(..code.len()).is_some_and(|t| t.to_uppercase() == *code))
            .map(|code| (error, code.len()))
    })
}

/// `second`: after a colon, so it can only be a row.
fn word_or_number(text: &str, second: bool, grammar: Grammar) -> Option<(Token, usize)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    // `1:3`
    if digits > 0 {
        let first = text[digits..].strip_prefix(':').is_some_and(|after| after.starts_with(|c: char| c.is_ascii_digit() || c == '$'));
        if first || second {
            let (row, fixed_row, _) = Point::read_row(text)?;
            return Some((Token::Row(Point { at: crate::At::new(row, 0), fixed_row, fixed_column: false }), digits));
        }
    }
    let mut plain = String::new();
    let mut length = 0;
    let mut letters = text.chars().peekable();
    let mut seen = false;
    while let Some(&c) = letters.peek() {
        if c.is_ascii_digit() {
            plain.push(c);
        } else if c == grammar.decimal && !seen {
            seen = true;
            plain.push('.');
        } else {
            break;
        }
        length += c.len_utf8();
        letters.next();
    }
    if plain == "." {
        return None;
    }
    // An exponent
    if letters.peek().is_some_and(|c| matches!(c, 'e' | 'E')) {
        let after = &text[length + 1..];
        let sign = after.starts_with(['+', '-']) as usize;
        let digits = after[sign..].bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            plain.push('e');
            plain.push_str(&after[..sign + digits]);
            length += 1 + sign + digits;
        }
    }
    let number: f64 = plain.parse().ok()?;
    number.is_finite().then_some((Token::Number(number), length))
}

fn word(text: &str, grammar: Grammar) -> Option<(Token, usize)> {
    let length = text.char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(at, _)| at);
    let word = &text[..length];
    let after = &text[length..];
    if after.starts_with('!') && grammar.file != File::Ods {
        return Some((Token::Sheet(String::from(word)), length + 1));
    }
    if after.starts_with('(') {
        return Some((Token::Function(String::from(word)), length));
    }
    if let Some((point, "")) = Point::read(word) {
        return Some((Token::Cell(point), length));
    }
    let boolean = names::boolean(word, grammar.words);
    if let Some(value) = boolean {
        return Some((Token::Bool(value), length));
    }
    if let Some((column, fixed_column, "")) = Point::read_column(word) {
        return Some((Token::Column(Point { at: crate::At::new(0, column), fixed_column, fixed_row: false }), length));
    }
    if let Some((row, fixed_row, "")) = Point::read_row(word) {
        return Some((Token::Row(Point { at: crate::At::new(row, 0), fixed_row, fixed_column: false }), length));
    }
    // `$` belongs to cells only
    (!word.contains('$')).then(|| (Token::Name(String::from(word)), length))
}

/// The end of `[…]`, quotes inside may hold brackets.
fn bracket(text: &str) -> Option<usize> {
    let mut inside = false;
    text.char_indices().find_map(|(at, c)| {
        inside ^= c == '\'';
        (c == ']' && !inside).then_some(at)
    })
}

/// `.A1`, `$Sheet1.A1:.B2`, `.A:.C`, `.1:.3`
fn ods_reference(text: &str, start: usize, tokens: &mut Vec<(Token, usize)>) -> Result<(), Wrong> {
    let mut rest = text;
    let wrong = Wrong { at: start };
    for part in 0..2 {
        let at = start + text.len() - rest.len();
        if rest.starts_with("#REF!") {
            tokens.push((Token::Error(Error::Ref), at));
            return Ok(());
        }
        let named = rest.strip_prefix('$').unwrap_or(rest);
        let (sheet, after) = if named.starts_with('\'') {
            let (name, length) = quoted(named, '\'').ok_or(wrong)?;
            (name, &named[length..])
        } else {
            let dot = named.find('.').ok_or(wrong)?;
            (String::from(&named[..dot]), &named[dot..])
        };
        let after = after.strip_prefix('.').ok_or(wrong)?;
        if after.starts_with("#REF!") || sheet.contains("#REF!") {
            tokens.push((Token::Error(Error::Ref), at));
            return Ok(());
        }
        if !sheet.is_empty() && part == 0 {
            tokens.push((Token::Sheet(sheet), at));
        }
        rest = if let Some((point, after)) = Point::read(after) {
            tokens.push((Token::Cell(point), at));
            after
        } else if let Some((column, fixed_column, after)) = Point::read_column(after) {
            tokens.push((Token::Column(Point { at: crate::At::new(0, column), fixed_column, fixed_row: false }), at));
            after
        } else if let Some((row, fixed_row, after)) = Point::read_row(after) {
            tokens.push((Token::Row(Point { at: crate::At::new(row, 0), fixed_row, fixed_column: false }), at));
            after
        } else {
            return Err(wrong);
        };
        if rest.is_empty() {
            return Ok(());
        }
        rest = rest.strip_prefix(':').ok_or(wrong)?;
        tokens.push((Token::Colon, at));
    }
    Err(wrong)
}
