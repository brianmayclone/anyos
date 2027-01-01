//! The charts of a sheet over its cells.
use crate::{frame::{brightness, Box2, Face, Frame, Letters}, paint::{Colours, Extras}, view::{Part, View}};
use libchart::{Measure, Shape};
use libsheet::{chart::{Chart, Corner}, picture::Picture, Area, At, Sheet};

/// What of a chart lies under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Inside,
    /// A corner that can be pulled: right and bottom, or not
    Corner { right: bool, bottom: bool },
}

struct Wide<'a>(&'a dyn Letters);

fn face(size: f64, bold: bool) -> Face<'static> {
    Face { name: "", size: (size * 100.0) as u32, bold, italic: false }
}
impl Measure for Wide<'_> {
    fn width(&self, text: &str, size: f64, bold: bool) -> f64 {
        self.0.width(face(size, bold), text) as f64
    }
}

/// The shapes for a place in pixels.
fn shapes(frame: &Frame, chart: &Chart, data: &libchart::Data, b: Box2, one: f64, colours: &Colours) -> alloc::vec::Vec<Shape> {
    let usual = if brightness(colours.paper) < 128 { libchart::Colours::DARK } else { libchart::Colours::LIGHT };
    let colours = libchart::Colours { paper: colours.paper & 0xff_ffff, ink: colours.ink & 0xff_ffff, quiet: colours.quiet & 0xff_ffff, grid: colours.grid & 0xff_ffff, ..usual };
    libchart::draw(chart, data, (b.width() as f64, b.height() as f64), one, &colours, &Wide(frame.letters))
}

/// `clip` limits what is painted, `b` is where the whole chart lies.
pub fn draw(frame: &mut Frame, chart: &Chart, data: &libchart::Data, b: Box2, clip: Box2, one: f64, colours: &Colours) {
    let clip = clip.common(&b);
    frame.fill(clip, colours.paper);
    let (x, y) = (b.left as f64, b.top as f64);
    for shape in shapes(frame, chart, data, b, one, colours) {
        match shape {
            Shape::Fill { mut points, colour, alpha } => {
                points.iter_mut().for_each(|p| *p = [p[0] + x, p[1] + y]);
                frame.polygon(&points, clip, colour, alpha);
            }
            Shape::Text { at, size, bold, colour, text } => {
                let face = face(size, bold);
                let top = at[1] + y - frame.letters.ascent(face) as f64;
                frame.text(((at[0] + x + 0.5) as i32, (top + 0.5) as i32), clip, colour, face, &text);
            }
        }
    }
}

pub(crate) fn paint(frame: &mut Frame, view: &View, sheet: &Sheet, colours: &Colours, extras: &Extras, part: &Part) {
    let line = view.point();
    for (n, (chart, data)) in sheet.charts.iter().zip(extras.charts.iter()).enumerate() {
        let chosen = extras.chart.filter(|c| c.0 == n);
        let b = match chosen {
            Some((_, Some(pulled))) => pulled,
            _ => view.lies(&chart.first, &chart.last, part),
        };
        if b.grown(4 * line).common(&part.clip).is_empty() {
            continue;
        }
        draw(frame, chart, data, b, part.clip, view.unit(), colours);
        frame.outline(b, part.clip, line, colours.grid);
        if chosen.is_some() {
            mark(frame, view, b, colours, part);
        }
    }
}

/// The line and the corners of what is selected.
pub(crate) fn mark(frame: &mut Frame, view: &View, b: Box2, colours: &Colours, part: &Part) {
    let line = view.point();
    frame.outline(b.grown(line), part.clip, 2 * line, colours.accent);
    for grip in grips(view, b) {
        frame.fill(grip.grown(line).common(&part.clip), colours.paper);
        frame.fill(grip.common(&part.clip), colours.accent);
    }
}

/// Left top, right top, left bottom, right bottom.
fn grips(view: &View, b: Box2) -> [Box2; 4] {
    let half = view.pixels(12700 * 3).max(3);
    [(b.left, b.top), (b.right, b.top), (b.left, b.bottom), (b.right, b.bottom)].map(|(x, y)| Box2::new(x - half, y - half, x + half, y + half))
}

impl View {
    /// Pixels for 1/96 inch.
    pub fn unit(&self) -> f64 {
        self.pixels(9525 * 1000) as f64 / 1000.0
    }
    fn moves(&self, part: &Part) -> (bool, bool) {
        let (x, y) = self.frozen_end();
        (part.clip.left >= x, part.clip.top >= y)
    }
    /// Where a chart lies, as one part of the window shows it.
    pub fn chart(&self, chart: &Chart, part: &Part) -> Box2 {
        self.lies(&chart.first, &chart.last, part)
    }
    pub(crate) fn lies(&self, first: &Corner, last: &Corner, part: &Part) -> Box2 {
        let (across, down) = self.moves(part);
        let corner = |c: &Corner| {
            let inside = |axis: &crate::Axis, index: u32, emu: u32| axis.start(index) + if emu == 0 { 0 } else { self.pixels(emu) as i64 }.min(axis.size(index) as i64);
            let x = self.head.0 as i64 + inside(&self.across, c.at.column, c.right) - if across { self.scroll.0 } else { 0 };
            let y = self.head.1 as i64 + inside(&self.down, c.at.row, c.down) - if down { self.scroll.1 } else { 0 };
            (x.clamp(-30_000_000, 30_000_000) as i32, y.clamp(-30_000_000, 30_000_000) as i32)
        };
        let ((left, top), (right, bottom)) = (corner(first), corner(last));
        Box2::new(left, top, right, bottom)
    }
    /// The corner of a chart for a place in the part that scrolls.
    pub fn corner(&self, x: i32, y: i32) -> Corner {
        let one = |axis: &crate::Axis, place: i64| {
            let place = place.max(0);
            let index = axis.at(place);
            (index, self.emu((place - axis.start(index)) as i32))
        };
        let (column, right) = one(&self.across, x as i64 - self.head.0 as i64 + self.scroll.0);
        let (row, down) = one(&self.down, y as i64 - self.head.1 as i64 + self.scroll.1);
        Corner { at: At::new(row, column), right, down }
    }
    /// The corners of a chart after its sides moved by pixels: left, top, right, bottom.
    /// At the edge of the sheet a chart stops and keeps its size.
    pub fn pulled(&self, chart: &Chart, by: [i32; 4]) -> (Corner, Corner) {
        self.pulled_corners(&chart.first, &chart.last, by)
    }
    /// The same for a picture.
    pub fn pulled_picture(&self, one: &Picture, by: [i32; 4]) -> (Corner, Corner) {
        self.pulled_corners(&one.first, &one.last, by)
    }
    fn pulled_corners(&self, first: &Corner, last: &Corner, by: [i32; 4]) -> (Corner, Corner) {
        let start = |axis: &crate::Axis, index: u32, emu: u32| (axis.start(index) + (self.pixels(emu) as i64 * (emu > 0) as i64).min(axis.size(index) as i64)).min(i32::MAX as i64) as i32;
        let (x, y) = (start(&self.across, first.at.column, first.right), start(&self.down, first.at.row, first.down));
        let stop = |by: i32, other: i32, room: i32| if by == other { by.max(-room) } else { by };
        let by = [stop(by[0], by[2], x), stop(by[1], by[3], y), stop(by[2], by[0], x), stop(by[3], by[1], y)];
        let one = |axis: &crate::Axis, index: u32, emu: u32, by: i32| {
            let inside = if by == 0 { return (index, emu) } else { self.pixels(emu) as i64 }.min(axis.size(index) as i64);
            let place = (axis.start(index) + inside * (emu > 0) as i64 + by as i64).max(0);
            let index = axis.at(place);
            (index, self.emu((place - axis.start(index)) as i32))
        };
        let corner = |c: &Corner, x: i32, y: i32| {
            let ((column, right), (row, down)) = (one(&self.across, c.at.column, c.right, x), one(&self.down, c.at.row, c.down, y));
            Corner { at: At::new(row, column), right, down }
        };
        (corner(first, by[0], by[1]), corner(last, by[2], by[3]))
    }
    /// The uppermost chart under the pointer. Grips count only for the one that is selected.
    pub fn chart_at(&self, sheet: &Sheet, x: i32, y: i32, chosen: Option<usize>) -> Option<(usize, Grip, Box2)> {
        self.thing_at(&|n| sheet.charts.get(n).map(|c| (&c.first, &c.last)), sheet.charts.len(), x, y, chosen)
    }
    /// The same for pictures. Charts lie over them.
    pub fn picture_at(&self, sheet: &Sheet, x: i32, y: i32, chosen: Option<usize>) -> Option<(usize, Grip, Box2)> {
        self.thing_at(&|n| sheet.pictures.get(n).map(|p| (&p.first, &p.last)), sheet.pictures.len(), x, y, chosen)
    }
    fn thing_at<'a>(&self, corners: &dyn Fn(usize) -> Option<(&'a Corner, &'a Corner)>, count: usize, x: i32, y: i32, chosen: Option<usize>) -> Option<(usize, Grip, Box2)> {
        let part = self.parts().into_iter().find(|p| p.clip.contains(x, y))?;
        let place = |n: usize| corners(n).map(|c| self.lies(c.0, c.1, &part));
        if let Some((n, b)) = chosen.and_then(|n| Some((n, place(n)?))) {
            if let Some(grip) = grips(self, b).iter().position(|g| g.grown(self.point() * 2).contains(x, y)) {
                return Some((n, Grip::Corner { right: grip % 2 == 1, bottom: grip > 1 }, b));
            }
        }
        (0..count).rev().filter_map(|n| Some((n, Grip::Inside, place(n)?))).find(|c| c.2.contains(x, y))
    }
    /// Where a picture lies, as one part of the window shows it.
    pub fn picture(&self, one: &Picture, part: &Part) -> Box2 {
        self.lies(&one.first, &one.last, part)
    }
    /// A free place for a new chart: right of an area, or below it where the window ends.
    pub fn beside(&self, area: Area) -> (Corner, Corner) {
        let b = self.place(area);
        let (gap, width, height) = (self.pixels(9525 * 16), self.pixels(9525 * 440), self.pixels(9525 * 280));
        let (x, y) = if b.right + gap + width <= self.size.0 { (b.right + gap, b.top) } else { (b.left + gap, b.bottom + gap) };
        let top = y.max(self.frozen_end().1);
        (self.corner(x, top), self.corner(x + width, top + height))
    }
}
