//! Pictures: new ones, those of a file, moved and deleted ones.
use libsheet::{chart::Corner, edit::Document, picture::Picture, At, Workbook};
use libods::{read, write, Kind as File};
use std::sync::Arc;

const PNG: &[u8] = b"\x89PNG one";

fn corner(row: u32, column: u32) -> Corner {
    Corner { at: At::new(row, column), right: 9525, down: 19050 }
}
fn picture(name: &str, row: u32, data: &Arc<[u8]>) -> Picture {
    Picture { name: name.into(), first: corner(row, 1), last: corner(row + 4, 3), stays: Default::default(), crop: [0; 4], data: data.clone(), kept: None }
}
/// Two sheets, three pictures, two files.
fn book() -> Workbook {
    let mut book = Workbook::new();
    let (logo, photo): (Arc<[u8]>, Arc<[u8]>) = (PNG.into(), (*b"\xFF\xD8\xFF photo").into());
    let (one, two) = (book.add_sheet("Eins").unwrap(), book.add_sheet("Zwei").unwrap());
    book.sheet_mut(one).unwrap().pictures = vec![picture("Logo", 2, &logo), picture("Foto & mehr", 10, &photo)];
    // Only with heights of their own the other corner can be in a cell
    (0..20).for_each(|row| book.sheet_mut(one).unwrap().row_mut(row).height = Some(190_500));
    book.sheet_mut(two).unwrap().pictures = vec![picture("Logo", 2, &logo)];
    book
}
type Seen = Vec<Vec<(String, Corner, Corner, [u32; 4], Vec<u8>)>>;
fn seen(book: &Workbook) -> Seen {
    book.sheets().iter().map(|s| s.pictures.iter().map(|p| (p.name.clone(), p.first, p.last, p.crop, p.data.to_vec())).collect()).collect()
}
fn saved(book: &Workbook) -> (Vec<u8>, Workbook) {
    let (bytes, losses) = write(book, File::Ods).unwrap();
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
    assert_eq!(package.names().filter(|n| n.starts_with("Pictures/")).count(), 2, "the logo is there once");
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
    assert_eq!(libopc::Package::open(bytes, &libopc::Limits::default()).unwrap().names().filter(|n| n.starts_with("Pictures/")).count(), 2, "the other sheet still has it");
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
    let (bytes, losses) = write(&book, File::Ods).unwrap();
    assert_eq!(losses.iter().map(|l| (l.key, l.sheet)).collect::<Vec<_>>(), [("part", Some(id))]);
    assert_eq!(seen(&read(&bytes).unwrap().book)[1], []);
}

/// The saved book with another text in its content, and with more files.
fn changed(from: &str, to: &str, more: &[(&str, Vec<u8>)]) -> libods::Read {
    let (bytes, _) = write(&book(), File::Ods).unwrap();
    let old = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let mut new = libopc::Builder::odf("application/vnd.oasis.opendocument.spreadsheet", "1.3");
    for name in old.names().filter(|name| *name != "mimetype" && !name.starts_with("META-INF/")) {
        let mut data = old.read(name).unwrap();
        if name == "content.xml" {
            let text = String::from_utf8(data).unwrap();
            assert!(text.contains(from), "{text}");
            data = text.replacen(from, to, 1).into_bytes();
        }
        new.add(name, old.content_type(name).unwrap_or("text/xml"), data);
    }
    for (name, data) in more {
        new.add(name, "image/svg+xml", data.clone());
    }
    read(&new.finish().unwrap()).unwrap()
}

#[test]
fn what_is_not_taken_over_is_named() {
    let keys = |read: &libods::Read| read.losses.iter().map(|l| l.key).collect::<Vec<_>>();
    let image = "<draw:image";
    assert_eq!(keys(&changed(image, image, &[])), [] as [&str; 0]);
    // As LibreOffice saves SVG
    let svg = changed(image, "<draw:image xlink:href=\"Pictures/a.svg\"/><draw:image", &[("Pictures/a.svg", b"<svg/>".to_vec())]);
    assert_eq!((keys(&svg), svg.book.sheets()[0].pictures.len()), (vec!["part"], 2));
    assert_eq!(&*svg.book.sheets()[0].pictures[0].data, PNG);
    for more in ["<svg:title>Logo</svg:title>", "<svg:desc>Logo</svg:desc>"] {
        assert_eq!(keys(&changed(image, &format!("{more}{image}"), &[])), ["part"], "{more}");
    }
    let style = "</office:automatic-styles>";
    for (look, lost) in [("draw:image-opacity=\"50%\"", true), ("draw:luminance=\"20%\"", true), ("draw:stroke=\"none\" draw:luminance=\"0%\" draw:image-opacity=\"100%\" draw:color-mode=\"standard\" style:mirror=\"none\" fo:clip=\"rect(0cm, 0cm, 0cm, 0cm)\"", false)] {
        let (bytes, _) = write(&book(), File::Ods).unwrap();
        let text = String::from_utf8(libopc::Package::open(bytes, &libopc::Limits::default()).unwrap().read("content.xml").unwrap()).unwrap();
        let new = text.replacen(style, &format!("<style:style style:name=\"grX\" style:family=\"graphic\"><style:graphic-properties {look}/></style:style>{style}"), 1).replacen("draw:style-name=\"chart\"", "draw:style-name=\"grX\"", 1);
        assert_eq!(keys(&changed(&text, &new, &[])), if lost { vec!["part"] } else { vec![] }, "{look}");
    }
}

/// A file that is no picture is unpacked once, not for each of its frames.
#[test]
fn many_frames_of_one_bad_file() {
    let frame = "<draw:frame svg:width=\"1cm\" svg:height=\"1cm\"><draw:image xlink:href=\"Pictures/bad\"/></draw:frame>";
    let time = std::time::Instant::now();
    let read = changed("<draw:frame", &format!("{}<draw:frame", frame.repeat(2000)), &[("Pictures/bad", vec![0; 8 << 20])]);
    assert_eq!(read.losses.iter().map(|l| l.key).collect::<Vec<_>>(), ["drawing"]);
    assert!(time.elapsed().as_secs() < 20, "{:?}", time.elapsed());
}
