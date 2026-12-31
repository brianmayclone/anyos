//! Places in a sheet: one cell, a rectangle of cells, and how they are written.
use alloc::string::String;
use core::fmt::Write;

pub const ROWS: u32 = 1_048_576;
pub const COLUMNS: u32 = 16_384;

/// One cell. Rows and columns count from 0, `A1` is (0, 0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct At {
    pub row: u32,
    pub column: u32,
}

impl At {
    pub const fn new(row: u32, column: u32) -> Self {
        At { row, column }
    }
    /// Reads `B7` or `$B$7`.
    pub fn parse(text: &str) -> Option<At> {
        let (point, rest) = Point::read(text)?;
        rest.is_empty().then_some(point.at)
    }
    pub fn inside(self) -> bool {
        self.row < ROWS && self.column < COLUMNS
    }
    /// `None` when it leaves the sheet.
    pub fn moved(self, rows: i64, columns: i64) -> Option<At> {
        let row = self.row as i64 + rows;
        let column = self.column as i64 + columns;
        ((0..ROWS as i64).contains(&row) && (0..COLUMNS as i64).contains(&column)).then(|| At::new(row as u32, column as u32))
    }
}

impl core::fmt::Display for At {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(f, "{}{}", column_name(self.column), self.row + 1)
    }
}

/// `A`, `B`, ... `XFD`
pub fn column_name(column: u32) -> String {
    let mut letters = [0u8; 8];
    let mut at = letters.len();
    let mut rest = column + 1;
    while rest > 0 && at > 0 {
        at -= 1;
        letters[at] = b'A' + ((rest - 1) % 26) as u8;
        rest = (rest - 1) / 26;
    }
    letters[at..].iter().map(|&l| l as char).collect()
}

/// The number of a column and how many letters it has.
fn read_column(text: &str) -> Option<(u32, usize)> {
    let mut column = 0u32;
    let mut length = 0;
    for letter in text.bytes().take_while(u8::is_ascii_alphabetic) {
        length += 1;
        if length > 3 {
            return None;
        }
        column = column * 26 + (letter.to_ascii_uppercase() - b'A') as u32 + 1;
    }
    (length > 0 && column <= COLUMNS).then(|| (column - 1, length))
}

fn read_row(text: &str) -> Option<(u32, usize)> {
    let length = text.bytes().take_while(u8::is_ascii_digit).count();
    if length == 0 || length > 7 || text.starts_with('0') {
        return None;
    }
    let row: u32 = text[..length].parse().ok()?;
    (1..=ROWS).contains(&row).then(|| (row - 1, length))
}

pub fn parse_column(text: &str) -> Option<u32> {
    let (column, length) = read_column(text)?;
    (length == text.len()).then_some(column)
}

/// A cell inside a formula. A fixed part (`$`) stays when the formula is copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    pub at: At,
    pub fixed_row: bool,
    pub fixed_column: bool,
}

impl Point {
    pub const fn free(at: At) -> Self {
        Point { at, fixed_row: false, fixed_column: false }
    }
    /// Reads a cell from the beginning and returns what follows it.
    pub fn read(text: &str) -> Option<(Point, &str)> {
        let (fixed_column, rest) = dollar(text);
        let (column, length) = read_column(rest)?;
        let (fixed_row, rest) = dollar(&rest[length..]);
        let (row, length) = read_row(rest)?;
        Some((Point { at: At::new(row, column), fixed_row, fixed_column }, &rest[length..]))
    }
    /// `$B` or `B`
    pub fn read_column(text: &str) -> Option<(u32, bool, &str)> {
        let (fixed, rest) = dollar(text);
        let (column, length) = read_column(rest)?;
        Some((column, fixed, &rest[length..]))
    }
    /// `$7` or `7`
    pub fn read_row(text: &str) -> Option<(u32, bool, &str)> {
        let (fixed, rest) = dollar(text);
        let (row, length) = read_row(rest)?;
        Some((row, fixed, &rest[length..]))
    }
    /// Where the point is after its formula was copied. `None` outside the sheet.
    pub fn copied(self, rows: i64, columns: i64) -> Option<Point> {
        let at = self.at.moved(if self.fixed_row { 0 } else { rows }, if self.fixed_column { 0 } else { columns })?;
        Some(Point { at, ..self })
    }
    pub fn write(self, to: &mut String) {
        self.write_column(to);
        self.write_row(to);
    }
    pub fn write_column(self, to: &mut String) {
        if self.fixed_column {
            to.push('$');
        }
        to.push_str(&column_name(self.at.column));
    }
    pub fn write_row(self, to: &mut String) {
        if self.fixed_row {
            to.push('$');
        }
        let _ = write!(to, "{}", self.at.row + 1);
    }
}

fn dollar(text: &str) -> (bool, &str) {
    match text.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, text),
    }
}

/// A rectangle, both corners belong to it. `first` is always top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Area {
    pub first: At,
    pub last: At,
}

impl Area {
    pub fn new(one: At, other: At) -> Self {
        Area {
            first: At::new(one.row.min(other.row), one.column.min(other.column)),
            last: At::new(one.row.max(other.row), one.column.max(other.column)),
        }
    }
    pub fn cell(at: At) -> Self {
        Area { first: at, last: at }
    }
    pub fn all() -> Self {
        Area { first: At::new(0, 0), last: At::new(ROWS - 1, COLUMNS - 1) }
    }
    /// Reads `A1`, `A1:C9`, `A:C` and `1:9`, with or without `$`.
    pub fn parse(text: &str) -> Option<Area> {
        let (one, other) = text.split_once(':').unwrap_or((text, text));
        if let (Some(one), Some(other)) = (At::parse(one), At::parse(other)) {
            return Some(Area::new(one, other));
        }
        if !text.contains(':') {
            return None;
        }
        let bare = |t: &str| -> Option<(bool, u32)> {
            let t = t.strip_prefix('$').unwrap_or(t);
            parse_column(t).map(|c| (true, c)).or_else(|| match read_row(t) {
                Some((row, length)) if length == t.len() => Some((false, row)),
                _ => None,
            })
        };
        match (bare(one)?, bare(other)?) {
            ((true, a), (true, b)) => Some(Area::new(At::new(0, a), At::new(ROWS - 1, b))),
            ((false, a), (false, b)) => Some(Area::new(At::new(a, 0), At::new(b, COLUMNS - 1))),
            _ => None,
        }
    }
    pub fn rows(&self) -> u32 {
        self.last.row - self.first.row + 1
    }
    pub fn columns(&self) -> u32 {
        self.last.column - self.first.column + 1
    }
    pub fn count(&self) -> u64 {
        self.rows() as u64 * self.columns() as u64
    }
    pub fn whole_columns(&self) -> bool {
        self.first.row == 0 && self.last.row == ROWS - 1
    }
    pub fn whole_rows(&self) -> bool {
        self.first.column == 0 && self.last.column == COLUMNS - 1
    }
    pub fn contains(&self, at: At) -> bool {
        (self.first.row..=self.last.row).contains(&at.row) && (self.first.column..=self.last.column).contains(&at.column)
    }
    pub fn covers(&self, other: &Area) -> bool {
        self.contains(other.first) && self.contains(other.last)
    }
    pub fn common(&self, other: &Area) -> Option<Area> {
        let first = At::new(self.first.row.max(other.first.row), self.first.column.max(other.first.column));
        let last = At::new(self.last.row.min(other.last.row), self.last.column.min(other.last.column));
        (first.row <= last.row && first.column <= last.column).then_some(Area { first, last })
    }
    pub fn with(&self, other: &Area) -> Area {
        Area {
            first: At::new(self.first.row.min(other.first.row), self.first.column.min(other.first.column)),
            last: At::new(self.last.row.max(other.last.row), self.last.column.max(other.last.column)),
        }
    }
    /// Row by row. Only for areas whose size is known to be small.
    pub fn cells(self) -> impl Iterator<Item = At> {
        (self.first.row..=self.last.row).flat_map(move |row| (self.first.column..=self.last.column).map(move |column| At::new(row, column)))
    }
}

impl core::fmt::Display for Area {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        if self.first == self.last {
            write!(f, "{}", self.first)
        } else if self.whole_columns() && !self.whole_rows() {
            write!(f, "{}:{}", column_name(self.first.column), column_name(self.last.column))
        } else if self.whole_rows() {
            write!(f, "{}:{}", self.first.row + 1, self.last.row + 1)
        } else {
            write!(f, "{}:{}", self.first, self.last)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn names_of_cells() {
        for (text, row, column) in [("A1", 0, 0), ("Z9", 8, 25), ("AA10", 9, 26), ("XFD1048576", ROWS - 1, COLUMNS - 1)] {
            assert_eq!(At::parse(text), Some(At::new(row, column)));
            assert_eq!(At::new(row, column).to_string(), text);
        }
        for wrong in ["", "A", "1", "A0", "XFE1", "A1048577", "A1B", "AAAA1", "A01"] {
            assert_eq!(At::parse(wrong), None, "{wrong}");
        }
        for column in 0..COLUMNS {
            assert_eq!(parse_column(&column_name(column)), Some(column));
        }
    }

    #[test]
    fn areas() {
        assert_eq!(Area::parse("C9:A1").unwrap().to_string(), "A1:C9");
        assert_eq!(Area::parse("B:C").unwrap().to_string(), "B:C");
        assert_eq!(Area::parse("$2:4").unwrap().to_string(), "2:4");
        assert_eq!(Area::parse("B"), None);
        assert_eq!(Area::parse("B:2"), None);
        assert_eq!(Area::parse("A1:B2").unwrap().common(&Area::parse("B2:C3").unwrap()), Some(Area::cell(At::new(1, 1))));
    }
}
