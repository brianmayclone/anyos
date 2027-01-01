//! Charts and pictures. Each chart is a document of its own in the package.
use super::{condition::address, styles::Styles, units::{colour, emu}};
use crate::{names::NAMES, number::Formats};
use alloc::{collections::BTreeMap, format, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{self, Event, Reader, Tag}, Error, Package};
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula::Expr, picture::{self, Picture, Stays}, place::Point, style::Colour, At, Formula, SheetId, Workbook};

/// Something that lies on the cells.
pub struct Frame {
    /// The folder of the chart
    folder: String,
    /// The files of the picture. The first one that is known counts.
    images: Vec<String>,
    /// Its graphic style
    style: Option<String>,
    /// It is turned, has a description or the like
    more: bool,
    name: String,
    /// Without a cell it is measured from the corner of the sheet.
    cell: Option<At>,
    place: (u32, u32),
    size: (u32, u32),
    /// Address and place in the cell of its other corner
    end: Option<(String, u32, u32)>,
}

impl Frame {
    /// `None` for what can be neither a chart nor a picture.
    pub fn read(tag: &Tag, reader: &mut Reader, cell: Option<At>) -> Result<Option<Frame>, Error> {
        let length = |space, name| tag.attr(space, name).and_then(emu).unwrap_or(0);
        let mut frame = Frame {
            folder: String::new(),
            images: Vec::new(),
            style: tag.attr("draw", "style-name").map(String::from),
            more: tag.attr("draw", "transform").is_some(),
            name: tag.attr("draw", "name").unwrap_or("").into(),
            cell,
            place: (length("svg", "x"), length("svg", "y")),
            size: (length("svg", "width"), length("svg", "height")),
            end: tag.attr("table", "end-cell-address").map(|end| (end.into(), length("table", "end-x"), length("table", "end-y"))),
        };
        let is_frame = tag.key() == ("draw", "frame");
        let mut other = false;
        let outside = reader.depth() - 1;
        let mut pictures = 0;
        while reader.depth() > outside {
            let tag = match reader.next()? {
                Event::Start(tag) => tag,
                Event::Text(text) => {
                    frame.more |= !text.trim().is_empty();
                    continue;
                }
                _ => continue,
            };
            // Nothing is loaded from outside of the file.
            let link = tag.attr("xlink", "href").map(|link| link.trim_start_matches("./").trim_end_matches('/'));
            let link = link.filter(|link| !link.is_empty() && !link.contains(':') && !link.starts_with(['/', '.']));
            match (tag.key(), link) {
                (("draw", "object"), Some(link)) => frame.folder = link.into(),
                (("draw", "image"), link) => {
                    // The same in several kinds, of which only one is taken over
                    pictures += 1;
                    frame.more |= pictures > 1;
                    frame.images.extend(link.filter(|_| pictures <= 10).map(String::from));
                }
                // Something else with a picture of it
                (("draw", "object-ole" | "plugin" | "applet" | "floating-frame"), _) => other = true,
                (("text", "p"), _) => {}
                _ => frame.more = true,
            }
        }
        Ok(Some(frame).filter(|frame| is_frame && !other && !(frame.folder.is_empty() && frame.images.is_empty())))
    }

    /// The picture, and whether it looks different in the file. Pictures of the same file share it.
    pub fn picture(&self, package: &Package, book: &Workbook, sheet: SheetId, styles: &Styles, files: &mut BTreeMap<String, Option<Arc<[u8]>>>) -> Option<(Picture, bool)> {
        if !self.folder.is_empty() {
            return None;
        }
        let data = self.images.iter().find_map(|name| {
            if let Some(known) = files.get(name) {
                return known.clone();
            }
            // Also what is no picture, so that it is not read for each frame
            let data = package.read(name).ok().filter(|data| picture::kind(data).is_some()).map(Arc::from);
            files.insert(name.clone(), data.clone());
            data
        })?;
        let (first, last) = self.corners(book, sheet);
        let stays = match (self.cell, &self.end) {
            (None, _) => Stays::Place,
            (_, None) => Stays::Size,
            _ => Stays::Cells,
        };
        let more = self.more || self.style.as_ref().and_then(|name| styles.get("graphic", name)).is_some_and(|own| own.changed);
        Some((Picture { name: self.name.clone(), first, last, stays, crop: [0; 4], data, kept: None }, more))
    }

    fn corners(&self, book: &Workbook, sheet: SheetId) -> (Corner, Corner) {
        let moved = |from: Corner, by| book.sheet(sheet).map_or(from, |sheet| sheet.moved(&from, by));
        let first = moved(Corner { at: self.cell.unwrap_or_default(), ..Corner::default() }, self.place);
        let end = self.end.as_ref().and_then(|(end, right, down)| Some(Corner { at: address(book, sheet, end)?.1.first, right: *right, down: *down }));
        let last = end.filter(|end| end.at.row >= first.at.row && end.at.column >= first.at.column).unwrap_or_else(|| moved(first, self.size));
        (first, last)
    }

    /// The chart, and whether it has more than the workbook knows.
    pub fn chart(&self, package: &Package, book: &Workbook, sheet: SheetId) -> Option<(Chart, bool)> {
        let bytes = package.read(&format!("{}/content.xml", self.folder)).ok()?;
        let xml = xml::decode(&bytes).ok()?;
        let (mut chart, more) = read(&xml, book, sheet).ok()??;
        chart.name = self.name.clone();
        (chart.first, chart.last) = self.corners(book, sheet);
        Some((chart, more))
    }
}

/// Attributes of a style, by namespace and name
type Look = BTreeMap<(String, String), String>;

#[derive(Default)]
struct Looks {
    all: BTreeMap<String, Look>,
    formats: Formats,
}

impl Looks {
    fn get(&self, style: Option<&str>, space: &str, name: &str) -> Option<&str> {
        self.all.get(style?)?.get(&(space.into(), name.into())).map(String::as_str)
    }
    fn on(&self, style: Option<&str>, name: &str) -> bool {
        self.get(style, "chart", name) == Some("true")
    }
}

fn read(xml: &str, book: &Workbook, sheet: SheetId) -> Result<Option<(Chart, bool)>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut looks = Looks::default();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("office", "document-content" | "automatic-styles" | "body" | "chart") => {}
            ("style", "style") => {
                let mut look = Look::new();
                look.extend(tag.attr("style", "data-style-name").map(|name| (("style".into(), "data-style-name".into()), name.into())));
                let outside = reader.depth() - 1;
                while reader.depth() > outside {
                    if let Event::Start(part) = reader.next()? {
                        look.extend(part.attrs.iter().map(|attr| ((attr.key.0.into(), attr.key.1.into()), attr.value.clone().into_owned())));
                    }
                }
                if looks.all.len() < 10_000 {
                    looks.all.insert(tag.attr("style", "name").unwrap_or("").into(), look);
                }
            }
            ("chart", "chart") => return chart(&tag, &mut reader, &looks, book, sheet),
            _ => {
                if !looks.formats.read(&tag, &mut reader)? {
                    reader.skip()?;
                }
            }
        }
    }
    Ok(None)
}

/// A reference that stays when the chart is moved.
fn reference(book: &Workbook, sheet: SheetId, text: Option<&str>) -> Option<Formula> {
    let (sheet, area) = address(book, sheet, text?)?;
    let point = |at| Point { at, fixed_row: true, fixed_column: true };
    Some(Formula::new(if area.count() == 1 { Expr::Cell(Some(sheet), point(area.first)) } else { Expr::Area(Some(sheet), point(area.first), point(area.last)) }))
}

fn texts(reader: &mut Reader) -> Result<String, Error> {
    let mut text = super::text::Text::default();
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        if matches!(&reader.next()?, Event::Start(tag) if tag.key() == ("text", "p")) {
            text.paragraph(reader)?;
        }
    }
    Ok(text.all)
}

fn chart(tag: &Tag, reader: &mut Reader, looks: &Looks, book: &Workbook, sheet: SheetId) -> Result<Option<(Chart, bool)>, Error> {
    let class = tag.attr("chart", "class").unwrap_or("");
    let mut kind = match class.strip_prefix("chart:").unwrap_or(class) {
        "bar" => Kind::Columns,
        "line" => Kind::Lines,
        "area" => Kind::Areas,
        "circle" => Kind::Pie,
        "ring" => Kind::Ring,
        "scatter" => Kind::Scatter { lines: true },
        "radar" => Kind::Net { filled: false },
        "filled-radar" => Kind::Net { filled: true },
        _ => return Ok(None),
    };
    let scatter = matches!(kind, Kind::Scatter { .. });
    let (mut title, mut legend, mut stack, mut labels, mut more) = (None, Legend::None, Stack::Beside, false, false);
    let (mut across, mut up) = (Axis::default(), Axis::default());
    let mut series: Vec<Series> = Vec::new();
    let (mut categories, mut domain) = (None, None);
    // The axis whose parts come now
    let mut up_now = false;
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let style = tag.attr("chart", "style-name");
        let axis = if up_now { &mut up } else { &mut across };
        match tag.key() {
            ("chart", "title") if reader.depth() == outside + 2 => {
                let cell = reference(book, sheet, tag.attr("table", "cell-range"));
                let text = texts(reader)?;
                title = Some(cell.map_or(Title::Text(text), Title::Cell));
            }
            ("chart", "title") => axis.title = Some(texts(reader)?),
            ("chart", "subtitle" | "footer") => {
                more = true;
                reader.skip()?;
            }
            ("chart", "legend") => legend = match tag.attr("chart", "legend-position") {
                Some("bottom") => Legend::Bottom,
                Some("top") => Legend::Top,
                Some("start") => Legend::Left,
                _ => Legend::Right,
            },
            ("chart", "plot-area") => {
                if kind == Kind::Columns && looks.on(style, "vertical") {
                    kind = Kind::Bars;
                }
                if looks.on(style, "percentage") {
                    stack = Stack::Full;
                } else if looks.on(style, "stacked") {
                    stack = Stack::Stacked;
                }
                if stack != Stack::Beside && matches!(kind, Kind::Net { .. }) {
                    return Ok(None);
                }
                labels = shows_numbers(looks, style);
                more |= looks.on(style, "three-dimensional");
            }
            ("chart", "axis") => {
                if tag.attr("chart", "name").is_some_and(|name| name.starts_with("secondary")) {
                    return Ok(None);
                }
                up_now = tag.attr("chart", "dimension") == Some("y");
                let axis = if up_now { &mut up } else { &mut across };
                let limit = |name| looks.get(style, "chart", name).and_then(|n| n.parse::<f64>().ok()).filter(|n| n.is_finite());
                (axis.least, axis.most) = (limit("minimum"), limit("maximum"));
                axis.hidden = looks.get(style, "chart", "visible") == Some("false");
                // In pies and nets this only says on which side the second value is
                let turns = matches!(kind, Kind::Pie | Kind::Ring) || matches!(kind, Kind::Net { .. }) && !up_now;
                more |= looks.on(style, "logarithmic") || (looks.on(style, "reverse-direction") && !turns);
                if !looks.on(style, "link-data-style-to-source") {
                    axis.format = looks.get(style, "style", "data-style-name").map(|name| looks.formats.code(name)).filter(|code| code != "General");
                }
            }
            ("chart", "grid") if tag.attr("chart", "class") != Some("minor") => axis.grid = true,
            ("chart", "categories") => categories = reference(book, sheet, tag.attr("table", "cell-range-address")),
            ("chart", "series") => {
                // LibreOffice calls the parts of a ring circles.
                let same = |own: &str| own == class || (kind == Kind::Ring && own == "chart:circle");
                if tag.attr("chart", "class").is_some_and(|own| !same(own)) || series.len() == 10_000 {
                    return Ok(None);
                }
                let Some(values) = reference(book, sheet, tag.attr("chart", "values-cell-range-address")) else { return Ok(None) };
                let filled = matches!(kind, Kind::Columns | Kind::Bars | Kind::Areas | Kind::Pie | Kind::Ring | Kind::Net { filled: true });
                let no_line = looks.get(style, "draw", "stroke") == Some("none");
                let own = if filled || no_line { ("draw", "fill-color") } else { ("svg", "stroke-color") };
                let own = looks.get(style, own.0, own.1).and_then(colour).map(Colour::rgb);
                if scatter && no_line {
                    kind = Kind::Scatter { lines: false };
                }
                labels |= shows_numbers(looks, style);
                series.push(Series { name: reference(book, sheet, tag.attr("chart", "label-cell-address")).map(Title::Cell), values, categories: None, colour: own });
            }
            ("chart", "domain") => {
                // The x values of the first series count for all that have none.
                let own = reference(book, sheet, tag.attr("table", "cell-range-address"));
                domain = domain.or_else(|| own.clone());
                if let Some(last) = series.last_mut() {
                    last.categories = own;
                }
            }
            ("chart", "regression-curve" | "error-indicator" | "mean-value" | "data-label") => {
                more = true;
                reader.skip()?;
            }
            ("table", "table") => reader.skip()?,
            _ => {}
        }
    }
    if series.is_empty() {
        return Ok(None);
    }
    let usual = if scatter { domain } else { categories };
    series.iter_mut().filter(|one| one.categories.is_none()).for_each(|one| one.categories = usual.clone());
    Ok(Some((Chart { name: String::new(), first: Corner::default(), last: Corner::default(), kind, stack, title, series, across, up, legend, labels, kept: None }, more)))
}

fn shows_numbers(looks: &Looks, style: Option<&str>) -> bool {
    matches!(looks.get(style, "chart", "data-label-number"), Some("value" | "value-and-percentage"))
}
