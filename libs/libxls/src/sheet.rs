//! One sheet.
use crate::{chart::{self, Reading}, condition::{self, Place}, formula, link, record::{Data, Records}, text, workbook::{lose, Common}, Error};
use alloc::{collections::BTreeMap, string::{String, ToString}, vec::Vec};
use libsheet::{formula::{read_or_keep, Body}, place::{COLUMNS, ROWS}, sheet::{Column, Sheet}, style::Font, Area, At, Error as Wrong, Grammar, SheetId, StyleId, Value, Workbook, workbook::Repeats};
use libxlsx::common::{column_width, paper, parts};

/// 1/20 points in EMU
const TWIP: u32 = 635;

struct Cell {
    at: At,
    steps: Vec<u8>,
    extra: Vec<u8>,
    value: Value,
    style: StyleId,
}

struct Shared {
    steps: Vec<u8>,
    extra: Vec<u8>,
    /// For array formulas
    area: Option<Area>,
}

#[derive(Default)]
struct Later {
    cells: Vec<Cell>,
    /// Formulas of several cells, by their first cell and by the cell before them in the file
    shared: BTreeMap<At, Shared>,
    also: BTreeMap<At, At>,
    /// Texts of comments by the number of their box
    notes: BTreeMap<u16, String>,
    authors: Vec<(At, u16, String)>,
    lost: Vec<&'static str>,
    /// Columns and rows left and above of the split
    frozen: bool,
    fits: bool,
}

pub fn read(book: &mut Workbook, id: SheetId, mut records: Records, common: &mut Common) -> Result<(), Error> {
    let mut later = Later::default();
    let (mut depth, mut object, mut areas, mut order) = (0u32, 0, Vec::new(), 0);
    // The box of the next chart, and the chart that is open. `None` after something wrong in it
    // Every sheet has the same settings for circles of formulas
    let (mut repeats, mut wanted) = (Repeats::default(), false);
    let (mut drawing, mut chart): (&[u8], Option<Reading>) = (&[], None);
    while let Some(mut record) = records.next() {
        let data = &mut record.data;
        match record.kind {
            0x809 => {
                depth += 1;
                if depth == 2 {
                    chart = book.sheet(id).and_then(|sheet| chart::place(drawing, sheet)).map(Reading::new);
                }
            }
            0x0A => {
                depth = depth.saturating_sub(1);
                if depth == 1 {
                    match chart.take().and_then(Reading::finish) {
                        Some((found, more)) => {
                            sheet_mut(book, id)?.charts.push(found);
                            if more {
                                later.lost.push("part");
                            }
                        }
                        None => later.lost.push("chart"),
                    }
                }
                if depth == 0 {
                    break;
                }
            }
            _ if depth == 0 => return Err(Error::Damaged),
            // Charts are inside of the sheet.
            kind if depth > 1 => {
                if let Some(open) = &mut chart {
                    match open.record(kind, data, book, id, common) {
                        Err(Error::Damaged) => chart = None,
                        other => other?,
                    }
                }
            }
            0x0C => repeats.most = data.u16()?.into(),
            0x10 => repeats.change = Some(data.f64()?).filter(|c| c.is_finite() && *c >= 0.0).unwrap_or(repeats.change),
            0x11 => wanted = data.u16()? != 0,
            0xEC => drawing = data.rest(),
            0x5D => object = self::object(data, &mut later)?,
            0x1B6 => {
                data.skip(10)?;
                let count = data.u16()?;
                if count > 0 {
                    data.next_part()?;
                    let wide = data.u8()?;
                    let text = text::letters(data, count.into(), wide)?;
                    later.notes.insert(object, text.replace('\r', ""));
                }
            }
            0x1B0 => {
                data.skip(12)?;
                let count = data.u16()?;
                areas = condition::areas(data, count)?;
            }
            0x1B1 => {
                order += 1;
                let rule = condition::rule(data, &areas, order, &common.styles, &mut Place { book, sheet: id, names: &mut common.names });
                match optional(rule)? {
                    Some(rule) => sheet_mut(book, id)?.rules.push(rule),
                    None => later.lost.push("condition"),
                }
            }
            0x1BE => match optional(condition::validation(data, &mut Place { book, sheet: id, names: &mut common.names }))? {
                Some(rule) => sheet_mut(book, id)?.validations.push(rule),
                None => later.lost.push("validation"),
            },
            kind => {
                if !cells(kind, data, book, id, common, &mut later)? {
                    settings(kind, data, sheet_mut(book, id)?, common, &mut later)?;
                }
            }
        }
    }
    if wanted {
        book.repeats = Some(repeats);
    }
    finish(book, id, common, later)
}

/// Something that is wrong in itself and does not spoil the rest.
fn optional<T>(found: Result<Option<T>, Error>) -> Result<Option<T>, Error> {
    match found {
        Err(Error::Damaged) => Ok(None),
        other => other,
    }
}

fn sheet_mut(book: &mut Workbook, id: SheetId) -> Result<&mut Sheet, Error> {
    book.sheet_mut(id).ok_or(Error::Damaged)
}

/// The number of a box.
fn object(data: &mut Data, later: &mut Later) -> Result<u16, Error> {
    data.skip(4)?;
    let (kind, number) = (data.u16()?, data.u16()?);
    match kind {
        0x19 => {}
        // Its own records follow.
        5 => {}
        // The arrow of a filter or of a list
        0x14 => {}
        _ => later.lost.push("drawing"),
    }
    Ok(number)
}

fn at(data: &mut Data) -> Result<At, Error> {
    let at = At::new(data.u16()?.into(), data.u16()?.into());
    // The old sheets have 256 columns, more would only fill the memory.
    if at.column < 256 { Ok(at) } else { Err(Error::Damaged) }
}

/// Numbers in four bytes.
fn packed(number: u32) -> Value {
    let value = if number & 2 != 0 { f64::from(number as i32 >> 2) } else { f64::from_bits(u64::from(number & !3) << 32) };
    Value::number(if number & 1 != 0 { value / 100.0 } else { value })
}

fn truth_or_error(value: u8, is_error: bool) -> Value {
    if is_error { formula::error(value).map_or(Value::Empty, Value::Error) } else { Value::Bool(value != 0) }
}

/// Whether the record was one of the cells.
fn cells(kind: u16, data: &mut Data, book: &mut Workbook, id: SheetId, common: &mut Common, later: &mut Later) -> Result<bool, Error> {
    let styles = &common.styles;
    match kind {
        0x201 => {
            let at = at(data)?;
            book.load_value(id, at, Value::Empty, styles.id(data.u16()?));
        }
        0xBD | 0xBE => {
            let mut at = at(data)?;
            let size = if kind == 0xBD { 6 } else { 2 };
            while data.left() >= size + 2 && at.column < 256 {
                let style = styles.id(data.u16()?);
                let value = if kind == 0xBD { packed(data.u32()?) } else { Value::Empty };
                book.load_value(id, at, value, style);
                at.column += 1;
            }
        }
        0x203 => {
            let (at, style) = (at(data)?, styles.id(data.u16()?));
            book.load_value(id, at, Value::number(data.f64()?), style);
        }
        0x27E => {
            let (at, style) = (at(data)?, styles.id(data.u16()?));
            book.load_value(id, at, packed(data.u32()?), style);
        }
        0x205 => {
            let (at, style) = (at(data)?, styles.id(data.u16()?));
            let value = truth_or_error(data.u8()?, data.u8()? != 0);
            book.load_value(id, at, value, style);
        }
        0xFD => {
            let (at, look) = (at(data)?, data.u16()?);
            let text = common.texts.get(data.u32()? as usize).ok_or(Error::Damaged)?;
            let style = styles.id(look);
            book.load_value(id, at, Value::Text(text.text.clone()), style);
            if !text.runs.is_empty() {
                common.copies.take(text.runs.len() + 1)?;
                let mut runs: Vec<(u32, Font)> = Vec::new();
                if text.runs[0].0 > 0 {
                    runs.push((0, book.styles.get(style).font.clone()));
                }
                runs.extend(text.runs.iter().map(|(from, font)| (*from, styles.font(*font))));
                sheet_mut(book, id)?.runs.insert(at, runs);
            }
        }
        0x204 | 0xD6 => {
            let (at, style) = (at(data)?, styles.id(data.u16()?));
            let text = text::long(data)?;
            book.load_value(id, at, Value::text(&text), style);
        }
        0x06 => {
            let (at, style) = (at(data)?, styles.id(data.u16()?));
            let stored = data.take(8)?;
            let value = if stored[6..] == [0xFF, 0xFF] {
                match stored[0] {
                    1 | 2 => truth_or_error(stored[2], stored[0] == 2),
                    // The text comes in a record of its own.
                    _ => Value::text(""),
                }
            } else {
                Value::number(Data::new(stored).f64()?)
            };
            data.skip(6)?;
            let size = data.u16()?;
            let steps = data.take(size.into())?.into();
            later.cells.push(Cell { at, steps, extra: data.rest().into(), value, style });
        }
        0x207 => {
            let text = text::long(data)?;
            if let Some(cell) = later.cells.last_mut() {
                cell.value = Value::text(&text);
            }
        }
        0x4BC | 0x221 => {
            let (first, last, left, right) = (data.u16()?, data.u16()?, data.u8()?, data.u8()?);
            let area = Area::new(At::new(first.into(), left.into()), At::new(last.max(first).into(), right.max(left).into()));
            data.skip(if kind == 0x221 { 6 } else { 2 })?;
            let size = data.u16()?;
            let steps = data.take(size.into())?.into();
            later.shared.insert(area.first, Shared { steps, extra: data.rest().into(), area: (kind == 0x221).then_some(area) });
            if let Some(cell) = later.cells.last() {
                later.also.insert(cell.at, area.first);
            }
        }
        0x236 => later.lost.push("data-table"),
        _ => return Ok(false),
    }
    Ok(true)
}

fn settings(kind: u16, data: &mut Data, sheet: &mut Sheet, common: &mut Common, later: &mut Later) -> Result<(), Error> {
    let inches = |data: &mut Data| Ok::<f64, Error>((data.f64()? * 72.0).clamp(0.0, 10_000.0));
    match kind {
        0x208 => {
            let row = u32::from(data.u16()?);
            data.skip(4)?;
            let height = data.u16()?;
            data.skip(4)?;
            let (flags, look) = (data.u16()?, data.u16()?);
            let level = (flags & 7) as u8;
            let (hidden, own_height, has_look) = (flags & 0x20 != 0, flags & 0x40 != 0 && height & 0x8000 == 0, flags & 0x80 != 0);
            if hidden || own_height || has_look || level > 0 {
                let row = sheet.row_mut(row);
                row.hidden = hidden;
                row.level = level;
                row.height = Some(u32::from(height & 0x7FFF) * TWIP).filter(|height| own_height && *height > 0);
                row.style = has_look.then(|| common.styles.id(look & 0xFFF));
            }
        }
        0x7D => {
            let (first, last, width, look, flags) = (data.u16()?, data.u16()?, data.u16()?, data.u16()?, data.u16()?);
            let width = column_width(f64::from(width) / 256.0);
            let style = Some(common.styles.id(look)).filter(|style| style.0 != 0);
            let column = Column { width: Some(width).filter(|width| *width > 0), hidden: flags & 1 != 0 || width == 0, style, level: (flags >> 8 & 7) as u8 };
            sheet.columns.extend((first.min(255)..=last.min(255)).map(|at| (at.into(), column.clone())));
        }
        // Whole letters, and five pixels between the columns. Excel makes it a multiple of eight.
        0x55 => sheet.usual_width = (u32::from(data.u16()?.min(255)) * 7 + 5).next_multiple_of(8) * 9525,
        0x99 => sheet.usual_width = column_width(f64::from(data.u16()?) / 256.0),
        0x225 => {
            data.skip(2)?;
            sheet.usual_height = (u32::from(data.u16()? & 0x7FFF) * TWIP).max(9525);
        }
        0xE5 => {
            let count = data.u16()?;
            sheet.merged.extend(condition::areas(data, count)?.into_iter().filter(|area| area.count() > 1));
        }
        0x23E => {
            let flags = data.u16()?;
            sheet.grid = flags & 2 != 0;
            sheet.right_to_left = flags & 0x40 != 0;
            later.frozen = flags & 8 != 0;
        }
        0x41 if later.frozen => {
            let (columns, rows) = (data.u16()?, data.u16()?);
            sheet.frozen = (rows.into(), columns.into());
        }
        0xA0 => {
            let (part, whole) = (u32::from(data.u16()?), u32::from(data.u16()?).max(1));
            sheet.zoom = (part * 100 / whole).clamp(10, 400) as u16;
        }
        0x1D => {
            data.skip(1)?;
            let at = At::new(data.u16()?.into(), data.u16()?.into());
            if at.row < ROWS && at.column < COLUMNS {
                sheet.selected = Area::cell(at);
            }
        }
        0x12 => sheet.protected = data.u16()? != 0,
        0x862 => {
            data.skip(16)?;
            sheet.tab = common.styles.colour((data.u32()? & 127) as u16);
        }
        0x81 => later.fits = data.u16()? & 0x100 != 0,
        0x26 => sheet.paper.margins[0] = inches(data)?,
        0x28 => sheet.paper.margins[1] = inches(data)?,
        0x27 => sheet.paper.margins[2] = inches(data)?,
        0x29 => sheet.paper.margins[3] = inches(data)?,
        0x2A => sheet.paper.headings = data.u16()? != 0,
        0x2B => sheet.paper.grid = data.u16()? != 0,
        0x14 | 0x15 if !data.is_empty() => {
            let parts = thirds(&text::long(data)?);
            if kind == 0x14 { sheet.paper.header = parts } else { sheet.paper.footer = parts }
        }
        0xA1 => {
            let (size, scale) = (data.u16()?, data.u16()?);
            data.skip(2)?;
            let (across, down, flags) = (data.u16()?, data.u16()?, data.u16()?);
            if flags & 4 == 0 {
                sheet.paper.size = paper(size.into()).unwrap_or(sheet.paper.size);
                sheet.paper.landscape = flags & 2 == 0;
                sheet.paper.scale = if scale == 0 { 100 } else { scale.clamp(10, 400) };
            }
            sheet.paper.fit = later.fits.then_some((across, down));
        }
        0x1B8 => {
            let area = condition::areas(data, 1)?;
            match (optional(link::read(data))?, area.first()) {
                (Some(link), Some(area)) if area.count() <= 10_000 => {
                    common.copies.take(area.count() as usize * (2 + link.len() / 50))?;
                    for row in area.first.row..=area.last.row {
                        sheet.links.extend((area.first.column..=area.last.column).map(|column| (At::new(row, column), link.clone())));
                    }
                }
                _ => later.lost.push("part"),
            }
        }
        0x1C => {
            let at = at(data)?;
            data.skip(2)?;
            let number = data.u16()?;
            later.authors.push((at, number, text::long(data)?));
        }
        // Only some rows are shown. They stay hidden, but by what is not taken over.
        0x9E => later.lost.push("filter"),
        0xB0 => later.lost.push("pivotTable"),
        // Conditions of newer versions, and the picture behind the cells
        0x87A => later.lost.push("condition"),
        0xE9 => later.lost.push("drawing"),
        _ => {}
    }
    Ok(())
}

/// Left, middle and right of a line on each page.
fn thirds(text: &str) -> [String; 3] {
    let mut parts: [String; 3] = Default::default();
    let (mut place, mut letters) = (1, text.chars().peekable());
    while let Some(letter) = letters.next() {
        if letter == '&' {
            let next = letters.peek().copied();
            if let Some(found) = next.and_then(|next| "LCR".find(next)) {
                letters.next();
                place = found;
                continue;
            }
            parts[place].push('&');
            if let Some(next) = letters.next() {
                parts[place].push(next);
            }
        } else {
            parts[place].push(letter);
        }
    }
    parts
}

fn finish(book: &mut Workbook, id: SheetId, common: &mut Common, later: Later) -> Result<(), Error> {
    let mut lost = later.lost;
    for mut cell in later.cells {
        // `1` stands for the formula of several cells, `2` for a table of what-if results.
        let (steps, extra, area, base) = match cell.steps.first() {
            Some(1) => {
                let mut data = Data::new(&cell.steps[1..]);
                let first = At::new(data.u16().unwrap_or(0).into(), data.u16().unwrap_or(0).into());
                let found = later.shared.get(&first).or_else(|| later.shared.get(later.also.get(&first)?));
                match found {
                    // In the other cells of an array only the result stands.
                    Some(Shared { area: Some(area), .. }) if area.first != cell.at => {
                        book.load_value(id, cell.at, cell.value, cell.style);
                        continue;
                    }
                    Some(one) => (&one.steps, &one.extra, one.area, cell.at),
                    None => (&cell.steps, &cell.extra, None, cell.at),
                }
            }
            _ => (&cell.steps, &cell.extra, None, cell.at),
        };
        let text = formula::text(steps, &mut Data::new(extra), base, &mut common.names)?;
        // A result that nobody calculated must not look like one.
        let unsure = common.unsure && (cell.value == Value::Number(0.0) || cell.value == Value::text(""));
        let Some(text) = text else {
            if unsure {
                cell.value = Value::Error(Wrong::Name);
            }
            if cell.steps.first() != Some(&2) {
                lost.push(if common.names.outside { "link" } else { "formula" });
            }
            book.load_value(id, cell.at, cell.value, cell.style);
            continue;
        };
        match area {
            Some(area) => book.load_array(id, area, &text, Grammar::XLSX, cell.value, cell.style),
            None => {
                let formula = read_or_keep(book, id, &text, Grammar::XLSX);
                if matches!(formula.body, Body::Raw(..)) {
                    lost.push("formula");
                }
                common.copies.take(formula.tree().map_or(text.len() / 50, parts))?;
                if unsure && formula.frozen {
                    cell.value = Value::Error(Wrong::Name);
                }
                book.load_tree(id, cell.at, formula, cell.value, cell.style);
            }
        }
    }
    let sheet = sheet_mut(book, id)?;
    for (at, number, author) in later.authors {
        let text = later.notes.get(&number).cloned().unwrap_or_default();
        sheet.notes.insert(at, (author.trim_matches('\0').to_string(), text));
    }
    lost.sort();
    lost.dedup();
    for key in lost {
        lose(book, &mut common.losses, key, id);
    }
    Ok(())
}
