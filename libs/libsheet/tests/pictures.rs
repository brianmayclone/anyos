//! What a picture keeps when rows are inserted and deleted.
use libsheet::{chart::Corner, edit::Document, picture::{Picture, Stays}, place::ROWS, At, Workbook};

#[test]
fn cells_size_or_place() {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    let sheet = book.sheet_mut(id).unwrap();
    sheet.usual_height = 1000;
    sheet.row_mut(3).height = Some(5000);
    sheet.row_mut(4).hidden = true;
    let corner = |row, down| Corner { at: At::new(row, 1), right: 0, down };
    let one = Picture { name: String::new(), first: corner(2, 100), last: corner(6, 300), stays: Stays::Cells, crop: [0; 4], data: (*b"x").into(), kept: None };
    assert_eq!(sheet.distance(&one.first, &one.last), (0, 900 + 5000 + 1000 + 300));
    sheet.pictures = [Stays::Cells, Stays::Size, Stays::Place].map(|stays| Picture { stays, ..one.clone() }).into();
    let mut doc = Document::new(book);
    let rows = |doc: &Document| doc.book().sheets()[0].pictures.iter().map(|p| (p.first.at.row, p.first.down, p.last.at.row, p.last.down)).collect::<Vec<_>>();
    // Between both corners
    doc.insert_rows(id, 5, 2).unwrap();
    assert_eq!(rows(&doc), [(2, 100, 8, 300), (2, 100, 6, 300), (2, 100, 6, 300)]);
    // Before them
    doc.insert_rows(id, 0, 1).unwrap();
    assert_eq!(rows(&doc), [(3, 100, 9, 300), (3, 100, 7, 300), (2, 100, 6, 300)]);
    doc.undo().unwrap();
    doc.undo().unwrap();
    assert!(rows(&doc).iter().all(|r| *r == (2, 100, 6, 300)));
}

/// As if every row were looked at, and quick even if none is seen.
#[test]
fn places_far_away() {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    let sheet = book.sheet_mut(id).unwrap();
    sheet.usual_height = 7;
    for (row, height) in [(0, 3), (2, 50), (3, 0), (9, 1)] {
        sheet.row_mut(row).height = Some(height);
    }
    for start in [0, 1, 2, 3, 5, 9, 12] {
        for by in 0..200 {
            let (mut row, mut down) = (start, by);
            while down >= sheet.height(row).max(1) {
                down -= sheet.height(row);
                row += 1;
            }
            let from = Corner { at: At::new(start, 0), right: 0, down: 0 };
            let to = sheet.moved(&from, (0, by));
            assert_eq!((to.at.row, to.down), (row, down), "{start} {by}");
            assert_eq!(sheet.distance(&from, &to).1, by);
        }
    }
    sheet.usual_height = 0;
    for _ in 0..10_000 {
        assert_eq!(sheet.moved(&Corner::default(), (0, 1_000_000)).at.row, ROWS - 1);
    }
}
