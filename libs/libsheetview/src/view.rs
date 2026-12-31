//! Where cells are in the window and what lies under the pointer.
use crate::{axis::Axis, frame::{Box2, Face, Letters}, text};
use alloc::vec::Vec;
use libsheet::{place::{COLUMNS, ROWS}, sheet::{Row, Sheet}, style::Styles, Area, At};

/// Wrapped texts whose height is measured. More of them keep the usual height.
const MEASURED: usize = 4000;

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub across: Axis,
    pub down: Axis,
    /// Pixels for 100 inches
    scale: i64,
    pub frozen: (u32, u32),
    /// Width of the row numbers and height of the column letters, 0 without them
    pub head: (i32, i32),
    pub size: (i32, i32),
    pub scroll: (i64, i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Where row numbers and column letters meet
    All,
    Column(u32),
    Row(u32),
    /// The right edge of a column, to change its width
    ColumnEdge(u32),
    RowEdge(u32),
    Cell(At),
    /// The small square at the end of the selection
    Handle,
}

/// One of up to four parts of the window: frozen columns and rows, and the rest.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub clip: Box2,
    pub area: Area,
}

impl View {
    /// `percent`: zoom and scale of the display together, 100 is 96 pixels for an inch.
    pub fn new(sheet: &Sheet, styles: &Styles, percent: u32, headings: bool, letters: &dyn Letters) -> Self {
        let scale = 96 * percent.clamp(10, 2000) as i64;
        let mut view = View {
            across: Axis::new(COLUMNS, 1, []),
            down: Axis::new(ROWS, 1, []),
            scale,
            frozen: (sheet.frozen.0.min(ROWS - 1), sheet.frozen.1.min(COLUMNS - 1)),
            head: (0, 0),
            size: (0, 0),
            scroll: (0, 0),
        };
        let first = sheet.rest.as_ref().map_or(COLUMNS, |r| r.0);
        let mut columns: Vec<(u32, i32)> = sheet.columns.keys().filter(|&&c| c < first).map(|&c| (c, view.pixels(sheet.width(c)))).collect();
        columns.extend((first..COLUMNS).map(|c| (c, view.pixels(sheet.width(c)))));
        view.across = Axis::new(COLUMNS, view.pixels(sheet.usual_width), columns);

        let usual = view.pixels(sheet.usual_height);
        let mut measured = 0;
        // Heights by style, most sheets have few of them
        let mut heights: Vec<Option<i32>> = Vec::new();
        let rows: Vec<(u32, i32)> = sheet.rows().map(|(n, row)| (n, view.row_height(sheet, styles, n, row, usual, letters, &mut heights, &mut measured))).collect();
        view.down = Axis::new(ROWS, usual, rows);
        if headings {
            view.head = (view.head_width(ROWS / 1000, letters), view.pixels(12700 * 18));
        }
        view
    }

    #[allow(clippy::too_many_arguments)]
    fn row_height(&self, sheet: &Sheet, styles: &Styles, number: u32, row: &Row, usual: i32, letters: &dyn Letters, heights: &mut Vec<Option<i32>>, measured: &mut usize) -> i32 {
        if row.hidden || row.filtered {
            return 0;
        }
        if let Some(height) = row.height {
            return self.pixels(height).max(1);
        }
        let mut most = usual;
        for (column, cell) in row.cells() {
            if cell.value.is_empty() {
                continue;
            }
            let style = styles.get(cell.style);
            let id = cell.style.0 as usize;
            if heights.len() <= id {
                heights.resize(id + 1, None);
            }
            let line = *heights[id].get_or_insert_with(|| letters.height(self.face(style, 100)));
            let mut lines = 1;
            if style.align.wrap && *measured < MEASURED {
                if let libsheet::Value::Text(words) = &cell.value {
                    *measured += 1;
                    // A merged cell never makes its row higher
                    if sheet.merged_at(At::new(number, *column)).is_none() {
                        let room = self.across.size(*column) - 2 * self.gap();
                        lines = text::lines(letters, self.face(style, 100), words, room).len().min(200) as i32;
                    }
                }
            }
            most = most.max(line * lines + self.pixels(12700));
        }
        most.min(self.pixels(12700 * 409))
    }

    /// Width for row numbers up to this one.
    fn head_width(&self, row: u32, letters: &dyn Letters) -> i32 {
        let digits = if row < 1000 { "0000" } else if row < 100_000 { "000000" } else { "00000000" };
        letters.width(self.head_face(false), digits) + self.pixels(12700 * 8)
    }
    /// Makes room for the numbers of the rows that are seen now.
    pub fn fit_head(&mut self, letters: &dyn Letters) {
        if self.head.0 > 0 {
            let last = self.down.at(self.scroll.1 + self.size.1 as i64 + self.down.start(self.frozen.0));
            self.head.0 = self.head_width(last + 1, letters);
        }
    }
    pub fn head_face(&self, bold: bool) -> Face<'static> {
        Face { name: "", size: self.hundredths(1000), bold, italic: false }
    }
    pub fn face<'a>(&self, style: &'a libsheet::Style, percent: u32) -> Face<'a> {
        let f = &style.font;
        Face { name: &f.name, size: self.hundredths(f.size * percent / 100).max(100), bold: f.bold, italic: f.italic }
    }
    /// 1/100 points to 1/100 pixels.
    fn hundredths(&self, points: u32) -> u32 {
        (points as i64 * self.scale / 7200) as u32
    }
    /// EMU to pixels. Nothing visible disappears.
    pub fn pixels(&self, emu: u32) -> i32 {
        if emu == 0 {
            return 0;
        }
        ((emu as i64 * self.scale + 45_720_000) / 91_440_000).clamp(1, 20_000) as i32
    }
    pub fn emu(&self, pixels: i32) -> u32 {
        (pixels.max(0) as i64 * 91_440_000 / self.scale) as u32
    }
    /// Space between the edge of a cell and its text.
    pub fn gap(&self) -> i32 {
        self.pixels(12700 * 2)
    }
    /// The size of a line of one point.
    pub fn point(&self) -> i32 {
        self.pixels(9525)
    }

    /// Where the frozen part ends in the window.
    pub fn frozen_end(&self) -> (i32, i32) {
        let x = self.head.0 as i64 + self.across.start(self.frozen.1);
        let y = self.head.1 as i64 + self.down.start(self.frozen.0);
        (x.min(self.size.0 as i64) as i32, y.min(self.size.1 as i64) as i32)
    }
    fn left(&self, column: u32) -> i32 {
        let place = self.head.0 as i64 + self.across.start(column) - if column < self.frozen.1 { 0 } else { self.scroll.0 };
        place.clamp(-30_000_000, 30_000_000) as i32
    }
    fn top(&self, row: u32) -> i32 {
        let place = self.head.1 as i64 + self.down.start(row) - if row < self.frozen.0 { 0 } else { self.scroll.1 };
        place.clamp(-30_000_000, 30_000_000) as i32
    }
    /// The place of an area. It reaches behind the frozen part, see [`View::parts`].
    pub fn place(&self, area: Area) -> Box2 {
        Box2::new(self.left(area.first.column), self.top(area.first.row), self.left(area.last.column) + self.across.size(area.last.column), self.top(area.last.row) + self.down.size(area.last.row))
    }
    /// The parts of the window with cells and which cells they show.
    /// Whether an area shows in a part. Scrolled cells lie under the frozen ones, there
    /// they must not be painted.
    pub fn shows(&self, part: &Part, area: Area) -> bool {
        let apart = |scroll: i64, a: (u32, u32), b: (u32, u32)| scroll != 0 && (a.1 < b.0 || b.1 < a.0);
        !apart(self.scroll.1, (area.first.row, area.last.row), (part.area.first.row, part.area.last.row)) && !apart(self.scroll.0, (area.first.column, area.last.column), (part.area.first.column, part.area.last.column))
    }

    pub fn parts(&self) -> Vec<Part> {
        let (x, y) = self.frozen_end();
        let columns = [(0, self.head.0, x), (self.across.at(self.across.start(self.frozen.1) + self.scroll.0).max(self.frozen.1), x, self.size.0)];
        let rows = [(0, self.head.1, y), (self.down.at(self.down.start(self.frozen.0) + self.scroll.1).max(self.frozen.0), y, self.size.1)];
        let mut parts = Vec::new();
        for (r, (first_row, top, bottom)) in rows.into_iter().enumerate() {
            for (c, (first_column, left, right)) in columns.into_iter().enumerate() {
                let clip = Box2::new(left, top, right, bottom);
                if clip.is_empty() {
                    continue;
                }
                let end = |axis: &Axis, first: u32, room: i32, frozen: u32, scroll: i64, moving: bool| {
                    let start = if moving { axis.start(frozen) + scroll } else { axis.start(first) };
                    let last = axis.at(start + room as i64 - 1).max(first);
                    if moving { last } else { last.min(frozen - 1) }
                };
                let last_row = end(&self.down, first_row, bottom - top, self.frozen.0, self.scroll.1, r == 1);
                let last_column = end(&self.across, first_column, right - left, self.frozen.1, self.scroll.0, c == 1);
                parts.push(Part { clip, area: Area::new(At::new(first_row, first_column), At::new(last_row, last_column)) });
            }
        }
        parts
    }

    fn column_at(&self, x: i32) -> u32 {
        let inside = (x - self.head.0) as i64;
        if x < self.frozen_end().0 { self.across.at(inside).min(self.frozen.1.saturating_sub(1)) } else { self.across.at(inside + self.scroll.0).max(self.frozen.1) }
    }
    fn row_at(&self, y: i32) -> u32 {
        let inside = (y - self.head.1) as i64;
        if y < self.frozen_end().1 { self.down.at(inside).min(self.frozen.0.saturating_sub(1)) } else { self.down.at(inside + self.scroll.1).max(self.frozen.0) }
    }
    /// The cell at a place, or the nearest one for places beside the cells.
    pub fn cell_at(&self, x: i32, y: i32) -> At {
        let x = x.clamp(self.head.0, (self.size.0 - 1).max(self.head.0));
        let y = y.clamp(self.head.1, (self.size.1 - 1).max(self.head.1));
        At::new(self.row_at(y), self.column_at(x))
    }
    /// The square to fill cells with is at the end of the selected area.
    pub fn handle(&self, selected: Area) -> Box2 {
        let b = self.place(selected);
        let half = self.pixels(12700 * 5 / 2).max(2);
        Box2::new(b.right - half - 1, b.bottom - half - 1, b.right + half - 1, b.bottom + half - 1)
    }
    /// Whether the square is in the window and not behind frozen cells.
    pub fn handle_seen(&self, selected: Area) -> bool {
        self.parts().iter().any(|p| p.area.contains(selected.last))
    }
    pub fn hit(&self, x: i32, y: i32, selected: Option<Area>) -> Hit {
        let near = self.pixels(12700 * 3).max(3);
        if x < self.head.0 && y < self.head.1 {
            return Hit::All;
        }
        if y < self.head.1 {
            return edge(x, near, self.column_at(x), &self.across, |c| self.left(c), self.frozen.1).map_or(Hit::Column(self.column_at(x)), Hit::ColumnEdge);
        }
        if x < self.head.0 {
            return edge(y, near, self.row_at(y), &self.down, |r| self.top(r), self.frozen.0).map_or(Hit::Row(self.row_at(y)), Hit::RowEdge);
        }
        if selected.is_some_and(|s| self.handle_seen(s) && self.handle(s).grown(near / 2).contains(x, y)) {
            return Hit::Handle;
        }
        Hit::Cell(self.cell_at(x, y))
    }

    /// How far everything can be scrolled.
    pub fn furthest(&self) -> (i64, i64) {
        let (x, y) = self.frozen_end();
        let rest = |axis: &Axis, frozen: u32, room: i32| (axis.length() - axis.start(frozen) - room.max(0) as i64).max(0);
        (rest(&self.across, self.frozen.1, self.size.0 - x), rest(&self.down, self.frozen.0, self.size.1 - y))
    }
    /// The smallest change of `scroll` that brings a cell into view.
    pub fn reveal(&self, at: At) -> (i64, i64) {
        let (x, y) = self.frozen_end();
        let one = |axis: &Axis, index: u32, frozen: u32, scroll: i64, room: i32| {
            if index < frozen {
                return scroll;
            }
            let start = axis.start(index) - axis.start(frozen);
            let end = start + axis.size(index) as i64;
            // The begin of a cell counts more than its end
            scroll.max(end - room as i64).min(start)
        };
        (one(&self.across, at.column, self.frozen.1, self.scroll.0, self.size.0 - x), one(&self.down, at.row, self.frozen.0, self.scroll.1, self.size.1 - y))
    }
}

/// The column or row whose end is at a place. Behind a hidden one this is the
/// hidden one, so that it can be pulled open again.
fn edge(place: i32, near: i32, index: u32, axis: &Axis, start: impl Fn(u32) -> i32, frozen: u32) -> Option<u32> {
    let begin = start(index);
    if begin + axis.size(index) - place <= near && place < begin + axis.size(index) {
        return Some(index);
    }
    // Not across the border of the frozen part, what is there lies behind it
    (place - begin < near && index > 0 && index != frozen).then(|| index - 1)
}
