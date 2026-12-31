//! Makes one change of every kind and writes the result, to check it with
//! other programs: `change IN OUT [OTHER]`
use libpdf::{font, Document, Picture, Substitutes};
use libpdfedit::{Editor, Kind, Shape, Style};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut d = Document::open(std::fs::read(&args[1]).expect("file")).expect("no PDF file");
    let fonts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/");
    let load = |name: &str| std::fs::read(format!("{fonts}{name}.ttf")).ok().and_then(font::load);
    d.substitutes = Substitutes { sans: [load("inter-regular"), None, None, None], symbols: load("dejavu-sans"), ..Default::default() };
    let mut e = Editor::new(d);
    let page = e.document().show(0);
    // Marks the letters of the first line.
    if let Some(first) = page.letters.iter().find(|l| !l.text.trim().is_empty()) {
        let line: Vec<_> = page.letters.iter().filter(|l| (l.at[1] - first.at[1]).abs() < 1.).collect();
        let (a, b) = (line[0], line[line.len() - 1]);
        let end = [b.at[0] + b.along[0], b.at[1] + b.along[1]];
        let quad = [[a.at[0], a.at[1] + a.down[1]], [end[0], end[1] + b.down[1]], [end[0], end[1] + b.up[1]], [a.at[0], a.at[1] + a.up[1]]];
        for (kind, colour) in [(Kind::Highlight, [1., 0.9, 0.2]), (Kind::Underline, [0.8, 0., 0.])] {
            e.add_note(0, Shape::Mark { kind, lines: vec![quad], text: "" }, &Style { colour, ..Style::default() });
        }
    }
    let red = Style { colour: [0.8, 0.1, 0.1], ..Style::default() };
    let text = e.add_note(0, Shape::Text { area: [300., 400., 500., 460.], text: "Neuer Text: Größe, Zażółć, ✔ fertig" }, &Style { fill: Some([1., 1., 0.8]), ..red.clone() }).unwrap();
    e.add_note(0, Shape::Ink(vec![vec![[300., 300.], [330., 340.], [360., 290.], [400., 330.], [450., 300.]]]), &red);
    e.add_note(0, Shape::Box { kind: Kind::Circle, area: [300., 200., 380., 260.] }, &Style { fill: Some([0.7, 0.9, 1.]), ..red.clone() });
    let square = e.add_note(0, Shape::Box { kind: Kind::Square, area: [400., 200., 480., 260.] }, &red).unwrap();
    e.add_note(0, Shape::Line { from: [300., 180.], to: [480., 150.], arrow: true }, &red);
    let pixels = (0..64 * 64).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 4) as u8, 128, if (i / 8 + i / 512) % 2 == 0 { 255 } else { 60 }]).collect::<Vec<u8>>().into();
    e.add_note(0, Shape::Picture { area: [200., 200., 280., 280.], picture: &Picture { width: 64, height: 64, pixels, stencil: false } }, &red);
    e.add_note(0, Shape::Note { at: [200., 180.], text: "Eine Notiz mit Umlauten: äöü" }, &Style { colour: [1., 0.85, 0.3], ..red.clone() });
    e.place_note(square, [420., 210., 520., 250.]);
    e.change_text(text, "Geänderter Text: Größe, Zażółć, ✔ fertig, und noch viel länger als vorher, damit er umbricht");
    let size = e.page_size(0);
    e.insert_page(1, size.0, size.1);
    e.add_note(1, Shape::Text { area: [50., 500., 400., 540.], text: "Auf der leeren Seite" }, &red);
    e.turn_pages(&[1], 90);
    e.add_note(1, Shape::Text { area: [300., 100., 340., 400.], text: "Auf der gedrehten Seite" }, &red);
    if let Some(other) = args.get(3) {
        println!("added {:?}", e.insert_file(2, std::fs::read(other).unwrap()));
    }
    let last = e.document().pages().len() - 1;
    e.move_pages(&[last], 0);
    let out = e.save().expect("save");
    std::fs::write(&args[2], &out).unwrap();
    std::fs::write(format!("{}.part.pdf", args[2]), e.extract(&[1, 2]).expect("extract")).unwrap();
    println!("{} pages, {} bytes, notes {:?}", e.document().pages().len(), out.len(), e.notes(1).iter().map(|n| n.kind).collect::<Vec<_>>());
    while e.undo() {}
    assert!(!e.is_changed() && e.save().unwrap() == std::fs::read(&args[1]).unwrap(), "undo leaves changes");
    while e.redo() {}
    assert!(e.save().unwrap() == out, "redo gives another file");
}
