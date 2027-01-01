//! Pivot tables that the workbook can calculate itself. All others keep only their results.
use super::condition::address;
use alloc::{string::{String, ToString}, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error};
use libsheet::{pivot::{How, Pivot, Placed, FIELDS, VALUES}, Area, At, SheetId, Value, Workbook};

pub const HOWS: &[(&str, How)] = &[
    ("sum", How::Sum), ("count", How::Count), ("countnums", How::Numbers), ("average", How::Average), ("min", How::Least), ("max", How::Most), ("product", How::Product),
];

/// The name of a field is the title of its column. `None`: it has none, or none that every program
/// writes in the same way.
pub fn title(book: &Workbook, source: (SheetId, Area), field: u32) -> Option<String> {
    let (sheet, at) = (book.sheet(source.0)?, At::new(source.1.first.row, source.1.first.column + field));
    match sheet.value(at) {
        Value::Text(text) if !text.trim().is_empty() => Some(text.to_string()),
        Value::Number(n) if n.abs() < 1e9 && *n == f64::from(*n as i32) && &*book.styles.get(sheet.style(at)).format == "General" => Some(n.to_string()),
        _ => None,
    }
}

/// The column with this title. `None`: there is none, or more than one.
pub fn field(book: &Workbook, source: (SheetId, Area), name: &str) -> Option<u32> {
    let name = name.to_lowercase();
    let mut found = (0..source.1.columns()).filter(|n| title(book, source, *n).is_some_and(|title| title.to_lowercase() == name));
    found.next().filter(|_| found.next().is_none())
}

#[derive(Default)]
struct Field {
    name: String,
    place: String,
    how: String,
    /// Where the titles of several values stand
    values: bool,
    totals: Vec<String>,
    /// Not in a column of its own
    outline: bool,
}

/// All of them. `losses` gets the sheet of each one that is not known.
pub fn read(reader: &mut Reader, book: &mut Workbook, losses: &mut super::workbook::Losses) -> Result<(), Error> {
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        if tag.key() != ("table", "data-pilot-table") {
            losses.add("pivotTable", None);
            reader.skip()?;
            continue;
        }
        let home = book.sheets().first().map(|s| s.id()).unwrap_or_default();
        let target = tag.attr("table", "target-range-address").and_then(|text| address(book, home, text));
        let name = tag.attr("table", "name").unwrap_or("").into();
        // In both directions, and without a line for filters above it
        let plain = matches!(tag.attr("table", "grand-total"), None | Some("both")) && tag.attr("table", "show-filter-button") == Some("false") && !on(&tag, "identify-categories");
        let found = one(reader, book, home)?.filter(|_| plain);
        let known = target.zip(found).filter(|((_, area), pivot)| area.rows() as usize > pivot.titles());
        match known.and_then(|((id, area), pivot)| Some((book.sheet_mut(id)?, area, pivot))) {
            Some((sheet, area, pivot)) => sheet.pivots.push(Placed { name, pivot, area }),
            None => losses.add("pivotTable", target.map(|t| t.0)),
        }
    }
    Ok(())
}

fn on(tag: &Tag, name: &str) -> bool {
    tag.attr("table", name) == Some("true")
}

/// Reads one table to its end. `None`: it has something that would be lost.
fn one(reader: &mut Reader, book: &Workbook, home: SheetId) -> Result<Option<Pivot>, Error> {
    let outside = reader.depth() - 1;
    let (mut source, mut fields, mut known) = (None, Vec::<Field>::new(), true);
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let get = |name: &str| tag.attr("table", name).unwrap_or("");
        known &= match tag.key() {
            ("table", "source-cell-range") => {
                source = address(book, home, get("cell-range-address"));
                true
            }
            ("table", "data-pilot-field") => {
                fields.push(Field { name: get("source-field-name").into(), place: get("orientation").into(), how: get("function").into(), values: on(&tag, "is-data-layout-field"), ..Field::default() });
                true
            }
            ("table", "data-pilot-level") => !on(&tag, "show-empty") && tag.attr("calcext", "repeat-item-labels") != Some("true"),
            ("table", "data-pilot-subtotals" | "data-pilot-members") => true,
            ("table", "data-pilot-subtotal") => {
                fields.last_mut().ok_or(Error::Damaged)?.totals.push(get("function").into());
                true
            }
            ("table", "data-pilot-member") => get("display") != "false" && get("show-details") != "false",
            ("table", "data-pilot-display-info") => get("enabled") != "true",
            // The other order is only said, but not used, when somebody sorts by hand
            ("table", "data-pilot-sort-info") => matches!((get("sort-mode"), get("order")), ("manual", _) | ("" | "none" | "name", "" | "ascending")),
            ("table", "data-pilot-layout-info") => {
                fields.last_mut().ok_or(Error::Damaged)?.outline = !matches!(get("layout-mode"), "" | "tabular-layout");
                !on(&tag, "add-empty-lines")
            }
            // Only their names
            ("tableooo", "data-pilot-grand-total") => get("display") != "false",
            // Filters, groups, and what compares with other values
            _ => false,
        };
    }
    let Some(source) = source.filter(|_| known) else { return Ok(None) };
    Ok(pivot(book, source, &fields))
}

fn pivot(book: &Workbook, source: (SheetId, Area), fields: &[Field]) -> Option<Pivot> {
    let mut pivot = Pivot { source, rows: Vec::new(), columns: Vec::new(), values: Vec::new() };
    let in_place = |place: &'static str| fields.iter().filter(move |f| !f.values && f.place == place).collect::<Vec<_>>();
    let (rows, columns, values) = (in_place("row"), in_place("column"), in_place("data"));
    if rows.len() + columns.len() > FIELDS || values.len() > VALUES {
        return None;
    }
    let number = |f: &&Field| field(book, source, &f.name);
    pivot.rows = rows.iter().map(number).collect::<Option<_>>()?;
    pivot.columns = columns.iter().map(number).collect::<Option<_>>()?;
    pivot.values = values.iter().map(|f| Some((number(f)?, HOWS.iter().find(|h| h.0 == f.how)?.1))).collect::<Option<_>>()?;
    let others = fields.iter().any(|f| !f.values && !matches!(f.place.as_str(), "row" | "column" | "data" | "hidden"));
    // Only the outer fields of the rows have totals
    let totals = rows.iter().rev().skip(1).all(|f| f.totals == ["auto"]) && rows.last().is_none_or(|f| f.totals.is_empty()) && columns.iter().all(|f| f.totals.is_empty());
    let mut twice: Vec<u32> = pivot.rows.iter().chain(&pivot.columns).copied().collect();
    twice.sort();
    let count = twice.len();
    twice.dedup();
    // The titles of several values: only as the innermost line
    let layout = fields.iter().position(|f| f.values);
    let inner = pivot.values.len() == 1 || layout.is_some_and(|at| fields[at].place == "column" && fields[at..].iter().all(|f| f.values || f.place != "column"));
    let once = fields.iter().filter(|f| f.values).count() <= 1;
    let plain = !others && once && totals && inner && count == twice.len() && !rows.iter().any(|f| f.outline) && !pivot.values.is_empty();
    plain.then_some(pivot)
}
