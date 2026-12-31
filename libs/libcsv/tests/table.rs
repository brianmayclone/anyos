//! Fields and cells.
use libcsv::{table::{load, save, Import, Options}, Charset, Dialect};
use libnumfmt::Locale;
use libsheet::{At, Loss, Style, StyleId, Value, Workbook};

fn open(text: &str, language: &str) -> Import {
    load(text.as_bytes(), "Data", &Options { charset: None, dialect: None, decimal: None, locale: Locale::of(language), text_only: false })
}

fn values(import: &Import) -> Vec<Value> {
    let sheet = &import.book.sheets()[0];
    sheet.rows().flat_map(|(_, row)| row.cells().iter().map(|(_, cell)| cell.value.clone())).collect()
}

fn n(number: f64) -> Value {
    Value::Number(number)
}

#[test]
fn german_numbers() {
    let import = open("1,5;1.234,50;-3;0,19;12 %;7,00 €;31.12.2026;12:30;1.234\r\n", "de");
    assert_eq!((import.decimal, import.unsure, import.dialect), (',', false, Dialect::SEMICOLON));
    assert_eq!(values(&import), [n(1.5), n(1234.5), n(-3.0), n(0.19), n(0.12), n(7.0), n(46387.0), n(12.5 / 24.0), n(1234.0)]);
}

#[test]
fn an_english_file_on_a_german_computer() {
    let import = open("a,1.234,1234.56,\"1,234.56\"\n", "de");
    assert_eq!((import.decimal, import.unsure), ('.', false));
    assert_eq!(values(&import), [Value::text("a"), n(1.234), n(1234.56), n(1234.56)]);
    let import = open("1.234;5.678\n", "de");
    assert_eq!((import.decimal, import.unsure), (',', true));
    let import = open("1.234;5.6\n", "de");
    assert_eq!((import.decimal, import.unsure), ('.', false));
    assert_eq!(values(&import), [n(1.234), n(5.6)]);
}

#[test]
fn what_only_looks_like_a_number_stays_a_text() {
    let texts = ["007", "00", "1E5", "3-4", "1/2", "+49301234", "1234567890123456", "=1+1", "MARCH1", "1.2", "12.", "0049 30 1234", "2-Mar", "1.2.3", "DE89370400440532013000", "192.168.1.10", "1.2.2026.4"];
    let text = texts.join(";") + ";1,5";
    let options = Options { charset: None, dialect: None, decimal: Some(','), locale: Locale::of("de"), text_only: false };
    let import = load(text.as_bytes(), "Data", &options);
    let mut found = values(&import);
    assert_eq!(found.pop(), Some(n(1.5)));
    let expected: Vec<Value> = texts.iter().map(|text| Value::text(text)).collect();
    assert_eq!(found, expected);
    for (text, number) in [("1.5E+05", 150_000.0), ("2E-3", 0.002), ("0.5", 0.5), ("0", 0.0), ("2026-12-31", 46387.0), ("2026-12-31T12:00", 46387.5), ("123456789012345", 123_456_789_012_345.0)] {
        assert_eq!(values(&open(&format!("x,{text}\n"), "en"))[1], n(number), "{text}");
    }
}

#[test]
fn out_and_in_again() {
    let mut book = Workbook::new();
    let id = book.add_sheet("A").unwrap();
    let other = book.add_sheet("B").unwrap();
    book.load_value(other, At::new(0, 0), n(1.0), StyleId(0));
    let style = |book: &mut Workbook, format: &str| book.styles.id(Style { format: format.into(), ..Style::default() });
    let values = [
        ("General", 0.1 + 0.2), ("0.0", 1.0 / 3.0), ("#,##0.00", 1_234_567.891), ("0%", 0.19), ("0%", 0.195), ("mmm yy", 46387.0), ("dd.mm.yyyy", 46387.5),
        ("h:mm", 0.52), ("0.00E+00", 1.5e300), ("General", 1e-9), ("0", -5.0),
    ];
    for (row, (format, number)) in values.into_iter().enumerate() {
        let style = style(&mut book, format);
        book.load_value(id, At::new(row as u32 + 1, 1), n(number), style);
    }
    book.load_value(id, At::new(20, 0), Value::text("a;\"b\"\nc"), StyleId(0));
    for (language, dialect) in [("de", Dialect::SEMICOLON), ("en", Dialect::COMMA), ("de", Dialect::TAB)] {
        let export = save(&book, id, Charset::Utf8Mark, dialect, Locale::of(language)).unwrap();
        assert_eq!(export.losses, [Loss { key: "style", sheet: Some(id) }, Loss { key: "sheets", sheet: None }]);
        let text = String::from_utf8(export.bytes.clone()).unwrap();
        let again = load(&export.bytes, "A", &Options { charset: None, dialect: None, decimal: None, locale: Locale::of(language), text_only: false });
        let sheet = &again.book.sheets()[0];
        for (row, (format, number)) in values.into_iter().enumerate() {
            let Value::Number(found) = sheet.value(At::new(row as u32 + 1, 1)) else { panic!("{language} {format} {number}: {text}") };
            assert!((found - number).abs() <= number.abs() * 1e-15, "{language} {format} {number}: {found}\n{text}");
        }
        assert_eq!(sheet.value(At::new(20, 0)), &Value::text("a;\"b\"\nc"));
        assert_eq!(sheet.used().unwrap().last, At::new(20, 1));
    }
}

#[test]
fn a_quote_that_never_ends_is_named() {
    assert_eq!(open("a;\"b\nc", "de").losses.len(), 1);
}

#[test]
fn cells_far_apart_do_not_fill_the_memory() {
    let mut book = Workbook::new();
    let id = book.add_sheet("A").unwrap();
    book.load_value(id, At::new(0, 16_383), Value::Number(1.0), StyleId(0));
    let write = |book: &Workbook| save(book, id, Charset::Utf8Mark, Dialect { separator: ';', quote: '"' }, Locale::of("de"));
    assert!(write(&book).is_some());
    book.load_value(id, At::new(1_048_575, 0), Value::Number(1.0), StyleId(0));
    assert!(write(&book).is_none());
}
