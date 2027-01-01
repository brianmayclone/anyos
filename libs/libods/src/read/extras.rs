//! Around the cells: paper, names, filters.
use super::{condition::{address, read_formula, split}, units::points, workbook::Losses};
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error};
use libsheet::{sheet::{Compare, Filter, Paper, Test}, workbook::Name, SheetId, Value, Workbook};

/// Papers by the name of their master page.
#[derive(Default)]
pub struct Papers {
    /// With the heights of header and footer
    layouts: BTreeMap<String, (Paper, [f64; 2])>,
    pub pages: BTreeMap<String, Paper>,
}

impl Papers {
    pub fn read(&mut self, tag: &Tag, reader: &mut Reader) -> Result<bool, Error> {
        match tag.key() {
            ("style", "page-layout") => {
                let name = tag.attr("style", "name").unwrap_or("").into();
                let paper = layout(reader)?;
                self.layouts.insert(name, paper);
            }
            ("style", "master-page") => {
                let (mut paper, heights) = tag.attr("style", "page-layout-name").and_then(|name| self.layouts.get(name)).cloned().unwrap_or_default();
                let name = tag.attr("style", "name").unwrap_or("").into();
                let outside = reader.depth() - 1;
                while reader.depth() > outside {
                    let Event::Start(tag) = reader.next()? else { continue };
                    let shown = tag.attr("style", "display") != Some("false");
                    match tag.key() {
                        ("style", "header") if shown => paper.header = regions(reader)?,
                        ("style", "footer") if shown => paper.footer = regions(reader)?,
                        _ => reader.skip()?,
                    }
                }
                // The margins of this format end where the header begins.
                for (side, texts, height) in [(1, &paper.header, heights[0]), (3, &paper.footer, heights[1])] {
                    if texts.iter().any(|text| !text.is_empty()) {
                        paper.margins[side] += height;
                    }
                }
                self.pages.insert(name, paper);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

fn layout(reader: &mut Reader) -> Result<(Paper, [f64; 2]), Error> {
    let mut paper = Paper::default();
    let mut heights = [0.0; 2];
    let mut side = 0;
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "header-style" => side = 0,
            "footer-style" => side = 1,
            "header-footer-properties" => heights[side] = tag.attr("fo", "min-height").or_else(|| tag.attr("svg", "height")).and_then(points).unwrap_or(0.0).max(0.0),
            _ => {}
        }
        if tag.key() != ("style", "page-layout-properties") {
            continue;
        }
        let length = |space, name| tag.attr(space, name).and_then(points).filter(|p| *p >= 0.0);
        paper.landscape = tag.attr("style", "print-orientation") == Some("landscape");
        if let (Some(width), Some(height)) = (length("fo", "page-width"), length("fo", "page-height")) {
            paper.size = if paper.landscape { (height, width) } else { (width, height) };
        }
        if let Some(all) = length("fo", "margin") {
            paper.margins = [all; 4];
        }
        for (place, name) in ["margin-left", "margin-top", "margin-right", "margin-bottom"].into_iter().enumerate() {
            paper.margins[place] = length("fo", name).unwrap_or(paper.margins[place]);
        }
        let count = |name| tag.attr("style", name).and_then(|n| n.parse::<u16>().ok());
        if let Some(scale) = tag.attr("style", "scale-to").and_then(|s| s.trim_end_matches('%').parse::<u16>().ok()) {
            paper.scale = scale.clamp(10, 400);
        }
        if let (width, height @ Some(_)) | (width @ Some(_), height) = (count("scale-to-X"), count("scale-to-Y")) {
            paper.fit = Some((width.unwrap_or(0), height.unwrap_or(0)));
        } else if let Some(pages) = count("scale-to-pages") {
            paper.fit = Some((0, pages));
        }
        if let Some(print) = tag.attr("style", "print") {
            paper.grid = print.split_ascii_whitespace().any(|word| word == "grid");
            paper.headings = print.split_ascii_whitespace().any(|word| word == "headers");
        }
    }
    Ok((paper, heights))
}

/// Left, middle and right with the codes of XLSX: `&P` is the number of the page.
fn regions(reader: &mut Reader) -> Result<[String; 3], Error> {
    let mut parts: [String; 3] = Default::default();
    let mut part = 1;
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        match reader.next()? {
            Event::Start(tag) => {
                let code = match tag.key() {
                    ("style", "region-left") => {
                        part = 0;
                        continue;
                    }
                    ("style", "region-center") => {
                        part = 1;
                        continue;
                    }
                    ("style", "region-right") => {
                        part = 2;
                        continue;
                    }
                    ("text", "p") => {
                        if !parts[part].is_empty() {
                            parts[part].push('\n');
                        }
                        continue;
                    }
                    ("text", "page-number") => "&P",
                    ("text", "page-count") => "&N",
                    ("text", "sheet-name") => "&A",
                    ("text", "date") => "&D",
                    ("text", "time") => "&T",
                    ("text", "title" | "file-name") => "&F",
                    ("text", "s") => " ",
                    _ => continue,
                };
                parts[part].push_str(code);
                reader.skip()?;
            }
            Event::Text(text) => {
                let text = text.replace('&', "&&");
                // Line ends between the elements are no text.
                if !text.trim().is_empty() {
                    parts[part].push_str(&text);
                }
            }
            Event::Eof => return Err(Error::Damaged),
            _ => {}
        }
    }
    Ok(parts)
}

/// `table:named-expressions` of the workbook or of one sheet.
pub fn names(reader: &mut Reader, book: &mut Workbook, sheet: Option<SheetId>) -> Result<(), Error> {
    let home = sheet.or_else(|| book.sheets().first().map(|s| s.id())).unwrap_or_default();
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let formula = match tag.key() {
            ("table", "named-range") => tag.attr("table", "cell-range-address").map(|text| alloc::format!("of:=[{text}]")),
            ("table", "named-expression") => tag.attr("table", "expression").map(|text| if text.contains(":=") { String::from(text) } else { alloc::format!("of:={text}") }),
            _ => None,
        };
        // Names of Excel for the area to print, which the table says itself
        let name = tag.attr("table", "name").filter(|name| !name.starts_with("_xlnm."));
        if let (Some(formula), Some(name)) = (formula, name) {
            if book.names.len() == 65_536 {
                return Err(Error::TooLarge);
            }
            let formula = read_formula(book, home, &formula);
            book.names.push(Name { name: name.into(), sheet, formula, hidden: tag.attr("table", "range-usable-as") == Some("hidden") });
        }
    }
    Ok(())
}

/// Areas with buttons to filter them.
pub fn filters(reader: &mut Reader, book: &mut Workbook, losses: &mut Losses) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        if tag.key() != ("table", "database-range") {
            continue;
        }
        let home = book.sheets().first().map(|s| s.id()).unwrap_or_default();
        let buttons = tag.attr("table", "display-filter-buttons") == Some("true");
        let target = tag.attr("table", "target-range-address").and_then(|text| address(book, home, split(text).first()?));
        let (tests, known) = tests(reader)?;
        let Some((id, area)) = target else { continue };
        if !known {
            losses.add("filter", Some(id));
        }
        if let Some(sheet) = book.sheet_mut(id).filter(|sheet| buttons && sheet.filter.is_none()) {
            sheet.filter = Some(Filter { area, tests: tests.into_iter().filter(|(column, _)| *column < area.columns()).collect() });
        }
    }
    Ok(())
}

/// What one condition asks for.
enum Asks {
    List(Vec<Arc<str>>),
    Blank,
    Compare(Compare, Value),
    Test(Test),
}

/// The conditions with the number of the `or` that they stand in. `None`: not known.
fn conditions(reader: &mut Reader) -> Result<Option<Vec<(usize, u32, Asks)>>, Error> {
    let outside = reader.depth() - 1;
    let mut found = Vec::new();
    let mut known = true;
    // Depth and number of the open `or`
    let mut or: Option<(usize, usize)> = None;
    let mut count = 0;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else {
            or = or.filter(|(depth, _)| *depth <= reader.depth());
            continue;
        };
        match tag.key().1 {
            "filter-or" => {
                known &= or.is_none();
                count += 1;
                or = Some((reader.depth(), count));
            }
            // A choice between groups is more than the model can say.
            "filter-and" => known &= or.is_none(),
            "filter-set-item" => {
                let value = tag.attr("table", "value").unwrap_or("");
                if let Some((group, column, asks)) = found.last_mut() {
                    if value.is_empty() {
                        let blank = (*group, *column, Asks::Blank);
                        found.push(blank);
                        // The list stays the last one.
                        let last = found.len() - 1;
                        found.swap(last - 1, last);
                    } else if let Asks::List(list) = asks {
                        list.push(Arc::from(value));
                    } else {
                        *asks = Asks::List(Vec::from([Arc::from(value)]));
                    }
                }
            }
            "filter-condition" => {
                let column = tag.attr("table", "field-number").and_then(|n| n.parse().ok()).unwrap_or(0u32);
                let text = tag.attr("table", "value").unwrap_or("");
                let number = text.parse::<f64>().ok().filter(|n| n.is_finite() && tag.attr("table", "data-type") == Some("number"));
                let value = number.map_or_else(|| Value::text(text), Value::Number);
                let asks = match tag.attr("table", "operator").unwrap_or("=") {
                    "=" => Asks::Compare(Compare::Equal, value),
                    "!=" => Asks::Compare(Compare::Not, value),
                    "<" => Asks::Compare(Compare::Less, value),
                    "<=" => Asks::Compare(Compare::LessEqual, value),
                    ">" => Asks::Compare(Compare::Greater, value),
                    ">=" => Asks::Compare(Compare::GreaterEqual, value),
                    "begins" => Asks::Compare(Compare::Begins, value),
                    "ends" => Asks::Compare(Compare::Ends, value),
                    "contains" => Asks::Compare(Compare::Contains, value),
                    "!contains" => Asks::Compare(Compare::Lacks, value),
                    "empty" => Asks::Blank,
                    "!empty" => Asks::Compare(Compare::Not, Value::Empty),
                    name @ ("top values" | "bottom values" | "top percent" | "bottom percent") => {
                        Asks::Test(Test::Top { count: text.parse().unwrap_or(10), largest: name.starts_with("top"), percent: name.ends_with("percent") })
                    }
                    _ => {
                        known = false;
                        continue;
                    }
                };
                found.push((or.map_or(0, |(_, number)| number), column, asks));
            }
            _ => {}
        }
    }
    Ok(known.then_some(found))
}

/// What each column shows. `false`: more than the model can say, the hidden rows stay hidden.
fn tests(reader: &mut Reader) -> Result<(BTreeMap<u32, Test>, bool), Error> {
    let mut tests = BTreeMap::new();
    let Some(found) = conditions(reader)? else { return Ok((tests, false)) };
    let mut of_group = BTreeMap::new();
    for (group, column, asks) in found {
        if group > 0 && *of_group.entry(group).or_insert(column) != column {
            return Ok((BTreeMap::new(), false));
        }
        let old = tests.remove(&column);
        let test = match (old, asks) {
            (None, Asks::List(list)) => Test::OneOf(list, false),
            (None, Asks::Blank) => Test::OneOf(Vec::new(), true),
            (None, Asks::Compare(compare, value)) => Test::Compare(Vec::from([(compare, value)]), false),
            (None, Asks::Test(test)) => test,
            (Some(Test::OneOf(list, _)), Asks::Blank) => Test::OneOf(list, true),
            (Some(Test::OneOf(old, blank)), Asks::List(list)) if old.is_empty() => Test::OneOf(list, blank),
            (Some(Test::Compare(mut all, _)), Asks::Compare(compare, value)) if all.len() == 1 => {
                all.push((compare, value));
                Test::Compare(all, group == 0)
            }
            _ => return Ok((BTreeMap::new(), false)),
        };
        tests.insert(column, test);
    }
    Ok((tests, true))
}
