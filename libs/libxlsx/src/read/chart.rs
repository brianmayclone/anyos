//! Drawings of a sheet and the charts in them.
use super::{colour::Palette, tag::finite, text, NAMES};
use crate::FORMAT;
use alloc::{collections::BTreeMap, format, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error, Package, Relationship};
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula::read_or_keep, picture::{Picture, Stays}, place::{COLUMNS, ROWS}, sheet::Kept, style::Colour, At, Formula, Grammar, SheetId, Workbook};

/// One thing in a drawing: where it is and what it shows, as XML.
pub struct Anchor {
    pub xml: String,
    /// If it is a chart that the workbook knows, with the id of its link
    pub chart: Option<(Chart, String)>,
    pub picture: Option<Picture>,
}

/// What an anchor holds.
enum Thing {
    Chart(Chart, String),
    Picture(Picture),
    Unknown,
}

const MOST: usize = 10_000;

/// The files of pictures by the name of their part. Many pictures can show the same one.
pub type Files = BTreeMap<String, Arc<[u8]>>;

/// Everything in the drawing `part` of a sheet.
/// The files of the pictures come from `files` or go there. Without it they stay empty.
pub fn anchors(package: &Package, part: &str, book: &Workbook, sheet: SheetId, palette: &Palette, mut files: Option<&mut Files>) -> Result<Vec<Anchor>, Error> {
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
        let (mut chart, mut picture) = (None, None);
        match from.anchor(&xml, files.as_deref_mut()).unwrap_or(Thing::Unknown) {
            Thing::Chart(found, link) => chart = Some((found, link)),
            Thing::Picture(found) => picture = Some(found),
            Thing::Unknown => {}
        }
        let name = || format!("{part}#{}", anchors.len());
        if let Some(kept) = chart.as_mut().and_then(|c| c.0.kept.as_mut()).or(picture.as_mut().and_then(|p| p.kept.as_mut())) {
            kept.name = name();
        }
        anchors.push(Anchor { xml, chart, picture });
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
    fn anchor(&self, xml: &str, files: Option<&mut Files>) -> Result<Thing, Error> {
        let mut reader = Reader::new(xml, NAMES);
        let Event::Start(tag) = reader.next()? else { return Ok(Thing::Unknown) };
        let ("xdr", kind @ ("twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor")) = tag.key() else { return Ok(Thing::Unknown) };
        let stays = match (kind, tag.attr("", "editAs")) {
            ("twoCellAnchor", None | Some("twoCell")) => Stays::Cells,
            ("oneCellAnchor", _) | (_, Some("oneCell")) => Stays::Size,
            _ => Stays::Place,
        };
        let (mut first, mut last, mut size) = (Corner::default(), None, (0, 0));
        let (mut name, mut link, mut image) = (String::new(), None, None);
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
                "pic" => image = picture(reader)?,
                _ => {}
            }
            Ok(())
        })?;
        let last = if kind == "twoCellAnchor" { last.unwrap_or(first) } else { self.moved(first, size) };
        let target = |id: &str| self.links.iter().find(|link| link.id == id && !link.external).map(|link| link.target.as_str()).filter(|part| self.package.has(part));
        if let Some(Image { name, link, crop, more }) = image {
            let Some(part) = target(&link) else { return Ok(Thing::Unknown) };
            let data = match files {
                None => Arc::default(),
                Some(files) => match files.get(part) {
                    Some(known) => known.clone(),
                    None => {
                        let data: Arc<[u8]> = self.package.read(part)?.into();
                        files.insert(part.into(), data.clone());
                        data
                    }
                },
            };
            let kept = Some(Kept { format: FORMAT, name: String::new(), data: if more { Arc::from([1]) } else { Arc::default() } });
            return Ok(Thing::Picture(Picture { name, first, last, stays, crop, data, kept }));
        }
        let Some(id) = link else { return Ok(Thing::Unknown) };
        let Some(part) = target(&id) else { return Ok(Thing::Unknown) };
        let Some(mut chart) = self.chart(&text(self.package, part)?)? else { return Ok(Thing::Unknown) };
        (chart.name, chart.first, chart.last) = (name, first, last);
        Ok(Thing::Chart(chart, id))
    }

    fn moved(&self, from: Corner, by: (u32, u32)) -> Corner {
        self.book.sheet(self.sheet).map_or(from, |sheet| sheet.moved(&from, by))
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
                "radarChart" => Kind::Net { filled: false },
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
                    ("radarStyle", _) => found.kind = Some(Kind::Net { filled: val(tag) == "filled" }),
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

struct Image {
    name: String,
    link: String,
    crop: [u32; 4],
    /// It is turned, has a frame, a link or the like
    more: bool,
}

/// What is inside of `xdr:pic`. `None` if it is hidden or not in this file.
fn picture(reader: &mut Reader) -> Result<Option<Image>, Error> {
    let mut image = Image { name: String::new(), link: String::new(), crop: [0; 4], more: false };
    let mut hidden = false;
    let inside = reader.depth();
    while reader.depth() >= inside {
        let Event::Start(tag) = reader.next()? else { continue };
        let is = |name: &str| !matches!(tag.attr("", name), None | Some("" | "0" | "false"));
        match tag.key() {
            ("xdr", "cNvPr") => {
                image.name = tag.attr("", "name").unwrap_or("").into();
                hidden = is("hidden");
                image.more |= is("descr") || is("title");
            }
            ("a", "blip") => {
                image.link = tag.attr("r", "embed").unwrap_or("").into();
                image.more |= tag.attr("r", "link").is_some();
            }
            ("a", "srcRect") => image.crop = ["l", "t", "r", "b"].map(|side| {
                let text = tag.attr("", side).unwrap_or("0").trim();
                // The strict variant writes percent
                let part = text.strip_suffix('%').map_or_else(|| text.parse::<f64>().unwrap_or(0.0), |p| p.parse::<f64>().unwrap_or(0.0) * 1000.0);
                // Less than nothing is room around the picture
                image.more |= part < 0.0;
                part.clamp(0.0, 100_000.0) as u32
            }),
            ("a", "xfrm") => image.more |= ["rot", "flipH", "flipV"].into_iter().any(is),
            ("a", "fillRect") => image.more |= ["l", "t", "r", "b"].into_iter().any(is),
            ("a", "prstGeom") => image.more |= tag.attr("", "prst") != Some("rect"),
            ("xdr", "nvPicPr" | "cNvPicPr" | "blipFill" | "spPr") => {}
            // A line without a filling is not seen
            ("a", "picLocks" | "stretch" | "off" | "ext" | "avLst" | "ln" | "noFill" | "extLst") => {}
            // Notes for the program itself
            (_, "useLocalDpi" | "creationId") => {}
            // Everything else may change how it looks
            _ => image.more = true,
        }
    }
    if image.crop[0] + image.crop[2] >= 100_000 || image.crop[1] + image.crop[3] >= 100_000 {
        image.crop = [0; 4];
    }
    Ok(Some(image).filter(|image| !hidden && !image.link.is_empty()))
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
