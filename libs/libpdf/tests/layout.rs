//! Pages of text and pictures.
use libpdf::{layout::*, Command, Document, Picture, Segment};

const SHEET: Sheet = Sheet { size: (400., 300.), range: None };

/// Letters are squares, 0.6 wide; blanks show nothing.
fn square(c: char, _emoji: bool) -> Glyph {
    let path = if c.is_whitespace() { vec![] } else { vec![Segment::Move([0., 0.]), Segment::Line([0.5, 0.]), Segment::Line([0.5, 0.7]), Segment::Close] };
    Glyph { advance: 0.6, path, picture: None }
}
/// Places of the letters of the text, without title and number.
fn letters(document: &Document, page: usize) -> Vec<(f64, f64)> {
    let all = document.draw(page).into_iter().filter_map(|c| match c {
        Command::Transform(m) if m[0] == 10. => Some((m[4], m[5])),
        _ => None,
    });
    all.collect()
}
fn print(text: &str, sheet: &Sheet) -> Document {
    Document::open(text_pages("Title", text, 10., 4, sheet, square).unwrap()).unwrap()
}

#[test]
fn lines_wrap_between_words() {
    // 292 points hold 48 letters of 6 points.
    let d = print(&format!("{} {}", "a".repeat(40), "b".repeat(20)), &SHEET);
    let at = letters(&d, 0);
    assert_eq!(at.len(), 60);
    assert_eq!((at[39].1, at[40].0, at[59].1), (at[0].1, MARGIN, at[40].1));
    assert_eq!(at[0].1 - at[40].1, 13.);
    // A word longer than the line is cut.
    let at = letters(&print(&"a".repeat(100), &SHEET), 0);
    assert_eq!(at.iter().filter(|p| p.0 == MARGIN).count(), 3);
    assert!(at.iter().all(|p| p.0 + 6. <= 400. - MARGIN + 0.01));
}

#[test]
fn emoji_are_pictures_in_the_line() {
    let picture = Picture { width: 1, height: 1, pixels: vec![1, 2, 3, 255].into(), stencil: false };
    let find = |c, emoji| match c {
        '😀' => Glyph { advance: 1.2, picture: Some((picture.clone(), [0., -0.2, 1.2, 1.])), ..Default::default() },
        c => square(c, emoji),
    };
    let d = Document::open(text_pages("Title", "a😀b😀", 10., 4, &SHEET, find).unwrap()).unwrap();
    assert_eq!(letters(&d, 0).iter().map(|p| (p.0 - MARGIN).round()).collect::<Vec<_>>(), [0., 6., 18., 24.]);
    assert_eq!(d.draw(0).iter().filter(|c| **c == Command::Picture(picture.clone())).count(), 2);
}

/// A heart is a sign of the text unless the selector behind it asks for the emoji.
#[test]
fn a_selector_asks_for_the_emoji() {
    let picture = Picture { width: 1, height: 1, pixels: vec![1, 2, 3, 255].into(), stencil: false };
    let find = |c, emoji| match (c, emoji) {
        ('\u{fe0f}', _) => Glyph::default(),
        ('❤', true) => Glyph { advance: 1.2, picture: Some((picture.clone(), [0., -0.2, 1.2, 1.])), ..Default::default() },
        (c, _) => square(c, emoji),
    };
    let d = Document::open(text_pages("Title", "❤❤\u{fe0f}❤1\u{fe0f}", 10., 4, &SHEET, find).unwrap()).unwrap();
    assert_eq!(letters(&d, 0).iter().map(|p| (p.0 - MARGIN).round()).collect::<Vec<_>>(), [0., 6., 18., 24.]);
    assert_eq!(d.draw(0).iter().filter(|c| **c == Command::Picture(picture.clone())).count(), 1);
}

#[test]
fn tabs_and_line_ends() {
    let at = letters(&print("a\tb\r\n\tc\n\nd", &SHEET), 0);
    let x: Vec<f64> = at.iter().map(|p| (p.0 - MARGIN) / 6.).collect();
    assert_eq!(x, [0., 4., 4., 0.]);
    assert_eq!(at[0].1 - at[3].1, 39.);
}

#[test]
fn pages_and_ranges() {
    // 192 points hold 14 lines of 13 points.
    let text = "x\n".repeat(30);
    let d = print(&text, &SHEET);
    assert_eq!((0..3).map(|p| letters(&d, p).len()).collect::<Vec<_>>(), [14, 14, 2]);
    let part = |a, b| Sheet { size: SHEET.size, range: Some((a, b)) };
    assert_eq!(print(&text, &part(2, 9)).pages().len(), 2);
    assert!(text_pages("", &text, 10., 4, &part(4, 9), square).is_none());
    assert_eq!(print("a\u{c}b", &SHEET).pages().len(), 2);
    assert_eq!(print("", &SHEET).pages().len(), 1);
    let long = "x\n".repeat(14 * (MOST_PAGES + 1));
    assert!(text_pages("", &long, 10., 4, &SHEET, square).is_none());
    assert_eq!(print(&long, &part(501, 501)).pages().len(), 1);
}

#[test]
fn a_picture_fits_and_is_not_enlarged() {
    let place = |w, h| {
        let picture = Picture { width: 2, height: 1, pixels: vec![255; 8].into(), stencil: false };
        let d = Document::open(picture_page("", picture, (w, h), &SHEET).unwrap()).unwrap();
        d.draw(0).into_iter().find_map(|c| if let Command::Transform(m) = c { Some(m) } else { None }).unwrap()
    };
    assert_eq!(place(100, 40), [75., 0., 0., 30., 162.5, 135.]);
    let m = place(4000, 1000);
    assert_eq!((m[0], m[3], m[4]), (292., 73., MARGIN));
}

#[test]
fn outlines_of_truetype() {
    // A line and a curve; then a contour of control points alone.
    let path = truetype(&[[0, 0, 1], [10, 0, 1], [10, 10, 2], [0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 2]], 0.1);
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-9;
    assert!(matches!(path[2], Segment::Curve(c) if near(c[2], [0., 0.])));
    assert!(matches!(path[4], Segment::Move(p) if near(p, [0.5, 0.])));
    assert_eq!(path.iter().filter(|s| matches!(s, Segment::Curve(_))).count(), 5);
    assert!(matches!(path[path.len() - 2], Segment::Curve(c) if near(c[2], [0.5, 0.])));
    assert!(truetype(&[[1, 1, 3]], 1.).is_empty());
}

/// What is printed can be searched and copied.
#[test]
fn text_is_found() {
    let d = print("Grüße aus\tder Küche\nZweite Zeile", &SHEET);
    let drawing = d.show(0);
    let text: String = drawing.letters.iter().map(|l| l.text.as_str()).collect();
    for part in ["Title", "Grüße aus", "der Küche", "Zweite Zeile", "1 / 1"] {
        assert!(text.contains(part), "{part}: {text:?}");
    }
}
