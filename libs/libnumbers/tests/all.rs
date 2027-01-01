//! Files are made here, with the fields that the reader needs.
use libnumbers::{read, Error};
use libsheet::{style::{Across, Down, Stroke}, Area, At, Value};

#[derive(Clone, Default)]
struct Fields(Vec<u8>);

fn varint(mut number: u64, out: &mut Vec<u8>) {
    while number > 127 {
        out.push(number as u8 | 128);
        number >>= 7;
    }
    out.push(number as u8);
}

fn new() -> Fields {
    Fields::default()
}

impl Fields {
    fn number(mut self, id: u32, number: u64) -> Self {
        varint(u64::from(id << 3), &mut self.0);
        varint(number, &mut self.0);
        self
    }
    fn float(mut self, id: u32, number: f32) -> Self {
        varint(u64::from(id << 3 | 5), &mut self.0);
        self.0.extend(number.to_le_bytes());
        self
    }
    fn double(mut self, id: u32, number: f64) -> Self {
        varint(u64::from(id << 3 | 1), &mut self.0);
        self.0.extend(number.to_le_bytes());
        self
    }
    fn bytes(mut self, id: u32, bytes: &[u8]) -> Self {
        varint(u64::from(id << 3 | 2), &mut self.0);
        varint(bytes.len() as u64, &mut self.0);
        self.0.extend(bytes);
        self
    }
    fn text(self, id: u32, text: &str) -> Self {
        self.bytes(id, text.as_bytes())
    }
    fn sub(self, id: u32, fields: Fields) -> Self {
        self.bytes(id, &fields.0)
    }
    fn to(self, id: u32, object: u64) -> Self {
        self.sub(id, new().number(1, object))
    }
}

type Objects = Vec<(u64, u32, Fields)>;

fn file(objects: &Objects) -> Vec<u8> {
    let mut plain = Vec::new();
    for (id, kind, fields) in objects {
        let head = new().number(1, *id).sub(2, new().number(1, (*kind).into()).number(3, fields.0.len() as u64));
        varint(head.0.len() as u64, &mut plain);
        plain.extend(head.0);
        plain.extend(&fields.0);
    }
    let mut packed = Vec::new();
    for block in plain.chunks(60_000) {
        let mut one = Vec::new();
        varint(block.len() as u64, &mut one);
        one.push(61 << 2);
        one.extend(((block.len() - 1) as u16).to_le_bytes());
        one.extend(block);
        packed.push(0);
        packed.extend(&(one.len() as u32).to_le_bytes()[..3]);
        packed.extend(one);
    }
    let mut zip = libzip::zip::ZipWriter::new();
    zip.add("Index/Document.iwa", &packed, false);
    zip.finish()
}

fn cell(kind: u8, flags: u32, values: &[&[u8]]) -> Option<Vec<u8>> {
    let mut cell = vec![5, kind, 0, 0, 0, 0, 0, 0];
    cell.extend(flags.to_le_bytes());
    values.iter().for_each(|value| cell.extend(*value));
    Some(cell)
}

fn decimal(digits: u64, exponent: i32) -> [u8; 16] {
    ((u128::from(digits)) | ((exponent + 6176) as u128) << 113).to_le_bytes()
}

fn row(at: u64, cells: &[Option<Vec<u8>>]) -> Fields {
    let (mut bytes, mut places) = (Vec::new(), Vec::new());
    for cell in cells {
        places.extend(cell.as_ref().map_or(u16::MAX, |_| (bytes.len() / 4) as u16).to_le_bytes());
        bytes.extend(cell.iter().flatten());
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    }
    new().number(1, at).number(2, cells.len() as u64).bytes(3, &[]).bytes(4, &[]).number(5, 5).bytes(6, &bytes).bytes(7, &places).number(8, 1)
}

fn colour(part: f32) -> Fields {
    new().number(1, 1).float(3, part).float(4, part).float(5, part).float(6, 1.0)
}

/// Two sheets: one with a table of four rows and four columns, one with a chart and two tables.
fn sample() -> Objects {
    let key = |n: u32| n.to_le_bytes();
    let (text, value, style) = (0x8, 0x2000, 0x20);
    let rows = [
        row(0, &[cell(3, text, &[&key(1)]), cell(3, text, &[&key(2)]), None, None]),
        row(1, &[
            cell(2, 1 | value, &[&decimal(12345, -1), &key(1)]),
            // With a style of its own and a formula (0x200)
            cell(10, 1 | style | 0x200 | 0x4000, &[&decimal(995, -2), &key(1), &key(1), &key(2)]),
            cell(5, 4 | 0x8000, &[&86_400f64.to_le_bytes(), &key(3)]),
            cell(6, 2, &[&1f64.to_le_bytes()]),
        ]),
        row(2, &[
            cell(7, 2 | 0x10000, &[&5400f64.to_le_bytes(), &key(4)]),
            cell(8, 0, &[]),
            cell(2, 1 | value, &[&decimal(2, 0), &key(5)]),
            cell(2, 1 | value, &[&decimal(9, 0), &key(5)]),
        ]),
        row(3, &[
            cell(9, 0x10, &[&key(1)]),
            cell(5, 4, &[&(-4e9f64).to_le_bytes()]),
            cell(3, text | 0x80000, &[&key(1), &key(1)]),
            cell(2, 1, &[&decimal(12345678901234567, -17)]),
        ]),
    ];
    let entry = |n: u64| new().number(1, n).number(2, 1);
    let list = |kind: u64| new().number(1, kind).number(2, 9);
    let range = |from: u64, to: u64| new().number(1, from).number(2, to);
    let node = new().number(1, 67).sub(40, new().sub(3, range(1, 2)).sub(4, range(0, 0)));
    let merge = new().sub(3, new().number(1, 1).sub(2, new().sub(1, new().sub(1, node))));
    let data = |tile: u64| {
        let tiles = new().sub(1, new().number(1, 0).to(2, tile)).number(2, 256);
        new().sub(1, new().number(1, 1).to(2, 62)).to(2, 63).sub(3, tiles).to(4, 65).to(5, 66).to(6, 67).to(11, 68).to(16, 77).to(17, 69).to(19, 78).to(22, 68)
    };
    let model = |name: &str, tile: u64, rows: u64, columns: u64| {
        let regions = new().to(3, 70).to(18, 71).to(19, 72).to(24, 21).to(25, 20);
        let mut model = regions.text(1, "id").sub(4, data(tile)).number(6, rows).number(7, columns).text(8, name).number(9, 1);
        model = model.number(12, 1).number(29, 1).double(16, 20.0).double(17, 60.0);
        if rows > 1 { model.sub(47, new().sub(2, merge.clone())) } else { model }
    };
    let stroke = |width: f32, light: f32| new().sub(1, colour(light)).float(2, width).sub(6, new().number(1, 1));
    let pair = |kind: u64, id: u32, fields: Fields| new().number(1, kind).sub(id, fields);
    let menu = new().sub(2, new().number(1, 1)).sub(2, pair(5, 5, new().text(1, "Rot"))).sub(2, pair(5, 5, new().text(1, "Grün")));
    let formats = [
        new().number(1, 256).number(2, 2).number(5, 1),
        new().number(1, 257).number(2, 2).text(3, "EUR"),
        new().number(1, 261).text(14, "dd.MM.y"),
        new().number(1, 268).number(7, 1),
        new().number(1, 266).number(38, 1).number(39, 1),
    ];
    let formats = formats.into_iter().zip(1..).fold(list(2), |list, (format, n)| list.sub(3, entry(n).sub(6, format)));
    let link = new().sub(1, new().number(1, 0).to(2, 40));
    vec![
        (1, 1, new().to(1, 2).to(1, 3)),
        (2, 2, new().text(1, "Umsatz").to(2, 60).number(3, 0)),
        (3, 2, new().text(1, "Zwei/Drei").to(2, 80).to(2, 81).to(2, 82)),
        (60, 6000, new().sub(1, new()).to(2, 61)),
        (61, 6001, model("Tabelle 1", 64, 4, 4)),
        (62, 6006, new().number(1, 1).sub(2, new().number(1, 1).float(2, 30.0).number(3, 0)).sub(2, new().number(1, 3).float(2, 0.0).number(3, 1))),
        (63, 6006, new().number(1, 1).sub(2, new().number(1, 0).float(2, 100.0).number(3, 0))),
        (64, 6002, rows.into_iter().fold(new(), |tile, row| tile.sub(5, row))),
        (65, 6005, list(1).sub(3, entry(1).text(3, "Kopf\u{2028}zwei")).sub(3, entry(2).text(3, "Breit"))),
        (66, 6005, list(4).sub(3, entry(1).to(4, 73))),
        (67, 6005, list(3).sub(3, entry(1).sub(5, new().sub(1, new())))),
        (68, 6005, formats),
        (69, 6005, list(8).sub(3, entry(1).to(9, 74))),
        (70, 6003, new().sub(1, new()).sub(11, new().sub(60, stroke(0.35, 0.0)).sub(46, stroke(2.0, 0.5)).sub(2, new().sub(1, colour(0.9))))),
        (71, 6004, new().sub(1, new()).sub(11, new().number(3, 1).number(8, 1))),
        (72, 6004, new().sub(1, new().to(3, 71)).sub(11, new().sub(1, new().sub(1, colour(0.5))).number(3, 0))),
        (73, 6004, new().sub(1, new().to(3, 71)).sub(11, new().sub(1, new().sub(1, colour(0.0))))),
        (74, 6218, new().to(1, 75)),
        (75, 2001, new().number(1, 5).text(3, "mit Link").sub(11, link)),
        (40, 2032, new().sub(1, new()).text(2, "https://example.org/")),
        (77, 6005, list(7).sub(3, entry(1).to(4, 79))),
        (78, 6005, list(10).sub(3, entry(1).to(10, 90))),
        (79, 6206, menu),
        (90, 3056, new().text(1, "Stimmt das?").to(3, 91).to(4, 92)),
        (91, 212, new().text(1, "Kim")),
        (92, 3056, new().text(1, "Ja").to(3, 91)),
        (20, 2022, new().sub(1, new().to(3, 21)).sub(11, new().number(1, 1)).sub(12, new().number(1, 2))),
        (21, 2022, new().sub(1, new()).sub(11, new().float(3, 10.0).text(5, "HelveticaNeue")).sub(12, new().number(1, 4))),
        (80, 5021, new()),
        // A table in a group
        (81, 3008, new().sub(1, new()).to(2, 83)),
        (82, 6000, new().sub(1, new()).to(2, 84)),
        (83, 6000, new().sub(1, new()).to(2, 85)),
        (84, 6001, model("Mit einem ziemlich langen Namen", 86, 1, 1)),
        (85, 6001, model("Klein", 86, 1, 1)),
        (86, 6002, new().sub(5, row(0, &[cell(2, 1, &[&decimal(7, 0)])]))),
    ]
}

#[test]
fn values_and_formats() {
    let read = read(&file(&sample())).unwrap();
    let sheet = &read.book.sheets()[0];
    assert_eq!(sheet.name(), "Umsatz");
    let format = |row, column| &*read.book.styles.get(sheet.cell(At::new(row, column)).unwrap().style).format;
    let value = |row, column| sheet.value(At::new(row, column)).clone();
    assert_eq!(value(0, 0), Value::text("Kopf\nzwei"));
    assert_eq!((value(1, 0), format(1, 0)), (Value::Number(1234.5), "#,##0.00"));
    assert_eq!((value(1, 1), format(1, 1)), (Value::Number(9.95), "0.00\\ [$€]"));
    assert_eq!((value(1, 2), format(1, 2)), (Value::Number(36_893.0), "dd.mm.yyyy"));
    assert_eq!(value(1, 3), Value::Bool(true));
    assert_eq!((value(2, 0), format(2, 0)), (Value::Number(0.0625), "[h]:mm:ss"));
    assert_eq!(value(2, 1), Value::Error(libsheet::Error::Value));
    // A menu shows its text, never the place in the list.
    assert_eq!(value(2, 2), Value::text("Grün"));
    assert_eq!(value(2, 3), Value::Error(libsheet::Error::Value));
    assert_eq!(value(3, 0), Value::text("mit Link"));
    assert_eq!(sheet.links[&At::new(3, 0)], "https://example.org/");
    // Before 1900
    assert_eq!(value(3, 1), Value::text("1874-03-31 16:53"));
    assert_eq!(sheet.notes[&At::new(3, 2)], ("Kim".into(), "Stimmt das?\n\nKim: Ja".into()));
    assert_eq!(value(3, 3), Value::Number(0.12345678901234567));
}

#[test]
fn looks_and_sizes() {
    let read = read(&file(&sample())).unwrap();
    let sheet = &read.book.sheets()[0];
    let style = |row, column| read.book.styles.get(sheet.cell(At::new(row, column)).unwrap().style);
    let head = style(0, 0);
    assert!(head.font.bold && !head.align.wrap && head.align.across == Across::Centre && head.align.down == Down::Middle);
    assert_eq!((&*head.font.name, head.font.size, head.fill.unwrap().rgb), ("Helvetica Neue", 1000, 0x80_8080));
    assert_eq!(head.borders.bottom.unwrap().stroke, Stroke::Medium);
    assert_eq!(head.borders.left, None);
    let body = style(1, 0);
    assert!(!body.font.bold && body.align.wrap && body.fill.is_none());
    assert_eq!(body.borders.bottom.unwrap().stroke, Stroke::Hair);
    assert_eq!(style(1, 1).fill.unwrap().rgb, 0);
    assert_eq!(style(2, 0).fill.unwrap().rgb, 0xE5_E5E5);
    assert_eq!(sheet.merged, [Area::new(At::new(0, 1), At::new(0, 2))]);
    assert_eq!((sheet.frozen, sheet.paper.repeat_rows, sheet.paper.landscape), ((1, 0), Some((0, 0)), true));
    assert_eq!((sheet.width(0), sheet.width(1)), (1_270_000, 762_000));
    assert_eq!((sheet.row(1).unwrap().height, sheet.row(3).unwrap().hidden), (Some(381_000), true));
}

#[test]
fn sheets_and_losses() {
    let read = read(&file(&sample())).unwrap();
    let names: Vec<&str> = read.book.sheets().iter().map(|sheet| sheet.name()).collect();
    assert_eq!(names, ["Umsatz", "Zwei_Drei - Klein", "Zwei_Drei - Mit einem ziemlich"]);
    assert_eq!(read.book.sheets()[1].value(At::new(0, 0)), &Value::Number(7.0));
    let mut keys: Vec<&str> = read.losses.iter().map(|loss| loss.key).collect();
    keys.dedup();
    assert_eq!(keys, ["chart", "formula", "sheet-name", "style", "validation"]);
    // Named again before saving, and the values arrive.
    let (bytes, losses) = libxlsx::write(&read.book, libxlsx::Kind::Xlsx).unwrap();
    assert!(["chart", "formula", "validation"].iter().all(|key| losses.iter().any(|loss| loss.key == *key)), "{losses:?}");
    let again = libxlsx::read(&bytes).unwrap().book;
    for (old, new) in read.book.sheets().iter().zip(again.sheets()) {
        for (row, cells) in old.rows() {
            for (column, cell) in cells.cells() {
                assert_eq!(&cell.value, new.value(At::new(row, *column)));
            }
        }
    }
}

#[test]
fn other_files() {
    let is = |bytes: &[u8], error: Error| assert_eq!(read(bytes).unwrap_err(), error);
    is(b"", Error::NotAWorkbook);
    is(b"PK\x03\x04", Error::Damaged);
    let mut pages = sample();
    pages[0].1 = 10_000;
    is(&file(&pages), Error::NotAWorkbook);
    let zip = |name: &str| {
        let mut zip = libzip::zip::ZipWriter::new();
        zip.add(name, b"x", false);
        zip.finish()
    };
    is(&zip("index.xml"), Error::TooOld);
    is(&zip(".iwph"), Error::Encrypted);
}

/// A part that is missing must not look like an empty table.
#[test]
fn missing_parts() {
    for gone in [2, 60, 61, 64, 84, 86] {
        let mut objects = sample();
        objects.retain(|object| object.0 != gone);
        assert!(read(&file(&objects)).is_err(), "{gone}");
    }
}

#[test]
fn small_files_do_not_ask_for_much() {
    // The same table many times, groups in a circle, and a huge empty table
    let mut objects = sample();
    objects[1].2 = (0..40_000).fold(new().text(1, "A"), |sheet, _| sheet.to(2, 60).to(2, 81));
    objects.iter_mut().find(|o| o.0 == 81).unwrap().2 = new().to(2, 81).to(2, 83);
    assert_eq!(read(&file(&objects)).unwrap().book.sheets().len(), 3);
    let mut objects = sample();
    let model = objects.iter_mut().find(|o| o.0 == 61).unwrap();
    model.2 = model.2.clone().number(6, 1_000_000).number(7, 10_000);
    let start = std::time::Instant::now();
    if let Ok(read) = read(&file(&objects)) {
        assert!(read.losses.iter().any(|loss| loss.key == "style"));
    }
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn broken_files_end() {
    let good = sample();
    let mut seed = 7u64;
    let mut random = |most: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % most as u64) as usize
    };
    let (mut fine, mut refused) = (0, 0);
    for _ in 0..6_000 {
        let mut objects = good.clone();
        for _ in 0..=random(3) {
            let at = random(objects.len());
            let bytes = &mut objects[at].2.0;
            if bytes.is_empty() {
                continue;
            }
            let place = random(bytes.len());
            match random(4) {
                0 => bytes.truncate(place),
                1 => bytes[place] = 0xFF,
                _ => bytes[place] = random(256) as u8,
            }
        }
        match read(&file(&objects)) {
            Ok(read) => {
                fine += 1;
                libxlsx::write(&read.book, libxlsx::Kind::Xlsx).ok();
            }
            Err(_) => refused += 1,
        }
    }
    assert!(fine > 100 && refused > 100, "{fine} {refused}");
}

/// Reading stops because of the size, and says so.
#[test]
fn the_limit_is_not_damage() {
    let mut objects = sample();
    let text = "a".repeat(4_000_000);
    objects.iter_mut().find(|o| o.0 == 75).unwrap().2 = new().number(1, 5).text(3, &text);
    let cells: Vec<_> = (0..200).map(|_| cell(9, 0x10, &[&1u32.to_le_bytes()])).collect();
    objects.iter_mut().find(|o| o.0 == 64).unwrap().2 = new().sub(5, row(0, &cells));
    let model = objects.iter_mut().find(|o| o.0 == 61).unwrap();
    model.2 = model.2.clone().number(7, 200);
    assert_eq!(read(&file(&objects)).unwrap_err(), Error::TooLarge);
}

#[test]
fn cells_share_long_texts() {
    let mut objects = sample();
    let (rows, columns) = (1000, 200);
    let text = "a".repeat(30_000);
    objects.iter_mut().find(|o| o.0 == 65).unwrap().2 = new().number(1, 1).number(2, 9).sub(3, new().number(1, 1).number(2, 1).text(3, &text));
    let cells: Vec<_> = (0..columns).map(|_| cell(3, 0x8, &[&1u32.to_le_bytes()])).collect();
    objects.iter_mut().find(|o| o.0 == 64).unwrap().2 = (0..rows).fold(new(), |tile, at| tile.sub(5, row(at, &cells)));
    let model = objects.iter_mut().find(|o| o.0 == 61).unwrap();
    model.2 = model.2.clone().number(6, rows).number(7, columns);
    let read = read(&file(&objects)).unwrap();
    let text = |row, column| match read.book.sheets()[0].value(At::new(row, column)) {
        Value::Text(text) => text.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(text(0, 0).len(), 30_000);
    assert!(std::sync::Arc::ptr_eq(&text(0, 0), &text(999, 199)));
}
