//! Every cell is on just one page, and titles are on all.
use libsheet::{sheet::Column, Area, At, SheetId, StyleId, Value, Workbook};
use libsheetview::{pages::Pages, paint::Shown, Face, Letters, Op, Source};

struct Half;
impl Letters for Half {
    fn width(&self, face: Face, text: &str) -> i32 {
        text.chars().count() as i32 * face.size as i32 / 200
    }
    fn height(&self, face: Face) -> i32 {
        face.size as i32 * 12 / 1000
    }
    fn ascent(&self, face: Face) -> i32 {
        face.size as i32 / 100
    }
    fn draw(&self, _: &mut [u32], _: (u32, u32), _: (i32, i32), _: u32, _: Face, _: &str) {
        panic!("paper has no pixels")
    }
}
struct Words<'a>(&'a libsheet::Sheet);
impl Source for Words<'_> {
    fn shown(&self, at: At) -> Shown {
        match self.0.value(at) {
            Value::Number(n) => Shown { text: n.to_string(), number: true, ..Shown::default() },
            Value::Text(t) => Shown { text: t.to_string(), ..Shown::default() },
            _ => Shown::default(),
        }
    }
}
const A4: (f64, f64) = (595.28, 841.89);

fn table(rows: u32, columns: u32) -> (Workbook, SheetId) {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    for row in 0..rows {
        for column in 0..columns {
            book.load_value(id, At::new(row, column), Value::Number((row * 1000 + column) as f64), StyleId(0));
        }
    }
    (book, id)
}
fn pages(book: &Workbook, id: SheetId) -> Pages {
    Pages::new(book.sheet(id).unwrap(), &book.styles, A4, &Half)
}
/// The texts of a page, all of them inside of the paper.
fn words(book: &Workbook, id: SheetId, pages: &Pages, page: usize) -> Vec<String> {
    let sheet = book.sheet(id).unwrap();
    let mut out = Vec::new();
    for block in pages.paint(page, sheet, &book.styles, &Words(sheet), &Default::default(), &Half) {
        for op in block.ops {
            if let Op::Text { text, at, clip, .. } = op {
                assert!(block.left + clip.right as f64 <= A4.0 * 4.0 && block.top + clip.bottom as f64 <= A4.1 * 4.0);
                if clip.contains(at[0] as i32 + 1, at[1] as i32 - 5) {
                    out.push(text);
                }
            }
        }
    }
    out
}

#[test]
fn every_cell_once() {
    let (mut book, id) = table(130, 14);
    let sheet = book.sheet_mut(id).unwrap();
    sheet.columns.insert(2, Column { hidden: true, ..Column::default() });
    sheet.row_mut(5).filtered = true;
    let pages = pages(&book, id);
    // 14 columns need two pages across, 130 rows three down
    assert_eq!(pages.count(), 6);
    let mut all: Vec<String> = (0..6).flat_map(|p| words(&book, id, &pages, p)).collect();
    all.sort();
    let mut wanted: Vec<String> = (0..130).filter(|r| *r != 5).flat_map(|r| (0..14).filter(|c| *c != 2).map(move |c| (r * 1000 + c).to_string())).collect();
    wanted.sort();
    assert_eq!(all, wanted);
    assert!(pages.area(1).first.row > 0 && pages.area(1).first.column == 0, "down first");
}

#[test]
fn titles_on_every_page_and_fitted_sheets() {
    let (mut book, id) = table(130, 14);
    book.sheet_mut(id).unwrap().paper.repeat_rows = Some((0, 1));
    let p = pages(&book, id);
    for page in 0..p.count() {
        let column = p.area(page).first.column;
        assert!(words(&book, id, &p, page).contains(&(1000 + column).to_string()), "{page}");
    }
    book.sheet_mut(id).unwrap().paper.fit = Some((1, 0));
    let p = pages(&book, id);
    assert!(p.count() < 4 && p.area(0).last.column == 13, "{}", p.count());
    book.sheet_mut(id).unwrap().paper.fit = Some((1, 1));
    assert_eq!(pages(&book, id).count(), 1);
}

#[test]
fn empty_sheets_and_long_texts() {
    let (mut book, id) = table(0, 0);
    assert_eq!(pages(&book, id).count(), 0);
    book.load_value(id, At::new(0, 0), Value::Text("many words ".repeat(20).into()), StyleId(0));
    // The end of the text is on the next page
    assert_eq!(pages(&book, id).count(), 3);
    book.load_value(id, At::new(400, 300), Value::Number(1.0), StyleId(0));
    let p = pages(&book, id);
    assert!(p.count() < 60, "empty pages: {}", p.count());
    book.sheet_mut(id).unwrap().paper.area = Area::parse("A1:B2");
    assert_eq!(pages(&book, id).count(), 1);
    // One row higher than the paper
    book.sheet_mut(id).unwrap().paper.area = None;
    book.sheet_mut(id).unwrap().row_mut(0).height = Some(12700 * 409);
    book.sheet_mut(id).unwrap().paper.margins = [0.0, 400.0, 0.0, 400.0];
    assert!(pages(&book, id).count() > 0);
}

#[test]
fn pictures_are_on_paper() {
    use libsheet::{chart::Corner, picture::Picture};
    let (mut book, id) = table(0, 0);
    let corner = |row, column| Corner { at: At::new(row, column), right: 0, down: 0 };
    let sheet = book.sheet_mut(id).unwrap();
    sheet.pictures = vec![Picture { name: "Logo".into(), first: corner(2, 1), last: corner(6, 3), stays: Default::default(), crop: [0, 0, 50_000, 0], data: (*b"x").into(), kept: None }];
    let pages = pages(&book, id);
    assert_eq!(pages.count(), 1);
    let bitmap = std::sync::Arc::new(libsheetview::Bitmap { width: 4, height: 2, pixels: vec![1, 2, 3, 4, 5, 6, 7, 8] });
    let shown = libsheetview::Extras { pictures: vec![Some(bitmap)].into(), ..Default::default() };
    let sheet = book.sheet(id).unwrap();
    let ops: Vec<Op> = pages.paint(0, sheet, &book.styles, &Words(sheet), &shown, &Half).into_iter().flat_map(|b| b.ops).collect();
    let found: Vec<_> = ops.iter().filter_map(|op| match op { Op::Picture { whole, clip, bitmap } => Some((whole, clip, bitmap)), _ => None }).collect();
    let [(whole, clip, bitmap)] = found[..] else { panic!("{}", found.len()) };
    // Its right half is cut off, and not in the file
    assert_eq!((whole[0] as i32, whole[1] as i32, whole[2] as i32), (clip.left, clip.top, clip.width()));
    assert_eq!((bitmap.width, bitmap.height, &bitmap.pixels[..]), (2, 2, &[1, 2, 5, 6][..]));
}

/// A help column in the hidden rest of the sheet.
#[test]
fn the_end_of_the_sheet_can_be_hidden() {
    for (across, down) in [(true, false), (false, true), (true, true)] {
        let (mut book, id) = table(6, 6);
        let sheet = book.sheet_mut(id).unwrap();
        if across {
            (4..libsheet::place::COLUMNS).for_each(|c| drop(sheet.columns.insert(c, Column { hidden: true, ..Column::default() })));
        }
        if down {
            (4..libsheet::place::ROWS).for_each(|r| sheet.row_mut(r).hidden = true);
        }
        let pages = pages(&book, id);
        assert_eq!(pages.count(), 1, "{across} {down}");
        assert!(words(&book, id, &pages, 0).contains(&"3003".to_string()));
    }
}
