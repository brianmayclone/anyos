//! Results of pivot tables, and that every number is the one SUMIFS and its relatives give.
use libsheet::{pivot::{How, Kind, Pivot, Table, Trouble, Words}, Area, At, Grammar, SheetId, StyleId, Value, Workbook};

fn show(value: &Value) -> String {
    match value {
        Value::Empty => String::new(),
        Value::Number(n) => n.to_string(),
        Value::Text(t) => t.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Error(e) => e.code().into(),
    }
}

fn run(book: &Workbook, pivot: &Pivot) -> Result<Table, Trouble> {
    pivot.table(book, &Words { total: "Total", blank: "(blank)", part: &|n| format!("{n} total"), value: &|how, n| format!("{how:?} {n}"), show: &|v, _| show(v) })
}

fn lines(table: &Table) -> Vec<String> {
    table.cells.chunks(table.width).map(|row| row.iter().map(|c| show(&c.0)).collect::<Vec<_>>().join("|")).collect()
}

fn book(rows: &[&[&str]]) -> (Workbook, SheetId) {
    let mut book = Workbook::new();
    let id = book.add_sheet("Data").unwrap();
    for (r, row) in rows.iter().enumerate() {
        for (c, text) in row.iter().enumerate().filter(|t| !t.1.is_empty()) {
            let value = text.parse().map(Value::Number).ok().or(libsheet::Error::from_code(text).map(Value::Error)).unwrap_or(Value::text(text));
            book.load_value(id, At::new(r as u32, c as u32), value, StyleId::default());
        }
    }
    book.loaded(true);
    (book, id)
}

const SALES: &[&[&str]] = &[
    &["Region", "Kind", "Year", "Price"],
    &["North", "Tea", "2025", "10"],
    &["South", "Tea", "2025", "20"],
    &["north", "Milk", "2026", "5"],
    &["North", "Tea", "2026", "1.5"],
    &["", "", "", ""],
    &["", "Milk", "2026", "7"],
    &["South", "Milk", "2025", "open"],
];

fn pivot(id: SheetId, rows: &[u32], columns: &[u32], values: &[(u32, How)]) -> Pivot {
    Pivot { source: (id, Area::parse("A1:D1048576").unwrap()), rows: rows.into(), columns: columns.into(), values: values.into() }
}

#[test]
fn one_row_field() {
    let (book, id) = book(SALES);
    let table = run(&book, &pivot(id, &[0], &[], &[(3, How::Sum), (3, How::Count)])).unwrap();
    assert_eq!(lines(&table), ["Region|Sum Price|Count Price", "North|16.5|3", "South|20|2", "(blank)|7|1", "Total|43.5|6"]);
    assert_eq!((table.titles, table.height()), (1, 5));
    assert_eq!(table.cells[3].1, Kind::Label(0));
    assert_eq!(table.cells[4].1, Kind::Result(3, How::Sum, false));
}

#[test]
fn rows_and_columns() {
    let (book, id) = book(SALES);
    let table = run(&book, &pivot(id, &[0], &[2], &[(3, How::Sum)])).unwrap();
    assert_eq!(lines(&table), ["Year|2025|2026|Total", "Region|Sum Price|Sum Price|Sum Price", "North|10|6.5|16.5", "South|20||20", "(blank)||7|7", "Total|30|13.5|43.5"]);
    let table = run(&book, &pivot(id, &[], &[2], &[(3, How::Most), (3, How::Least)])).unwrap();
    assert_eq!(lines(&table), ["Year|2025||2026||Total|", "|Most Price|Least Price|Most Price|Least Price|Most Price|Least Price", "Total|20|10|7|1.5|20|1.5"]);
}

#[test]
fn groups_in_groups() {
    let (book, id) = book(SALES);
    let table = run(&book, &pivot(id, &[0, 1], &[], &[(3, How::Average)])).unwrap();
    // A total is not put together from the averages
    assert_eq!(lines(&table), [
        "Region|Kind|Average Price", "North|Milk|5", "|Tea|5.75", "North total||5.5", "South|Milk|#DIV/0!", "|Tea|20", "South total||20", "(blank)|Milk|7", "(blank) total||7", "Total||8.7",
    ]);
}

#[test]
fn errors_and_refusals() {
    let (book, id) = book(&[&["A", "B"], &["x", "#N/A"], &["y", "0.1"], &["y", "0.2"], &["y", "-0.3"]]);
    let pivot = |rows: &[u32], values: &[(u32, How)]| Pivot { source: (id, Area::parse("A1:B9").unwrap()), rows: rows.into(), columns: vec![], values: values.into() };
    assert_eq!(lines(&run(&book, &pivot(&[0], &[(1, How::Sum), (1, How::Numbers)])).unwrap()), ["A|Sum B|Numbers B", "x|#N/A|0", "y|0|3", "Total|#N/A|3"]);
    assert_eq!(run(&book, &pivot(&[0], &[])).unwrap_err(), Trouble::Fields);
    assert_eq!(run(&book, &pivot(&[0, 0], &[(1, How::Sum)])).unwrap_err(), Trouble::Fields);
    assert_eq!(run(&book, &pivot(&[2], &[(1, How::Sum)])).unwrap_err(), Trouble::Fields);
    let empty = Pivot { source: (id, Area::parse("A5:B5").unwrap()), ..pivot(&[0], &[(1, How::Sum)]) };
    assert_eq!(run(&book, &empty).unwrap_err(), Trouble::Empty);
}

/// A thousand rows by chance: every result is the one of the formula for it.
#[test]
fn like_the_functions() {
    let mut book = Workbook::new();
    let id = book.add_sheet("Data").unwrap();
    let mut seed = 7u64;
    let mut chance = |below: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    let place = |row, column| At::new(row, column);
    for (c, name) in ["a", "b", "c", "n"].iter().enumerate() {
        book.load_value(id, place(0, c as u32), Value::text(name), StyleId::default());
    }
    for row in 1..1001 {
        for (c, kinds) in [(0, 5), (1, 7), (2, 4)] {
            book.load_value(id, place(row, c), Value::text(&format!("k{}", chance(kinds))), StyleId::default());
        }
        book.load_value(id, place(row, 3), Value::Number(chance(100_000) as f64 / 100.0 - 300.0), StyleId::default());
    }
    book.loaded(true);
    let hows = [(How::Sum, "SUMIFS(D:D,"), (How::Average, "AVERAGEIFS(D:D,"), (How::Count, "COUNTIFS("), (How::Least, "MINIFS(D:D,"), (How::Most, "MAXIFS(D:D,")];
    let table = run(&book, &pivot(id, &[0, 1], &[2], &hows.map(|h| (3, h.0)))).unwrap();
    let rows: Vec<&[(Value, Kind)]> = table.cells.chunks(table.width).collect();
    let (mut outer, mut asked) = (String::new(), Vec::new());
    for row in &rows[table.titles..] {
        let (first, second) = (show(&row[0].0), show(&row[1].0));
        if !first.is_empty() {
            outer = first.trim_end_matches(" total").into();
        }
        let mut column = String::new();
        for (n, cell) in row[2..].iter().enumerate() {
            let over = show(&rows[0][2 + n].0);
            if !over.is_empty() {
                column = over;
            }
            let mut tests = vec!["A:A,\"k*\"".to_string()];
            for (range, value) in [("A:A", &outer), ("B:B", &second), ("C:C", &column)] {
                if !value.is_empty() && value != "Total" {
                    tests.push(format!("{range},\"{value}\""));
                }
            }
            asked.push((format!("{}{})", hows[n % 5].1, tests.join(",")), cell.0.clone()));
        }
    }
    assert!(asked.len() > 900);
    for (n, (formula, _)) in asked.iter().enumerate() {
        book.load_formula(id, place(n as u32, 9), formula, Grammar::ENGLISH, Value::Empty, StyleId::default());
    }
    book.loaded(true);
    for (n, (formula, value)) in asked.iter().enumerate() {
        let right = book.sheet(id).unwrap().value(place(n as u32, 9));
        match (value, right) {
            (Value::Number(a), Value::Number(b)) => assert!((a - b).abs() < 1e-9, "{formula}: {a} {b}"),
            // Nothing in this group
            (Value::Empty, Value::Number(0.0) | Value::Error(_)) => {}
            _ => panic!("{formula}: {value:?} {right:?}"),
        }
    }
}
