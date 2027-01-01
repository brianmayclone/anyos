//! The picture of a table in a document.
use libsheet::{style::{Colour, Style}, Area, At, SheetId, StyleId, Value, Workbook};
use libsheetview::{paint::Shown, part::Part, Face, Letters, Source};

struct Blocks;
impl Letters for Blocks {
    fn width(&self, face: Face, text: &str) -> i32 {
        text.chars().count() as i32 * face.size as i32 / 200
    }
    fn height(&self, face: Face) -> i32 {
        face.size as i32 * 12 / 1000
    }
    fn ascent(&self, face: Face) -> i32 {
        face.size as i32 / 100
    }
    fn draw(&self, _: &mut [u32], _: (u32, u32), _: (i32, i32), _: u32, _: Face, _: &str) {}
}
struct Nothing;
impl Source for Nothing {
    fn shown(&self, _: At) -> Shown {
        Shown::default()
    }
}
fn table(rows: u32, columns: u32) -> (Workbook, SheetId) {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    for row in 0..rows {
        for column in 0..columns {
            book.load_value(id, At::new(row, column), Value::Number(1.0), StyleId(0));
        }
    }
    (book, id)
}
fn part(book: &Workbook, id: SheetId, area: Option<&str>) -> Part {
    Part::new(book.sheet(id).unwrap(), &book.styles, area.map(|a| Area::parse(a).unwrap()), &Blocks)
}

#[test]
fn it_shows_what_is_filled() {
    let (book, id) = table(4, 3);
    let whole = part(&book, id, None);
    assert_eq!(whole.area.to_string(), "A1:C4");
    let sheet = book.sheet(id).unwrap();
    // One pixel is 1/192 inch
    let near = |emu: u32, pixels: i32| assert_eq!(emu, pixels as u32 * 914_400 / 192);
    near(whole.emu().0, whole.size().0);
    near(whole.emu().1, whole.size().1);
    assert!((whole.emu().0 as i64 - 3 * sheet.usual_width as i64).abs() < 3 * 4763);
    // An empty table still has a size
    let (empty, id) = table(0, 0);
    assert_eq!(part(&empty, id, None).area.to_string(), "A1:C5");
}

#[test]
fn it_is_never_too_large() {
    let (book, id) = table(2000, 60);
    let whole = part(&book, id, None);
    let (width, height) = whole.size();
    assert!(width <= 3000 && height <= 3000 && width > 2500 && height > 2900, "{width} {height}");
    assert!(whole.area.last.row < 1999);
    let all = part(&book, id, Some("A:XFD"));
    assert!(all.size().0 <= 3000 && all.size().1 <= 3000);
    let end = part(&book, id, Some("XFD1048576"));
    assert_eq!(end.area.to_string(), "XFD1048576");
}

#[test]
fn only_the_chosen_cells_are_painted() {
    let (mut book, id) = table(6, 6);
    let red = book.styles.id(Style { fill: Some(Colour { rgb: 0xff0000, theme: None }), ..Style::default() });
    for at in ["B2", "D2", "B5", "C3"] {
        book.load_value(id, At::parse(at).unwrap(), Value::Number(1.0), red);
    }
    let sheet = book.sheet(id).unwrap();
    let part = part(&book, id, Some("B2:C4"));
    let pixels = part.paint(sheet, &book.styles, &Nothing, &Default::default(), &Blocks);
    let (width, height) = part.size();
    assert_eq!(pixels.len(), (width * height) as usize);
    let at = |column: i32, row: i32| pixels[((2 * row + 1) * height / 6 * width + (2 * column + 1) * width / 4) as usize] & 0xffffff;
    let found: Vec<u32> = (0..3).flat_map(|row| [at(0, row), at(1, row)]).collect();
    assert_eq!(found, [0xff0000, 0xffffff, 0xffffff, 0xff0000, 0xffffff, 0xffffff]);
}
