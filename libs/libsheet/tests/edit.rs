//! Changes, their results and the way back.
use libsheet::{edit::{Clear, Document, What}, show, Area, At, Error, Grammar, SheetId, Value, Workbook};
use libsheet::sheet::{Compare, Filter, Test};

fn document() -> (Document, SheetId) {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    book.now = 46387.5;
    (Document::new(book), sheet)
}
fn at(text: &str) -> At {
    At::parse(text).unwrap()
}
fn area(text: &str) -> Area {
    Area::parse(text).unwrap()
}
fn set(doc: &mut Document, sheet: SheetId, list: &[(&str, &str)]) {
    for (place, text) in list {
        doc.type_in(sheet, at(place), text, Grammar::ENGLISH).unwrap_or_else(|w| panic!("{text}: {w:?}"));
    }
}
fn number(doc: &Document, sheet: SheetId, place: &str) -> f64 {
    match doc.book().sheet(sheet).unwrap().value(at(place)) {
        Value::Number(n) => *n,
        other => panic!("{place}: {other:?}"),
    }
}
fn typed(doc: &Document, sheet: SheetId, place: &str) -> String {
    doc.typed(sheet, at(place), Grammar::ENGLISH)
}
/// Every cell as text, to compare whole sheets, and proof that nothing is left to calculate.
fn all(doc: &Document) -> Vec<String> {
    let mut list = Vec::new();
    for s in doc.book().sheets() {
        for (p, c) in s.cells(Area::all()).filter(|c| !c.1.is_blank()) {
            list.push(format!("{} {p} {} {:?}", s.name(), show::typed(doc.book(), s, p, Grammar::ENGLISH), c.value));
        }
    }
    let mut again = doc.book().clone();
    again.calculate_all();
    for s in doc.book().sheets() {
        for (p, c) in s.cells(Area::all()) {
            assert_eq!(&c.value, again.sheet(s.id()).unwrap().value(p), "{} {p} is old", s.name());
        }
    }
    list
}

#[test]
fn chains_and_circles() {
    let (mut doc, s) = document();
    // From the end, so that each one waits for the next
    for row in (2..=20_000).rev() {
        doc.book_mut().load_formula(s, At::new(row - 1, 0), &format!("A{}+1", row - 1), Grammar::ENGLISH, Value::Empty, Default::default());
    }
    doc.book_mut().loaded(true);
    set(&mut doc, s, &[("A1", "5")]);
    assert_eq!(number(&doc, s, "A20000"), 20_004.0);
    set(&mut doc, s, &[("B1", "=B3"), ("B2", "=B1+1"), ("B3", "=B2"), ("B4", "=B3+1"), ("C1", "=C1")]);
    for place in ["B1", "B2", "B3", "C1"] {
        assert_eq!(doc.book().sheet(s).unwrap().value(at(place)), &Value::Error(Error::Circle), "{place}");
    }
    set(&mut doc, s, &[("B3", "7")]);
    assert_eq!((number(&doc, s, "B2"), number(&doc, s, "B4")), (8.0, 8.0));
}

/// Other programs repeat such formulas. Their results stay and are marked after a change.
#[test]
fn wanted_circles_keep_their_results() {
    let (mut doc, s) = document();
    let book = doc.book_mut();
    book.repeats = Some(Default::default());
    // The bonus is a tenth of what is left after the bonus
    for (place, text, stored) in [("A2", "(A1-A3)*0.1", 90.0), ("A3", "A2", 90.0), ("A4", "A2*2", 180.0)] {
        book.load_formula(s, at(place), text, Grammar::ENGLISH, Value::Number(stored), Default::default());
    }
    book.load_value(s, at("A1"), Value::Number(990.0), Default::default());
    book.loaded(false);
    let old = |doc: &Document| ["A2", "A3", "A4"].map(|p| doc.book().sheet(s).unwrap().cell(at(p)).unwrap().is_old());
    let values = |doc: &Document| ["A2", "A3", "A4"].map(|p| number(doc, s, p));
    assert_eq!((old(&doc), values(&doc)), ([false; 3], [90.0, 90.0, 180.0]));
    set(&mut doc, s, &[("A1", "1980")]);
    assert_eq!((old(&doc), values(&doc)), ([true, true, false], [90.0, 90.0, 180.0]));
    // Without the circle everything is calculated again
    set(&mut doc, s, &[("A3", "80")]);
    assert_eq!((old(&doc), values(&doc)), ([false; 3], [190.0, 80.0, 380.0]));
    doc.undo();
    doc.undo();
    // The way back leads to the circle again. What was calculated in between is marked
    assert_eq!((old(&doc), values(&doc)), ([true, true, false], [190.0, 90.0, 380.0]));
    // A new one has no result that could stay
    set(&mut doc, s, &[("C1", "=C1+1")]);
    assert_eq!(doc.book().sheet(s).unwrap().value(at("C1")), &Value::Error(Error::Circle));
}

/// A workbook can ask for it. Then sums fit to what is on paper.
#[test]
fn calculates_with_what_is_shown() {
    let (mut doc, s) = document();
    doc.book_mut().as_shown = true;
    let format = |doc: &mut Document, place: &str, code: &str| doc.restyle(s, &[area(place)], &mut |style| style.format = code.into());
    format(&mut doc, "A1:A4", "0.0");
    set(&mut doc, s, &[("A1", "1.04"), ("A2", "1.04"), ("A3", "=1/3"), ("A4", "=SUM(A1:A3)"), ("B1", "=A3*3"), ("B2", "1.04")]);
    assert_eq!(["A1", "A3", "A4", "B2"].map(|p| number(&doc, s, p)), [1.0, 0.3, 2.3, 1.04]);
    assert!((number(&doc, s, "B1") - 0.9).abs() < 1e-12);
    // Another format: results are calculated again, typed digits are gone
    format(&mut doc, "A1:A4", "0.00");
    assert_eq!(["A1", "A3", "A4"].map(|p| number(&doc, s, p)), [1.0, 0.33, 2.33]);
    format(&mut doc, "B2", "0");
    assert_eq!(number(&doc, s, "B2"), 1.0);
    doc.undo();
    assert_eq!(number(&doc, s, "B2"), 1.04);
    doc.undo();
    assert_eq!(["A3", "A4"].map(|p| number(&doc, s, p)), [0.3, 2.3]);
}

#[test]
fn typing() {
    let (mut doc, s) = document();
    set(&mut doc, s, &[("A1", "12.5%"), ("A2", "2026-12-31"), ("A3", "true"), ("A4", "'007"), ("A5", "hello"), ("A6", "=SUM(A1:A1*2)"), ("A7", "1,234.5"), ("A8", "'=x"), ("A9", "=A2+1"), ("B1", "=A2-A2"), ("B2", "=NOPE(1)"), ("B3", "#N/A"), ("B4", "12:30")]);
    let texts: Vec<String> = (1..10).map(|n| typed(&doc, s, &format!("A{n}"))).collect();
    assert_eq!(texts, ["12.5%", "12/31/2026", "TRUE", "'007", "hello", "=SUM(A1:A1*2)", "1234.5", "'=x", "=A2+1"]);
    assert_eq!(number(&doc, s, "A6"), 0.25);
    assert_eq!(doc.book().sheet(s).unwrap().value(at("B2")), &Value::Error(Error::Name));
    let shown = |place: &str, language: &str| show::cell(doc.book(), doc.book().sheet(s).unwrap(), at(place), language).text;
    assert_eq!(shown("A9", "en"), "2027-01-01");
    assert_eq!(shown("A3", "de"), "WAHR");
    assert_eq!(typed(&doc, s, "B4"), "12:30");
    assert!(doc.type_in(s, at("C1"), "=1+", Grammar::ENGLISH).is_err());
    set(&mut doc, s, &[("A5", "")]);
    assert!(doc.book().sheet(s).unwrap().value(at("A5")).is_empty());
    // Typing the same again changes nothing
    let before = all(&doc);
    for (place, _) in doc.book().sheet(s).unwrap().cells(Area::all()).map(|c| (c.0, 0)).collect::<Vec<_>>() {
        let text = doc.typed(s, place, Grammar::ENGLISH);
        doc.type_in(s, place, &text, Grammar::ENGLISH).unwrap();
    }
    assert_eq!(all(&doc), before);
}

#[test]
fn rows_come_and_go() {
    let (mut doc, s) = document();
    let other = doc.add_sheet("Other").unwrap();
    set(&mut doc, s, &[("A1", "1"), ("A2", "2"), ("A3", "3"), ("A4", "=SUM(A1:A3)"), ("B1", "=$A$3"), ("B2", "=SUM(A:A)-A4")]);
    set(&mut doc, other, &[("A1", "=Data!A2*10"), ("A2", "=SUM(Data!2:3)")]);
    let start = all(&doc);
    doc.insert_rows(s, 1, 2).unwrap();
    assert_eq!((typed(&doc, s, "A6"), number(&doc, s, "A6")), ("=SUM(A1:A5)".into(), 6.0));
    assert_eq!(typed(&doc, s, "B1"), "=$A$5");
    assert_eq!((typed(&doc, other, "A1"), typed(&doc, other, "A2")), ("=Data!A4*10".into(), "=SUM(Data!4:5)".into()));
    all(&doc);
    doc.delete_rows(s, 3, 2).unwrap();
    assert_eq!((typed(&doc, s, "A4"), number(&doc, s, "A4")), ("=SUM(A1:A3)".into(), 1.0));
    assert_eq!((typed(&doc, s, "B1"), typed(&doc, other, "A1")), ("=#REF!".into(), "=#REF!*10".into()));
    doc.insert_columns(s, 0, 1).unwrap();
    assert_eq!(typed(&doc, s, "B4"), "=SUM(B1:B3)");
    all(&doc);
    for _ in 0..3 {
        doc.undo().unwrap();
    }
    assert_eq!(all(&doc), start);
    set(&mut doc, s, &[("Z1048576", "x")]);
    assert!(doc.insert_rows(s, 0, 1).is_err());
}

#[test]
fn copy_move_fill() {
    let (mut doc, s) = document();
    set(&mut doc, s, &[("A1", "1"), ("A2", "2"), ("B1", "=A1*$A$2"), ("D1", "=B1"), ("E1", "=SUM(A1:B1)")]);
    let clip = doc.copy(s, area("B1"));
    doc.paste(s, at("B2"), &clip, What::All).unwrap();
    assert_eq!((typed(&doc, s, "B2"), number(&doc, s, "B2")), ("=A2*$A$2".into(), 4.0));
    doc.paste(s, at("C2"), &clip, What::Values).unwrap();
    assert_eq!(typed(&doc, s, "C2"), "2");
    let before = all(&doc);
    doc.move_cells(s, area("A1:B1"), s, at("A5")).unwrap();
    assert_eq!((typed(&doc, s, "B5"), typed(&doc, s, "D1"), typed(&doc, s, "E1")), ("=A5*$A$2".into(), "=B5".into(), "=SUM(A5:B5)".into()));
    all(&doc);
    doc.undo();
    assert_eq!(all(&doc), before);
    let other = doc.add_sheet("Other sheet").unwrap();
    doc.move_cells(s, area("A1:B1"), other, at("A1")).unwrap();
    assert_eq!((typed(&doc, other, "B1"), typed(&doc, s, "D1")), ("=A1*Data!$A$2".into(), "='Other sheet'!B1".into()));
    all(&doc);
    let (mut doc, s) = document();
    set(&mut doc, s, &[("A1", "0.1"), ("A2", "0.2"), ("B1", "Mon"), ("C1", "Item 9"), ("D1", "=A1*2"), ("E1", "2026-01-31"), ("F1", "x"), ("G1", "7")]);
    doc.fill(s, area("A1:A2"), area("A1:A4"));
    for column in ["B", "C", "D", "E", "F", "G"] {
        doc.fill(s, area(&format!("{column}1")), area(&format!("{column}1:{column}3")));
    }
    let row: Vec<String> = ["A", "B", "C", "D", "E", "F", "G"].iter().map(|c| typed(&doc, s, &format!("{c}3"))).collect();
    assert_eq!(row, ["0.3", "Wed", "Item 11", "=A3*2", "2/2/2026", "x", "7"]);
    all(&doc);
}

#[test]
fn sort_filter_subtotal() {
    let (mut doc, s) = document();
    set(&mut doc, s, &[("A1", "name"), ("B1", "n"), ("A2", "pear"), ("B2", "3"), ("A3", "Apple"), ("B3", "1"), ("A4", "fig"), ("B4", "2"), ("C2", "=B2*2"), ("C3", "=B3*2"), ("C4", "=B4*2"), ("D1", "=SUBTOTAL(9,B2:B4)")]);
    doc.sort(s, area("A1:C4"), &[(0, false)], true).unwrap();
    assert_eq!(["A2", "A3", "A4", "C2", "C4"].map(|p| typed(&doc, s, p)), ["Apple", "fig", "pear", "=B2*2", "=B4*2"]);
    assert_eq!(number(&doc, s, "C4"), 6.0);
    let tests = [(1, Test::Compare(vec![(Compare::Greater, Value::Number(1.0))], true))].into();
    doc.set_filter(s, Some(Filter { area: area("A1:C4"), tests }));
    assert_eq!(number(&doc, s, "D1"), 5.0);
    doc.undo();
    assert_eq!(number(&doc, s, "D1"), 6.0);
    doc.hide_rows(s, 1, 1, true);
    all(&doc);
}

#[test]
fn looks_and_steps() {
    let (mut doc, s) = document();
    assert!(!doc.is_changed());
    set(&mut doc, s, &[("A1", "1")]);
    doc.saved();
    doc.restyle(s, &[area("A:B")], &mut |s| s.font.bold = true);
    assert!(doc.is_changed());
    set(&mut doc, s, &[("B9", "2")]);
    let bold = |doc: &Document, place: &str| doc.book().styles.get(doc.book().sheet(s).unwrap().style(at(place))).font.bold;
    assert!(bold(&doc, "A1") && bold(&doc, "B9") && bold(&doc, "B700") && !bold(&doc, "C1"));
    doc.restyle(s, &[Area::all()], &mut |s| s.font.italic = true);
    assert!(bold(&doc, "A7") && doc.book().styles.get(doc.book().sheet(s).unwrap().style(at("XFD9"))).font.italic);
    doc.clear(s, &[area("A1:B9")], Clear::Contents);
    assert_eq!(all(&doc).len(), 0);
    (0..4).for_each(|_| assert!(doc.undo().is_some()));
    assert!(!doc.is_changed() && !bold(&doc, "A1"));
    doc.together(|d| {
        d.set_widths(s, 0, 0, Some(5));
        d.clear(s, &[area("A1")], Clear::All);
    });
    doc.undo();
    assert_eq!(number(&doc, s, "A1"), 1.0);
    assert!(!doc.is_changed() && doc.can_undo());
    doc.redo();
    assert_eq!(all(&doc).len(), 0);
    let pasted = doc.paste_text(s, at("C3"), "1\t\"a\nb\"\r\n=C3+1\t5\" tube", Grammar::ENGLISH);
    assert_eq!(pasted, area("C3:D4"));
    assert_eq!((number(&doc, s, "C4"), typed(&doc, s, "D3"), typed(&doc, s, "D4")), (2.0, "a\nb".into(), "5\" tube".into()));
}

#[test]
fn sheets() {
    let (mut doc, s) = document();
    let other = doc.add_sheet("B").unwrap();
    set(&mut doc, other, &[("A1", "4")]);
    set(&mut doc, s, &[("A1", "=B!A1")]);
    assert!(doc.rename_sheet(other, "New name") && !doc.rename_sheet(other, "data"));
    assert_eq!(typed(&doc, s, "A1"), "='New name'!A1");
    assert!(doc.delete_sheet(other) && !doc.delete_sheet(s));
    assert_eq!(typed(&doc, s, "A1"), "=#REF!");
    doc.undo();
    assert_eq!(number(&doc, s, "A1"), 4.0);
}

/// Many random changes: the results are always those of a full calculation, and all steps
/// lead back to the start.
#[test]
fn random_changes() {
    let mut random = 12345u64;
    let mut next = |n: u64| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random % n
    };
    for _ in 0..40 {
        let (mut doc, s) = document();
        let start = all(&doc);
        let mut states = vec![start];
        for _ in 0..40 {
            let place = |a: u64, b: u64| At::new(a as u32, b as u32);
            let p = place(next(12), next(6));
            let q = place(next(12), next(6));
            let part = Area::new(p, place(next(12), next(6)));
            match next(12) {
                0..=2 => { let _ = doc.type_in(s, p, &format!("{}", next(100)), Grammar::ENGLISH); }
                3..=5 => {
                    let text = [format!("={q}+1"), format!("=SUM({part})"), format!("=SUM({part}*2)"), format!("=COUNTIF({part},\">5\")"), format!("=IF({q}>9,{p},$A$1)"), "=SUM(B:C)".into(), format!("=INDEX({part},1,1):{q}")][next(7) as usize].clone();
                    { let _ = doc.type_in(s, p, &text, Grammar::ENGLISH); }
                }
                6 => drop(if next(2) == 0 { doc.insert_rows(s, p.row, 1) } else { doc.insert_columns(s, p.column, 2) }),
                7 => drop(if next(2) == 0 { doc.delete_rows(s, p.row, 2) } else { doc.delete_columns(s, p.column, 1) }),
                8 => drop(doc.move_cells(s, part, s, q)),
                9 => {
                    let clip = doc.copy(s, part);
                    { let _ = doc.paste(s, q, &clip, What::All); }
                }
                10 => drop(doc.sort(s, part, &[(part.first.column, next(2) == 0)], false)),
                _ => doc.fill(s, Area::cell(part.first), Area { first: part.first, last: At::new(part.last.row, part.first.column) }),
            }
            states.push(all(&doc));
        }
        states.dedup();
        let last = states.last().unwrap().clone();
        let mut count = 0;
        while doc.undo().is_some() {
            let now = all(&doc);
            assert!(states.contains(&now), "a step leads to a state that never was");
            count += 1;
        }
        assert_eq!(all(&doc), states[0]);
        (0..count).for_each(|_| assert!(doc.redo().is_some()));
        assert_eq!(all(&doc), last);
    }
}

#[test]
fn finds_and_replaces() {
    let (mut doc, s) = document();
    set(&mut doc, s, &[("A1", "Äpfel und äpfel"), ("A2", "12"), ("A3", "=A2*2"), ("B1", "Birne"), ("B2", "=SUM(A2:A3)"), ("C1", "112")]);
    let query = |text: &str| libsheet::edit::Query { text: text.into(), ..Default::default() };
    let found = |doc: &Document, q: &libsheet::edit::Query| libsheet::edit::find(doc.book(), doc.book().sheet(s).unwrap(), q, Grammar::ENGLISH, "en").iter().map(|a| a.to_string()).collect::<Vec<_>>().join(" ");
    assert_eq!(found(&doc, &query("ÄPFEL")), "A1");
    assert_eq!(found(&doc, &query("a2")), "B2 A3");
    assert_eq!(found(&doc, &query("12")), "C1 A2");
    assert_eq!(found(&doc, &libsheet::edit::Query { whole: true, ..query("12") }), "A2");
    assert_eq!(found(&doc, &libsheet::edit::Query { case: true, ..query("Äpfel") }), "A1");
    assert_eq!(found(&doc, &query("")), "");
    let before = all(&doc);
    assert_eq!(doc.replace(s, &[at("A1"), at("B1")], &query("äpfel"), "Birnen", Grammar::ENGLISH), 1);
    assert_eq!(typed(&doc, s, "A1"), "Birnen und Birnen");
    // Not a formula any more: it stays
    assert_eq!(doc.replace(s, &[at("B2"), at("A2")], &query("2"), "(", Grammar::ENGLISH), 1);
    assert_eq!(typed(&doc, s, "B2"), "=SUM(A2:A3)");
    doc.undo();
    doc.undo();
    assert_eq!(all(&doc), before);
}

#[test]
fn lengths_of_time_stay_as_typed() {
    let (mut doc, s) = document();
    for (text, shown) in [("25:00", "25:00"), ("100:30:15", "100:30:15"), ("12:30", "12:30")] {
        set(&mut doc, s, &[("A1", text)]);
        assert_eq!(typed(&doc, s, "A1"), shown);
        let value = doc.book().sheet(s).unwrap().value(at("A1")).clone();
        set(&mut doc, s, &[("A1", shown)]);
        assert_eq!(*doc.book().sheet(s).unwrap().value(at("A1")), value);
    }
}

#[test]
fn one_copied_cell_is_the_same_everywhere() {
    use libsheet::edit::What;
    let (mut doc, s) = document();
    set(&mut doc, s, &[("A1", "1/2/2024"), ("B1", "Monday"), ("C1", "x7"), ("D1", "=A1+1"), ("F6", "9")]);
    let before = all(&doc);
    for column in ["A", "B", "C"] {
        let clip = doc.copy(s, area(&format!("{column}1")));
        doc.paste_each(s, area(&format!("{column}5:{column}8")), &clip, What::All).unwrap();
        for row in 5..9 {
            assert_eq!(typed(&doc, s, &format!("{column}{row}")), typed(&doc, s, &format!("{column}1")));
        }
        doc.undo();
        assert_eq!(all(&doc), before);
    }
    // Formulas follow their place, values do not take a look with them
    let clip = doc.copy(s, area("D1"));
    doc.paste_each(s, area("D5:E6"), &clip, What::All).unwrap();
    assert_eq!((typed(&doc, s, "D6"), typed(&doc, s, "E5")), ("=A6+1".into(), "=B5+1".into()));
    let look = doc.book().sheet(s).unwrap().style(at("F6"));
    doc.paste_each(s, area("F5:F7"), &clip, What::Values).unwrap();
    assert_eq!((typed(&doc, s, "F6"), typed(&doc, s, "F7")), ("45294".into(), "45294".into()));
    assert_eq!(doc.book().sheet(s).unwrap().style(at("F6")), look);
    // Merged cells get it once
    doc.merge(s, area("H1:I2"));
    let clip = doc.copy(s, area("C1"));
    doc.paste_each(s, area("H1:I3"), &clip, What::All).unwrap();
    assert_eq!(["H1", "I1", "H2", "H3", "I3"].map(|p| typed(&doc, s, p)), ["x7", "", "", "x7", "x7"].map(String::from));
    assert_eq!(doc.take_unread(), 0);
}

#[test]
fn unread_formulas_become_values_before_they_are_wrong() {
    let start = || {
        let (mut doc, s) = document();
        set(&mut doc, s, &[("A1", "3"), ("A2", "1"), ("A3", "2")]);
        for row in 0..3 {
            doc.book_mut().load_formula(s, At::new(row, 1), &format!("SUM(Tab[Betrag])*A{}", row + 1), Grammar::XLSX, Value::Number(row as f64 * 10.0), Default::default());
        }
        (doc, s)
    };
    let formulas = |doc: &Document, s| doc.book().sheet(s).unwrap().cells(Area::all()).filter(|c| c.1.formula.is_some()).count();
    let value = |doc: &Document, s, place: &str| doc.book().sheet(s).unwrap().value(at(place)).clone();
    let (mut doc, s) = start();
    assert_eq!(formulas(&doc, s), 3);
    doc.sort(s, area("A1:B3"), &[(0, false)], false).unwrap();
    assert_eq!((formulas(&doc, s), doc.take_unread(), doc.take_unread()), (0, 3, 0));
    assert_eq!((value(&doc, s, "B1"), value(&doc, s, "B3")), (Value::Number(10.0), Value::Number(0.0)));
    doc.undo();
    assert_eq!(formulas(&doc, s), 3);
    // A row that stays keeps its formula
    let (mut doc, s) = start();
    set(&mut doc, s, &[("A1", "0"), ("A3", "0.5")]);
    doc.sort(s, area("A1:B3"), &[(0, false)], false).unwrap();
    assert_eq!((formulas(&doc, s), doc.take_unread()), (1, 2));

    let (mut doc, s) = start();
    doc.move_cells(s, area("A1:A3"), s, at("E1")).unwrap();
    assert_eq!((formulas(&doc, s), doc.take_unread()), (0, 3));
    assert_eq!(value(&doc, s, "B2"), Value::Number(10.0));
    doc.undo();
    assert_eq!(formulas(&doc, s), 3);

    let clip = doc.copy(s, area("B1:B2"));
    doc.paste(s, at("D1"), &clip, libsheet::edit::What::All).unwrap();
    assert_eq!((formulas(&doc, s), doc.take_unread()), (3, 2));
    assert!(doc.rename_sheet(s, "Other"));
    assert_eq!((formulas(&doc, s), doc.take_unread()), (0, 3));
}
