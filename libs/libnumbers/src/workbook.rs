//! What belongs to the whole file: its sheets and what lies on them.
use crate::{table, Error, FORMAT};
use alloc::{collections::BTreeSet, format, string::String, sync::Arc, vec::Vec};
use libiwork::{kind, proto::Message, App, Store};
use libsheet::{sheet::Kept, Loss, SheetId, Workbook};

/// Sheets that are made from one file
const MOST_SHEETS: usize = 5_000;
/// Things on all sheets together
const MOST_THINGS: usize = 100_000;
/// Cells that get their look although they are empty
const MOST_LOOKS: usize = 1 << 21;
/// Groups in groups
const DEPTH: usize = 16;

/// A workbook from a file.
#[derive(Debug)]
pub struct Read {
    pub book: Workbook,
    /// What did not find a place in the workbook
    pub losses: Vec<Loss>,
}

/// What all sheets need.
pub struct Common {
    pub losses: Vec<Loss>,
    /// Cells that may still get a look
    pub looks: usize,
}

#[derive(Default)]
struct Things {
    tables: Vec<u64>,
    seen: BTreeSet<u64>,
    chart: bool,
    drawing: bool,
}

/// Reads a file.
pub fn read(bytes: &[u8]) -> Result<Read, Error> {
    let store = Store::open(bytes.to_vec())?;
    if store.app() != Some(App::Numbers) {
        return Err(Error::NotAWorkbook);
    }
    let result = fill(&store);
    // At the limit nothing is found any more, which looks like damage.
    if store.is_exhausted() { Err(Error::TooLarge) } else { result }
}

fn fill(store: &Store) -> Result<Read, Error> {
    let root = store.object(1).ok_or(Error::Damaged)?.message;
    let mut book = Workbook::new();
    let mut common = Common { losses: Vec::new(), looks: MOST_LOOKS };
    let mut seen = BTreeSet::new();
    let mut left = MOST_THINGS;
    for id in root.references(1) {
        let sheet = store.object(id).ok_or(Error::Damaged)?.message;
        let mut things = Things { seen: core::mem::take(&mut seen), ..Things::default() };
        collect(store, sheet.references(2), 0, &mut things, &mut left)?;
        seen = core::mem::take(&mut things.seen);
        let name = sheet.text(1).unwrap_or_default();
        let mut first = None;
        for table in &things.tables {
            let title = || store.object(*table).and_then(|info| store.object(info.message.reference(2)?)?.message.text(8)).unwrap_or_default();
            let full = if things.tables.len() > 1 { format!("{name} - {}", title()) } else { name.clone() };
            let new = add(&mut book, &full, &mut common)?;
            page(&mut book, new, root, sheet);
            table::read(&mut book, new, store, *table, &mut common)?;
            first = first.or(Some(new));
        }
        // Without a table there is still a sheet, so that nobody misses it.
        let first = match first {
            Some(first) => first,
            None => add(&mut book, &name, &mut common)?,
        };
        for (_, key) in [(things.chart, "chart"), (things.drawing, "drawing")].into_iter().filter(|(yes, _)| *yes) {
            lose(&mut book, &mut common.losses, key, first);
        }
    }
    // Something that could not be read may have been a number.
    if store.is_damaged() || book.sheets().is_empty() {
        return Err(Error::Damaged);
    }
    book.active = book.sheets().iter().position(|sheet| !sheet.hidden).unwrap_or(0);
    let active = book.active;
    book.sheets_mut()[active].hidden = false;
    book.loaded(false);
    common.losses.sort();
    common.losses.dedup();
    Ok(Read { book, losses: common.losses })
}

/// The tables among the things on a sheet, also those in groups
fn collect(store: &Store, ids: impl Iterator<Item = u64>, depth: usize, things: &mut Things, left: &mut usize) -> Result<(), Error> {
    for id in ids {
        *left = left.checked_sub(1).ok_or(Error::TooLarge)?;
        if !things.seen.insert(id) {
            continue;
        }
        let object = store.object(id).ok_or(Error::Damaged)?;
        match object.kind {
            kind::TABLE => things.tables.push(id),
            kind::GROUP if depth < DEPTH => collect(store, object.message.references(2), depth + 1, things, left)?,
            other if kind::CHARTS.contains(&other) => things.chart = true,
            _ => things.drawing = true,
        }
    }
    Ok(())
}

/// Names something that is not taken over, now and before saving.
pub fn lose(book: &mut Workbook, losses: &mut Vec<Loss>, key: &'static str, id: SheetId) {
    let Some(sheet) = book.sheet_mut(id).filter(|sheet| sheet.kept.iter().all(|kept| kept.name != key)) else { return };
    sheet.kept.push(Kept { format: FORMAT, name: key.into(), data: Arc::from([]) });
    losses.push(Loss { key, sheet: Some(id) });
}

/// Adds a sheet, under a similar name if this one is taken, too long or not allowed.
fn add(book: &mut Workbook, name: &str, common: &mut Common) -> Result<SheetId, Error> {
    if book.sheets().len() >= MOST_SHEETS {
        return Err(Error::TooLarge);
    }
    if let Some(id) = book.add_sheet(name) {
        return Ok(id);
    }
    common.losses.push(Loss { key: "sheet-name", sheet: None });
    let short = |most: usize| -> String {
        let mut units = 0;
        let signs = name.chars().map(|sign| if "[]:*?/\\'".contains(sign) || sign.is_control() { '_' } else { sign });
        signs.take_while(|sign| {
            units += sign.len_utf16();
            units <= most
        }).collect()
    };
    if let Some(id) = book.add_sheet(short(31).trim()) {
        return Ok(id);
    }
    let start = short(24);
    let start = if start.trim().is_empty() { "Table" } else { start.trim() };
    (2..=MOST_SHEETS + 2).find_map(|n| book.add_sheet(&format!("{start} {n}"))).ok_or(Error::Damaged)
}

/// The paper and whether the sheet is hidden
fn page(book: &mut Workbook, id: SheetId, root: Message, from: Message) {
    let Some(sheet) = book.sheet_mut(id) else { return };
    sheet.hidden = from.flag(25) == Some(true);
    sheet.paper.landscape = from.flag(3) == Some(false);
    let is_sane = |size: &f64| (100.0..5_000.0).contains(size);
    if let Some((width, height)) = root.message(12).and_then(|size| Some((size.float(1).filter(is_sane)?, size.float(2).filter(is_sane)?))) {
        sheet.paper.size = (width.min(height), width.max(height));
    }
    if let Some(margins) = from.message(10) {
        // Top, left, bottom, right in the file
        sheet.paper.margins = [2, 1, 4, 3].map(|side| margins.float(side).unwrap_or(0.0).clamp(0.0, 500.0));
    }
}
