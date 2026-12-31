// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Makes files of Pages for the tests.

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n not a real picture";
pub const BODY: u64 = 10;
pub const TABLE: u64 = 60;
pub const MODEL: u64 = 61;
pub const BOX_PLACE: u64 = 52;
pub const BOX_TEXT: u64 = 54;

fn varint(mut number: u64, out: &mut Vec<u8>) {
    while number > 127 {
        out.push(number as u8 | 128);
        number >>= 7;
    }
    out.push(number as u8);
}

/// A Protobuf message
#[derive(Clone, Default)]
pub struct Fields(pub Vec<u8>);

impl Fields {
    fn key(&mut self, id: u32, kind: u32) {
        varint(u64::from(id << 3 | kind), &mut self.0);
    }
    pub fn number(mut self, id: u32, number: u64) -> Self {
        self.key(id, 0);
        varint(number, &mut self.0);
        self
    }
    pub fn numbers(self, id: u32, all: &[u64]) -> Self {
        all.iter().fold(self, |fields, number| fields.number(id, *number))
    }
    pub fn float(mut self, id: u32, number: f32) -> Self {
        self.key(id, 5);
        self.0.extend(number.to_le_bytes());
        self
    }
    pub fn double(mut self, id: u32, number: f64) -> Self {
        self.key(id, 1);
        self.0.extend(number.to_le_bytes());
        self
    }
    pub fn floats(self, id: u32, all: &[f32]) -> Self {
        all.iter().fold(self, |fields, number| fields.float(id, *number))
    }
    pub fn bytes(mut self, id: u32, bytes: &[u8]) -> Self {
        self.key(id, 2);
        varint(bytes.len() as u64, &mut self.0);
        self.0.extend(bytes);
        self
    }
    pub fn text(self, id: u32, text: &str) -> Self {
        self.bytes(id, text.as_bytes())
    }
    pub fn sub(self, id: u32, fields: Fields) -> Self {
        self.bytes(id, &fields.0)
    }
    pub fn to(self, id: u32, object: u64) -> Self {
        self.sub(id, new().number(1, object))
    }
}

pub fn new() -> Fields {
    Fields::default()
}

/// From which letter on which object counts
pub fn attributes(entries: &[(u64, Option<u64>)]) -> Fields {
    entries.iter().fold(new(), |table, (at, object)| {
        let entry = new().number(1, *at);
        table.sub(1, if let Some(object) = object { entry.to(2, *object) } else { entry })
    })
}

fn pairs(entries: &[[u64; 3]]) -> Fields {
    entries.iter().fold(new(), |table, [at, a, b]| table.sub(1, new().number(1, *at).number(2, *a).number(3, *b)))
}

pub fn zip(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut writer = libzip::zip::ZipWriter::new();
    parts.iter().for_each(|(name, bytes)| writer.add(name, bytes, false));
    writer.finish()
}

#[derive(Clone, Default)]
pub struct Maker {
    pub objects: Vec<(u64, u32, Fields)>,
}

impl Maker {
    /// A later object takes the place of one with the same number.
    pub fn add(&mut self, id: u64, kind: u32, fields: Fields) {
        self.objects.retain(|(old, ..)| *old != id);
        self.objects.push((id, kind, fields));
    }

    pub fn change(&mut self, id: u64, change: impl Fn(Fields) -> Fields) {
        let object = self.objects.iter_mut().find(|(old, ..)| *old == id).unwrap();
        object.2 = change(object.2.clone());
    }

    /// The part with all objects, packed
    pub fn part(&self) -> Vec<u8> {
        let mut plain = Vec::new();
        for (id, kind, fields) in &self.objects {
            let info = new().number(1, u64::from(*kind)).number(3, fields.0.len() as u64);
            let head = new().number(1, *id).sub(2, info);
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
        packed
    }

    pub fn file(&self) -> Vec<u8> {
        zip(&[("Index/Document.iwa", self.part()), ("Data/bild-9.png", PNG.to_vec())])
    }
}

fn colour(red: f32, green: f32, blue: f32) -> Fields {
    new().number(1, 1).float(3, red).float(4, green).float(5, blue).float(6, 1.0)
}

/// The place in a text in units of UTF-16
fn at(text: &str, part: &str) -> u64 {
    text[..text.find(part).unwrap_or_else(|| panic!("{part}"))].encode_utf16().count() as u64
}

pub fn number_cell(is_old: bool, kind: u8, flags: u32, values: &[&[u8]]) -> Vec<u8> {
    let mut cell = if is_old { vec![4, kind, 0, 0] } else { vec![5, kind, 0, 0, 0, 0, 0, 0] };
    cell.extend(flags.to_le_bytes());
    if is_old {
        cell.extend([0; 4]);
    }
    values.iter().for_each(|value| cell.extend(*value));
    cell
}

pub fn row(is_old: bool, at: u64, cells: &[Option<Vec<u8>>]) -> Fields {
    let (mut bytes, mut places) = (Vec::new(), Vec::new());
    for cell in cells {
        let unit = if is_old { 1 } else { 4 };
        places.extend(cell.as_ref().map_or(u16::MAX, |_| (bytes.len() / unit) as u16).to_le_bytes());
        bytes.extend(cell.iter().flatten());
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    }
    let row = new().number(1, at).number(2, cells.len() as u64);
    if is_old {
        row.bytes(3, &bytes).bytes(4, &places)
    } else {
        row.bytes(3, &[]).bytes(4, &[]).number(5, 5).bytes(6, &bytes).bytes(7, &places).number(8, 1)
    }
}

fn add_table(maker: &mut Maker, is_old: bool) {
    let key = |n: u32| n.to_le_bytes();
    // -1234.5 with two places
    let mut decimal = [0; 16];
    decimal[..2].copy_from_slice(&12345u16.to_le_bytes());
    (decimal[14], decimal[15]) = (0x3E, 0xB0);
    let cells = if is_old {
        let none = [0u8; 4];
        [
            vec![Some(number_cell(true, 3, 0x12, &[&key(1), &key(1)])), None, None],
            vec![
                Some(number_cell(true, 2, 0x24, &[&key(1), &(-1234.5f64).to_le_bytes()])),
                Some(number_cell(true, 9, 0x1200, &[&key(1), &none])),
                Some(number_cell(true, 6, 0x20, &[&1f64.to_le_bytes()])),
            ],
            vec![Some(number_cell(true, 5, 0x44, &[&key(2), &0f64.to_le_bytes()]))],
        ]
    } else {
        [
            vec![Some(number_cell(false, 3, 0x28, &[&key(1), &key(1)])), None, None],
            vec![
                Some(number_cell(false, 2, 0x2201, &[&decimal, &key(1), &key(1)])),
                Some(number_cell(false, 9, 0x10, &[&key(1)])),
                Some(number_cell(false, 6, 2, &[&1f64.to_le_bytes()])),
            ],
            vec![Some(number_cell(false, 5, 0x8004, &[&0f64.to_le_bytes(), &key(2)]))],
        ]
    };
    let tile = cells.iter().enumerate().fold(new(), |tile, (n, cells)| tile.sub(5, row(is_old, n as u64, cells)));
    let range = |from: u64, to: u64| new().number(1, from).number(2, to);
    let area = |rows: (u64, u64), columns: (u64, u64)| {
        let node = new().number(1, 67).sub(40, new().sub(3, range(columns.0, columns.1)).sub(4, range(rows.0, rows.1)));
        new().number(1, 1).sub(2, new().sub(1, new().sub(1, node)))
    };
    let merges = new().sub(3, area((0, 0), (0, 1))).sub(3, area((1, 2), (2, 2)));
    let data = new()
        .sub(1, new().number(1, 1).to(2, 62))
        .to(2, 63)
        .sub(3, new().sub(1, new().number(1, 0).to(2, 64)).number(2, 256))
        .to(4, 65)
        .to(5, 66)
        .to(6, 67)
        .to(11, 68)
        .to(16, 80)
        .to(17, 69)
        .to(22, 68);
    let mut model = new().text(1, "id").to(3, 70).sub(4, data).number(6, 3).number(7, 3).text(8, "Tabelle").number(9, 1);
    model = model.double(16, 20.0).double(17, 60.0).to(18, 71).to(19, 72).to(24, 21).to(25, 21).sub(47, new().sub(2, merges)).to(49, 73);
    maker.add(TABLE, 6000, new().sub(1, new()).to(2, MODEL));
    maker.add(MODEL, 6001, model);
    maker.add(62, 6006, new().number(1, 1));
    maker.add(63, 6006, new().number(1, 1).sub(2, new().number(1, 0).float(2, 100.0).number(3, 0).number(4, 3)));
    maker.add(64, 6002, tile);
    let entry = |n: u64| new().number(1, n).number(2, 1);
    maker.add(65, 6005, new().number(1, 1).sub(3, entry(1).text(3, "Kopf\nzwei Zeilen")));
    maker.add(66, 6005, new().number(1, 4).sub(3, entry(1).to(4, 72)));
    maker.add(67, 6005, new().number(1, 3).sub(3, entry(1).sub(5, new().sub(1, new()))));
    let formats = new().number(1, 2).sub(3, entry(1).sub(6, new().number(1, 256).number(2, 2).number(5, 1)));
    maker.add(68, 6005, formats.sub(3, entry(2).sub(6, new().number(1, 261).text(14, "dd.MM.y"))));
    maker.add(69, 6005, new().number(1, 8).sub(3, entry(1).to(9, 74)));
    maker.add(70, 6003, new().sub(1, new()).sub(11, new().sub(60, stroke(1.0))));
    maker.add(71, 6004, new().sub(1, new()).sub(11, new().number(8, 1)));
    maker.add(72, 6004, new().sub(1, new().to(3, 71)).sub(11, new().sub(1, new().sub(1, colour(0.5, 0.5, 0.5)))));
    maker.add(73, 6305, new().number(1, 1).to(4, 76));
    maker.add(74, 6218, new().to(1, 75));
    maker.add(75, 2001, new().number(1, 5).text(3, "reich"));
    maker.add(76, 6306, new().number(1, 1).sub(2, new().number(1, 1).number(2, 1).sub(3, stroke(2.0))));
}

fn stroke(width: f32) -> Fields {
    new().sub(1, colour(0.0, 0.0, 0.0)).float(2, width).sub(6, new().number(1, 1))
}

pub fn sample() -> Maker {
    sample_with(false)
}

/// With tables as they were stored until 2016
pub fn sample_with(is_old: bool) -> Maker {
    let mut maker = Maker::default();
    let text = "Ü😀berschrift\nganz schräg und Link\nPunkt\nTiefer\u{5}Neue Seite wegbleibt\nText\u{E} hier Ende\n\
                Bild \u{FFFC}\u{FFFC}nach dem Kasten\u{4}Zweiter\n\u{FFFC}";
    let at = |part: &str| at(text, part);
    let after = |part: &str| at(part) + part.encode_utf16().count() as u64;
    let picture = at("Bild ") + 5;
    let table = text.encode_utf16().count() as u64 - 1;
    let body = new()
        .number(1, 0)
        .text(3, text)
        .sub(5, attributes(&[(0, Some(20)), (at("ganz"), Some(22)), (at("Punkt"), Some(21)), (at("Text"), None)]))
        .sub(6, pairs(&[[0, 0, 0], [at("Tiefer"), 1, 0], [at("Neue"), 0, 0]]))
        .sub(7, attributes(&[(0, Some(30)), (at("Punkt"), Some(31)), (at("Neue"), Some(30))]))
        .sub(8, attributes(&[(0, None), (at("schräg"), Some(23)), (after("schräg"), None)]))
        .sub(9, attributes(&[(picture, Some(50)), (picture + 1, Some(BOX_PLACE)), (table, Some(58))]))
        .sub(11, attributes(&[(at("Link"), Some(40)), (after("Link"), None)]))
        .sub(12, attributes(&[(0, None), (at("Zweiter"), Some(24))]))
        .sub(14, pairs(&[[0, 0, 0], [at("Punkt"), 4, 0], [at("Tiefer"), 0, 0]]))
        .sub(16, attributes(&[(at("\u{E}"), Some(41))]))
        .sub(17, attributes(&[(0, Some(12)), (at("Zweiter"), Some(13))]))
        .sub(22, attributes(&[(at("wegbleibt"), Some(43)), (at("bleibt"), None)]))
        .sub(23, attributes(&[(at("hier"), Some(44)), (after("hier"), None)]));
    let locale = new().text(32, ",").text(33, ".");
    let root = new()
        .to(2, 11)
        .to(3, 80)
        .to(4, BODY)
        .sub(15, new().sub(1, new().sub(17, locale)))
        .float(30, 400.0)
        .float(31, 600.0)
        .float(32, 50.0)
        .float(33, 50.0);
    maker.add(1, 10000, root);
    maker.add(BODY, 2001, body);
    maker.add(11, 401, new().to(1, 20).to(1, 21).to(1, 22));
    maker.add(12, 10011, new().number(17, 1).to(25, 14));
    maker.add(13, 10011, new().number(21, 1).number(22, 7).to(25, 14));
    maker.add(14, 10143, new().to(1, 15).to(1, 16).to(1, 17));
    maker.add(15, 2001, new().number(1, 1).text(3, "links"));
    maker.add(16, 2001, new().number(1, 1));
    maker.add(17, 2001, new().number(1, 1).text(3, "rechts \u{FFFC}").sub(9, attributes(&[(7, Some(18))])));
    maker.add(18, 2043, new().sub(1, new().text(1, "1").number(2, 0)));

    let name = |name: &str, key: &str| new().text(1, name).text(2, key);
    let heading = new().number(1, 1).float(3, 24.0).text(5, "HelveticaNeue-Bold").sub(7, colour(1.0, 0.0, 0.0));
    maker.add(20, 2022, new().sub(1, name("Überschrift", "text-3-paragraphstyle-Heading 1")).sub(11, heading).sub(12, new().number(27, 1)));
    let para = new().number(1, 4).float(4, 36.0).float(7, 0.0).float(11, 0.0).float(20, 0.0).float(21, 0.0).number(27, u64::MAX);
    let letters = new().number(1, 0).float(3, 12.0).text(5, "HelveticaNeue");
    maker.add(21, 2022, new().sub(1, name("Text", "text-9-paragraphstyle-Body 1")).sub(11, letters).sub(12, para));
    let own = new().number(1, 2).float(11, 20.0).float(21, 12.0);
    maker.add(22, 2022, new().sub(1, new().to(3, 21).number(4, 1)).sub(12, own));
    maker.add(23, 2021, new().sub(1, new()).sub(11, new().number(2, 1)));
    maker.add(24, 2024, new().sub(1, new()).sub(11, new().sub(7, new().sub(1, new().number(1, 2).float(2, 10.0)))));

    let list = |kinds: &[u64]| new().sub(1, new()).numbers(11, kinds);
    maker.add(30, 2023, list(&[0; 9]));
    let gaps: Vec<f32> = vec![1.5; 9];
    let indents: Vec<f32> = (0..9).map(|n| n as f32 * 18.0).collect();
    maker.add(31, 2023, list(&[3; 9]).floats(12, &gaps).floats(13, &indents).numbers(15, &[0, 13, 0, 0, 0, 0, 0, 0, 0]));

    maker.add(40, 2032, new().sub(1, new()).text(2, "https://example.org/"));
    maker.add(41, 2008, new().sub(1, new().number(2, 2)).to(2, 42));
    maker.add(42, 2001, new().number(1, 2).text(3, "\u{FFFC} Die Fußnote").sub(9, attributes(&[(0, Some(47))])));
    maker.add(43, 2060, new().number(1, 2));
    maker.add(44, 2013, new().to(1, 45));
    maker.add(45, 3056, new().text(1, "Wirklich?").to(3, 46));
    maker.add(46, 212, new().text(1, "Kim"));
    maker.add(47, 2004, new().number(2, 2));

    let frame = |x: f32, y: f32, w: f32, h: f32| {
        let pair = |a, b| new().float(1, a).float(2, b);
        new().sub(1, pair(x, y)).sub(2, pair(w, h))
    };
    let around = new().number(1, 4).float(4, 12.0);
    let place = |id: u64| new().to(1, id).number(2, 0).float(3, 5.0).number(4, 1).float(5, 30.0);
    maker.add(50, 2003, place(51));
    let picture = new().sub(1, frame(50.0, 30.0, 100.0, 40.0)).sub(3, around.clone()).text(8, "Ein Bild");
    maker.add(51, 3005, new().sub(1, picture).to(5, 55).to(11, 9));
    maker.add(55, 3006, new().sub(1, new().sub(1, frame(50.0, 0.0, 50.0, 40.0))));
    maker.add(BOX_PLACE, 2003, place(53));
    maker.add(53, 2011, new().sub(1, new().sub(1, new())).to(4, BOX_TEXT));
    maker.add(BOX_TEXT, 2001, new().number(1, 3).text(3, "Im Kasten"));
    maker.add(58, 2003, new().to(1, TABLE));
    add_table(&mut maker, is_old);

    maker.add(80, 10010, new().sub(1, new().number(1, 0).sub(4, new().to(1, 81))));
    maker.add(81, 3008, new().sub(1, new()).to(2, 82).to(2, 83));
    maker.add(82, 2011, new().sub(1, new().sub(1, new())).to(4, 84));
    maker.add(83, 3004, new().sub(1, new()));
    maker.add(84, 2001, new().number(1, 3).text(3, "Auf der Seite"));
    maker.add(90, 11006, new().number(1, 99).sub(4, new().number(1, 9).text(3, "bild.png").text(4, "bild-9.png")));
    maker
}
