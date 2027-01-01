//! The kinds of files. A new one is one more line in [`ALL`].
use alloc::vec::Vec;
use libcsv::{table::{self, Options}, Charset, Dialect};
use libxlsx::Kind;
use libsheet::{Loss, SheetId, StyleId, Workbook};

pub enum Trouble {
    /// Not a file of this kind
    Other,
    Damaged,
    TooLarge,
    Password,
    /// From Excel 95 or older
    TooOld,
    /// From Numbers '09 or older
    OldNumbers,
}

pub struct Opened {
    pub book: Workbook,
    /// What the workbook has no place for, as keys of [`loss`]
    pub losses: Vec<&'static str>,
    /// Saving must not write over it, such as a template
    pub copy: bool,
    /// It has macros. They stay in the file, but never run
    pub macros: bool,
    /// The decimal sign that was taken for a text file with numbers such as `1.234`, when
    /// nothing in the file shows what they mean
    pub unsure: Option<char>,
}

type Write = fn(&Workbook, SheetId) -> Result<Vec<u8>, Trouble>;

pub struct Format {
    pub name: &'static str,
    /// With commas between them. The first one is for new files.
    pub endings: &'static str,
    pub read: fn(&[u8]) -> Result<Opened, Trouble>,
    /// The sheet is the one that is shown, for files that hold only one
    ///
    /// `None` for kinds that are only read. Such a file opens as a new workbook
    pub write: Option<Write>,
    /// What this kind of file cannot hold of a workbook
    pub losses: fn(&Workbook) -> Vec<&'static str>,
}

impl Format {
    pub fn is_text(&self) -> bool {
        self.endings.starts_with("csv") || self.endings.starts_with("tsv")
    }
}

/// The first one is suggested for new workbooks.
pub const ALL: &[Format] = &[
    Format { name: "XLSX workbook", endings: "xlsx", read: read_xlsx, write: Some(|book, _| write_xlsx(book, Kind::Xlsx)), losses: |book| keys(libxlsx::losses(book, Kind::Xlsx)) },
    Format { name: "XLSX workbook with macros", endings: "xlsm", read: read_xlsx, write: Some(|book, _| write_xlsx(book, Kind::Xlsm)), losses: |book| keys(libxlsx::losses(book, Kind::Xlsm)) },
    Format { name: "XLSX template", endings: "xltx,xltm", read: read_xlsx, write: Some(|book, _| write_xlsx(book, Kind::Xltx)), losses: |book| keys(libxlsx::losses(book, Kind::Xltx)) },
    Format { name: "ODS workbook", endings: "ods", read: read_ods, write: Some(|book, _| write_ods(book, libods::Kind::Ods)), losses: |book| keys(libods::losses(book)) },
    Format { name: "ODS template", endings: "ots", read: read_ods, write: Some(|book, _| write_ods(book, libods::Kind::Ots)), losses: |book| keys(libods::losses(book)) },
    Format { name: "XLS workbook", endings: "xls,xlt", read: read_xls, write: None, losses: |_| Vec::new() },
    Format { name: "Numbers spreadsheet", endings: "numbers", read: read_numbers, write: None, losses: |_| Vec::new() },
    Format { name: "CSV text", endings: "csv,txt", read: read_text, write: Some(|book, sheet| write_text(book, sheet, None)), losses: plain_losses },
    Format { name: "Text with tabs", endings: "tsv,tab", read: read_text, write: Some(|book, sheet| write_text(book, sheet, Some('\t'))), losses: plain_losses },
];

pub fn of(path: &str) -> Option<&'static Format> {
    let ending = path.rsplit_once('.')?.1.to_ascii_lowercase();
    ALL.iter().find(|f| f.endings.split(',').any(|e| e == ending))
}

/// How to read a file. Its content counts more than its name.
pub fn reader(path: &str, bytes: &[u8]) -> fn(&[u8]) -> Result<Opened, Trouble> {
    if libole::is_container(bytes) {
        // Also what a password protects, whatever its name says
        return read_xls;
    }
    match of(path) {
        Some(format) if format.write.is_some() || format.endings == "numbers" => format.read,
        _ => read_xlsx,
    }
}

/// The name to suggest for a new workbook that was made from this file.
pub fn suggestion(name: &str) -> alloc::string::String {
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let ods = ending.eq_ignore_ascii_case("ots") || ending.eq_ignore_ascii_case("ods");
    alloc::format!("{stem}.{}", if ods { "ods" } else { "xlsx" })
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
        "drawing" => "Pictures and drawings",
        "pivotTable" => "Pivot tables",
        "condition" => "Some of the formats that follow the values",
        "validation" => "Rules for what may be typed into cells",
        "filter" => "Some of the filters",
        "sheet-name" => "Names of sheets that are not possible in the file",
        "data-table" => "Tables with several operations",
        "link" => "Links to other files, only their last values stay",
        "sheet" => "Sheets without cells, such as those of a chart or a macro",
        "changes" => "The list of tracked changes",
        "too-large" => "Rows or columns that have no room in the file",
        "cut-off" => "The end of the file, where a quotation mark is missing",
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
    if sheets.iter().any(|s| !s.pictures.is_empty()) {
        out.push("drawing");
    }
    if sheets.iter().any(|s| !s.notes.is_empty()) {
        out.push("comment");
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
    Ok(Opened { book: read.book, losses: keys(read.losses), copy: read.template, macros: read.macros, unsure: None })
}

fn write_xlsx(book: &Workbook, kind: Kind) -> Result<Vec<u8>, Trouble> {
    libxlsx::write(book, kind).map(|(bytes, _)| bytes).map_err(xlsx_trouble)
}

fn read_xls(bytes: &[u8]) -> Result<Opened, Trouble> {
    let read = libxls::read(bytes).map_err(|error| match error {
        libxls::Error::NotAWorkbook => Trouble::Other,
        libxls::Error::TooOld => Trouble::TooOld,
        libxls::Error::Encrypted => Trouble::Password,
        libxls::Error::TooLarge => Trouble::TooLarge,
        libxls::Error::Damaged => Trouble::Damaged,
    })?;
    // Macros do not get into the new file, they are one of the losses
    Ok(Opened { book: read.book, losses: keys(read.losses), copy: true, macros: false, unsure: None })
}

fn read_numbers(bytes: &[u8]) -> Result<Opened, Trouble> {
    let read = libnumbers::read(bytes).map_err(|error| match error {
        libnumbers::Error::NotAWorkbook => Trouble::Other,
        libnumbers::Error::TooOld => Trouble::OldNumbers,
        libnumbers::Error::Encrypted => Trouble::Password,
        libnumbers::Error::TooLarge => Trouble::TooLarge,
        libnumbers::Error::Damaged => Trouble::Damaged,
    })?;
    Ok(Opened { book: read.book, losses: keys(read.losses), copy: true, macros: false, unsure: None })
}

fn read_text(bytes: &[u8]) -> Result<Opened, Trouble> {
    read_text_with(bytes, None)
}

pub fn read_text_with(bytes: &[u8], decimal: Option<char>) -> Result<Opened, Trouble> {
    // Pictures and programs are no tables
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) || bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"%PDF") {
        return Err(Trouble::Other);
    }
    let locale = libnumfmt::Locale::of(crate::app().language);
    // Points and commas have the meaning of the file, not that of this computer
    let read = table::load(bytes, &anyos_std::i18n::tf("Sheet {}", &[&1]), &Options { charset: None, dialect: None, decimal, locale, text_only: false });
    if read.losses.iter().any(|l| l.key == "too-large") {
        return Err(Trouble::TooLarge);
    }
    Ok(Opened { losses: keys(read.losses), unsure: read.unsure.then_some(read.decimal), book: read.book, copy: false, macros: false })
}

/// Every digit of a number is kept. Without a separator the one of the language is used.
fn write_text(book: &Workbook, sheet: SheetId, separator: Option<char>) -> Result<Vec<u8>, Trouble> {
    let separator = separator.unwrap_or(if book.locale.decimal == ',' { ';' } else { ',' });
    // The mark tells other programs that it is UTF-8
    let file = table::save(book, sheet, Charset::Utf8Mark, Dialect { separator, quote: '"' }, book.locale);
    // The sheet is always there
    file.map(|f| f.bytes).ok_or(Trouble::TooLarge)
}

fn read_ods(bytes: &[u8]) -> Result<Opened, Trouble> {
    let read = libods::read(bytes).map_err(xlsx_trouble)?;
    Ok(Opened { book: read.book, losses: keys(read.losses), copy: read.template, macros: read.macros, unsure: None })
}

fn write_ods(book: &Workbook, kind: libods::Kind) -> Result<Vec<u8>, Trouble> {
    libods::write(book, kind).map(|(bytes, _)| bytes).map_err(xlsx_trouble)
}
