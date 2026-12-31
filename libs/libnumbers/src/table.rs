//! One table as one sheet.
use crate::{format, look::Looks, workbook::{lose, Common}, Error};
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use libiwork::{grid::{Grid, Line}, kind, proto::Message, value::{show, Format, Signs, Value as From}, Store};
use libsheet::{sheet::Column, Area, At, SheetId, StyleId, Value, Workbook};

const POINT: f64 = 12_700.0;
/// Letters in one cell, as in XLSX files
const LONGEST: usize = 32_767;

/// Kinds of lists with values that several cells share
const CHOICES: u64 = 7;
const CONDITIONS: u64 = 9;

fn length(points: f64) -> u32 {
    (points.clamp(0.0, 2000.0) * POINT) as u32
}

/// The number of the list, if the cell is a menu
fn menu(format: Option<Format>) -> Option<u64> {
    let format = format?.0;
    format.number(39).filter(|_| format.number(1) == Some(266))
}

/// Text as a cell can show it. Pictures in it leave a sign that means nothing.
fn plain(text: &str) -> String {
    let signs = text.chars().filter_map(|sign| match sign {
        '\u{2028}' | '\u{2029}' | '\u{b}' | '\r' => Some('\n'),
        '\n' | '\t' => Some(sign),
        '\u{FFFC}' => None,
        sign => (!sign.is_control()).then_some(sign),
    });
    signs.take(LONGEST).collect()
}

struct Rich {
    text: String,
    link: Option<String>,
    /// Letters differ, or there is more than text.
    simplified: bool,
}

fn rich(store: &Store, id: u64) -> Rich {
    let Some(storage) = store.object(id).map(|object| object.message) else {
        return Rich { text: String::new(), link: None, simplified: true };
    };
    let text = storage.text(3).unwrap_or_default();
    let named = |field: u32| storage.message(field).into_iter().flat_map(|table| table.messages(1)).filter_map(|entry| entry.reference(2));
    let link = named(11).find_map(|id| store.of_kind(id, &[kind::LINK])?.text(2)).filter(|link| !link.is_empty());
    Rich { simplified: text.contains('\u{FFFC}') || named(8).next().is_some(), text: plain(&text), link }
}

/// Author and text, with the answers below
fn note(store: &Store, id: u64) -> Option<(String, String)> {
    let author = |note: Message| note.reference(3).and_then(|id| store.object(id)?.message.text(1)).unwrap_or_default();
    let first = store.object(id)?.message;
    let mut text = plain(&first.text(1).unwrap_or_default());
    for answer in first.references(4).take(100).filter_map(|id| store.object(id)) {
        text.push_str("\n\n");
        let name = author(answer.message);
        if !name.is_empty() {
            text.push_str(&name);
            text.push_str(": ");
        }
        text.push_str(&plain(&answer.message.text(1).unwrap_or_default()));
    }
    Some((author(first), text))
}

/// What a menu shows. Files until 2016 only store its place in the list, where the first one is
/// "nothing". The place itself would be a wrong number.
fn choice(choices: Option<Message>, store: &Store, list: u64, place: i128) -> Value {
    let list = choices.and_then(|all| all.messages(3).find(|entry| entry.number(1) == Some(list))?.reference(4));
    let mut items = list.and_then(|id| store.object(id)).into_iter().flat_map(|list| list.message.messages(2));
    let found = items.next().filter(|first| first.number(1) == Some(1)).and_then(|first| {
        let item = match usize::try_from(place).ok()? {
            0 => first,
            place => items.nth(place - 1)?,
        };
        match item.number(1)? {
            1 => Some(Value::Empty),
            2 => item.message(2)?.flag(1).map(Value::Bool),
            4 => item.message(4)?.float(1).map(Value::number),
            5 => Some(Value::text(&plain(&item.message(5)?.text(1)?))),
            _ => None,
        }
    });
    found.unwrap_or(Value::Error(libsheet::Error::NotAvailable))
}

pub fn read(book: &mut Workbook, id: SheetId, store: &Store, table: u64, common: &mut Common) -> Result<(), Error> {
    let grid = Grid::read(store, table)?;
    let model = grid.model;
    let mut looks = Looks::new(store, &grid);
    let mut cells: Vec<(At, Value, StyleId)> = Vec::new();
    let (mut notes, mut links) = (BTreeMap::new(), BTreeMap::new());
    let mut styles: BTreeMap<(StyleId, Arc<str>), StyleId> = BTreeMap::new();
    let mut lost = |key: &'static str, yes: bool, book: &mut Workbook| {
        if yes {
            lose(book, &mut common.losses, key, id);
        }
    };

    let data = model.message(4).unwrap_or_default();
    let choices = data.reference(16).and_then(|id| store.object(id)).map(|object| object.message);

    // Empty cells have a look too, as long as the table is not huge.
    let all = grid.rows.len().saturating_mul(grid.columns.len());
    let whole = all <= common.looks;
    common.looks -= if whole { all } else { 0 };
    lost("style", !whole, book);
    let places: Vec<(u32, u32)> = if whole {
        (0..grid.rows.len() as u32).flat_map(|row| (0..grid.columns.len() as u32).map(move |column| (row, column))).collect()
    } else {
        grid.cells.keys().copied().collect()
    };
    for (row, column) in places {
        let at = At::new(row, column);
        let look = book.styles.id(looks.at(&grid, row as usize, column as usize));
        let Some(cell) = grid.cells.get(&(row, column)) else {
            cells.push((at, Value::Empty, look));
            continue;
        };
        lost("formula", cell.formula.is_some(), book);
        let (code, known) = format::code(&cell.value, cell.format);
        lost("style", !known, book);
        let mut code: Arc<str> = Arc::from(code);
        let is_box = cell.format.is_some_and(|format| format.0.number(1) == Some(263));
        let value = match &cell.value {
            From::Empty => Value::Empty,
            From::Number(number) if is_box => Value::Bool(number.digits != 0),
            From::Number(number) if menu(cell.format).is_some() => {
                let place = if number.exponent < 0 { -1 } else { number.to_f64() as i128 };
                choice(choices, store, menu(cell.format).unwrap_or(0), place)
            }
            From::Number(number) | From::Currency(number) => Value::number(number.to_f64()),
            From::Text(text) => Value::text(&plain(text)),
            From::Rich(rich_id) => {
                let found = rich(store, *rich_id);
                lost("style", found.simplified, book);
                if let Some(link) = found.link {
                    links.insert(at, link);
                }
                Value::text(&found.text)
            }
            From::Date(seconds) => match format::day(*seconds) {
                Some(day) => Value::number(day),
                // Sheets do not know this day. A wrong one would be worse than a text.
                None => {
                    code = Arc::from("General");
                    Value::text(&show(&cell.value, None, Signs::default()).0)
                }
            },
            From::Bool(yes) => Value::Bool(*yes),
            From::Duration(seconds) => Value::number(seconds / 86_400.0),
            From::Error => Value::Error(libsheet::Error::Value),
        };
        if let Some(note) = cell.comment.and_then(|id| note(store, id)) {
            notes.insert(at, note);
        }
        let style = *styles.entry((look, code)).or_insert_with_key(|(look, code)| book.styles.changed(*look, |style| style.format = code.clone()));
        cells.push((at, value, style));
    }

    let filled = |field: u32| data.reference(field).and_then(|id| store.object(id)).filter(|list| list.message.message(3).is_some()).and_then(|list| list.message.number(1));
    lost("condition", filled(18) == Some(CONDITIONS), book);
    lost("validation", filled(16) == Some(CHOICES) || filled(21).is_some(), book);
    lost("filter", model.number(40).unwrap_or(0) > 0, book);
    lost("pivotTable", store.object(table).is_some_and(|info| info.message.flag(16) == Some(true)), book);

    let sheet = book.sheet_mut(id).ok_or(Error::Damaged)?;
    for (at, value, style) in cells.into_iter().filter(|(at, ..)| at.inside()) {
        let cell = sheet.cell_mut(at);
        (cell.value, cell.style) = (value, style);
    }
    (sheet.notes, sheet.links) = (notes, links);
    let usual = |field: u32, old: u32| model.float(field).filter(|size| *size > 0.0).map_or(old, length);
    (sheet.usual_height, sheet.usual_width) = (usual(16, sheet.usual_height), usual(17, sheet.usual_width));
    let differs = |line: &Line| line.size.is_some() || line.is_hidden;
    for (at, line) in grid.columns.iter().enumerate().filter(|(_, line)| differs(line)) {
        sheet.columns.insert(at as u32, Column { width: line.size.map(length), hidden: line.is_hidden, ..Column::default() });
    }
    for (at, line) in grid.rows.iter().enumerate().filter(|(_, line)| differs(line)) {
        let row = sheet.row_mut(at as u32);
        (row.height, row.hidden) = (line.size.map(length), line.is_hidden);
    }
    let corner = |row: usize, column: usize| At::new(row as u32, column as u32);
    sheet.merged = grid.areas.iter().map(|a| Area::new(corner(a.row, a.column), corner(a.row + a.rows - 1, a.column + a.columns - 1))).collect();
    let (heads, sides) = (grid.header_rows as u32, grid.header_columns as u32);
    let is_on = |field: u32| model.flag(field) == Some(true);
    sheet.frozen = (if is_on(12) { heads } else { 0 }, if is_on(13) { sides } else { 0 });
    sheet.paper.repeat_rows = (is_on(29) && heads > 0).then(|| (0, heads - 1));
    sheet.paper.repeat_columns = (is_on(32) && sides > 0).then(|| (0, sides - 1));
    Ok(())
}
