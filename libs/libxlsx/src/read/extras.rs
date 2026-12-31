//! The parts of a sheet around its cells: view, filter, links, paper.
use super::{comments, sheet::{keep, sheet_mut, sqref, Common}, tag::{finite, flag, number}, NAMES};
use crate::own;
use alloc::{format, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Copies, Error, Relationship};
use libsheet::{sheet::{Compare, Filter, Paper, Test}, Area, At, Sheet, SheetId, Value, Workbook};

pub fn properties(tag: &Tag, reader: &mut Reader, sheet: &mut Sheet, common: &Common) -> Result<(), Error> {
    if let Some(name) = tag.attr("", "codeName") {
        sheet.kept.push(keep(own::CODE_NAME, name));
    }
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "tabColor" => sheet.tab = common.styles.palette.colour(&tag),
            // Only counts together with `fitToWidth` of `pageSetup`, which comes later.
            "pageSetUpPr" if flag(&tag, "fitToPage", false) => sheet.paper.fit = Some((1, 1)),
            _ => {}
        }
    }
    Ok(())
}

pub fn view(reader: &mut Reader, sheet: &mut Sheet) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    let mut views = 0;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "sheetView" => {
                views += 1;
                if views == 1 {
                    sheet.grid = flag(&tag, "showGridLines", true);
                    sheet.zoom = number(&tag, "zoomScale").unwrap_or(100u16).clamp(10, 400);
                    sheet.right_to_left = flag(&tag, "rightToLeft", false);
                }
            }
            "pane" if views == 1 && matches!(tag.attr("", "state"), Some("frozen" | "frozenSplit")) => {
                let count = |name, most| finite(&tag, name).unwrap_or(0.0).clamp(0.0, f64::from(most)) as u32;
                sheet.frozen = (count("ySplit", libsheet::place::ROWS - 1), count("xSplit", libsheet::place::COLUMNS - 1));
            }
            // With frozen rows there is one for each part, the last one is in use.
            "selection" if views == 1 => {
                if let Some(&area) = sqref(&tag).first() {
                    sheet.selected = area;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn merged(reader: &mut Reader, sheet: &mut Sheet) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let area = tag.attr("", "ref").and_then(Area::parse).filter(|area| area.count() > 1);
        if sheet.merged.len() < 65_536 {
            sheet.merged.extend(area);
        }
    }
    Ok(())
}

/// Conditions that the model does not know leave the hidden rows hidden and are named as a loss.
pub fn filter(xml: &str, sheet: &mut Sheet, common: &mut Common, id: SheetId) -> Result<(), Error> {
    let mut reader = Reader::new(xml, NAMES);
    let Event::Start(root) = reader.next()? else { return Err(Error::Damaged) };
    let Some(area) = root.attr("", "ref").and_then(Area::parse) else { return Ok(()) };
    let mut filter = Filter { area, tests: Default::default() };
    let mut column = 0;
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        let test = match tag.key().1 {
            "filterColumn" => {
                column = number(&tag, "colId").unwrap_or(0u32);
                continue;
            }
            "filters" => one_of(&tag, &mut reader)?,
            "customFilters" => custom(&tag, &mut reader)?,
            "top10" => number::<f64>(&tag, "val").map(|count| Test::Top {
                count: count.clamp(0.0, 1e6) as u32,
                largest: flag(&tag, "top", true),
                percent: flag(&tag, "percent", false),
            }),
            "dynamicFilter" => match tag.attr("", "type") {
                Some("aboveAverage") => Some(Test::Average { above: true }),
                Some("belowAverage") => Some(Test::Average { above: false }),
                _ => None,
            },
            _ => {
                reader.skip()?;
                None
            }
        };
        match test {
            Some(test) if column < area.columns() => drop(filter.tests.insert(column, test)),
            _ => common.lose("filter", id),
        }
    }
    sheet.filter = Some(filter);
    Ok(())
}

fn one_of(tag: &Tag, reader: &mut Reader) -> Result<Option<Test>, Error> {
    let blank = flag(tag, "blank", false);
    let outside = reader.depth() - 1;
    let mut texts = Vec::new();
    let mut known = true;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match (tag.key().1, tag.attr("", "val")) {
            ("filter", Some(text)) => texts.push(Arc::from(text)),
            // Whole months and years
            _ => known = false,
        }
    }
    Ok(known.then_some(Test::OneOf(texts, blank)))
}

fn custom(tag: &Tag, reader: &mut Reader) -> Result<Option<Test>, Error> {
    let both = flag(tag, "and", false);
    let outside = reader.depth() - 1;
    let mut tests = Vec::new();
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let Some(test) = tag.attr("", "val").and_then(|text| compare(tag.attr("", "operator").unwrap_or("equal"), text)) else {
            reader.skip()?;
            return Ok(None);
        };
        tests.push(test);
    }
    Ok((!tests.is_empty()).then_some(Test::Compare(tests, both)))
}

/// `*text*` with "equal" means that the cell contains it.
fn compare(operator: &str, text: &str) -> Option<(Compare, Value)> {
    let value = match text.trim().parse::<f64>() {
        Ok(number) if number.is_finite() => Value::Number(number),
        _ => Value::text(text),
    };
    let compare = match operator {
        "lessThan" => Compare::Less,
        "lessThanOrEqual" => Compare::LessEqual,
        "greaterThan" => Compare::Greater,
        "greaterThanOrEqual" => Compare::GreaterEqual,
        "equal" | "notEqual" => {
            let equal = operator == "equal";
            let (start, end) = (text.starts_with('*'), text.len() > 1 && text.ends_with('*') && !text.ends_with("~*"));
            let inner = &text[usize::from(start)..text.len() - usize::from(end)];
            if inner.contains(['*', '?', '~']) {
                return None;
            }
            let compare = match (start, end, equal) {
                (false, false, true) => return Some((Compare::Equal, value)),
                (false, false, false) => return Some((Compare::Not, value)),
                (true, true, true) => Compare::Contains,
                (true, true, false) => Compare::Lacks,
                (false, true, true) => Compare::Begins,
                (true, false, true) => Compare::Ends,
                _ => return None,
            };
            return Some((compare, Value::text(inner)));
        }
        _ => return None,
    };
    Some((compare, value))
}

/// The file only says that a row is hidden. Inside a filter in use, the filter did it.
pub fn hidden_by_filter(sheet: &mut Sheet) {
    let Some(filter) = sheet.filter.as_ref().filter(|filter| !filter.tests.is_empty()) else { return };
    let (first, last) = (filter.area.first.row + 1, filter.area.last.row);
    let rows: Vec<u32> = sheet.rows().filter(|(row, look)| (first..=last).contains(row) && look.hidden).map(|(row, _)| row).collect();
    for row in rows {
        let row = sheet.row_mut(row);
        (row.hidden, row.filtered) = (false, true);
    }
}

pub fn hyperlinks(reader: &mut Reader, sheet: &mut Sheet, links: &[Relationship], copies: &mut Copies) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let Some(area) = tag.attr("", "ref").and_then(Area::parse) else { continue };
        let mut address = tag.attr("r", "id").and_then(|id| links.iter().find(|l| l.id == id)).map_or(String::new(), |l| l.target.clone());
        if let Some(place) = tag.attr("", "location").filter(|place| !place.is_empty()) {
            address = format!("{address}#{}", place.trim_start_matches('#'));
        }
        if !address.is_empty() {
            // One link over many cells is rare, over a whole column it is no use.
            copies.take(area.count().min(1000) as usize * (2 + address.len() / 50))?;
            sheet.links.extend(area.cells().take(1000).map(|at| (at, address.clone())));
        }
    }
    Ok(())
}

pub fn paper(tag: &Tag, paper: &mut Paper) {
    match tag.key().1 {
        "printOptions" => {
            paper.grid = flag(tag, "gridLines", false);
            paper.headings = flag(tag, "headings", false);
        }
        "pageMargins" => {
            for (place, name) in ["left", "top", "right", "bottom"].into_iter().enumerate() {
                if let Some(inches) = finite(tag, name) {
                    paper.margins[place] = inches.clamp(0.0, 50.0) * 72.0;
                }
            }
        }
        _ => {
            if let Some(size) = number(tag, "paperSize").and_then(crate::formats::paper) {
                paper.size = size;
            }
            paper.landscape = tag.attr("", "orientation") == Some("landscape");
            paper.scale = number(tag, "scale").unwrap_or(100u16).clamp(10, 400);
            if paper.fit.is_some() {
                paper.fit = Some((number(tag, "fitToWidth").unwrap_or(1), number(tag, "fitToHeight").unwrap_or(1)));
            }
        }
    }
}

pub fn header_footer(reader: &mut Reader, paper: &mut Paper) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        match tag.key().1 {
            "oddHeader" => paper.header = thirds(&reader.text()?),
            "oddFooter" => paper.footer = thirds(&reader.text()?),
            _ => {}
        }
    }
    Ok(())
}

/// `&Lleft&Cmiddle&Rright`. Text before the first mark stands in the middle.
fn thirds(text: &str) -> [String; 3] {
    let mut parts: [String; 3] = Default::default();
    let mut part = 1;
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        parts[part].push_str(&rest[..at]);
        let code = rest[at + 1..].chars().next();
        let length = 1 + code.map_or(0, char::len_utf8);
        match code {
            Some('L' | 'l') => part = 0,
            Some('C' | 'c') => part = 1,
            Some('R' | 'r') => part = 2,
            _ => parts[part].push_str(&rest[at..at + length]),
        }
        rest = &rest[at + length..];
    }
    parts[part].push_str(rest);
    parts
}

pub fn comments(book: &mut Workbook, id: SheetId, links: &[Relationship], common: &mut Common) -> Result<(), Error> {
    for link in links.iter().filter(|link| !link.external && link.kind == "comments") {
        let notes = comments::read(common.package, &link.target, &common.styles.palette)?;
        sheet_mut(book, id)?.notes.extend(notes.into_iter().filter(|(at, _): &(At, _)| at.inside()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_parts_of_a_header() {
        assert_eq!(thirds("&LA && B&C&P / &N&R&\"Arial,Bold\"x"), ["A && B", "&P / &N", "&\"Arial,Bold\"x"]);
        assert_eq!(thirds("title"), ["", "title", ""]);
        assert_eq!(thirds("end&"), ["", "end&", ""]);
    }

    #[test]
    fn texts_with_stars() {
        assert_eq!(compare("equal", "*ab*"), Some((Compare::Contains, Value::text("ab"))));
        assert_eq!(compare("equal", "ab*"), Some((Compare::Begins, Value::text("ab"))));
        assert_eq!(compare("notEqual", "5"), Some((Compare::Not, Value::Number(5.0))));
        assert_eq!(compare("equal", "a*b"), None);
        assert_eq!(compare("equal", "*"), Some((Compare::Ends, Value::text(""))));
    }
}
