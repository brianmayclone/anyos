use libpdf::{Command, Document, Path, Picture, Segment, Writer};

fn square(at: f64, size: f64) -> Path {
    vec![Segment::Move([at, at]), Segment::Line([at + size, at]), Segment::Line([at + size, at + size]), Segment::Line([at, at + size]), Segment::Close]
}
/// Without the clip to the page around it.
fn inner(document: &Document, page: usize) -> Vec<Command> {
    let all = document.draw(page);
    all[2..all.len() - 1].to_vec()
}

#[test]
fn commands_come_back() {
    let all = [
        Command::Save,
        Command::Transform([1., 0., 0., 1., 5., 2.5]),
        Command::LineWidth(2.),
        Command::LineCap(1),
        Command::LineJoin(2),
        Command::MiterLimit(4.),
        Command::Dash(1., vec![3., 1.5]),
        Command::FillColour([1., 0.5, 0.]),
        Command::StrokeColour([0., 0., 1.]),
        Command::FillAlpha(0.5),
        Command::StrokeAlpha(0.25),
        Command::Blend(1),
        Command::Fill { path: square(0., 10.), even_odd: true },
        Command::Stroke(vec![Segment::Move([0., 0.]), Segment::Curve([[1., 2.], [3., 4.], [5., 6.]])]),
        Command::FillStroke { path: square(1., 3.), even_odd: false },
        Command::Clip { path: square(2., 4.), even_odd: false },
        Command::Picture(Picture { width: 2, height: 1, pixels: vec![255, 0, 0, 255, 0, 0, 255, 128].into(), stencil: false }),
        Command::Restore,
    ];
    let mut w = Writer::new();
    w.begin_page([0., 0., 595., 842.]);
    all.iter().for_each(|c| w.draw(c));
    w.begin_page([0., 0., 842., 595.]);
    assert_eq!(w.pages(), 2);
    let d = Document::open(w.finish("Grüße")).unwrap();
    assert_eq!((d.pages().len(), d.pages()[0].media, d.pages()[1].media), (2, [0., 0., 595., 842.], [0., 0., 842., 595.]));
    assert_eq!(inner(&d, 0), all);
}

#[test]
fn gradients_groups_and_letters() {
    let mut w = Writer::new();
    w.begin_page([0., 0., 100., 100.]);
    w.draw(&Command::Linear { points: [[0., 0.], [100., 0.]], extend: [true, false], colours: vec![[1., 0., 0.], [0., 0., 1.]] });
    w.draw(&Command::BeginGroup);
    w.draw(&Command::Save);
    w.draw(&Command::Fill { path: square(0., 5.), even_odd: false });
    w.draw(&Command::EndGroup);
    let letter = w.shape(&square(0., 1000.), false);
    for x in 0..500 {
        w.place(letter, [0.01, 0., 0., 0.01, x as f64, 50.]);
    }
    let file = w.finish("");
    assert!(file.len() < 6000, "{} bytes", file.len());
    let all = inner(&Document::open(file).unwrap(), 0);
    let Some(Command::Linear { points, extend, colours }) = all.iter().find(|c| matches!(c, Command::Linear { .. })) else { panic!() };
    assert_eq!((points, extend, colours[0], colours[colours.len() - 1]), (&[[0., 0.], [100., 0.]], &[true, false], [1., 0., 0.], [0., 0., 1.]));
    let count = |f: fn(&Command) -> bool| all.iter().filter(|c| f(c)).count();
    assert_eq!((count(|c| *c == Command::BeginGroup), count(|c| *c == Command::EndGroup)), (1, 1));
    assert_eq!(count(|c| matches!(c, Command::Fill { .. })), 501);
    assert_eq!(count(|c| *c == Command::Save), count(|c| *c == Command::Restore));
}

#[test]
fn odd_input() {
    let mut w = Writer::new();
    w.draw(&Command::Save); // no page yet
    w.begin_page([0., 0., 10., 10.]);
    w.draw(&Command::Restore);
    w.draw(&Command::EndGroup);
    w.draw(&Command::LineWidth(f64::NAN));
    w.draw(&Command::Linear { points: [[0., 0.], [1., 0.]], extend: [false; 2], colours: vec![] });
    w.draw(&Command::Picture(Picture { width: 9, height: 9, pixels: vec![0; 4].into(), stencil: false }));
    w.draw(&Command::Fill { path: square(f64::INFINITY, 1.), even_odd: false });
    let d = Document::open(w.finish("")).unwrap();
    assert_eq!(d.pages().len(), 1);
    assert_eq!(Document::open(Writer::new().finish("")).unwrap().pages().len(), 0);
}

/// A stencil shows the fill colour of the moment.
#[test]
fn stencil() {
    let mut w = Writer::new();
    w.begin_page([0., 0., 10., 10.]);
    w.draw(&Command::FillColour([0., 1., 0.]));
    w.draw(&Command::Picture(Picture { width: 1, height: 1, pixels: vec![9, 9, 9, 100].into(), stencil: true }));
    let all = inner(&Document::open(w.finish("")).unwrap(), 0);
    assert!(all.iter().any(|c| matches!(c, Command::Picture(p) if *p.pixels == [0, 255, 0, 100])), "{all:?}");
}

/// Text over the outlines is found and copied, but not drawn.
#[test]
fn unseen_words() {
    let mut w = Writer::new();
    w.words(7, &[('x', 0.)], 5., 0., 10.); // no page yet
    w.begin_page([0., 0., 200., 100.]);
    w.words(7, &[('G', 10.), ('r', 17.), ('ü', 21.), ('ß', 27.), (' ', 33.), ('e', 36.)], 41., 50., 10.);
    w.words(8, &[('Ω', 10.), ('😀', 18.)], 28., 30., 10.);
    let document = Document::open(w.finish("")).unwrap();
    let drawing = document.show(0);
    let text: String = drawing.letters.iter().map(|l| l.text.as_str()).collect();
    assert!(text.contains("Grüß") && text.contains("Ω😀"), "{text:?}");
    assert!(!drawing.commands.iter().any(|c| matches!(c, Command::Fill { .. })));
}

/// On a page that counts from the top down the text stands upright, where its
/// outlines are.
#[test]
fn unseen_words_on_a_turned_page() {
    let mut w = Writer::new();
    w.begin_page([0., 0., 200., 100.]);
    w.draw(&Command::Transform([1., 0., 0., -1., 0., 100.]));
    w.words_down(0, &[('a', 10.), ('b', 16.)], 22., 30., 10.);
    let document = Document::open(w.finish("")).unwrap();
    let letters = document.show(0).letters;
    let text: String = letters.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(text, "ab");
    assert_eq!((letters[0].at, letters[0].along), ([10., 70.], [6., 0.]));
    assert!(letters[0].up[1] > 0.);
}

/// A letter that is a picture is kept once and shown where it is placed.
#[test]
fn stamps_are_placed_like_outlines() {
    let mut w = Writer::new();
    let red = Picture { width: 2, height: 1, pixels: vec![255, 0, 0, 255, 255, 0, 0, 0].into(), stencil: false };
    let stamp = w.stamp(&red, [0.1, -0.2, 1.1, 0.8]);
    w.begin_page([0., 0., 200., 100.]);
    for x in [10., 50.] {
        w.place(stamp, [20., 0., 0., 20., x, 40.]);
    }
    let file = w.finish("");
    assert_eq!(file.windows(15).filter(|w| w == b"/Subtype /Image").count(), 2); // colours and alpha
    let commands = Document::open(file).unwrap().draw(0);
    assert_eq!(commands.iter().filter(|c| **c == Command::Picture(red.clone())).count(), 2);
    assert!(commands.contains(&Command::Transform([1., 0., 0., 1., 0.1, -0.2])));
}
