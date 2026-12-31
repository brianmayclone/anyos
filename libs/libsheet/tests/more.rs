//! Every function against the results of LibreOffice, see more/libreoffice.py.
use libsheet::{At, Grammar, StyleId, Value, Workbook};

/// `formula <tab> result of anyCal <tab> reason`: where another result is right.
const KNOWN: &str = include_str!("more/differences.tsv");

fn show(value: &Value) -> String {
    match value {
        Value::Empty => "empty".into(),
        Value::Number(n) => format!("{n}"),
        Value::Text(t) => format!("\"{t}\""),
        Value::Bool(b) => format!("{b}").to_uppercase(),
        Value::Error(e) => e.code().into(),
    }
}

#[test]
fn more_as_in_libreoffice() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Sheet1").unwrap();
    book.now = 46387.5;
    for line in include_str!("more/data.tsv").lines() {
        let (place, text) = line.split_once('\t').unwrap();
        let at = At::parse(place).unwrap();
        if let Some(formula) = text.strip_prefix('=') {
            book.load_formula(sheet, at, formula, Grammar::XLSX, Value::Empty, StyleId(0));
        } else {
            let value = match text {
                "TRUE" => Value::Bool(true),
                "#N/A" => Value::Error(libsheet::Error::NotAvailable),
                " 7" | "007" => Value::text(text),
                _ => text.parse().map_or(Value::text(text), Value::Number),
            };
            book.load_value(sheet, at, value, StyleId(0));
        }
    }
    let expected: Vec<Vec<&str>> = include_str!("more/expected.tsv").lines().map(|l| l.split('\t').collect()).collect();
    for (at, line) in expected.iter().enumerate() {
        let place = At::new(at as u32 + 100, 25);
        let tree = libsheet::formula::read(&book, sheet, line[0], Grammar::ENGLISH).unwrap_or_else(|w| panic!("{}: {w:?}", line[0]));
        let mut formula = tree;
        if formula.wants_array() {
            formula.array = Some(libsheet::Area::cell(place));
        }
        book.load_tree(sheet, place, formula, Value::Empty, StyleId(0));
    }
    book.loaded(true);
    let known: std::collections::HashMap<&str, &str> = KNOWN.lines().filter_map(|l| l.split_once('\t').map(|(f, r)| (f, r.split('\t').next().unwrap()))).collect();
    let mut wrong = Vec::new();
    for (at, line) in expected.iter().enumerate() {
        let value = book.sheet(sheet).unwrap().value(At::new(at as u32 + 100, 25));
        let fits = match (value, line[1]) {
            _ if known.contains_key(line[0]) => show(value) == known[line[0]],
            (Value::Number(n), "number") => {
                let other: f64 = line[2].parse().unwrap_or(f64::NAN);
                *n == other || (n - other).abs() <= other.abs().max(1e-9) * 1e-11
            }
            (Value::Text(t), "string") => **t == *line[2],
            (Value::Text(t), "empty") => t.is_empty(),
            (Value::Bool(b), "boolean") => b.to_string().to_uppercase() == line[2],
            (Value::Error(e), "error") => e.code() == line[2] || line[2] == "Err:502" || line[2] == "Err:504" && *e == libsheet::Error::Value,
            _ => false,
        };
        if !fits {
            wrong.push(format!("{}\n    here {}, LibreOffice {} {}", line[0], show(value), line[1], line[2]));
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), expected.len(), wrong.join("\n"));
}
