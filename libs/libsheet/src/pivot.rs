//! Pivot tables: the rows of an area, put together by the values of some of its columns.
//! This only calculates the result, `edit` puts it into a sheet.
use crate::{collate, functions::Sum, place::{Area, At, COLUMNS, ROWS}, sheet::{Row, SheetId}, value::{Error, Value}, Workbook};
use alloc::{collections::{BTreeMap, BTreeSet}, format, string::{String, ToString}, vec, vec::Vec};
use core::cmp::Ordering;

/// Larger results are refused.
pub const MOST: usize = 1_000_000;
/// More fields in rows and columns together, and more values, are refused.
pub const FIELDS: usize = 32;
pub const VALUES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Sum,
    /// Everything that is not empty
    Count,
    Numbers,
    Average,
    Least,
    Most,
    Product,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pivot {
    /// The first row has the titles
    pub source: (SheetId, Area),
    /// Columns of the source, counted from its first one. The first one is the outermost
    pub rows: Vec<u32>,
    pub columns: Vec<u32>,
    pub values: Vec<(u32, How)>,
}

/// A pivot table in a sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Its name in the file, empty for a new one
    pub name: alloc::string::String,
    pub pivot: Pivot,
    /// The cells of its result
    pub area: Area,
}

impl Placed {
    /// A number that changes with every cell of the source and of the result in `sheet`. As long as
    /// it stays, there is no need to calculate again.
    pub fn mark(&self, book: &Workbook, sheet: SheetId) -> u64 {
        let mut mark = 0xCBF2_9CE4_8422_2325u64;
        let mut add = |n: u64| mark = (mark.rotate_left(5) ^ n).wrapping_mul(0x517C_C1B7_2722_0A95);
        for (sheet, area) in [self.pivot.source, (sheet, self.area)] {
            [area.first.row, area.first.column, area.last.row, area.last.column].into_iter().for_each(|n| add(n.into()));
            for (at, cell) in book.sheet(sheet).into_iter().flat_map(|s| s.cells(area)) {
                add(u64::from(at.row) << 32 | u64::from(at.column));
                match &cell.value {
                    Value::Empty => add(0),
                    Value::Number(n) => add(n.to_bits()),
                    Value::Bool(on) => add(1 + u64::from(*on)),
                    Value::Error(error) => error.code().bytes().for_each(|b| add(b.into())),
                    Value::Text(text) => text.as_bytes().chunks(8).for_each(|part| {
                        let mut eight = [part.len() as u8; 8];
                        eight[..part.len()].copy_from_slice(part);
                        add(u64::from_le_bytes(eight));
                    }),
                }
            }
        }
        let pivot = &self.pivot;
        pivot.rows.iter().chain(&[u32::MAX]).chain(&pivot.columns).for_each(|n| add((*n).into()));
        pivot.values.iter().for_each(|(n, how)| add(u64::from(*n) << 8 | *how as u64));
        mark
    }
}

/// What the result says in the language of the user.
pub struct Words<'a> {
    pub total: &'a str,
    pub blank: &'a str,
    /// The total of one group, such as "North total"
    pub part: &'a dyn Fn(&str) -> String,
    /// The title of a value, such as "Sum of price"
    pub value: &'a dyn Fn(How, &str) -> String,
    /// A value as the source shows it, for totals
    pub show: &'a dyn Fn(&Value, u32) -> String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Blank,
    Title,
    /// A value of a column of the source, which looks as it does there
    Label(u32),
    /// A result, and whether it belongs to a total
    Result(u32, How, bool),
    /// The name of a total
    Total,
}

#[derive(Debug, Default)]
pub struct Table {
    pub width: usize,
    /// How many rows are titles
    pub titles: usize,
    /// Row by row
    pub cells: Vec<(Value, Kind)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The source has no rows below its titles, or is gone
    Empty,
    /// Nothing was chosen, or a column that the source does not have
    Fields,
    TooLarge,
}

/// Everything that has to be known of a group for every kind of result.
#[derive(Clone, Default)]
struct Group {
    filled: u64,
    sum: Sum,
    /// The least, the most and the product, as soon as there is a number
    others: Option<(f64, f64, f64)>,
    error: Option<Error>,
}

impl Group {
    fn add(&mut self, value: &Value) {
        self.filled += !value.is_empty() as u64;
        match value {
            Value::Number(n) => {
                self.sum.add(*n, 1);
                self.more((*n, *n, *n));
            }
            Value::Error(e) => self.error = self.error.or(Some(*e)),
            _ => {}
        }
    }
    fn more(&mut self, new: (f64, f64, f64)) {
        self.others = Some(self.others.map_or(new, |old| (old.0.min(new.0), old.1.max(new.1), old.2 * new.2)));
    }
    fn join(&mut self, other: &Group) {
        self.filled += other.filled;
        self.sum.join(&other.sum);
        if let Some(others) = other.others {
            self.more(others);
        }
        self.error = self.error.or(other.error);
    }
    fn result(&self, how: How) -> Value {
        let count = self.sum.count as f64;
        match (how, self.error) {
            (How::Count, _) => return Value::Number(self.filled as f64),
            (How::Numbers, _) => return Value::Number(count),
            (_, Some(error)) => return Value::Error(error),
            _ => {}
        }
        let (least, most, product) = self.others.unwrap_or_default();
        match how {
            How::Average if self.others.is_none() => Value::Error(Error::Div0),
            How::Average => Value::number(self.sum.value() / count),
            How::Least => Value::number(least),
            How::Most => Value::number(most),
            How::Product => Value::number(product),
            _ => Value::number(self.sum.value()),
        }
    }
}

/// Numbers that look the same with 15 digits belong together.
fn rounded(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}

/// Numbers, texts, FALSE and TRUE, errors, and empty cells last.
fn order(a: &Value, b: &Value) -> Ordering {
    let rank = |v: &Value| match v {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) => 3,
        Value::Empty => 4,
    };
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Value::Text(a), Value::Text(b)) if collate::same(a, b) => Ordering::Equal,
        // Different texts never become one group, even if they stand at the same place
        (Value::Text(a), Value::Text(b)) => collate::compare(a, b).then_with(|| a.cmp(b)),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Error(a), Value::Error(b)) => a.code().cmp(b.code()),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// What makes two values the same without looking at languages, so that only few are left to sort.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Exact<'a> {
    Empty,
    Number(u64),
    Text(&'a str),
    Bool(bool),
    Error(&'static str),
}

/// The different values of a column in their order, and which one each row has.
fn groups<'a>(values: impl Iterator<Item = &'a Value>) -> (Vec<Value>, Vec<u32>) {
    let (mut exact, mut list, mut rows) = (BTreeMap::new(), Vec::new(), Vec::new());
    for value in values {
        let key = match value {
            Value::Number(n) => Exact::Number(n.to_bits()),
            Value::Text(t) if !t.is_empty() => Exact::Text(t),
            Value::Bool(b) => Exact::Bool(*b),
            Value::Error(e) => Exact::Error(e.code()),
            _ => Exact::Empty,
        };
        rows.push(*exact.entry(key).or_insert_with(|| {
            list.push(match value {
                Value::Number(n) => Value::Number(rounded(*n)),
                Value::Text(t) if t.is_empty() => Value::Empty,
                other => other.clone(),
            });
            list.len() as u32 - 1
        }));
    }
    let mut sorted: Vec<usize> = (0..list.len()).collect();
    sorted.sort_by(|a, b| order(&list[*a], &list[*b]));
    let (mut known, mut which) = (Vec::<Value>::new(), vec![0; list.len()]);
    for n in sorted {
        if known.last().is_none_or(|last| order(last, &list[n]) != Ordering::Equal) {
            known.push(list[n].clone());
        }
        which[n] = known.len() as u32 - 1;
    }
    rows.iter_mut().for_each(|n| *n = which[*n as usize]);
    (known, rows)
}

impl Pivot {
    /// How many rows of the result are titles.
    pub fn titles(&self) -> usize {
        match self.columns.len() {
            0 => 1,
            levels => 1 + levels + (self.values.len() > 1) as usize,
        }
    }
    /// Where the title of a value stands in the result, as row and column.
    pub fn title_of(&self, value: usize) -> (u32, u32) {
        if !self.columns.is_empty() && self.values.len() == 1 {
            return (0, 0);
        }
        (self.titles() as u32 - 1, (self.rows.len().max(1) + value) as u32)
    }
    /// The result. The cells of the source must be calculated.
    pub fn table(&self, book: &Workbook, words: &Words) -> Result<Table, Trouble> {
        if self.rows.len() + self.columns.len() > FIELDS || self.values.len() > VALUES {
            return Err(Trouble::TooLarge);
        }
        let sheet = book.sheet(self.source.0).ok_or(Trouble::Empty)?;
        let area = self.source.1;
        let last = sheet.used().map_or(0, |u| u.last.row).min(area.last.row);
        if last <= area.first.row {
            return Err(Trouble::Empty);
        }
        let fields: Vec<u32> = self.rows.iter().chain(&self.columns).copied().collect();
        let width = area.last.column - area.first.column + 1;
        let twice = fields.iter().collect::<BTreeSet<_>>().len() != fields.len();
        if self.values.is_empty() || twice || fields.iter().chain(self.values.iter().map(|v| &v.0)).any(|f| *f >= width) {
            return Err(Trouble::Fields);
        }
        let at = |row: u32, field: u32| At::new(row, area.first.column + field);
        // Rows without anything are no data, as at the end of whole columns
        let used: Vec<&Row> = sheet.rows().filter(|(n, _)| (area.first.row + 1..=last).contains(n)).map(|(_, row)| row)
            .filter(|row| row.between(area.first.column, area.last.column).iter().any(|(_, cell)| !cell.value.is_empty())).collect();
        fn value(row: &Row, column: u32) -> &Value {
            row.get(column).map_or(&Value::Empty, |cell| &cell.value)
        }
        if used.is_empty() {
            return Err(Trouble::Empty);
        }
        let known: Vec<(Vec<Value>, Vec<u32>)> = fields.iter().map(|f| groups(used.iter().map(|r| value(r, area.first.column + *f)))).collect();
        let (down, across) = known.split_at(self.rows.len());

        // First the smallest groups, then those around them and the totals. Each of them is a
        // result, so too many are noticed before they fill the memory
        let most = MOST / self.values.len();
        let (mut small, mut key) = (BTreeMap::<Vec<u32>, Vec<Group>>::new(), Vec::new());
        for (n, row) in used.iter().enumerate() {
            key.clear();
            key.extend(known.iter().map(|k| k.1[n]));
            if !small.contains_key(&key) {
                if small.len() == most {
                    return Err(Trouble::TooLarge);
                }
                small.insert(key.clone(), vec![Group::default(); self.values.len()]);
            }
            for (group, (field, _)) in small.get_mut(&key).into_iter().flatten().zip(&self.values) {
                group.add(value(row, area.first.column + *field));
            }
        }
        let mut results: BTreeMap<(Vec<u32>, Option<Vec<u32>>), Vec<Group>> = BTreeMap::new();
        let mut columns: BTreeSet<Vec<u32>> = BTreeSet::new();
        for (key, groups) in &small {
            let (own, column) = key.split_at(down.len());
            for depth in 0..=own.len() {
                for column in [None, (!across.is_empty()).then_some(column)].into_iter().take(1 + !across.is_empty() as usize) {
                    let all = results.entry((own[..depth].to_vec(), column.map(Vec::from))).or_insert_with(|| vec![Group::default(); groups.len()]);
                    all.iter_mut().zip(groups).for_each(|(all, group)| all.join(group));
                }
                if results.len() > most {
                    return Err(Trouble::TooLarge);
                }
            }
            if !across.is_empty() && !columns.contains(column) {
                columns.insert(column.to_vec());
            }
        }

        let title = |field: u32| match sheet.value(at(area.first.row, field)) {
            Value::Empty => At::new(0, area.first.column + field).to_string().trim_end_matches('1').into(),
            value => (words.show)(value, field),
        };
        let label = |value: &Value, field: u32| match value {
            Value::Empty => (Value::text(words.blank), Kind::Label(field)),
            value => (value.clone(), Kind::Label(field)),
        };
        let name = |value: &Value, field: u32| match value {
            Value::Empty => words.blank.into(),
            value => (words.show)(value, field),
        };
        let mut blocks: Vec<Option<Vec<u32>>> = columns.into_iter().map(Some).collect();
        blocks.push(None);
        // Without row fields the only row still needs a name
        let front = self.rows.len().max(1);
        let wide = front + blocks.len() * self.values.len();
        let keys: Vec<&Vec<u32>> = results.keys().filter(|k| k.1.is_none()).map(|k| &k.0).collect();
        let high = keys.len() + self.titles();
        if wide * high > MOST || wide > COLUMNS as usize || high > ROWS as usize {
            return Err(Trouble::TooLarge);
        }

        let mut table = Table { width: wide, titles: self.titles(), ..Table::default() };
        let blank = || (Value::Empty, Kind::Blank);
        let value_title = |(field, how): &(u32, How)| (Value::text(&(words.value)(*how, &title(*field))), Kind::Title);
        let one = self.values.len() == 1;
        // The same lines as in Excel: what is calculated and the names of the column fields,
        // a line for each of these fields, and the names of several values
        if !self.columns.is_empty() {
            let mut line: Vec<(Value, Kind)> = (0..wide).map(|_| blank()).collect();
            if one {
                line[0] = value_title(&self.values[0]);
            }
            // The last one that there is room for names the rest as well
            for (place, field) in line[front..].iter_mut().zip(&self.columns) {
                *place = (Value::text(&title(*field)), Kind::Title);
            }
            table.cells.extend(line);
        }
        let names = |table: &mut Table, last: bool| match self.rows.is_empty() || !last {
            true => table.cells.extend((0..front).map(|_| blank())),
            false => table.cells.extend(self.rows.iter().map(|f| (Value::text(&title(*f)), Kind::Title))),
        };
        for (level, field) in self.columns.iter().enumerate() {
            names(&mut table, one && level + 1 == self.columns.len());
            for (n, block) in blocks.iter().enumerate() {
                // Like the block before it up to this level, so it is said once
                let same = n > 0 && matches!((block, &blocks[n - 1]), (Some(a), Some(b)) if a[..=level] == b[..=level]);
                table.cells.push(match block {
                    _ if same => blank(),
                    Some(key) => label(&across[level].0[key[level] as usize], *field),
                    None if level == 0 => (Value::text(words.total), Kind::Total),
                    None => blank(),
                });
                table.cells.extend((1..self.values.len()).map(|_| blank()));
            }
        }
        if self.columns.is_empty() || !one {
            names(&mut table, true);
            for _ in &blocks {
                table.cells.extend(self.values.iter().map(value_title));
            }
        }

        let results = &results;
        let mut line = |key: &[u32], before: Option<&[u32]>| {
            let total = key.len() < self.rows.len() || key.is_empty();
            for (n, field) in self.rows.iter().enumerate() {
                table.cells.push(match key.get(n) {
                    _ if total && n + 1 == key.len() => (Value::text(&(words.part)(&name(&down[n].0[key[n] as usize], *field))), Kind::Total),
                    None if key.is_empty() && n == 0 => (Value::text(words.total), Kind::Total),
                    Some(k) if !total && before.is_none_or(|b| b[..=n] != key[..=n]) => label(&down[n].0[*k as usize], *field),
                    _ => blank(),
                });
            }
            if self.rows.is_empty() {
                table.cells.push((Value::text(words.total), Kind::Total));
            }
            for block in &blocks {
                let groups = results.get(&(key.to_vec(), block.clone()));
                for (n, (field, how)) in self.values.iter().enumerate() {
                    // No row at all is something else than 0
                    let value = groups.map_or(Value::Empty, |g| g[n].result(*how));
                    table.cells.push((value, Kind::Result(*field, *how, total || block.is_none() && !self.columns.is_empty())));
                }
            }
        };
        // The total of a group stands below it
        let full: Vec<&Vec<u32>> = keys.into_iter().filter(|k| k.len() == self.rows.len() && !k.is_empty()).collect();
        for (n, key) in full.iter().enumerate() {
            line(key, n.checked_sub(1).map(|n| full[n].as_slice()));
            for depth in (1..key.len()).rev() {
                if full.get(n + 1).is_none_or(|next| next[..depth] != key[..depth]) {
                    line(&key[..depth], None);
                }
            }
        }
        line(&[], None);
        Ok(table)
    }
}

impl Table {
    pub fn height(&self) -> usize {
        self.cells.len().checked_div(self.width).unwrap_or(0)
    }
}
