//! One sheet with its cells.
use super::{condition, extras, strings::{self, Shared}, styles::Styles, tag::{areas, finite, flag, number}, text, NAMES};
use crate::{own, FORMAT, FOREIGN, PIVOT};
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Copies, Error, Package, Relationship};
use libsheet::{formula::{self, Expr}, sheet::{Column, Kept}, style::Font, At, Error as Wrong, Formula, Grammar, Loss, SheetId, StyleId, Value, Workbook};

/// More cells than this do not fit into the memory of a usual computer.
const MOST_CELLS: usize = 8_000_000;
/// Size of a point, and of a pixel at 96 per inch
pub const POINT: f64 = 12_700.0;
pub const PIXEL: f64 = 9_525.0;

/// Where a formula stands.
pub struct Place<'a> {
    pub book: &'a Workbook,
    pub sheet: SheetId,
}

/// What all sheets of a file share.
pub struct Common<'a> {
    pub package: &'a Package,
    pub strings: Vec<Shared>,
    pub styles: Styles,
    pub losses: Vec<Loss>,
    pub cells: usize,
    /// Fonts in texts and shared formulas
    pub copies: Copies,
    /// A formula came without a result, so everything has to be calculated.
    pub no_results: bool,
    pub files: super::Files,
    pub pivots: Pivots,
}

/// The sources of pivot tables that the workbook took over, and of those that it only keeps.
#[derive(Default)]
pub struct Pivots {
    /// None may be taken over
    pub locked: bool,
    pub own: Vec<String>,
    pub others: Vec<String>,
}

impl Common<'_> {
    pub fn style(&self, tag: &Tag, name: &str) -> StyleId {
        number(tag, name).and_then(|n: usize| self.styles.cells.get(n)).copied().unwrap_or_default()
    }
    pub fn lose(&mut self, key: &'static str, sheet: SheetId) {
        let loss = Loss { key, sheet: Some(sheet) };
        if !self.losses.contains(&loss) {
            self.losses.push(loss);
        }
    }
}

pub fn keep(name: &str, data: &str) -> Kept {
    Kept { format: FORMAT, name: name.into(), data: Arc::from(data.as_bytes()) }
}

pub fn read(book: &mut Workbook, id: SheetId, part: &str, common: &mut Common) -> Result<(), Error> {
    let xml = text(common.package, part)?;
    let links = common.package.relationships(part)?;
    let mut reader = Reader::new(&xml, NAMES);
    let Event::Start(root) = reader.next()? else { return Err(Error::Damaged) };
    if root.key() != ("x", "worksheet") {
        // Sheets that are only a chart, a dialog or old macros keep their place as an empty one,
        // and go back into the file as they are.
        sheet_mut(book, id)?.kept.push(keep(FOREIGN, part));
        return Ok(());
    }
    sheet_mut(book, id)?.kept.push(keep(own::PART, part));
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        if tag.key() == ("x", "sheetData") {
            Cells { book, id, common, shared: BTreeMap::new() }.read(&mut reader)?;
        } else {
            child(&tag, &mut reader, book, id, common, &links)?;
        }
    }
    // Nothing in the sheet itself names its pivot tables.
    for link in links.iter().filter(|link| link.kind == PIVOT && !link.external) {
        let known = if common.pivots.locked || !common.package.has(&link.target) { None } else { super::pivot::read(common.package, &link.target, book)? };
        match known {
            Some((placed, cache)) => {
                common.pivots.own.push(cache);
                sheet_mut(book, id)?.pivots.push(placed);
            }
            None => {
                common.pivots.others.extend(common.package.related(&link.target, "pivotCacheDefinition")?);
                sheet_mut(book, id)?.kept.push(keep(PIVOT, &link.id));
            }
        }
    }
    charts(book, id, &links, common)?;
    extras::comments(book, id, &links, common)?;
    extras::hidden_by_filter(sheet_mut(book, id)?);
    Ok(())
}

/// Charts and pictures are shown, everything else in the drawing is only kept.
fn charts(book: &mut Workbook, id: SheetId, links: &[Relationship], common: &mut Common) -> Result<(), Error> {
    let Some(link) = links.iter().find(|link| link.kind == "drawing" && !link.external && common.package.has(&link.target)) else { return Ok(()) };
    let anchors = super::anchors(common.package, &link.target, book, id, Some(&mut common.files))?;
    let sheet = sheet_mut(book, id)?;
    if anchors.iter().all(|anchor| anchor.chart.is_some() || anchor.picture.is_some()) {
        sheet.kept.iter_mut().filter(|kept| kept.format == FORMAT && kept.name == "drawing").for_each(|kept| kept.name = own::CHARTS.into());
    }
    for anchor in anchors {
        sheet.charts.extend(anchor.chart.map(|(chart, _)| chart));
        sheet.pictures.extend(anchor.picture);
    }
    Ok(())
}

pub fn sheet_mut(book: &mut Workbook, id: SheetId) -> Result<&mut libsheet::Sheet, Error> {
    book.sheet_mut(id).ok_or(Error::Damaged)
}

/// Everything in a sheet except its cells.
fn child(tag: &Tag, reader: &mut Reader, book: &mut Workbook, id: SheetId, common: &mut Common, links: &[Relationship]) -> Result<(), Error> {
    let name = tag.key().1;
    match name {
        "dimension" => reader.skip(),
        "sheetPr" => extras::properties(tag, reader, sheet_mut(book, id)?, common),
        "sheetViews" => extras::view(reader, sheet_mut(book, id)?),
        "sheetFormatPr" => {
            let sheet = sheet_mut(book, id)?;
            if let Some(width) = finite(tag, "defaultColWidth") {
                sheet.usual_width = column_width(width);
            }
            if let Some(height) = finite(tag, "defaultRowHeight").filter(|h| *h > 0.0) {
                sheet.usual_height = points(height);
            }
            reader.skip()
        }
        "cols" => columns(reader, sheet_mut(book, id)?, common),
        "mergeCells" => extras::merged(reader, sheet_mut(book, id)?),
        "sheetProtection" => {
            let xml = reader.capture()?;
            let sheet = sheet_mut(book, id)?;
            sheet.protected = flag(tag, "sheet", false);
            sheet.kept.push(keep(own::PROTECTION, &xml));
            Ok(())
        }
        "autoFilter" => {
            let xml = reader.capture()?;
            extras::filter(&xml, sheet_mut(book, id)?, common, id)
        }
        "conditionalFormatting" => {
            let mut rules = Vec::new();
            let unknown = condition::read(tag, reader, &Place { book, sheet: id }, &common.styles, &mut rules)?;
            let sheet = sheet_mut(book, id)?;
            sheet.rules.extend(rules);
            sheet.kept.extend(unknown.iter().map(|xml| keep(name, xml)));
            Ok(())
        }
        "dataValidations" => {
            let outside = reader.depth() - 1;
            while reader.depth() > outside {
                if let Event::Start(tag) = reader.next()? {
                    if tag.key() == ("x", "dataValidation") {
                        let found = condition::validation(&reader.capture()?, &Place { book, sheet: id })?;
                        sheet_mut(book, id)?.validations.extend(found);
                    }
                }
            }
            Ok(())
        }
        "hyperlinks" => extras::hyperlinks(reader, sheet_mut(book, id)?, links, &mut common.copies),
        "printOptions" | "pageMargins" | "pageSetup" => {
            extras::paper(tag, &mut sheet_mut(book, id)?.paper);
            reader.skip()
        }
        "headerFooter" => extras::header_footer(reader, &mut sheet_mut(book, id)?.paper),
        "phoneticPr" => reader.skip(),
        _ => {
            let xml = reader.capture()?;
            // The boxes of comments are written anew when the comments change.
            let name = if name == "legacyDrawing" { own::BOXES } else { name };
            sheet_mut(book, id)?.kept.push(keep(name, &xml));
            Ok(())
        }
    }
}

/// Widths count letters of the usual font, which is 7 pixels wide per digit.
/// The width of a column in EMU from its width in digits.
pub fn column_width(letters: f64) -> u32 {
    let letters = letters.clamp(0.0, 255.0);
    let pixels = ((256.0 * letters + 18.0) as u32 as f64 / 256.0 * 7.0) as u32;
    (f64::from(pixels) * PIXEL) as u32
}

pub fn points(points: f64) -> u32 {
    (points.clamp(0.0, 10_000.0) * POINT + 0.5) as u32
}

fn columns(reader: &mut Reader, sheet: &mut libsheet::Sheet, common: &Common) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    // Columns come in order, so a file cannot make us fill the same ones again and again.
    let mut next = 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let first = number(&tag, "min").unwrap_or(0u32).max(next);
        let last = number(&tag, "max").unwrap_or(0u32).min(libsheet::place::COLUMNS);
        if tag.key() != ("x", "col") || first > last {
            continue;
        }
        next = last + 1;
        let style = Some(common.style(&tag, "style")).filter(|_| tag.attr("", "style").is_some());
        let width = finite(&tag, "width").map(column_width);
        let hidden = flag(&tag, "hidden", false) || width == Some(0);
        let level = number(&tag, "outlineLevel").unwrap_or(0u8).min(7);
        let column = Column { width: width.filter(|w| *w > 0), hidden, style, level };
        if last == libsheet::place::COLUMNS {
            sheet.rest = Some((first - 1, column));
        } else {
            sheet.columns.extend((first - 1..last).map(|at| (at, column.clone())));
        }
    }
    Ok(())
}

struct Cells<'a, 'p> {
    book: &'a mut Workbook,
    id: SheetId,
    common: &'a mut Common<'p>,
    /// Formulas that later cells repeat, and where they stand
    shared: BTreeMap<u32, (At, Formula)>,
}

/// `<f>` of a cell.
struct Text {
    kind: Option<String>,
    text: String,
    number: Option<u32>,
    area: Option<libsheet::Area>,
}

impl Cells<'_, '_> {
    fn read(&mut self, reader: &mut Reader) -> Result<(), Error> {
        let outside = reader.depth() - 1;
        let mut at = At::default();
        let mut row = None;
        while reader.depth() > outside {
            let Event::Start(tag) = reader.next()? else { continue };
            match tag.key() {
                ("x", "row") => {
                    let next = row.map_or(0, |row: u32| row + 1);
                    let this = number(&tag, "r").map_or(next, |r: u32| r.wrapping_sub(1));
                    if this >= libsheet::place::ROWS {
                        return Err(Error::Damaged);
                    }
                    row = Some(this);
                    at = At::new(this, 0);
                    self.row(&tag, this)?;
                }
                ("x", "c") => {
                    at = match tag.attr("", "r") {
                        Some(name) => At::parse(name).ok_or(Error::Damaged)?,
                        None => at,
                    };
                    if !at.inside() {
                        return Err(Error::Damaged);
                    }
                    self.common.cells += 1;
                    if self.common.cells > MOST_CELLS {
                        return Err(Error::TooLarge);
                    }
                    self.cell(&tag, reader, at)?;
                    at.column += 1;
                }
                _ => reader.skip()?,
            }
        }
        Ok(())
    }

    fn row(&mut self, tag: &Tag, row: u32) -> Result<(), Error> {
        let height = finite(tag, "ht").filter(|_| flag(tag, "customHeight", false)).map(points);
        let hidden = flag(tag, "hidden", false);
        let style = flag(tag, "customFormat", false).then(|| self.common.style(tag, "s"));
        let level = number(tag, "outlineLevel").unwrap_or(0u8).min(7);
        if height.is_some() || hidden || style.is_some() || level > 0 {
            let row = sheet_mut(self.book, self.id)?.row_mut(row);
            (row.height, row.hidden, row.style, row.level) = (height, hidden, style, level);
        }
        Ok(())
    }

    fn cell(&mut self, tag: &Tag, reader: &mut Reader, at: At) -> Result<(), Error> {
        let style = self.common.style(tag, "s");
        if tag.attr("", "vm").is_some() {
            // Shares, countries and pictures inside of cells
            self.common.lose("rich-value", self.id);
        }
        let kind = tag.attr("", "t").unwrap_or("n");
        let outside = reader.depth() - 1;
        let (mut value, mut formula, mut runs) = (None, None, Vec::new());
        while reader.depth() > outside {
            let Event::Start(inner) = reader.next()? else { continue };
            match inner.key() {
                ("x", "v") => value = Some(self.value(kind, &reader.text()?, &mut runs)),
                ("x", "is") => {
                    let item = strings::item(reader, &self.common.styles.palette)?;
                    runs = item.runs;
                    value = Some(Value::Text(item.text));
                }
                ("x", "f") => {
                    formula = Some(Text {
                        kind: inner.attr("", "t").map(String::from),
                        number: number(&inner, "si"),
                        area: inner.attr("", "ref").and_then(libsheet::Area::parse),
                        text: reader.text()?,
                    });
                }
                _ => reader.skip()?,
            }
        }
        self.common.copies.take(runs.len())?;
        if !runs.is_empty() && formula.is_none() {
            // Parts without their own look have that of the cell.
            let own = self.book.styles.get(style).font.clone();
            let usual = Font::default();
            runs.iter_mut().filter(|(_, font)| *font == usual).for_each(|(_, font)| *font = own.clone());
            sheet_mut(self.book, self.id)?.runs.insert(at, runs);
        }
        match formula {
            Some(formula) => self.formula(formula, at, value, style),
            None => {
                self.book.load_value(self.id, at, value.unwrap_or_default(), style);
                Ok(())
            }
        }
    }

    fn value(&mut self, kind: &str, text: &str, runs: &mut Vec<(u32, Font)>) -> Value {
        match kind {
            "s" => match text.trim().parse::<usize>().ok().and_then(|n| self.common.strings.get(n)) {
                Some(shared) => {
                    runs.clone_from(&shared.runs);
                    Value::Text(shared.text.clone())
                }
                None if text.trim().is_empty() => Value::Empty,
                None => {
                    self.common.lose("part", self.id);
                    Value::Empty
                }
            },
            "str" | "inlineStr" => Value::text(&strings::unescape(text)),
            "b" => Value::Bool(matches!(text.trim(), "1" | "true")),
            // Newer errors such as #SPILL! have no value of their own.
            "e" => Value::Error(Wrong::from_code(text.trim()).unwrap_or(Wrong::Value)),
            "d" => match date(text.trim(), self.book.from_1904) {
                Some(days) => Value::number(days),
                None => Value::text(text),
            },
            _ => match text.trim().parse::<f64>() {
                Ok(number) => Value::number(number),
                Err(_) if text.trim().is_empty() => Value::Empty,
                // Not a number after all. What stands there is better than nothing.
                Err(_) => {
                    self.common.lose("part", self.id);
                    Value::text(text)
                }
            },
        }
    }

    fn formula(&mut self, formula: Text, at: At, value: Option<Value>, style: StyleId) -> Result<(), Error> {
        let has_result = value.is_some();
        let value = value.unwrap_or_default();
        let kind = formula.kind.as_deref().unwrap_or("normal");
        let text = formula.text.trim();
        if kind == "dataTable" {
            self.common.lose("data-table", self.id);
            self.book.load_value(self.id, at, value, style);
            return Ok(());
        }
        if kind == "shared" && text.is_empty() {
            let copy = formula.number.and_then(|n| self.shared.get(&n)).and_then(|(first, shared)| {
                // One that was not understood cannot be moved to another cell.
                shared.tree()?;
                Some(shared.copied(i64::from(at.row) - i64::from(first.row), i64::from(at.column) - i64::from(first.column)))
            });
            match copy {
                Some(copy) => {
                    self.common.copies.take(copy.tree().map_or(0, parts))?;
                    self.common.no_results |= !has_result;
                    self.book.load_tree(self.id, at, copy, value, style);
                }
                None => {
                    self.common.lose("formula", self.id);
                    self.book.load_value(self.id, at, value, style);
                }
            }
            return Ok(());
        }
        if text.is_empty() {
            self.book.load_value(self.id, at, value, style);
            return Ok(());
        }
        // An empty text as a result is stored without a value by some programs.
        self.common.no_results |= !has_result;
        match formula.area.filter(|area| kind == "array" && area.first == at) {
            Some(area) => self.book.load_array(self.id, area, text, Grammar::XLSX, value, style),
            None => {
                let tree = formula::read_or_keep(self.book, self.id, text, Grammar::XLSX);
                if let Some(number) = formula.number.filter(|_| kind == "shared") {
                    self.shared.insert(number, (at, tree.clone()));
                }
                self.book.load_tree(self.id, at, tree, value, style);
            }
        }
        Ok(())
    }
}

/// How large a formula is.
pub fn parts(tree: &Expr) -> usize {
    let mut count = 0;
    tree.each(&mut |_| count += 1);
    count
}

/// `2026-12-31T18:30:00` as days of the sheet.
fn date(text: &str, from_1904: bool) -> Option<f64> {
    let (day, time) = text.split_once('T').unwrap_or((text, ""));
    let mut parts = day.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1899..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days since 1970, with years that begin in March
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    let days = days + if from_1904 { 24_107 } else { 25_569 };
    let mut fraction = 0.0;
    for (part, seconds) in time.trim_end_matches('Z').splitn(3, ':').zip([3600.0, 60.0, 1.0]) {
        if !part.is_empty() {
            fraction += part.parse::<f64>().ok()? * seconds;
        }
    }
    (0.0..=86_400.0).contains(&fraction).then_some(days as f64 + fraction / 86_400.0)
}

/// Areas of an attribute, for `extras`.
pub fn sqref(tag: &Tag) -> Vec<libsheet::Area> {
    tag.attr("", "sqref").map(areas).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_as_text() {
        assert_eq!(date("2026-12-31", false), Some(46387.0));
        assert_eq!(date("2024-02-29T18:00:00Z", false), Some(45351.75));
        assert_eq!(date("1904-01-02", true), Some(1.0));
        assert_eq!(date("2026-13-01", false), None);
    }

    #[test]
    fn widths_are_whole_pixels() {
        assert_eq!(column_width(9.140625), (64.0 * PIXEL) as u32);
        assert_eq!(column_width(0.0), 0);
    }
}
