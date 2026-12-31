// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The files are made here, field by field.

mod maker;

use libdocument::length::points;
use libdocument::*;
use libiwork::grid::Grid;
use libiwork::value::{Decimal, Value};
use libiwork::{read, App, Error, Store};
use maker::*;

fn paragraphs(blocks: &[Block]) -> Vec<&Paragraph> {
    blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(&**p) } else { None }).collect()
}

fn texts(blocks: &[Block]) -> Vec<String> {
    paragraphs(blocks).iter().map(|p| p.text().to_string()).collect()
}

fn table(doc: &Document) -> &Table {
    doc.body.iter().find_map(|b| if let Block::Table(t) = b { Some(&**t) } else { None }).unwrap()
}

fn cell_text(table: &Table, row: usize, cell: usize) -> String {
    texts(&table.rows[row].cells[cell].blocks).join("|")
}

#[test]
fn styles_and_letters() {
    let doc = read(sample().file()).unwrap();
    let p = paragraphs(&doc.body);
    let heading = doc.styles.get(p[0].style.unwrap()).unwrap();
    assert_eq!((p[0].text(), &heading.name[..], &heading.key[..]), ("Ü😀berschrift", "heading 1", "Heading1"));
    assert_eq!((heading.para.outline, heading.letters.size, heading.letters.bold), (Some(0), Some(48), Some(true)));
    assert_eq!(heading.letters.font.as_deref(), Some("Helvetica Neue"));
    assert_eq!(heading.letters.colour, Some(Colour::Rgb(0xFF0000)));
    // The paragraph has a style with changes by hand.
    let body = doc.styles.get(p[1].style.unwrap()).unwrap();
    assert_eq!(body.name, "Text");
    assert_eq!(doc.styles.usual, p[1].style);
    assert_eq!((p[1].own.align, p[1].own.before, body.para.before), (Some(Align::Centre), Some(points(12)), Some(0)));
    assert_eq!((p[1].own.left, p[1].own.first), (Some(points(20)), Some(points(-20))));
    let runs: Vec<_> = p[1].runs().map(|(range, span)| (&p[1].text()[range], span.own.italic, span.link.as_deref())).collect();
    assert_eq!(runs, [("ganz ", None, None), ("schräg", Some(true), None), (" und ", None, None), ("Link", None, Some("https://example.org/"))]);
    assert_eq!(doc.tab, points(36));
    // A new page, and no trace of what was deleted
    assert_eq!((p[4].text(), p[4].own.page_before), ("Neue Seite bleibt", Some(true)));
    assert!(doc.losses.contains(&Loss::TrackedChanges));
}

#[test]
fn lists_notes_and_comments() {
    let doc = read(sample().file()).unwrap();
    let p = paragraphs(&doc.body);
    let item = |n: usize| p[n].own.item.flatten().unwrap();
    assert_eq!((p[2].text(), p[3].text()), ("Punkt", "Tiefer"));
    let first = doc.lists.level(item(2)).unwrap();
    assert_eq!((first.kind, &first.text[..], first.left, first.first), (NumberKind::Decimal, "%1.", points(18), -points(18)));
    let second = doc.lists.level(item(3)).unwrap();
    assert_eq!((second.kind, &second.text[..], item(3).level), (NumberKind::LowerLetter, "(%2)", 1));
    let mut numbers = Numbers::default();
    let shown: Vec<_> = [2, 3].map(|n| numbers.next(&doc.lists, item(n)).unwrap()).into();
    assert_eq!(shown, ["4.", "(a)"]);
    assert_eq!(p[4].own.item, None);

    let notes: Vec<_> = p[5].objects().iter().filter_map(|o| if let Object::Note { kind, story } = o { Some((*kind, *story)) } else { None }).collect();
    assert_eq!(notes.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(), [NoteKind::Foot, NoteKind::Comment]);
    assert_eq!(texts(&doc.stories[notes[0].1].blocks), ["Die Fußnote"]);
    let comment = &doc.stories[notes[1].1];
    assert_eq!((texts(&comment.blocks), &comment.author[..]), (vec!["Wirklich?".to_string()], "Kim"));
    assert_eq!(p[5].text(), "Text\u{FFFC} hier\u{FFFC} Ende");
}

#[test]
fn pages_and_headers() {
    let doc = read(sample().file()).unwrap();
    let first = paragraphs(&doc.body).iter().find_map(|p| p.section.clone()).unwrap();
    let last = &doc.section;
    assert_eq!((first.page.width, first.page.left, first.columns.count), (points(400), points(50), 1));
    assert_eq!((last.start, last.columns.count, last.columns.gap), (SectionStart::NewPage, 2, points(10)));
    assert_eq!((last.number, first.number), (Some(7), None));
    let header = &doc.stories[first.headers.usual.unwrap()].blocks;
    let line = paragraphs(header)[0];
    assert_eq!(line.text(), "links\t\trechts \u{FFFC}");
    assert!(matches!(&line.objects()[0], Object::Field(Field { kind: FieldKind::PageNumber, .. })));
    assert_eq!(line.own.tabs.as_ref().unwrap()[1].at, points(300));
}

#[test]
fn tables_become_tables() {
    let doc = read(sample().file()).unwrap();
    let table = table(&doc);
    assert_eq!((table.rows.len(), table.grid.clone()), (3, vec![points(100), points(60), points(60)]));
    assert_eq!(cell_text(table, 0, 0), "Kopf|zwei Zeilen");
    assert_eq!((table.rows[0].cells.len(), table.rows[0].cells[0].span, table.rows[0].header), (2, 2, true));
    assert_eq!(table.rows[0].cells[0].ground, Colour::Rgb(0x808080));
    assert_eq!((cell_text(table, 1, 0), cell_text(table, 1, 1), cell_text(table, 1, 2)), ("-1.234,50".into(), "reich".into(), "TRUE".into()));
    assert_eq!((table.rows[1].cells[2].merge, table.rows[2].cells[2].merge), (Merge::Below, Merge::Above));
    assert_eq!(cell_text(table, 2, 0), "01.01.2001");
    assert_eq!(paragraphs(&table.rows[1].cells[0].blocks)[0].own.align, Some(Align::Right));
    assert_eq!(table.rows[1].cells[1].left.unwrap().width, points(2));
    assert!(doc.losses.contains(&Loss::Other("Formulas in tables".into())));
}

#[test]
fn old_tables_are_read() {
    let doc = read(sample_with(true).file()).unwrap();
    let table = table(&doc);
    assert_eq!((cell_text(table, 0, 0), cell_text(table, 1, 0)), ("Kopf|zwei Zeilen".into(), "-1.234,50".into()));
    assert_eq!((cell_text(table, 1, 1), cell_text(table, 1, 2), cell_text(table, 2, 0)), ("reich".into(), "TRUE".into(), "01.01.2001".into()));
}

#[test]
fn pictures_and_boxes() {
    let doc = read(sample().file()).unwrap();
    let p = paragraphs(&doc.body);
    let picture = p.iter().flat_map(|p| p.objects()).find_map(|o| if let Object::Picture(p) = o { Some(p) } else { None }).unwrap();
    assert_eq!((doc.media[picture.media].kind.as_str(), &picture.about[..]), ("png", "Ein Bild"));
    // The mask shows the right half.
    assert_eq!((picture.width, picture.height, picture.crop), (points(50), points(40), [500, 0, 0, 0]));
    let float = picture.float.unwrap();
    assert_eq!((float.across, float.down), ((From::Margin, Spot::At(points(5))), (From::Page, Spot::At(points(30)))));
    let all = texts(&doc.body);
    let box_at = all.iter().position(|t| t == "Im Kasten").unwrap();
    assert!(all[box_at + 1].starts_with("nach dem Kasten"), "{all:?}");
    assert_eq!(all.last().unwrap(), "Auf der Seite");
    assert!(doc.losses.contains(&Loss::Shapes));
}

#[test]
fn tables_without_a_document() {
    let store = Store::open(sample().file()).unwrap();
    assert_eq!(store.app(), Some(App::Pages));
    let grid = Grid::read(&store, TABLE).unwrap();
    let cell = &grid.cells[&(1, 0)];
    assert_eq!(cell.value, Value::Number(Decimal { digits: -12345, exponent: -1 }));
    assert!(cell.formula.is_some());
    assert_eq!((grid.header_rows, grid.areas.len()), (1, 2));
}

#[test]
fn other_files_are_refused() {
    assert_eq!(read(b"nothing".to_vec()).unwrap_err(), Error::NotADocument);
    assert_eq!(read(zip(&[("index.xml", b"<a/>".to_vec())])).unwrap_err(), Error::TooOld);
    assert_eq!(read(zip(&[("Index/Document.iwa", vec![1; 40]), (".iwph", vec![1])])).unwrap_err(), Error::Encrypted);
    assert_eq!(read(zip(&[("word/document.xml", b"<a/>".to_vec())])).unwrap_err(), Error::NotADocument);
    let mut numbers = Maker::default();
    numbers.add(1, 1, Fields::default());
    assert_eq!(Store::open(numbers.file()).unwrap().app(), Some(App::Numbers));
    assert_eq!(read(numbers.file()).unwrap_err(), Error::NotADocument);
}

#[test]
fn the_older_package_in_a_package() {
    let maker = sample();
    let inner = zip(&[("Index/Document.iwa", maker.part())]);
    let doc = read(zip(&[("Index.zip", inner), ("Data/bild-9.png", PNG.to_vec())])).unwrap();
    assert_eq!(doc.body, read(maker.file()).unwrap().body);
}

/// A text box that holds itself, and one text that many places name
#[test]
fn circles_end() {
    let mut maker = sample();
    maker.add(BOX_TEXT, 2001, Fields::default().text(3, "\u{FFFC}\u{FFFC}").sub(9, attributes(&[(0, Some(BOX_PLACE)), (1, Some(BOX_PLACE))])));
    let doc = read(maker.file()).unwrap();
    assert!(doc.losses.iter().any(|loss| *loss == Loss::Other("Text boxes in text boxes".into())));

    let mut maker = sample();
    let long = "x".repeat(1 << 20);
    maker.add(BOX_TEXT, 2001, Fields::default().text(3, &long));
    let places: Vec<_> = (0..2000).map(|n| (n, Some(BOX_PLACE))).collect();
    maker.add(BODY, 2001, Fields::default().text(3, &"\u{FFFC}".repeat(2000)).sub(9, attributes(&places)));
    assert_eq!(read(maker.file()).unwrap_err(), Error::TooLarge);
}

/// Small files that would fill the memory or never end
#[test]
fn greedy_files_are_refused() {
    let refused = |maker: Maker| assert_eq!(read(maker.file()).unwrap_err(), Error::TooLarge);
    let mut lines = sample();
    lines.add(BODY, 2001, Fields::default().text(3, &"\n".repeat(4 << 20)));
    refused(lines);
    let places = |id: u64| {
        let all: Vec<_> = (0..20_000).map(|n| (n, Some(id))).collect();
        Fields::default().text(3, &"\u{FFFC}".repeat(20_000)).sub(9, attributes(&all))
    };
    let mut tables = sample();
    tables.add(BODY, 2001, places(58));
    tables.change(MODEL, |fields| fields.number(6, 1_000_000).number(7, 1));
    refused(tables);
    // A large object that nothing is made of
    let mut objects = sample();
    objects.add(BODY, 2001, places(BOX_PLACE));
    objects.add(BOX_TEXT, 2001, Fields::default().bytes(99, &vec![1; 1 << 20]));
    refused(objects);
}

/// Many cells that name the same long text
#[test]
fn cells_share_their_text() {
    let table = |rows: u64| {
        let mut maker = sample();
        let cell = [&[5, 3, 0, 0, 0, 0, 0, 0][..], &8u32.to_le_bytes(), &1u32.to_le_bytes()].concat();
        let line = |row| new().number(1, row).bytes(6, &cell).bytes(7, &vec![0; 2000]);
        maker.add(64, 6002, (0..rows).fold(new().number(1, 0), |tile, row| tile.sub(5, line(row))));
        maker.add(65, 6005, new().number(1, 1).sub(3, new().number(1, 1).text(3, &"x".repeat(100_000))));
        maker.change(MODEL, |fields| fields.number(6, rows).number(7, 1000));
        maker.file()
    };
    let store = Store::open(table(100)).unwrap();
    let grid = Grid::read(&store, TABLE).unwrap();
    let mut texts = grid.cells.values().map(|cell| if let Value::Text(text) = &cell.value { text } else { panic!() });
    let first = texts.next().unwrap();
    assert_eq!((first.len(), texts.filter(|text| std::sync::Arc::ptr_eq(first, text)).count()), (100_000, 99_999));
    assert_eq!(read(table(200)).unwrap_err(), Error::TooLarge);
}

/// Until 2016 a menu stores only the place of what was chosen.
#[test]
fn menus_show_what_was_chosen() {
    let chosen = |place: f64| {
        let mut maker = sample_with(true);
        let cell = number_cell(true, 2, 0x24, &[&1u32.to_le_bytes(), &place.to_le_bytes()]);
        maker.add(64, 6002, new().number(1, 0).sub(5, row(true, 1, &[Some(cell)])));
        maker.add(68, 6005, new().number(1, 2).sub(3, new().number(1, 1).sub(6, new().number(1, 266).number(39, 4))));
        maker.add(80, 6005, new().number(1, 7).sub(3, new().number(1, 4).to(4, 81)));
        let items = new().sub(2, new().number(1, 1)).sub(2, new().number(1, 5).sub(5, new().text(1, "Birne")));
        maker.add(81, 6206, items.sub(2, new().number(1, 4).sub(4, new().double(1, 2.5))));
        let store = Store::open(maker.file()).unwrap();
        let grid = Grid::read(&store, TABLE).unwrap();
        grid.cells.get(&(1, 0)).map(|cell| cell.value.clone()).unwrap_or_default()
    };
    assert_eq!([chosen(0.0), chosen(1.0)], [Value::Empty, Value::Text("Birne".into())]);
    assert_eq!([chosen(2.0), chosen(3.0)], [Value::Number(2.5.into()), Value::Error]);
}

#[test]
fn a_huge_table_is_refused() {
    for (rows, columns) in [(u64::MAX, 3), (900_000, 9000), (3, 1 << 40)] {
        let mut maker = sample();
        maker.change(MODEL, |fields| fields.number(6, rows).number(7, columns));
        assert_eq!(read(maker.file()).unwrap_err(), Error::TooLarge);
    }
}

/// Bytes are changed inside of the objects, where no checksum finds them.
#[test]
fn broken_objects_never_panic() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut random = |most: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % most as u64) as usize
    };
    let samples = [sample(), sample_with(true)];
    let mut read_well = 0;
    for round in 0..12_000 {
        let mut maker = samples[round % 2].clone();
        for _ in 0..1 + random(4) {
            let count = maker.objects.len();
            let object = &mut maker.objects[random(count)].2.0;
            if object.is_empty() {
                continue;
            }
            let at = random(object.len());
            match random(4) {
                0 => object[at] = random(256) as u8,
                1 => object[at] ^= 1 << random(8),
                2 => object.truncate(at),
                _ => object[at] = 0xFF,
            }
        }
        if let Ok(doc) = read(maker.file()) {
            read_well += 1;
            let sound = |blocks: &[Block]| paragraphs(blocks).iter().all(|p| p.is_sound());
            assert!(sound(&doc.body) && doc.stories.iter().all(|story| sound(&story.blocks)));
            if round % 8 == 0 {
                libdocx::write(&doc, None).unwrap();
            }
        }
    }
    assert!(read_well > 6000, "{read_well}");
}

#[test]
fn broken_packages_never_panic() {
    let file = sample().file();
    for end in (0..file.len()).step_by(7) {
        assert!(read(file[..end].to_vec()).is_err());
    }
    let part = sample().part();
    for at in 0..part.len().min(6000) {
        let mut broken = part.clone();
        broken[at] = broken[at].wrapping_add(1 + (at % 200) as u8);
        let _ = read(zip(&[("Index/Document.iwa", broken)]));
    }
}
