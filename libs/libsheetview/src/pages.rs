//! Divides a sheet into pages and paints them for paper.
use crate::{frame::{Box2, Frame, Letters, Op}, paint::{paint, Colours, Extras, Source}, view::View, Axis};
use alloc::{borrow::Cow, format, string::String, vec::Vec};
use libsheet::{style::Styles, Area, At, Sheet, Value};

/// Black on white, whatever the window looks like.
pub const PAPER: Colours = Colours { paper: 0xffffff, ink: 0x000000, quiet: 0x555555, grid: 0xb8b8b8, head: 0xf0f0f0, head_chosen: 0xf0f0f0, accent: 0 };

/// Pixels of the pages for one point.
pub const FINE: f64 = 4.0;
/// More pages than anyone wants.
pub const MOST: usize = 2000;
/// A sheet is never made smaller than this, in percent.
const SMALLEST: u32 = 10;

/// Pages of one sheet on one paper.
pub struct Pages {
    view: View,
    /// Paper and margins in pixels
    size: (f64, f64),
    margins: [f64; 4],
    /// Columns and rows of each page, in the order of the pages
    parts: Vec<Area>,
    repeat: (Option<(u32, u32)>, Option<(u32, u32)>),
}

/// Something to paint on a page: its place, and what it shows in pixels from there.
pub struct Block {
    pub left: f64,
    pub top: f64,
    pub ops: Vec<Op>,
}

impl Pages {
    /// `size` is the paper in points as it is turned.
    pub fn new(sheet: &Sheet, styles: &Styles, size: (f64, f64), letters: &dyn Letters) -> Pages {
        let paper = &sheet.paper;
        let margins = paper.margins.map(|m| if m.is_finite() { m.clamp(0.0, 400.0) * FINE } else { 50.0 * FINE });
        let size = (size.0 * FINE, size.1 * FINE);
        let usual = (72.0 * FINE / 96.0 * 100.0) as u32;
        let make = |percent: u32| {
            let mut view = View::new(sheet, styles, (usual * percent / 100).max(20), paper.headings, letters);
            view.frozen = (0, 0);
            view
        };
        let mut view = make(100);
        let mut pages = Pages { view: view.clone(), size, margins, parts: Vec::new(), repeat: (paper.repeat_columns, paper.repeat_rows) };
        let Some(area) = extent(sheet, &view, styles, letters) else { return pages };
        let percent = match paper.fit {
            None => paper.scale.clamp(SMALLEST as u16, 400) as u32,
            Some((across, down)) => {
                // The largest one that is small enough
                let (mut low, mut high) = (SMALLEST, 100);
                while low < high {
                    let middle = (low + high).div_ceil(2);
                    pages.view = make(middle);
                    let (columns, rows) = pages.divide(area);
                    if (across == 0 || columns.len() <= across as usize) && (down == 0 || rows.len() <= down as usize) { low = middle } else { high = middle - 1 }
                }
                low
            }
        };
        view = make(percent);
        pages.view = view;
        let (columns, rows) = pages.divide(area);
        // Down first, then to the right. Pages with nothing on them do not count
        for &(left, right) in &columns {
            for &(top, bottom) in &rows {
                let part = Area { first: At::new(top, left), last: At::new(bottom, right) };
                if (columns.len() == 1 && rows.len() == 1 || pages.is_filled(sheet, part)) && pages.parts.len() < MOST {
                    pages.parts.push(part);
                }
            }
        }
        pages
    }
    pub fn count(&self) -> usize {
        self.parts.len()
    }
    pub fn area(&self, page: usize) -> Area {
        self.parts[page]
    }
    /// Room for cells, without the headings.
    fn room(&self) -> (i32, i32) {
        let one = |size: f64, a: f64, b: f64, head: i32| ((size - a - b) as i32 - head).max(40);
        (one(self.size.0, self.margins[0], self.margins[2], self.view.head.0), one(self.size.1, self.margins[1], self.margins[3], self.view.head.1))
    }
    fn divide(&self, area: Area) -> (Vec<(u32, u32)>, Vec<(u32, u32)>) {
        let room = self.room();
        (
            strips(&self.view.across, area.first.column, area.last.column, room.0, self.repeat.0),
            strips(&self.view.down, area.first.row, area.last.row, room.1, self.repeat.1),
        )
    }
    fn is_filled(&self, sheet: &Sheet, part: Area) -> bool {
        let looks = |at: At, c: &libsheet::Cell| !c.is_blank() || c.style.0 != 0 && at.inside();
        sheet.cells(part).any(|(at, c)| looks(at, c)) || things(sheet).any(|a| a.common(&part).is_some())
            // A long text of the column before reaches into this one
            || part.first.column > 0 && (part.first.row..=part.last.row).any(|row| sheet.row(row).is_some_and(|r| r.between(0, part.first.column - 1).last().is_some_and(|c| matches!(c.1.value, Value::Text(_)))))
    }

    /// Everything on a page but its head and foot, for places from its left top corner. `sheet`
    /// comes from [`for_paper`], `shown` has its charts and pictures.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&self, page: usize, sheet: &Sheet, styles: &Styles, source: &dyn Source, shown: &Extras, letters: &dyn Letters) -> Vec<Block> {
        let part = self.parts[page];
        let (across, down) = (&self.view.across, &self.view.down);
        let wide = |axis: &Axis, from: u32, to: u32| (axis.start(to + 1) - axis.start(from)) as i32;
        let columns = pieces(part.first.column, part.last.column, self.repeat.0);
        let rows = pieces(part.first.row, part.last.row, self.repeat.1);
        let extras = Extras { charts: shown.charts.clone(), pictures: shown.pictures.clone(), ..Extras::default() };
        let mut blocks = Vec::new();
        let head = self.view.head;
        let mut y = self.margins[1];
        for (r, &(top, bottom)) in rows.iter().enumerate() {
            let mut x = self.margins[0];
            let mut height = wide(down, top, bottom);
            for (c, &(left, right)) in columns.iter().enumerate() {
                let mut view = self.view.clone();
                // Letters and numbers only at the outside
                view.head = (if c == 0 { head.0 } else { 0 }, if r == 0 { head.1 } else { 0 });
                view.scroll = (across.start(left), down.start(top));
                view.size = (wide(across, left, right) + view.head.0, wide(down, top, bottom) + view.head.1);
                // One piece alone can be larger than the paper
                let room = self.room();
                view.size = (view.size.0.min(room.0 + head.0), view.size.1.min(room.1 + head.1));
                let mut frame = Frame::recorder(view.size.0, view.size.1, letters);
                paint(&mut frame, &view, sheet, styles, source, &PAPER, &extras);
                blocks.push(Block { left: x, top: y, ops: frame.recorded() });
                x += view.size.0 as f64;
                height = view.size.1;
            }
            y += height as f64;
        }
        blocks
    }

    /// Head and foot of a page. `clock` has the date and the time as text.
    pub fn margin_texts(&self, page: usize, sheet: &Sheet, file: &str, clock: (&str, &str), letters: &dyn Letters) -> Vec<Op> {
        let mut out = Vec::new();
        let face = crate::Face { name: "", size: (1000.0 * FINE) as u32, bold: false, italic: false };
        for (texts, foot) in [(&sheet.paper.header, false), (&sheet.paper.footer, true)] {
            for (side, code) in texts.iter().enumerate() {
                let text = spell(code, page + 1, self.count(), sheet.name(), file, clock);
                let edge = 24.0 * FINE;
                let count = text.lines().count();
                for (n, line) in text.lines().enumerate().filter(|l| !l.1.is_empty()) {
                    let width = letters.width(face, line);
                    let x = match side {
                        0 => self.margins[0],
                        1 => (self.margins[0] + self.size.0 - self.margins[2] - width as f64) / 2.0,
                        _ => self.size.0 - self.margins[2] - width as f64,
                    };
                    let step = 12.0 * FINE;
                    let y = if foot { self.size.1 - edge - (count - 1 - n) as f64 * step } else { edge + (n as f64 + 0.5) * step };
                    let clip = Box2::new(0, 0, self.size.0 as i32, self.size.1 as i32);
                    out.push(Op::Text { at: [x, y], clip, colour: 0x333333, name: String::new(), size: face.size as f64 / 100.0, bold: false, italic: false, width, text: line.into() });
                }
            }
        }
        out
    }
}

/// The sheet as paper shows it: the grid of the window is none of the paper, and nobody
/// can press the button of a filter there.
pub fn for_paper(sheet: &Sheet) -> Cow<'_, Sheet> {
    if sheet.grid == sheet.paper.grid && sheet.filter.is_none() {
        return Cow::Borrowed(sheet);
    }
    let mut plain = sheet.clone();
    plain.grid = sheet.paper.grid;
    plain.filter = None;
    Cow::Owned(plain)
}

/// The cells to print: chosen ones, or all with content, charts and pictures.
pub(crate) fn extent(sheet: &Sheet, view: &View, styles: &Styles, letters: &dyn Letters) -> Option<Area> {
    if let Some(area) = sheet.paper.area {
        return Some(area);
    }
    let mut area = sheet.used();
    // Colours and lines count too
    for (row, r) in sheet.rows() {
        let looks = |c: &&(u32, libsheet::Cell)| {
            let style = styles.get(c.1.style);
            style.fill.is_some() || style.borders != Default::default()
        };
        if let (Some(first), Some(last)) = (r.cells().iter().find(looks), r.cells().iter().rfind(looks)) {
            let here = Area::new(At::new(row, first.0), At::new(row, last.0));
            area = Some(area.map_or(here, |a| a.with(&here)));
        }
    }
    for here in things(sheet) {
        area = Some(area.map_or(here, |a| a.with(&here)));
    }
    for merged in &sheet.merged {
        if let Some(a) = area.filter(|a| a.common(merged).is_some()) {
            area = Some(a.with(merged));
        }
    }
    let mut area = area?;
    area.first = At::new(0, 0);
    // The last text of a row may be longer than its cell
    let end = view.across.start(area.last.column + 1);
    let mut far = end;
    for (row, r) in sheet.rows().take(5000) {
        let Some((column, cell)) = r.cells().iter().rfind(|c| !c.1.is_blank()) else { continue };
        let style = styles.get(cell.style);
        if let (Value::Text(text), false) = (&cell.value, style.align.wrap || r.hidden || r.filtered || sheet.merged_at(At::new(row, *column)).is_some()) {
            if matches!(style.align.across, libsheet::style::Across::General | libsheet::style::Across::Left) {
                far = far.max(view.across.start(*column) + letters.width(view.face(style, 100), text) as i64 + 2 * view.gap() as i64);
            }
        }
    }
    if far > end {
        area.last.column = view.across.at(far - 1).max(area.last.column);
    }
    Some(area)
}

/// The cells below charts and pictures.
fn things(sheet: &Sheet) -> impl Iterator<Item = Area> + '_ {
    sheet.charts.iter().map(|c| Area::new(c.first.at, c.last.at)).chain(sheet.pictures.iter().map(|p| Area::new(p.first.at, p.last.at)))
}

/// As many as fit on a page each, but at least one.
fn strips(axis: &Axis, first: u32, last: u32, room: i32, repeat: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut from = first;
    while from <= last && out.len() < MOST {
        let repeated = repeat.filter(|r| r.0 < from).map_or(0, |r| axis.start(r.1.min(from - 1) + 1) - axis.start(r.0));
        // Titles that leave no room are left out by `pieces` as well
        let room = (room as i64 - repeated).max(room as i64 / 4);
        let start = axis.start(from);
        if start >= axis.length() {
            // The rest up to the end of the sheet is hidden
            break;
        }
        let mut to = axis.at(start + room).clamp(from, last);
        if axis.start(to + 1) - start > room && to > from {
            to -= 1;
        }
        // Not only hidden ones
        if axis.start(to + 1) > start {
            out.push((from, to));
        }
        from = to + 1;
    }
    out
}

/// The repeated titles, then the strip itself.
fn pieces(first: u32, last: u32, repeat: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if let Some((from, to)) = repeat.filter(|r| r.0 < first) {
        out.push((from, to.min(first - 1)));
    }
    out.push((first, last));
    out
}

/// Codes such as `&P` in the head and foot of XLSX files.
fn spell(code: &str, page: usize, count: usize, sheet: &str, file: &str, clock: (&str, &str)) -> String {
    let mut out = String::new();
    let mut rest = code;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        let after = &rest[at + 1..];
        let Some(c) = after.chars().next() else { return out };
        rest = &after[c.len_utf8()..];
        match c.to_ascii_uppercase() {
            'P' => out += &format!("{page}"),
            'N' => out += &format!("{count}"),
            'D' => out += clock.0,
            'T' => out += clock.1,
            'A' => out += sheet,
            'F' => out += file,
            '&' => out.push('&'),
            // Name of a font, then its size
            '"' => rest = rest.split_once('"').map_or("", |r| r.1),
            'K' => rest = rest.get(6..).unwrap_or(""),
            '0'..='9' => rest = rest.trim_start_matches(|c: char| c.is_ascii_digit()),
            // Bold, italic and the like, and pictures
            _ => {}
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_of_head_and_foot() {
        let say = |code| spell(code, 2, 9, "Costs", "a.xlsx", ("31.12.2026", "20:00"));
        assert_eq!(say("&\"Arial,Bold\"&12Page &P of &N"), "Page 2 of 9");
        assert_eq!(say("&BR&&D &A &F &D &T&"), "R&D Costs a.xlsx 31.12.2026 20:00");
        assert_eq!(say("&K"), "");
    }
}
