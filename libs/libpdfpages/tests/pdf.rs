use libpages::*;
use libpdf::{font, Document, Substitutes, Writer};
use libpdfedit::{Editor, Shape};
use libpdfpages::{Kind, PdfPages, Style, Tool};

fn same(text: &'static str) -> &'static str {
    text
}
fn load(data: Vec<u8>) -> Document {
    let mut d = Document::open(data).unwrap();
    let font = |name: &str| font::load(std::fs::read(format!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/{}.ttf"), name)).unwrap());
    d.substitutes = Substitutes { sans: [font("inter-regular"), None, None, None], symbols: font("dejavu-sans"), ..Default::default() };
    d
}
/// Pages of 200 x 300 points, the first with a text.
fn file(pages: usize) -> Vec<u8> {
    let mut w = Writer::new();
    for _ in 0..pages {
        w.begin_page([0., 0., 200., 300.]);
    }
    let mut e = Editor::new(load(w.finish("Probe")));
    e.add_note(0, Shape::Text { area: [20., 200., 180., 230.], text: "Hallo Welt" }, &Style { size: 16., ..Style::default() });
    e.save().unwrap()
}
fn open(pages: usize) -> PdfPages {
    PdfPages::new(load(file(pages)), same)
}
fn mouse(kind: PointerKind, page: usize, at: [f64; 2]) -> Pointer {
    Pointer { kind, page, at, over: page, over_at: at, button: 1, pressed: kind != PointerKind::Up, shift: false, ctrl: false, alt: false, reach: 0.75 }
}
fn drag(p: &mut PdfPages, page: usize, from: [f64; 2], to: [f64; 2]) -> Reaction {
    p.pointer(mouse(PointerKind::Down, page, from));
    p.pointer(mouse(PointerKind::Move, page, to));
    p.pointer(mouse(PointerKind::Up, page, to))
}
fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.5)
}

#[test]
fn shapes_land_where_they_are_drawn_on_turned_pages() {
    for quarter in 0..4 {
        let mut p = open(2);
        assert!(p.arrange(Arrange::Rotate { pages: vec![1], quarter }).pages);
        assert_eq!(p.size(1), if quarter % 2 == 1 { (300., 200.) } else { (200., 300.) });
        p.set_tool(Tool::Shape(Kind::Square));
        let before = p.version(1);
        assert!(drag(&mut p, 1, [30., 40.], [90., 120.]).subject);
        assert!(p.version(1) != before && p.tool() == Tool::Select);
        let marks = p.marks(1);
        let Some(Mark::Frame { area, handles: true }) = marks.last() else { panic!("{quarter}") };
        assert!(close(*area, [30., 40., 90., 120.]), "{quarter}: {area:?}");
        // To the right and down, however the page lies.
        drag(&mut p, 1, [60., 80.], [80., 110.]);
        let Some(Mark::Frame { area, .. }) = p.marks(1).last().cloned() else { panic!() };
        assert!(close(area, [50., 70., 110., 150.]), "{quarter}: {area:?}");
        // The lower right corner alone.
        drag(&mut p, 1, [area[2], area[3]], [130., 170.]);
        let Some(Mark::Frame { area, .. }) = p.marks(1).last().cloned() else { panic!() };
        assert!(close(area, [50., 70., 130., 170.]), "{quarter}: {area:?}");
        p.key(Key { code: keys::LEFT, letter: None, shift: true, ctrl: false, alt: false });
        let Some(Mark::Frame { area, .. }) = p.marks(1).last().cloned() else { panic!() };
        assert!(close(area, [40., 70., 120., 170.]), "{quarter}: {area:?}");
        assert_eq!(p.subject(), Subject::Shape);
        p.delete();
        assert!(p.marks(1).is_empty() && p.subject() == Subject::Nothing);
    }
}

#[test]
fn a_click_moves_nothing() {
    let mut p = open(1);
    p.set_tool(Tool::Shape(Kind::Circle));
    drag(&mut p, 0, [30., 40.], [90., 120.]);
    let steps = p.editor().can_undo();
    p.mark_saved();
    drag(&mut p, 0, [60., 80.], [61., 80.]);
    assert!(steps && !p.is_changed());
}

#[test]
fn text_is_written_changed_and_kept() {
    let mut p = open(1);
    p.set_tool(Tool::Text);
    let r = p.pointer(mouse(PointerKind::Down, 0, [40., 150.]));
    assert_eq!(r.edit.unwrap().kind, EditKind::Lines);
    let grown = p.edited("Grüße\nzwei").edit_area.unwrap();
    assert!(grown[3] - grown[1] > 28.);
    assert!(matches!(p.finish(), Finish::Done));
    assert_eq!((p.note().unwrap().text, p.tool()), ("Grüße\nzwei".into(), Tool::Select));
    let again = PdfPages::new(load(p.save().unwrap()), same);
    assert!(again.editor().notes(0).iter().any(|n| n.text == "Grüße\nzwei"));
    // Enter opens it again, and without text it goes away.
    assert_eq!(p.edit().edit.unwrap().text, "Grüße\nzwei");
    p.edited("");
    p.finish();
    assert_eq!(p.editor().notes(0).len(), 1);
    p.undo();
    assert_eq!(p.editor().notes(0).len(), 2);
    // An empty new text leaves nothing behind.
    p.set_tool(Tool::Text);
    p.pointer(mouse(PointerKind::Down, 0, [40., 250.]));
    p.finish();
    assert_eq!(p.editor().notes(0).len(), 2);
}

#[test]
fn pages_are_deleted_only_after_a_yes() {
    let mut p = open(3);
    let ids: Vec<u64> = (0..3).map(|i| p.page_id(i)).collect();
    assert!(p.arrange(Arrange::Delete(vec![0, 1, 2])).ask.is_none());
    let q = p.arrange(Arrange::Delete(vec![1])).ask.unwrap();
    assert_eq!((q.question.as_str(), q.lost), ("Delete page 2?", true));
    p.answer(false);
    assert_eq!(p.pages(), 3);
    p.arrange(Arrange::Delete(vec![1]));
    assert!(p.answer(true).pages);
    assert_eq!((p.pages(), p.page_id(1)), (2, ids[2]));
    p.undo();
    let r = p.arrange(Arrange::Move { pages: vec![0], to: 3 });
    assert_eq!((r.reveal.unwrap().0, p.page_id(2)), (2, ids[0]));
    p.arrange(Arrange::Insert(1));
    assert_eq!((p.pages(), p.size(1)), (4, (200., 300.)));
}

#[test]
fn pictures_of_pages_follow_changes() {
    let mut p = open(1);
    let show = |p: &PdfPages| {
        let mut pixels = vec![!0u32; 200 * 300];
        p.paint(0, [1., 0., 0., 1., 0., 0.], [0, 0, 200, 300], &mut Surface { pixels: &mut pixels, width: 200, height: 300 });
        pixels
    };
    let first = show(&p);
    // The text stands 70 to 100 points below the top.
    let dark = |all: &[u32], y: std::ops::Range<usize>| all[y.start * 200..y.end * 200].iter().filter(|v| *v & 0xff < 128).count();
    assert!(dark(&first, 70..100) > 50 && dark(&first, 101..300) == 0);
    // While it is on its way, it is not in the picture but in the marks.
    let v = p.version(0);
    p.pointer(mouse(PointerKind::Down, 0, [60., 85.]));
    p.pointer(mouse(PointerKind::Move, 0, [60., 185.]));
    assert!(p.version(0) != v && dark(&show(&p), 0..300) == 0);
    assert!(p.marks(0).iter().any(|m| matches!(m, Mark::Drawing(_))));
    let v = p.version(0);
    p.pointer(mouse(PointerKind::Up, 0, [60., 185.]));
    assert!(p.version(0) != v && dark(&show(&p), 165..205) > 50);
    p.undo();
    assert!(show(&p) == first);
}

#[test]
fn search_goes_on_in_steps() {
    let mut p = open(2);
    p.find(&Search { text: "nichts davon".into(), exact: false, words: false, from: 1 });
    let mut rounds = 0;
    let end = loop {
        let now = p.find_step();
        rounds += 1;
        if now.done || rounds > 9 {
            break now;
        }
    };
    assert_eq!((end.done, end.found, end.now), (true, 0, None));
    assert!(!p.find_next(false).used);
}

/// One page of 400 x 200 points with text and a form.
fn form(signed: bool) -> PdfPages {
    let code = "BT /F1 12 Tf 20 150 Td (Stadt am Fluss) Tj 0 -20 Td (Stadtplan der stadt) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [5 0 R 6 0 R 7 0 R] /DA (0 g /Helv 0 Tf) >> /Perms << /DocMDP 8 0 R >> >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >> >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Contents 4 0 R /Annots [5 0 R 6 0 R 7 0 R] >>".into(),
        format!("<< /Length {} >>\nstream\n{code}\nendstream", code.len()),
        "<< /Subtype /Widget /FT /Tx /T (name) /Rect [10 10 110 30] >>".into(),
        "<< /Subtype /Widget /FT /Ch /Ff 131072 /T (land) /Opt [[(de) (Deutschland)] (Polska)] /Rect [10 60 110 80] >>".into(),
        "<< /Subtype /Widget /FT /Tx /Ff 1 /T (fixed) /V (bleibt) /Rect [150 10 250 30] >>".into(),
        if signed { "<< /Type /Sig /ByteRange [0 1 2 3] /Contents <00> >>".into() } else { "null".into() },
    ];
    let mut data = b"%PDF-1.7\n".to_vec();
    for (n, o) in objects.iter().enumerate() {
        data.extend(format!("{} 0 obj\n{o}\nendobj\n", n + 1).bytes());
    }
    data.extend(b"trailer << /Root 1 0 R >>");
    PdfPages::new(load(data), same)
}
fn text(p: &PdfPages) -> String {
    let d = p.document().show(0);
    libpdfedit::words::text(&d.letters, 0..d.letters.len())
}
fn click(p: &mut PdfPages, at: [f64; 2]) -> Reaction {
    let r = p.pointer(mouse(PointerKind::Down, 0, at));
    p.pointer(mouse(PointerKind::Up, 0, at));
    r
}

#[test]
fn forms_are_filled_in() {
    let mut p = form(false);
    // The field that must not change is not offered.
    assert_eq!(p.marks(0).iter().filter(|m| matches!(m, Mark::Fillable(_))).count(), 2);
    assert!(click(&mut p, [200., 180.]).edit.is_none());
    let edit = click(&mut p, [50., 180.]).edit.unwrap();
    assert!(close(edit.area, [10., 170., 110., 190.]) && edit.kind == EditKind::Line);
    p.edited("Jo");
    p.finish();
    let edit = click(&mut p, [50., 130.]).edit.unwrap();
    assert_eq!(edit.kind, EditKind::Choice(vec!["Deutschland".into(), "Polska".into()]));
    p.edited("Deutschland");
    p.finish();
    let again = PdfPages::new(load(p.save().unwrap()), same);
    assert_eq!([5, 6].map(|n| again.editor().field(n).unwrap().value), ["Jo", "de"]);
}

#[test]
fn a_line_changes_and_asks_for_another_font() {
    let mut p = form(false);
    p.pointer(mouse(PointerKind::Double, 0, [25., 46.]));
    assert_eq!((p.copy().as_deref(), p.subject(), p.can_edit()), (Some("Stadt"), Subject::Text, true));
    assert_eq!(p.edit().edit.unwrap().text, "Stadt am Fluss");
    p.edited("Köln am Fluss");
    assert!(matches!(p.finish(), Finish::Done));
    assert_eq!(text(&p), "Köln am Fluss\nStadtplan der stadt");
    let again = |p: &mut PdfPages| {
        p.pointer(mouse(PointerKind::Double, 0, [25., 46.]));
        p.edit();
        p.edited("Łódź am Fluss");
        let Finish::Ask(q) = p.finish() else { panic!() };
        assert!(q.detail.contains('Ł'));
    };
    again(&mut p);
    // What was written comes back.
    assert_eq!(p.answer(false).edit.unwrap().text, "Łódź am Fluss");
    assert_eq!(text(&p), "Köln am Fluss\nStadtplan der stadt");
    p.edited("Köln am Fluss");
    assert!(matches!(p.finish(), Finish::Done));
    again(&mut p);
    p.answer(true);
    assert_eq!(text(&p), "Łódź am Fluss\nStadtplan der stadt");
}

#[test]
fn found_places() {
    let count = |exact, words| {
        let mut p = form(false);
        p.find(&Search { text: "Stadt".into(), exact, words, from: 0 });
        let now = p.find_step();
        assert!(now.done && now.reveal.is_some());
        (now.found, p)
    };
    assert_eq!([(false, false), (true, false), (false, true), (true, true)].map(|(e, w)| count(e, w).0), [3, 2, 2, 1]);
    let (_, mut p) = count(false, false);
    assert_eq!(p.found(), (3, Some(0)));
    p.find_next(true);
    assert_eq!(p.found(), (3, Some(2)));
    p.find_next(false);
    assert_eq!(p.found(), (3, Some(0)));
    // A change begins the search again, but nothing scrolls because of it.
    p.undo();
    p.redo();
    let found = p.marks(0).into_iter().filter(|m| matches!(m, Mark::Areas { colour: MarkColour::Found | MarkColour::FoundNow, .. })).count();
    assert_eq!(found, 3);
}

#[test]
fn a_signed_file_asks_once() {
    let mut p = form(true);
    assert!(p.set_tool(Tool::Shape(Kind::Square)).ask.is_some());
    p.answer(false);
    assert_eq!(p.tool(), Tool::Select);
    assert!(p.set_tool(Tool::Shape(Kind::Square)).ask.is_some());
    p.answer(true);
    drag(&mut p, 0, [150., 20.], [200., 60.]);
    assert!(p.is_changed() && p.set_tool(Tool::Pen).ask.is_none());
}

#[test]
fn text_is_marked() {
    let mut p = form(false);
    p.pointer(mouse(PointerKind::Triple, 0, [25., 66.]));
    assert_eq!(p.copy().as_deref(), Some("Stadtplan der stadt"));
    p.set_tool(Tool::Mark(Kind::Highlight));
    let note = p.note().unwrap();
    assert_eq!((note.kind, note.text.as_str(), p.tool()), (Kind::Highlight, "Stadtplan der stadt", Tool::Select));
    // It belongs to its text and does not move.
    let v = p.editor().note(note.object).unwrap().area;
    drag(&mut p, 0, [40., 66.], [90., 120.]);
    assert_eq!(p.editor().note(note.object).unwrap().area, v);
}

#[test]
fn a_yes_does_what_was_asked_for() {
    let mut e = Editor::new(load(form(true).save().unwrap()));
    let n = e.add_note(0, Shape::Box { kind: Kind::Square, area: [150., 100., 200., 140.] }, &Style::default()).unwrap();
    let data = e.save().unwrap();
    let new = || {
        let mut p = PdfPages::new(load(data.clone()), same);
        click(&mut p, [175., 80.]);
        assert_eq!(p.note().unwrap().object, n);
        p
    };
    let mut p = new();
    assert!(drag(&mut p, 0, [175., 80.], [205., 80.]).ask.is_some() && !p.is_changed());
    p.answer(true);
    assert!((p.note().unwrap().area[0] - new().note().unwrap().area[0] - 30.).abs() < 1.);
    let mut p = new();
    assert!(p.restyle(|s| s.width = 7.).ask.is_some());
    p.answer(true);
    assert_eq!(p.note().unwrap().style.width, 7.);
    let mut p = new();
    assert!(p.delete().ask.is_some());
    p.answer(true);
    assert!(p.editor().note(n).is_none() || p.editor().notes(0).iter().all(|m| m.object != n));
    let mut p = new();
    p.pointer(mouse(PointerKind::Double, 0, [25., 46.]));
    assert!(p.mark(Kind::Underline).ask.is_some());
    p.answer(false);
    assert!(!p.is_changed() && p.mark(Kind::Underline).ask.is_some());
    p.answer(true);
    assert_eq!(p.note().unwrap().kind, Kind::Underline);
    let mut p = new();
    p.pointer(mouse(PointerKind::Double, 0, [25., 46.]));
    assert!(p.edit().ask.is_some());
    assert_eq!(p.answer(true).edit.unwrap().text, "Stadt am Fluss");
}
