//! `workbook.xml`: which sheets there are, names, and the order of reading.
use super::{colour::Palette, sheet::{self, keep, Common}, strings, styles, tag::{finite, flag, number}, text, NAMES};
use crate::{own, FORMAT};
use alloc::{borrow::ToOwned, collections::BTreeSet, format, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader}, Copies, Error, Limits, Package};
use libsheet::{formula, sheet::Kept, workbook::{Name, Repeats}, Area, Grammar, Loss, SheetId, Workbook};

/// A workbook from a file.
#[derive(Debug)]
pub struct Read {
    pub book: Workbook,
    /// What did not find a place in the workbook
    pub losses: Vec<Loss>,
    /// It is a template: saving makes a new file
    pub template: bool,
    /// It has macros. They are kept but never run.
    pub macros: bool,
}

struct Entry {
    name: String,
    link: String,
    state: Option<String>,
}

struct Defined {
    name: String,
    sheet: Option<usize>,
    hidden: bool,
    text: String,
}

/// Reads a file.
pub fn read(bytes: &[u8]) -> Result<Read, Error> {
    let package = Package::open(bytes.to_vec(), &Limits::default())?;
    let main = package.related("", "officeDocument")?.ok_or(Error::NotAPackage)?;
    let kind = package.content_type(&main).unwrap_or("").to_owned();
    // A DOCX file, or XLSB, which holds the same in another form
    if !kind.contains("spreadsheetml") && !kind.contains("ms-excel") || kind.contains("binary") {
        return Err(Error::NotAPackage);
    }
    let mut book = Workbook::new();
    let (entries, names) = outline(&text(&package, &main)?, &mut book)?;
    let links = package.relationships(&main)?;
    let part = |kind: &str| links.iter().find(|l| l.kind == kind && !l.external).map(|l| l.target.as_str());

    let palette = Palette::read(&package, part("theme"))?;
    let styles = styles::read(&package, part("styles"), palette, &mut book)?;
    let strings = strings::read(&package, part("sharedStrings"), &styles.palette)?;
    let mut losses = Vec::new();
    if styles.simplified {
        losses.push(Loss { key: "style", sheet: None });
    }
    let mut common = Common { package: &package, strings, styles, losses, cells: 0, copies: Copies::default(), no_results: false, files: Default::default(), pivots: Default::default() };
    // Their buttons need the pivot tables of the file
    common.pivots.locked = links.iter().any(|link| matches!(link.kind.as_str(), "slicerCache" | "timelineCache"));

    // All sheets first: formulas can only name those that exist.
    let mut sheets = Vec::new();
    for entry in entries {
        let id = add(&mut book, &entry.name, &mut common.losses);
        if let Some(sheet) = book.sheet_mut(id) {
            sheet.very_hidden = entry.state.as_deref() == Some("veryHidden");
            sheet.hidden = sheet.very_hidden || entry.state.as_deref() == Some("hidden");
        }
        sheets.push((id, links.iter().find(|l| l.id == entry.link && !l.external).map(|l| l.target.clone())));
    }
    if sheets.is_empty() {
        return Err(Error::Damaged);
    }
    define(&mut book, names, &sheets);
    for (id, part) in &sheets {
        match part {
            Some(part) => sheet::read(&mut book, *id, part, &mut common)?,
            None => common.lose("sheet", *id),
        }
    }
    if let Some(at) = book.kept.iter().position(|k| k.name == "pivotCaches").filter(|_| !common.pivots.own.is_empty()) {
        let gone = |id: &str| links.iter().any(|l| l.id == id && common.pivots.own.contains(&l.target) && !common.pivots.others.contains(&l.target));
        let xml = core::str::from_utf8(&book.kept[at].data).unwrap_or("");
        match super::pivot::others(xml, &gone)? {
            Some(xml) => book.kept[at] = keep("pivotCaches", &xml),
            None => drop(book.kept.remove(at)),
        }
    }
    let (losses, no_results) = (common.losses, common.no_results);
    let macros = links.iter().any(|link| link.kind == "vbaProject") || kind.contains("macroEnabled");
    book.active = book.active.min(book.sheets().len() - 1);
    book.kept.push(Kept { format: FORMAT, name: own::PACKAGE.into(), data: Arc::from(bytes) });
    book.loaded(no_results);
    Ok(Read { book, losses, template: kind.contains("template"), macros })
}

/// Adds a sheet, under a similar name if the file has one that is not allowed.
fn add(book: &mut Workbook, name: &str, losses: &mut Vec<Loss>) -> SheetId {
    if let Some(id) = book.add_sheet(name) {
        return id;
    }
    losses.push(Loss { key: "sheet-name", sheet: None });
    let plain: String = name.chars().map(|c| if "[]:*?/\\'".contains(c) { '_' } else { c }).take(12).collect();
    (1..).find_map(|n| book.add_sheet(&format!("{plain}_{n}"))).unwrap_or_default()
}

fn outline(xml: &str, book: &mut Workbook) -> Result<(Vec<Entry>, Vec<Defined>), Error> {
    let mut reader = Reader::new(xml, NAMES);
    let (mut sheets, mut names) = (Vec::new(), Vec::new());
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("x", "workbookPr") => {
                book.from_1904 = flag(&tag, "date1904", false);
                if let Some(name) = tag.attr("", "codeName") {
                    book.kept.push(keep(own::CODE_NAME, name));
                }
            }
            ("x", "calcPr") => {
                book.as_shown = !flag(&tag, "fullPrecision", true);
                if flag(&tag, "iterate", false) {
                    let usual = Repeats::default();
                    let change = finite(&tag, "iterateDelta").filter(|c| *c >= 0.0).unwrap_or(usual.change);
                    book.repeats = Some(Repeats { most: number(&tag, "iterateCount").unwrap_or(usual.most), change });
                }
            }
            ("x", "workbookView") if sheets.is_empty() => book.active = number(&tag, "activeTab").unwrap_or(0),
            ("x", "workbookProtection") => {
                let xml = reader.capture()?;
                book.kept.push(keep(own::PROTECTION, &xml));
            }
            ("x", "sheet") => {
                if sheets.len() == 10_000 {
                    return Err(Error::TooLarge);
                }
                sheets.push(Entry {
                    name: tag.attr("", "name").unwrap_or("").into(),
                    link: tag.attr("r", "id").unwrap_or("").into(),
                    state: tag.attr("", "state").map(String::from),
                });
            }
            ("x", "definedName") => names.push(Defined {
                name: tag.attr("", "name").unwrap_or("").into(),
                sheet: number(&tag, "localSheetId"),
                hidden: flag(&tag, "hidden", false),
                text: reader.text()?,
            }),
            ("x", name @ ("externalReferences" | "pivotCaches" | "extLst")) => {
                let xml = reader.capture()?;
                book.kept.push(keep(if name == "extLst" && only_settings(&xml) { own::SETTINGS } else { name }, &xml));
            }
            _ => {}
        }
    }
    Ok((sheets, names))
}

/// How other programs calculate or show pictures. Nobody would miss it.
fn only_settings(xml: &str) -> bool {
    const KNOWN: [&str; 4] = [
        "{7626C862-2A13-11E5-B345-FEFF819CDC9F}", "{140A7094-0E35-4892-8432-C4D2E57EDEB5}", "{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}", "{79F54976-1DA5-4618-B147-4CDE4B953A38}",
    ];
    let mut extensions = xml.split("uri=").skip(1).peekable();
    let is_known = |part: &str| KNOWN.iter().any(|known| part.get(1..=known.len()).is_some_and(|uri| uri.eq_ignore_ascii_case(known)));
    extensions.peek().is_some() && extensions.all(is_known)
}

fn define(book: &mut Workbook, names: Vec<Defined>, sheets: &[(SheetId, Option<String>)]) {
    let mut taken = BTreeSet::new();
    for defined in names {
        let sheet = defined.sheet.and_then(|place| sheets.get(place)).map(|(id, _)| *id);
        // Names are written for the first cell of a sheet.
        let home = sheet.unwrap_or(sheets[0].0);
        if let Some(own) = defined.name.strip_prefix("_xlnm.") {
            if let Some(sheet) = sheet {
                paper(book, sheet, own, &defined.text);
            }
            continue;
        }
        let formula = formula::read_or_keep(book, home, defined.text.trim(), Grammar::XLSX);
        if !defined.name.is_empty() && taken.insert((sheet, defined.name.to_lowercase())) {
            book.names.push(Name { name: defined.name, sheet, formula, hidden: defined.hidden });
        }
    }
}

/// Names that Excel keeps for itself: what is printed. Several areas stand next to each other
/// with commas, which is no formula.
fn paper(book: &mut Workbook, id: SheetId, name: &str, text: &str) {
    let mut quoted = false;
    let parts = text.split(|c| {
        quoted ^= c == '\'';
        c == ',' && !quoted
    });
    let areas: Vec<Area> = parts.filter_map(|part| formula::read_area(book, id, part.trim(), Grammar::XLSX)).map(|(_, area)| area).collect();
    let Some(paper) = book.sheet_mut(id).map(|sheet| &mut sheet.paper) else { return };
    match name {
        // Several areas are several pages; the model has one.
        "Print_Area" => paper.area = areas.first().copied(),
        "Print_Titles" => {
            for area in areas {
                if area.whole_rows() {
                    paper.repeat_rows = Some((area.first.row, area.last.row));
                } else if area.whole_columns() {
                    paper.repeat_columns = Some((area.first.column, area.last.column));
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn unknown_extensions_are_no_settings() {
        let known = "{7626C862-2A13-11E5-B345-FEFF819CDC9F}";
        let one = |quote: &str, uri: &str| alloc::format!("<ext uri={quote}{uri}{quote}/>");
        assert!(super::only_settings(&one("\"", known)) && super::only_settings(&one("'", known)));
        for other in [one("'", "{0}"), one("\"", "{0}"), one("'", known) + &one("'", "{0}"), "<ext uri = '{0}'/>".into(), "<ext/>".into()] {
            assert!(!super::only_settings(&other), "{other}");
        }
    }
}
