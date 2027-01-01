//! Formulas. The file has them as a list of steps for a stack; they become the text of an XLSX file.
use crate::{functions, record::Data, text, Error};
use alloc::{format, string::String, vec::Vec};
use libsheet::{place::{column_name, At}, Error as Wrong};

/// Longer than a formula in Excel can be
const LONGEST: usize = 32_768;
/// Bytes that all formulas of a file together may move
const MOST_WORK: usize = 1 << 30;

/// Where references to other sheets lead.
pub enum Target {
    /// From this sheet to that one, by their numbers in the file
    Own(u16, u16),
    /// Functions of add-ins
    AddIns,
    /// Other files and what was deleted
    Outside,
}

#[derive(Default)]
pub struct Names {
    pub sheets: Vec<String>,
    /// Name and sheet of each name
    pub names: Vec<(String, Option<u16>)>,
    pub books: Vec<Book>,
    /// Number of the book, first and last sheet
    pub links: Vec<(u16, u16, u16)>,
    pub work: usize,
    /// The last formula wanted something from another file.
    pub outside: bool,
}

/// This workbook, another one or the functions of an add-in.
pub struct Book {
    pub kind: Kind,
    pub names: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Own,
    AddIns,
    Outside,
}

/// A name for formulas.
pub fn quoted(sheet: &str) -> String {
    format!("'{}'", sheet.replace('\'', "''"))
}

impl Names {
    fn target(&mut self, link: u16) -> Target {
        let target = self.find(link);
        self.outside |= matches!(target, Target::Outside);
        target
    }

    fn find(&self, link: u16) -> Target {
        let Some((book, first, last)) = self.links.get(usize::from(link)).copied() else { return Target::Outside };
        match self.books.get(usize::from(book)).map(|book| book.kind) {
            Some(Kind::Own) if usize::from(first.max(last)) < self.sheets.len() => Target::Own(first, last),
            Some(Kind::AddIns) => Target::AddIns,
            _ => Target::Outside,
        }
    }

    fn sheet(&mut self, link: u16) -> Option<String> {
        let Target::Own(first, last) = self.target(link) else { return None };
        let name = |at: u16| self.sheets[usize::from(at)].replace('\'', "''");
        Some(if first == last { format!("'{}'!", name(first)) } else { format!("'{}:{}'!", name(first), name(last)) })
    }

    fn name(&self, number: u16) -> Option<String> {
        let (name, sheet) = self.names.get(usize::from(number).checked_sub(1)?)?;
        let sheet = sheet.and_then(|sheet| self.sheets.get(usize::from(sheet)));
        Some(sheet.map_or_else(|| name.clone(), |sheet| format!("{}!{name}", quoted(sheet))))
    }
}

/// The text of an error in a cell or formula.
pub fn error(number: u8) -> Option<Wrong> {
    Some(match number {
        0 => Wrong::Null,
        7 => Wrong::Div0,
        15 => Wrong::Value,
        23 => Wrong::Ref,
        29 => Wrong::Name,
        36 => Wrong::Num,
        42 => Wrong::NotAvailable,
        _ => return None,
    })
}

pub fn number(value: f64) -> String {
    let size = value.abs();
    if size != 0.0 && !(1e-9..1e15).contains(&size) { format!("{value:E}") } else { format!("{value}") }
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// One cell. In shared formulas and conditions the relative parts are distances from `base`.
fn point(row: u16, column: u16, distance: Option<At>) -> String {
    let (free_column, free_row) = (column & 0x4000 != 0, column & 0x8000 != 0);
    let (mut row, mut column) = (u32::from(row), u32::from(column & 0xFF));
    if let Some(base) = distance {
        if free_row {
            row = (row + base.row) & 0xFFFF;
        }
        if free_column {
            column = (column + base.column) & 0xFF;
        }
    }
    let sign = |free: bool| if free { "" } else { "$" };
    format!("{}{}{}{}", sign(free_column), column_name(column), sign(free_row), row + 1)
}

fn area(data: &mut Data, distance: Option<At>) -> Result<String, Error> {
    let (first_row, last_row, first, last) = (data.u16()?, data.u16()?, data.u16()?, data.u16()?);
    let sign = |free: u16| if free == 0 { "$" } else { "" };
    // The whole height or width of an old sheet means the whole of a new one as well.
    if first_row == 0 && last_row == 0xFFFF && (distance.is_none() || (first | last) & 0x8000 == 0) {
        let name = |point: u16| {
            let own = u32::from(point & 0xFF);
            let base = distance.filter(|_| point & 0x4000 != 0).map_or(0, |base| base.column);
            format!("{}{}", sign(point & 0x4000), column_name((own + base) & 0xFF))
        };
        return Ok(format!("{}:{}", name(first), name(last)));
    }
    if first & 0xFF == 0 && last & 0xFF == 0xFF && (distance.is_none() || (first | last) & 0x4000 == 0) {
        let name = |row: u16, point: u16| {
            let base = distance.filter(|_| point & 0x8000 != 0).map_or(0, |base| base.row);
            format!("{}{}", sign(point & 0x8000), ((u32::from(row) + base) & 0xFFFF) + 1)
        };
        return Ok(format!("{}:{}", name(first_row, first), name(last_row, last)));
    }
    Ok(format!("{}:{}", point(first_row, first, distance), point(last_row, last, distance)))
}

/// A finished part of the formula.
struct Part {
    text: String,
    /// Areas joined by a comma need brackets inside of a function.
    union: bool,
}

/// The text of a formula. `extra` follows the steps and holds arrays. `None` if it uses
/// something that XLSX files say in another way or not at all.
pub fn text(steps: &[u8], extra: &mut Data, base: At, names: &mut Names) -> Result<Option<String>, Error> {
    names.outside = false;
    match steps_to_text(steps, extra, base, names) {
        // Wrong steps spoil this formula only, the result is still there.
        Err(Error::Damaged) => Ok(None),
        other => other,
    }
}

fn steps_to_text(steps: &[u8], extra: &mut Data, base: At, names: &mut Names) -> Result<Option<String>, Error> {
    let mut data = Data::new(steps);
    let mut stack: Vec<Part> = Vec::new();
    while !data.is_empty() {
        let step = data.u8()?;
        // Three kinds of each: reference, value, array
        let step = if step >= 0x60 { step - 0x40 } else if step >= 0x40 { step - 0x20 } else { step };
        let mut union = false;
        let text = match step {
            0x03..=0x11 => {
                const SIGNS: [&str; 15] = ["+", "-", "*", "/", "^", "&", "<", "<=", "=", ">=", ">", "<>", " ", ",", ":"];
                let (right, mut left) = (stack.pop().ok_or(Error::Damaged)?, stack.pop().ok_or(Error::Damaged)?);
                left.text.push_str(SIGNS[usize::from(step - 3)]);
                left.text.push_str(&right.text);
                union = step == 0x10;
                left.text
            }
            0x12 => format!("+{}", stack.pop().ok_or(Error::Damaged)?.text),
            0x13 => format!("-{}", stack.pop().ok_or(Error::Damaged)?.text),
            0x14 => stack.pop().ok_or(Error::Damaged)?.text + "%",
            0x15 => format!("({})", stack.pop().ok_or(Error::Damaged)?.text),
            0x16 => String::new(),
            0x17 => quote(&text::short(&mut data)?),
            0x19 => {
                let (kind, value) = (data.u8()?, data.u16()?);
                if kind & 0x04 != 0 {
                    data.skip((usize::from(value) + 1) * 2)?;
                }
                if kind & 0x10 == 0 {
                    continue;
                }
                call("SUM", 1, &mut stack)?
            }
            0x1C => match error(data.u8()?) {
                Some(error) => error.code().into(),
                None => return Ok(None),
            },
            0x1D => if data.u8()? != 0 { "TRUE" } else { "FALSE" }.into(),
            0x1E => format!("{}", data.u16()?),
            0x1F => number(data.f64()?),
            0x20 => {
                data.skip(7)?;
                array(extra)?
            }
            0x21 => {
                let Some((name, Some(count))) = functions::find(data.u16()?) else { return Ok(None) };
                call(name, count.into(), &mut stack)?
            }
            0x22 => {
                let (count, function) = (usize::from(data.u8()? & 0x7F), data.u16()?);
                if function == 255 {
                    // The first argument is the name.
                    let place = stack.len().checked_sub(count).filter(|_| count > 0).ok_or(Error::Damaged)?;
                    let name = stack.remove(place).text;
                    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || "._".contains(c)) {
                        return Ok(None);
                    }
                    call(&name, count - 1, &mut stack)?
                } else {
                    let Some((name, _)) = functions::find(function) else { return Ok(None) };
                    call(name, count, &mut stack)?
                }
            }
            0x23 => {
                let number = data.u16()?;
                data.skip(2)?;
                match names.name(number) {
                    Some(name) => name,
                    None => return Ok(None),
                }
            }
            0x24 => point(data.u16()?, data.u16()?, None),
            0x25 => area(&mut data, None)?,
            // What an area is made of follows, the list of its cells is in `extra`.
            0x26 => {
                data.skip(6)?;
                let count = extra.u16()?;
                extra.skip(usize::from(count) * 8)?;
                continue;
            }
            0x27 | 0x28 => {
                data.skip(6)?;
                continue;
            }
            0x29 | 0x2E | 0x2F => {
                data.skip(2)?;
                continue;
            }
            0x2A => {
                data.skip(4)?;
                "#REF!".into()
            }
            0x2B => {
                data.skip(8)?;
                "#REF!".into()
            }
            0x2C => point(data.u16()?, data.u16()?, Some(base)),
            0x2D => area(&mut data, Some(base))?,
            0x39 => {
                let (link, number) = (data.u16()?, data.u16()?);
                data.skip(2)?;
                match names.target(link) {
                    Target::Own(..) => match names.name(number) {
                        Some(name) => name,
                        None => return Ok(None),
                    },
                    Target::AddIns => {
                        let book = names.links.get(usize::from(link)).and_then(|link| names.books.get(usize::from(link.0)));
                        match book.and_then(|book| book.names.get(usize::from(number).checked_sub(1)?)) {
                            Some(name) if !name.is_empty() => name.clone(),
                            _ => return Ok(None),
                        }
                    }
                    Target::Outside => return Ok(None),
                }
            }
            0x3A..=0x3D => {
                let Some(sheet) = names.sheet(data.u16()?) else { return Ok(None) };
                match step {
                    0x3A => sheet + &point(data.u16()?, data.u16()?, None),
                    0x3B => sheet + &area(&mut data, None)?,
                    _ => {
                        data.skip(if step == 0x3C { 4 } else { 8 })?;
                        "#REF!".into()
                    }
                }
            }
            _ => return Ok(None),
        };
        names.work += text.len();
        if names.work > MOST_WORK {
            return Err(Error::TooLarge);
        }
        if text.len() > LONGEST {
            return Ok(None);
        }
        stack.push(Part { text, union });
    }
    let last = stack.pop().map(|part| part.text).filter(|text| !text.is_empty() && stack.is_empty());
    Ok(last)
}

fn call(name: &str, count: usize, stack: &mut Vec<Part>) -> Result<String, Error> {
    let from = stack.len().checked_sub(count).ok_or(Error::Damaged)?;
    let mut text = format!("{name}(");
    for (place, part) in stack.drain(from..).enumerate() {
        if place > 0 {
            text.push(',');
        }
        if part.union {
            text.push('(');
        }
        text.push_str(&part.text);
        if part.union {
            text.push(')');
        }
    }
    text.push(')');
    Ok(text)
}

fn array(extra: &mut Data) -> Result<String, Error> {
    let (columns, rows) = (usize::from(extra.u8()?) + 1, usize::from(extra.u16()?) + 1);
    let mut all = String::from("{");
    for place in 0..columns * rows {
        if place > 0 {
            all.push(if place % columns == 0 { ';' } else { ',' });
        }
        match extra.u8()? {
            0 => {
                extra.skip(8)?;
                all.push_str("\"\"");
            }
            1 => all.push_str(&number(extra.f64()?)),
            2 => all.push_str(&quote(&text::long(extra)?)),
            4 => {
                all.push_str(if extra.u8()? != 0 { "TRUE" } else { "FALSE" });
                extra.skip(7)?;
            }
            16 => {
                all.push_str(error(extra.u8()?).ok_or(Error::Damaged)?.code());
                extra.skip(7)?;
            }
            _ => return Err(Error::Damaged),
        }
        if all.len() > LONGEST {
            return Err(Error::Damaged);
        }
    }
    all.push('}');
    Ok(all)
}
