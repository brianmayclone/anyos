//! Charts inside of a sheet. Their records are in groups between `BEGIN` and `END`.
use crate::{formula, record::Data, text, workbook::Common, Error};
use alloc::{string::String, vec::Vec};
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula::read_or_keep, style::Colour, At, Formula, Grammar, Sheet, SheetId, Workbook};

const SERIES: u16 = 0x1003;
const TEXT: u16 = 0x1025;
const AXIS: u16 = 0x101D;

/// What a title or a series says: a text or a cell.
#[derive(Default)]
struct Said {
    text: Option<String>,
    cell: Option<Formula>,
}

impl Said {
    fn title(self) -> Option<Title> {
        self.cell.map(Title::Cell).or_else(|| self.text.filter(|text| !text.is_empty()).map(Title::Text))
    }
}

#[derive(Default)]
struct One {
    name: Said,
    values: Option<Formula>,
    categories: Option<Formula>,
    line: Option<Colour>,
    fill: Option<Colour>,
    point: Option<Colour>,
    no_line: bool,
    /// A trend or error bars, not values of its own
    extra: bool,
}

/// A chart while it is read.
#[derive(Default)]
pub struct Reading {
    pub first: Corner,
    pub last: Corner,
    /// The records whose groups are open
    open: Vec<u16>,
    before: u16,
    kinds: Vec<(Kind, Stack)>,
    /// A kind that the workbook does not have
    other: bool,
    more: bool,
    series: Vec<One>,
    said: Said,
    /// What the text that is open belongs to
    owner: u16,
    title: Option<Title>,
    names: [Option<String>; 2],
    axes: [Option<Axis>; 2],
    axis: usize,
    legend: Option<Legend>,
    labels: bool,
    /// The look is that of a whole series, not of one point.
    whole: bool,
}

/// Where the box of a chart is. The drawing before it has all boxes in one list.
pub fn place(drawing: &[u8], sheet: &Sheet) -> Option<(Corner, Corner)> {
    let (mut at, mut found) = (0, None);
    while let Some(head) = drawing.get(at..at + 8) {
        let (kind, length) = (u16::from_le_bytes([head[2], head[3]]), u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize);
        at += 8;
        // Groups are only heads, their content follows like all else.
        if head[0] & 15 == 15 {
            continue;
        }
        if kind == 0xF010 {
            found = drawing.get(at..at + 18);
        }
        at = at.checked_add(length)?;
    }
    let mut data = Data::new(found?);
    data.skip(2).ok()?;
    let mut corner = || {
        let (column, right, row, down) = (data.u16().ok()?, data.u16().ok()?, data.u16().ok()?, data.u16().ok()?);
        let at = At::new(row.into(), u32::from(column).min(255));
        let height = sheet.row(at.row).and_then(|row| row.height).unwrap_or(sheet.usual_height);
        let part = |size: u32, part: u16, whole: u64| (u64::from(size) * u64::from(part) / whole).min(size.into()) as u32;
        Some(Corner { at, right: part(sheet.width(at.column), right, 1024), down: part(height, down, 256) })
    };
    let (first, last) = (corner()?, corner()?);
    (last.at.row >= first.at.row && last.at.column >= first.at.column).then_some((first, last))
}

impl Reading {
    pub fn new((first, last): (Corner, Corner)) -> Self {
        Reading { first, last, whole: true, ..Reading::default() }
    }

    fn inside(&self, group: u16) -> bool {
        self.open.contains(&group)
    }

    pub fn record(&mut self, kind: u16, data: &mut Data, book: &Workbook, sheet: SheetId, common: &mut Common) -> Result<(), Error> {
        match kind {
            0x1033 => {
                if self.open.len() == 64 {
                    return Err(Error::Damaged);
                }
                self.open.push(self.before);
            }
            0x1034 => {
                if self.open.pop() == Some(TEXT) {
                    self.end_of_text();
                }
            }
            SERIES => {
                if self.series.len() == 10_000 {
                    return Err(Error::Damaged);
                }
                self.series.push(One::default());
                self.whole = true;
            }
            TEXT => (self.said, self.owner) = (Said::default(), 0),
            0x1027 => self.owner = data.u16()?,
            0x1051 => self.source(data, book, sheet, common)?,
            0x100D => {
                data.skip(2)?;
                let text = text::short(data)?;
                let said = if self.inside(TEXT) { Some(&mut self.said) } else { self.series.last_mut().map(|one| &mut one.name) };
                if let Some(said) = said {
                    said.text = Some(text);
                }
            }
            0x1006 => self.whole = data.u16()? == 0xFFFF,
            0x1007 | 0x100A => self.colour(kind, data, common)?,
            0x1009 if self.whole && self.inside(SERIES) => {
                data.skip(10)?;
                let (flags, colour) = (data.u16()?, data.u16()?);
                if let Some(one) = self.series.last_mut().filter(|_| flags & 1 == 0) {
                    one.point = common.styles.colour(colour);
                }
            }
            0x100C => self.labels |= data.u16()? & 1 != 0,
            0x104A => {
                self.more = true;
                self.series.iter_mut().rev().take(1).for_each(|one| one.extra = true);
            }
            AXIS => {
                self.axis = usize::from(data.u16()?);
                if let Some(axis) = self.axes.get_mut(self.axis) {
                    *axis = Some(Axis::default());
                }
            }
            // No numbers beside the axis
            0x101E => {
                data.skip(2)?;
                let hidden = data.u8()? == 0;
                if let Some(axis) = self.axis() {
                    axis.hidden = hidden;
                }
            }
            0x101F if self.inside(AXIS) => {
                let (least, most) = (data.f64()?, data.f64()?);
                data.skip(24)?;
                let flags = data.u16()?;
                self.more |= flags & 0x60 != 0;
                if let Some(axis) = self.axis() {
                    axis.least = (flags & 1 == 0).then_some(least);
                    axis.most = (flags & 2 == 0).then_some(most);
                }
            }
            0x104E if self.inside(AXIS) => {
                let format = common.styles.format(data.u16()?);
                if let Some(axis) = self.axis() {
                    axis.format = Some(format.as_ref().into()).filter(|format: &String| format != "General");
                }
            }
            0x1021 => {
                let grid = data.u16()? == 1;
                if let Some(axis) = self.axis() {
                    axis.grid |= grid;
                }
            }
            0x1015 => {
                data.skip(16)?;
                self.legend = Some(match data.u8()? {
                    0 => Legend::Bottom,
                    2 => Legend::Top,
                    4 => Legend::Left,
                    _ => Legend::Right,
                });
            }
            // The second pair of axes
            0x1041 => self.other |= data.u16()? != 0,
            0x103A => self.more = true,
            0x1017 => {
                data.skip(4)?;
                let flags = data.u16()?;
                self.kinds.push((if flags & 1 != 0 { Kind::Bars } else { Kind::Columns }, stack(flags >> 1)));
            }
            0x1018 => self.kinds.push((Kind::Lines, stack(data.u16()?))),
            0x101A => self.kinds.push((Kind::Areas, stack(data.u16()?))),
            0x1019 => {
                data.skip(2)?;
                self.kinds.push((if data.u16()? > 0 { Kind::Ring } else { Kind::Pie }, Stack::Beside));
            }
            0x101B => {
                data.skip(4)?;
                self.other |= data.u16()? & 1 != 0;
                self.kinds.push((Kind::Scatter { lines: true }, Stack::Beside));
            }
            0x103E => self.kinds.push((Kind::Net { filled: false }, Stack::Beside)),
            0x1040 => self.kinds.push((Kind::Net { filled: true }, Stack::Beside)),
            0x103F | 0x1061 => self.other = true,
            _ => {}
        }
        if kind != 0x1033 {
            self.before = kind;
        }
        Ok(())
    }

    fn axis(&mut self) -> Option<&mut Axis> {
        self.axes.get_mut(self.axis)?.as_mut()
    }

    /// Where a name or values come from.
    fn source(&mut self, data: &mut Data, book: &Workbook, sheet: SheetId, common: &mut Common) -> Result<(), Error> {
        let (part, kind) = (data.u8()?, data.u8()?);
        data.skip(4)?;
        let size = data.u16()?;
        if kind != 2 || size == 0 {
            return Ok(());
        }
        let text = formula::text(data.take(size.into())?, &mut Data::new(&[]), At::default(), &mut common.names)?;
        let formula = text.map(|text| read_or_keep(book, sheet, &text, Grammar::XLSX)).filter(|formula| formula.tree().is_some_and(|tree| tree.area().is_some()));
        if self.inside(TEXT) {
            self.said.cell = formula;
        } else if let Some(one) = self.series.last_mut().filter(|_| self.open.contains(&SERIES)) {
            match part {
                0 => one.name.cell = formula,
                1 => one.values = formula,
                2 => one.categories = formula,
                _ => {}
            }
        }
        Ok(())
    }

    /// The colour of a line or a filled part of a series.
    fn colour(&mut self, kind: u16, data: &mut Data, common: &Common) -> Result<(), Error> {
        let rgb = data.take(4)?;
        let rgb = Colour::rgb(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]));
        if kind == 0x100A {
            data.skip(4)?;
        }
        let pattern = data.u16()?;
        if kind == 0x1007 {
            data.skip(2)?;
        }
        let flags = data.u16()?;
        let colour = data.u16().ok().and_then(|number| common.styles.colour(number)).unwrap_or(rgb);
        if !self.whole || !self.inside(SERIES) {
            return Ok(());
        }
        if let Some(one) = self.series.last_mut().filter(|_| flags & 1 == 0) {
            if kind == 0x1007 {
                one.no_line = pattern == 5;
                one.line = Some(colour);
            } else {
                one.fill = Some(colour).filter(|_| pattern > 0);
            }
        }
        Ok(())
    }

    fn end_of_text(&mut self) {
        let said = core::mem::take(&mut self.said);
        match self.owner {
            1 => self.title = said.title(),
            2 => self.names[1] = said.text,
            3 => self.names[0] = said.text,
            _ => {}
        }
    }

    /// The chart, and whether it had more than the workbook knows. `None` for kinds that it does not know.
    pub fn finish(self) -> Option<(Chart, bool)> {
        let [(mut kind, stack)] = self.kinds[..] else { return None };
        if self.other {
            return None;
        }
        let scatter = matches!(kind, Kind::Scatter { .. });
        let real = || self.series.iter().filter(|one| !one.extra);
        if scatter && real().all(|one| one.no_line) {
            kind = Kind::Scatter { lines: false };
        }
        let lines = matches!(kind, Kind::Lines | Kind::Scatter { lines: true } | Kind::Net { filled: false });
        let first = real().find_map(|one| one.categories.clone());
        let mut series = Vec::new();
        for one in self.series.into_iter().filter(|one| !one.extra) {
            let colour = if lines { one.line } else { if scatter { one.point } else { one.fill } };
            series.push(Series { name: one.name.title(), values: one.values?, categories: one.categories.or_else(|| first.clone()), colour });
        }
        if series.is_empty() {
            return None;
        }
        let round = matches!(kind, Kind::Pie | Kind::Ring);
        let [across, up] = self.axes;
        // An axis that was deleted is not in the file.
        let axis = |axis: Option<Axis>, title| Axis { hidden: !round && axis.as_ref().is_none_or(|axis| axis.hidden), title, ..axis.unwrap_or_default() };
        let [across_name, up_name] = self.names;
        Some((
            Chart {
                name: String::new(),
                first: self.first,
                last: self.last,
                kind,
                stack,
                title: self.title,
                series,
                across: axis(across, across_name),
                up: axis(up, up_name),
                legend: self.legend.unwrap_or(Legend::None),
                labels: self.labels,
                kept: None,
            },
            self.more,
        ))
    }
}

fn stack(flags: u16) -> Stack {
    match flags & 3 {
        0 => Stack::Beside,
        1 => Stack::Stacked,
        _ => Stack::Full,
    }
}
