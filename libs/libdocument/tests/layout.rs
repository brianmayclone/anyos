//! Pages of small documents.
use libdocument::layout::*;
use libdocument::length::{points, CENTIMETRE, POINT};
use libdocument::{Item, *};
use std::rc::Rc;

mod common;
use common::Even;

/// 10 points per line and 5 per letter, `lines` lines and `letters` letters on a page.
fn document(letters: i32, lines: i32, paragraphs: &[&str]) -> Document {
    let mut d = Document::default();
    d.styles.letters.size = Some(20);
    let mut page = PageSetup::default();
    page.width = page.left + page.right + points(letters * 5);
    page.height = page.top + page.bottom + points(lines * 10);
    d.section = Rc::new(Section { page, ..Default::default() });
    d.body = paragraphs.iter().map(|p| Block::text(p)).collect();
    d
}

fn shown(d: &Document) -> Vec<Vec<String>> {
    let layout = Layout::new(d, &mut Even);
    let text = |line: &Line| line.pieces.iter().map(|p| match &p.content {
        Content::Letters { text, .. } => text.to_string(),
        other => format!("{other:?}"),
    }).collect::<String>();
    layout.pages.iter().map(|p| p.lines().map(|(_, l, ..)| text(l).trim_end().to_string()).collect()).collect()
}

fn edit(d: &mut Document, n: usize, change: impl Fn(&mut Paragraph)) {
    if let Block::Paragraph(p) = &mut d.body[n] {
        change(Rc::make_mut(p));
    }
}

#[test]
fn words_wrap_and_pages_fill() {
    let d = document(10, 3, &["eins zwei drei", "abcdefghijklmno", "", "ende"]);
    assert_eq!(shown(&d), [vec!["eins zwei", "drei"], vec!["abcdefghij", "klmno", ""], vec!["ende"]]);
}

#[test]
fn no_single_lines() {
    let d = document(4, 4, &["a", "b", "eins zwei drei vier"]);
    assert_eq!(shown(&d), [vec!["a", "b", "eins", "zwei"], vec!["drei", "vier"]]);
    let d = document(4, 4, &["a", "b", "c", "eins zwei drei vier"]);
    assert_eq!(shown(&d)[1].len(), 4);
    let d = document(4, 4, &["a", "eins zwei drei vier"]);
    assert_eq!(shown(&d), [vec!["a", "eins", "zwei"], vec!["drei", "vier"]].map(|v| v), "three lines and one left");
}

#[test]
fn headings_stay_with_their_text() {
    let mut d = document(10, 3, &["a", "b", "Titel", "Text"]);
    edit(&mut d, 2, |p| p.own.keep_next = Some(true));
    assert_eq!(shown(&d), [vec!["a", "b"], vec!["Titel", "Text"]]);
}

#[test]
fn page_breaks() {
    let mut p = Paragraph::new("vor");
    p.push_object(Object::PageBreak, Span::default());
    p.push("nach", Span::default());
    let mut d = document(10, 5, &["", "x"]);
    d.body[0] = Block::Paragraph(Rc::new(p.clone()));
    assert_eq!(shown(&d), [vec!["vor"], vec!["nach", "x"]]);
    p.remove(p.text().len() - 4..p.text().len());
    d.body[0] = Block::Paragraph(Rc::new(p));
    assert_eq!(shown(&d), [vec!["vor"], vec!["x"]]);
}

#[test]
fn headers_know_the_pages() {
    let mut d = document(10, 2, &["a", "b", "c", "d", "e"]);
    let mut p = Paragraph::new("S. ");
    for kind in [FieldKind::PageNumber, FieldKind::PageCount] {
        p.push_object(Object::Field(Field { kind, shown: "?".into() }), Span::default());
        p.push("/", Span::default());
    }
    d.stories.push(Story { blocks: vec![Block::Paragraph(Rc::new(p))], ..Default::default() });
    Rc::make_mut(&mut d.section).headers.usual = Some(0);
    let pages = shown(&d);
    assert_eq!(pages.iter().map(|p| p.last().unwrap().as_str()).collect::<Vec<_>>(), ["S. 1/3/", "S. 2/3/", "S. 3/3/"]);
}

#[test]
fn text_flows_around_a_picture() {
    let mut d = document(40, 20, &[&"wort ".repeat(40)]);
    let float = Float { across: (model::From::Text, Spot::Start), down: (model::From::Text, Spot::At(0)), wrap: Wrap::Around, gaps: [0; 4] };
    edit(&mut d, 0, |p| {
        let picture = Picture { width: points(100), height: points(35), float: Some(float), ..Default::default() };
        let mut part = Paragraph::default();
        part.push_object(Object::Picture(Rc::new(picture)), Span::default());
        p.replace(0..0, &part);
    });
    let layout = Layout::new(&d, &mut Even);
    let places: Vec<i64> = layout.pages[0].lines().map(|(_, l, ..)| l.pieces[0].x / POINT).collect();
    assert_eq!(places[..5], [100, 100, 100, 100, 0]);
}

#[test]
fn tables_repeat_their_titles() {
    let mut d = document(40, 5, &["a"]);
    let mut table = Table::new(8, 2, points(200));
    table.format.padding = [0; 4];
    table.rows[0].header = true;
    for (n, row) in table.rows.iter_mut().enumerate() {
        row.cells[0].blocks = vec![Block::text(&format!("z{n}"))];
    }
    d.body.push(Block::Table(Rc::new(table)));
    let first = |p: &Vec<String>| p.iter().filter(|t| t.starts_with('z')).cloned().collect::<Vec<_>>();
    let pages = shown(&d);
    assert_eq!(pages.iter().map(first).collect::<Vec<_>>(), [vec!["z0", "z1", "z2", "z3"], vec!["z0", "z4", "z5", "z6", "z7"]]);
}

#[test]
fn a_long_cell_goes_on() {
    let mut d = document(40, 5, &["a"]);
    let mut table = Table::new(1, 2, points(100));
    table.format.padding = [0; 4];
    table.rows[0].cells[0].blocks = (0..9).map(|n| Block::text(&format!("z{n}"))).collect();
    d.body.push(Block::Table(Rc::new(table)));
    d.body.push(Block::text("ende"));
    let pages = shown(&d);
    assert_eq!(pages[0], ["a", "z0", "z1", "z2", "z3", ""]);
    assert_eq!(pages[1], ["z4", "z5", "z6", "z7", "z8"]);
    assert_eq!(pages[2], ["ende"]);
}

#[test]
fn footnotes_stand_at_the_bottom() {
    let mut d = document(20, 6, &["a", "b", "c", "d", "e", "f"]);
    d.stories.push(Story { blocks: vec![Block::text("note")], ..Default::default() });
    edit(&mut d, 1, |p| p.push_object(Object::Note { kind: NoteKind::Foot, story: 0 }, Span::default()));
    let layout = Layout::new(&d, &mut Even);
    let page = &layout.pages[0];
    let note = page.lines().find(|(a, ..)| a.story == 1).unwrap();
    assert_eq!(note.3 + note.1.height, page.text.bottom());
    assert_eq!(page.lines().count(), 5, "four lines and the note");
    let letters = |s: &str| note.1.pieces.iter().filter(|p| format!("{p:?}").contains(&format!("{s:?}"))).count();
    assert_eq!((letters("1"), letters("note")), (1, 1), "{:?}", note.1);
    assert_eq!(shown(&d)[0][1], "b1");
}

#[test]
fn columns_and_sections() {
    let mut d = document(20, 3, &["a", "b", "c", "d", "e"]);
    let columns = Columns { count: 2, gap: points(10), line: false };
    let two = Section { columns, ..(*d.section).clone() };
    edit(&mut d, 3, |p| p.section = Some(Rc::new(two.clone())));
    let layout = Layout::new(&d, &mut Even);
    assert_eq!(layout.pages.len(), 2);
    let xs: Vec<i64> = layout.pages[0].lines().map(|(_, _, x, _)| (x - d.section.page.left) / POINT).collect();
    assert_eq!(xs, [0, 0, 0, 55]);
}

#[test]
fn places_lead_back_and_forth() {
    let d = document(10, 3, &["eins zwei drei", "Grüße"]);
    let layout = Layout::new(&d, &mut Even);
    for (block, text) in [(0, "eins zwei drei"), (1, "Grüße")] {
        for (at, _) in text.char_indices() {
            let address = Address::body(block);
            let caret = layout.caret(&address, at, 0).unwrap();
            assert_eq!(layout.hit(caret.page, caret.x, caret.y + 1, false), Some((address, at)));
        }
    }
    let areas = layout.areas(&Address::body(0), 5, 14, 0);
    assert_eq!(areas.iter().map(|a| (a.x - d.section.page.left, a.w)).collect::<Vec<_>>(), [(points(25), points(25)), (0, points(20))]);
}

#[test]
fn tabs_and_lists() {
    let mut d = document(60, 9, &["a\tb", "x", "y"]);
    edit(&mut d, 0, |p| p.own.tabs = Some(vec![Tab { at: points(100), kind: TabKind::Right, leader: Some('.') }]));
    let list = d.lists.add(ListShape::numbers());
    for n in [1, 2] {
        edit(&mut d, n, |p| p.own.item = Some(Some(Item { list, level: 0 })));
    }
    let layout = Layout::new(&d, &mut Even);
    let lines: Vec<_> = layout.pages[0].lines().collect();
    let last = |n: usize| lines[n].1.pieces.last().unwrap();
    assert_eq!(last(0).x + last(0).width, points(100));
    assert_eq!((last(1).x, last(2).x), (points(36), points(36)));
    assert!(shown(&d)[0][2].starts_with("2."));
}

/// Nothing that a file says makes the layout fail or go on without an end.
#[test]
fn wild_values() {
    let mut seed = 7u64;
    let mut dice = |below: i64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as i64 % below.max(1)) as i32
    };
    for _ in 0..400 {
        let mut length = || [0, 1, -1, points(3), CENTIMETRE, length::LARGEST, -length::LARGEST][dice(7) as usize];
        let mut d = document(20, 8, &["eins zwei\tdrei", "", "a b c d e f g h i j k l m n o p"]);
        let mut section = (*d.section).clone();
        section.page = PageSetup {
            width: length(), height: length(), top: length(), bottom: length(), left: length(), right: length(),
            gutter: length(), header: length(), footer: length(), ..Default::default()
        };
        section.columns = Columns { count: (length() & 15) as u8, gap: length(), line: true };
        section.headers.usual = Some(0);
        d.stories.push(Story { blocks: d.body.clone(), ..Default::default() });
        d.section = Rc::new(section);
        for n in 0..3 {
            let own = Para {
                left: Some(length()), right: Some(length()), first: Some(length()), before: Some(length()), after: Some(length()),
                line: Some([LineHeight::Exactly(length()), LineHeight::AtLeast(length()), LineHeight::Factor(length() as i32)][n]),
                keep_next: Some(length() > 0), keep_lines: Some(length() > 0),
                tabs: Some(vec![Tab { at: length(), kind: TabKind::Decimal, leader: Some('.') }]),
                ..Default::default()
            };
            let float = Float { across: (model::From::Text, Spot::At(length())), down: (model::From::Text, Spot::At(length())), wrap: Wrap::Around, gaps: [length(), length(), 0, 0] };
            let picture = Picture { width: length(), height: length(), float: (n == 1).then_some(float), ..Default::default() };
            edit(&mut d, n, |p| {
                p.own = own.clone();
                p.push_object(Object::Picture(Rc::new(picture.clone())), Span::default());
            });
        }
        let mut table = Table::new(3, 3, length());
        table.grid = vec![length(), length()];
        table.format.padding = [length(), length(), length(), length()];
        table.rows[1].height = length();
        table.rows[0].cells[1].merge = Merge::Below;
        table.rows[1].cells[1].merge = Merge::Above;
        table.rows[2].cells[0].span = 200;
        d.body.insert(1, Block::Table(Rc::new(table)));
        let layout = Layout::new(&d, &mut Even);
        assert!(!layout.pages.is_empty());
    }
}

#[test]
fn one_paragraph_cannot_take_forever() {
    let mut p = Paragraph::default();
    for _ in 0..60_000 {
        p.push("a", Span::default());
        p.push_object(Object::PageBreak, Span::default());
    }
    let mut d = Document::new();
    d.body = vec![Block::Paragraph(Rc::new(p))];
    assert!(Layout::new(&d, &mut Even).pages.len() <= layout::MOST_PAGES + 2);
    d.body = vec![Block::text(&"Wort ".repeat(400_000))];
    let start = std::time::Instant::now();
    Layout::new(&d, &mut Even);
    println!("2 MB in one line: {:?}", start.elapsed());
}
