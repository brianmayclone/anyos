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
    assert_eq!(lines(&table), ["Sum Price|Year||", "Region|2025|2026|Total", "North|10|6.5|16.5", "South|20||20", "(blank)||7|7", "Total|30|13.5|43.5"]);
    let table = run(&book, &pivot(id, &[], &[2], &[(3, How::Most), (3, How::Least)])).unwrap();
    assert_eq!(lines(&table), ["|Year|||||", "|2025||2026||Total|", "|Most Price|Least Price|Most Price|Least Price|Most Price|Least Price", "Total|20|10|7|1.5|20|1.5"]);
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
            let over = show(&rows[1][2 + n].0);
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

mod placed {
    use super::*;
    use libsheet::edit::{Document, NoRoom};

    fn words<T>(run: impl FnOnce(&Words) -> T) -> T {
        run(&Words { total: "Total", blank: "(blank)", part: &|n| format!("{n} total"), value: &|how, n| format!("{how:?} {n}"), show: &|v, _| show(v) })
    }
    fn cells(doc: &Document, sheet: SheetId, area: &str) -> Vec<String> {
        let (s, area) = (doc.book().sheet(sheet).unwrap(), Area::parse(area).unwrap());
        (area.first.row..=area.last.row).map(|r| (area.first.column..=area.last.column).map(|c| show(s.value(At::new(r, c)))).collect::<Vec<_>>().join("|")).collect()
    }
    fn place(text: &str) -> At {
        At::parse(text).unwrap()
    }

    #[test]
    fn refresh_and_undo() {
        let (book, data) = book(SALES);
        let mut doc = Document::new(book);
        let out = doc.add_sheet("Out").unwrap();
        words(|w| {
            assert_eq!(doc.add_pivot(out, place("B2"), pivot(data, &[0], &[], &[(3, How::Sum)]), w), Ok(0));
            let first = ["Region|Sum Price", "North|16.5", "South|20", "(blank)|7", "Total|43.5"];
            assert_eq!(cells(&doc, out, "B2:C6"), first);
            assert!(doc.pivot_is_current(out, 0, w));
            doc.type_in(data, place("D2"), "100", Grammar::ENGLISH).unwrap();
            assert!(!doc.pivot_is_current(out, 0, w));
            let now = doc.book().sheet(out).unwrap().pivots[0].pivot.clone();
            // Shorter than before: nothing old is left
            doc.change_pivot(out, 0, Pivot { rows: vec![1], ..now.clone() }, w).unwrap();
            assert_eq!(cells(&doc, out, "B2:C6"), ["Kind|Sum Price", "Milk|12", "Tea|121.5", "Total|133.5", "|"]);
            doc.undo().unwrap();
            assert_eq!(cells(&doc, out, "B2:C6"), first);
            assert_eq!(doc.book().sheet(out).unwrap().pivots[0].pivot, now);
            doc.delete_pivot(out, 0);
            assert!(doc.book().sheet(out).unwrap().used().is_none());
            doc.undo().unwrap();
            assert_eq!(cells(&doc, out, "B2:C6"), first);
        });
    }

    #[test]
    fn nothing_is_overwritten() {
        let (book, data) = book(SALES);
        let mut doc = Document::new(book);
        let out = doc.add_sheet("Out").unwrap();
        let by = |rows: &[u32]| pivot(data, rows, &[], &[(3, How::Sum)]);
        words(|w| {
            doc.type_in(out, place("A6"), "mine", Grammar::ENGLISH).unwrap();
            assert!(matches!(doc.add_pivot(out, place("A2"), by(&[0]), w), Err(NoRoom::Filled(_))));
            doc.add_pivot(out, place("A1"), by(&[0]), w).unwrap();
            // Longer now, but there is no room
            assert!(matches!(doc.change_pivot(out, 0, by(&[0, 1]), w), Err(NoRoom::Filled(_))));
            assert_eq!(cells(&doc, out, "A5:B6"), ["Total|43.5", "mine|"]);
            assert!(matches!(doc.add_pivot(data, place("D1"), by(&[0]), w), Err(NoRoom::Filled(_))));
            assert!(matches!(doc.add_pivot(out, place("XFD1"), by(&[0]), w), Err(NoRoom::Outside)));
        });
    }

    #[test]
    fn sources_move() {
        let (book, data) = book(SALES);
        let mut doc = Document::new(book);
        let out = doc.add_sheet("Out").unwrap();
        words(|w| {
            let part = Pivot { source: (data, Area::parse("A1:D8").unwrap()), ..pivot(data, &[0], &[2], &[(3, How::Sum)]) };
            doc.add_pivot(out, place("A1"), part, w).unwrap();
            doc.insert_columns(data, 1, 2).unwrap();
            doc.insert_rows(data, 0, 3).unwrap();
            doc.insert_rows(out, 0, 1).unwrap();
            let placed = doc.book().sheet(out).unwrap().pivots[0].clone();
            assert_eq!((placed.pivot.source.1, placed.area), (Area::parse("A4:F11").unwrap(), Area::parse("A2:D7").unwrap()));
            assert_eq!((placed.pivot.rows, placed.pivot.columns, placed.pivot.values), (vec![0], vec![4], vec![(5, How::Sum)]));
            assert!(doc.pivot_is_current(out, 0, w));
            // The field is gone, the values stay
            doc.delete_columns(data, 4, 1).unwrap();
            assert!(doc.book().sheet(out).unwrap().pivots[0].pivot.columns.is_empty());
            doc.delete_columns(data, 4, 1).unwrap();
            assert!(doc.book().sheet(out).unwrap().pivots.is_empty());
            assert!((0..2).all(|_| doc.undo().is_some()));
            // Rows in between end the table, its cells stay
            doc.insert_rows(out, 3, 1).unwrap();
            assert!(doc.book().sheet(out).unwrap().pivots.is_empty());
            doc.undo().unwrap();
            assert!(doc.delete_sheet(data));
            assert!(doc.book().sheet(out).unwrap().pivots.is_empty());
            assert_eq!(cells(&doc, out, "A7:D7"), ["Total|30|13.5|43.5"]);
        });
    }
}

/// Files can ask for more than fits into the memory: that is refused before it is calculated.
#[test]
fn too_much_is_refused_early() {
    let mut book = Workbook::new();
    let id = book.add_sheet("Data").unwrap();
    for row in 0..4001u32 {
        for column in 0..40u32 {
            book.load_value(id, At::new(row, column), Value::Number(f64::from(row * 40 + column)), StyleId::default());
        }
    }
    book.loaded(true);
    let source = (id, Area::parse("A1:AN4001").unwrap());
    let run = |rows: u32, columns: core::ops::Range<u32>, values: usize| run(&book, &Pivot { source, rows: (0..rows).collect(), columns: columns.collect(), values: vec![(39, How::Sum); values] }).map(|t| t.height());
    assert_eq!(run(33, 0..0, 1), Err(Trouble::TooLarge));
    assert_eq!(run(20, 20..33, 1), Err(Trouble::TooLarge));
    assert_eq!(run(1, 0..0, 257), Err(Trouble::TooLarge));
    // 4000 groups, each in 32 others
    assert_eq!(run(32, 0..0, 256), Err(Trouble::TooLarge));
    assert_eq!(run(2, 2..3, 1), Err(Trouble::TooLarge));
    assert_eq!(run(1, 0..0, 200), Ok(4002));
    assert_eq!(run(2, 0..0, 1), Ok(8002));
}

#[test]
fn the_mark_follows_source_and_result() {
    let (mut book, id) = book(SALES);
    let placed = libsheet::pivot::Placed { name: String::new(), pivot: pivot(id, &[0], &[], &[(3, How::Sum)]), area: Area::parse("J1:K4").unwrap() };
    let mut seen = vec![placed.mark(&book, id)];
    for (at, value) in [("B3", Value::text("Tee")), ("D5", Value::Number(2.5)), ("A9", Value::text("x")), ("K2", Value::Number(1.0)), ("K2", Value::Bool(true))] {
        book.load_value(id, At::parse(at).unwrap(), value, StyleId::default());
        seen.push(placed.mark(&book, id));
    }
    book.load_value(id, At::parse("M1").unwrap(), Value::Number(1.0), StyleId::default());
    assert_eq!(seen.last(), Some(&placed.mark(&book, id)));
    let mut other = placed.clone();
    other.pivot.values[0].1 = How::Average;
    seen.push(other.mark(&book, id));
    let count = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), count);
}

/// How long it takes: `cargo test --release -- --ignored --nocapture a_large_source`
#[test]
#[ignore]
fn a_large_source() {
    let mut book = Workbook::new();
    let id = book.add_sheet("Data").unwrap();
    for row in 0..100_001u32 {
        for column in 0..4u32 {
            let value = match (row, column) {
                (0, _) => Value::text(["a", "b", "c", "n"][column as usize]),
                (_, 3) => Value::Number(f64::from(row) * 0.37),
                _ => Value::text(&format!("k{}", row.wrapping_mul(2_654_435_761) >> (20 + column * 3) & 15)),
            };
            book.load_value(id, At::new(row, column), value, StyleId::default());
        }
    }
    book.loaded(true);
    let pivot = pivot(id, &[0, 1], &[2], &[(3, How::Sum), (3, How::Average)]);
    for _ in 0..3 {
        let start = std::time::Instant::now();
        let table = run(&book, &pivot).unwrap();
        println!("{:?} for {} rows", start.elapsed(), table.height());
        let placed = libsheet::pivot::Placed { name: String::new(), pivot: pivot.clone(), area: Area::parse("J1:J2").unwrap() };
        let start = std::time::Instant::now();
        let mark = placed.mark(&book, id);
        println!("{:?} for the mark {mark}", start.elapsed());
    }
}
