//! The parts of the file and the order in which they are read.
use super::{cells::Table, condition::{self, Home}, extras::{self, Papers}, pivot, settings, styles::Styles};
use crate::names::NAMES;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use libopc::{xml::{self, Event, Reader}, Copies, Error, Limits, Package};
use libsheet::{sheet::{Kept, Validation}, Area, Loss, SheetId, workbook::Repeats, Workbook};

/// A workbook from a file.
#[derive(Debug)]
pub struct Read {
    pub book: Workbook,
    /// What did not find a place in the workbook
    pub losses: Vec<Loss>,
    /// It is a template: saving makes a new file
    pub template: bool,
    /// It has macros. They are never run, and not kept.
    pub macros: bool,
}

#[derive(Default)]
pub struct Losses(pub Vec<Loss>);

impl Losses {
    pub fn add(&mut self, key: &'static str, sheet: Option<SheetId>) {
        let loss = Loss { key, sheet };
        if !self.0.contains(&loss) {
            self.0.push(loss);
        }
    }
}

/// What a file had that is not in the workbook. The workbook remembers it, so that it is named
/// again when it is saved.
const LOST: &[&str] = &["changes", "condition", "drawing", "filter", "macros", "part", "pivotTable", "validation"];

/// The width of a column that nobody changed, 2.258 cm.
const USUAL_WIDTH: u32 = 812_800;

/// Reads a file.
pub fn read(bytes: &[u8]) -> Result<Read, Error> {
    let package = Package::open(bytes.to_vec(), &Limits::default())?;
    let kind = package.mimetype().ok_or(Error::NotAPackage)?;
    if !kind.starts_with("application/vnd.oasis.opendocument.spreadsheet") {
        return Err(Error::NotAPackage);
    }
    let text = |name: &str| -> Result<String, Error> { Ok(xml::decode(&package.read(name)?)?.into_owned()) };
    let content = text("content.xml")?;
    let mut book = Workbook::new();
    let mut losses = Losses::default();
    let (mut styles, mut papers) = (Styles::default(), Papers::default());
    if package.has("styles.xml") {
        read_styles(&text("styles.xml")?, &mut styles, &mut papers)?;
    }
    read_styles(&content, &mut styles, &mut papers)?;
    styles.set_default(&mut book);
    let sheets = outline(&content, &mut book, &mut losses)?;
    if sheets.is_empty() {
        return Err(Error::Damaged);
    }
    let no_results = body(&package, &content, &mut book, &sheets, &mut styles, &papers, &mut losses)?;
    if package.has("settings.xml") {
        settings::read(&text("settings.xml")?, &mut book)?;
    }
    let macros = package.names().any(|name| name.starts_with("Basic/") || name.starts_with("Scripts/"));
    if macros {
        losses.add("macros", None);
    }
    book.active = book.active.min(book.sheets().len() - 1);
    book.loaded(no_results);
    for loss in losses.0.iter().filter(|loss| LOST.contains(&loss.key)) {
        let kept = Kept { format: crate::FORMAT, name: loss.key.into(), data: Default::default() };
        match loss.sheet.and_then(|id| book.sheet_mut(id)) {
            Some(sheet) => sheet.kept.push(kept),
            None => book.kept.push(kept),
        }
    }
    Ok(Read { book, losses: losses.0, template: kind.ends_with("-template"), macros })
}

fn read_styles(xml: &str, styles: &mut Styles, papers: &mut Papers) -> Result<(), Error> {
    let mut reader = Reader::new(xml, NAMES);
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("office", "document-content" | "document-styles" | "styles" | "automatic-styles" | "master-styles" | "font-face-decls") => {}
            ("office", "body") => return Ok(()),
            _ => {
                if !styles.read(&tag, &mut reader)? && !papers.read(&tag, &mut reader)? {
                    reader.skip()?;
                }
            }
        }
    }
    Ok(())
}

/// All sheets first: formulas can only name those that exist.
fn outline(xml: &str, book: &mut Workbook, losses: &mut Losses) -> Result<Vec<SheetId>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut sheets = Vec::new();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("office", "document-content" | "body" | "spreadsheet") => {}
            ("table", "calculation-settings") => {
                book.as_shown = tag.attr("table", "precision-as-shown") == Some("true");
                let outside = reader.depth() - 1;
                while reader.depth() > outside {
                    if let Event::Start(tag) = reader.next()? {
                        if tag.key() == ("table", "iteration") && tag.attr("table", "status") == Some("enable") {
                            let usual = Repeats::default();
                            let number = |name: &str| tag.attr("table", name)?.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
                            book.repeats = Some(Repeats { most: number("steps").map_or(usual.most, |n| n as u32), change: number("maximum-difference").unwrap_or(usual.change) });
                        }
                        if tag.key() == ("table", "null-date") {
                            book.from_1904 = tag.attr("table", "date-value").is_some_and(|date| date.starts_with("1904"));
                        }
                    }
                }
            }
            ("table", "table") => {
                if sheets.len() == 10_000 {
                    return Err(Error::TooLarge);
                }
                let name = tag.attr("table", "name").unwrap_or("");
                let id = book.add_sheet(name).unwrap_or_else(|| {
                    losses.add("sheet-name", None);
                    let plain: String = name.chars().map(|c| if "[]:*?/\\'".contains(c) { '_' } else { c }).take(12).collect();
                    (1..).find_map(|n| book.add_sheet(&format!("{plain}_{n}"))).unwrap_or_default()
                });
                sheets.push(id);
                reader.skip()?;
            }
            _ => reader.skip()?,
        }
    }
    Ok(sheets)
}

/// A validation with the condition as text, until its areas are known.
struct Waiting {
    condition: String,
    base: String,
    rule: Validation,
}

fn body(package: &Package, xml: &str, book: &mut Workbook, sheets: &[SheetId], styles: &mut Styles, papers: &Papers, losses: &mut Losses) -> Result<bool, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let (mut waiting, mut validated) = (BTreeMap::new(), BTreeMap::new());
    let (mut cells, mut copies, mut no_results) = (0, Copies::default(), false);
    let mut next = sheets.iter();
    let mut frames = Vec::new();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("office", "document-content" | "body" | "spreadsheet") => {}
            ("table", "content-validations") => validations(&mut reader, &mut waiting)?,
            ("table", "table") => {
                let id = *next.next().ok_or(Error::Damaged)?;
                let own = tag.attr("table", "style-name").and_then(|name| styles.get("table", name)).cloned().unwrap_or_default();
                if let Some(sheet) = book.sheet_mut(id) {
                    (sheet.hidden, sheet.right_to_left, sheet.tab) = (own.hidden, own.right_to_left, own.tab);
                    sheet.usual_width = USUAL_WIDTH;
                    sheet.paper = own.page.and_then(|page| papers.pages.get(&page)).cloned().unwrap_or_default();
                }
                let mut table = Table { book, id, styles, losses, validated: &mut validated, cells: &mut cells, copies: &mut copies, no_results: &mut no_results, row: 0, column: 0, level: 0, hidden_group: false, frames: Vec::new() };
                table.attributes(&tag)?;
                table.read(&mut reader)?;
                table.tidy()?;
                let found = core::mem::take(&mut table.frames);
                frames.extend(found.into_iter().map(|frame| (id, frame)));
            }
            ("table", "named-expressions") => extras::names(&mut reader, book, None)?,
            ("table", "database-ranges") => extras::filters(&mut reader, book, losses)?,
            ("table", "data-pilot-tables") => pivot::read(&mut reader, book, losses)?,
            ("table", "tracked-changes") => {
                losses.add("changes", None);
                reader.skip()?;
            }
            _ => reader.skip()?,
        }
    }
    let mut files = BTreeMap::new();
    for (id, frame) in frames {
        if let Some((picture, more)) = frame.picture(package, book, id, styles, &mut files) {
            if more {
                losses.add("part", Some(id));
            }
            book.sheet_mut(id).ok_or(Error::Damaged)?.pictures.push(picture);
            continue;
        }
        match frame.chart(package, book, id) {
            // Something that the workbook does not know is not in the chart either.
            Some((chart, more)) => {
                if more {
                    losses.add("part", Some(id));
                }
                book.sheet_mut(id).ok_or(Error::Damaged)?.charts.push(chart);
            }
            None => losses.add("drawing", Some(id)),
        }
    }
    for ((name, sheet), areas) in validated {
        if !waiting.get(&name).is_some_and(|rule| validate(book, sheet, rule, areas)) {
            losses.add("validation", Some(sheet));
        }
    }
    Ok(no_results)
}

fn validations(reader: &mut Reader, waiting: &mut BTreeMap<String, Waiting>) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    let mut current: Option<String> = None;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let get = |name: &str| tag.attr("table", name).unwrap_or("");
        match tag.key() {
            ("table", "content-validation") => {
                let rule = Validation {
                    areas: Vec::new(),
                    allow: libsheet::sheet::Allow::List(Vec::new()),
                    empty_too: tag.attr("table", "allow-empty-cell") != Some("false"),
                    strict: true,
                    hint: None,
                    refusal: None,
                };
                waiting.insert(get("name").into(), Waiting { condition: get("condition").into(), base: get("base-cell-address").into(), rule });
                current = Some(get("name").into());
            }
            ("table", kind @ ("help-message" | "error-message")) => {
                let (title, shown) = (String::from(get("title")), tag.attr("table", "display") == Some("true"));
                let stops = !matches!(get("message-type"), "warning" | "information");
                let mut text = super::text::Text::default();
                let inside = reader.depth() - 1;
                while reader.depth() > inside {
                    if matches!(&reader.next()?, Event::Start(tag) if tag.key() == ("text", "p")) {
                        text.paragraph(reader)?;
                    }
                }
                let Some(one) = current.as_ref().and_then(|name| waiting.get_mut(name)) else { continue };
                let message = (shown && !(title.is_empty() && text.all.is_empty())).then_some((title, text.all));
                if kind == "help-message" {
                    one.rule.hint = message;
                } else {
                    one.rule.strict = shown && stops;
                    one.rule.refusal = message;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `false` when the condition is not known.
fn validate(book: &mut Workbook, sheet: SheetId, waiting: &Waiting, areas: Vec<Area>) -> bool {
    if waiting.condition.is_empty() {
        // Only a hint, everything is allowed
        return waiting.rule.hint.is_none();
    }
    let Some(first) = areas.first().map(|area| area.first) else { return true };
    let base = condition::address(book, sheet, &waiting.base).map_or(first, |(_, area)| area.first);
    let home = Home { book, sheet, down: i64::from(first.row) - i64::from(base.row), right: i64::from(first.column) - i64::from(base.column), base };
    let Some(allow) = condition::allow(&waiting.condition, &home) else { return false };
    let rule = Validation { areas, allow, ..waiting.rule.clone() };
    if let Some(sheet) = book.sheet_mut(sheet) {
        sheet.validations.push(rule);
    }
    true
}
