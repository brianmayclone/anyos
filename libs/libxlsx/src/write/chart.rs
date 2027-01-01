//! A chart as its own part.
use super::{drawing::{CHART, SHAPES}, number, LINKS};
use alloc::string::ToString;
use libopc::xml::Writer;
use libsheet::{chart::{Axis, Chart, Kind, Legend, Series, Stack, Title}, style::Colour, At, Formula, Grammar, Value, Workbook};

/// More values than this are not repeated in the chart.
const MOST_VALUES: u64 = 32_000;
const ACROSS: &str = "111111111";
const UP: &str = "222222222";

fn val(out: &mut Writer, name: &str, value: &str) {
    out.empty(name, &[("val", value)]);
}

pub fn write(chart: &Chart, book: &Workbook) -> alloc::vec::Vec<u8> {
    let mut out = Writer::new();
    out.start("c:chartSpace");
    out.attr("xmlns:c", CHART);
    out.attr("xmlns:a", SHAPES);
    out.attr("xmlns:r", LINKS);
    val(&mut out, "c:roundedCorners", "0");
    out.start("c:chart");
    if let Some(text) = &chart.title {
        title(&mut out, text, book, false);
    }
    val(&mut out, "c:autoTitleDeleted", if chart.title.is_some() { "0" } else { "1" });
    out.start("c:plotArea");
    out.empty("c:layout", &[]);
    plot(&mut out, chart, book);
    out.end();
    let place = match chart.legend {
        Legend::None => None,
        Legend::Right => Some("r"),
        Legend::Bottom => Some("b"),
        Legend::Top => Some("t"),
        Legend::Left => Some("l"),
    };
    if let Some(place) = place {
        out.start("c:legend");
        val(&mut out, "c:legendPos", place);
        val(&mut out, "c:overlay", "0");
        out.end();
    }
    val(&mut out, "c:plotVisOnly", "1");
    val(&mut out, "c:dispBlanksAs", "gap");
    out.finish()
}

fn plot(out: &mut Writer, chart: &Chart, book: &Workbook) {
    let (element, grouped) = match chart.kind {
        Kind::Columns | Kind::Bars => ("c:barChart", true),
        Kind::Lines => ("c:lineChart", true),
        Kind::Areas => ("c:areaChart", true),
        Kind::Pie => ("c:pieChart", false),
        Kind::Ring => ("c:doughnutChart", false),
        Kind::Scatter { .. } => ("c:scatterChart", false),
        Kind::Net { .. } => ("c:radarChart", false),
    };
    let bars = matches!(chart.kind, Kind::Columns | Kind::Bars);
    let round = matches!(chart.kind, Kind::Pie | Kind::Ring);
    let scatter = matches!(chart.kind, Kind::Scatter { .. });
    out.start(element);
    if bars {
        val(out, "c:barDir", if chart.kind == Kind::Bars { "bar" } else { "col" });
    }
    if scatter {
        val(out, "c:scatterStyle", "lineMarker");
    }
    if let Kind::Net { filled } = chart.kind {
        val(out, "c:radarStyle", if filled { "filled" } else { "marker" });
    }
    if grouped {
        val(out, "c:grouping", match chart.stack {
            Stack::Beside if bars => "clustered",
            Stack::Beside => "standard",
            Stack::Stacked => "stacked",
            Stack::Full => "percentStacked",
        });
    }
    val(out, "c:varyColors", if round { "1" } else { "0" });
    for (place, one) in chart.series.iter().enumerate() {
        series(out, one, place, chart, book);
    }
    if bars {
        val(out, "c:gapWidth", "100");
        if chart.stack != Stack::Beside {
            val(out, "c:overlap", "100");
        }
    }
    if chart.kind == Kind::Lines {
        val(out, "c:marker", "1");
    }
    if round {
        val(out, "c:firstSliceAng", "0");
        if chart.kind == Kind::Ring {
            val(out, "c:holeSize", "50");
        }
        return out.end();
    }
    val(out, "c:axId", ACROSS);
    val(out, "c:axId", UP);
    out.end();
    let (first, second) = if chart.kind == Kind::Bars { ("l", "b") } else { ("b", "l") };
    axis(out, if scatter { "c:valAx" } else { "c:catAx" }, &chart.across, [ACROSS, UP], first, chart, book);
    axis(out, "c:valAx", &chart.up, [UP, ACROSS], second, chart, book);
}

fn axis(out: &mut Writer, element: &str, axis: &Axis, [own, other]: [&str; 2], place: &str, chart: &Chart, book: &Workbook) {
    out.start(element);
    val(out, "c:axId", own);
    out.start("c:scaling");
    val(out, "c:orientation", "minMax");
    for (name, limit) in [("c:max", axis.most), ("c:min", axis.least)] {
        if let Some(limit) = limit {
            val(out, name, &number(limit));
        }
    }
    out.end();
    val(out, "c:delete", if axis.hidden { "1" } else { "0" });
    val(out, "c:axPos", place);
    if axis.grid {
        out.raw("<c:majorGridlines><c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln></c:spPr></c:majorGridlines>");
    }
    if let Some(text) = &axis.title {
        title(out, &Title::Text(text.clone()), book, place == "l");
    }
    let linked = axis.format.is_none();
    out.empty("c:numFmt", &[("formatCode", axis.format.as_deref().unwrap_or("General")), ("sourceLinked", if linked { "1" } else { "0" })]);
    val(out, "c:majorTickMark", "out");
    val(out, "c:minorTickMark", "none");
    val(out, "c:tickLblPos", "nextTo");
    val(out, "c:crossAx", other);
    val(out, "c:crosses", "autoZero");
    if element == "c:catAx" {
        val(out, "c:auto", "1");
        val(out, "c:lblAlgn", "ctr");
        val(out, "c:lblOffset", "100");
        val(out, "c:noMultiLvlLbl", "0");
    } else {
        val(out, "c:crossBetween", if matches!(chart.kind, Kind::Areas | Kind::Scatter { .. }) { "midCat" } else { "between" });
    }
    out.end();
}

fn title(out: &mut Writer, title: &Title, book: &Workbook, turned: bool) {
    out.start("c:title");
    out.start("c:tx");
    match title {
        Title::Cell(formula) => reference(out, "c:strRef", formula, book),
        Title::Text(text) => {
            out.start("c:rich");
            if turned {
                out.empty("a:bodyPr", &[("rot", "-5400000"), ("vert", "horz")]);
            } else {
                out.empty("a:bodyPr", &[]);
            }
            for line in text.split('\n') {
                out.start("a:p");
                out.start("a:r");
                out.start("a:t");
                out.text(line);
                out.end();
                out.end();
                out.end();
            }
            out.end();
        }
    }
    out.end();
    val(out, "c:overlay", "0");
    out.end();
}

fn fill(out: &mut Writer, colour: Colour) {
    out.start("a:solidFill");
    val(out, "a:srgbClr", &alloc::format!("{:06X}", colour.rgb & 0xFF_FFFF));
    out.end();
}

fn series(out: &mut Writer, one: &Series, place: usize, chart: &Chart, book: &Workbook) {
    let scatter = matches!(chart.kind, Kind::Scatter { .. });
    let points = chart.kind == Kind::Scatter { lines: false };
    out.start("c:ser");
    val(out, "c:idx", &place.to_string());
    val(out, "c:order", &place.to_string());
    match &one.name {
        Some(Title::Cell(formula)) => {
            out.start("c:tx");
            reference(out, "c:strRef", formula, book);
            out.end();
        }
        Some(Title::Text(text)) => {
            out.start("c:tx");
            out.start("c:v");
            out.text(text);
            out.end();
            out.end();
        }
        None => {}
    }
    if points {
        out.raw("<c:spPr><a:ln w=\"28575\"><a:noFill/></a:ln></c:spPr>");
        if let Some(colour) = one.colour {
            out.start("c:marker");
            val(out, "c:symbol", "circle");
            out.start("c:spPr");
            fill(out, colour);
            out.end();
            out.end();
        }
    } else if let Some(colour) = one.colour {
        out.start("c:spPr");
        if scatter || matches!(chart.kind, Kind::Lines | Kind::Net { filled: false }) {
            out.start("a:ln");
            out.attr("w", "28575");
            fill(out, colour);
            out.end();
        } else {
            fill(out, colour);
        }
        out.end();
    }
    if chart.labels {
        out.start("c:dLbls");
        for (name, on) in [("LegendKey", "0"), ("Val", "1"), ("CatName", "0"), ("SerName", "0"), ("Percent", "0"), ("BubbleSize", "0")] {
            val(out, &alloc::format!("c:show{name}"), on);
        }
        out.end();
    }
    if let Some(categories) = &one.categories {
        out.start(if scatter { "c:xVal" } else { "c:cat" });
        let texts = cells(categories, book).any(|value| matches!(value, Value::Text(_)));
        reference(out, if texts { "c:strRef" } else { "c:numRef" }, categories, book);
        out.end();
    }
    out.start(if scatter { "c:yVal" } else { "c:val" });
    reference(out, "c:numRef", &one.values, book);
    out.end();
    if scatter || chart.kind == Kind::Lines {
        val(out, "c:smooth", "0");
    }
    out.end();
}

/// The values of an area, as far as they are repeated in the chart.
fn cells<'a>(formula: &Formula, book: &'a Workbook) -> impl Iterator<Item = &'a Value> {
    let area = formula.tree().and_then(|tree| tree.area()).filter(|(_, area)| area.count() <= MOST_VALUES);
    let sheet = area.and_then(|(sheet, _)| book.sheet(sheet?));
    let places = area.filter(|_| sheet.is_some()).map(|(_, area)| (area.first.row..=area.last.row).flat_map(move |row| (area.first.column..=area.last.column).map(move |column| At::new(row, column))));
    places.into_iter().flatten().filter_map(move |at| Some(sheet?.value(at)))
}

/// `c:numRef` or `c:strRef`, with the values for programs that do not look into the cells.
fn reference(out: &mut Writer, element: &str, formula: &Formula, book: &Workbook) {
    let numbers = element == "c:numRef";
    out.start(element);
    out.start("c:f");
    out.text(&formula.text(book, Grammar::XLSX));
    out.end();
    let count = cells(formula, book).count();
    if count > 0 {
        out.start(if numbers { "c:numCache" } else { "c:strCache" });
        if numbers {
            out.start("c:formatCode");
            out.text("General");
            out.end();
        }
        val(out, "c:ptCount", &count.to_string());
        for (place, value) in cells(formula, book).enumerate() {
            let text = match value {
                Value::Number(value) => number(*value),
                Value::Text(text) if !numbers => text.to_string(),
                Value::Bool(on) if !numbers => if *on { "TRUE" } else { "FALSE" }.into(),
                _ => continue,
            };
            out.start("c:pt");
            out.attr("idx", &place.to_string());
            out.start("c:v");
            out.text(&text);
            out.end();
            out.end();
        }
        out.end();
    }
    out.end();
}
