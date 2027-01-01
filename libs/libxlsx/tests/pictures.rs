//! Pictures: new ones, those of a file, moved and deleted ones.
use libsheet::{chart::Corner, edit::Document, picture::Picture, At, Workbook};
use libxlsx::{read, write, Kind as File};
use std::sync::Arc;

const PNG: &[u8] = b"\x89PNG one";

fn corner(row: u32, column: u32) -> Corner {
    Corner { at: At::new(row, column), right: 9525, down: 19050 }
}
fn picture(name: &str, row: u32, data: &Arc<[u8]>) -> Picture {
    Picture { name: name.into(), first: corner(row, 1), last: corner(row + 4, 3), crop: [0, 25_000, 0, 10_000], data: data.clone(), kept: None }
}
/// Two sheets, three pictures, two files.
fn book() -> Workbook {
    let mut book = Workbook::new();
    let (logo, photo): (Arc<[u8]>, Arc<[u8]>) = (PNG.into(), (*b"\xFF\xD8\xFF photo").into());
    let (one, two) = (book.add_sheet("Eins").unwrap(), book.add_sheet("Zwei").unwrap());
    book.sheet_mut(one).unwrap().pictures = vec![picture("Logo", 2, &logo), picture("Foto & mehr", 10, &photo)];
    book.sheet_mut(two).unwrap().pictures = vec![picture("Logo", 2, &logo)];
    book
}
type Seen = Vec<Vec<(String, Corner, Corner, [u32; 4], Vec<u8>)>>;
fn seen(book: &Workbook) -> Seen {
    book.sheets().iter().map(|s| s.pictures.iter().map(|p| (p.name.clone(), p.first, p.last, p.crop, p.data.to_vec())).collect()).collect()
}
fn saved(book: &Workbook) -> (Vec<u8>, Workbook) {
    let (bytes, losses) = write(book, File::Xlsx).unwrap();
    assert_eq!(losses, []);
    let again = read(&bytes).unwrap();
    assert_eq!(again.losses, []);
    assert_eq!(seen(&again.book), seen(book));
    (bytes, again.book)
}

#[test]
fn new_ones_survive() {
    let (bytes, book) = saved(&book());
    let package = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    assert_eq!(package.names().filter(|n| n.contains("image")).count(), 2, "the logo is there once");
    assert!(Arc::ptr_eq(&book.sheets()[0].pictures[0].data, &book.sheets()[1].pictures[0].data));
    // And as originals
    saved(&saved(&book).1);
}

#[test]
fn they_follow_the_rows_and_can_go() {
    let (_, book) = saved(&book());
    let id = book.sheets()[0].id();
    let mut doc = Document::new(book);
    doc.insert_rows(id, 5, 3).unwrap();
    doc.insert_columns(id, 0, 1).unwrap();
    let places = |book: &Workbook| book.sheets()[0].pictures.iter().map(|p| (p.first.at, p.last.at)).collect::<Vec<_>>();
    assert_eq!(places(doc.book()), [(At::new(2, 2), At::new(9, 4)), (At::new(13, 2), At::new(17, 4))]);
    let (_, mut moved) = saved(doc.book());
    moved.sheet_mut(id).unwrap().pictures.remove(0);
    let (bytes, _) = saved(&moved);
    assert_eq!(libopc::Package::open(bytes, &libopc::Limits::default()).unwrap().names().filter(|n| n.contains("image")).count(), 2, "the other sheet still has it");
    doc.undo().unwrap();
    doc.undo().unwrap();
    assert_eq!(places(doc.book())[1], (At::new(10, 1), At::new(14, 3)));
    saved(doc.book());
}

/// Nothing is fetched from outside, and damaged files of pictures are kept as they are.
#[test]
fn unknown_files() {
    let mut book = book();
    let id = book.sheets()[1].id();
    book.sheet_mut(id).unwrap().pictures[0].data = (*b"<svg/>").into();
    let (bytes, losses) = write(&book, File::Xlsx).unwrap();
    assert_eq!(losses.iter().map(|l| (l.key, l.sheet)).collect::<Vec<_>>(), [("part", Some(id))]);
    assert_eq!(seen(&read(&bytes).unwrap().book)[1], []);
}
