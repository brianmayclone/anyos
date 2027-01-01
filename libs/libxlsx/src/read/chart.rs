//! Drawings of a sheet and the charts in them.
use super::{colour::Palette, tag::finite, text, NAMES};
use crate::FORMAT;
use alloc::{format, string::String, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error, Package, Relationship};
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula::read_or_keep, place::{COLUMNS, ROWS}, sheet::Kept, style::Colour, At, Formula, Grammar, SheetId, Workbook};

/// One thing in a drawing: where it is and what it shows, as XML.
pub struct Anchor {
    pub xml: String,
    /// If it is a chart that the workbook knows, with the id of its link
    pub chart: Option<(Chart, String)>,
}

const MOST: usize = 10_000;

/// Everything in the drawing `part` of a sheet.
pub fn anchors(package: &Package, part: &str, book: &Workbook, sheet: SheetId, palette: &Palette) -> Result<Vec<Anchor>, Error> {
    let xml = text(package, part)?;
    let links = package.relationships(part)?;
    let mut reader = Reader::new(&xml, NAMES);
    let mut anchors = Vec::new();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        if tag.key() == ("xdr", "wsDr") {
            continue;
        }
        if anchors.len() == MOST {
            return Err(Error::TooLarge);
        }
        let xml = reader.capture()?;
        let from = Place { package, links: &links, book, sheet, palette };
        // A damaged chart is kept like a picture.
        let mut chart = from.anchor(&xml).unwrap_or(None);
        if let Some((chart, _)) = &mut chart {
            if let Some(kept) = &mut chart.kept {
                kept.name = format!("{part}#{}", anchors.len());
            }
        }
        anchors.push(Anchor { xml, chart });
    }
    Ok(anchors)
}

struct Place<'a> {
    package: &'a Package,
    links: &'a [Relationship],
    book: &'a Workbook,
    sheet: SheetId,
    palette: &'a Palette,
}

/// Calls `visit` for each child of the element that was just started, and skips what it leaves.
fn children(reader: &mut Reader, visit: &mut dyn FnMut(&Tag, &mut Reader) -> Result<(), Error>) -> Result<(), Error> {
    let inside = reader.depth();
    while reader.depth() >= inside {
        if let Event::Start(tag) = reader.next()? {
            visit(&tag, reader)?;
            while reader.depth() > inside {
                reader.next()?;
            }
        }
    }
    Ok(())
}

fn val<'a>(tag: &'a Tag) -> &'a str {
    tag.attr("", "val").unwrap_or("")
}

fn on(tag: &Tag) -> bool {
    !matches!(val(tag), "0" | "false")
}

impl Place<'_> {
    fn anchor(&self, xml: &str) -> Result<Option<(Chart, String)>, Error> {
        let mut reader = Reader::new(xml, NAMES);
        let Event::Start(tag) = reader.next()? else { return Ok(None) };
        let ("xdr", kind @ ("twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor")) = tag.key() else { return Ok(None) };
        let (mut first, mut last, mut size) = (Corner::default(), None, (0, 0));
        let (mut name, mut link) = (String::new(), None);
        children(&mut reader, &mut |tag, reader| {
            match tag.key().1 {
                "from" => first = corner(reader)?,
                "to" => last = Some(corner(reader)?),
                "pos" => first = self.moved(Corner::default(), (length(tag, "x"), length(tag, "y"))),
                "ext" => size = (length(tag, "cx"), length(tag, "cy")),
                "graphicFrame" => {
                    let inside = reader.depth();
                    while reader.depth() >= inside {
                        let Event::Start(tag) = reader.next()? else { continue };
                        match tag.key() {
                            ("xdr", "cNvPr") => name = tag.attr("", "name").unwrap_or("").into(),
                            ("c", "chart") => link = tag.attr("r", "id").map(String::from),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        })?;
        let last = if kind == "twoCellAnchor" { last.unwrap_or(first) } else { self.moved(first, size) };
        let Some(id) = link else { return Ok(None) };
        let Some(part) = self.links.iter().find(|link| link.id == id && !link.external) else { return Ok(None) };
        let Some(mut chart) = self.chart(&text(self.package, &part.target)?)? else { return Ok(None) };
        (chart.name, chart.first, chart.last) = (name, first, last);
        Ok(Some((chart, id)))
    }

    /// The place that is so far to the right and below.
    fn moved(&self, from: Corner, (mut right, mut down): (u32, u32)) -> Corner {
        let mut at = from.at;
        let Some(sheet) = self.book.sheet(self.sheet) else { return from };
        (right, down) = (right.saturating_add(from.right), down.saturating_add(from.down));
        while at.column + 1 < COLUMNS && right >= sheet.width(at.column).max(1) {
            right -= sheet.width(at.column);
            at.column += 1;
        }
        let height = |row| sheet.row(row).and_then(|row| row.height).unwrap_or(sheet.usual_height);
        while at.row + 1 < ROWS && down >= height(at.row).max(1) {
            down -= height(at.row);
            at.row += 1;
        }
        Corner { at, right, down }
    }

    fn formula(&self, text: &str) -> Formula {
        read_or_keep(self.book, self.sheet, text.trim(), Grammar::XLSX)
    }

    /// `None` for kinds of charts that the workbook does not know.
    fn chart(&self, xml: &str) -> Result<Option<Chart>, Error> {
        let mut reader = Reader::new(xml, NAMES);
        let mut found = Found { legend: Legend::None, ..Found::default() };
        let Event::Start(_) = reader.next()? else { return Ok(None) };
        children(&mut reader, &mut |tag, reader| {
            if tag.key() != ("c", "chart") {
                return Ok(());
            }
            children(reader, &mut |tag, reader| match tag.key().1 {
                "title" => {
                    let title = self.title(reader)?;
                    found.automatic = title.is_none();
                    found.title = title;
                    Ok(())
                }
                "plotArea" => self.plot(reader, &mut found),
                "legend" => {
                    found.legend = Legend::Right;
                    children(reader, &mut |tag, _| {
                        if tag.key().1 == "legendPos" {
                            found.legend = match val(tag) {
                                "b" => Legend::Bottom,
                                "t" => Legend::Top,
                                "l" => Legend::Left,
                                _ => Legend::Right,
                            };
                        }
                        Ok(())
                    })
                }
                "view3D" => {
                    found.more = true;
                    Ok(())
                }
                _ => Ok(()),
            })
        })?;
        let Some(kind) = found.kind.filter(|_| found.count == 1 && !found.unknown && !found.series.is_empty() && found.axes.len() <= 2) else { return Ok(None) };
        let (mut across, mut up) = (Axis::default(), Axis::default());
        for (axis, below, categories) in found.axes {
            let is_across = if matches!(kind, Kind::Scatter { .. }) { below } else { categories };
            *(if is_across { &mut across } else { &mut up }) = axis;
        }
        // A title without a text is the name of the only series.
        let title = found.title.or_else(|| found.series.first().filter(|_| found.automatic && found.series.len() == 1).and_then(|series| series.name.clone()));
        Ok(Some(Chart {
            name: String::new(), first: Corner::default(), last: Corner::default(), kind, stack: found.stack, title, series: found.series, across, up,
            legend: found.legend, labels: found.labels,
            kept: Some(Kept { format: FORMAT, name: String::new(), data: if found.more { b"more"[..].into() } else { b""[..].into() } }),
        }))
    }

    /// `None`: a title that the program makes up.
    fn title(&self, reader: &mut Reader) -> Result<Option<Title>, Error> {
        let mut title = None;
        children(reader, &mut |tag, reader| {
            if tag.key().1 == "tx" {
                title = Some(self.name(reader)?);
            }
            Ok(())
        })?;
        Ok(title)
    }

    /// `c:tx`: a cell, or a text with paragraphs.
    fn name(&self, reader: &mut Reader) -> Result<Title, Error> {
        let inside = reader.depth();
        let (mut text, mut cell) = (String::new(), None);
        while reader.depth() >= inside {
            let Event::Start(tag) = reader.next()? else { continue };
            match tag.key() {
                ("c", "f") => cell = Some(self.formula(&reader.text()?)),
                ("c", "strCache") => reader.skip()?,
                ("a", "p") if !text.is_empty() => text.push('\n'),
                ("a", "t") | ("c", "v") => text.push_str(&reader.text()?),
                _ => {}
            }
        }
        Ok(cell.map_or(Title::Text(text), Title::Cell))
    }

    fn plot(&self, reader: &mut Reader, found: &mut Found) -> Result<(), Error> {
        children(reader, &mut |tag, reader| {
            let name = tag.key().1;
            let kind = match name {
                "barChart" | "bar3DChart" => Kind::Columns,
                "lineChart" | "line3DChart" => Kind::Lines,
                "areaChart" | "area3DChart" => Kind::Areas,
                "pieChart" | "pie3DChart" => Kind::Pie,
                "doughnutChart" => Kind::Ring,
                "scatterChart" => Kind::Scatter { lines: true },
                "catAx" | "dateAx" | "valAx" => {
                    let axis = self.axis(reader, name != "valAx", found)?;
                    found.axes.push(axis);
                    return Ok(());
                }
                _ => {
                    found.unknown |= name.ends_with("Chart");
                    return Ok(());
                }
            };
            found.more |= name.contains("3D");
            found.kind = Some(kind);
            found.count += 1;
            children(reader, &mut |tag, reader| {
                match (tag.key().1, found.kind) {
                    ("barDir", _) if val(tag) == "bar" => found.kind = Some(Kind::Bars),
                    ("grouping", _) => found.stack = match val(tag) {
                        "stacked" => Stack::Stacked,
                        "percentStacked" => Stack::Full,
                        _ => Stack::Beside,
                    },
                    ("scatterStyle", Some(_)) if matches!(val(tag), "marker" | "none") => found.kind = Some(Kind::Scatter { lines: false }),
                    ("ser", _) => self.series(reader, found)?,
                    ("dLbls", _) => labels(reader, found)?,
                    _ => {}
                }
                Ok(())
            })
        })
    }

    fn series(&self, reader: &mut Reader, found: &mut Found) -> Result<(), Error> {
        let (mut name, mut values, mut categories, mut colour) = (None, None, None, None);
        children(reader, &mut |tag, reader| {
            match tag.key().1 {
                "tx" => name = Some(self.name(reader)?),
                "val" | "yVal" => values = self.reference(reader)?,
                "cat" | "xVal" => {
                    categories = self.reference(reader)?;
                    // Written into the chart, not in cells
                    found.unknown |= categories.is_none();
                }
                "spPr" | "marker" => {
                    let (own, no_line) = self.look(reader)?;
                    colour = colour.or(own);
                    if let (Some(Kind::Scatter { .. }), true, "spPr") = (found.kind, no_line, tag.key().1) {
                        found.kind = Some(Kind::Scatter { lines: false });
                    }
                }
                "dLbls" => labels(reader, found)?,
                "smooth" => found.more |= on(tag),
                "dPt" | "trendline" | "errBars" | "pictureOptions" => found.more = true,
                _ => {}
            }
            Ok(())
        })?;
        match values {
            Some(values) if found.series.len() < MOST => found.series.push(Series { name, values, categories, colour }),
            _ => found.unknown = true,
        }
        Ok(())
    }

    fn reference(&self, reader: &mut Reader) -> Result<Option<Formula>, Error> {
        let mut formula = None;
        children(reader, &mut |tag, reader| {
            if tag.key().1.ends_with("Ref") {
                children(reader, &mut |tag, reader| {
                    if tag.key() == ("c", "f") {
                        formula = Some(self.formula(&reader.text()?));
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(formula)
    }

    /// The first colour, and whether the line is switched off.
    fn look(&self, reader: &mut Reader) -> Result<(Option<Colour>, bool), Error> {
        let inside = reader.depth();
        let (mut found, mut line, mut no_line) = (None, false, false);
        while reader.depth() >= inside {
            let Event::Start(tag) = reader.next()? else { continue };
            match tag.key() {
                ("a", "ln") => line = true,
                ("a", "noFill") if line => no_line = true,
                ("a", "srgbClr" | "schemeClr") if found.is_none() => found = self.palette.drawn(&tag, reader)?,
                _ => {}
            }
        }
        Ok((found, no_line))
    }

    /// With: is it below or above the chart, does it have categories?
    fn axis(&self, reader: &mut Reader, categories: bool, found: &mut Found) -> Result<(Axis, bool, bool), Error> {
        let mut axis = Axis::default();
        let mut below = false;
        children(reader, &mut |tag, reader| {
            match tag.key().1 {
                "scaling" => children(reader, &mut |tag, _| {
                    match tag.key().1 {
                        "min" => axis.least = finite(tag, "val"),
                        "max" => axis.most = finite(tag, "val"),
                        "logBase" => found.more = true,
                        "orientation" => found.more |= val(tag) == "maxMin",
                        _ => {}
                    }
                    Ok(())
                })?,
                "delete" => axis.hidden = on(tag),
                "axPos" => below = matches!(val(tag), "b" | "t"),
                "majorGridlines" => axis.grid = true,
                "title" => axis.title = match self.title(reader)? {
                    Some(Title::Text(text)) => Some(text),
                    other => {
                        found.more |= other.is_some();
                        None
                    }
                },
                "numFmt" if !matches!(tag.attr("", "sourceLinked"), Some("1" | "true")) => axis.format = tag.attr("", "formatCode").filter(|code| *code != "General").map(String::from),
                _ => {}
            }
            Ok(())
        })?;
        Ok((axis, below, categories))
    }
}

#[derive(Default)]
struct Found {
    kind: Option<Kind>,
    /// Several kinds in one chart are too much.
    count: usize,
    stack: Stack,
    title: Option<Title>,
    automatic: bool,
    series: Vec<Series>,
    axes: Vec<(Axis, bool, bool)>,
    legend: Legend,
    labels: bool,
    /// There is something that the workbook does not know, but the rest is right.
    more: bool,
    /// It would be shown wrong.
    unknown: bool,
}

fn labels(reader: &mut Reader, found: &mut Found) -> Result<(), Error> {
    children(reader, &mut |tag, _| {
        match tag.key().1 {
            "showVal" => found.labels |= on(tag),
            "showCatName" | "showSerName" | "showPercent" => found.more |= on(tag),
            "dLbl" => found.more = true,
            _ => {}
        }
        Ok(())
    })
}

fn length(tag: &Tag, name: &str) -> u32 {
    tag.attr("", name).and_then(|n| n.trim().parse::<i64>().ok()).unwrap_or(0).clamp(0, 1 << 30) as u32
}

fn corner(reader: &mut Reader) -> Result<Corner, Error> {
    let mut corner = Corner::default();
    children(reader, &mut |tag, reader| {
        let name = tag.key().1;
        let number = reader.text()?.trim().parse::<i64>().unwrap_or(0).clamp(0, 1 << 30) as u32;
        match name {
            "col" => corner.at.column = number.min(COLUMNS - 1),
            "colOff" => corner.right = number,
            "row" => corner.at.row = number.min(ROWS - 1),
            "rowOff" => corner.down = number,
            _ => {}
        }
        Ok(())
    })?;
    debug_assert!(At::inside(corner.at));
    Ok(corner)
}
