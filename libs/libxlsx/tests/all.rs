//! A workbook with everything that the model can hold, written and read again.
use libsheet::{formula, loss::Loss, sheet::*, style::*, workbook::Name, Area, At, Error, Grammar, SheetId, StyleId, Value, Workbook};
use libxlsx::{read, write, Kind};
use std::sync::Arc;

fn at(text: &str) -> At {
    At::parse(text).unwrap()
}

fn area(text: &str) -> Area {
    Area::parse(text).unwrap()
}

/// Without a name, a font would come back as the one that Excel uses.
fn calibri() -> Font {
    Font { name: Arc::from("Calibri"), ..Font::default() }
}

fn full() -> Workbook {
    let mut book = Workbook::new();
    let usual = Style { font: calibri(), ..Style::default() };
    book.styles.set_default(usual.clone());
    let one = book.add_sheet("Größe & Preis").unwrap();
    let two = book.add_sheet("O'Neill").unwrap();
    let hidden = book.add_sheet("Hidden").unwrap();
    let text = |book: &Workbook, text: &str| formula::read_or_keep(book, one, text, Grammar::XLSX);

    let line = |stroke, rgb| Some(Border { stroke, colour: Some(Colour::rgb(rgb)) });
    let loud = book.styles.id(Style {
        font: Font { name: Arc::from("Arial"), size: 1450, bold: true, italic: true, strike: true, underline: Underline::Double, colour: Some(Colour::rgb(0x123456)) },
        fill: Some(Colour::rgb(0xFFEE00)),
        borders: Borders { left: line(Stroke::Hair, 1), right: line(Stroke::Thick, 2), top: line(Stroke::Double, 3), bottom: line(Stroke::Dotted, 4) },
        align: Align { across: Across::Centre, down: Down::Top, wrap: true, indent: 2, turn: -30, shrink: false },
        format: Arc::from("#,##0.00\\ \"€\";[Red]-#,##0.00\\ \"€\""),
        locked: false,
        hide_formula: true,
    });
    let date = book.styles.id(Style { format: Arc::from("m/d/yyyy"), ..usual });
    let plain = StyleId(0);
    book.load_value(one, at("A1"), Value::text(" two\nlines \r _x0041_ "), loud);
    book.load_value(one, at("B1"), Value::text("two colours"), plain);
    book.load_value(one, at("C1"), Value::Bool(true), plain);
    book.load_value(one, at("D1"), Value::Error(Error::NotAvailable), plain);
    book.load_value(one, at("E1"), Value::Empty, loud);
    for (place, number) in [0.1, -1e300, 1e-9, 123_456_789_012_345.0, 1.0 / 3.0].into_iter().enumerate() {
        book.load_value(one, At::new(1, place as u32), Value::Number(number), date);
    }
    book.load_formula(one, at("A3"), "SUM(A2:B2)*'O''Neill'!$A$1", Grammar::XLSX, Value::Number(5.0), plain);
    book.load_formula(one, at("B3"), "IF(A2>0,\"a\"\"b\",\"\")", Grammar::XLSX, Value::text("a\"b"), plain);
    book.load_formula(one, at("C3"), "_xlfn.CONCAT(A1,1)", Grammar::XLSX, Value::text("x1"), plain);
    book.load_formula(one, at("D3"), "NOSUCH(A1)", Grammar::XLSX, Value::Number(42.0), plain);
    book.load_array(one, area("A5:A6"), "A2:A3*2", Grammar::XLSX, Value::Number(1.0), plain);
    book.load_value(two, at("A1"), Value::Number(2.0), plain);
    book.load_value(hidden, at("XFD1048576"), Value::Number(9.0), plain);

    let rule = |areas: &str, when, order| Rule {
        areas: vec![area(areas)],
        when,
        look: Look { bold: Some(true), colour: Some(Colour::rgb(0xFF0000)), fill: Some(Colour::rgb(0x00FF00)), ..Look::default() },
        order,
        stop: order == 1,
    };
    let rules = vec![
        rule("A1:B9", When::Is(Relation::Between, vec![text(&book, "1"), text(&book, "$A$2")]), 1),
        rule("C1:C9", When::Formula(text(&book, "C1>AVERAGE($C$1:$C$9)")), 2),
        rule("D1:D9", When::Text(Compare::Begins, Arc::from("a\"b")), 3),
        rule("E1:E9", When::Top { count: 3, largest: false, percent: true }, 4),
        rule("F1:F9", When::Average { above: false }, 5),
        rule("G1:G9", When::Twice, 6),
        Rule { look: Look::default(), ..rule("H1:H9", When::Scale(vec![(Stop::Lowest, Colour::rgb(1)), (Stop::Percentile(50.0), Colour::rgb(2)), (Stop::Number(7.5), Colour::rgb(3))]), 7) },
        Rule { look: Look::default(), ..rule("I1:I9", When::Bar { low: Stop::Lowest, high: Stop::Highest, colour: Colour::rgb(0x638EC6) }, 8) },
    ];
    let validation = |areas: &str, allow| Validation {
        areas: vec![area(areas), area("Z1")],
        allow,
        empty_too: true,
        strict: true,
        hint: Some(("Title".into(), "Hint".into())),
        refusal: Some((String::new(), "No <that>".into())),
    };
    let validations = vec![
        validation("A10", Allow::List(vec![Arc::from("yes"), Arc::from("no \"way\"")])),
        validation("A11", Allow::ListFrom(text(&book, "$A$1:$A$5"))),
        validation("A12", Allow::Whole(Relation::GreaterEqual, vec![text(&book, "3")])),
        validation("A13", Allow::Date(Relation::Between, vec![text(&book, "1"), text(&book, "2")])),
        validation("A14", Allow::Formula(text(&book, "LEN(A14)>2"))),
    ];
    let vat = text(&book, "'O''Neill'!$A$1");
    book.names.push(Name { name: "VAT".into(), sheet: None, formula: vat.clone(), hidden: false });
    book.names.push(Name { name: "Local".into(), sheet: Some(two), formula: vat, hidden: true });

    let sheet = book.sheet_mut(one).unwrap();
    sheet.runs.insert(at("B1"), vec![(0, Font { bold: true, ..calibri() }), (4, Font { name: Arc::from("Arial"), colour: Some(Colour::rgb(0xFF)), ..Font::default() })]);
    sheet.row_mut(3).height = Some(30 * 12_700);
    sheet.row_mut(6).hidden = true;
    (sheet.row_mut(7).style, sheet.row_mut(7).level) = (Some(loud), 2);
    sheet.columns.insert(0, Column { width: Some(100 * 9525), ..Column::default() });
    sheet.columns.insert(1, Column { width: Some(100 * 9525), ..Column::default() });
    sheet.columns.insert(3, Column { width: Some(50 * 9525), hidden: true, style: Some(loud), level: 1 });
    sheet.merged = vec![area("G1:H2")];
    sheet.frozen = (2, 1);
    sheet.tab = Some(Colour::rgb(0xABCDEF));
    (sheet.grid, sheet.zoom, sheet.right_to_left) = (false, 150, true);
    sheet.rules = rules;
    sheet.validations = validations;
    let tests = [
        (0, Test::OneOf(vec![Arc::from("a"), Arc::from("b & c")], true)),
        (1, Test::Compare(vec![(Compare::Greater, Value::Number(1.0)), (Compare::LessEqual, Value::Number(9.0))], true)),
        (2, Test::Compare(vec![(Compare::Contains, Value::text("x"))], false)),
        (3, Test::Top { count: 10, largest: true, percent: false }),
        (4, Test::Average { above: true }),
    ];
    sheet.filter = Some(Filter { area: area("A20:E30"), tests: tests.into_iter().collect() });
    sheet.row_mut(22).filtered = true;
    sheet.notes.insert(at("B2"), ("Me".into(), "Two\nlines".into()));
    sheet.notes.insert(at("C9"), (String::new(), "Second".into()));
    sheet.links.insert(at("A1"), "https://example.org/?a=1&b=2".into());
    sheet.links.insert(at("B1"), "#'O''Neill'!A1".into());
    sheet.paper = Paper {
        size: (841.89, 1190.55),
        landscape: true,
        margins: [36.0, 72.0, 18.0, 54.0],
        fit: Some((1, 0)),
        area: Some(area("A1:F40")),
        repeat_rows: Some((0, 1)),
        repeat_columns: Some((0, 0)),
        grid: true,
        headings: true,
        header: ["&A".into(), "R && D".into(), String::new()],
        footer: [String::new(), "&P / &N".into(), "&D".into()],
        ..Paper::default()
    };
    sheet.protected = true;
    sheet.selected = area("C5:D6");
    book.sheet_mut(hidden).unwrap().hidden = true;
    book.from_1904 = true;
    book.as_shown = true;
    book.repeats = Some(libsheet::workbook::Repeats { most: 50, change: 0.0001 });
    book.active = 1;
    book.loaded(false);
    book
}

/// Everything about a sheet that has to survive. Kept parts differ: they are about the file.
fn look(book: &Workbook, id: SheetId) -> String {
    let mut sheet = book.sheet(id).unwrap().clone();
    sheet.kept.clear();
    let mut all = format!("{sheet:#?}");
    // Numbers of styles may change, their looks may not.
    for (row, cells) in sheet.rows() {
        for (column, cell) in cells.cells() {
            all += &format!("\n{} {:?}", At::new(row, *column), book.styles.get(cell.style));
        }
    }
    all
}

fn same(one: &Workbook, other: &Workbook) {
    assert_eq!(one.sheets().len(), other.sheets().len());
    for (a, b) in one.sheets().iter().zip(other.sheets()) {
        let (a, b) = (look(one, a.id()), look(other, b.id()));
        for (a, b) in a.lines().zip(b.lines()) {
            assert_eq!(a, b);
        }
        assert_eq!(a.len(), b.len());
    }
    assert_eq!(format!("{:?}", one.names), format!("{:?}", other.names));
    assert_eq!((one.repeats, one.as_shown), (other.repeats, other.as_shown));
    assert_eq!((one.from_1904, one.active), (other.from_1904, other.active));
}

#[test]
fn everything_survives() {
    let book = full();
    let (bytes, losses) = write(&book, Kind::Xlsx).unwrap();
    assert_eq!(losses, []);
    if let Ok(name) = std::env::var("KEEP") {
        std::fs::write(name, &bytes).unwrap();
    }
    let first = read(&bytes).unwrap();
    assert_eq!((first.losses.as_slice(), first.template, first.macros), (&[][..], false, false));
    same(&book, &first.book);
    // Once more, now with the original in hand
    let (bytes, losses) = write(&first.book, Kind::Xltx).unwrap();
    assert_eq!(losses, []);
    let second = read(&bytes).unwrap();
    assert!(second.template);
    same(&book, &second.book);
}

#[test]
fn changed_comments_replace_the_old_ones() {
    let (bytes, _) = write(&full(), Kind::Xlsx).unwrap();
    let mut book = read(&bytes).unwrap().book;
    let id = book.sheets()[0].id();
    book.sheet_mut(id).unwrap().notes.remove(&at("B2"));
    let again = read(&write(&book, Kind::Xlsx).unwrap().0).unwrap().book;
    assert_eq!(again.sheets()[0].notes.keys().collect::<Vec<_>>(), [&at("C9")]);
    book.sheet_mut(id).unwrap().notes.clear();
    let again = read(&write(&book, Kind::Xlsx).unwrap().0).unwrap().book;
    assert!(again.sheets()[0].notes.is_empty());
}

#[test]
fn a_formula_of_another_format_is_named_as_a_loss() {
    let mut book = Workbook::new();
    let id = book.add_sheet("A").unwrap();
    let body = formula::Body::Raw(Arc::from("['file:///x.ods'#$A.A1]"), Grammar::ODS);
    book.load_tree(id, at("A1"), formula::Formula { body, array: None, frozen: true }, Value::Number(3.0), StyleId(0));
    let (bytes, losses) = write(&book, Kind::Xlsx).unwrap();
    assert_eq!(losses, [Loss { key: "formula", sheet: Some(id) }]);
    let again = read(&bytes).unwrap().book;
    let cell = again.sheets()[0].cell(at("A1")).unwrap();
    assert_eq!((&cell.value, cell.formula.is_none()), (&Value::Number(3.0), true));
}

/// A damaged file gives an error or a workbook, never a panic.
#[test]
fn damaged_files() {
    let (bytes, _) = write(&full(), Kind::Xlsx).unwrap();
    for length in (0..bytes.len()).step_by(97) {
        let _ = read(&bytes[..length]);
    }
    std::thread::scope(|scope| {
        for part in 0..4 {
            let bytes = &bytes;
            scope.spawn(move || damaged_parts(bytes.clone(), part, 750));
        }
    });
}

fn damaged_parts(bytes: Vec<u8>, mut seed: u32, rounds: usize) {
    let mut random = |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as usize % most
    };
    // Packed data hides changes behind its checksum, so the XML itself is changed.
    let package = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let names: Vec<String> = package.names().filter(|n| n.starts_with("xl/") && !n.contains("_rels")).map(String::from).collect();
    let parts = ["\"", "<", ">", "/", "0", "-1", "999999999999", "A1", "XFD1048576", ":", "", "&", "true", " ", "e9"];
    for round in 0..rounds {
        let mut out = libopc::Builder::opc();
        let broken = &names[random(names.len())];
        for name in &names {
            let mut part = package.read(name).unwrap();
            if name == broken {
                for _ in 0..1 + round % 3 {
                    let start = random(part.len());
                    let end = (start + random(6)).min(part.len());
                    part.splice(start..end, parts[random(parts.len())].bytes());
                }
            }
            out.add(name, package.content_type(name).unwrap(), part);
        }
        out.relate("", "officeDocument", "xl/workbook.xml");
        for part in names.iter().filter(|n| *n != "xl/workbook.xml" || n.contains("sheet")) {
            for link in package.relationships(part).unwrap() {
                if link.external { out.relate_external(part, &link.uri, &link.target) } else { out.relate(part, &link.uri, &link.target) };
            }
        }
        for link in package.relationships("xl/workbook.xml").unwrap() {
            out.relate("xl/workbook.xml", &link.uri, &link.target);
        }
        if let Ok(read) = read(&out.finish().unwrap()) {
            write(&read.book, Kind::Xlsx).ok();
        }
    }
}

/// `12a` is no number and there is no text number 99: both are said, and what is there stays.
#[test]
fn wrong_values_are_named() {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    for (place, number) in [("A1", 11111.0), ("A2", 22222.0), ("A3", 3.0)] {
        book.load_value(id, at(place), Value::Number(number), StyleId(0));
    }
    let package = libopc::Package::open(write(&book, Kind::Xlsx).unwrap().0, &libopc::Limits::default()).unwrap();
    let changed = |from: &str, to: &str| {
        let mut out = libopc::Builder::opc();
        for name in package.names().filter(|name| !name.contains("_rels") && !name.starts_with('[')) {
            let mut data = package.read(name).unwrap();
            if name.contains("worksheets/") {
                let text = String::from_utf8(data).unwrap();
                assert!(text.contains(from));
                data = text.replace(from, to).into_bytes();
            }
            out.add(name, package.content_type(name).unwrap(), data);
            for link in package.relationships(name).unwrap() {
                out.relate(name, &link.uri, &link.target);
            }
        }
        out.relate("", "officeDocument", "xl/workbook.xml");
        read(&out.finish().unwrap()).unwrap()
    };
    let named = [Loss { key: "part", sheet: Some(id) }];
    let odd = changed("<v>11111</v>", "<v>12a</v>");
    assert_eq!((odd.book.sheets()[0].value(at("A1")), odd.losses.as_slice()), (&Value::text("12a"), &named[..]));
    let empty = changed("<v>22222</v>", "<v> </v>");
    assert_eq!((empty.book.sheets()[0].value(at("A2")), empty.losses.as_slice()), (&Value::Empty, &[][..]));
    let missing = changed("r=\"A3\"", "r=\"A3\" t=\"s\"");
    assert_eq!((missing.book.sheets()[0].value(at("A3")), missing.losses.as_slice()), (&Value::Empty, &named[..]));
}

/// The box of a comment at the edge would otherwise lie outside of the sheet.
#[test]
fn boxes_of_comments_stay_on_the_sheet() {
    let mut book = Workbook::new();
    let id = book.add_sheet("Edge").unwrap();
    let places = ["A1", "XFA7", "XFB7", "XFD1048576"];
    for place in places {
        book.sheet_mut(id).unwrap().notes.insert(at(place), (String::new(), "Note".into()));
    }
    let (bytes, _) = write(&book, Kind::Xlsx).unwrap();
    let package = libopc::Package::open(bytes.clone(), &libopc::Limits::default()).unwrap();
    let name = package.names().find(|name| name.ends_with(".vml")).unwrap().to_string();
    let drawing = String::from_utf8(package.read(&name).unwrap()).unwrap();
    let boxes: Vec<Vec<u32>> = drawing.split("<x:Anchor>").skip(1)
        .map(|rest| rest.split('<').next().unwrap().split(", ").map(|number| number.parse().unwrap()).collect()).collect();
    assert_eq!(boxes.len(), places.len());
    for edge in boxes {
        assert!(edge[0] < edge[4] && edge[4] < 16_384 && edge[2] < edge[6] && edge[6] < 1_048_576, "{edge:?}");
    }
    assert_eq!(read(&bytes).unwrap().book.sheets()[0].notes.len(), places.len());
}
