// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables as Pages and Numbers store them.

use crate::proto::Message;
use crate::store::{kind, Store};
use crate::value::{Decimal, Format, Value};
use crate::Error;
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec, vec::Vec};

pub const MOST_ROWS: usize = 1_000_000;
pub const MOST_COLUMNS: usize = 10_000;
/// Cells that are taken from one table
const MOST_CELLS: usize = 1 << 22;
/// What a cell counts as work, about the memory it takes
const CELL: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell<'a> {
    pub value: Value,
    /// Numbers of the styles, if they are not those of the region
    pub style: Option<u64>,
    pub text_style: Option<u64>,
    pub format: Option<Format<'a>>,
    /// The formula (`TSCE.FormulaArchive`)
    pub formula: Option<Message<'a>>,
    /// The number of the comment
    pub comment: Option<u64>,
}

/// Rows or columns
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    /// In points. `None` is the usual size.
    pub size: Option<f64>,
    pub is_hidden: bool,
}

/// Joined cells
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

pub struct Grid<'a> {
    /// The whole object (`TST.TableModelArchive`)
    pub model: Message<'a>,
    pub rows: Vec<Line>,
    pub columns: Vec<Line>,
    pub header_rows: usize,
    pub header_columns: usize,
    pub footer_rows: usize,
    pub areas: Vec<Area>,
    /// By row and column. Cells without anything are not here.
    pub cells: BTreeMap<(u32, u32), Cell<'a>>,
    /// Styles of text and cells: header rows, footer rows, header columns, the rest
    regions: [(Option<u64>, Option<u64>); 4],
}

/// Values that several cells share, by number
fn list<'a>(store: &'a Store, id: Option<u64>) -> BTreeMap<u32, Message<'a>> {
    let mut found = BTreeMap::new();
    let Some(list) = id.and_then(|id| store.object(id)) else { return found };
    let parts = list.message.references(4).filter_map(|id| store.object(id)).map(|part| part.message);
    for part in core::iter::once(list.message).chain(parts) {
        found.extend(part.messages(3).filter_map(|entry| Some((entry.number(1)? as u32, entry))));
    }
    found
}

/// The texts, each one once, however many cells name it
fn texts(store: &Store, id: Option<u64>) -> Result<BTreeMap<u32, Arc<str>>, Error> {
    let texts = list(store, id).into_iter().filter_map(|(key, entry)| Some((key, entry.bytes(3)?)));
    let shared = |(key, bytes): (u32, &[u8])| {
        store.charge(bytes.len())?;
        Ok((key, Arc::from(String::from_utf8_lossy(bytes))))
    };
    texts.map(shared).collect()
}

/// What the menus of cells offer, by the number of the menu. The first choice is "nothing".
fn menus(store: &Store, id: Option<u64>) -> Result<BTreeMap<u32, Vec<Value>>, Error> {
    let mut found = BTreeMap::new();
    for (key, entry) in list(store, id) {
        let Some(menu) = entry.reference(4).and_then(|id| store.object(id)) else { continue };
        let mut choices = Vec::new();
        for item in menu.message.messages(2) {
            store.charge(CELL)?;
            let text = || Some(Value::Text(item.message(5)?.text(1)?.into()));
            choices.push(match item.number(1) {
                Some(1) => Value::Empty,
                Some(2) => item.message(2).and_then(|item| item.flag(1)).map_or(Value::Error, Value::Bool),
                Some(4) => item.message(4).and_then(|item| item.float(1)).map_or(Value::Error, |number| Value::Number(number.into())),
                Some(5) => text().unwrap_or(Value::Error),
                _ => Value::Error,
            });
        }
        if choices.first() == Some(&Value::Empty) {
            found.insert(key, choices);
        }
    }
    Ok(found)
}

struct Lists<'a> {
    texts: BTreeMap<u32, Arc<str>>,
    menus: BTreeMap<u32, Vec<Value>>,
    styles: BTreeMap<u32, Message<'a>>,
    rich: BTreeMap<u32, Message<'a>>,
    formats: BTreeMap<u32, Message<'a>>,
    old_formats: BTreeMap<u32, Message<'a>>,
    formulas: BTreeMap<u32, Message<'a>>,
    comments: BTreeMap<u32, Message<'a>>,
}

/// Takes the values of a cell from the front, one after the other.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (part, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*part)
    }
    fn number(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn float(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes).map(|number| if number.is_finite() { number } else { 0.0 })
    }
}

impl<'a> Lists<'a> {
    fn text(&self, key: Option<u32>) -> Value {
        let text = key.and_then(|key| self.texts.get(&key));
        text.map_or(Value::Empty, |text| Value::Text(text.clone()))
    }

    /// Files until 2016 store only the place of what was chosen in a menu. Shown as a
    /// number that would be wrong.
    fn chosen(&self, mut cell: Cell<'a>) -> Cell<'a> {
        if let (Value::Number(place), Some(menu)) = (&cell.value, cell.format.and_then(Format::menu)) {
            let place = place.to_f64();
            let choices = self.menus.get(&menu).filter(|_| place >= 0.0);
            cell.value = choices.and_then(|all| all.get(place as usize)).cloned().unwrap_or(Value::Error);
            cell.format = None;
        }
        cell
    }

    fn rich(&self, store: &Store, key: Option<u32>) -> Value {
        let payload = key.and_then(|key| self.rich.get(&key)?.reference(9)).and_then(|id| store.object(id));
        payload.and_then(|payload| payload.message.reference(1)).map_or(Value::Empty, Value::Rich)
    }

    /// Cells since 2017
    fn cell(&self, store: &Store, bytes: &[u8]) -> Option<Cell<'a>> {
        let kind = *bytes.get(1)?;
        let mut fields = Fields(bytes.get(8..)?);
        let flags = fields.number()?;
        let has = |bit: u32| flags & bit != 0;
        let decimal = if has(1) { Some(Decimal::from_bytes(fields.take()?)) } else { None };
        let float = if has(2) { Some(fields.float()?) } else { None };
        let seconds = if has(4) { Some(fields.float()?) } else { None };
        let mut keys = [None; 17];
        for (n, key) in keys.iter_mut().enumerate() {
            if has(8 << n) {
                *key = Some(fields.number()?);
            }
        }
        let [text, rich, style, text_style, _, _, formula, _, _, _, number, currency, date, duration, _, _, comment] = keys;
        let decimal = decimal.or(float.map(Decimal::from));
        let value = match kind {
            2 => Value::Number(decimal?),
            10 => Value::Currency(decimal?),
            3 => self.text(text),
            5 => Value::Date(seconds?),
            6 => Value::Bool(float? != 0.0),
            7 => Value::Duration(float?),
            8 => Value::Error,
            9 => self.rich(store, rich),
            _ => Value::Empty,
        };
        let format = match kind {
            2 => number.or(currency),
            10 => currency.or(number),
            5 => date,
            7 => duration,
            _ => None,
        };
        Some(Cell {
            value,
            style: self.style(style),
            text_style: self.style(text_style),
            format: format.and_then(|key| self.formats.get(&key)?.message(6)).map(Format),
            formula: formula.and_then(|key| self.formulas.get(&key)?.message(5)),
            comment: comment.and_then(|key| self.comments.get(&key)?.reference(10)),
        })
    }

    fn style(&self, key: Option<u32>) -> Option<u64> {
        self.styles.get(&key?)?.reference(4)
    }

    /// Cells of 2013 to 2016
    fn old_cell(&self, store: &Store, bytes: &[u8]) -> Option<Cell<'a>> {
        let kind = *bytes.get(if bytes.first()? < &4 { 2 } else { 1 })?;
        let flags = u32::from_le_bytes(*bytes.get(4..)?.first_chunk()?);
        let has = |bit: u32| flags & bit != 0;
        let count = |bits: u32| (flags & bits).count_ones() as usize * 4;
        let mut fields = Fields(bytes.get(12..)?);
        let style = if has(2) { Some(fields.number()?) } else { None };
        // Behind it comes the format, but only if there is no style for the text.
        let format = if has(4) && !has(0x88) { Some(Fields(fields.0).number()?) } else { None };
        fields.0 = fields.0.get(count(0x0D8C)..)?;
        let rich = if has(0x200) { Some(fields.number()?) } else { None };
        fields.0 = fields.0.get(count(0x3000)..)?;
        let text = if has(0x10) { Some(fields.number()?) } else { None };
        let float = if has(0x20) { Some(fields.float()?) } else { None };
        let seconds = if has(0x40) { Some(fields.float()?) } else { None };
        let value = match kind {
            2 => Value::Number(float?.into()),
            10 => Value::Currency(float?.into()),
            3 => self.text(text),
            5 => Value::Date(seconds?),
            6 => Value::Bool(float? != 0.0),
            7 => Value::Duration(float?),
            8 => Value::Error,
            9 => self.rich(store, rich),
            _ => Value::Empty,
        };
        let format = format.and_then(|key| self.old_formats.get(&key)?.message(6)).map(Format);
        Some(Cell { value, style: self.style(style), format, ..Cell::default() })
    }
}

fn lines(store: &Store, count: usize, buckets: impl Iterator<Item = u64>) -> Vec<Line> {
    let mut lines = vec![Line::default(); count];
    for bucket in buckets.filter_map(|id| store.object(id)) {
        for head in bucket.message.messages(2) {
            let line = head.number(1).and_then(|at| lines.get_mut(usize::try_from(at).ok()?));
            if let Some(line) = line {
                let size = head.float(2).filter(|size| *size > 0.0);
                *line = Line { size, is_hidden: head.number(3).unwrap_or(0) != 0 };
            }
        }
    }
    lines
}

/// Joined cells: today as formulas that name an area, before as a list
fn areas(store: &Store, model: Message, rows: usize, columns: usize) -> Vec<Area> {
    let range = |range: Message| -> Option<(usize, usize)> {
        let start = range.number(1)?;
        let end = range.number(2).unwrap_or(start);
        Some((usize::try_from(start).ok()?, usize::try_from(end.checked_sub(start)?).ok()?.checked_add(1)?))
    };
    let formulas = model.message(47).and_then(|owner| owner.message(2)).into_iter().flat_map(|store| store.messages(3));
    let mut found: Vec<Area> = formulas
        .filter_map(|pair| {
            let area = pair.message(2)?.message(1)?.messages(1).next()?.message(40)?;
            let ((column, columns), (row, rows)) = (range(area.messages(3).next()?)?, range(area.messages(4).next()?)?);
            Some(Area { row, column, rows, columns })
        })
        .collect();
    if found.is_empty() {
        let list = model.message(4).and_then(|data| data.reference(13)).and_then(|id| store.object(id));
        let places = list.into_iter().flat_map(|list| list.message.messages(1)).filter_map(|area| {
            let (at, size) = (area.message(1)?.short(1)?, area.message(2)?.short(1)?);
            let (high, low) = (|n: u32| (n >> 16) as usize, |n: u32| (n & 0xFFFF) as usize);
            Some(Area { row: low(at), column: high(at), rows: low(size), columns: high(size) })
        });
        found.extend(places);
    }
    let fits = |start: usize, size: usize, most: usize| size > 0 && start.checked_add(size).is_some_and(|end| end <= most);
    found.retain(|a| fits(a.row, a.rows, rows) && fits(a.column, a.columns, columns));
    // Areas that overlap would take cells twice. For each row the columns that are taken:
    let mut taken: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut left = MOST_CELLS;
    found.retain(|area| {
        let Some(rest) = left.checked_sub(area.rows).filter(|_| area.rows > 1 || area.columns > 1) else { return false };
        left = rest;
        let end = area.column + area.columns;
        let rows = area.row..area.row + area.rows;
        let is_free = rows.clone().all(|row| {
            let before = taken.range((row, 0)..(row, end)).next_back();
            before.is_none_or(|(_, end)| *end <= area.column)
        });
        if is_free {
            taken.extend(rows.map(|row| ((row, area.column), end)));
        }
        is_free
    });
    found
}

impl<'a> Grid<'a> {
    /// The table of an object of kind `TABLE`
    pub fn read(store: &'a Store, id: u64) -> Result<Grid<'a>, Error> {
        let info = match store.object(id).ok_or(Error::Damaged)? {
            table if table.kind == kind::TEXT_TABLE => table.message.message(1).ok_or(Error::Damaged)?,
            table => table.message,
        };
        let model = info.reference(2).and_then(|id| store.object(id)).ok_or(Error::Damaged)?.message;
        let data = model.message(4).ok_or(Error::Damaged)?;
        let count = |id: u32| usize::try_from(model.number(id).unwrap_or(0)).unwrap_or(usize::MAX);
        let (rows, columns) = (count(6), count(7));
        if rows > MOST_ROWS || columns > MOST_COLUMNS {
            return Err(Error::TooLarge);
        }
        store.charge((rows + columns) * 32)?;
        let lists = Lists {
            texts: texts(store, data.reference(4))?,
            menus: menus(store, data.reference(16))?,
            styles: list(store, data.reference(5)),
            rich: list(store, data.reference(17)),
            formats: list(store, data.reference(22)),
            old_formats: list(store, data.reference(11)),
            formulas: list(store, data.reference(6)),
            comments: list(store, data.reference(19)),
        };
        let row_heads = data.message(1).into_iter().flat_map(|heads| heads.references(2));
        let mut grid = Grid {
            model,
            rows: lines(store, rows, row_heads),
            columns: lines(store, columns, data.reference(2).into_iter()),
            header_rows: count(9).min(rows),
            header_columns: count(10).min(columns),
            footer_rows: count(11).min(rows),
            areas: areas(store, model, rows, columns),
            cells: BTreeMap::new(),
            regions: [(25, 19), (27, 21), (26, 20), (24, 18)].map(|(text, cell)| (model.reference(text), model.reference(cell))),
        };
        let tiles = data.message(3).ok_or(Error::Damaged)?;
        let size = tiles.number(2).filter(|size| *size > 0).unwrap_or(256);
        let mut left = MOST_CELLS;
        for tile in tiles.messages(1) {
            let first = tile.number(1).unwrap_or(0).saturating_mul(size);
            let object = tile.reference(2).and_then(|id| store.object(id)).ok_or(Error::Damaged)?;
            for row in object.message.messages(5) {
                let at = first.saturating_add(row.number(1).unwrap_or(0));
                if at < rows as u64 {
                    grid.row(store, &lists, at as u32, row, &mut left)?;
                }
            }
        }
        Ok(grid)
    }

    fn row(&mut self, store: &'a Store, lists: &Lists<'a>, at: u32, row: Message, left: &mut usize) -> Result<(), Error> {
        let new = row.bytes(6).filter(|bytes| !bytes.is_empty()).zip(row.bytes(7));
        let is_new = new.is_some();
        let Some((cells, places)) = new.or_else(|| row.bytes(3).zip(row.bytes(4))) else { return Ok(()) };
        let unit = if is_new && row.flag(8).unwrap_or(false) { 4 } else { 1 };
        for (column, place) in places.chunks_exact(2).enumerate().take(self.columns.len()) {
            let place = u16::from_le_bytes([place[0], place[1]]);
            if place == u16::MAX {
                continue;
            }
            *left = left.checked_sub(1).ok_or(Error::TooLarge)?;
            store.charge(CELL)?;
            let bytes = cells.get(usize::from(place) * unit..).ok_or(Error::Damaged)?;
            let cell = if is_new { lists.cell(store, bytes) } else { lists.old_cell(store, bytes) };
            let cell = lists.chosen(cell.ok_or(Error::Damaged)?);
            if cell != Cell::default() {
                self.cells.insert((at, column as u32), cell);
            }
        }
        Ok(())
    }

    /// The style of the text and of the cell where a cell names none: the numbers of
    /// `TSWP.ParagraphStyleArchive` and `TST.CellStyleArchive`
    pub fn region(&self, row: usize, column: usize) -> (Option<u64>, Option<u64>) {
        let is_foot = row >= self.rows.len() - self.footer_rows;
        self.regions[if row < self.header_rows {
            0
        } else if is_foot {
            1
        } else if column < self.header_columns {
            2
        } else {
            3
        }]
    }
}
