use libpdf::object::Value;
use libpdf::{font, Command, Document, Substitutes};
use libpdfedit::{Editor, FieldKind};

fn form() -> Editor {
    let form = |state: &str| format!("<< /Subtype /Form /BBox [0 0 9 9] /Length {} >>\nstream\n{state}\nendstream", state.len());
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /AcroForm 4 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [5 0 R 6 0 R 8 0 R 9 0 R 10 0 R 13 0 R] >>".into(),
        "<< /Fields [5 0 R 6 0 R 7 0 R 10 0 R 13 0 R] /DA (0 0 1 rg /Helv 0 Tf) /XFA (old) >>".into(),
        "<< /Subtype /Widget /FT /Tx /T (name) /MaxLen 20 /Rect [10 10 110 30] /MK << /BG [1 1 0] >> >>".into(),
        "<< /Subtype /Widget /FT /Btn /T (yes) /AS /Off /Rect [10 40 20 50] /AP << /N << /Ja 11 0 R /Off 12 0 R >> >> >>".into(),
        "<< /FT /Btn /Ff 49152 /T (one) /V /A /Kids [8 0 R 9 0 R] >>".into(),
        "<< /Subtype /Widget /Parent 7 0 R /AS /A /Rect [30 40 40 50] /AP << /N << /A 11 0 R /Off 12 0 R >> >> >>".into(),
        "<< /Subtype /Widget /Parent 7 0 R /AS /Off /Rect [50 40 60 50] /AP << /N << /B 11 0 R /Off 12 0 R >> >> >>".into(),
        "<< /Subtype /Widget /FT /Ch /Ff 131072 /T (land) /Opt [[(de) (Deutschland)] (Polska)] /Rect [10 60 110 80] >>".into(),
        form("0 0 9 9 re f"),
        form(""),
        "<< /Subtype /Widget /FT /Tx /Ff 1 /T (fixed) /V (bleibt) /Rect [10 90 110 100] >>".into(),
    ];
    let mut data = b"%PDF-1.7\n".to_vec();
    for (n, o) in objects.iter().enumerate() {
        data.extend(format!("{} 0 obj\n{o}\nendobj\n", n + 1).bytes());
    }
    data.extend(b"trailer << /Root 1 0 R >>");
    open(data)
}
fn open(data: Vec<u8>) -> Editor {
    let mut d = Document::open(data).unwrap();
    let load = |name: &str| font::load(std::fs::read(format!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/{}.ttf"), name)).unwrap());
    d.substitutes = Substitutes { sans: [load("inter-regular"), None, None, None], symbols: load("dejavu-sans"), ..Default::default() };
    Editor::new(d)
}
fn shapes(e: &Editor, n: usize) -> usize {
    e.document().show_annotation(n).commands.iter().filter(|c| matches!(c, Command::Fill { .. })).count()
}

#[test]
fn values_without_a_drawing() {
    let mut e = form();
    assert_eq!(shapes(&e, 13), 0);
    e.show_values();
    assert!(shapes(&e, 13) > 0 && shapes(&e, 5) == 0);
    assert!(!e.is_changed() && !e.can_undo());
    // It stays when a later change is taken back, and in the file.
    assert!(e.fill(5, "x") && e.undo());
    assert!(shapes(&e, 13) > 0 && shapes(&open(e.save().unwrap()), 13) > 0);
}

#[test]
fn text_and_choice() {
    let mut e = form();
    assert_eq!(e.field(5).unwrap().kind, FieldKind::Text { lines: false });
    assert!(e.fill(5, "Zażółć und noch viel mehr Text"));
    let FieldKind::Choice(options) = e.field(10).unwrap().kind else { panic!() };
    assert_eq!(options[0], ("de".into(), "Deutschland".into()));
    assert!(e.fill(10, "de") && !e.fill(13, "neu") && !e.fill(6, "x"));
    let e2 = open(e.save().unwrap());
    assert_eq!((e2.field(5).unwrap().value, e2.field(10).unwrap().value, e2.field(13).unwrap().value), ("Zażółć und noch viel".to_string(), "de".to_string(), "bleibt".to_string()));
    // Ground and letters, and no second description with old values.
    assert_eq!((shapes(&e2, 5), shapes(&e2, 10)), (2, 1));
    assert_eq!(e2.document().file().raw(e2.object(4), "XFA"), &Value::Null);
    e.undo();
    e.undo();
    assert!(!e.is_changed() && e.field(5).unwrap().value.is_empty() && shapes(&e, 5) == 0);
}

#[test]
fn form_in_the_catalog() {
    let data = String::from_utf8(form().document().file().data.clone()).unwrap();
    let below = "<< /Fields [5 0 R 6 0 R 7 0 R 10 0 R 13 0 R] /DA (0 0 1 rg /Helv 0 Tf) /XFA (old) >>";
    let mut e = open(data.replace("/AcroForm 4 0 R", &format!("/AcroForm {below}")).into_bytes());
    assert!(e.fill(5, "neu"));
    let e = open(e.save().unwrap());
    let file = e.document().file();
    let form = file.entry(&file.root, "AcroForm");
    assert_eq!((file.raw(form, "XFA"), file.entry(form, "Fields").array().len(), e.field(5).unwrap().value.as_str()), (&Value::Null, 5, "neu"));
}

#[test]
fn ticks() {
    let mut e = form();
    assert!(e.tick(6) && e.field(6).unwrap().on && shapes(&e, 6) == 1);
    assert!(e.tick(9) && !e.tick(9) && !e.tick(5));
    let mut e = open(e.save().unwrap());
    assert_eq!([6, 8, 9].map(|n| e.field(n).unwrap().on), [true, false, true]);
    assert_eq!(e.document().file().entry(e.object(7), "V"), &Value::Name(b"B".to_vec()));
    assert!(e.tick(6) && !e.field(6).unwrap().on);
}
