//! Pivot tables in files: new ones, those of other programs, and those that only stay.
use libopc::{Builder, Limits, Package};
use libsheet::{edit::Document, pivot::{How, Pivot, Words}, Area, At, Grammar, SheetId, StyleId, Value, Workbook};
use libxlsx::{read, write, Kind};

fn words<T>(run: impl FnOnce(&Words) -> T) -> T {
    let show = |v: &Value, _| match v {
        Value::Number(n) => n.to_string(),
        Value::Text(t) => t.to_string(),
        _ => String::new(),
    };
    run(&Words { total: "Total", blank: "(blank)", part: &|n| format!("{n} total"), value: &|how, n| format!("{how:?} of {n}"), show: &show })
}

fn book(pivots: &[(&str, &[u32], &[u32], &[(u32, How)])]) -> (Document, SheetId) {
    let mut book = Workbook::new();
    let data = book.add_sheet("My Data").unwrap();
    let out = book.add_sheet("Out").unwrap();
    let rows = [["Region", "Kind", "Year", "Price"], ["North", "Tea", "2025", "10"], ["South", "Tea", "2025", "20"], ["North", "Milk", "2026", "5.5"], ["South", "Milk", "2026", "7"]];
    for (r, row) in rows.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            book.load_value(data, At::new(r as u32, c as u32), text.parse().map_or_else(|_| Value::text(text), Value::Number), StyleId::default());
        }
    }
    book.loaded(true);
    let mut doc = Document::new(book);
    for (at, rows, columns, values) in pivots {
        let pivot = Pivot { source: (data, Area::parse("A1:D5").unwrap()), rows: rows.to_vec(), columns: columns.to_vec(), values: values.to_vec() };
        words(|w| doc.add_pivot(out, At::parse(at).unwrap(), pivot, w)).unwrap();
    }
    (doc, out)
}

const THREE: &[(&str, &[u32], &[u32], &[(u32, How)])] = &[
    ("A1", &[0], &[], &[(3, How::Sum)]),
    ("A10", &[0, 1], &[2], &[(3, How::Sum), (3, How::Average)]),
    ("J1", &[1], &[2], &[(3, How::Most)]),
];

fn saved(book: &Workbook) -> (Vec<u8>, Workbook) {
    let (bytes, losses) = write(book, Kind::Xlsx).unwrap();
    assert_eq!(losses, []);
    let read = read(&bytes).unwrap();
    assert_eq!(read.losses, []);
    (bytes, read.book)
}

/// The file with other texts in its parts.
fn changed(bytes: &[u8], changes: &[(&str, &str, &str)]) -> Vec<u8> {
    let package = Package::open(bytes.to_vec(), &Limits::default()).unwrap();
    let mut to = Builder::opc();
    let main = package.related("", "officeDocument").unwrap().unwrap();
    to.relate("", "officeDocument", &main);
    to.keep(&package, &main).unwrap();
    for (part, from, new) in changes {
        let text = String::from_utf8(package.read(part).unwrap()).unwrap();
        assert!(text.contains(from), "{part}: {from} {text}");
        assert!(to.replace(part, text.replace(from, new).into_bytes()));
    }
    to.finish().unwrap()
}

#[test]
fn new_ones_survive() {
    let (doc, out) = book(THREE);
    let before = doc.book().sheet(out).unwrap().pivots.clone();
    let (bytes, again) = saved(doc.book());
    let sheet = &again.sheets()[1];
    assert_eq!(sheet.pivots.iter().map(|p| (&p.pivot.rows, &p.pivot.columns, &p.pivot.values, p.area, p.pivot.source.1)).collect::<Vec<_>>(), before.iter().map(|p| (&p.pivot.rows, &p.pivot.columns, &p.pivot.values, p.area, p.pivot.source.1)).collect::<Vec<_>>());
    assert_eq!(sheet.pivots[0].name, "PivotTable1");
    assert!(sheet.kept.iter().all(|k| k.name != "pivotTable") && again.kept.iter().all(|k| k.name != "pivotCaches"));
    let id = sheet.id();
    // They can be calculated again, and the next file has each of them once
    let mut doc = Document::new(again);
    words(|w| {
        assert!((0..3).all(|n| doc.pivot_is_current(id, n, w)));
        doc.type_in(doc.book().sheets()[0].id(), At::parse("D2").unwrap(), "11", Grammar::ENGLISH).unwrap();
        let pivot = doc.book().sheet(id).unwrap().pivots[0].pivot.clone();
        doc.change_pivot(id, 0, pivot, w).unwrap();
    });
    doc.delete_pivot(id, 1);
    let (next, last) = saved(doc.book());
    assert_eq!(last.sheets()[1].value(At::parse("B2").unwrap()), &Value::Number(16.5));
    assert_eq!(last.sheets()[1].pivots.len(), 2);
    let count = |bytes: &[u8]| Package::open(bytes.to_vec(), &Limits::default()).unwrap().names().filter(|n| n.contains("pivot")).count();
    assert!(count(&bytes) > count(&next));
}

#[test]
fn what_is_unknown_stays_in_the_file() {
    let (doc, _) = book(THREE);
    let (bytes, _) = saved(doc.book());
    let (table, cache) = ("xl/anycal/pivotTable1.xml", "xl/anycal/pivotSource1.xml");
    for (part, from, new) in [
        (table, "<dataFields", "<pageFields count=\"1\"><pageField fld=\"1\"/></pageFields><dataFields"),
        (table, "useAutoFormatting=\"1\"", "rowGrandTotals=\"0\""),
        (table, "fld=\"3\"", "fld=\"3\" showDataAs=\"percentOfTotal\""),
        (table, "fld=\"3\"", "fld=\"3\" subtotal=\"stdDev\""),
        (table, "<field x=\"0\"/>", "<field x=\"-3\"/>"),
        (table, "<field x=\"0\"/>", &"<field x=\"0\"/>".repeat(33)),
        (table, "<dataField name=\"Sum of Price\" fld=\"3\"/>", &"<dataField name=\"x\" fld=\"3\"/>".repeat(257)),
        (cache, "sheet=\"My Data\"", "name=\"Table1\""),
        (cache, "name=\"Kind\"", "name=\"Kind\" formula=\"Price*2\""),
    ] {
        let read = read(&changed(&bytes, &[(part, from, new)])).unwrap();
        let sheet = &read.book.sheets()[1];
        assert_eq!(sheet.pivots.len(), 2, "{new}");
        assert_eq!(sheet.kept.iter().filter(|k| k.name == "pivotTable").count(), 1);
        // The unknown one goes back as it was, the others keep out of its way
        let (again, book) = saved(&read.book);
        assert_eq!((book.sheets()[1].pivots.len(), book.sheets()[1].kept.iter().filter(|k| k.name == "pivotTable").count()), (2, 1), "{new}");
        let package = Package::open(again, &Limits::default()).unwrap();
        assert!(String::from_utf8(package.read(part).unwrap()).unwrap().contains(new));
        let main = String::from_utf8(package.read("xl/workbook.xml").unwrap()).unwrap();
        let mut ids: Vec<&str> = main.split("cacheId=\"").skip(1).map(|t| t.split('"').next().unwrap()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 3, "{main}");
    }
}

#[test]
fn a_column_without_a_title_is_named_as_a_loss() {
    let (mut doc, out) = book(&THREE[..1]);
    let data = doc.book().sheets()[0].id();
    doc.type_in(data, At::parse("B1").unwrap(), "", Grammar::ENGLISH).unwrap();
    let (bytes, losses) = write(doc.book(), Kind::Xlsx).unwrap();
    assert_eq!(losses, [libsheet::Loss { key: "pivotTable", sheet: Some(out) }]);
    assert!(read(&bytes).unwrap().book.sheets()[1].pivots.is_empty());
}

/// For a look with another program: `PIVOT_FILE=… cargo test -- --ignored`
#[test]
#[ignore]
fn make_a_file() {
    let (doc, _) = book(THREE);
    std::fs::write(std::env::var("PIVOT_FILE").unwrap(), write(doc.book(), Kind::Xlsx).unwrap().0).unwrap();
}
