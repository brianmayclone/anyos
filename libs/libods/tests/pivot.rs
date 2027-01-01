//! Pivot tables in files: new ones, and those that only keep their results.
use libopc::{Builder, Limits, Package};
use libods::{losses, read, write, Kind};
use libsheet::{edit::Document, pivot::{How, Pivot, Words}, Area, At, Grammar, Loss, SheetId, StyleId, Value, Workbook};

fn words<T>(run: impl FnOnce(&Words) -> T) -> T {
    let show = |v: &Value, _| match v {
        Value::Number(n) => n.to_string(),
        Value::Text(t) => t.to_string(),
        _ => String::new(),
    };
    run(&Words { total: "Total", blank: "(blank)", part: &|n| format!("{n} total"), value: &|how, n| format!("{how:?} of {n}"), show: &show })
}

fn at(text: &str) -> At {
    At::parse(text).unwrap()
}

type One = (&'static str, &'static [u32], &'static [u32], &'static [(u32, How)]);

fn book(pivots: &[One]) -> (Document, SheetId) {
    let mut book = Workbook::new();
    let data = book.add_sheet("My Data's").unwrap();
    let out = book.add_sheet("Out").unwrap();
    let rows = [["Region", "Kind <&> \"x\"", "Year", "Price"], ["North", "Tea", "2025", "10"], ["South", "Tea", "2025", "20"], ["North", "Milk", "2026", "5.5"], ["South", "Milk", "2026", "7"]];
    for (r, row) in rows.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            book.load_value(data, At::new(r as u32, c as u32), text.parse().map_or_else(|_| Value::text(text), Value::Number), StyleId::default());
        }
    }
    book.loaded(true);
    let mut doc = Document::new(book);
    for (place, rows, columns, values) in pivots {
        let pivot = Pivot { source: (data, Area::parse("A1:D5").unwrap()), rows: rows.to_vec(), columns: columns.to_vec(), values: values.to_vec() };
        words(|w| doc.add_pivot(out, at(place), pivot, w)).unwrap();
    }
    (doc, out)
}

const ALL: &[One] = &[
    ("A1", &[0], &[], &[(3, How::Sum)]),
    ("A10", &[0, 1], &[2], &[(3, How::Sum), (3, How::Average)]),
    ("J1", &[1], &[2], &[(3, How::Most)]),
    ("A30", &[], &[0, 1], &[(3, How::Least)]),
    ("J10", &[2, 1, 0], &[], &[(3, How::Product), (0, How::Count), (3, How::Numbers)]),
];

fn changed(bytes: &[u8], from: &str, new: &str) -> Vec<u8> {
    let package = Package::open(bytes.to_vec(), &Limits::default()).unwrap();
    let text = String::from_utf8(package.read("content.xml").unwrap()).unwrap();
    assert!(text.contains(from), "{from} {text}");
    let mut to = Builder::odf("application/vnd.oasis.opendocument.spreadsheet", "1.3");
    to.add("content.xml", "text/xml", text.replacen(from, new, 1).into_bytes());
    to.finish().unwrap()
}

#[test]
fn new_ones_survive() {
    let (doc, out) = book(ALL);
    assert_eq!(losses(doc.book()), []);
    let (bytes, lost) = write(doc.book(), Kind::Ods).unwrap();
    assert_eq!(lost, []);
    if let Ok(name) = std::env::var("KEEP") {
        std::fs::write(name, &bytes).unwrap();
    }
    let again = read(&bytes).unwrap();
    assert_eq!(again.losses, []);
    let seen = |book: &Workbook| book.sheets()[1].pivots.iter().map(|p| (p.pivot.rows.clone(), p.pivot.columns.clone(), p.pivot.values.clone(), p.pivot.source.1, p.area)).collect::<Vec<_>>();
    assert_eq!(seen(&again.book), seen(doc.book()));
    assert_eq!(doc.book().sheet(out).unwrap().pivots.len(), ALL.len());
    let names: std::collections::BTreeSet<_> = again.book.sheets()[1].pivots.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names.len(), ALL.len());
    // They can be calculated again
    let (data, id) = (again.book.sheets()[0].id(), again.book.sheets()[1].id());
    let mut doc = Document::new(again.book);
    words(|w| {
        assert!((0..ALL.len()).all(|n| doc.pivot_is_current(id, n, w)));
        doc.type_in(data, at("D2"), "11", Grammar::ENGLISH).unwrap();
        assert!(!doc.pivot_is_current(id, 0, w));
        let pivot = doc.book().sheet(id).unwrap().pivots[0].pivot.clone();
        doc.change_pivot(id, 0, pivot, w).unwrap();
    });
    assert_eq!(doc.book().sheet(id).unwrap().value(at("B2")), &Value::Number(16.5));
}

#[test]
fn what_is_unknown_is_named_as_a_loss() {
    let (doc, _) = book(&ALL[1..2]);
    let bytes = write(doc.book(), Kind::Ods).unwrap().0;
    assert_eq!(read(&changed(&bytes, "ignore-empty-rows", "ignore-empty-rows")).unwrap().book.sheets()[1].pivots.len(), 1);
    for (from, new) in [
        ("table:show-filter-button=\"false\"", ""),
        ("table:show-filter-button=\"false\"", "table:show-filter-button=\"false\" table:grand-total=\"row\""),
        ("table:orientation=\"row\"", "table:orientation=\"page\""),
        ("table:function=\"average\"", "table:function=\"stdev\""),
        ("table:show-empty=\"false\"", "table:show-empty=\"true\""),
        ("tabular-layout", "outline-subtotals-top"),
        ("table:order=\"ascending\"", "table:order=\"descending\""),
        ("<table:data-pilot-subtotal table:function=\"auto\"", "<table:data-pilot-subtotal table:function=\"max\""),
        ("<table:data-pilot-sort-info", "<table:data-pilot-members><table:data-pilot-member table:name=\"North\" table:display=\"false\"/></table:data-pilot-members><table:data-pilot-sort-info"),
        ("<table:data-pilot-level", "<table:data-pilot-groups table:source-field-name=\"Region\"/><table:data-pilot-level"),
        ("table:source-field-name=\"Region\"", "table:source-field-name=\"Gone\""),
        ("table:source-field-name=\"Price\"", "table:source-field-name=\"Price\" table:is-data-layout-field=\"true\""),
    ] {
        let read = read(&changed(&bytes, from, new)).unwrap();
        let sheet = &read.book.sheets()[1];
        assert!(sheet.pivots.is_empty(), "{new}");
        assert_eq!(read.losses, [Loss { key: "pivotTable", sheet: Some(sheet.id()) }], "{new}");
        // The results are there, and saving names it again
        assert_eq!(sheet.value(at("A13")), &Value::text("North"), "{new}");
        assert_eq!(losses(&read.book), read.losses);
    }
}

#[test]
fn fields_need_titles_of_their_own() {
    for title in ["", "region", "=1/3"] {
        let (mut doc, out) = book(&ALL[1..2]);
        let data = doc.book().sheets()[0].id();
        doc.type_in(data, at("B1"), title, Grammar::ENGLISH).unwrap();
        let (bytes, lost) = write(doc.book(), Kind::Ods).unwrap();
        assert_eq!(lost, [Loss { key: "pivotTable", sheet: Some(out) }], "{title}");
        assert!(read(&bytes).unwrap().book.sheets()[1].pivots.is_empty());
    }
}
