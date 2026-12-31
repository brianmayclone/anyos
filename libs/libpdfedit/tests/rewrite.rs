use libpdf::{font, Document, Substitutes};
use libpdfedit::{words, Editor};

fn open(data: Vec<u8>) -> Editor {
    let mut d = Document::open(data).unwrap();
    let load = |name: &str| font::load(std::fs::read(format!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/{}.ttf"), name)).unwrap());
    d.substitutes = Substitutes { sans: [load("inter-regular"), None, None, None], symbols: load("dejavu-sans"), ..Default::default() };
    Editor::new(d)
}
fn page(code: &str) -> Editor {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >> >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Contents 4 0 R >>".into(),
        format!("<< /Length {} >>\nstream\n{code}\nendstream", code.len()),
    ];
    let mut data = b"%PDF-1.7\n".to_vec();
    for (n, o) in objects.iter().enumerate() {
        data.extend(format!("{} 0 obj\n{o}\nendobj\n", n + 1).bytes());
    }
    data.extend(b"trailer << /Root 1 0 R >>");
    open(data)
}
fn all(e: &Editor) -> String {
    let d = e.document().show(0);
    words::text(&d.letters, 0..d.letters.len())
}
fn start(e: &Editor, word: &str) -> [f64; 2] {
    let d = e.document().show(0);
    d.letters[words::find(&d.letters, word)[0].start].at
}
fn change(e: &mut Editor, word: &str, new: &str, other: bool) -> bool {
    let d = e.document().show(0);
    let line = e.line_at(&d, words::find(&d.letters, word)[0].start).unwrap();
    let text = line.text.replace(word, new);
    e.rewrite(0, &d, &line, &text, other)
}

#[test]
fn what_follows_moves_and_the_rest_stays() {
    let mut e = page("BT /F1 12 Tf 14 TL 2 Tw 20 150 Td (One ) Tj [-100 (short) -300 (word)] TJ ( and more) Tj (Next) ' 1 0.5 (Last line) \" 0 -14 Td (End) Tj ET");
    let (more, last, end) = (start(&e, "more"), start(&e, "Last"), start(&e, "End"));
    assert!(change(&mut e, "short", "considerably longer", false));
    assert_eq!(all(&e), "One considerably longer word and more\nNext\nLast line\nEnd");
    let moved = start(&e, "more");
    assert!(moved[0] > more[0] + 40. && moved[1] == more[1]);
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
    assert!(near(start(&e, "Last"), last) && near(start(&e, "End"), end));
    assert!(change(&mut e, "Last line", "Ende", false) && change(&mut e, " and more", "", false));
    let e = open(e.save().unwrap());
    assert_eq!(all(&e), "One considerably longer word\nNext\nEnde\nEnd");
}

#[test]
fn distance_of_a_short_command_is_not_taken_over() {
    let mut e = page("BT /F1 12 Tf 9 Tc 20 150 Td (x) Tj 0 Tc 15 0 Td (word after it) Tj ET");
    assert!(change(&mut e, "xword", "a word", false));
    let d = e.document().show(0);
    assert!(d.letters[2].along[0] < 9. && all(&e) == "a word after it");
}

#[test]
fn another_font_only_if_wanted() {
    let mut e = page("BT /F1 12 Tf 20 150 Td (Stadt) Tj ( am Fluss) Tj 0 -20 Td (End) Tj ET");
    let d = e.document().show(0);
    let line = e.line_at(&d, 0).unwrap();
    assert_eq!((line.text.as_str(), line.size), ("Stadt am Fluss", 12.));
    assert_eq!(e.lacking(0, &d, &line, "Łódź am Fluss"), Some('Ł'));
    assert_eq!(e.lacking(0, &d, &line, "Köln am Fluss"), None);
    assert!(!e.rewrite(0, &d, &line, "Łódź am Fluss", false) && !e.can_undo());
    assert!(e.rewrite(0, &d, &line, "Łódź am Fluss", true));
    assert_eq!(all(&open(e.save().unwrap())), "Łódź am Fluss\nEnd");
    e.undo();
    assert!(!e.is_changed() && all(&e) == "Stadt am Fluss\nEnd");
}

#[test]
fn hidden_text_and_forms_are_left_alone() {
    let e = page("BT /F1 12 Tf 3 Tr 20 150 Td (Scan) Tj ET");
    let d = e.document().show(0);
    assert!(e.line_at(&d, 0).is_none());
}

#[test]
fn pages_that_share_their_commands_change_alone() {
    let code = "BT /F1 12 Tf 20 150 Td (Same text) Tj ET";
    let two = String::from_utf8(page(code).document().file().data.clone()).unwrap()
        .replace("/Kids [3 0 R] /Count 1", "/Kids [3 0 R 5 0 R] /Count 2")
        .replace("trailer", "5 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Contents 4 0 R >>\nendobj\ntrailer");
    let mut e = page(code);
    assert!(e.insert_file(1, two.into_bytes()).is_some());
    let text = |e: &Editor, page: usize| {
        let d = e.document().show(page);
        words::text(&d.letters, 0..d.letters.len())
    };
    for new in ["Name", "Name"] {
        let d = e.document().show(1);
        let line = e.line_at(&d, 0).unwrap();
        assert!(e.rewrite(1, &d, &line, &format!("{new} {}", line.text), false));
        assert_eq!([text(&e, 0), text(&e, 2)], ["Same text", "Same text"]);
    }
    assert_eq!(text(&open(e.save().unwrap()), 1), "Name Name Same text");
}
