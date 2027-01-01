//! One sheet.
use super::{bit, comments, condition, drawing, extras, kept::{self, Links, Used}, number, pivot, strings::{escape, flag, Strings}, styles::Looks, LINKS, MAIN};
use crate::{own, read, PIVOT};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Writer}, Builder, Error, Package};
use libsheet::{formula::{Body, File}, place::COLUMNS, sheet::{Column, Row}, At, Cell, Formula, Grammar, Loss, Sheet, Value, Workbook};

const PIXEL: f64 = 9_525.0;
const POINT: f64 = 12_700.0;

pub struct Common<'a> {
    pub book: &'a Workbook,
    pub package: Option<&'a Package>,
    pub to: &'a mut Builder,
    pub used: &'a mut Used,
    pub strings: &'a mut Strings,
    pub looks: &'a mut Looks,
    pub losses: &'a mut Vec<Loss>,
    /// Files of new pictures and their parts
    pub media: &'a mut Vec<(Arc<[u8]>, String)>,
    /// The sources of new pivot tables with their numbers, and the next free one
    pub caches: &'a mut (Vec<(u32, String)>, u32),
}

impl Common<'_> {
    /// A name such as `xl/anycal/chart3.xml` that no part has, neither an old nor a new one.
    pub fn fresh(&self, kind: &str, ending: &str) -> String {
        let taken = |name: &str| self.to.has(name) || self.package.is_some_and(|package| package.has(name));
        (1..=u32::MAX).map(|number| format!("xl/anycal/{kind}{number}.{ending}")).find(|name| !taken(name)).unwrap_or_default()
    }
}

/// The order that the standard asks for. Excel calls a file damaged that has another one.
const AFTER_CELLS: &[&str] = &[
    "sheetCalcPr", "sheetProtection", "protectedRanges", "scenarios", "autoFilter", "sortState", "dataConsolidate",
    "customSheetViews", "mergeCells", "conditionalFormatting", "dataValidations", "hyperlinks", "paper", "rowBreaks",
    "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags", "drawing", "legacyDrawing",
    "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "AlternateContent", "webPublishItems", "tableParts", "extLst",
];

/// Writes the sheet as the part `name`.
pub fn write(sheet: &Sheet, name: &str, active: bool, common: &mut Common) -> Result<Vec<u8>, Error> {
    let old = kept::find(&sheet.kept, own::PART);
    let mut links = Links::new(common.package, old, name)?;
    let mut parts = carried(sheet, &mut links, common)?;
    let tables_fit = parts.contains_key("tableParts") || kept::find(&sheet.kept, "tableParts").is_none();
    notes(sheet, name, &mut links, &mut parts, common)?;
    pivot::write(sheet, name, common);
    if let Some(xml) = drawing::write(sheet, name, &mut links, common)? {
        parts.insert("drawing".into(), Vec::from([xml]));
    }

    let mut out = Writer::new();
    out.start("worksheet");
    out.attr("xmlns", MAIN);
    out.attr("xmlns:r", LINKS);
    extras::properties(&mut out, sheet, kept::find(&sheet.kept, own::CODE_NAME));
    if let Some(used) = sheet.used() {
        out.empty("dimension", &[("ref", &used.to_string())]);
    }
    extras::view(&mut out, sheet, active);
    out.start("sheetFormatPr");
    if sheet.usual_width != 609_600 {
        out.attr("defaultColWidth", &number(letters(sheet.usual_width)));
    }
    let height = f64::from(sheet.usual_height) / POINT;
    out.attr("defaultRowHeight", &number(height));
    flag(&mut out, "customHeight", height != 15.0, false);
    let depth = |levels: &mut dyn Iterator<Item = u8>| levels.max().unwrap_or(0);
    for (name, depth) in [("outlineLevelRow", depth(&mut sheet.rows().map(|(_, row)| row.level))), ("outlineLevelCol", depth(&mut sheet.columns.values().map(|c| c.level)))] {
        if depth > 0 {
            out.attr(name, &depth.to_string());
        }
    }
    out.end();
    columns(&mut out, sheet);
    out.start("sheetData");
    for (at, row) in sheet.rows() {
        self::row(&mut out, at, row, sheet, tables_fit, common);
    }
    out.end();
    for part in AFTER_CELLS {
        match *part {
            "sheetProtection" if sheet.protected => match kept::find(&sheet.kept, own::PROTECTION).filter(|xml| xml.contains("sheet=\"")) {
                Some(xml) => out.raw(xml),
                None => out.empty(part, &[("sheet", "1"), ("objects", "1"), ("scenarios", "1")]),
            },
            "autoFilter" => sheet.filter.iter().for_each(|filter| extras::filter(&mut out, filter)),
            "mergeCells" => extras::merged(&mut out, &sheet.merged),
            "conditionalFormatting" => sheet.rules.iter().for_each(|rule| condition::rule(&mut out, rule, common.looks, common.book)),
            "dataValidations" => condition::validations(&mut out, &sheet.validations, common.book),
            "hyperlinks" => extras::hyperlinks(&mut out, sheet, name, common.to),
            "paper" => extras::paper(&mut out, &sheet.paper),
            _ => {}
        }
        parts.get(*part).into_iter().flatten().for_each(|xml| out.raw(xml));
    }
    Ok(out.finish())
}

type Parts = BTreeMap<String, Vec<String>>;

/// What the sheet only carried along, by the name of its element.
fn carried(sheet: &Sheet, links: &mut Links, common: &mut Common) -> Result<Parts, Error> {
    let mut parts = Parts::new();
    for (name, xml) in kept::all(&sheet.kept).filter(|(name, _)| !name.starts_with('.') && *name != "drawing") {
        let lost = if name == PIVOT {
            links.take(xml, common.to, common.used)?.is_none()
        } else if name == "tableParts" && !tables_fit(sheet, links, common.package)? {
            true
        } else {
            match links.xml(xml, common.to, common.used)? {
                Some(xml) => {
                    parts.entry(name.into()).or_default().push(xml);
                    false
                }
                None => true,
            }
        };
        if lost {
            common.losses.push(Loss { key: "part", sheet: Some(sheet.id()) });
        }
    }
    Ok(parts)
}

/// Excel refuses a file in which the titles of a table differ from its cells.
fn tables_fit(sheet: &Sheet, links: &Links, package: Option<&Package>) -> Result<bool, Error> {
    let Some(package) = package else { return Ok(false) };
    for link in links.old().iter().filter(|link| link.kind == "table") {
        let xml = read::text(package, &link.target)?;
        let mut reader = Reader::new(&xml, read::NAMES);
        let mut at = At::default();
        let mut titles = true;
        let mut left = 0;
        while let Some(event) = reader.more()? {
            let Event::Start(tag) = event else { continue };
            match tag.key().1 {
                "table" => {
                    let Some(area) = tag.attr("", "ref").and_then(libsheet::Area::parse) else { return Ok(false) };
                    (at, left) = (area.first, area.columns());
                    titles = tag.attr("", "headerRowCount") != Some("0");
                }
                "tableColumn" => {
                    let name = read::unescape(tag.attr("", "name").unwrap_or(""));
                    let same = match sheet.value(at) {
                        Value::Text(text) => *name == **text,
                        Value::Number(n) => *name == number(*n),
                        _ => false,
                    };
                    if left == 0 || titles && !same {
                        return Ok(false);
                    }
                    (at.column, left) = (at.column + 1, left - 1);
                }
                _ => {}
            }
        }
        if left > 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Comments go back with their boxes and answers as they were, unless somebody changed them.
fn notes(sheet: &Sheet, name: &str, links: &mut Links, parts: &mut Parts, common: &mut Common) -> Result<(), Error> {
    let boxes = kept::find(&sheet.kept, own::BOXES);
    let old = links.old().iter().find(|link| link.kind == "comments" && !link.external).cloned();
    let unchanged = match (&old, common.package) {
        (Some(old), Some(package)) => read::notes(package, &old.target)?.into_iter().collect::<comments::Notes>() == sheet.notes,
        _ => sheet.notes.is_empty(),
    };
    if unchanged {
        if let Some(xml) = boxes {
            if let Some(xml) = links.xml(xml, common.to, common.used)? {
                parts.insert("legacyDrawing".into(), Vec::from([xml]));
            }
        }
        let ids: Vec<String> = links.old().iter().filter(|link| matches!(link.kind.as_str(), "comments" | "threadedComment")).map(|link| link.id.clone()).collect();
        for id in ids {
            links.take(&id, common.to, common.used)?;
        }
        return Ok(());
    }
    // Buttons and fields are drawn in the same part as the boxes, which is made anew.
    let controls = ["controls", "oleObjects", "AlternateContent"].iter().filter(|name| parts.remove(**name).is_some()).count() > 0;
    if controls || links.old().iter().any(|link| link.kind == "threadedComment") {
        common.losses.push(Loss { key: if controls { "part" } else { "comment-answers" }, sheet: Some(sheet.id()) });
    }
    if sheet.notes.is_empty() {
        return Ok(());
    }
    let (texts, drawn) = (common.fresh("comments", "xml"), common.fresh("comments", "vml"));
    common.to.add(&texts, "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml", comments::comments(&sheet.notes));
    common.to.add(&drawn, "application/vnd.openxmlformats-officedocument.vmlDrawing", comments::boxes(&sheet.notes));
    common.to.relate(name, "comments", &texts);
    let id = common.to.relate(name, "vmlDrawing", &drawn);
    parts.insert("legacyDrawing".into(), Vec::from([kept::link("legacyDrawing", &id)]));
    Ok(())
}

/// The other way round than `column_width` of the reader.
fn letters(width: u32) -> f64 {
    let pixels = (f64::from(width) / PIXEL + 0.5) as u32;
    f64::from(pixels * 256 / 7) / 256.0
}

fn columns(out: &mut Writer, sheet: &Sheet) {
    let mut ranges: Vec<(u32, u32, &Column)> = Vec::new();
    let end = sheet.rest.as_ref().map_or(COLUMNS, |(first, _)| *first);
    for (&at, column) in sheet.columns.range(..end) {
        match ranges.last_mut() {
            Some((_, last, same)) if *last + 1 == at && *same == column => *last = at,
            _ => ranges.push((at, at, column)),
        }
    }
    if let Some((first, column)) = &sheet.rest {
        // Single columns behind it count more than the rest.
        let mut next = *first;
        for (&at, own) in sheet.columns.range(*first..) {
            if at > next {
                ranges.push((next, at - 1, column));
            }
            ranges.push((at, at, own));
            next = at + 1;
        }
        if next < COLUMNS {
            ranges.push((next, COLUMNS - 1, column));
        }
    }
    ranges.retain(|(_, _, column)| **column != Column::default());
    if ranges.is_empty() {
        return;
    }
    out.start("cols");
    for (first, last, column) in ranges {
        out.start("col");
        out.attr("min", &(first + 1).to_string());
        out.attr("max", &(last + 1).to_string());
        out.attr("width", &number(letters(column.width.unwrap_or(sheet.usual_width))));
        if let Some(style) = column.style.filter(|style| style.0 != 0) {
            out.attr("style", &style.0.to_string());
        }
        flag(out, "hidden", column.hidden, false);
        flag(out, "customWidth", column.width.is_some(), false);
        if column.level > 0 {
            out.attr("outlineLevel", &column.level.to_string());
        }
        out.end();
    }
    out.end();
}

fn row(out: &mut Writer, at: u32, row: &Row, sheet: &Sheet, tables_fit: bool, common: &mut Common) {
    out.start("row");
    out.attr("r", &(at + 1).to_string());
    if let Some(style) = row.style {
        out.attr("s", &style.0.to_string());
        out.attr("customFormat", "1");
    }
    if let Some(height) = row.height {
        out.attr("ht", &number(f64::from(height) / POINT));
        out.attr("customHeight", "1");
    }
    flag(out, "hidden", row.hidden || row.filtered, false);
    if row.level > 0 {
        out.attr("outlineLevel", &row.level.to_string());
    }
    for (column, cell) in row.cells() {
        self::cell(out, At::new(at, *column), cell, sheet, tables_fit, common);
    }
    out.end();
}

fn cell(out: &mut Writer, at: At, cell: &Cell, sheet: &Sheet, tables_fit: bool, common: &mut Common) {
    let formula = cell.formula.as_deref().and_then(|f| {
        let text = text(f, common.book, tables_fit);
        if text.is_none() {
            common.losses.push(Loss { key: "formula", sheet: Some(sheet.id()) });
        }
        Some((f, text?))
    });
    let (kind, value) = match &cell.value {
        Value::Empty => (None, None),
        Value::Number(n) => (None, Some(number(*n))),
        Value::Bool(on) => (Some("b"), Some(String::from(bit(*on)))),
        Value::Error(error) => (Some("e"), Some(String::from(error.code()))),
        Value::Text(text) if formula.is_some() => (Some("str"), Some(escape(text).into_owned())),
        Value::Text(text) => (Some("s"), Some(common.strings.place(text, sheet.runs.get(&at)).to_string())),
    };
    out.start("c");
    out.attr("r", &at.to_string());
    if cell.style.0 != 0 {
        out.attr("s", &cell.style.0.to_string());
    }
    if let Some(kind) = kind {
        out.attr("t", kind);
    }
    if let Some((formula, text)) = formula {
        out.start("f");
        if let Some(area) = formula.array {
            out.attr("t", "array");
            out.attr("ref", &area.to_string());
        }
        out.text(&text);
        out.end();
    }
    if let Some(value) = value {
        out.start("v");
        out.text(&value);
        out.end();
    }
    out.end();
}

/// `None` for a formula that Excel would not understand.
pub fn text(formula: &Formula, book: &Workbook, tables_fit: bool) -> Option<String> {
    match &formula.body {
        // `Table1[Total]` needs its table.
        Body::Raw(text, grammar) => (grammar.file != File::Ods && (tables_fit || !text.contains('['))).then(|| text.to_string()),
        Body::Tree(_) => Some(formula.text(book, Grammar::XLSX)),
    }
}
