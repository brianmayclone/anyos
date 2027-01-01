//! Around the cells: paper, names, filters.
use super::{address, formula, number};
use alloc::{format, string::{String, ToString}, vec::Vec};
use libopc::xml::Writer;
use libsheet::{formula::{Body, Expr}, sheet::{Compare, Filter, Paper, Test}, Area, At, SheetId, Value, Workbook};

/// How far a header is from the edge of the paper.
const HEADER: f64 = 21.6;

/// Paper and margins of a sheet.
pub fn layout(out: &mut Writer, name: &str, paper: &Paper) {
    let point = |value: f64| format!("{}pt", number((value * 1000.0) as i64 as f64 / 1000.0));
    out.start("style:page-layout");
    out.attr("style:name", name);
    out.start("style:page-layout-properties");
    let (width, height) = if paper.landscape { (paper.size.1, paper.size.0) } else { paper.size };
    out.attr("fo:page-width", &point(width));
    out.attr("fo:page-height", &point(height));
    out.attr("style:print-orientation", if paper.landscape { "landscape" } else { "portrait" });
    let [left, top, right, bottom] = paper.margins;
    // The margins of this format end where the header begins.
    let room = |texts: &[String; 3], margin: f64| if texts.iter().all(String::is_empty) { 0.0 } else { (margin - HEADER).max(0.0) };
    let (above, below) = (room(&paper.header, top), room(&paper.footer, bottom));
    for (name, value) in [("fo:margin-left", left), ("fo:margin-top", top - above), ("fo:margin-right", right), ("fo:margin-bottom", bottom - below)] {
        out.attr(name, &point(value));
    }
    match paper.fit {
        Some((across, down)) => {
            for (name, pages) in [("style:scale-to-X", across), ("style:scale-to-Y", down)] {
                if pages > 0 {
                    out.attr(name, &pages.to_string());
                }
            }
        }
        None => out.attr("style:scale-to", &format!("{}%", paper.scale)),
    }
    let mut print = String::from("charts drawings objects zero-values");
    if paper.grid {
        print.push_str(" grid");
    }
    if paper.headings {
        print.push_str(" headers");
    }
    out.attr("style:print", &print);
    out.end();
    for (name, height) in [("style:header-style", above), ("style:footer-style", below)] {
        if height > 0.0 {
            out.start(name);
            out.empty("style:header-footer-properties", &[("fo:min-height", &point(height)), ("fo:margin-left", "0pt"), ("fo:margin-right", "0pt")]);
            out.end();
        }
    }
    out.end();
}

/// The page itself. `false`: a header has a look that is not written.
pub fn page(out: &mut Writer, name: &str, layout: &str, paper: &Paper) -> bool {
    out.start("style:master-page");
    out.attr("style:name", name);
    out.attr("style:page-layout-name", layout);
    let mut good = true;
    for (element, parts) in [("style:header", &paper.header), ("style:footer", &paper.footer)] {
        out.start(element);
        if parts.iter().all(String::is_empty) {
            out.attr("style:display", "false");
        } else {
            for (part, text) in ["style:region-left", "style:region-center", "style:region-right"].into_iter().zip(parts) {
                out.start(part);
                for line in text.split('\n') {
                    out.start("text:p");
                    good &= codes(out, line);
                    out.end();
                }
                out.end();
            }
        }
        out.end();
    }
    out.end();
    good
}

fn codes(out: &mut Writer, line: &str) -> bool {
    let mut good = true;
    let mut rest = line;
    while let Some(at) = rest.find('&') {
        out.text(&rest[..at]);
        rest = &rest[at + 1..];
        let Some(code) = rest.chars().next() else { break };
        let mut length = code.len_utf8();
        match code {
            '&' => out.text("&"),
            'P' => field(out, "text:page-number", "1"),
            'N' => field(out, "text:page-count", "1"),
            'A' => field(out, "text:sheet-name", "???"),
            'D' => field(out, "text:date", ""),
            'T' => field(out, "text:time", ""),
            'F' => field(out, "text:file-name", "???"),
            '"' => {
                length = rest[1..].find('"').map_or(rest.len(), |end| end + 2);
                good = false;
            }
            '0'..='9' => {
                length = rest.bytes().take_while(u8::is_ascii_digit).count();
                good = false;
            }
            'K' => {
                length = rest.char_indices().nth(7).map_or(rest.len(), |(at, _)| at);
                good = false;
            }
            _ => good = false,
        }
        rest = &rest[length..];
    }
    out.text(rest);
    good
}

fn field(out: &mut Writer, name: &str, text: &str) {
    out.start(name);
    out.text(text);
    out.end();
}

/// Names of the workbook, or of one sheet.
pub fn names(out: &mut Writer, book: &Workbook, sheet: Option<SheetId>) {
    let mut names = book.names.iter().filter(|name| name.sheet == sheet).peekable();
    let Some(home) = sheet.or_else(|| book.sheets().first().map(|s| s.id())).filter(|_| names.peek().is_some()) else { return };
    let base = address(book, home, Area::cell(At::default()), true);
    out.start("table:named-expressions");
    for name in names {
        let area = match &name.formula.body {
            Body::Tree(tree @ (Expr::Cell(Some(_), _) | Expr::Area(Some(_), ..))) if fixed(tree) => tree.area(),
            _ => None,
        };
        if let Some((Some(sheet), area)) = area {
            out.start("table:named-range");
            out.attr("table:name", &name.name);
            out.attr("table:base-cell-address", &base);
            out.attr("table:cell-range-address", &address(book, sheet, area, true));
            if name.hidden {
                out.attr("table:range-usable-as", "hidden");
            }
        } else {
            out.start("table:named-expression");
            out.attr("table:name", &name.name);
            out.attr("table:base-cell-address", &base);
            out.attr("table:expression", &formula(&name.formula, book));
        }
        out.end();
    }
    out.end();
}

fn fixed(tree: &Expr) -> bool {
    match tree {
        Expr::Cell(_, a) => a.fixed_row && a.fixed_column,
        Expr::Area(_, a, b) => a.fixed_row && a.fixed_column && b.fixed_row && b.fixed_column,
        _ => false,
    }
}

/// Whether this format can hold what a filter shows.
pub fn filter_fits(filter: &Filter) -> bool {
    !filter.tests.values().any(|test| matches!(test, Test::Average { .. }))
}

struct Condition {
    operator: &'static str,
    value: String,
    number: bool,
    items: Vec<String>,
}

/// The filter of a sheet with its area and buttons.
pub fn filter(out: &mut Writer, place: usize, sheet: SheetId, filter: &Filter, book: &Workbook) {
    out.start("table:database-range");
    out.attr("table:name", &format!("__Anonymous_Sheet_DB__{place}"));
    out.attr("table:target-range-address", &address(book, sheet, filter.area, false));
    out.attr("table:display-filter-buttons", "true");
    let tests: Vec<(u32, Vec<Condition>, bool)> = filter.tests.iter().filter_map(|(column, test)| conditions(test, filter.tests.len() == 1).map(|(list, either)| (*column, list, either))).collect();
    if !tests.is_empty() {
        out.start("table:filter");
        let several = tests.len() > 1 || (tests[0].1.len() > 1 && !tests[0].2);
        if several {
            out.start("table:filter-and");
        }
        for (column, list, either) in &tests {
            if *either {
                out.start("table:filter-or");
            }
            for condition in list {
                out.start("table:filter-condition");
                out.attr("table:field-number", &column.to_string());
                out.attr("table:value", &condition.value);
                out.attr("table:operator", condition.operator);
                if condition.number {
                    out.attr("table:data-type", "number");
                }
                for item in &condition.items {
                    out.empty("table:filter-set-item", &[("table:value", item)]);
                }
                out.end();
            }
            if *either {
                out.end();
            }
        }
        if several {
            out.end();
        }
        out.end();
    }
    out.end();
}

/// `alone`: the only column with a test.
fn conditions(test: &Test, alone: bool) -> Option<(Vec<Condition>, bool)> {
    let plain = |operator, value: String, number| Condition { operator, value, number, items: Vec::new() };
    Some(match test {
        Test::OneOf(texts, blank) => {
            let mut list = Vec::new();
            if let Some(first) = texts.first() {
                list.push(Condition { items: texts.iter().map(|text| text.to_string()).collect(), ..plain("=", first.to_string(), false) });
            }
            if let (true, false, Some(first)) = (*blank, alone, list.first_mut()) {
                // LibreOffice forgets a choice inside of other conditions.
                first.items.push(String::new());
            } else if *blank {
                list.push(plain("empty", String::new(), false));
            }
            let either = list.len() > 1;
            (list, either)
        }
        Test::Compare(all, both) => {
            let list = all.iter().map(|(compare, value)| {
                let operator = match compare {
                    Compare::Equal => "=",
                    Compare::Not => "!=",
                    Compare::Less => "<",
                    Compare::LessEqual => "<=",
                    Compare::Greater => ">",
                    Compare::GreaterEqual => ">=",
                    Compare::Begins => "begins",
                    Compare::Ends => "ends",
                    Compare::Contains => "contains",
                    Compare::Lacks => "!contains",
                };
                match value {
                    Value::Number(n) => plain(operator, number(*n), true),
                    Value::Text(text) => plain(operator, text.to_string(), false),
                    Value::Bool(on) => plain(operator, String::from(if *on { "TRUE" } else { "FALSE" }), false),
                    Value::Error(error) => plain(operator, error.code().into(), false),
                    Value::Empty => plain(if *compare == Compare::Not { "!empty" } else { "empty" }, String::new(), false),
                }
            }).collect::<Vec<_>>();
            let either = !both && list.len() > 1;
            (list, either)
        }
        Test::Top { count, largest, percent } => {
            let operator = match (largest, percent) {
                (true, false) => "top values",
                (false, false) => "bottom values",
                (true, true) => "top percent",
                (false, true) => "bottom percent",
            };
            (Vec::from([plain(operator, count.to_string(), true)]), false)
        }
        Test::Average { .. } => return None,
    }).filter(|(list, _): &(Vec<Condition>, bool)| !list.is_empty())
}
