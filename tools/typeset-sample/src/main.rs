//! Lays out a document that shows everything, for a look at the pages:
//! `cargo run --release -- FONTS OUT.pdf OUT.ppm`
extern crate libfont;

use libdocument::length::{points, CENTIMETRE};
use libdocument::*;
use libtypeset::*;
use std::rc::Rc;

/// The fonts of the image, from a folder of the repository.
pub fn system(folder: &str) -> System {
    libfont_client::init();
    let load = |name: &str| libfont_client::load_data(&std::fs::read(format!("{folder}/{name}.ttf")).expect(name)).expect(name);
    System {
        regular: load("inter-regular"),
        bold: load("inter-bold"),
        italic: load("inter-italic"),
        mono: load("jetbrains-mono"),
        symbols: load("dejavu-sans"),
        serif: load("eb-garamond"),
        // From the build; the number of the system's font finds it there.
        east: System::default().east,
    }
}

const TEXT: &str = "Die Seiten eines Dokuments sehen im Fenster, auf dem Drucker und in einer PDF-Datei gleich aus, denn alle zeichnen \
    dieselbe Liste. Größe, Übergänge und Straßen: Umlaute gehören dazu. Ein Absatz bricht dort um, wo das nächste Wort nicht mehr passt. ";

fn sample() -> Document {
    let mut d = Document::new();
    let style = |d: &Document, key: &str| d.styles.by_key(key, StyleKind::Paragraph).unwrap();
    let own = |letters: Letters| Span { own: Rc::new(letters), ..Default::default() };
    let mut body = vec![
        Paragraph::styled("Ein Dokument mit Seiten", style(&d, "Title")),
        Paragraph::styled("Was der Umbruch heute kann", style(&d, "Subtitle")),
        Paragraph::styled("Text und Zeichen", style(&d, "Heading1")),
    ];
    let mut p = Paragraph::new("Buchstaben sind ");
    for (text, letters) in [
        ("fett", Letters { bold: Some(true), ..Default::default() }),
        ("kursiv", Letters { italic: Some(true), ..Default::default() }),
        ("unterstrichen", Letters { underline: Some(Underline::Single), ..Default::default() }),
        ("gestrichen", Letters { strike: Some(true), ..Default::default() }),
        ("farbig", Letters { colour: Some(Colour::Rgb(0xB91C1C)), ..Default::default() }),
        ("markiert", Letters { ground: Some(Colour::Rgb(0xFEF08A)), ..Default::default() }),
        ("Kapitälchen", Letters { small_caps: Some(true), ..Default::default() }),
        ("in Garamond kursiv", Letters { font: Some("Garamond".into()), italic: Some(true), size: Some(26), ..Default::default() }),
        ("oder feste Breite", Letters { font: Some("Courier New".into()), ..Default::default() }),
    ] {
        p.push(text, own(letters));
        p.push(", ", Span::default());
    }
    p.push("auch H", Span::default());
    p.push("2", own(Letters { shift: Some(Shift::Sub), ..Default::default() }));
    p.push("O. Fußnoten stehen unten", Span::default());
    p.push_object(Object::Note { kind: NoteKind::Foot, story: 2 }, Span::default());
    p.push(". Emoji 😀 🚀 ✅ 👍🏽, als Text ❤ und farbig ❤\u{fe0f}, ", Span::default());
    p.push("kursiv 🎉", own(Letters { italic: Some(true), font: Some("Garamond".into()), ..Default::default() }));
    p.push(", 中文 日本語 한국어.", Span::default());
    body.push(p);
    let mut p = Paragraph::new(&TEXT.repeat(2));
    p.own.align = Some(Align::Justify);
    body.push(p);
    body.push(Paragraph::styled("Listen und Tabulatoren", style(&d, "Heading1")));
    let (bullets, numbers) = (d.lists.add(ListShape::bullets()), d.lists.add(ListShape::numbers()));
    for (list, level, text) in [(bullets, 0, "Ein Punkt"), (bullets, 1, "Eine Ebene tiefer"), (numbers, 0, "Erstens"), (numbers, 0, "Zweitens, mit so viel Text, dass die zweite Zeile unter der ersten beginnt und nicht unter der Nummer"), (numbers, 1, "Unterpunkt")] {
        let mut p = Paragraph::new(text);
        p.own = Para { item: Some(Some(Item { list, level })), after: Some(points(2)), ..Default::default() };
        body.push(p);
    }
    let mut p = Paragraph::new("Kapitel 1\t12");
    p.own.tabs = Some(vec![Tab { at: 16 * CENTIMETRE, kind: TabKind::Right, leader: Some('.') }]);
    p.own.before = Some(points(10));
    body.push(p);
    let mut p = Paragraph::new("Ein Kasten mit Rahmen und Grund.");
    let line = Border { width: points(1), colour: Colour::Rgb(0x2563EB), gap: points(6) };
    p.own = Para { borders: Some(Borders { top: line, left: line, bottom: line, right: line }), ground: Some(Colour::Rgb(0xEFF6FF)), before: Some(points(12)), after: Some(points(16)), ..Default::default() };
    body.push(p);
    body.push(Paragraph::styled("Bilder mit Umfluss", style(&d, "Heading1")));
    d.media.push(Media { kind: "test".into(), data: Rc::new(vec![]) });
    let mut p = Paragraph::default();
    let gap = points(9);
    let float = Float { across: (model::From::Text, Spot::End), down: (model::From::Text, Spot::At(0)), wrap: Wrap::Around, gaps: [gap; 4] };
    let picture = Picture { width: 5 * CENTIMETRE, height: 4 * CENTIMETRE, float: Some(float), ..Default::default() };
    p.push_object(Object::Picture(Rc::new(picture)), Span::default());
    p.push(&TEXT.repeat(4), Span::default());
    body.push(p);
    body.push(Paragraph::styled("Eine Tabelle", style(&d, "Heading1")));
    d.body = body.into_iter().map(|p| Block::Paragraph(Rc::new(p))).collect();
    let mut table = Table::new(22, 3, 16 * CENTIMETRE);
    table.rows[0].header = true;
    for (r, row) in table.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            let mut p = Paragraph::new(&if r == 0 { ["Monat", "Betrag", "Bemerkung"][c].into() } else { format!("Zeile {r}, Spalte {}", c + 1) });
            p.own.after = Some(0);
            if r == 0 {
                p.format(0..99, |s| s.own = Rc::new(Letters { bold: Some(true), ..Default::default() }));
                cell.ground = Colour::Rgb(0xE5E7EB);
            }
            cell.blocks = vec![Block::Paragraph(Rc::new(p))];
        }
    }
    table.rows[2].cells[0].merge = Merge::Below;
    table.rows[3].cells[0].merge = Merge::Above;
    table.rows[4].cells.pop();
    table.rows[4].cells[1].span = 2;
    d.body.push(Block::Table(Rc::new(table)));
    let mut page = Paragraph::styled("anyPage\tSeite ", style(&d, "Footer"));
    page.own.tabs = Some(vec![Tab { at: 16 * CENTIMETRE, kind: TabKind::Right, leader: None }]);
    for (kind, text) in [(FieldKind::PageNumber, " von "), (FieldKind::PageCount, "")] {
        page.push_object(Object::Field(Field { kind, shown: String::new() }), Span::default());
        page.push(text, Span::default());
    }
    let story = |p| Story { blocks: vec![Block::Paragraph(Rc::new(p))], ..Default::default() };
    let header = Paragraph::styled("Beispiel", style(&d, "Header"));
    d.stories = vec![story(header), story(page), story(Paragraph::styled("1  Die Fußnote gehört auf dieselbe Seite wie ihr Zeichen.", style(&d, "Footer")))];
    let section = Rc::make_mut(&mut d.section);
    (section.headers.usual, section.footers.usual) = (Some(0), Some(1));
    d
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let mut fonts = Fonts::with(system(&arguments[1]));
    let document = sample();
    let start = std::time::Instant::now();
    let layout = layout::Layout::new(&document, &mut fonts);
    println!("{} pages in {:?}", layout.pages.len(), start.elapsed());
    let mut pictures = Pictures::new(|_| {
        let pixels = (0..200 * 160).map(|n| 0xFF00_0000 | (n % 200) << 16 | (n / 200) << 8 | 0x80).collect();
        Some(Bitmap { width: 200, height: 160, pixels })
    });
    let file = pdf("Beispiel", &document, &layout, 0..layout.pages.len(), &fonts, &mut pictures).unwrap();
    std::fs::write(&arguments[2], file).unwrap();
    // All pages beside each other, at 96 dots per inch.
    let (w, h) = (794, 1123);
    let (width, height) = (layout.pages.len() * (w + 20), h);
    let mut pixels = vec![0xFF9C_A3AFu32; width * height];
    for (n, page) in layout.pages.iter().enumerate() {
        let x = n * (w + 20);
        for row in pixels.chunks_exact_mut(width) {
            row[x..x + w].fill(0xFFFF_FFFF);
        }
        let mut screen = Screen { pixels: &mut pixels, width, height, x: x as i32, y: 0, density: 9600, document: &document, pictures: &mut pictures };
        screen.page(page);
    }
    let mut out = format!("P6 {width} {height} 255\n").into_bytes();
    out.extend(pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    std::fs::write(&arguments[3], out).unwrap();
}
