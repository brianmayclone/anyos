//! From a file to a sheet and back.
//!
//! A wrong number is worse than a text. So a field only becomes a number if it cannot be
//! anything else: `007`, `1E5`, `3-4` and whole numbers with more than 15 digits stay texts, and
//! `=1+1` is never calculated.
use crate::{decode, encode, Charset, Dialect, Reader, Writer};
use alloc::{format, string::{String, ToString}, vec::Vec};
use libnumfmt::{code, digits::exact, input, show, Locale};
use libsheet::{place::{COLUMNS, ROWS}, sheet::SheetId, At, Loss, Style, StyleId, Value, Workbook};

/// What the user can choose. `None`: found out from the file.
#[derive(Clone, Copy)]
pub struct Options<'a> {
    pub charset: Option<Charset>,
    pub dialect: Option<Dialect>,
    /// The sign before decimal places, `.` or `,`
    pub decimal: Option<char>,
    /// The language of the user, for dates and if the file does not show the decimal sign
    pub locale: &'a Locale,
    /// Everything stays as it is written
    pub text_only: bool,
}

pub struct Import {
    pub book: Workbook,
    pub charset: Charset,
    pub dialect: Dialect,
    pub decimal: char,
    /// The file has numbers such as `1.234` and nothing in it shows what they mean. Better ask.
    pub unsure: bool,
    /// Letters that the character set does not have
    pub replaced: usize,
    pub losses: Vec<Loss>,
}

const MOST_CELLS: usize = 8_000_000;
/// Separators and texts of a file that is written, in bytes
const MOST_BYTES: u64 = 256 << 20;
/// Rows that are looked at to find the decimal sign
const SAMPLE: usize = 20_000;

/// Reads a file into a workbook with one sheet called `name`.
pub fn load(bytes: &[u8], name: &str, options: &Options) -> Import {
    let decoded = decode(bytes, options.charset);
    let dialect = options.dialect.unwrap_or_else(|| Dialect::detect(&decoded.text));
    let (decimal, unsure) = match options.decimal {
        Some(decimal) => (decimal, false),
        None => find_decimal(&decoded.text, dialect, options.locale),
    };
    let locale = with_decimal(options.locale, decimal);
    let mut book = Workbook::new();
    let sheet = book.add_sheet(name).or_else(|| book.add_sheet("CSV")).unwrap_or_default();
    let mut losses = Vec::new();
    let mut reader = Reader::new(&decoded.text, dialect);
    let mut fields = Vec::new();
    let (mut row, mut cells) = (0, 0);
    while reader.next_row(&mut fields) {
        cells += fields.len();
        if row == ROWS || fields.len() > COLUMNS as usize || cells > MOST_CELLS {
            losses.push(Loss { key: "too-large", sheet: Some(sheet) });
            if row == ROWS || cells > MOST_CELLS {
                break;
            }
        }
        for (column, field) in fields.iter().enumerate().take(COLUMNS as usize) {
            if field.text.is_empty() {
                continue;
            }
            let (value, format) = if options.text_only { (Value::text(&field.text), None) } else { value(&field.text, &locale) };
            let style = match format {
                Some(format) => book.styles.id(Style { format: format.as_str().into(), ..Style::default() }),
                None => StyleId(0),
            };
            book.load_value(sheet, At::new(row, column as u32), value, style);
        }
        row += 1;
    }
    if reader.is_cut_off() {
        losses.push(Loss { key: "cut-off", sheet: Some(sheet) });
    }
    losses.dedup();
    book.loaded(false);
    Import { book, charset: decoded.charset, dialect, decimal, unsure, replaced: decoded.replaced, losses }
}

fn with_decimal(locale: &Locale, decimal: char) -> Locale {
    let group = match (decimal == locale.decimal, decimal) {
        (true, _) => locale.group,
        (false, ',') => '.',
        (false, _) => ',',
    };
    Locale { language: locale.language, decimal, group, date: locale.date, order: locale.order, months: locale.months, short_months: locale.short_months, days: locale.days, short_days: locale.short_days, currency: locale.currency }
}

/// Digits, points and commas, without a sign, percent or currency around them.
fn core(text: &str) -> &str {
    text.trim_matches(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
}

/// The decimal sign, and whether the file leaves it open.
fn find_decimal(text: &str, dialect: Dialect, locale: &Locale) -> (char, bool) {
    // How many numbers only make sense with this sign: `1,5` and `1.234,50`
    let (mut points, mut commas, mut open) = (0u32, 0u32, false);
    let mut reader = Reader::new(text, dialect);
    let mut fields = Vec::new();
    for _ in 0..SAMPLE {
        if !reader.next_row(&mut fields) {
            break;
        }
        for field in &fields {
            let number = core(&field.text);
            if number.is_empty() || number.len() > 40 || !number.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')) {
                continue;
            }
            let Some(last) = number.rfind(['.', ',']) else { continue };
            let sign = number.as_bytes()[last];
            let count = number.bytes().filter(|b| *b == sign).count();
            let other = number.bytes().any(|b| matches!(b, b'.' | b',') && b != sign);
            let after = number.len() - last - 1;
            if after == 0 {
                continue;
            }
            let votes = if sign == b'.' { (&mut points, &mut commas) } else { (&mut commas, &mut points) };
            match (count, other) {
                // Dates such as 31.12.2026 say nothing.
                (2.., false) if number.split(sign as char).skip(1).all(|group| group.len() == 3) => *votes.1 += 1,
                (2.., _) => {}
                (_, true) => *votes.0 += 1,
                // `1.234` can be both, `0.123` and `1234.567` cannot.
                _ if after == 3 && (1..=3).contains(&last) && !number.starts_with('0') => open = true,
                _ => *votes.0 += 1,
            }
        }
    }
    match points.cmp(&commas) {
        core::cmp::Ordering::Greater => ('.', open && commas > 0),
        core::cmp::Ordering::Less => (',', open && points > 0),
        // Commas between the fields leave the point for the numbers.
        _ if dialect.separator == ',' => ('.', open),
        _ => (locale.decimal, open),
    }
}

/// What a field means, and the format that shows it so.
fn value(text: &str, locale: &Locale) -> (Value, Option<String>) {
    let as_text = || (Value::text(text), None);
    match text {
        "TRUE" | "true" => return (Value::Bool(true), None),
        "FALSE" | "false" => return (Value::Bool(false), None),
        _ => {}
    }
    let trimmed = text.trim();
    let digits = trimmed.bytes().filter(u8::is_ascii_digit).count();
    let unsigned = trimmed.trim_start_matches(['-', '+']);
    let first = unsigned.bytes().next().unwrap_or(b' ');
    // A plus sign begins the number of a telephone as well.
    if digits == 0 || trimmed.starts_with('+') || trimmed.contains('\n') {
        return as_text();
    }
    let is_number = unsigned.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'\''));
    if is_number {
        // `007` is the number of an article, `0,5` is a half.
        let zeros = first == b'0' && unsigned.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        // A long number without places is that of an account. As a number it would lose its end.
        let long = digits > 15 && !unsigned.contains(locale.decimal);
        // Without a digit in front it is `.5`, or the end of a sentence.
        if zeros || long || !unsigned.ends_with(|c: char| c.is_ascii_digit()) {
            return as_text();
        }
    }
    if let Some(at) = unsigned.find(['e', 'E']) {
        // `1E5` may be a name, `1.5E+05` is not.
        let looks_like_number = unsigned[..at].contains(locale.decimal) || unsigned[at + 1..].starts_with(['+', '-']);
        if unsigned[..at].bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')) && !looks_like_number {
            return as_text();
        }
    }
    let Some(found) = input::read(trimmed, locale, 0) else { return as_text() };
    let is_date = found.format.as_ref().is_some_and(|format| code::is_date(format));
    // A day needs a year, or `3-4` becomes one. A fraction such as `1/2` may be anything.
    let has_time = trimmed.contains(':');
    if is_date && !has_time && !has_year(trimmed) || found.format.as_ref().is_some_and(|format| format.contains("?/")) {
        return as_text();
    }
    if !found.number.is_finite() || (is_date && found.number < 0.0) {
        return as_text();
    }
    // Grouped numbers and percent keep their look, plain ones need no format.
    let mut format = found.format;
    if is_date && has_time && !is_number {
        let seconds = trimmed.matches(':').count() > 1;
        format = format.map(|format| if seconds && format.ends_with("mm") && format.contains(' ') { format!("{format}:ss") } else { format });
    }
    (Value::number(found.number), format)
}

/// Three parts, so there is a year. With two digits it is one only if the day is written out.
fn has_year(text: &str) -> bool {
    let parts: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).collect();
    parts.len() >= 3 && parts.iter().any(|part| part.len() == 4 && part.bytes().all(|b| b.is_ascii_digit()))
        || parts.len() == 3 && parts.iter().all(|part| part.len() == 2) && text.contains(['.', '/'])
}

pub struct Export {
    pub bytes: Vec<u8>,
    /// Letters that the character set does not have, written as `?`
    pub replaced: usize,
    pub losses: Vec<Loss>,
}

/// Writes the values of one sheet. Numbers keep all their digits, whatever the cell shows.
/// `None` if there is no such sheet or the file would be too large.
pub fn save(book: &Workbook, id: SheetId, charset: Charset, dialect: Dialect, locale: &Locale) -> Option<Export> {
    let sheet = book.sheet(id)?;
    let mut losses = Vec::new();
    let mut out = Writer::new(dialect);
    let (mut formulas, mut styles) = (false, false);
    let used = sheet.used();
    let columns = used.map_or(0, |used| used.last.column + 1);
    // Two cells far apart need a separator for every cell between them, and cells may share a long text.
    let texts = sheet.rows().flat_map(|(_, row)| row.cells()).map(|(_, cell)| if let Value::Text(text) = &cell.value { text.len() as u64 } else { 0 });
    if texts.sum::<u64>() + used.map_or(0, |used| u64::from(used.last.row + 1) * u64::from(columns)) > MOST_BYTES {
        return None;
    }
    let mut next = 0;
    for (at, row) in sheet.rows() {
        if row.cells().iter().all(|(_, cell)| cell.value.is_empty()) {
            continue;
        }
        while next <= at {
            let cells = if next == at { row.cells() } else { &[] };
            let mut cells = cells.iter().peekable();
            for column in 0..columns {
                match cells.next_if(|(place, _)| *place == column) {
                    Some((_, cell)) => {
                        formulas |= cell.formula.is_some();
                        styles |= cell.style != StyleId(0);
                        out.field(&text(&cell.value, &book.styles.get(cell.style).format, locale, book.from_1904));
                    }
                    None => out.field(""),
                }
            }
            out.end_row();
            next += 1;
        }
    }
    for (lost, key) in [(formulas, "formula"), (styles, "style"), (!sheet.charts.is_empty(), "chart"), (!sheet.pictures.is_empty(), "drawing"), (!sheet.notes.is_empty(), "comment")] {
        if lost {
            losses.push(Loss { key, sheet: Some(id) });
        }
    }
    if book.sheets().iter().any(|other| other.id() != id && other.used().is_some()) {
        losses.push(Loss { key: "sheets", sheet: None });
    }
    let encoded = encode(&out.finish(), charset);
    Some(Export { bytes: encoded.bytes, replaced: encoded.replaced, losses })
}

fn text(value: &Value, format: &str, locale: &Locale, from_1904: bool) -> String {
    let number = match value {
        Value::Empty => return String::new(),
        Value::Text(text) => return text.to_string(),
        Value::Bool(on) => return String::from(if *on { "TRUE" } else { "FALSE" }),
        Value::Error(error) => return String::from(error.code()),
        Value::Number(number) => *number,
    };
    let is_date = code::is_date(format);
    if is_date || format.contains('%') {
        // What the cell shows, if it is the whole number
        let days = if from_1904 && is_date { 1462.0 } else { 0.0 };
        let whole = |text: &str| input::read(text, locale, 0).is_some_and(|read| read.number - days == number);
        let mut formats = Vec::from([format.to_string()]);
        if is_date && number >= 0.0 {
            let date = locale.date_format();
            formats.extend([String::from(date), format!("{date} hh:mm"), format!("{date} hh:mm:ss")]);
        }
        for format in formats {
            let shown = show(number, &format, locale, from_1904).text;
            if whole(&shown) && (!is_date || format.contains(['h', 's']) || has_year(&shown)) {
                return shown;
            }
        }
    }
    exact(number).replace('.', locale.decimal.encode_utf8(&mut [0; 4]))
}
