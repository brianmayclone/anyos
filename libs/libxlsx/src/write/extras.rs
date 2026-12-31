//! The parts of a sheet around its cells.
use super::{number, strings::flag, styles::colour};
use crate::formats;
use alloc::{format, string::{String, ToString}, vec::Vec};
use libopc::{xml::Writer, Builder};
use libsheet::{formula::Expr, place::Point, sheet::{Compare, Filter, Paper, Test}, Area, At, Formula, Grammar, Sheet, Value, Workbook};

pub fn view(out: &mut Writer, sheet: &Sheet, active: bool) {
    out.start("sheetViews");
    out.start("sheetView");
    flag(out, "showGridLines", sheet.grid, true);
    flag(out, "rightToLeft", sheet.right_to_left, false);
    flag(out, "tabSelected", active, false);
    if sheet.zoom != 100 {
        out.attr("zoomScale", &sheet.zoom.to_string());
    }
    out.attr("workbookViewId", "0");
    let (rows, columns) = sheet.frozen;
    let pane = match (rows > 0, columns > 0) {
        (false, false) => None,
        (true, false) => Some("bottomLeft"),
        (false, true) => Some("topRight"),
        (true, true) => Some("bottomRight"),
    };
    if let Some(pane) = pane {
        out.start("pane");
        for (name, count) in [("xSplit", columns), ("ySplit", rows)] {
            if count > 0 {
                out.attr(name, &count.to_string());
            }
        }
        out.attr("topLeftCell", &At::new(rows, columns).to_string());
        out.attr("activePane", pane);
        out.attr("state", "frozen");
        out.end();
    }
    out.start("selection");
    if let Some(pane) = pane {
        out.attr("pane", pane);
    }
    out.attr("activeCell", &sheet.selected.first.to_string());
    out.attr("sqref", &sheet.selected.to_string());
    out.end();
    out.end();
    out.end();
}

pub fn properties(out: &mut Writer, sheet: &Sheet, code_name: Option<&str>) {
    if code_name.is_none() && sheet.tab.is_none() && sheet.paper.fit.is_none() {
        return;
    }
    out.start("sheetPr");
    if let Some(name) = code_name {
        out.attr("codeName", name);
    }
    if let Some(tab) = &sheet.tab {
        colour(out, "tabColor", tab);
    }
    if sheet.paper.fit.is_some() {
        out.empty("pageSetUpPr", &[("fitToPage", "1")]);
    }
    out.end();
}

pub fn filter(out: &mut Writer, filter: &Filter) {
    out.start("autoFilter");
    out.attr("ref", &filter.area.to_string());
    for (column, test) in &filter.tests {
        out.start("filterColumn");
        out.attr("colId", &column.to_string());
        match test {
            Test::OneOf(texts, blank) => {
                out.start("filters");
                flag(out, "blank", *blank, false);
                texts.iter().for_each(|text| out.empty("filter", &[("val", text)]));
                out.end();
            }
            Test::Compare(tests, both) => {
                out.start("customFilters");
                flag(out, "and", *both, false);
                for (compare, value) in tests {
                    let (operator, text) = custom(*compare, value);
                    out.start("customFilter");
                    if operator != "equal" {
                        out.attr("operator", operator);
                    }
                    out.attr("val", &text);
                    out.end();
                }
                out.end();
            }
            Test::Top { count, largest, percent } => {
                out.start("top10");
                flag(out, "top", *largest, true);
                flag(out, "percent", *percent, false);
                out.attr("val", &count.to_string());
                out.end();
            }
            Test::Average { above } => out.empty("dynamicFilter", &[("type", if *above { "aboveAverage" } else { "belowAverage" })]),
        }
        out.end();
    }
    out.end();
}

fn custom(compare: Compare, value: &Value) -> (&'static str, String) {
    let text = match value {
        Value::Empty => String::new(),
        Value::Number(n) => number(*n),
        Value::Text(text) => text.to_string(),
        Value::Bool(on) => String::from(if *on { "TRUE" } else { "FALSE" }),
        Value::Error(error) => error.code().into(),
    };
    let plain = || text.replace('~', "~~").replace('*', "~*").replace('?', "~?");
    match compare {
        Compare::Equal => ("equal", text),
        Compare::Not => ("notEqual", text),
        Compare::Less => ("lessThan", text),
        Compare::LessEqual => ("lessThanOrEqual", text),
        Compare::Greater => ("greaterThan", text),
        Compare::GreaterEqual => ("greaterThanOrEqual", text),
        Compare::Begins => ("equal", format!("{}*", plain())),
        Compare::Ends => ("equal", format!("*{}", plain())),
        Compare::Contains => ("equal", format!("*{}*", plain())),
        Compare::Lacks => ("notEqual", format!("*{}*", plain())),
    }
}

pub fn merged(out: &mut Writer, areas: &[Area]) {
    if !areas.is_empty() {
        out.start("mergeCells");
        out.attr("count", &areas.len().to_string());
        areas.iter().for_each(|area| out.empty("mergeCell", &[("ref", &area.to_string())]));
        out.end();
    }
}

pub fn hyperlinks(out: &mut Writer, sheet: &Sheet, part: &str, to: &mut Builder) {
    if sheet.links.is_empty() {
        return;
    }
    out.start("hyperlinks");
    for (at, address) in &sheet.links {
        out.start("hyperlink");
        out.attr("ref", &at.to_string());
        match address.strip_prefix('#') {
            Some(place) => out.attr("location", place),
            None => {
                let id = to.relate_external(part, "hyperlink", address);
                out.attr("xmlns:r", super::LINKS);
                out.attr("r:id", &id);
            }
        }
        out.end();
    }
    out.end();
}

pub fn paper(out: &mut Writer, paper: &Paper) {
    if paper.grid || paper.headings {
        out.start("printOptions");
        flag(out, "headings", paper.headings, false);
        flag(out, "gridLines", paper.grid, false);
        out.end();
    }
    out.start("pageMargins");
    for (place, name) in [(0, "left"), (2, "right"), (1, "top"), (3, "bottom")] {
        out.attr(name, &number(libm_round(paper.margins[place] / 72.0)));
    }
    out.attr("header", "0.3");
    out.attr("footer", "0.3");
    out.end();
    out.start("pageSetup");
    match formats::paper_number(paper.size) {
        Some(number) => out.attr("paperSize", &number.to_string()),
        None => {
            for (name, points) in [("paperHeight", paper.size.1), ("paperWidth", paper.size.0)] {
                out.attr(name, &format!("{:.1}mm", points / 72.0 * 25.4));
            }
        }
    }
    if paper.fit.is_none() && paper.scale != 100 {
        out.attr("scale", &paper.scale.to_string());
    }
    if let Some((width, height)) = paper.fit {
        out.attr("fitToWidth", &width.to_string());
        out.attr("fitToHeight", &height.to_string());
    }
    out.attr("orientation", if paper.landscape { "landscape" } else { "portrait" });
    out.end();
    let texts = [("oddHeader", &paper.header), ("oddFooter", &paper.footer)];
    if texts.iter().any(|(_, parts)| parts.iter().any(|part| !part.is_empty())) {
        out.start("headerFooter");
        for (name, parts) in texts {
            let text: String = ["&L", "&C", "&R"].iter().zip(parts).filter(|(_, part)| !part.is_empty()).map(|(mark, part)| format!("{mark}{part}")).collect();
            if !text.is_empty() {
                out.start(name);
                out.text(&text);
                out.end();
            }
        }
        out.end();
    }
}

/// Inches with six digits: 50.4 points are 0.7 and not 0.7000000000000001.
fn libm_round(inches: f64) -> f64 {
    (inches.max(0.0) * 1e6 + 0.5) as u64 as f64 / 1e6
}

/// The names that Excel uses for the paper and the filter of a sheet: name, text, hidden.
pub fn names(sheet: &Sheet, book: &Workbook) -> Vec<(&'static str, String, bool)> {
    let fixed = |row, column| Point { at: At::new(row, column), fixed_row: true, fixed_column: true };
    let text = |tree: Expr| Formula::new(tree).text(book, Grammar::XLSX);
    let area = |area: Area| text(Expr::Area(Some(sheet.id()), fixed(area.first.row, area.first.column), fixed(area.last.row, area.last.column)));
    let mut names = Vec::new();
    if let Some(filter) = &sheet.filter {
        names.push(("_xlnm._FilterDatabase", area(filter.area), true));
    }
    if let Some(print) = sheet.paper.area {
        names.push(("_xlnm.Print_Area", area(print), false));
    }
    let columns = sheet.paper.repeat_columns.map(|(first, last)| text(Expr::Columns(Some(sheet.id()), fixed(0, first), fixed(0, last))));
    let rows = sheet.paper.repeat_rows.map(|(first, last)| text(Expr::Rows(Some(sheet.id()), fixed(first, 0), fixed(last, 0))));
    let titles: Vec<String> = columns.into_iter().chain(rows).collect();
    if !titles.is_empty() {
        names.push(("_xlnm.Print_Titles", titles.join(","), false));
    }
    names
}
