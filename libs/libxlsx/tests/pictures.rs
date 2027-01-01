//! Pictures: new ones, those of a file, moved and deleted ones.
use libsheet::{chart::Corner, edit::Document, picture::{Picture, Stays}, At, Workbook};
use libxlsx::{read, write, Kind as File};
use std::sync::Arc;

const PNG: &[u8] = b"\x89PNG one";

fn corner(row: u32, column: u32) -> Corner {
    Corner { at: At::new(row, column), right: 9525, down: 19050 }
}
fn picture(name: &str, row: u32, data: &Arc<[u8]>) -> Picture {
    Picture { name: name.into(), first: corner(row, 1), last: corner(row + 4, 3), stays: Default::default(), crop: [0, 25_000, 0, 10_000], data: data.clone(), kept: None }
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

/// The saved book with other texts in its first drawing.
fn changed(changes: &[(&str, &str)]) -> Vec<u8> {
    let (bytes, _) = write(&book(), File::Xlsx).unwrap();
    let old = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let mut new = libopc::Builder::opc();
    new.relate("", "officeDocument", &old.related("", "officeDocument").unwrap().unwrap());
    let drawing = old.related("xl/worksheets/sheet1.xml", "drawing").unwrap().unwrap();
    for name in old.names().filter(|name| !name.ends_with(".rels") && *name != "[Content_Types].xml") {
        let mut data = old.read(name).unwrap();
        if name == drawing {
            let mut text = String::from_utf8(data).unwrap();
            for (from, to) in changes {
                assert!(text.contains(from), "{from} in {text}");
                text = text.replacen(from, to, 1);
            }
            data = text.into_bytes();
        }
        for link in old.relationships(name).unwrap() {
            assert_eq!(new.relate(name, &link.kind, &link.target), link.id);
        }
        new.add(name, old.content_type(name).unwrap(), data);
    }
    new.finish().unwrap()
}

#[test]
fn what_else_a_picture_has() {
    let more = |changes: &[(&str, &str)]| {
        let book = read(&changed(changes)).unwrap().book;
        !book.sheets()[0].pictures[0].kept.as_ref().unwrap().data.is_empty()
    };
    let (end, fill) = ("</xdr:spPr>", "<a:stretch>");
    for harmless in ["<a:ln w=\"9525\"><a:noFill/></a:ln>", "<a:extLst><a:ext uri=\"{1}\"><a16:creationId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" id=\"{2}\"/></a:ext></a:extLst>"] {
        assert!(!more(&[(end, &format!("{harmless}{end}"))]), "{harmless}");
    }
    for seen in ["<a:ln><a:solidFill/></a:ln>", "<a:scene3d/>", "<a:sp3d/>", "<a:effectLst/>"] {
        assert!(more(&[(end, &format!("{seen}{end}"))]), "{seen}");
    }
    assert!(more(&[(fill, "<a:tile/><a:stretch>")]));
    assert!(more(&[("name=\"Logo\"", "name=\"Logo\" descr=\"Our logo\"")]));
}

/// The size stays where the file says so, also after saving.
#[test]
fn anchors_keep_their_kind() {
    let two = |kind: &str| changed(&[("<xdr:twoCellAnchor>", &format!("<xdr:twoCellAnchor editAs=\"{kind}\">"))]);
    let one = changed(&[("<xdr:twoCellAnchor>", "<xdr:oneCellAnchor>"), ("</xdr:twoCellAnchor>", "</xdr:oneCellAnchor>"), ("<xdr:from>", "<xdr:from >"), ("<xdr:to>", "<xdr:ext cx=\"1000000\" cy=\"700000\"/><xdr:to>")]);
    for (bytes, stays) in [(two("twoCell"), Stays::Cells), (two("oneCell"), Stays::Size), (two("absolute"), Stays::Place), (one, Stays::Size)] {
        let book = read(&bytes).unwrap().book;
        let id = book.sheets()[0].id();
        assert_eq!(book.sheets()[0].pictures[0].stays, stays);
        let size = |book: &Workbook| { let s = &book.sheets()[0]; s.distance(&s.pictures[0].first, &s.pictures[0].last) };
        let before = size(&book);
        let mut doc = Document::new(book);
        doc.insert_rows(id, 4, 2).unwrap();
        assert_eq!(size(doc.book()) == before, stays != Stays::Cells, "{stays:?}");
        doc.insert_rows(id, 0, 1).unwrap();
        let (_, again) = saved(doc.book());
        assert_eq!((again.sheets()[0].pictures[0].stays, size(&again)), (stays, size(doc.book())));
    }
}
