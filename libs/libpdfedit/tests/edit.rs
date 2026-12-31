use libpdf::object::Value;
use libpdf::{font, Command, Document, Path, Segment, Substitutes, Writer};
use libpdfedit::{Editor, Kind, Problem, Shape, Style};

fn sample(pages: usize) -> Vec<u8> {
    let mut w = Writer::new();
    for i in 0..pages {
        let size = 100. + i as f64;
        w.begin_page([0., 0., size, 200.]);
        let path: Path = vec![Segment::Move([1., 1.]), Segment::Line([size, 1.]), Segment::Line([9., 9.]), Segment::Close];
        w.draw(&Command::Fill { path, even_odd: false });
    }
    w.finish("Probe")
}
fn open(data: Vec<u8>) -> Editor {
    let mut d = Document::open(data).unwrap();
    let load = |name: &str| font::load(std::fs::read(format!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/{}.ttf"), name)).unwrap());
    d.substitutes = Substitutes { sans: [load("inter-regular"), None, None, None], symbols: load("dejavu-sans"), ..Default::default() };
    Editor::new(d)
}
fn widths(e: &Editor) -> Vec<f64> {
    e.document().pages().iter().map(|p| p.media[2]).collect()
}
fn again(e: &Editor) -> Editor {
    open(e.save().unwrap())
}

#[test]
fn pages_move_turn_and_go() {
    let data = sample(5);
    let mut e = open(data.clone());
    e.move_pages(&[3, 4], 1);
    assert_eq!(widths(&e), [100., 103., 104., 101., 102.]);
    e.move_pages(&[0], 5);
    assert_eq!(widths(&e), [103., 104., 101., 102., 100.]);
    assert!(e.remove_pages(&[1, 2]) && !e.remove_pages(&[0, 1, 2]));
    e.turn_pages(&[0], -90);
    e.insert_page(1, 50., 60.);
    assert_eq!(widths(&again(&e)), [103., 50., 102., 100.]);
    assert_eq!((again(&e).document().pages()[0].rotation, again(&e).page_size(0)), (270, (200., 103.)));
    // The original stays in front, and nothing is left after going back.
    assert!(e.save().unwrap().starts_with(&data) && e.is_changed());
    let changed = e.save().unwrap();
    while e.undo() {}
    assert_eq!((e.save().unwrap() == data, e.is_changed(), widths(&e)), (true, false, vec![100., 101., 102., 103., 104.]));
    while e.redo() {}
    assert!(e.save().unwrap() == changed);
}

#[test]
fn files_join_and_part() {
    let mut e = open(sample(2));
    let mut other = open(sample(3));
    other.add_note(1, Shape::Text { area: [5., 5., 90., 40.], text: "Mitgenommen" }, &Style::default());
    assert_eq!(e.insert_file(1, other.save().unwrap()), Some(3));
    let e2 = again(&e);
    assert_eq!(widths(&e2), [100., 100., 101., 102., 101.]);
    assert_eq!(e2.notes(2)[0].text, "Mitgenommen");
    let part = open(e2.extract(&[2, 0]).unwrap());
    assert_eq!((widths(&part), part.notes(0).len()), (vec![101., 100.], 1));
    assert!(e.insert_file(0, b"kein PDF".to_vec()).is_none() && e.extract(&[]).is_none());
}

#[test]
fn notes_come_back_and_change() {
    let mut e = open(sample(1));
    let style = Style { colour: [1., 0., 0.5], fill: Some([0., 1., 0.]), width: 3., size: 11., opacity: 0.5 };
    let text = e.add_note(0, Shape::Text { area: [10., 100., 90., 130.], text: "Größe ✔" }, &style).unwrap();
    let line = e.add_note(0, Shape::Line { from: [10., 10.], to: [50., 20.], arrow: true }, &style).unwrap();
    e.add_note(0, Shape::Ink(vec![vec![[1., 1.], [5., 5.], [9., 1.]]]), &style);
    e.add_note(0, Shape::Mark { kind: Kind::Strike, lines: vec![[[1., 1.], [9., 1.], [9., 5.], [1., 5.]]], text: "x" }, &style);
    let e2 = again(&e);
    let kinds: Vec<Kind> = e2.notes(0).iter().map(|n| n.kind).collect();
    assert_eq!(kinds, [Kind::Text, Kind::Arrow, Kind::Ink, Kind::Strike]);
    let note = &e2.notes(0)[0];
    assert_eq!((note.text.as_str(), note.style.colour, note.style.fill, note.style.size), ("Größe ✔", style.colour, style.fill, 11.));
    // The text in the drawing can be read too.
    let look = e2.document().show_annotation(note.object);
    assert!(look.lacks.is_empty() && look.commands.iter().any(|c| matches!(c, Command::Fill { path, .. } if path.len() > 40)));
    // Moving takes the points along.
    let a = e.note(line).unwrap().area;
    e.place_note(line, [a[0] + 10., a[1] + 5., a[2] + 10., a[3] + 5.]);
    let moved = e.document().file().numbers(e.document().file().entry(e.object(line), "L"), 4);
    assert_eq!(moved, [20., 15., 60., 25.]);
    let before = e.note(text).unwrap().area;
    e.change_text(text, "Viel mehr Text, der in mehrere Zeilen umbrochen werden muss");
    let after = e.note(text).unwrap().area;
    assert!(after[1] < before[1] && after[3] == before[3]);
    e.remove_note(0, text);
    assert_eq!(again(&e).notes(0).len(), 3);
    e.undo();
    assert_eq!(e.note(text).unwrap().text, "Viel mehr Text, der in mehrere Zeilen umbrochen werden muss");
    assert_eq!((e.unknown_letter("Zażółć"), e.unknown_letter("a漢")), (None, Some('漢')));
}

#[test]
fn unknown_contents_and_tables_as_streams_stay() {
    // A file whose table is a stream and whose page lies in another one.
    let mut data = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R /Unknown << /Keep (me) >> >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n".to_vec();
    let inner = "3 0 << /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Own 7 >>";
    data.extend(format!("4 0 obj << /Type /ObjStm /N 1 /First 4 /Length {} >>\nstream\n{inner}\nendstream\nendobj\n", inner.len()).bytes());
    let start = data.len();
    data.extend(format!("5 0 obj << /Type /XRef /Size 6 /W [1 2 1] /Root 1 0 R /Length 0 >>\nstream\n\nendstream\nendobj\nstartxref\n{start}\n%%EOF").bytes());
    let mut e = open(data.clone());
    e.turn_pages(&[0], 90);
    let out = e.save().unwrap();
    let tail = String::from_utf8_lossy(&out[data.len()..]).into_owned();
    assert!(out.starts_with(&data) && tail.contains("/XRef") && tail.contains(&format!("/Prev {start}")) && !tail.contains("trailer"));
    let e = open(out);
    let page = e.object(e.document().pages()[0].object);
    assert_eq!((e.document().pages()[0].rotation, e.document().file().entry(page, "Own")), (90, &Value::Number(7.)));
    // Once more, and with a table that is damaged.
    let mut e2 = again(&e);
    e2.turn_pages(&[0], 90);
    assert_eq!(again(&e2).document().pages()[0].rotation, 180);
    let mut bad = open(data[..start].to_vec());
    bad.turn_pages(&[0], 90);
    let text = String::from_utf8_lossy(&bad.save().unwrap()).into_owned();
    assert!(text.contains("/Keep (me)") && text.contains("trailer") && !text.contains("/Prev"));
}

#[test]
fn locked_and_signed_files() {
    let mut data = sample(1);
    data.extend(b"\ntrailer << /Encrypt << /Filter /Standard >> >>");
    let mut e = open(data);
    e.turn_pages(&[0], 90);
    assert!(!e.can_change() && !e.is_changed() && e.save() == Err(Problem::Locked) && e.add_note(0, Shape::Note { at: [1., 1.], text: "" }, &Style::default()).is_none());
    let mut signed = sample(1);
    signed.extend(b"\n50 0 obj << /Type /Sig /ByteRange [0 1 2 3] /Contents <00> >> endobj");
    assert!(open(signed).document().is_signed() && !open(sample(1)).document().is_signed());
}

/// Whatever is damaged, a change is either refused or can be read again.
#[test]
fn damaged_files_can_be_changed_or_not() {
    let start = std::time::Instant::now();
    let mut e = open(sample(2));
    e.add_note(0, Shape::Box { kind: Kind::Square, area: [5., 5., 90., 40.] }, &Style::default());
    let data = e.save().unwrap();
    let mut seed = 11u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize
    };
    for round in 0..2500 {
        let mut bad = data.clone();
        if round % 2 == 0 {
            bad.truncate(next() % data.len());
        } else {
            for _ in 0..3 {
                let at = next() % bad.len();
                bad[at] = b"0123456789<>[]()/ R\xff"[next() % 20];
            }
        }
        let Some(d) = Document::open(bad) else { continue };
        if d.pages().len() > 50 {
            continue;
        }
        let mut e = Editor::new(d);
        e.turn_pages(&[0], 90);
        e.add_note(0, Shape::Line { from: [0., 0.], to: [9., 9.], arrow: true }, &Style::default());
        e.move_pages(&[1], 0);
        for n in e.notes(0) {
            e.place_note(n.object, [1., 1., 5., 5.]);
            e.remove_note(0, n.object);
        }
        if let Ok(out) = e.save() {
            assert_eq!(Document::open(out).unwrap().pages().len(), e.document().pages().len());
        }
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

#[test]
fn pages_without_an_object_are_left_alone() {
    let mut e = open(b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [<< /Type /Page /MediaBox [0 0 9 9] >>] /Count 1 >> endobj\ntrailer << /Root 1 0 R >>".to_vec());
    e.turn_pages(&[0], 90);
    e.insert_page(0, 9., 9.);
    assert!(!e.can_change() && !e.is_changed() && e.document().pages().len() == 1);
}
