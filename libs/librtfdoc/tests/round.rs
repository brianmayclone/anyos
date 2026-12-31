// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What a file says has to arrive in the document, and to be there again after saving.

use std::rc::Rc;

use libdocument::length::{twips, HALF_POINT};
use libdocument::*;
use librtfdoc::{losses, plain, read, write};

fn open(source: &str) -> Document {
    read(source.as_bytes()).unwrap().0
}

/// The document after saving and opening it once more. Both have to be the same.
fn again(source: &str) -> Document {
    let (first, origin) = read(source.as_bytes()).unwrap();
    let file = write(&first, Some(&origin));
    let (second, _) = read(&file).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(first.body, second.body, "{}", String::from_utf8_lossy(&file));
    assert_eq!(first.section, second.section);
    assert_eq!(first.stories, second.stories);
    assert_eq!(first.about, second.about);
    assert_eq!(first.lists, second.lists);
    second
}

/// Saved without the file it came from, as after reading DOCX.
fn fresh(document: &Document) -> Document {
    let (new, _) = read(&write(document, None)).unwrap();
    new
}

fn paragraph(document: &Document, at: usize) -> &Paragraph {
    match &document.body[at] {
        Block::Paragraph(p) => p,
        other => panic!("{other:?}"),
    }
}

fn table(document: &Document, at: usize) -> &Table {
    match &document.body[at] {
        Block::Table(t) => t,
        other => panic!("{other:?}"),
    }
}

fn look(document: &Document, paragraph: &Paragraph, span: usize) -> Look {
    let mut look = document.styles.look(paragraph.style);
    let span = &paragraph.spans()[span];
    document.styles.over(&mut look, span.style);
    look.put(&span.own);
    look
}

const HEAD: &str = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Inter;}{\f1 EB Garamond;}}{\colortbl;\red255\green0\blue0;\red0\green0\blue255;}";

fn file(rest: &str) -> String {
    format!("{HEAD}{rest}}}")
}

#[test]
fn letters() {
    let d = again(&file(r"\pard\plain\fs22 a{\b\i b}{\f1\fs40\cf1 c}{\uldb d}{\caps e}{\scaps\expndtw20 f}{\super g}{\highlight2 h}{\v i}{\strike\lang1031 j}\par"));
    let p = paragraph(&d, 0);
    assert_eq!(p.text(), "abcdefghij");
    let looks: Vec<Look> = (0..10).map(|n| look(&d, p, n)).collect();
    assert_eq!((looks[0].size, looks[0].bold, &*looks[0].font), (22, false, "Inter"));
    assert!(looks[1].bold && looks[1].italic);
    assert_eq!((looks[2].size, &*looks[2].font, looks[2].colour), (40, "EB Garamond", Colour::Rgb(0xFF0000)));
    assert_eq!(looks[3].underline, Underline::Double);
    assert!(looks[4].caps && looks[5].small_caps && looks[8].hidden && looks[9].strike);
    assert_eq!(looks[5].spacing, twips(20));
    assert_eq!(looks[6].shift, Shift::Super);
    assert_eq!(looks[7].ground, Colour::Rgb(0xFF));
    assert_eq!(&*looks[9].language, "de-DE");
}

/// As LibreOffice writes it.
#[test]
fn raised_and_lowered_letters() {
    let document = again(&file(r"\pard\plain H{{\*\updnprop8000}\dn2 2}O x{{\*\updnprop8000}\up8 2}{\up0  end}\par"));
    let p = paragraph(&document, 0);
    assert_eq!(p.text(), "H2O x2 end");
    let shifts: Vec<Shift> = (0..p.spans().len()).map(|n| look(&document, p, n).shift).collect();
    assert_eq!(shifts, [Shift::None, Shift::Sub, Shift::None, Shift::Super, Shift::None]);
    assert!(document.losses.is_empty(), "{:?}", document.losses);
}

#[test]
fn paragraphs() {
    let d = again(&file(
        r"\pard\plain\qc\li720\fi-360\ri100\sb120\sa240\sl360\slmult1\keepn\keep\pagebb\tqr\tldot\tx5000\tx9000 a\par\pard\sl-300\slmult0\brdrt\brdrs\brdrw20\brsp40\brdrcf1\cbpat2 b\par",
    ));
    let own = &paragraph(&d, 0).own;
    assert_eq!((own.align, own.left, own.first, own.right), (Some(Align::Centre), Some(twips(720)), Some(twips(-360)), Some(twips(100))));
    assert_eq!((own.before, own.after, own.line), (Some(twips(120)), Some(twips(240)), Some(LineHeight::Factor(360))));
    assert_eq!((own.keep_next, own.keep_lines, own.page_before), (Some(true), Some(true), Some(true)));
    let tabs = own.tabs.as_ref().unwrap();
    assert_eq!((tabs[0].kind, tabs[0].leader, tabs[1].kind, tabs[1].leader), (TabKind::Right, Some('.'), TabKind::Left, None));
    let own = &paragraph(&d, 1).own;
    assert_eq!(own.line, Some(LineHeight::Exactly(twips(300))));
    let top = own.borders.unwrap().top;
    assert_eq!((top.width, top.gap, top.colour), (twips(20), twips(40), Colour::Rgb(0xFF0000)));
    assert_eq!(own.ground, Some(Colour::Rgb(0xFF)));
}

#[test]
fn styles_keep_what_belongs_to_them() {
    let d = again(&file(
        r"{\stylesheet{\s0\fs22 Normal;}{\s1\sbasedon0\snext0\keepn\outlinelevel0\sb240\b\fs32 heading 1;}{\s5\sbasedon0\cf1\fs22 Mein Stil;}{\*\cs9\additive\i Betont;}}\pard\plain\s1\keepn\outlinelevel0\sb240\b\fs32 Titel\par\pard\plain\s5\cf1\fs22 a{\cs9\i\cf1\fs22 b}\par",
    ));
    let title = paragraph(&d, 0);
    let style = d.styles.get(title.style.unwrap()).unwrap();
    assert_eq!((style.name.as_str(), style.key.as_str()), ("heading 1", "Heading1"));
    // Everything comes from the style, so that a change of it is seen.
    assert!(title.own.is_empty() && title.spans()[0].own.is_empty(), "{:?} {:?}", title.own, title.spans()[0].own);
    assert_eq!((style.letters.size, style.letters.bold, style.para.outline), (Some(32), Some(true), Some(0)));
    let second = paragraph(&d, 1);
    assert_eq!(d.styles.get(second.style.unwrap()).unwrap().name, "Mein Stil");
    let named = second.spans()[1].style.unwrap();
    assert_eq!(d.styles.get(named).unwrap().name, "Betont");
    assert!(second.spans()[1].own.is_empty());
}

#[test]
fn lists() {
    let levels = r"{\listlevel\levelnfc0\levelstartat3{\leveltext\'02\'00.;}{\levelnumbers\'01;}\fi-360\li720}{\listlevel\levelnfc4\levelstartat1{\leveltext\'04\'00.\'01);}{\levelnumbers\'01\'03;}\fi-360\li1440}";
    let d = again(&file(&format!(
        r"{{\*\listtable{{\list{levels}\listid7}}}}{{\*\listoverridetable{{\listoverride\listid7\listoverridecount0\ls4}}}}\pard\ls4\ilvl0\fi-360\li720 a\par\ilvl1\li1440 b\par\pard c\par"
    )));
    let (a, b) = (paragraph(&d, 0), paragraph(&d, 1));
    assert_eq!(a.own.item, Some(Some(Item { list: 0, level: 0 })));
    // The indents of the list are not repeated.
    assert_eq!((a.own.left, b.own.left), (None, None));
    let mut numbers = Numbers::default();
    let text = |numbers: &mut Numbers, p: &Paragraph| numbers.next(&d.lists, p.own.item.unwrap().unwrap()).unwrap();
    assert_eq!((text(&mut numbers, a), text(&mut numbers, b)), ("3.".into(), "3.a)".into()));
    assert_eq!(paragraph(&d, 2).own.item, None);
}

#[test]
fn old_lists_become_real_ones() {
    let d = open(&file(r"\pard{\*\pn\pnlvlblt}\fi-360\li720 a\par b\par\pard{\*\pn\pnlvlbody\pndec} c\par"));
    let kind = |n: usize| d.lists.level(paragraph(&d, n).own.item.unwrap().unwrap()).unwrap().kind;
    assert_eq!((kind(0), kind(1), kind(2)), (NumberKind::Bullet, NumberKind::Bullet, NumberKind::Decimal));
    let new = fresh(&d);
    assert_eq!(new.lists.level(paragraph(&new, 2).own.item.unwrap().unwrap()).unwrap().text, "%1.");
}

#[test]
fn tables() {
    let border = r"\clbrdrt\brdrs\brdrw10\brdrcf1";
    let d = again(&file(&format!(
        r"\pard before\par\trowd\trgaph100\trleft0\trhdr\clvmgf{border}\clcbpat2\cellx1000\cellx3000\pard\intbl a\cell b\par b2\cell\row\trowd\trgaph100\trleft0\clvmrg\cellx1000\cellx2000\clvertalc\cellx3000\pard\intbl\cell c\cell d\cell\row\pard after\par"
    )));
    let t = table(&d, 1);
    assert_eq!(t.grid, [twips(1000), twips(1000), twips(1000)]);
    let spans: Vec<Vec<u16>> = t.rows.iter().map(|r| r.cells.iter().map(|c| c.span).collect()).collect();
    assert_eq!(spans, [vec![1, 2], vec![1, 1, 1]]);
    let first = &t.rows[0].cells[0];
    assert_eq!((first.merge, t.rows[1].cells[0].merge, first.ground), (Merge::Below, Merge::Above, Colour::Rgb(0xFF)));
    assert_eq!(first.top.unwrap(), Border { width: HALF_POINT, colour: Colour::Rgb(0xFF0000), gap: 0 });
    assert_eq!(t.rows[0].cells[1].blocks.len(), 2);
    assert_eq!(t.rows[1].cells[2].upright, Upright::Middle);
    assert!(t.rows[0].header && !t.rows[1].header);
    assert_eq!(paragraph(&d, 2).text(), "after");
}

#[test]
fn sections_with_headers() {
    let d = again(&file(
        r"\paperw11906\paperh16838\margl1000\margr1000\margt1200\margb1200\sectd\titlepg{\header\pard Kopf\par}{\headerf\pard Erste\par}{\footer\pard {\field{\*\fldinst PAGE}{\fldrslt 1}}/{\field{\*\fldinst NUMPAGES}{\fldrslt 3}}\par}\pard eins\par zwei\sect\sectd\sbknone\cols2\colsx500\linebetcol\pard drei\par\sect\sectd\pgwsxn16838\pghsxn11906\lndscpsxn\pgnrestart\pgnstarts7\pgnlcrm\pard vier\par",
    ));
    assert_eq!(d.body.len(), 4);
    let first = paragraph(&d, 1).section.clone().unwrap();
    assert_eq!((first.page.width, first.page.left), (twips(11906), twips(1000)));
    assert!(first.first_differs);
    let text = |story: Option<usize>| match &d.stories[story.unwrap()].blocks[..] {
        [Block::Paragraph(p)] => p.text().to_string(),
        other => panic!("{other:?}"),
    };
    assert_eq!((text(first.headers.usual), text(first.headers.first)), ("Kopf".into(), "Erste".into()));
    assert_eq!(text(first.footers.usual), "\u{fffc}/\u{fffc}");
    let second = paragraph(&d, 2).section.clone().unwrap();
    assert_eq!((second.start, second.columns.count, second.columns.line), (SectionStart::Continuous, 2, true));
    assert_eq!(second.headers, Margins::default());
    assert_eq!((d.section.page.width, d.section.number, d.section.number_kind), (twips(16838), Some(7), NumberKind::LowerRoman));
    assert!(d.losses.is_empty(), "{:?}", d.losses);
}

#[test]
fn notes_links_fields_and_bookmarks() {
    let d = again(&file(
        r#"\pard a{\super\chftn}{\footnote\pard\plain{\super\chftn} Fu\'dfnote}b{\*\atnid X}{\*\atnauthor Eva}\chatn{\*\annotation\pard Hinweis}{\*\bkmkstart Ziel}c{\*\bkmkend Ziel}{\field{\*\fldinst{HYPERLINK "https://a.example/?b"}}{\fldrslt{Seite}}} {\field{\*\fldinst{ PAGEREF Ziel \\h }}{\fldrslt 4}}{\field{\*\fldinst{ SEQ Bild }}{\fldrslt 2}}\page\par"#,
    ));
    let p = paragraph(&d, 0);
    let objects = p.objects();
    assert!(matches!(objects[0], Object::Note { kind: NoteKind::Foot, .. }));
    assert!(matches!(objects[1], Object::Note { kind: NoteKind::Comment, .. }));
    assert_eq!(objects[2], Object::BookmarkStart(Rc::from("Ziel")));
    assert_eq!(objects[4], Object::Field(Field { kind: FieldKind::PageOf(Rc::from("Ziel")), shown: "4".into() }));
    assert!(matches!(&objects[5], Object::Field(Field { kind: FieldKind::Other(code), .. }) if code == "SEQ Bild"));
    assert_eq!(objects[6], Object::PageBreak);
    assert_eq!(d.stories[1].author, "Eva");
    assert!(matches!(&d.stories[0].blocks[0], Block::Paragraph(p) if p.text().trim() == "Fußnote"));
    let link = p.runs().find(|(_, s)| s.link.is_some()).unwrap();
    assert_eq!((&p.text()[link.0], link.1.link.as_deref()), ("Seite", Some("https://a.example/?b")));
}

fn png() -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    data.extend([0, 0, 0, 40, 0, 0, 0, 20, 8, 2, 0, 0, 0]);
    data
}

#[test]
fn pictures_in_the_line_and_beside_the_text() {
    let mut d = Document::new();
    let media = d.add_media("png", png());
    let picture = Picture { media, width: twips(900), height: twips(500), crop: [100, 0, 0, 0], ..Default::default() };
    let float = Float { across: (From::Text, Spot::At(twips(300))), down: (From::Page, Spot::At(twips(200))), wrap: Wrap::Around, gaps: [twips(180), 0, twips(180), 0] };
    let mut p = Paragraph::new("a");
    p.push_object(Object::Picture(Rc::new(picture.clone())), Span::default());
    let beside = Picture { float: Some(float), crop: [0; 4], ..picture.clone() };
    p.push_object(Object::Picture(Rc::new(beside.clone())), Span::default());
    d.body = vec![Block::Paragraph(Rc::new(p))];
    let new = fresh(&d);
    assert_eq!(new.media, d.media);
    assert_eq!(paragraph(&new, 0).objects(), [Object::Picture(Rc::new(picture)), Object::Picture(Rc::new(beside))]);
    assert!(losses(&d).is_empty());
}

#[test]
fn a_document_of_another_format() {
    let mut d = Document::new();
    let heading = d.styles.by_key("Heading1", StyleKind::Paragraph).unwrap();
    let mut table = Table::new(2, 2, twips(4000));
    table.rows[0].cells[0].blocks = vec![Block::text("Zelle äöü € 😀")];
    let kept = Kept { format: "docx", label: "Formula".into(), data: vec![1] };
    d.body = vec![
        Block::Paragraph(Rc::new(Paragraph::styled("Titel", heading))),
        Block::text("Text"),
        Block::Table(Rc::new(table.clone())),
        Block::Table(Rc::new(table)),
        Block::Kept(Rc::new(kept)),
        Block::text("Ende"),
    ];
    assert_eq!(losses(&d), [Loss::Other("Formula".into())]);
    let new = fresh(&d);
    assert_eq!(new.styles.get(paragraph(&new, 0).style.unwrap()).unwrap().key, "Heading1");
    assert!(paragraph(&new, 0).own.is_empty(), "{:?}", paragraph(&new, 0).own);
    let look = |d: &Document, n: usize| d.styles.look(paragraph(d, n).style);
    assert_eq!((look(&new, 0), look(&new, 1)), (look(&d, 0), look(&d, 1)));
    // A small paragraph keeps the two tables apart.
    assert_eq!(new.body.len(), 6);
    let cell = &self::table(&new, 2).rows[0].cells[0];
    assert!(matches!(&cell.blocks[0], Block::Paragraph(p) if p.text() == "Zelle äöü € 😀"));
    assert_eq!(self::table(&new, 2).grid, self::table(&d, 2).grid);
    assert_eq!(paragraph(&new, 5).text(), "Ende");
}

#[test]
fn what_is_lost_has_a_name() {
    let d = open(&file(r"\pard{\deleted weg}da{\outl x}\par\trowd\cellx1000\pard\intbl a\itap2 b\nestcell\nestrow\pard\intbl\cell\row"));
    assert_eq!(paragraph(&d, 0).text(), "dax");
    for loss in [Loss::TrackedChanges, Loss::DeepTables, Loss::Other("Effects of letters".into())] {
        assert!(losses(&d).contains(&loss), "{loss:?} {:?}", d.losses);
    }
}

/// Text in a cell that belongs to the one above is not seen, but it is not lost.
#[test]
fn hidden_text_in_joined_cells_stays() {
    let source = file(concat!(
        r"\trowd\clvmgf\cellx2000\cellx4000\pard\intbl oben\cell r1\cell\row",
        r"\trowd\clvmrg\cellx2000\cellx4000\pard\intbl versteckt\cell r2\cell\row\pard ende\par"
    ));
    let text = |d: &Document| String::from_utf8(plain::write(d, None)).unwrap();
    assert!(text(&again(&source)).contains("versteckt"));
    // Another format may leave the text in a joined cell.
    let mut document = open(&source);
    let Block::Table(table) = &mut document.body[0] else { panic!() };
    let rows = &mut Rc::make_mut(table).rows;
    rows[0].cells[0].merge = Merge::Below;
    rows[1].cells[0].merge = Merge::Above;
    assert!(text(&fresh(&document)).contains("versteckt"));
}

/// Each header is read with the colours of the file, up to a limit for all of them.
#[test]
fn headers_beyond_the_limit_are_named() {
    let mut source = format!(r"{{\rtf1{{\colortbl;{}}}", r"\red1\green2\blue3;".repeat(60_000));
    source += &r"{\header Kopf}\pard a\par\sect\sectd ".repeat(1500);
    source += r"{\header Letzter}\pard z\par}";
    let document = open(&source);
    assert!(document.stories.len() < 1501);
    assert!(losses(&document).contains(&Loss::Other("Headers and footers".into())));
}

#[test]
fn unknown_shapes_come_back_unchanged() {
    let shape = r"{\shp{\*\shpinst\shpleft0{\sp{\sn shapeType}{\sv 3}}{\shptxt\pard Text im Kreis\par}}}";
    let source = file(&format!(r"\pard a{shape}b\par"));
    let (d, origin) = read(source.as_bytes()).unwrap();
    assert!(matches!(&paragraph(&d, 0).objects()[0], Object::Kept(k) if k.label == "Shape"));
    let file = String::from_utf8(write(&d, Some(&origin))).unwrap();
    assert!(file.contains(shape), "{file}");
}

#[test]
fn text_files_stay_as_they_are() {
    for bytes in ["eins\r\nzwei\r\n".as_bytes(), b"gr\xfc\xdfe\nda", "\u{feff}Zeile\n\n".as_bytes(), b"\xff\xfea\0\n\0"] {
        let (d, origin) = plain::read(bytes).unwrap();
        assert!(plain::is_plain(&d));
        assert_eq!(plain::write(&d, Some(&origin)), bytes);
    }
    assert!(plain::read(b"a\0b").is_none());
}
