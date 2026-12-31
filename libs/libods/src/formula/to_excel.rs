use super::names::{arguments, excel, Arguments};
use super::{corner, error, is_name_part, is_name_start, number, quoted, Corner, LONGEST};
use alloc::string::String;
use alloc::vec::Vec;

/// A bracket that is still open.
struct Open {
    /// The name in ODF and where the name begins in the result.
    function: Option<(String, usize)>,
    arguments: usize,
    /// Where the current argument begins in the result.
    start: usize,
    /// The argument joins areas with `~`, which is a comma in Excel and needs brackets.
    joins: bool,
    /// The argument has an operator that would change its meaning inside such brackets.
    operators: bool,
}

impl Open {
    fn new(function: Option<(String, usize)>, start: usize) -> Self {
        Open { function, arguments: 0, start, joins: false, operators: false }
    }

    /// Ends an argument of a function, or the whole formula.
    fn end(&mut self, out: &mut String) -> Option<()> {
        if self.joins {
            if self.operators {
                return None;
            }
            out.insert(self.start, '(');
            out.push(')');
        }
        (self.joins, self.operators) = (false, false);
        Some(())
    }
}

/// Translates the text of `table:formula`. The result has no `=` at the start.
pub fn to_excel(text: &str) -> Option<String> {
    if text.len() > LONGEST {
        return None;
    }
    if let Some(formula) = text.strip_prefix("msoxl:=") {
        return Some(formula.into());
    }
    let formula = ["of:=", "oooc:=", "="].iter().find_map(|prefix| text.strip_prefix(prefix))?;
    // A second `=` asks to calculate it each time the file is opened.
    let mut rest = formula.strip_prefix('=').unwrap_or(formula);
    let mut out = String::with_capacity(rest.len());
    let mut open = Vec::from([Open::new(None, 0)]);
    let mut array = false;
    while let Some(letter) = rest.chars().next() {
        let mut length = letter.len_utf8();
        let top = open.last_mut()?;
        match letter {
            '"' => {
                length = quoted(rest, b'"')?;
                out.push_str(&rest[..length]);
            }
            '[' if !array => length = reference(rest, &mut out)?,
            '#' => {
                let error = error(rest)?;
                length = error.len();
                out.push_str(error);
            }
            '{' if !array => {
                array = true;
                out.push('{');
            }
            '}' if array => {
                array = false;
                out.push('}');
            }
            ';' if array => out.push(','),
            '|' if array => out.push(';'),
            ';' => {
                top.function.as_ref()?;
                top.end(&mut out)?;
                top.arguments += 1;
                out.push(',');
                top.start = out.len();
            }
            '~' if !array => {
                top.joins = true;
                out.push(',');
            }
            '!' if !array => out.push(' '),
            '(' if !array => {
                out.push('(');
                open.push(Open::new(None, out.len()));
            }
            ')' if !array => {
                close(open.pop()?, &mut out)?;
                // The first entry is the formula itself.
                open.last()?;
            }
            ' ' | '\n' | '\r' | '\t' => out.push(' '),
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '<' | '>' | '%' | ':' => {
                top.operators |= letter != ':';
                out.push(letter);
            }
            '0'..='9' | '.' => {
                length = number(rest);
                if length == 0 || rest[length..].starts_with(is_name_part) {
                    return None;
                }
                out.push_str(&rest[..length]);
            }
            _ if is_name_start(letter) => {
                length = rest.find(|c| !is_name_part(c)).unwrap_or(rest.len());
                let name = &rest[..length];
                let after = rest[length..].trim_start();
                if after.starts_with('(') && !array {
                    let odf = name.to_ascii_uppercase();
                    let place = out.len();
                    out.push_str(excel(&odf));
                    out.push('(');
                    open.push(Open::new(Some((odf, place)), out.len()));
                    length = rest.len() - after.len() + 1;
                } else if matches!(corner(name), Some((_, end)) if end == name.len()) && name.ends_with(|c: char| c.is_ascii_digit()) {
                    // A name such as `A1` would be a cell in Excel.
                    return None;
                } else {
                    out.push_str(name);
                }
            }
            _ => return None,
        }
        rest = &rest[length..];
    }
    let mut formula = open.pop()?;
    if !open.is_empty() || array || out.trim().is_empty() {
        return None;
    }
    formula.end(&mut out)?;
    Some(out)
}

fn close(mut open: Open, out: &mut String) -> Option<()> {
    let Some((odf, place)) = open.function.take() else {
        // Brackets that only group: a comma inside them already joins areas.
        out.push(')');
        return (!(open.joins && open.operators)).then_some(());
    };
    open.end(out)?;
    let count = if open.arguments == 0 && out[open.start..].trim().is_empty() { 0 } else { open.arguments + 1 };
    match arguments(&odf, count) {
        Arguments::Same => {}
        Arguments::AddTrue => out.push_str(",TRUE"),
        Arguments::Rename(name) => out.replace_range(place..place + excel(&odf).len(), name),
        Arguments::Unknown => return None,
    }
    out.push(')');
    Some(())
}

/// Writes `[$Sheet.A1:.B2]` as `Sheet!A1:B2` and returns its length with the brackets.
fn reference(text: &str, out: &mut String) -> Option<usize> {
    let mut rest = &text[1..];
    let first = side(&mut rest)?;
    let mut last = None;
    if let Some(after) = rest.strip_prefix(':') {
        rest = after;
        last = Some(side(&mut rest)?);
    }
    let length = text.len() - rest.strip_prefix(']')?.len();
    let (Side::Place(sheet, kind, cell), last) = (first, last) else {
        out.push_str("#REF!");
        return Some(length);
    };
    let (end_sheet, end) = match last {
        None => (None, None),
        Some(Side::Place(sheet, end_kind, end)) if end_kind == kind => (sheet, Some(end)),
        Some(Side::Place(..)) => return None,
        Some(Side::Lost) => {
            out.push_str("#REF!");
            return Some(length);
        }
    };
    if kind != Corner::Cell && end.is_none() {
        return None;
    }
    match (&sheet, &end_sheet) {
        (Some(sheet), Some(end)) if sheet != end => sheets(&[sheet, end], out),
        (Some(sheet), _) => sheets(&[sheet], out),
        (None, None) => {}
        // From this sheet to another one: the name of this sheet is not known here.
        (None, Some(_)) => return None,
    }
    out.push_str(cell);
    // `Jan:Mar!A1` instead of `Jan:Mar!A1:A1`
    let several = matches!((&sheet, &end_sheet), (Some(a), Some(b)) if a != b);
    if let Some(end) = end.filter(|end| !(several && kind == Corner::Cell && *end == cell)) {
        out.push(':');
        out.push_str(end);
    }
    Some(length)
}

enum Side<'a> {
    /// Sheet without quotes, kind and text of the cell
    Place(Option<String>, Corner, &'a str),
    /// The cell or its sheet was deleted
    Lost,
}

fn side<'a>(rest: &mut &'a str) -> Option<Side<'a>> {
    let mut lost = false;
    let mut sheet = None;
    if !rest.starts_with('.') {
        let name = rest.strip_prefix('$').unwrap_or(rest);
        let length = if name.starts_with('\'') {
            let length = quoted(name, b'\'')?;
            sheet = Some(name[1..length - 1].replace("''", "'"));
            length
        } else if name.starts_with("#REF!") {
            lost = true;
            5
        } else {
            let length = name.find(['.', ']', ':', '#', '\'', '[', '"'])?;
            sheet = Some(name[..length].into());
            length
        };
        if sheet.as_ref().is_some_and(String::is_empty) {
            return None;
        }
        *rest = &name[length..];
    }
    // `'file'#$Sheet.A1` ends here: other files are not read.
    let cell = rest.strip_prefix('.')?;
    if let Some(after) = cell.strip_prefix("#REF!") {
        *rest = after;
        return Some(Side::Lost);
    }
    let (kind, length) = corner(cell)?;
    *rest = &cell[length..];
    if !rest.starts_with([':', ']']) {
        return None;
    }
    Some(if lost { Side::Lost } else { Side::Place(sheet, kind, &cell[..length]) })
}

fn sheets(names: &[&str], out: &mut String) {
    let plain = names.iter().all(|name| is_plain(name));
    if !plain {
        out.push('\'');
    }
    for (place, name) in names.iter().enumerate() {
        if place > 0 {
            out.push(':');
        }
        out.push_str(&name.replace('\'', "''"));
    }
    out.push_str(if plain { "!" } else { "'!" });
}

/// A name that Excel understands without quotes. In doubt quotes are never wrong.
fn is_plain(name: &str) -> bool {
    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count();
    let like_a_cell = (1..=3).contains(&letters) && name.len() > letters && name.bytes().skip(letters).all(|b| b.is_ascii_digit());
    let like_r1c1 = name.starts_with(['R', 'r', 'C', 'c']) && (name.len() == 1 || name.bytes().any(|b| b.is_ascii_digit()));
    name.starts_with(is_name_start) && name.chars().all(|c| c.is_alphanumeric() || c == '_') && !like_a_cell && !like_r1c1
}
