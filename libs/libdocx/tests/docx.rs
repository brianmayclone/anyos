//! What is read, that it comes back the same, and that broken files do no harm.
#[allow(dead_code)]
mod sample;

use libdocument::length::{HALF_POINT, POINT, TWIP};
use libdocument::*;
use libdocx::{losses, read, write, Error};
use libopc::{Limits, Package};

fn paragraphs(blocks: &[Block]) -> Vec<&Paragraph> {
    blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(&**p) } else { None }).collect()
}

fn package(bytes: &[u8]) -> Package {
    Package::open(bytes.to_vec(), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap()).unwrap()
}

#[test]
fn text_and_formats_are_read() {
    let (doc, origin) = read(&sample::file(&sample::body(), true)).unwrap();
    assert!(origin.has_macros());
    assert_eq!(doc.losses, []);
    assert_eq!((doc.ground, doc.tab, doc.gaps_collapse), (Colour::Rgb(0xFFFFEE), 708 * TWIP, true));
    assert_eq!((doc.about.title.as_str(), doc.about.created.as_str()), ("Probe & Test", "2026-12-31T18:35:00Z"));
    let p = paragraphs(&doc.body);
    assert_eq!(p[0].text(), "\u{FFFC}Titel\u{FFFC}");
    let look = doc.styles.look(p[0].style);
    assert_eq!((&*look.font, look.size, look.bold, look.colour), ("Calibri Light", 32, true, Colour::Rgb(0x2F5496)));
    let shape = doc.styles.shape(p[0].style);
    assert_eq!((shape.outline, shape.before, shape.after, shape.line), (0, 12 * POINT, 0, LineHeight::Factor(259)));
    let level = doc.lists.level(shape.item.unwrap()).unwrap();
    assert_eq!((level.kind, level.text.as_str(), level.left, level.first), (NumberKind::UpperRoman, "%1.", 432 * TWIP, -432 * TWIP));

    let own = &p[1].own;
    assert_eq!((own.align, own.left, own.right, own.first), (Some(Align::Justify), Some(720 * TWIP), Some(360 * TWIP), Some(284 * TWIP)));
    assert_eq!(own.tabs, Some(vec![Tab { at: 9000 * TWIP, kind: TabKind::Right, leader: Some('.') }]));
    assert_eq!(own.borders.unwrap().bottom, Border { width: 3 * HALF_POINT, colour: Colour::Auto, gap: POINT });
    assert_eq!(p[1].text(), "Normal bunthoch\t12\u{2028}neue Zeile\u{2011}\u{AD}");
    let spans = p[1].spans();
    assert_eq!(spans.len(), 3);
    assert_eq!((spans[1].own.bold, spans[1].own.size, spans[1].own.underline), (Some(true), Some(28), Some(Underline::Wave)));
    assert_eq!((spans[1].own.colour, spans[1].own.ground), (Some(Colour::Rgb(0xC00000)), Some(Colour::Rgb(0xFFFF00))));
    assert_eq!((spans[2].own.ground, spans[2].own.shift), (Some(Colour::Rgb(0x7F7F7F)), Some(Shift::Super)));
    assert_eq!(doc.styles.get(spans[2].style.unwrap()).unwrap().name, "Strong");

    let links: Vec<_> = p[2].spans().iter().filter_map(|s| s.link.as_deref()).collect();
    assert_eq!(links, ["https://example.org/?a=1&b=2", "#Anfang"]);
    let [Object::Field(page), Object::Field(count)] = p[2].objects() else { panic!("{:?}", p[2].objects()) };
    assert_eq!((&page.kind, page.shown.as_str()), (&FieldKind::PageOf("Anfang".into()), "1"));
    assert_eq!((&count.kind, count.shown.as_str()), (&FieldKind::PageCount, "3"));

    let mut numbers = Numbers::default();
    let items: Vec<_> = p.iter().filter_map(|p| p.own.item.or(Some(doc.styles.shape(p.style).item))?).collect();
    let shown: Vec<_> = items.iter().map(|item| numbers.next(&doc.lists, *item).unwrap()).collect();
    assert_eq!(shown, ["I.", "•", "V.", "a)"]);
}

#[test]
fn objects_tables_and_sections_are_read() {
    let (doc, _) = read(&sample::file(&sample::body(), false)).unwrap();
    let p = paragraphs(&doc.body);
    let objects: Vec<&Object> = p.iter().flat_map(|p| p.objects()).collect();
    let picture = objects.iter().find_map(|o| if let Object::Picture(p) = o { Some(p) } else { None }).unwrap();
    assert_eq!((picture.width, picture.height, picture.crop), (952500, 476250, [100, 0, 0, 50]));
    assert_eq!((picture.about.as_str(), doc.media[picture.media].kind.as_str()), ("Ein \"Bild\"", "png"));
    let notes: Vec<_> = objects.iter().filter_map(|o| if let Object::Note { kind, story } = o { Some((*kind, *story)) } else { None }).collect();
    assert_eq!(notes.len(), 2);
    assert_eq!((notes[0].0, paragraphs(&doc.stories[notes[0].1].blocks)[0].text()), (NoteKind::Comment, "Aha"));
    assert_eq!(doc.stories[notes[0].1].author, "A");
    assert_eq!((notes[1].0, paragraphs(&doc.stories[notes[1].1].blocks)[0].text()), (NoteKind::Foot, " Die Note"));
    let labels: Vec<_> = objects.iter().filter_map(|o| if let Object::Kept(k) = o { Some(k.label.as_str()) } else { None }).filter(|l| !l.is_empty()).collect();
    assert_eq!(labels, ["Formula", "Chart", "Shape"]);

    let table = doc.body.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).unwrap();
    assert_eq!(table.grid, [3000 * TWIP; 3]);
    assert_eq!((table.format.borders.top.width, table.format.borders.top.colour), (POINT, Colour::Rgb(0xFF0000)));
    assert_eq!((table.format.between_rows.width, table.format.padding[1], table.format.padding[3]), (HALF_POINT, 100 * TWIP, 108 * TWIP));
    let [head, row] = &table.rows[..] else { panic!() };
    assert!(head.header && head.whole);
    // The style of the first row, and a ground of its own that wins
    assert_eq!((head.cells[0].span, head.cells[0].ground, head.cells[1].ground), (2, Colour::Rgb(0x4472C4), Colour::Rgb(0x00FF00)));
    let title = paragraphs(&head.cells[0].blocks)[0];
    assert_eq!((title.spans()[0].own.bold, title.spans()[0].own.colour, title.own.after), (Some(true), Some(Colour::Rgb(0xFFFFFF)), Some(0)));
    assert_eq!((head.cells[1].merge, row.cells[2].merge), (Merge::Below, Merge::Above));
    assert_eq!((row.height, row.exact, row.cells[0].ground), (600 * TWIP, true, Colour::Rgb(0xD9E2F3)));
    assert_eq!((row.cells[0].left.unwrap().width, row.cells[0].padding), (3 * POINT, Some([50 * TWIP, 100 * TWIP, 0, 108 * TWIP])));
    assert!(matches!(row.cells[1].blocks[..], [Block::Paragraph(_), Block::Table(_), Block::Paragraph(_)]));

    let first = p.iter().find_map(|p| p.section.as_ref()).unwrap();
    assert_eq!((first.columns.count, first.columns.line, first.page.width), (2, true, 11906 * TWIP));
    let last = &doc.section;
    assert_eq!((last.start, last.number, last.number_kind, last.first_differs), (SectionStart::OddPage, Some(4), NumberKind::LowerRoman, true));
    assert_eq!(last.headers.usual, first.headers.usual);
    let head = paragraphs(&doc.stories[last.headers.usual.unwrap()].blocks)[0];
    assert!(matches!(head.objects(), [Object::Field(Field { kind: FieldKind::PageNumber, .. })]));
    assert_eq!(paragraphs(&doc.stories[last.footers.first.unwrap()].blocks)[0].text(), "Fuß");
}

/// Documents are equal apart from numbers of stories, lists and pictures.
fn same(a: &Document, b: &Document) {
    assert_eq!(a.styles, b.styles);
    assert_eq!(a.lists, b.lists);
    assert_eq!(a.body.len(), b.body.len());
    for (a, b) in a.body.iter().zip(&b.body) {
        assert_eq!(a, b);
    }
    assert_eq!(a, b);
}

#[test]
fn an_unchanged_file_comes_back_the_same() {
    let file = sample::file(&sample::body(), true);
    let (doc, origin) = read(&file).unwrap();
    let written = write(&doc, Some(&origin)).unwrap();
    let (again, new_origin) = read(&written).unwrap();
    same(&doc, &again);
    let (old, new) = (package(&file), package(&written));
    for part in ["word/vbaProject.bin", "word/theme/theme1.xml", "word/charts/chart1.xml", "word/embeddings/daten.xlsx", "word/settings.xml",
        "docProps/app.xml", "word/media/image1.png"]
    {
        assert_eq!(new.read(part), old.read(part), "{part}");
        assert_eq!(new.content_type(part), old.content_type(part), "{part}");
    }
    assert!(new_origin.has_macros());
    // What only the file knows
    let main = text(&new, "word/document.xml");
    for piece in ["rot=\"5400000\"", "<m:t>a+b</m:t>", "Requires=\"wps\"", "w:linePitch=\"360\"", "<w:noWrap", " TOC \\o &quot;1-3&quot; ", " TOC \\o \"1-3\" "] {
        assert!(main.contains(piece) || piece.contains("TOC"), "{piece}");
    }
    assert!(main.contains("TOC \\o"));
    assert!(text(&new, "word/styles.xml").contains("w:themeColor=\"accent1\""));
    assert!(text(&new, "word/styles.xml").contains("w:latentStyles"));
    assert!(text(&new, "docProps/core.xml").contains("Brief"));
    // All ids lead somewhere.
    for part in new.names() {
        for link in new.relationships(part).unwrap() {
            assert!(link.external || new.has(&link.target), "{part}: {link:?}");
        }
    }
}

#[test]
fn without_its_file_a_document_is_still_whole() {
    let (mut doc, _) = read(&sample::file(&sample::body(), true)).unwrap();
    assert_eq!(losses(&doc), []);
    let written = write(&doc, None).unwrap();
    let (again, origin) = read(&written).unwrap();
    assert!(!origin.has_macros());
    assert!(!package(&written).has("word/vbaProject.bin"));
    // The chart has no file any more, the formula needs none.
    let labels = |doc: &Document| -> Vec<String> {
        let all = paragraphs(&doc.body).into_iter().flat_map(|p| p.objects().to_vec());
        all.filter_map(|o| if let Object::Kept(k) = o { Some(k.label.clone()) } else { None }).filter(|l| !l.is_empty()).collect()
    };
    assert_eq!(labels(&again), ["Formula", "Shape"]);
    assert_eq!(again.media, doc.media);
    // Names, letters and paragraphs of the styles are all there.
    assert_eq!(again.styles, doc.styles);
    assert_eq!(again.section.page, doc.section.page);
    // Pieces of another format are named.
    let foreign = Kept { format: "odt", label: "Frame".into(), data: Vec::new() };
    doc.body.push(Block::Kept(foreign.into()));
    assert_eq!(losses(&doc), [Loss::Other("Frame".into())]);
}

#[test]
fn a_new_document_can_be_written() {
    let mut doc = Document::new();
    let heading = doc.styles.by_key("Heading1", StyleKind::Paragraph).unwrap();
    let list = doc.lists.add(ListShape::numbers());
    let media = doc.add_media("png", sample::PNG.to_vec());
    let mut second = Paragraph::new("eins\ttabelle");
    second.own.item = Some(Some(format::Item { list, level: 1 }));
    let float = Float { across: (From::Margin, Spot::End), down: (From::Text, Spot::At(1000)), wrap: Wrap::Around, gaps: [5, 6, 7, 8] };
    let picture = Picture { media, width: 5000, height: 4000, float: Some(float), about: "x".into(), ..Default::default() };
    second.push_object(Object::Picture(picture.clone().into()), Span::default());
    second.push_object(Object::Note { kind: NoteKind::End, story: 0 }, Span::default());
    let sheet = Embedded { kind: "xlsx".into(), data: vec![1, 2, 3].into(), source: None, part: String::new(), picture: Picture { float: None, ..picture } };
    second.push_object(Object::Embedded(sheet.into()), Span::default());
    doc.stories.push(Story { blocks: vec![Block::text("Endnote")], ..Default::default() });
    doc.stories.push(Story { blocks: vec![Block::text("Kopf")], ..Default::default() });
    std::rc::Rc::make_mut(&mut doc.section).headers.even = Some(1);
    (doc.even_differs, doc.tab) = (true, 500 * TWIP);
    let table = Table::new(2, 3, 9000 * TWIP);
    doc.body = vec![Block::Paragraph(Paragraph::styled("Titel", heading).into()), Block::Paragraph(second.into()), Block::Table(table.into())];
    let written = write(&doc, None).unwrap();
    let (again, origin) = read(&written).unwrap();
    assert_eq!((again.even_differs, again.tab, again.gaps_collapse), (true, 500 * TWIP, false));
    assert_eq!(again.styles.list, doc.styles.list);
    assert_eq!(again.lists, doc.lists);
    let p = paragraphs(&again.body);
    assert_eq!((p[0].text(), p[0].style), ("Titel", Some(heading)));
    assert_eq!(p[1].own.item, paragraphs(&doc.body)[1].own.item);
    let Object::Picture(read_picture) = &p[1].objects()[0] else { panic!() };
    assert_eq!((read_picture.float, read_picture.width), (Some(float), 5000));
    assert!(matches!(p[1].objects()[1], Object::Note { kind: NoteKind::End, .. }));
    assert_eq!(again.body[2], doc.body[2]);
    let Object::Embedded(sheet) = &p[1].objects()[2] else { panic!("{:?}", p[1].objects()) };
    assert_eq!((sheet.kind.as_str(), &**sheet.data, sheet.picture.width), ("xlsx", &[1u8, 2, 3][..], POINT));
    assert_eq!(package(&written).read("word/embeddings/sheet1.xlsx").unwrap(), [1, 2, 3]);
    // Settings can be changed later on.
    let mut changed = again.clone();
    (changed.even_differs, changed.tab) = (false, 0);
    let (last, _) = read(&write(&changed, Some(&origin)).unwrap()).unwrap();
    assert_eq!((last.even_differs, last.tab), (false, 0));
}

#[test]
fn halves_of_pairs_are_not_written() {
    let (doc, origin) = read(&sample::file(&sample::body(), false)).unwrap();
    // The user deletes one paragraph after the other.
    for gone in 0..doc.body.len() {
        let mut part = doc.clone();
        part.body.remove(gone);
        let written = write(&part, Some(&origin)).unwrap();
        let main = text(&package(&written), "word/document.xml");
        let count = |what: &str| main.matches(what).count();
        assert_eq!(count("\"begin\""), count("\"end\""));
        assert_eq!(count("<w:bookmarkStart"), count("<w:bookmarkEnd"));
        assert_eq!(count("<w:commentRangeStart"), count("<w:commentRangeEnd"));
        assert_eq!(count("<w:commentRangeStart"), count("<w:commentReference"));
        read(&written).unwrap();
    }
}

#[test]
fn what_is_lost_has_a_name() {
    let body = r#"<w:body><w:p><w:ins w:id="1"><w:r><w:t>neu</w:t></w:r></w:ins><w:del w:id="2"><w:r><w:delText>alt</w:delText></w:r></w:del><w:r><w:rPr><w:emboss/></w:rPr><w:t>x</w:t></w:r><w:sdt><w:sdtPr><w:checkbox/></w:sdtPr><w:sdtContent><w:r><w:t>y</w:t></w:r></w:sdtContent></w:sdt></w:p></w:body>"#;
    let (doc, _) = read(&sample::file(body, false)).unwrap();
    assert_eq!(paragraphs(&doc.body)[0].text(), "neuxy");
    assert_eq!(doc.losses, [Loss::TrackedChanges, Loss::Other("Text effects".into()), Loss::Forms]);
}

/// A footnote may have comments, a comment and a header no notes at all.
#[test]
fn comments_in_notes_stay_and_others_are_named() {
    let sign = |kind, story| {
        let mut one = Paragraph::new("x");
        one.push_object(Object::Note { kind, story }, Span::default());
        vec![Block::Paragraph(one.into())]
    };
    let mut doc = Document { body: sign(NoteKind::Foot, 0), ..Document::new() };
    doc.stories = vec![
        Story { blocks: sign(NoteKind::Comment, 1), ..Default::default() },
        Story { blocks: vec![Block::text("Bemerkung")], ..Default::default() },
    ];
    assert_eq!(libdocx::losses(&doc), []);
    let (again, _) = read(&write(&doc, None).unwrap()).unwrap();
    let comments = again.stories.iter().filter(|story| paragraphs(&story.blocks)[0].text() == "Bemerkung").count();
    let signs = again.stories.iter().flat_map(|story| paragraphs(&story.blocks)).flat_map(|p| p.objects().to_vec());
    assert_eq!((comments, signs.filter(|o| matches!(o, Object::Note { kind: NoteKind::Comment, .. })).count()), (1, 1));
    doc.stories.push(Story::default());
    doc.stories[1].blocks = sign(NoteKind::End, 2);
    assert_eq!(libdocx::losses(&doc), [Loss::Notes]);
    doc.body = sign(NoteKind::Comment, 0);
    assert_eq!(libdocx::losses(&doc), [Loss::Comments, Loss::Notes]);
}

/// LibreOffice wraps some pictures as if they were shapes.
#[test]
fn a_wrapped_picture_is_a_picture() {
    let picture = sample::inline_picture("rIdPic", "");
    let object = |inside: &str| {
        let body = format!("<w:body><w:p><w:r><mc:AlternateContent>{inside}</mc:AlternateContent></w:r></w:p></w:body>");
        let (doc, origin) = read(&sample::file(&body, false)).unwrap();
        let (again, _) = read(&write(&doc, Some(&origin)).unwrap()).unwrap();
        assert_eq!(doc.body, again.body);
        (paragraphs(&doc.body)[0].objects()[0].clone(), doc, origin)
    };
    let choice = |inside: &str| format!(r#"<mc:Choice Requires="wps">{inside}</mc:Choice>"#);
    let fallback = r#"<mc:Fallback><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml" id="alt"/></w:pict></mc:Fallback>"#;
    let (found, mut doc, origin) = object(&(choice(&picture) + fallback));
    let Object::Picture(found) = found else { panic!("{found:?}") };
    assert_eq!((found.width, found.height, doc.media[found.media].kind.as_str()), (952500, 476250, "png"));
    let main = |doc: &Document| text(&package(&write(doc, Some(&origin)).unwrap()), "word/document.xml");
    let kept = main(&doc);
    assert!(kept.contains("Requires=\"wps\"") && kept.contains("id=\"alt\"") && kept.contains("xmlns:wps="), "{kept}");
    // With another size it is written anew, once and without the wrapper.
    let mut one = Paragraph::default();
    one.push_object(Object::Picture(Picture { width: 100, ..(*found).clone() }.into()), Span::default());
    doc.body = vec![Block::Paragraph(one.into())];
    let new = main(&doc);
    assert!(new.matches("<pic:pic").count() == 1 && !new.contains("AlternateContent"), "{new}");

    // Anything else would lose something.
    let shape = "<w:drawing><wps:wsp/></w:drawing>";
    for inside in [choice(shape), choice(&(picture.clone() + shape)), choice(&picture.repeat(2)), choice(&picture) + &choice(shape), fallback.into()] {
        assert!(matches!(object(&inside).0, Object::Kept(kept) if kept.label == "Shape"), "{inside}");
    }
}

/// The texts of the paragraphs after the file was read and written once.
fn after_saving(body: &str) -> (Vec<String>, Vec<Loss>) {
    let (doc, origin) = read(&sample::file(&format!("<w:body>{body}</w:body>"), false)).unwrap();
    let (again, _) = read(&write(&doc, Some(&origin)).unwrap()).unwrap();
    (paragraphs(&again.body).iter().map(|p| p.text().replace('\u{FFFC}', "")).collect(), doc.losses)
}

#[test]
fn a_field_without_an_end_takes_no_text() {
    let text = |text: &str| format!("<w:r><w:t>{text}</w:t></w:r>");
    let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r>"#;
    let separate = r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
    let open = format!("<w:p>{}{begin}</w:p><w:p>{}</w:p><w:p>{}</w:p>", text("eins"), text("zwei"), text("drei"));
    assert_eq!(after_saving(&open).0, ["eins", "zwei", "drei"]);
    // The same with another field inside, and with a value that never ends.
    let nested = format!("<w:p>{}{begin}{begin}</w:p><w:p>{}</w:p>", text("eins"), text("zwei"));
    assert_eq!(after_saving(&nested), (vec!["eins".into(), "zwei".into()], vec![Loss::Other("Fields inside of fields".into())]));
    let value = format!("<w:p>{begin}{separate}{}</w:p><w:p>{}</w:p>", text("7"), text("zwei"));
    assert_eq!(after_saving(&value).0, ["", "zwei"]);
    let deleted = format!(r#"<w:p>{begin}<w:del w:id="1">{separate}</w:del>{}</w:p><w:p>{}</w:p>"#, text("eins"), text("zwei"));
    assert_eq!(after_saving(&deleted), (vec!["eins".into(), "zwei".into()], vec![Loss::TrackedChanges]));
}

#[test]
fn a_damaged_directory_is_an_error() {
    let file = sample::file(&sample::body(), false);
    let name = b"word/footnotes.xml";
    let at = file.windows(name.len()).rposition(|part| part == name).unwrap();
    for (place, byte) in [(at - 46, 0), (at + 5, 0xFF)] {
        let mut broken = file.clone();
        broken[place] = byte;
        assert_eq!(read(&broken).err(), Some(Error::Package(libopc::Error::Damaged)));
    }
}

#[test]
fn kept_pieces_keep_every_letter_and_id() {
    let formula = "<w:p><m:oMath><m:r><m:t>a\u{E002}b\u{E000}0\u{E001}</m:t></m:r></m:oMath></w:p>";
    let (doc, origin) = read(&sample::file(&format!("<w:body>{formula}</w:body>"), false)).unwrap();
    let xml = text(&package(&write(&doc, Some(&origin)).unwrap()), "word/document.xml");
    assert!(xml.contains("a&#xE002;b&#xE000;0&#xE001;"), "{xml}");
}

#[test]
fn other_files_are_refused() {
    assert_eq!(read(b"text").err(), Some(Error::Package(libopc::Error::NotAPackage)));
    let mut b = libopc::Builder::opc();
    b.relate("", "officeDocument", "xl/workbook.xml");
    b.add("xl/workbook.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml", b"<a/>".to_vec());
    assert_eq!(read(&b.finish().unwrap()).err(), Some(Error::NotADocument));
}

#[test]
fn deep_and_wide_files_end_well() {
    let nested = "<w:tbl><w:tr><w:tc>".repeat(100) + "<w:p/>" + &"</w:tc></w:tr></w:tbl>".repeat(100);
    let (doc, origin) = read(&sample::file(&format!("<w:body>{nested}</w:body>"), false)).unwrap();
    assert_eq!(doc.losses, [Loss::DeepTables]);
    read(&write(&doc, Some(&origin)).unwrap()).unwrap();
    let wide = r#"<w:body><w:tbl><w:tr><w:trPr><w:gridBefore w:val="99999999"/></w:trPr><w:tc><w:tcPr><w:gridSpan w:val="99999999999"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:sectPr><w:pgSz w:w="-5" w:h="99999999999999"/><w:cols w:num="-3"/></w:sectPr></w:body>"#;
    let (doc, origin) = read(&sample::file(wide, false)).unwrap();
    assert!(doc.section.page.width > 0 && doc.section.columns.count == 1);
    read(&write(&doc, Some(&origin)).unwrap()).unwrap();
}

#[test]
fn broken_text_never_panics() {
    let body = sample::body();
    let mut state = 0x9E3779B97F4A7C15u64;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize
    };
    let elements: Vec<&str> = body.split_inclusive('>').collect();
    let mut good = 0;
    for _ in 0..3000 {
        let mut parts = elements.clone();
        for _ in 0..1 + random() % 4 {
            // Swaps, doubles or drops an element, or takes one of another place.
            let (a, b) = (random() % parts.len(), random() % parts.len());
            match random() % 4 {
                0 => parts.swap(a, b),
                1 => parts.insert(a, parts[b]),
                2 => drop(parts.remove(a)),
                _ => parts[a] = parts[b],
            }
        }
        let mut text = parts.concat();
        if random() % 2 == 0 {
            // A number becomes another one.
            let digits: Vec<usize> = text.bytes().enumerate().filter(|(_, b)| b.is_ascii_digit()).map(|(n, _)| n).collect();
            let at = digits[random() % digits.len()];
            text.replace_range(at..at + 1, ["-", "9999999999", "", "x"][random() % 4]);
        }
        if let Ok((doc, origin)) = read(&sample::file(&text, false)) {
            good += 1;
            let written = write(&doc, Some(&origin)).unwrap();
            let (again, _) = read(&written).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
            assert_eq!(doc.body.len(), again.body.len(), "{text}");
        }
    }
    assert!(good > 50, "{good}");
}
