//! Files made here, record by record, as [MS-XLS] and [MS-CFB] describe them.
use libsheet::{chart::{Corner, Kind, Legend, Stack, Title}, formula::Body, sheet::{Allow, Relation, When}, style::*, Area, At, Error as Wrong, Grammar, Loss, SheetId, Value};
use libxls::{read, Error};

fn at(text: &str) -> At {
    At::parse(text).unwrap()
}

fn area(text: &str) -> Area {
    Area::parse(text).unwrap()
}

#[derive(Default)]
struct File(Vec<u8>);

/// Numbers of two bytes in a row.
fn words(all: &[u16]) -> Vec<u8> {
    all.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn wide(text: &str) -> Vec<u8> {
    words(&text.encode_utf16().collect::<Vec<_>>())
}

fn long(text: &str) -> Vec<u8> {
    [&(text.encode_utf16().count() as u16).to_le_bytes()[..], &[1], &wide(text)].concat()
}

fn short(text: &str) -> Vec<u8> {
    [&[text.encode_utf16().count() as u8, 1][..], &wide(text)].concat()
}

impl File {
    fn add(&mut self, kind: u16, parts: &[&[u8]]) {
        let data = parts.concat();
        self.0.extend(words(&[kind, data.len() as u16]));
        self.0.extend(data);
    }
    fn formula(&mut self, row: u16, column: u16, stored: [u8; 8], steps: &[u8], extra: &[u8]) {
        self.add(6, &[&words(&[row, column, 15]), &stored, &[0; 6], &(steps.len() as u16).to_le_bytes(), steps, extra]);
    }
}

/// A container with one stream, padded to the size from which streams have sectors of their own.
fn container(name: &str, mut stream: Vec<u8>) -> Vec<u8> {
    stream.resize(stream.len().max(4096).next_multiple_of(512), 0);
    let sectors = (stream.len() / 512) as u32;
    let tables = (sectors + 1).div_ceil(127).max(1);
    let mut head = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1".to_vec();
    head.resize(24, 0);
    head.extend(words(&[0x3E, 3, 0xFFFE, 9, 6, 0, 0, 0]));
    for number in [0, tables, tables, 0, 4096, 0xFFFF_FFFE, 0, 0xFFFF_FFFE, 0] {
        head.extend(u32::to_le_bytes(number));
    }
    head.extend((0..109).flat_map(|n| if n < tables { n } else { u32::MAX }.to_le_bytes()));
    let mut next = vec![0xFFFF_FFFD; tables as usize];
    next.push(0xFFFF_FFFE);
    next.extend((1..sectors).map(|n| tables + 1 + n));
    next.push(0xFFFF_FFFE);
    next.resize(tables as usize * 128, u32::MAX);
    head.extend(next.iter().flat_map(|n| n.to_le_bytes()));
    let entry = |name: &str, kind: u8, child: u32, start: u32, size: u32| {
        let mut entry = wide(name);
        entry.resize(64, 0);
        entry.extend(words(&[(name.len() as u16 + 1) * 2]));
        entry.extend([kind, 1]);
        entry.extend([u32::MAX, u32::MAX, child].iter().flat_map(|n| n.to_le_bytes()));
        entry.resize(116, 0);
        entry.extend([start, size, 0].iter().flat_map(|n| n.to_le_bytes()));
        entry
    };
    head.extend(entry("Root Entry", 5, 1, 0xFFFF_FFFE, 0));
    head.extend(entry(name, 2, u32::MAX, tables + 1, stream.len() as u32));
    head.extend([0; 256]);
    head.extend(stream);
    head
}

const TEXT: [u8; 8] = [0, 0, 0, 0, 0, 0, 0xFF, 0xFF];

/// Stacked columns of A2:A3 with a title, an axis with limits and a legend below.
fn chart(file: &mut File, kind: u16) {
    file.add(0x1003, &[&[0; 12]]);
    file.add(0x1033, &[]);
    file.add(0x1051, &[&[1, 2], &words(&[0, 0, 11]), &[0x3B, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0]]);
    file.add(0x100D, &[&[0; 2], &short("Sales")]);
    file.add(0x1006, &[&words(&[0xFFFF, 0, 0, 0])]);
    file.add(0x1033, &[]);
    file.add(0x100A, &[&[0; 8], &words(&[1, 0, 10, 10])]);
    file.add(0x1034, &[]);
    file.add(0x1034, &[]);
    file.add(0x101D, &[&words(&[1]), &[0; 16]]);
    file.add(0x1033, &[]);
    file.add(0x101F, &[&0f64.to_le_bytes(), &50f64.to_le_bytes(), &[0; 24], &words(&[1])]);
    file.add(0x1021, &[&words(&[1])]);
    file.add(0x1034, &[]);
    file.add(kind, &[&words(&[0, 150, 2])]);
    file.add(0x1015, &[&[0; 16], &[0, 0, 0, 0]]);
    file.add(0x1025, &[&[0; 32]]);
    file.add(0x1033, &[]);
    file.add(0x100D, &[&[0; 2], &short("Title")]);
    file.add(0x1027, &[&words(&[1, 0, 0])]);
    file.add(0x1034, &[]);
}

/// Two sheets, `One` with everything and `O'Neill`.
fn stream() -> Vec<u8> {
    let mut file = File::default();
    file.add(0x809, &[&words(&[0x600, 5, 0, 0, 0, 0, 0, 0])]);
    file.add(0x3D, &[&words(&[0, 0, 0, 0, 0, 1, 0, 1, 600])]);
    for (size, flags, colour, weight) in [(200, 0, 0x7FFF, 400), (240, 2, 10, 700)] {
        file.add(0x31, &[&words(&[size, flags, colour, weight, 0]), &[0, 0, 0, 0], &short("Arial")]);
    }
    file.add(0x41E, &[&words(&[164]), &long("0.0 \"€\"")]);
    for _ in 0..16 {
        file.add(0xE0, &[&words(&[0, 0, 1]), &[0x20, 0, 0, 0], &[0; 8], &words(&[0x20C0])]);
    }
    // Bold red letters on a full green pattern, in the middle, turned, with a thin line on the left
    let fill = 1u32 << 26;
    file.add(0xE0, &[&words(&[1, 164, 0]), &[0x1A, 120, 2, 0], &(1u32 | 12 << 16).to_le_bytes(), &fill.to_le_bytes(), &words(&[11 | 65 << 7])]);
    let sheets = file.0.len();
    file.add(0x85, &[&[0; 4], &[0, 0], &short("One")]);
    file.add(0x85, &[&[0; 4], &[1, 0], &short("O'Neill")]);
    file.add(0x1AE, &[&words(&[2, 0x401])]);
    file.add(0x1AE, &[&words(&[1, 0x3A01])]);
    file.add(0x23, &[&[0; 6], &short("EDATUM"), &[0; 2]]);
    file.add(0x1AE, &[&words(&[1, 9]), &[1], &wide("other.xls")]);
    file.add(0x17, &[&words(&[4, 0, 0, 0, 0, 1, 1, 1, 0xFFFE, 0xFFFE, 2, 0, 0])]);
    let name = |flags: u16, sheet: u16, name: &str, steps: &[u8]| {
        [&words(&[flags])[..], &[0, name.len() as u8], &words(&[steps.len() as u16, 0, sheet]), &[0; 4], &[0], name.as_bytes(), steps].concat()
    };
    file.add(0x18, &[&name(0, 0, "Rate", &[0x3A, 0, 0, 1, 0, 1, 0])]);
    file.add(0x18, &[&name(0x20, 1, "\x07", &[0x3B, 0, 0, 0, 0, 1, 0, 0, 0, 0xFF, 0])]);
    // The second text goes on in another record, there with letters of one byte.
    let (first, rich) = (long("Grüße"), [&words(&[6])[..], &[9], &words(&[1]), &wide("ab€")].concat());
    file.add(0xFC, &[&3u32.to_le_bytes(), &2u32.to_le_bytes(), &first, &rich]);
    file.add(0x3C, &[&[0], b"cde", &words(&[3, 1])]);
    file.add(0x0A, &[]);

    let mut starts = [file.0.len() as u32, 0];
    file.add(0x809, &[&words(&[0x600, 0x10, 0, 0, 0, 0, 0, 0])]);
    file.add(0x55, &[&words(&[8])]);
    file.add(0x7D, &[&words(&[1, 2, 2560, 15, 1, 0])]);
    file.add(0x208, &[&words(&[0, 0, 5, 600, 0, 0, 0x40, 15])]);
    file.add(0xFD, &[&words(&[0, 0, 16, 0, 0])]);
    file.add(0xFD, &[&words(&[0, 1, 15, 1, 0])]);
    file.add(0x203, &[&words(&[1, 0, 15]), &0.1f64.to_le_bytes()]);
    // 12345678 / 100, -5 and 1.5 in four bytes
    let packed = [12_345_678u32 << 2 | 3, (-5i32 as u32) << 2 | 2, (1.5f64.to_bits() >> 32) as u32];
    let packed: Vec<u8> = packed.iter().flat_map(|n| [&words(&[15])[..], &n.to_le_bytes()].concat()).collect();
    file.add(0xBD, &[&words(&[2, 0]), &packed, &words(&[2])]);
    file.add(0x205, &[&words(&[3, 0, 15]), &[1, 0]]);
    file.add(0x205, &[&words(&[3, 1, 15]), &[42, 1]]);
    // A2*2 with its result, a text, and a formula of three cells
    file.formula(4, 0, 0.2f64.to_le_bytes(), &[0x44, 1, 0, 0, 0xC0, 0x1E, 2, 0, 5], &[]);
    file.formula(4, 1, TEXT, &[&[0x17][..], &short("a\"b")].concat(), &[]);
    file.add(0x207, &[&long("a\"b")]);
    file.formula(5, 0, 1f64.to_le_bytes(), &[1, 5, 0, 0, 0], &[]);
    file.add(0x4BC, &[&words(&[5, 7]), &[0, 0, 0, 3], &words(&[9]), &[0x4C, 0xFF, 0xFF, 1, 0xC0, 0x1E, 1, 0, 3]]);
    file.formula(6, 0, 2f64.to_le_bytes(), &[1, 5, 0, 0, 0], &[]);
    file.formula(7, 0, 3f64.to_le_bytes(), &[1, 5, 0, 0, 0], &[]);
    // An array formula with an array in it
    file.formula(8, 0, 1f64.to_le_bytes(), &[1, 8, 0, 0, 0], &[]);
    let array = [&[1, 0, 0, 1][..], &7f64.to_le_bytes(), &[2], &long("x")].concat();
    file.add(0x221, &[&words(&[8, 9]), &[0, 0], &[0; 6], &words(&[8]), &[0x60, 0, 0, 0, 0, 0, 0, 0], &array]);
    file.formula(9, 0, 4f64.to_le_bytes(), &[1, 8, 0, 0, 0], &[]);
    // Another sheet, a name, an add-in, another file
    file.formula(10, 0, 5f64.to_le_bytes(), &[0x5A, 1, 0, 0, 0, 0, 0], &[]);
    file.formula(11, 0, 6f64.to_le_bytes(), &[0x43, 1, 0, 0, 0], &[]);
    file.formula(12, 0, 7f64.to_le_bytes(), &[0x39, 2, 0, 1, 0, 0, 0, 0x1E, 1, 0, 0x1E, 2, 0, 0x42, 3, 0xFF, 0], &[]);
    file.formula(13, 0, 8f64.to_le_bytes(), &[0x5A, 3, 0, 0, 0, 0, 0], &[]);
    // SUM of one area with its short form, and of two joined ones
    file.formula(14, 0, 9f64.to_le_bytes(), &[0x25, 0, 0, 0xFF, 0xFF, 1, 0xC0, 1, 0xC0, 0x19, 0x10, 0, 0], &[]);
    file.formula(15, 0, 9f64.to_le_bytes(), &[0x24, 0, 0, 0, 0xC0, 0x24, 1, 0, 0, 0xC0, 0x10, 0x15, 0x22, 1, 4, 0], &[]);
    file.add(0xE5, &[&words(&[1, 20, 21, 0, 2])]);
    file.add(0x23E, &[&words(&[0x2BC, 0, 0, 0, 0, 0, 0, 0, 0])]);
    file.add(0x41, &[&words(&[1, 2, 2, 1, 0])]);
    file.add(0x14, &[&long("&Lleft&C&P of &N&Rright")]);
    // A comment and its text in a box
    file.add(0x5D, &[&words(&[0x15, 0x12, 0x19, 7]), &[0; 14]]);
    file.add(0x1B6, &[&[0; 10], &words(&[4, 0, 0, 0])]);
    file.add(0x3C, &[&[0], b"Note"]);
    file.add(0x1C, &[&words(&[1, 1, 0, 7]), &long("Anna")]);
    let address = wide("https://example.org/\0");
    file.add(0x1B8, &[&words(&[1, 1, 0, 0]), &[0; 16], &2u32.to_le_bytes(), &3u32.to_le_bytes(),
        &[0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0, 0xAA, 0, 0x4B, 0xA9, 0x0B], &(address.len() as u32).to_le_bytes(), &address]);
    file.add(0x1B0, &[&words(&[1, 1, 0, 9, 0, 0, 1, 0, 9, 0, 0])]);
    file.add(0x1B1, &[&[1, 5], &words(&[3, 0]), &(1u32 << 29).to_le_bytes(), &words(&[0, 1 << 10, 13 << 7]), &[0x1E, 5, 0]]);
    let list = [&[0x17][..], &short("yes\0no")].concat();
    file.add(0x1BE, &[&(3u32 | 0x180 | 1 << 19).to_le_bytes(), &long("\0"), &long("\0"), &long("\0"), &long("\0"), &words(&[list.len() as u16, 0]), &list, &words(&[0, 0, 1, 0, 3, 4, 4])]);
    // A chart inside of the sheet, its records are not those of the sheet
    let place = words(&[0, 5, 512, 1, 128, 8, 0, 12, 0]);
    file.add(0xEC, &[&words(&[0x0F, 0xF004, 200, 0]), &words(&[0, 0xF010, 18, 0]), &place]);
    file.add(0x5D, &[&words(&[0x15, 0x12, 5, 8]), &[0; 14]]);
    file.add(0x809, &[&words(&[0x600, 0x20, 0, 0, 0, 0, 0, 0])]);
    file.add(0x203, &[&words(&[1, 0, 15]), &99f64.to_le_bytes()]);
    chart(&mut file, 0x1017);
    file.add(0x0A, &[]);
    // One of a kind that nobody shows
    file.add(0x809, &[&words(&[0x600, 0x20, 0, 0, 0, 0, 0, 0])]);
    chart(&mut file, 0x103F);
    file.add(0x0A, &[]);
    file.add(0x0A, &[]);
    starts[1] = file.0.len() as u32;
    file.add(0x809, &[&words(&[0x600, 0x10, 0, 0, 0, 0, 0, 0])]);
    file.add(0x0A, &[]);
    for (place, start) in [sheets, sheets + 4 + 8 + 6].into_iter().zip(starts) {
        file.0[place + 4..place + 8].copy_from_slice(&start.to_le_bytes());
    }
    file.0
}

#[test]
fn everything_is_read() {
    let read = read(&container("Workbook", stream())).unwrap();
    let book = &read.book;
    let (one, two) = (&book.sheets()[0], &book.sheets()[1]);
    assert_eq!((one.name(), two.name(), one.hidden, two.hidden, book.active), ("One", "O'Neill", false, true, 1));
    let values = [
        ("A1", Value::text("Grüße")), ("B1", Value::text("ab€cde")), ("A2", Value::Number(0.1)), ("A3", Value::Number(123_456.78)), ("B3", Value::Number(-5.0)),
        ("C3", Value::Number(1.5)), ("A4", Value::Bool(true)), ("B4", Value::Error(Wrong::NotAvailable)), ("A5", Value::Number(0.2)), ("B5", Value::text("a\"b")),
        ("A8", Value::Number(3.0)), ("A10", Value::Number(4.0)), ("A14", Value::Number(8.0)),
    ];
    for (place, value) in values {
        assert_eq!(*one.value(at(place)), value, "{place}");
    }
    let formulas = [
        ("A5", "A2*2"), ("B5", "\"a\"\"b\""), ("A6", "B5+1"), ("A7", "B6+1"), ("A8", "B7+1"), ("A9", "{7,\"x\"}"), ("A11", "'O''Neill'!$A$1"), ("A12", "Rate"),
        ("A13", "EDATE(1,2)"), ("A15", "SUM(B:B)"), ("A16", "SUM((A1,A2))"),
    ];
    for (place, text) in formulas {
        let formula = one.cell(at(place)).unwrap().formula.as_ref().unwrap_or_else(|| panic!("{place}"));
        assert!(matches!(formula.body, Body::Tree(_)), "{place}");
        assert_eq!(formula.text(book, Grammar::XLSX), text, "{place}");
    }
    assert_eq!(one.cell(at("A9")).unwrap().formula.as_ref().unwrap().array, Some(area("A9:A10")));
    // Other files are not opened, the last result stays.
    assert!(one.cell(at("A14")).unwrap().formula.is_none());
    assert_eq!(book.names.len(), 1);

    let look = book.styles.get(one.cell(at("A1")).unwrap().style);
    assert_eq!((look.font.bold, look.font.italic, look.font.size, look.font.colour), (true, true, 1200, Some(Colour::rgb(0xFF0000))));
    assert_eq!((look.fill, &*look.format, look.locked), (Some(Colour::rgb(0x00FF00)), "0.0 \"€\"", false));
    assert_eq!((look.align.across, look.align.down, look.align.wrap, look.align.turn, look.align.indent), (Across::Centre, Down::Middle, true, -30, 2));
    assert_eq!(look.borders.left, Some(Border { stroke: Stroke::Thin, colour: Some(Colour::rgb(0x0000FF)) }));
    assert_eq!(one.runs[&at("B1")].iter().map(|(from, font)| (*from, font.bold)).collect::<Vec<_>>(), [(0, false), (5, true)]);

    assert_eq!((one.usual_width, one.row(0).unwrap().height), (609_600, Some(381_000)));
    assert!(one.columns[&1].hidden && one.columns[&2].hidden && one.columns.len() == 2);
    assert_eq!((one.merged.as_slice(), one.frozen, one.grid), (&[area("A21:C22")][..], (2, 1), false));
    assert_eq!((one.paper.repeat_rows, &one.paper.header), (Some((0, 1)), &["left".into(), "&P of &N".into(), "right".into()]));
    assert_eq!(one.notes[&at("B2")], ("Anna".into(), "Note".into()));
    assert_eq!(one.links[&at("A2")], "https://example.org/");
    assert!(matches!(&one.rules[0].when, When::Is(Relation::Greater, limit) if limit.len() == 1));
    assert_eq!((one.rules[0].areas.as_slice(), one.rules[0].look.fill), (&[area("A1:A10")][..], Some(Colour::rgb(0xFFFF00))));
    assert!(matches!(&one.validations[0].allow, Allow::List(list) if list.iter().map(|one| &**one).eq(["yes", "no"])));
    assert_eq!((one.validations[0].areas.as_slice(), one.validations[0].strict), (&[area("E1:E4")][..], true));

    let chart = &one.charts[0];
    assert_eq!((one.charts.len(), chart.kind, chart.stack, chart.legend), (1, Kind::Columns, Stack::Stacked, Legend::Bottom));
    assert_eq!((chart.first, chart.last.at), (Corner { at: at("F2"), right: 304_800, down: 95_250 }, at("I13")));
    assert!(matches!((&chart.title, &chart.series[0].name), (Some(Title::Text(title)), Some(Title::Text(name))) if title == "Title" && name == "Sales"));
    assert_eq!((chart.series[0].values.text(book, Grammar::XLSX).as_str(), chart.series[0].colour), ("One!$A$2:$A$3", Some(Colour::rgb(0xFF0000))));
    assert_eq!((chart.up.least, chart.up.most, chart.up.grid, chart.across.hidden), (None, Some(50.0), true, true));

    let loss = |key| Loss { key, sheet: Some(SheetId(one.id().0)) };
    assert_eq!(read.losses, [loss("chart"), loss("link")]);
    // They are named again before the workbook goes into another file.
    let again = libxlsx::losses(book, libxlsx::Kind::Xlsx);
    assert_eq!(again, [loss("chart"), loss("link")]);
}

#[test]
fn others_are_refused() {
    let mut old = stream();
    old[4..6].copy_from_slice(&[0, 5]);
    assert_eq!(read(&container("Workbook", old)).unwrap_err(), Error::TooOld);
    assert_eq!(read(&container("Book", stream())).unwrap_err(), Error::TooOld);
    assert_eq!(read(&container("EncryptedPackage", stream())).unwrap_err(), Error::Encrypted);
    assert_eq!(read(b"PK\x03\x04").unwrap_err(), Error::NotAWorkbook);
    let mut locked = File(stream()[..20].to_vec());
    locked.add(0x2F, &[&[1; 6]]);
    assert_eq!(read(&container("Workbook", locked.0)).unwrap_err(), Error::Encrypted);
}

/// Changed bytes give a workbook or an error, never a panic.
#[test]
fn damaged_files() {
    let good = stream();
    std::thread::scope(|scope| {
        for mut seed in 0..8u32 {
            let good = &good;
            scope.spawn(move || {
                let mut random = |most: usize| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    (seed >> 8) as usize % most
                };
                for _ in 0..4000 {
                    let mut bytes = good.clone();
                    for _ in 0..=random(4) {
                        let at = random(bytes.len());
                        bytes[at] = [0, 1, 0x7F, 0xFF, random(256) as u8][random(5)];
                    }
                    if random(8) == 0 {
                        bytes.truncate(random(good.len()));
                    }
                    if let Ok(read) = read(&container("Workbook", bytes)) {
                        libxlsx::write(&read.book, libxlsx::Kind::Xlsx).ok();
                    }
                }
            });
        }
    });
}

/// One text with thousands of fonts in thousands of cells would fill the memory from a small file.
#[test]
fn a_small_file_cannot_fill_the_memory() {
    let mut file = File::default();
    file.add(0x809, &[&words(&[0x600, 5, 0, 0, 0, 0, 0, 0])]);
    file.add(0x85, &[&[0; 4], &[0, 0], &short("One")]);
    let runs: Vec<u8> = (0..1900).flat_map(|n| words(&[n, 0])).collect();
    file.add(0xFC, &[&1u32.to_le_bytes(), &1u32.to_le_bytes(), &words(&[1900]), &[8], &words(&[1900]), &[b'x'; 1900], &runs[..4000]]);
    file.add(0x3C, &[&runs[4000..]]);
    file.add(0x0A, &[]);
    let start = file.0.len() as u32;
    file.0[24..28].copy_from_slice(&start.to_le_bytes());
    file.add(0x809, &[&words(&[0x600, 0x10, 0, 0, 0, 0, 0, 0])]);
    for row in 0..20_000 {
        file.add(0xFD, &[&words(&[row, 0, 15, 0, 0])]);
    }
    file.add(0x0A, &[]);
    assert_eq!(read(&container("Workbook", file.0)).unwrap_err(), Error::TooLarge);
}
