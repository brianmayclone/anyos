//! What is read, that it comes back the same, and that broken files do no harm.
#[allow(dead_code)]
mod sample;

use libdocument::length::{CENTIMETRE, POINT};
use libdocument::*;
use libodt::{losses, read, write, Error};
use libopc::{Limits, Package};

fn paragraphs(blocks: &[Block]) -> Vec<&Paragraph> {
    blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(&**p) } else { None }).collect()
}

fn text(bytes: &[u8], part: &str) -> String {
    String::from_utf8(Package::open(bytes.to_vec(), &Limits::default()).unwrap().read(part).unwrap()).unwrap()
}

/// Compares block by block, so that a difference can be seen.
fn assert_same(a: &Document, b: &Document) {
    for (number, (a, b)) in a.body.iter().zip(&b.body).enumerate() {
        assert_eq!(a, b, "block {number}");
    }
    assert_eq!(a.body.len(), b.body.len());
    assert_eq!(a.styles, b.styles);
    assert_eq!(a.lists, b.lists);
    assert_eq!(a.stories, b.stories);
    assert_eq!(a.media, b.media);
    assert_eq!((&a.section, &a.about, a.even_differs, a.gaps_collapse, a.tab, a.ground), (&b.section, &b.about, b.even_differs, b.gaps_collapse, b.tab, b.ground));
}

/// Reads and writes once. Gives the document, the new one, and the new text as XML.
fn again(body: &str) -> (Document, Document, String) {
    let (doc, origin) = read(&sample::file(body)).unwrap();
    let bytes = write(&doc, Some(&origin)).unwrap();
    let (new, _) = read(&bytes).unwrap();
    // Lists that the text does not use do not go to the file.
    assert_eq!((&doc.body, &doc.stories, &doc.section), (&new.body, &new.stories, &new.section));
    // Kept pieces name their namespaces again.
    let mut xml = text(&bytes, "content.xml");
    let root = xml.find("<office:body>").unwrap();
    while let Some(at) = xml[root..].find(" xmlns:").map(|at| root + at) {
        let end = at + xml[at..].match_indices('"').nth(1).unwrap().0 + 1;
        xml.replace_range(at..end, "");
    }
    (doc, new, xml)
}

#[test]
fn hidden_text_of_joined_cells_stays() {
    let table = |rows: &str| format!(r#"<table:table table:name="T"><table:title>Titel</table:title><table:table-column table:number-columns-repeated="3"/>{rows}</table:table><text:p>nach</text:p>"#);
    let covered = |text: &str| format!("<table:covered-table-cell><text:p>{text}</text:p></table:covered-table-cell>");
    let beside = format!(r#"<table:table-row><table:table-cell table:number-columns-spanned="3"><text:p>oben</text:p></table:table-cell>{}{}</table:table-row>"#, covered("eins"), covered("zwei"));
    let xml = again(&table(&beside)).2;
    assert!(xml.contains(&format!("{}{}", covered("eins"), covered("zwei"))) && xml.contains("<table:title>Titel</table:title>"), "{xml}");
    let cell = "<table:table-cell><text:p>b</text:p></table:table-cell>";
    let below = format!(
        r#"<table:table-row><table:table-cell table:number-rows-spanned="2" table:number-columns-spanned="2"><text:p>oben</text:p></table:table-cell>{}{cell}</table:table-row><table:table-row>{}{}{cell}</table:table-row>"#,
        covered("a"), covered("c"), covered("d")
    );
    let xml = again(&table(&below)).2;
    assert!(["a", "c", "d"].iter().all(|text| xml.contains(&format!(">{text}</text:p></table:covered-table-cell>"))), "{xml}");
}

#[test]
fn parts_with_columns_keep_what_they_say() {
    let hidden = r#"<text:section text:style-name="S2" text:name="Geheim" text:display="none"><text:section-source xlink:href="../a.odt"/><text:p>geheim</text:p></text:section><text:p>nach</text:p>"#;
    let xml = again(hidden).2;
    assert!(xml.contains(r#"text:name="Geheim" text:display="none""#) && xml.contains("text:section-source xlink:href=\"../a.odt\""), "{xml}");
    for (around, inside) in [("S1", "S2"), ("S2", "S2")] {
        for first in ["<text:p>1</text:p>", ""] {
            let body = format!(
                r#"<text:section text:style-name="{around}" text:name="A" text:protected="true">{first}<text:section text:style-name="{inside}" text:name="B"><text:p>2</text:p></text:section><text:p>3</text:p></text:section><text:p>4</text:p>"#
            );
            if around == inside {
                // The outer part is divided, and its second half gets a new name.
                let (doc, origin) = read(&sample::file(&body)).unwrap();
                let xml = text(&write(&doc, Some(&origin)).unwrap(), "content.xml");
                let inner = xml.find("text:name=\"B\"").unwrap();
                assert_eq!(xml.matches("text:protected=\"true\"").count(), if first.is_empty() { 1 } else { 2 });
                assert!(xml[inner..].contains("text:name=\"any") || first.is_empty(), "{xml}");
                continue;
            }
            let (doc, _, xml) = again(&body);
            assert!(xml.contains(r#"text:name="A" text:protected="true""#) && xml.contains(r#"text:name="B""#), "{xml}");
            assert_eq!(xml.matches("<text:section ").count(), xml.matches("</text:section>").count());
            assert_eq!(doc.losses, []);
        }
    }
}

#[test]
fn what_is_not_known_is_kept_or_named() {
    let (doc, _, xml) = again(r#"<text:p>a</text:p><text:unbekannt><text:p>eins</text:p></text:unbekannt><x:y xmlns:x="u"><text:p>zwei</text:p></x:y><text:p>b</text:p>"#);
    assert!(xml.contains("<text:p>eins</text:p>") && xml.contains("<text:p>zwei</text:p>"), "{xml}");
    assert_eq!(doc.losses, []);
    for (body, name) in [
        (r#"<text:p><text:a xlink:href="http://a/" office:title="Tipp">x</text:a></text:p>"#, "Tips, names and windows of links"),
        (r#"<text:p><text:meta-field xml:id="m">c</text:meta-field></text:p>"#, "Fields of metadata"),
        (r#"<text:numbered-paragraph text:list-id="q" text:level="1"><text:p>n</text:p></text:numbered-paragraph>"#, "Numbers of single paragraphs"),
    ] {
        assert_eq!(again(body).0.losses, [Loss::Other(name.into())]);
    }
}

#[test]
fn names_of_pages_may_have_any_letter() {
    let body = r#"<text:p>a</text:p><table:table table:name="T" table:style-name="Tm"><table:table-column/><table:table-row><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row></table:table>"#;
    let package = Package::open(sample::file(body), &Limits::default()).unwrap();
    let mut new = libopc::Builder::odf("application/vnd.oasis.opendocument.text", "1.3");
    let style = r#"<office:automatic-styles><style:style style:name="Tm" style:family="table" style:master-page-name="Q&quot;&lt;x"/>"#;
    for (part, from, to) in [("content.xml", "<office:automatic-styles>", style), ("styles.xml", r#"style:name="Quer""#, r#"style:name="Q&quot;&lt;x""#)] {
        let xml = String::from_utf8(package.read(part).unwrap()).unwrap().replace(from, to);
        new.add(part, "text/xml", xml.into_bytes());
    }
    let (doc, origin) = read(&new.finish().unwrap()).unwrap();
    let (again, _) = read(&write(&doc, Some(&origin)).unwrap()).unwrap();
    assert_eq!((&doc.body, &doc.section), (&again.body, &again.section));
}

#[test]
fn page_styles_keep_their_title_and_hidden_headers_are_named() {
    let package = Package::open(sample::file("<text:p>a</text:p>"), &Limits::default()).unwrap();
    let mut new = libopc::Builder::odf("application/vnd.oasis.opendocument.text", "1.3");
    new.add("content.xml", "text/xml", package.read("content.xml").unwrap());
    let xml = String::from_utf8(package.read("styles.xml").unwrap()).unwrap();
    let start = xml.find("<style:master-page ").unwrap() + "<style:master-page ".len();
    let end = start + xml[start..].find('>').unwrap() + 1;
    let hidden = r#"<style:header-first style:display="false"><text:p>versteckt</text:p></style:header-first>"#;
    let xml = format!(r#"{}style:display-name="Meine Seite" {}{hidden}{}"#, &xml[..start], &xml[start..end], &xml[end..]);
    new.add("styles.xml", "text/xml", xml.into_bytes());
    let (doc, origin) = read(&new.finish().unwrap()).unwrap();
    assert!(doc.losses.contains(&Loss::Other("Hidden headers and footers".into())));
    assert!(text(&write(&doc, Some(&origin)).unwrap(), "styles.xml").contains(r#"style:display-name="Meine Seite""#));
}

#[test]
fn a_table_that_grows_too_large_is_refused_at_once() {
    let wide = r#"<table:table-cell table:number-rows-spanned="1000000"><text:p>x</text:p></table:table-cell>"#.repeat(1000);
    let rows = "<table:table-row><table:table-cell/></table:table-row>".repeat(20_000);
    let table = |rows: &str| format!(r#"<table:table table:name="T"><table:table-column table:number-columns-repeated="1000"/>{rows}</table:table>"#);
    let large = Some(Error::Package(libopc::Error::TooLarge));
    assert_eq!(read(&sample::file(&table(&format!("<table:table-row>{wide}</table:table-row>{rows}")))).err(), large);
    let inner = table(r#"<table:table-row table:number-rows-repeated="1000"><table:table-cell/></table:table-row>"#);
    let outer = table(&format!(r#"<table:table-row table:number-rows-repeated="1000"><table:table-cell>{inner}</table:table-cell></table:table-row>"#));
    assert_eq!(read(&sample::file(&outer)).err(), large);
}

#[test]
fn text_and_formats_are_read() {
    let (doc, origin) = read(&sample::file(&sample::body())).unwrap();
    assert!(origin.has_macros());
    assert_eq!(doc.losses, []);
    assert_eq!((doc.ground, doc.gaps_collapse, doc.even_differs, doc.tab), (Colour::Rgb(0xFFFFEE), true, true, CENTIMETRE / 4 * 5));
    assert_eq!((doc.about.title.as_str(), doc.about.keywords.as_str(), doc.about.author.as_str()), ("Probe & Test", "eins, zwei", "A"));
    let p = paragraphs(&doc.body);
    assert_eq!(p[0].text(), "\u{FFFC}Titel\u{FFFC}");
    let look = doc.styles.look(p[0].style);
    assert_eq!((&*look.font, look.size, look.bold, look.colour, &*look.language), ("Liberation Serif", 36, true, Colour::Rgb(0x2F5496), "de-DE"));
    let shape = doc.styles.shape(p[0].style);
    assert_eq!((shape.outline, shape.before, shape.after, shape.keep_next, shape.widows), (0, 12 * POINT, 6 * POINT, true, false));
    let heading = doc.styles.get(p[0].style.unwrap()).unwrap();
    assert_eq!((heading.name.as_str(), doc.styles.get(heading.next.unwrap()).unwrap().name.as_str()), ("Heading 1", "Text body"));

    let own = &p[1].own;
    assert_eq!((own.align, own.first, own.ground), (Some(Align::Justify), Some(CENTIMETRE / 2), Some(Colour::Rgb(0xEEEEEE))));
    assert_eq!(own.borders.unwrap().bottom, Border { width: POINT * 3 / 2, colour: Colour::Rgb(0xFF0000), gap: CENTIMETRE / 10 });
    assert_eq!(p[1].text(), "Normal   bunt fett hoch\ta\u{2028}b");
    let spans = p[1].spans();
    assert!(spans.iter().all(|span| span.own.italic == Some(true)));
    assert_eq!((spans[1].own.underline, spans[1].own.size, spans[1].own.ground), (Some(Underline::Wave), Some(28), Some(Colour::Rgb(0xFFFF00))));
    assert_eq!((spans[4].own.shift, spans[4].own.language.as_deref()), (Some(Shift::Super), Some("en-US")));
    assert_eq!(doc.styles.get(spans[4].style.unwrap()).unwrap().name, "Strong");
    let shape = doc.styles.shape(p[1].style);
    assert_eq!((shape.line, shape.left, shape.tabs[0].at), (LineHeight::Factor(276), CENTIMETRE, 3 * CENTIMETRE));

    assert_eq!(p[2].spans()[0].link.as_deref(), Some("https://example.org/?a=1&b=2"));
    let fields: Vec<_> = p[2].objects().iter().filter_map(|o| if let Object::Field(f) = o { Some((&f.kind, f.shown.as_str())) } else { None }).collect();
    assert_eq!(fields[0], (&FieldKind::PageOf("Anfang".into()), "1"));
    assert_eq!(fields[1], (&FieldKind::Date("dd.MM.yyyy".into()), "31.12.2026"));
    assert!(matches!(fields[2], (FieldKind::Other(xml), "1") if xml.starts_with("<text:sequence")));

    let mut numbers = Numbers::default();
    let items = p.iter().filter_map(|p| Some((p.text(), numbers.next(&doc.lists, p.own.item??)?)));
    let shown: Vec<_> = items.map(|(text, number)| format!("{number} {}", text.trim_matches('\u{FFFC}'))).collect();
    assert_eq!(shown, ["I. Titel", "• eins", " innen", "• zwei", "e) a", "f) b"]);
    let second = p.iter().find(|p| p.text() == "dazu").unwrap();
    assert_eq!((second.own.left, second.own.item), (Some(CENTIMETRE), None));
}

#[test]
fn objects_tables_and_pages_are_read() {
    let (doc, _) = read(&sample::file(&sample::body())).unwrap();
    let p = paragraphs(&doc.body);
    let objects: Vec<&Object> = p.iter().find(|p| p.text().starts_with("Mit")).unwrap().objects().iter().collect();
    let Object::Note { kind: NoteKind::Foot, story } = objects[0] else { panic!("{objects:?}") };
    assert_eq!(paragraphs(&doc.stories[*story].blocks)[0].text(), "Die Note");
    let Object::Note { kind: NoteKind::Comment, story } = objects[1] else { panic!("{objects:?}") };
    assert_eq!((doc.stories[*story].author.as_str(), paragraphs(&doc.stories[*story].blocks)[0].text()), ("A", "Aha"));
    let Object::Picture(picture) = objects[3] else { panic!("{objects:?}") };
    assert_eq!((picture.width, picture.crop, picture.about.as_str()), (2 * CENTIMETRE, [0, 0, 100, 200], "Ein \"Bild\""));
    let Object::Picture(picture) = objects[4] else { panic!("{objects:?}") };
    let float = picture.float.unwrap();
    assert_eq!((float.across, float.down, float.wrap), ((From::Page, Spot::At(CENTIMETRE)), (From::Text, Spot::Start), Wrap::Around));
    let labels: Vec<_> = objects[5..].iter().map(|o| if let Object::Kept(k) = o { k.label.as_str() } else { "" }).collect();
    assert_eq!(labels, ["Embedded object", "Shape"]);

    let table = doc.body.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).unwrap();
    assert_eq!((table.grid.as_slice(), table.format.align), (&[3 * CENTIMETRE; 3][..], Align::Centre));
    let cells: Vec<_> = table.rows.iter().map(|row| row.cells.iter().map(|c| (c.span, c.merge)).collect::<Vec<_>>()).collect();
    assert_eq!(cells, [vec![(2, Merge::None), (1, Merge::Below)], vec![(1, Merge::None), (1, Merge::None), (1, Merge::Above)]]);
    assert_eq!((table.rows[0].header, table.rows[1].height), (true, CENTIMETRE));
    let cell = &table.rows[0].cells[0];
    assert_eq!((cell.top.unwrap().width, cell.ground, cell.upright), (POINT / 2, Colour::Rgb(0xDDDDFF), Upright::Middle));

    let sections: Vec<&Section> = p.iter().filter_map(|p| p.section.as_deref()).chain([&*doc.section]).collect();
    let seen: Vec<_> = sections.iter().map(|s| (s.start, s.columns.count, s.page.width / CENTIMETRE, s.number)).collect();
    use SectionStart::*;
    assert_eq!(seen, [(NewPage, 1, 21, None), (Continuous, 2, 21, None), (Continuous, 1, 21, None), (NewPage, 1, 29, Some(4))]);
    let first = sections[0];
    assert_eq!((first.page.header, first.page.top), (CENTIMETRE, CENTIMETRE / 2 * 5));
    assert_eq!(paragraphs(&doc.stories[first.headers.usual.unwrap()].blocks)[0].text(), "Seite \u{FFFC}");
    assert_eq!(paragraphs(&doc.stories[first.headers.even.unwrap()].blocks)[0].text(), "links");
    assert_eq!(doc.stories[sections[3].headers.usual.unwrap()].blocks, []);
}

#[test]
fn an_unchanged_file_comes_back_the_same() {
    let (doc, origin) = read(&sample::file(&sample::body())).unwrap();
    let bytes = write(&doc, Some(&origin)).unwrap();
    let (again, second) = read(&bytes).unwrap();
    assert_same(&doc, &again);
    // And it does not grow when it is saved once more.
    let more = write(&again, Some(&second)).unwrap();
    assert_eq!((text(&bytes, "content.xml").len(), text(&bytes, "styles.xml").len()), (text(&more, "content.xml").len(), text(&more, "styles.xml").len()));
    let package = Package::open(bytes.clone(), &Limits::default()).unwrap();
    for part in ["Object 1/content.xml", "ObjectReplacements/Object 1", "Basic/script-lc.xml", "Pictures/a.png"] {
        assert!(package.has(part), "{part}");
    }
    let content = text(&bytes, "content.xml");
    for word in ["<text:sequence-decl ", "text:name=\"Inhalt\"", "text:table-of-content-source", "text:protected=\"true\"", "stroke-color=\"#00ff00\""] {
        assert!(content.contains(word), "{word}");
    }
    let styles = text(&bytes, "styles.xml");
    assert!(styles.contains("style:name=\"Unused\"") && styles.contains("nie"));
    assert!(text(&bytes, "meta.xml").contains("Akte"));
}

#[test]
fn changes_are_written() {
    let (mut doc, origin) = read(&sample::file(&sample::body())).unwrap();
    // The table of contents loses its end, and the paragraph with all objects goes.
    let end = doc.body.iter().rposition(|b| matches!(b, Block::Kept(k) if k.data.starts_with(b"close"))).unwrap();
    doc.body.remove(end);
    doc.body.retain(|b| !matches!(b, Block::Paragraph(p) if p.text().starts_with("Mit")));
    let id = doc.styles.by_name("Heading 1").unwrap();
    doc.styles.list[id.0 as usize].letters.size = Some(60);
    doc.about.title = "Neu".into();
    doc.gaps_collapse = false;
    let Block::Paragraph(first) = &mut doc.body[1] else { panic!() };
    std::rc::Rc::make_mut(first).insert(3, "\u{FFFC}<&>  x");
    let bytes = write(&doc, Some(&origin)).unwrap();
    let (again, _) = read(&bytes).unwrap();
    assert_eq!(paragraphs(&again.body)[1].text(), "Nor<&>  xmal   bunt fett hoch\ta\u{2028}b");
    assert_eq!((again.styles.look(Some(id)).size, again.about.title.as_str(), again.gaps_collapse), (60, "Neu", false));
    // What the user took away does not stay in the file unseen.
    let package = Package::open(bytes, &Limits::default()).unwrap();
    assert!(!package.has("Pictures/a.png") && !package.has("Object 1/content.xml"));
}

#[test]
fn a_break_at_the_very_start_leaves_an_empty_page() {
    let mut doc = Document::new();
    let mut first = Paragraph::default();
    first.push_object(Object::PageBreak, Span::default());
    first.push("Titel", Span::default());
    doc.body = vec![Block::Paragraph(first.into()), Block::text("Ende")];
    let (again, _) = read(&write(&doc, None).unwrap()).unwrap();
    let p = paragraphs(&again.body);
    assert_eq!(p.iter().map(|p| p.text()).collect::<Vec<_>>(), ["", "Titel", "Ende"]);
    assert_eq!((p[0].own.page_before, p[1].own.page_before, p[2].own.page_before), (None, Some(true), None));
}

#[test]
fn saving_again_and_again_does_not_let_the_file_grow() {
    let mut doc = Document::new();
    let part = Section { page: PageSetup { width: 20 * CENTIMETRE, ..Default::default() }, ..Default::default() };
    let mut first = Paragraph::new("eins");
    first.section = Some(part.into());
    doc.body = vec![Block::Paragraph(first.into()), Block::text("zwei")];
    let (mut origin, mut sizes) = (None, Vec::new());
    for _ in 0..6 {
        let bytes = write(&doc, origin.as_ref()).unwrap();
        sizes.push(text(&bytes, "styles.xml").matches("<style:master-page ").count());
        origin = Some(read(&bytes).unwrap().1);
    }
    assert_eq!(sizes[1..], [sizes[1]; 5]);
}

#[test]
fn notes_inside_of_notes_are_named() {
    let with = |kind, story| {
        let mut p = Paragraph::new("x");
        p.push_object(Object::Note { kind, story }, Span::default());
        vec![Block::Paragraph(p.into())]
    };
    let lost = |outer, inner| {
        let mut doc = Document::new();
        doc.body = with(outer, 0);
        doc.stories = vec![Story { blocks: with(inner, 1), ..Default::default() }, Story { blocks: vec![Block::text("innen")], ..Default::default() }];
        losses(&doc)
    };
    assert_eq!(lost(NoteKind::Comment, NoteKind::End), [Loss::Notes]);
    assert_eq!(lost(NoteKind::Foot, NoteKind::Foot), [Loss::Notes]);
    assert_eq!(lost(NoteKind::Comment, NoteKind::Comment), [Loss::Comments]);
    assert_eq!(lost(NoteKind::Foot, NoteKind::Comment), []);
}

#[test]
fn a_new_document_can_be_written() {
    let mut doc = Document::new();
    let mut p = Paragraph::new("  zwei  Leerzeichen ");
    p.push_object(Object::PageBreak, Span::default());
    p.push("nach dem Umbruch", Span { own: std::rc::Rc::new(Letters { bold: Some(true), size: Some(23), ..Default::default() }), link: Some("#hier".into()), ..Default::default() });
    let media = doc.add_media("png", sample::PNG.to_vec());
    p.push_object(Object::Picture(std::rc::Rc::new(Picture { media, width: 1000, height: 500, crop: [1, 2, 3, 4], ..Default::default() })), Span::default());
    let shape = doc.lists.add(ListShape::numbers());
    let mut item = Paragraph::styled("Punkt", doc.styles.by_name("heading 1").unwrap());
    item.own.item = Some(Some(Item { list: shape, level: 1 }));
    let table = Table::new(2, 2, 10 * CENTIMETRE);
    doc.body = vec![Block::Paragraph(p.into()), Block::Paragraph(item.into()), Block::Table(table.into()), Block::text("Ende")];
    assert_eq!(losses(&doc), []);
    let (again, _) = read(&write(&doc, None).unwrap()).unwrap();
    let p = paragraphs(&again.body);
    assert_eq!((p[0].text(), p[1].text()), ("  zwei  Leerzeichen ", "nach dem Umbruch\u{FFFC}"));
    assert_eq!((p[1].own.page_before, p[1].spans()[0].own.bold, p[1].spans()[0].own.size), (Some(true), Some(true), Some(23)));
    assert_eq!(p[1].spans()[0].link.as_deref(), Some("#hier"));
    let Object::Picture(picture) = &p[1].objects()[0] else { panic!() };
    assert_eq!((picture.width, picture.height, picture.crop), (1000, 500, [1, 2, 3, 4]));
    assert_eq!(Numbers::default().next(&again.lists, p[2].own.item.unwrap().unwrap()).unwrap(), "a.");
    assert_eq!(again.styles.shape(p[2].style).outline, 0);
    let Block::Table(table) = &again.body[3] else { panic!() };
    assert_eq!((table.grid.as_slice(), table.rows[1].cells[1].left.unwrap().width), (&[5 * CENTIMETRE; 2][..], POINT / 2));
}

#[test]
fn what_is_lost_has_a_name() {
    let mut doc = Document::new();
    let mut p = Paragraph::default();
    p.push_object(Object::Kept(std::rc::Rc::new(Kept { format: "docx", label: "Chart".into(), data: vec![] })), Span::default());
    p.push_object(Object::Field(Field { kind: FieldKind::Other(" SEQ x ".into()), shown: "7".into() }), Span::default());
    doc.body = vec![Block::Paragraph(p.into())];
    assert_eq!(losses(&doc), [Loss::Other("Chart".into()), Loss::Other("Fields that count again".into())]);
    assert_eq!(paragraphs(&read(&write(&doc, None).unwrap()).unwrap().0.body)[0].text(), "7");
    let changed = r#"<text:tracked-changes/><text:p>a<text:change text:change-id="x"/></text:p>"#;
    assert_eq!(read(&sample::file(changed)).unwrap().0.losses, [Loss::TrackedChanges]);
}

#[test]
fn other_files_are_refused() {
    assert!(read(b"no file").is_err());
    let sheet = libopc::Builder::odf("application/vnd.oasis.opendocument.spreadsheet", "1.3").finish().unwrap();
    assert_eq!(read(&sheet).err(), Some(Error::NotADocument));
}

#[test]
fn deep_and_wide_files_end_well() {
    let deep = |open: &str, close: &str, n: usize| open.repeat(n) + "<text:p>x</text:p>" + &close.repeat(n);
    let table = deep("<table:table><table:table-row><table:table-cell>", "</table:table-cell></table:table-row></table:table>", 60);
    let (doc, _) = read(&sample::file(&table)).unwrap();
    assert_eq!(doc.losses, [Loss::DeepTables]);
    let _ = read(&sample::file(&deep("<text:list><text:list-item>", "</text:list-item></text:list>", 200))).map(|(doc, origin)| write(&doc, Some(&origin)).unwrap());
    for wide in [
        r#"<table:table><table:table-row table:number-rows-repeated="999999999"><table:table-cell table:number-columns-repeated="999999999"/></table:table-row></table:table>"#,
        r#"<text:p><text:s text:c="999999999"/><text:s text:c="999999999"/></text:p>"#,
        r#"<table:table><table:table-column table:number-columns-repeated="999999999"/><table:table-row><table:table-cell table:number-columns-spanned="999999" table:number-rows-spanned="99999999"/></table:table-row></table:table>"#,
    ] {
        let start = std::time::Instant::now();
        let _ = read(&sample::file(wide)).map(|(doc, origin)| write(&doc, Some(&origin)).unwrap());
        assert!(start.elapsed().as_secs() < 20, "{wide}");
    }
}

#[test]
fn broken_text_never_panics() {
    let body = sample::body();
    let mut seed = 7u64;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % below
    };
    let words = ["9999999999999", "-1", "0", "", "%", "text:p", "<text:p>", "</text:p>", "cm", "table:covered-table-cell", "\u{FFFC}", "&#x202E;"];
    let mut read_well = 0;
    for _ in 0..3000 {
        let mut text = body.clone();
        for _ in 0..1 + random(4) {
            let quotes: Vec<usize> = text.match_indices('"').map(|(at, _)| at).collect();
            let at = random(quotes.len() - 1);
            let (start, end) = (quotes[at] + 1, quotes[at + 1]);
            if random(3) == 0 {
                let mut cut = random(text.len());
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                text.insert_str(cut, words[random(words.len())]);
            } else {
                text.replace_range(start..end, words[random(words.len())]);
            }
        }
        if let Ok((doc, origin)) = read(&sample::file(&text)) {
            read_well += 1;
            read(&write(&doc, Some(&origin)).unwrap()).unwrap();
            read(&write(&doc, None).unwrap()).unwrap();
        }
    }
    assert!(read_well > 100, "{read_well}");
}
