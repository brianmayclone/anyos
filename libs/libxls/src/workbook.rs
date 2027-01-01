//! What belongs to the whole file: sheets, names, texts and looks.
use crate::{formula::{self, Book, Kind, Names}, functions, record::{Data, Records}, sheet, styles::Styles, text::{self, Rich}, Error, FORMAT};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use libxlsx::common::Copies;
use libsheet::{formula::read_or_keep, sheet::Kept, workbook::Name, Area, At, Grammar, Loss, SheetId, Workbook};

/// A workbook from a file.
#[derive(Debug)]
pub struct Read {
    pub book: Workbook,
    /// What did not find a place in the workbook
    pub losses: Vec<Loss>,
    /// It is a template: saving makes a new file
    pub template: bool,
    /// It has macros. They are not taken over.
    pub macros: bool,
}

/// What all sheets need.
pub struct Common {
    pub styles: Styles,
    pub texts: Vec<Rich>,
    pub names: Names,
    pub losses: Vec<Loss>,
    /// Fonts in texts, links and shared formulas
    pub copies: Copies,
    /// LibreOffice writes this file. It puts 0 or an empty text where it has not calculated yet.
    pub unsure: bool,
}

struct Entry {
    at: usize,
    hidden: u8,
    kind: u8,
    name: String,
}

struct Defined {
    name: String,
    built_in: bool,
    hidden: bool,
    macros: bool,
    sheet: Option<u16>,
    steps: Vec<u8>,
    extra: Vec<u8>,
}

const BUILT_IN: [&str; 14] = [
    "Consolidate_Area", "Auto_Open", "Auto_Close", "Extract", "Database", "Criteria", "Print_Area", "Print_Titles", "Recorder",
    "Data_Form", "Auto_Activate", "Auto_Deactivate", "Sheet_Title", "_FilterDatabase",
];

/// Reads a file.
pub fn read(bytes: &[u8]) -> Result<Read, Error> {
    let container = libole::Container::open(bytes.to_vec())?;
    let stream = match container.read("Workbook") {
        Ok(stream) => stream,
        Err(libole::Error::Missing) if container.has("EncryptedPackage") => return Err(Error::Encrypted),
        Err(libole::Error::Missing) if container.has("Book") => return Err(Error::TooOld),
        Err(error) => return Err(error.into()),
    };
    let mut book = Workbook::new();
    let (mut entries, mut defined) = (Vec::new(), Vec::new());
    let mut common = Common { styles: Styles::default(), texts: Vec::new(), names: Names::default(), losses: Vec::new(), copies: Copies::default(), unsure: false };
    let (mut template, mut macros, mut active) = (false, false, 0);
    let mut records = Records::new(&stream, 0);
    let mut begun = false;
    while let Some(mut record) = records.next() {
        let data = &mut record.data;
        match record.kind {
            0x809 if !begun => {
                if data.u16()? != 0x600 {
                    return Err(Error::TooOld);
                }
                begun = true;
            }
            _ if !begun => return Err(Error::NotAWorkbook),
            0x0A => break,
            0x2F => return Err(Error::Encrypted),
            // 1 is the usual full precision
            0x0E => book.as_shown = data.u16()? == 0,
            0x22 => book.from_1904 = data.u16()? == 1,
            0x3D => {
                data.skip(10)?;
                active = data.u16()?.into();
            }
            0x5C => common.unsure = text::long(data).is_ok_and(|name| name.trim() == "Calc"),
            0x60 => template = true,
            0xD3 => macros = true,
            0x31 => common.styles.add_font(data)?,
            0x41E => common.styles.add_format(data)?,
            0xE0 => common.styles.add_look(data)?,
            0x92 => common.styles.set_colours(data)?,
            0x85 => entries.push(Entry { at: data.u32()? as usize, hidden: data.u8()? & 3, kind: data.u8()?, name: text::short(data)? }),
            0xFC => {
                data.skip(4)?;
                let count = data.u32()?;
                for _ in 0..count {
                    if data.is_empty() {
                        break;
                    }
                    common.texts.push(text::rich(data)?);
                }
            }
            0x1AE => {
                let (_, kind) = (data.u16()?, data.u16()?);
                let kind = match kind {
                    0x401 => Kind::Own,
                    0x3A01 => Kind::AddIns,
                    _ => Kind::Outside,
                };
                common.names.books.push(Book { kind, names: Vec::new() });
            }
            0x23 => {
                if let Some(book) = common.names.books.last_mut() {
                    data.skip(6)?;
                    let name = if book.kind == Kind::AddIns { functions::add_in(&text::short(data)?) } else { None };
                    book.names.push(name.unwrap_or("").into());
                }
            }
            0x17 => {
                for _ in 0..data.u16()? {
                    common.names.links.push((data.u16()?, data.u16()?, data.u16()?));
                }
            }
            0x18 => defined.push(name(data)?),
            _ => {}
        }
    }
    if entries.is_empty() {
        return Err(Error::Damaged);
    }
    common.styles.finish(&mut book)?;
    if common.styles.simplified {
        common.losses.push(Loss { key: "style", sheet: None });
    }

    // All sheets and names first: formulas can only name those that exist.
    let mut sheets = Vec::new();
    for entry in &entries {
        let id = add(&mut book, &entry.name, &mut common.losses);
        let sheet = book.sheet_mut(id).ok_or(Error::Damaged)?;
        sheet.very_hidden = entry.hidden == 2;
        sheet.hidden = entry.hidden != 0;
        common.names.sheets.push(sheet.name().into());
        sheets.push(id);
    }
    common.names.names = defined.iter().map(|one| (if one.built_in { format!("_xlnm.{}", one.name) } else { one.name.clone() }, one.sheet)).collect();
    define(&mut book, &defined, &sheets, &mut common)?;
    for (entry, id) in entries.iter().zip(&sheets) {
        if entry.kind == 0 {
            sheet::read(&mut book, *id, Records::new(&stream, entry.at), &mut common)?;
        } else {
            // A sheet that is a chart or has macros of Excel 4
            macros |= entry.kind != 2;
            lose(&mut book, &mut common.losses, if entry.kind == 2 { "chart" } else { "sheet" }, *id);
        }
    }
    macros |= container.streams().any(|(path, _)| path.starts_with("_VBA_PROJECT_CUR/"));
    if macros {
        common.losses.push(Loss { key: "macros", sheet: None });
        book.kept.push(kept("macros"));
    }
    book.active = active.min(book.sheets().len() - 1);
    book.loaded(common.unsure);
    common.losses.sort();
    common.losses.dedup();
    Ok(Read { book, losses: common.losses, template, macros })
}

fn kept(key: &str) -> Kept {
    Kept { format: FORMAT, name: key.into(), data: Arc::from([]) }
}

/// Names something that is not taken over, now and before saving.
pub fn lose(book: &mut Workbook, losses: &mut Vec<Loss>, key: &'static str, id: SheetId) {
    let loss = Loss { key, sheet: Some(id) };
    if !losses.contains(&loss) {
        losses.push(loss);
        if let Some(sheet) = book.sheet_mut(id) {
            sheet.kept.push(kept(key));
        }
    }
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

fn name(data: &mut Data) -> Result<Defined, Error> {
    let flags = data.u16()?;
    data.skip(1)?;
    let (count, size) = (data.u8()?, data.u16()?);
    data.skip(2)?;
    let sheet = data.u16()?.checked_sub(1);
    data.skip(4)?;
    let wide = data.u8()?;
    let mut name = text::letters(data, count.into(), wide)?;
    let mut built_in = flags & 0x20 != 0;
    if let Some(known) = name.chars().next().filter(|_| built_in).and_then(|c| BUILT_IN.get(c as usize)) {
        name = (*known).into();
    }
    // LibreOffice writes them a second time as names of the user.
    if let Some(known) = name.strip_prefix("_xlnm.") {
        (built_in, name) = (true, known.into());
    }
    let steps = data.take(size.into())?.into();
    Ok(Defined { name, built_in, hidden: flags & 1 != 0, macros: flags & 0x0E != 0, sheet, steps, extra: data.rest().into() })
}

fn define(book: &mut Workbook, defined: &[Defined], sheets: &[SheetId], common: &mut Common) -> Result<(), Error> {
    for one in defined {
        // Names of new functions and of macros mean nothing by themselves.
        if one.macros || one.steps.is_empty() || one.name.starts_with("_xlfn.") {
            continue;
        }
        let sheet = one.sheet.and_then(|place| sheets.get(usize::from(place))).copied();
        let text = formula::text(&one.steps, &mut Data::new(&one.extra), At::new(0, 0), &mut common.names)?;
        let Some(text) = text else {
            common.losses.push(Loss { key: if common.names.outside { "link" } else { "formula" }, sheet: None });
            continue;
        };
        if one.built_in {
            if let Some(sheet) = sheet {
                paper(book, sheet, &one.name, &text);
            }
            continue;
        }
        let formula = read_or_keep(book, sheet.unwrap_or(sheets[0]), &text, Grammar::XLSX);
        let taken = |other: &Name| other.sheet == sheet && libsheet::workbook::same_name(&other.name, &one.name);
        if !one.name.is_empty() && !book.names.iter().any(taken) {
            book.names.push(Name { name: one.name.clone(), sheet, formula, hidden: one.hidden });
        }
    }
    Ok(())
}

/// Names that say what is printed and where the filter is.
fn paper(book: &mut Workbook, id: SheetId, name: &str, text: &str) {
    let text = text.strip_prefix('(').and_then(|text| text.strip_suffix(')')).unwrap_or(text);
    let mut quoted = false;
    let parts = text.split(|c| {
        quoted ^= c == '\'';
        c == ',' && !quoted
    });
    let areas: Vec<Area> = parts.filter_map(|part| libsheet::formula::read_area(book, id, part, Grammar::XLSX)).map(|(_, area)| area).collect();
    let Some(sheet) = book.sheet_mut(id) else { return };
    match name {
        "Print_Area" => sheet.paper.area = areas.first().copied(),
        "Print_Titles" => {
            for area in areas {
                if area.whole_rows() {
                    sheet.paper.repeat_rows = Some((area.first.row, area.last.row));
                } else if area.whole_columns() {
                    sheet.paper.repeat_columns = Some((area.first.column, area.last.column));
                }
            }
        }
        "_FilterDatabase" => sheet.filter = areas.first().map(|area| libsheet::sheet::Filter { area: *area, tests: Default::default() }),
        _ => {}
    }
}
