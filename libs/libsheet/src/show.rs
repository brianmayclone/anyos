//! What a cell says, in the language of the user.
use crate::{formula::{names, Grammar}, place::{Area, At}, sheet::{Sheet, SheetId}, value::Value, workbook::Workbook};
use alloc::{string::String, vec::Vec};
use libnumfmt::{digits, Locale};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    /// The number format asks for it, such as `[Red]`
    pub colour: Option<u32>,
    pub number: bool,
    /// The result comes from the file and was not calculated
    pub frozen: bool,
}

/// The short date of files means that of the user.
pub fn local_format<'a>(code: &'a str, locale: &Locale) -> &'a str {
    match code {
        "m/d/yyyy" | "mm-dd-yy" | "m/d/yy" => locale.date_format(),
        "m/d/yyyy h:mm" | "m/d/yy h:mm" => match locale.date_format() {
            "dd.mm.yyyy" => "dd.mm.yyyy hh:mm",
            "dd/mm/yyyy" => "dd/mm/yyyy hh:mm",
            _ => code,
        },
        _ => code,
    }
}

pub fn cell(book: &Workbook, sheet: &Sheet, at: At, language: &str) -> Shown {
    let Some(cell) = sheet.cell(at) else { return Shown::default() };
    let mut shown = value(book, &cell.value, &book.styles.get(cell.style).format, language);
    shown.frozen = cell.formula.as_ref().is_some_and(|f| f.frozen);
    shown
}

pub fn value(book: &Workbook, value: &Value, format: &str, language: &str) -> Shown {
    let locale = Locale::of(language);
    let words = Grammar::of_language(language).words;
    let plain = |text: String| Shown { text, ..Shown::default() };
    match value {
        Value::Empty => Shown::default(),
        Value::Number(n) => {
            let shown = libnumfmt::show(*n, local_format(format, locale), locale, book.from_1904);
            Shown { text: shown.text, colour: shown.colour, number: true, frozen: false }
        }
        Value::Text(text) => {
            let shown = libnumfmt::show_text(text, format);
            Shown { colour: shown.colour, ..plain(shown.text) }
        }
        Value::Bool(value) => plain(names::boolean_name(*value, words).into()),
        Value::Error(error) => plain(names::error(*error, words).into()),
    }
}

/// About the selected cells, for the line at the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub sum: f64,
    pub average: Option<f64>,
    /// Cells that hold something
    pub count: u64,
    pub numbers: u64,
    pub least: Option<f64>,
    pub most: Option<f64>,
}

/// Cells that are hidden by a filter do not count, and none counts twice.
pub fn summary(book: &Workbook, sheet: SheetId, areas: &[Area]) -> Summary {
    let mut result = Summary::default();
    let Some(sheet) = book.sheet(sheet) else { return result };
    let mut list = Vec::new();
    for (nth, area) in areas.iter().enumerate() {
        for (at, cell) in sheet.cells(*area) {
            if cell.value.is_empty() || areas[..nth].iter().any(|a| a.contains(at)) || sheet.row(at.row).is_some_and(|r| r.filtered) {
                continue;
            }
            result.count += 1;
            if let Value::Number(n) = cell.value {
                list.push(n);
            }
        }
    }
    result.numbers = list.len() as u64;
    result.sum = crate::functions::sum(&list);
    result.average = (!list.is_empty()).then(|| result.sum / list.len() as f64);
    result.least = list.iter().copied().reduce(f64::min);
    result.most = list.iter().copied().reduce(f64::max);
    result
}

/// The text to change in the cell. Typed in again, it gives the same cell.
pub fn typed(book: &Workbook, sheet: &Sheet, at: At, grammar: Grammar) -> String {
    let Some(cell) = sheet.cell(at) else { return String::new() };
    if let Some(formula) = &cell.formula {
        return alloc::format!("={}", formula.text(book, grammar));
    }
    let format = &*book.styles.get(cell.style).format;
    match &cell.value {
        Value::Empty => String::new(),
        Value::Bool(value) => names::boolean_name(*value, grammar.words).into(),
        Value::Error(error) => names::error(*error, grammar.words).into(),
        Value::Text(text) => {
            let other = format != "@" && !matches!(super::edit::meaning(book, sheet.id(), text, grammar), Ok(super::edit::Meaning::Text));
            alloc::format!("{}{text}", if other || text.starts_with('\'') { "'" } else { "" })
        }
        Value::Number(n) => {
            if libnumfmt::code::is_date(format) {
                let (day, part) = (libm::floor(*n), *n - libm::floor(*n));
                let clock = if libm::fabs(part * 1440.0 - libm::round(part * 1440.0)) < 1e-6 { "hh:mm" } else { "hh:mm:ss" };
                let code = match (day, part) {
                    // A length of time such as 25:00 is no date
                    _ if *n >= 0.0 && ["[h", "[m", "[s"].iter().any(|f| format.to_ascii_lowercase().contains(f)) => alloc::format!("[h]{}", &clock[2..]),
                    (_, 0.0) if day > 0.0 => book.locale.date_format().into(),
                    (0.0, _) => String::from(clock),
                    _ => alloc::format!("{} {clock}", book.locale.date_format()),
                };
                let text = libnumfmt::show(*n, &code, book.locale, book.from_1904).text;
                // Only if nothing is lost
                if matches!(super::edit::meaning(book, sheet.id(), &text, grammar), Ok(super::edit::Meaning::Number(again, _)) if libm::fabs(again - n) < 1e-9) {
                    return text;
                }
            }
            let percent = libnumfmt::code::decimals(format).is_some() && format.contains('%');
            let number = if percent { digits::round(n * 100.0, 12) } else { *n };
            let text = libnumfmt::exact(number);
            alloc::format!("{}{}", if grammar.decimal == '.' { text } else { text.replace('.', grammar.decimal.encode_utf8(&mut [0; 4])) }, if percent { "%" } else { "" })
        }
    }
}
