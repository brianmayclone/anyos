//! A chart: its frame in the sheet and its own document.
use super::{address, number, points, root, styles::colour};
use crate::number as formats;
use alloc::{format, string::String, vec::Vec};
use libopc::xml::Writer;
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Stack, Title}, picture::Picture, Area, Formula, Sheet, Value, Workbook};

/// The colours of a series without one, those that `libchart` shows on white paper
const COLOURS: [u32; 8] = [0x257DE0, 0xF47230, 0x00B894, 0xF2A600, 0xEE7FAC, 0x008A17, 0x6A4CE2, 0xEC4647];

/// Width and height in EMU
fn size(first: Corner, last: Corner, sheet: &Sheet) -> (u32, u32) {
    let height = |row| sheet.row(row).and_then(|row| row.height).unwrap_or(sheet.usual_height);
    let sum = |lengths: &mut dyn Iterator<Item = u32>, from: u32, to: u32| lengths.take(10_000).fold(0u32, |sum, one| sum.saturating_add(one)).saturating_add(to).saturating_sub(from).max(9525);
    (sum(&mut (first.at.column..last.at.column).map(|column| sheet.width(column)), first.right, last.right), sum(&mut (first.at.row..last.at.row).map(height), first.down, last.down))
}

/// What lies on the cells, in the cell where it begins.
pub enum Thing<'a> {
    /// With the number of its folder
    Chart(&'a Chart, usize),
    /// With the name of its file
    Picture(&'a Picture, String),
}

/// The element for it.
pub fn frame(out: &mut Writer, thing: &Thing, sheet: &Sheet, book: &Workbook) {
    let (name, first, last) = match thing {
        Thing::Chart(chart, _) => (&chart.name, chart.first, chart.last),
        Thing::Picture(one, _) => (&one.name, one.first, one.last),
    };
    let (width, height) = size(first, last, sheet);
    out.start("draw:frame");
    if !name.is_empty() {
        out.attr("draw:name", name);
    }
    for (name, length) in [("svg:x", first.right), ("svg:y", first.down), ("svg:width", width), ("svg:height", height)] {
        out.attr(name, &points(length));
    }
    out.attr("draw:style-name", "chart");
    // Other programs choose the height of automatic rows themselves. An end in a cell would
    // then change the size of the chart, and counts more than its size.
    if (first.at.row..=last.at.row).take(10_000).all(|row| sheet.row(row).is_some_and(|row| row.height.is_some())) {
        out.attr("table:end-x", &points(last.right));
        out.attr("table:end-y", &points(last.down));
        out.attr("table:end-cell-address", &address(book, sheet.id(), Area::cell(last.at), false));
    }
    let (element, link) = match thing {
        Thing::Chart(_, number) => ("draw:object", format!("./Object {number}")),
        Thing::Picture(_, file) => ("draw:image", file.clone()),
    };
    out.empty(element, &[("xlink:href", &link), ("xlink:type", "simple"), ("xlink:show", "embed"), ("xlink:actuate", "onLoad")]);
    out.end();
}

/// Several lines in one paragraph, because LibreOffice puts paragraphs side by side.
fn title(out: &mut Writer, text: &str) {
    out.start("text:p");
    for (place, line) in text.split('\n').enumerate() {
        if place > 0 {
            out.empty("text:line-break", &[]);
        }
        out.text(line);
    }
    out.end();
}

fn reference(formula: &Formula, book: &Workbook) -> Option<String> {
    let (sheet, area) = formula.tree()?.area()?;
    Some(address(book, sheet?, area, true))
}

struct Style<'a> {
    name: &'a str,
    format: Option<&'a str>,
    chart: Vec<(&'a str, String)>,
    graphic: Vec<(&'a str, String)>,
}

impl Style<'_> {
    fn write(&self, out: &mut Writer) {
        out.start("style:style");
        out.attr("style:name", self.name);
        out.attr("style:family", "chart");
        if let Some(format) = self.format {
            out.attr("style:data-style-name", format);
        }
        for (element, attrs) in [("style:chart-properties", &self.chart), ("style:graphic-properties", &self.graphic)] {
            if !attrs.is_empty() {
                out.start(element);
                attrs.iter().for_each(|(name, value)| out.attr(name, value));
                out.end();
            }
        }
        out.end();
    }
}

/// `content.xml` of the chart.
pub fn write(chart: &Chart, book: &Workbook) -> Vec<u8> {
    let scatter = matches!(chart.kind, Kind::Scatter { .. });
    let points_only = chart.kind == Kind::Scatter { lines: false };
    let lines = scatter || chart.kind == Kind::Lines;
    let yes = || String::from("true");
    let mut out = root("office:document-content");
    out.start("office:automatic-styles");
    for (axis, name) in [(&chart.across, "Nx"), (&chart.up, "Ny")] {
        if let Some(format) = &axis.format {
            formats::write(&mut out, name, format);
        }
    }
    let mut plot = Vec::from([("chart:auto-position", yes()), ("chart:auto-size", yes()), ("chart:treat-empty-cells", "leave-gap".into())]);
    if chart.kind == Kind::Bars {
        plot.push(("chart:vertical", yes()));
    }
    match chart.stack {
        Stack::Beside => {}
        Stack::Stacked => plot.push(("chart:stacked", yes())),
        Stack::Full => plot.push(("chart:percentage", yes())),
    }
    Style { name: "plot", format: None, chart: plot, graphic: Vec::new() }.write(&mut out);
    let round = matches!(chart.kind, Kind::Pie | Kind::Ring);
    axis_style(&mut out, "x", &chart.across, round);
    axis_style(&mut out, "y", &chart.up, false);
    Style { name: "grid", format: None, chart: Vec::new(), graphic: Vec::from([("svg:stroke-color", "#d9d9d9".into())]) }.write(&mut out);
    Style { name: "turned", format: None, chart: Vec::from([("style:rotation-angle", "90".into())]), graphic: Vec::new() }.write(&mut out);
    Style { name: "frame", format: None, chart: Vec::new(), graphic: Vec::from([("draw:stroke", "none".into()), ("draw:fill", "solid".into()), ("draw:fill-color", "#ffffff".into())]) }.write(&mut out);
    Style { name: "plain", format: None, chart: Vec::new(), graphic: Vec::from([("draw:stroke", "none".into()), ("draw:fill", "none".into())]) }.write(&mut out);
    let palette = |place: usize| colour(COLOURS[place % COLOURS.len()]);
    for (place, one) in chart.series.iter().enumerate() {
        let own = one.colour.map_or_else(|| palette(place), |own| colour(own.rgb));
        let mut look = Vec::new();
        if chart.labels {
            look.push(("chart:data-label-number", "value".into()));
        }
        if lines {
            look.push(("chart:symbol-type", if points_only { "automatic" } else { "none" }.into()));
        }
        let graphic = match (lines, points_only) {
            (true, false) => Vec::from([("draw:stroke", "solid".into()), ("svg:stroke-width", "2.25pt".into()), ("svg:stroke-color", own)]),
            _ => Vec::from([("draw:stroke", "none".into()), ("draw:fill", "solid".into()), ("draw:fill-color", own)]),
        };
        Style { name: &format!("series{place}"), format: None, chart: look, graphic }.write(&mut out);
    }
    // In a pie each value has its colour.
    let values = chart.series.first().filter(|_| round).and_then(|one| one.values.tree()?.area()).map_or(0, |(_, area)| area.count().min(1000) as usize);
    for place in 0..values {
        Style { name: &format!("point{place}"), format: None, chart: Vec::new(), graphic: Vec::from([("draw:fill", "solid".into()), ("draw:fill-color", palette(place))]) }.write(&mut out);
    }
    out.end();

    out.start("office:body");
    out.start("office:chart");
    out.start("chart:chart");
    out.attr("chart:class", match chart.kind {
        Kind::Columns | Kind::Bars => "chart:bar",
        Kind::Lines => "chart:line",
        Kind::Areas => "chart:area",
        Kind::Pie => "chart:circle",
        Kind::Ring => "chart:ring",
        Kind::Scatter { .. } => "chart:scatter",
    });
    out.attr("chart:style-name", "frame");
    if let Some(title) = &chart.title {
        out.start("chart:title");
        let text = match title {
            Title::Text(text) => text.clone(),
            Title::Cell(cell) => {
                if let Some(cell) = reference(cell, book) {
                    out.attr("table:cell-range", &cell);
                }
                text_of(cell, book)
            }
        };
        self::title(&mut out, &text);
        out.end();
    }
    let place = match chart.legend {
        Legend::None => None,
        Legend::Right => Some("end"),
        Legend::Bottom => Some("bottom"),
        Legend::Top => Some("top"),
        Legend::Left => Some("start"),
    };
    if let Some(place) = place {
        out.empty("chart:legend", &[("chart:legend-position", place), ("chart:style-name", "plain")]);
    }
    out.start("chart:plot-area");
    out.attr("chart:style-name", "plot");
    let categories = chart.series.iter().find_map(|one| reference(one.categories.as_ref()?, book));
    let lying = chart.kind == Kind::Bars;
    axis(&mut out, "x", &chart.across, lying, categories.as_deref().filter(|_| !scatter));
    axis(&mut out, "y", &chart.up, !lying, None);
    for (place, one) in chart.series.iter().enumerate() {
        out.start("chart:series");
        out.attr("chart:style-name", &format!("series{place}"));
        if let Some(values) = reference(&one.values, book) {
            out.attr("chart:values-cell-range-address", &values);
        }
        if let Some(name) = one.name.as_ref().and_then(|name| match name {
            Title::Cell(cell) => reference(cell, book),
            Title::Text(_) => None,
        }) {
            out.attr("chart:label-cell-address", &name);
        }
        if let Some(x) = one.categories.as_ref().filter(|_| scatter).and_then(|x| reference(x, book)) {
            out.empty("chart:domain", &[("table:cell-range-address", &x)]);
        }
        for point in 0..values {
            out.empty("chart:data-point", &[("chart:style-name", &format!("point{point}"))]);
        }
        out.end();
    }
    out.empty("chart:wall", &[("chart:style-name", "plain")]);
    out.finish()
}

/// The values of a pie run `backwards` against its usual direction, so clockwise.
fn axis_style(out: &mut Writer, name: &str, axis: &Axis, backwards: bool) {
    let shown = |on: bool| String::from(if on { "true" } else { "false" });
    let mut look = Vec::from([("chart:display-label", shown(!axis.hidden)), ("chart:visible", shown(!axis.hidden)), ("chart:link-data-style-to-source", shown(axis.format.is_none()))]);
    if backwards {
        look.push(("chart:reverse-direction", "true".into()));
    }
    for (name, limit) in [("chart:minimum", axis.least), ("chart:maximum", axis.most)] {
        if let Some(limit) = limit {
            look.push((name, number(limit)));
        }
    }
    let format = axis.format.as_ref().map(|_| if name == "x" { "Nx" } else { "Ny" });
    Style { name: &format!("axis-{name}"), format, chart: look, graphic: Vec::from([("svg:stroke-color", "#b3b3b3".into())]) }.write(out);
}

fn axis(out: &mut Writer, name: &str, axis: &Axis, turned: bool, categories: Option<&str>) {
    out.start("chart:axis");
    out.attr("chart:dimension", name);
    out.attr("chart:name", &format!("primary-{name}"));
    out.attr("chart:style-name", &format!("axis-{name}"));
    if let Some(title) = &axis.title {
        out.start("chart:title");
        if turned {
            out.attr("chart:style-name", "turned");
        }
        self::title(out, title);
        out.end();
    }
    if let Some(categories) = categories {
        out.empty("chart:categories", &[("table:cell-range-address", categories)]);
    }
    if axis.grid {
        out.empty("chart:grid", &[("chart:style-name", "grid"), ("chart:class", "major")]);
    }
    out.end();
}

/// What a cell shows, for programs that do not look into it.
fn text_of(cell: &Formula, book: &Workbook) -> String {
    let value = cell.tree().and_then(|tree| tree.area()).and_then(|(sheet, area)| Some(book.sheet(sheet?)?.value(area.first)));
    match value {
        Some(Value::Text(text)) => String::from(&**text),
        Some(Value::Number(value)) => number(*value),
        _ => String::new(),
    }
}

/// Whether everything in a chart can be said in this format.
pub fn fits(chart: &Chart) -> bool {
    let is_area = |formula: &Formula| formula.tree().and_then(|tree| tree.area()).is_some_and(|(sheet, _)| sheet.is_some());
    chart.series.iter().all(|one| is_area(&one.values) && one.categories.as_ref().is_none_or(is_area) && !matches!(one.name, Some(Title::Text(_))))
}
