use super::names::odf;
use super::{corner, error, is_name_part, is_name_start, number, quoted, Corner, LONGEST};
use alloc::string::String;
use alloc::vec::Vec;

/// Translates a formula without its `=` into the text of `table:formula`.
///
/// `None` for tables with column names, other files and the like. ODF allows to
/// write those as `msoxl:=` with the text of Excel.
pub fn from_excel(formula: &str) -> Option<String> {
    if formula.len() > LONGEST || formula.trim().is_empty() {
        return None;
    }
    let mut out = String::with_capacity(formula.len() + 16);
    out.push_str("of:=");
    // For each open bracket: does it belong to a function?
    let mut open: Vec<bool> = Vec::new();
    let mut array = false;
    // The last thing was an area or could be one, so a space may mean "what both share".
    let mut area = false;
    let mut rest = formula;
    while let Some(letter) = rest.chars().next() {
        let mut length = letter.len_utf8();
        let mut is_area = false;
        match letter {
            '"' => {
                length = quoted(rest, b'"')?;
                out.push_str(&rest[..length]);
            }
            '{' if !array => {
                array = true;
                out.push('{');
            }
            '}' if array => {
                array = false;
                out.push('}');
            }
            ',' if array => out.push(';'),
            ';' if array => out.push('|'),
            ',' => out.push(if open.last() == Some(&true) { ';' } else { '~' }),
            ' ' | '\n' | '\r' | '\t' => {
                let after = rest.trim_start_matches([' ', '\n', '\r', '\t']);
                length = rest.len() - after.len();
                let next = after.chars().next();
                let meets = area && next.is_some_and(|c| is_name_start(c) || c.is_ascii_digit() || matches!(c, '$' | '\'' | '('));
                out.push(if meets { '!' } else { ' ' });
                is_area = area && !meets;
            }
            '#' => {
                let error = error(rest)?;
                length = error.len();
                if error == "#REF!" {
                    out.push_str("[.#REF!]");
                    // `#REF!A1`: the sheet is gone, the cell alone means nothing.
                    length += cells(&rest[length..]).map_or(0, |(_, length)| length);
                } else {
                    out.push_str(error);
                }
            }
            '(' if !array => {
                open.push(false);
                out.push('(');
            }
            ')' if !array => {
                open.pop()?;
                out.push(')');
                is_area = true;
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '<' | '>' | '%' | ':' => out.push(letter),
            '\'' if !array => {
                let name = quoted(rest, b'\'')?;
                let after = rest[name..].strip_prefix('!')?;
                length = name + 1 + on_sheet(&rest[1..name - 1].replace("''", "'"), after, &mut out)?;
                is_area = true;
            }
            '$' | '.' | '0'..='9' => {
                if let Some((cell, end)) = cells(rest).filter(|_| !array) {
                    write(None, cell, &mut out);
                    length = end;
                    is_area = true;
                } else {
                    length = number(rest);
                    if length == 0 || rest[length..].starts_with(is_name_part) {
                        return None;
                    }
                    out.push_str(&rest[..length]);
                }
            }
            _ if is_name_start(letter) => {
                length = rest.find(|c| !is_name_part(c)).unwrap_or(rest.len());
                let name = &rest[..length];
                let after = &rest[length..];
                if array {
                    if !name.eq_ignore_ascii_case("TRUE") && !name.eq_ignore_ascii_case("FALSE") {
                        return None;
                    }
                    out.push_str(&name.to_ascii_uppercase());
                    out.push_str("()");
                } else if after.starts_with('(') {
                    let upper = name.to_ascii_uppercase();
                    let (prefix, name) = odf(&upper);
                    out.push_str(prefix);
                    out.push_str(name);
                    out.push('(');
                    open.push(true);
                    length += 1;
                } else if let Some((sheet, after)) = sheet_name(rest) {
                    length = rest.len() - after.len() + on_sheet(sheet, after, &mut out)?;
                    is_area = true;
                } else if let Some((cell, end)) = cells(rest) {
                    write(None, cell, &mut out);
                    length = end;
                    is_area = true;
                } else if name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE") {
                    out.push_str(&name.to_ascii_uppercase());
                    out.push_str("()");
                } else {
                    out.push_str(name);
                    is_area = true;
                }
            }
            // `[` other files and tables, `@` and `A1#` results that spread
            _ => return None,
        }
        area = is_area;
        rest = &rest[length..];
    }
    (open.is_empty() && !array).then_some(out)
}

/// `Sheet1!` or `Jan:Mar!` without quotes.
fn sheet_name(text: &str) -> Option<(&str, &str)> {
    let end = text.find(|c| !is_name_part(c) && c != ':')?;
    let after = text[end..].strip_prefix('!')?;
    Some((&text[..end], after))
}

/// Writes what follows the `!` and returns its length.
fn on_sheet(sheet: &str, after: &str, out: &mut String) -> Option<usize> {
    // `'[other.xlsx]Sheet'` is another file.
    if sheet.is_empty() || sheet.contains(['[', ']']) {
        return None;
    }
    if after.starts_with("#REF!") {
        out.push_str("[.#REF!]");
        return Some(5);
    }
    // A name that only counts on one sheet has no such form in ODF.
    let (cell, length) = cells(after)?;
    write(Some(sheet), cell, out);
    Some(length)
}

/// One cell, an area, or whole columns or rows, and how long it is.
fn cells(text: &str) -> Option<((&str, Option<&str>), usize)> {
    let whole = |end: usize| !text[end..].starts_with(|c| is_name_part(c) || matches!(c, '$' | '(' | '!' | '#' | '['));
    let (kind, first) = corner(text)?;
    let second = text[first..].strip_prefix(':').and_then(corner).filter(|(other, _)| *other == kind);
    if let Some((_, second)) = second {
        let end = first + 1 + second;
        if whole(end) {
            return Some(((&text[..first], Some(&text[first + 1..end])), end));
        }
    }
    (kind == Corner::Cell && whole(first)).then(|| ((&text[..first], None), first))
}

fn write(sheet: Option<&str>, (first, last): (&str, Option<&str>), out: &mut String) {
    out.push('[');
    let mut end_sheet = None;
    if let Some(sheet) = sheet {
        let (one, other) = sheet.split_once(':').map_or((sheet, None), |(one, other)| (one, Some(other)));
        name(one, out);
        end_sheet = other;
    }
    out.push('.');
    out.push_str(first);
    let last = last.or(end_sheet.map(|_| first));
    if let Some(last) = last {
        out.push(':');
        if let Some(sheet) = end_sheet {
            name(sheet, out);
        }
        out.push('.');
        out.push_str(last);
    }
    out.push(']');
}

fn name(sheet: &str, out: &mut String) {
    out.push('$');
    if sheet.starts_with(is_name_start) && sheet.chars().all(|c| c.is_alphanumeric() || c == '_') {
        out.push_str(sheet);
    } else {
        out.push('\'');
        out.push_str(&sheet.replace('\'', "''"));
        out.push('\'');
    }
}
