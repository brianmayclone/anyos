// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! `sample.doc` is the sample of libdocx, saved as DOC by LibreOffice. `pictures.doc` comes
//! from it too: one picture in the line, then one with text around it.

use libdocument::length::{twips, POINT};
use libdocument::*;
use libmsdoc::{read, Error};

const SAMPLE: &[u8] = include_bytes!("sample.doc");

fn paragraphs(blocks: &[Block]) -> Vec<&Paragraph> {
    blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(&**p) } else { None }).collect()
}

/// All text, with that of tables and stories
fn all_text(doc: &Document) -> String {
    fn put(blocks: &[Block], out: &mut String) {
        for block in blocks {
            match block {
                Block::Paragraph(one) => {
                    assert!(one.is_sound());
                    *out += &one.text().replace('\u{FFFC}', "");
                    out.push('|');
                }
                Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| put(&cell.blocks, out)),
                Block::Kept(_) => {}
            }
        }
    }
    let mut out = String::new();
    put(&doc.body, &mut out);
    doc.stories.iter().for_each(|story| put(&story.blocks, &mut out));
    out
}

#[test]
fn text_and_formats_are_read() {
    let doc = read(SAMPLE).unwrap();
    assert_eq!(doc.about.title, "Probe & Test");
    let p = paragraphs(&doc.body);
    let title = p[0];
    assert_eq!(doc.styles.get(title.style.unwrap()).unwrap().name, "heading 1");
    assert_eq!(doc.styles.shape(title.style).outline, 0);
    assert!(title.objects().iter().any(|object| matches!(object, Object::BookmarkStart(name) if &**name == "Anfang")));
    let item = title.own.item.flatten().unwrap();
    assert_eq!((doc.lists.level(item).unwrap().kind, item.level), (NumberKind::UpperRoman, 0));

    assert_eq!(p[1].text(), "Normal bunthoch\t12\u{2028}neue Zeile\u{2011}\u{AD}");
    let spans = p[1].spans();
    assert_eq!((spans[1].own.bold, spans[1].own.italic, spans[1].own.ground), (Some(true), Some(true), Some(Colour::Rgb(0xFFFF00))));
    assert_eq!(p[1].own.left, Some(twips(720)));
    assert_eq!(p[2].spans()[1].link.as_deref(), Some("https://example.org/?a=1&b=2"));
    assert!(p[2].spans().iter().any(|span| span.link.as_deref() == Some("#Anfang")));
    let fields: Vec<_> = p[2].objects().iter().filter_map(|o| if let Object::Field(f) = o { Some(&f.kind) } else { None }).collect();
    assert_eq!(fields, [&FieldKind::PageOf("Anfang".into()), &FieldKind::PageCount]);
    assert!(all_text(&doc).contains("Titel|noch einer|"));
}

#[test]
fn tables_pages_pictures_and_notes_are_read() {
    let doc = read(SAMPLE).unwrap();
    let table = doc.body.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).unwrap();
    assert_eq!((table.grid.len(), table.rows.len()), (3, 2));
    assert_eq!((table.rows[0].cells[0].ground, table.rows[0].header), (Colour::Rgb(0x4472C4), true));
    let inner = table.rows[1].cells.iter().flat_map(|cell| &cell.blocks).find_map(|b| if let Block::Table(t) = b { Some(t) } else { None });
    assert_eq!(paragraphs(&inner.unwrap().rows[0].cells[0].blocks)[0].text(), "innen");

    let first = paragraphs(&doc.body).into_iter().find_map(|p| p.section.clone()).unwrap();
    assert_eq!((first.columns.count, first.columns.line), (2, true));
    let head = &doc.stories[first.headers.usual.unwrap()];
    assert!(paragraphs(&head.blocks)[0].text().starts_with("Seite "));
    assert_eq!((doc.section.start, doc.section.number, doc.section.number_kind), (SectionStart::OddPage, Some(4), NumberKind::LowerRoman));
    assert!(doc.section.page.width > doc.section.page.height && doc.even_differs);

    let objects: Vec<&Object> = paragraphs(&doc.body).into_iter().flat_map(|p| p.objects()).collect();
    let picture = objects.iter().find_map(|o| if let Object::Picture(p) = o { (p.height == 75 * POINT).then_some(p) } else { None }).unwrap();
    assert_eq!((doc.media[picture.media].kind.as_str(), picture.float), ("png", None));
    let note = |wanted| objects.iter().find_map(|o| if let Object::Note { kind, story } = o { (*kind == wanted).then_some(&doc.stories[*story]) } else { None });
    assert_eq!(paragraphs(&note(NoteKind::Foot).unwrap().blocks)[0].text().trim(), "Die Note");
    assert_eq!(paragraphs(&note(NoteKind::Comment).unwrap().blocks)[0].text(), "Aha");
    assert_eq!(doc.losses, [Loss::Other("Embedded objects".into())]);
}

/// In the line it is a `SHAPE` field with an anchor and an empty picture.
#[test]
fn pictures_in_the_line_do_not_float() {
    let doc = read(include_bytes!("pictures.doc")).unwrap();
    let all = paragraphs(&doc.body);
    assert_eq!(all.iter().map(|p| p.text()).collect::<Vec<_>>(), ["vor \u{FFFC} nach", "\u{FFFC}daneben", "Ende"]);
    let floats = all.iter().flat_map(|p| p.objects()).map(|object| if let Object::Picture(p) = object { p.float.is_some() } else { panic!("{object:?}") });
    assert_eq!(floats.collect::<Vec<_>>(), [false, true]);
    assert_eq!(doc.losses, []);
}

#[test]
fn it_can_be_saved_as_docx() {
    let doc = read(SAMPLE).unwrap();
    let (again, _) = libdocx::read(&libdocx::write(&doc, None).unwrap()).unwrap();
    // Headers and notes come in another order.
    let sorted = |doc: &Document| {
        let text = all_text(doc);
        let mut lines: Vec<String> = text.split('|').filter(|line| !line.is_empty()).map(String::from).collect();
        lines.sort();
        lines
    };
    assert_eq!(sorted(&again), sorted(&doc));
}

#[test]
fn other_files_are_refused() {
    let place = SAMPLE.windows(2).position(|b| b == [0xEC, 0xA5]).unwrap();
    let changed = |at: usize, bytes: [u8; 2]| {
        let mut file = SAMPLE.to_vec();
        file[place + at..place + at + 2].copy_from_slice(&bytes);
        read(&file).err()
    };
    assert_eq!(changed(0, [0, 0]), Some(Error::NotADocument));
    assert_eq!(changed(0, [0xDC, 0xA5]), Some(Error::TooOld));
    assert_eq!(changed(2, [0x65, 0]), Some(Error::TooOld));
    assert_eq!(changed(10, [0, 0x13]), Some(Error::Encrypted));
    assert!(matches!(read(b"PK"), Err(Error::Container(_))));
}

/// Changes bytes of the streams at random, more often those of the header.
fn broken(seed: u64, count: usize) {
    let mut state = seed;
    let mut next = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit as u64) as usize
    };
    for _ in 0..count {
        let mut file = SAMPLE.to_vec();
        for _ in 0..1 + next(12) {
            let at = 512 + if next(3) == 0 { next(2048) } else { next(SAMPLE.len() - 512) };
            file[at] = match next(4) {
                0 => 0,
                1 => 0xFF,
                _ => next(256) as u8,
            };
        }
        if let Ok(doc) = read(&file) {
            all_text(&doc);
            libdocx::write(&doc, None).unwrap();
        }
    }
}

#[test]
fn broken_files_do_no_harm_1() {
    broken(0x9E37_79B9_7F4A_7C15, 6000);
}

#[test]
fn broken_files_do_no_harm_2() {
    broken(0xD1B5_4A32_D192_ED03, 6000);
}

#[test]
fn broken_files_do_no_harm_3() {
    broken(0x94D0_49BB_1331_11EB, 6000);
}
