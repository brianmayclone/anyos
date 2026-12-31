//! The kinds of files. A new one is one more line in [`ALL`].
use alloc::{string::String, vec::Vec};
use libcsv::{Charset, Dialect, Reader, Writer};
use libxlsx::Kind;
use libsheet::{At, Loss, SheetId, StyleId, Value, Workbook};

pub enum Trouble {
    /// Not a file of this kind
    Other,
    Damaged,
    TooLarge,
    Password,
}

pub struct Opened {
    pub book: Workbook,
    /// What the workbook has no place for, as keys of [`loss`]
    pub losses: Vec<&'static str>,
    /// Saving must not write over it, such as a template
    pub copy: bool,
}

pub struct Format {
    pub name: &'static str,
    /// With commas between them. The first one is for new files.
    pub endings: &'static str,
    pub read: fn(&[u8]) -> Result<Opened, Trouble>,
    /// The sheet is the one that is shown, for files that hold only one
    pub write: fn(&Workbook, SheetId) -> Result<Vec<u8>, Trouble>,
    /// What this kind of file cannot hold of a workbook
    pub losses: fn(&Workbook) -> Vec<&'static str>,
}

/// The first one is suggested for new workbooks.
pub const ALL: &[Format] = &[
    Format { name: "XLSX workbook", endings: "xlsx", read: read_xlsx, write: |book, _| write_xlsx(book, Kind::Xlsx), losses: |book| xlsx_losses(book, Kind::Xlsx) },
    Format { name: "XLSX workbook with macros", endings: "xlsm", read: read_xlsx, write: |book, _| write_xlsx(book, Kind::Xlsm), losses: |book| xlsx_losses(book, Kind::Xlsm) },
    Format { name: "XLSX template", endings: "xltx", read: read_xlsx, write: |book, _| write_xlsx(book, Kind::Xltx), losses: |book| xlsx_losses(book, Kind::Xltx) },
    Format { name: "CSV text", endings: "csv,txt", read: read_text, write: |book, sheet| write_text(book, sheet, None), losses: plain_losses },
    Format { name: "Text with tabs", endings: "tsv,tab", read: read_text, write: |book, sheet| write_text(book, sheet, Some('\t')), losses: plain_losses },
];

pub fn of(path: &str) -> Option<&'static Format> {
    let ending = path.rsplit_once('.')?.1.to_ascii_lowercase();
    ALL.iter().find(|f| f.endings.split(',').any(|e| e == ending))
}

/// The text for a loss, in English for the translation.
pub fn loss(key: &str) -> &'static str {
    match key {
        "sheets" => "All sheets except the one that is shown",
        "formula" => "Formulas, only their results stay",
        "style" => "Some of the formatting",
        "chart" => "Charts",
        "comment" => "Comments",
        "macros" => "Macros",
        _ => "Special features of other programs",
    }
}

fn plain_losses(book: &Workbook) -> Vec<&'static str> {
    let mut out = Vec::new();
    let sheets = book.sheets();
    if sheets.len() > 1 {
        out.push("sheets");
    }
    let cells = || sheets.iter().flat_map(|s| s.rows()).flat_map(|(_, r)| r.cells());
    if cells().any(|(_, c)| c.formula.is_some()) {
        out.push("formula");
    }
    // Formats of dates come from typing a date and are seen in the text
    let looks = |id: StyleId| {
        let (mut style, usual) = (book.styles.get(id).clone(), book.styles.get(StyleId(0)));
        style.format = usual.format.clone();
        style != *usual
    };
    if cells().any(|(_, c)| looks(c.style)) || sheets.iter().any(|s| !s.merged.is_empty()) {
        out.push("style");
    }
    if sheets.iter().any(|s| !s.charts.is_empty()) {
        out.push("chart");
    }
    if sheets.iter().any(|s| !s.notes.is_empty()) {
        out.push("comment");
    }
    out
}

/// The library does not write charts that were made here.
fn xlsx_losses(book: &Workbook, kind: Kind) -> Vec<&'static str> {
    let mut out = keys(libxlsx::losses(book, kind));
    if book.sheets().iter().any(|s| !s.charts.is_empty()) {
        out.push("chart");
    }
    out
}

fn keys(losses: Vec<Loss>) -> Vec<&'static str> {
    losses.into_iter().map(|l| l.key).collect()
}

fn xlsx_trouble(error: libxlsx::Error) -> Trouble {
    match error {
        libxlsx::Error::NotAPackage => Trouble::Other,
        libxlsx::Error::Encrypted => Trouble::Password,
        libxlsx::Error::TooLarge => Trouble::TooLarge,
        _ => Trouble::Damaged,
    }
}

fn read_xlsx(bytes: &[u8]) -> Result<Opened, Trouble> {
    let read = libxlsx::read(bytes).map_err(xlsx_trouble)?;
    Ok(Opened { book: read.book, losses: keys(read.losses), copy: read.template })
}

fn write_xlsx(book: &Workbook, kind: Kind) -> Result<Vec<u8>, Trouble> {
    libxlsx::write(book, kind).map(|(bytes, _)| bytes).map_err(xlsx_trouble)
}

fn read_text(bytes: &[u8]) -> Result<Opened, Trouble> {
    // Pictures and programs are no tables
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) || bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"%PDF") {
        return Err(Trouble::Other);
    }
    let decoded = libcsv::decode(bytes, None);
    let mut book = crate::empty_book();
    let sheet = book.sheets()[0].id();
    let locale = book.locale;
    let today = book.now as i64;
    let mut reader = Reader::new(&decoded.text, Dialect::detect(&decoded.text));
    let mut fields = Vec::new();
    let mut row = 0;
    while reader.next_row(&mut fields) {
        if row >= libsheet::place::ROWS || fields.len() > libsheet::place::COLUMNS as usize {
            return Err(Trouble::TooLarge);
        }
        for (column, field) in fields.iter().enumerate().filter(|(_, f)| !f.text.is_empty()) {
            let text: &str = &field.text;
            // Telephone and part numbers keep their zeros
            let zeros = text.len() > 1 && text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit());
            let number = libnumfmt::input::read(text, locale, today).filter(|_| !zeros);
            let (value, style) = match number {
                Some(input) => {
                    let style = input.format.map_or(StyleId(0), |f| book.styles.changed(StyleId(0), |s| s.format = f.as_str().into()));
                    (Value::Number(input.number), style)
                }
                None => (Value::text(text), StyleId(0)),
            };
            book.load_value(sheet, At::new(row, column as u32), value, style);
        }
        row += 1;
    }
    Ok(Opened { book, losses: Vec::new(), copy: false })
}

/// What is seen in the cells. Without a separator the one of the language is used.
fn write_text(book: &Workbook, sheet: SheetId, separator: Option<char>) -> Result<Vec<u8>, Trouble> {
    let sheet = book.sheet(sheet).ok_or(Trouble::Other)?;
    let separator = separator.unwrap_or(if book.locale.decimal == ',' { ';' } else { ',' });
    let mut writer = Writer::new(Dialect { separator, quote: '"' });
    if let Some(used) = sheet.used() {
        for row in 0..=used.last.row {
            for column in 0..=used.last.column {
                let text: String = libsheet::show::cell(book, sheet, At::new(row, column), book.locale.language).text;
                writer.field(&text);
            }
            writer.end_row();
        }
    }
    // The mark tells other programs that it is UTF-8
    Ok(libcsv::encode(&writer.finish(), Charset::Utf8Mark).bytes)
}
