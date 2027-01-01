//! Reading, writing and reading again. `cargo test` in this folder.
use librtf::*;

fn text(document: &Document) -> String {
    let mut out = String::new();
    for paragraph in &document.paragraphs {
        for run in &paragraph.runs {
            if let Content::Text(text) = &run.content {
                out += text;
            }
        }
        out.push('\n');
    }
    out
}

fn runs(document: &Document) -> Vec<(String, Style)> {
    let runs = document.paragraphs.iter().flat_map(|p| &p.runs);
    runs.filter_map(|r| if let Content::Text(t) = &r.content { Some((t.clone(), r.style)) } else { None }).collect()
}

fn objects(document: &Document) -> Vec<&Object> {
    let runs = document.paragraphs.iter().flat_map(|p| &p.runs);
    runs.filter_map(|r| if let Content::Object(o) = &r.content { Some(o) } else { None }).collect()
}

/// The file after one round, which another round must not change.
fn again(source: &[u8]) -> Document {
    // The tests indent their lines, in a file these spaces were text.
    let source = String::from_utf8_lossy(source).replace("\n        ", "\n");
    let source = source.as_bytes();
    let first = read(source).unwrap();
    let file = write(&first);
    let second = read(&file).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(text(&first), text(&second), "{}", String::from_utf8_lossy(&file));
    assert_eq!(first.rows, second.rows);
    assert_eq!(second.losses.0, 0);
    assert_eq!(first.paragraphs.len(), second.paragraphs.len());
    for (a, b) in first.paragraphs.iter().zip(&second.paragraphs) {
        assert_eq!((a.format.align, a.format.left, a.format.first, a.format.line, a.cell), (b.format.align, b.format.left, b.format.first, b.format.line, b.cell));
    }
    let third = write(&second);
    assert_eq!(String::from_utf8_lossy(&write(&read(&third).unwrap())), String::from_utf8_lossy(&third));
    second
}

#[test]
fn letters_of_all_kinds() {
    let source = b"{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0 Arial;}{\\f1\\fcharset238 Times CE;}{\\f2\\fcharset2 Symbol;}}\
        \\uc1 Gr\\'fc\\'dfe \\u8364? \\{x\\}\\~a\\_b\\-c {\\f1 \\'b3\\'f3d\\'9f} {\\uc2\\u322 ??}\\u-10179?\\u-8704? {\\f2\\'b7}\\tab z\\line y\\par}";
    let expected = "Grüße € {x}\u{a0}a\u{2011}b\u{ad}c łódź ł😀 \u{f0b7}\tz\u{2028}y\n";
    assert_eq!(text(&read(source).unwrap()), expected);
    assert_eq!(text(&again(source)), expected);
}

#[test]
fn styles_of_characters() {
    let source = b"{\\rtf1{\\fonttbl{\\f0 Arial;}{\\f3 Courier New;}}{\\colortbl;\\red255\\green0\\blue0;\\red255\\green255\\blue0;}\
        {\\b A{\\i B}\\b0 C}\\f3\\fs28\\cf1\\highlight2 D\\plain\\ul E\\ulnone\\uldb F\\ulnone\\strike G\\strike0\\super H\\nosupersub\\scaps\\lang1031 I\\par}";
    let document = again(source);
    let runs = runs(&document);
    let style = |name: &str| runs.iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("{name} in {runs:?}")).1;
    assert!(style("A").bold && !style("A").italic);
    assert!(style("B").bold && style("B").italic);
    assert!(!style("C").bold);
    let d = style("D");
    assert_eq!((d.half_points, d.color, d.background), (28, 0xFFFF0000, 0xFFFFFF00));
    assert_eq!(document.font(d.font).unwrap().name, "Courier New");
    assert!(style("E").underline && style("F").underline && !style("G").underline);
    assert_eq!(document.extra(style("F").extra), [Control::new("uldb", None)]);
    assert!(style("G").strike);
    assert_eq!(style("H").shift, Shift::Super);
    assert_eq!(document.extra(style("I").extra), [Control::new("scaps", None), Control::new("lang", Some(1031))]);
}

#[test]
fn paragraphs_keep_their_measures() {
    let source = b"{\\rtf1\\pard\\qc\\li720\\ri100\\fi-360\\sb120\\sa240\\sl360\\slmult1\\tqr\\tx4000\\tx5000\\keepn A\\par\\pard\\qj B\\par\\par}";
    let document = again(source);
    let format = document.paragraphs[0].format;
    assert_eq!((format.align, format.left, format.right, format.first), (Align::Center, 720, 100, -360));
    assert_eq!((format.before, format.after, format.line, format.line_factor), (120, 240, 360, true));
    let words: Vec<_> = document.extra(format.extra).iter().map(|c| c.word.as_str()).collect();
    assert_eq!(words, ["tqr", "tx", "tx", "keepn"]);
    assert_eq!(document.paragraphs[1].format.align, Align::Justify);
    assert_eq!(document.paragraphs.len(), 3);
}

#[test]
fn lists_of_the_file_keep_their_numbers() {
    let source = br"{\rtf1{\*\listtable{\list{\listlevel\levelnfc0\levelstartat3{\leveltext\'02\'00);}{\levelnumbers\'01;}\fi-360\li720}
        {\listlevel\levelnfc0\levelstartat1{\leveltext\'03\'00.\'01;}{\levelnumbers\'01\'03;}\fi-360\li1440}\listid7}}
        {\*\listoverridetable{\listoverride\listid7\listoverridecount0\ls1}}
        \pard\ls1\ilvl0{\listtext 3)\tab}one\par\pard between\par\pard\ls1 two\par\ilvl1 deep\par}";
    let document = again(source);
    let mut counter = list::Counter::default();
    let markers: Vec<_> = document.paragraphs.iter().map(|p| counter.next(p.format.item, &document.lists)).collect();
    assert_eq!(markers, ["3)", "", "4)", "4.1"]);
    assert_eq!(document.paragraphs[0].format.left, 720);
}

#[test]
fn new_lists_count_like_the_editor() {
    let mut document = Document::default();
    let mut add = |words: &str, item: Option<(Marker, u8)>| {
        document.paragraphs.push(Paragraph {
            format: ParaFormat { item: item.map(|(marker, level)| Item { marker, level, list: 0 }), ..Default::default() },
            runs: vec![Run { style: Style::default(), content: Content::Text(words.into()) }],
            ..Default::default()
        })
    };
    let number = Some((Marker::Decimal, 0));
    add("a", number);
    add("x", Some((Marker::Bullet, 1)));
    add("b", number);
    add("text", None);
    add("c", number);
    add("d", Some((Marker::UpperRoman, 1)));
    let markers = |document: &Document| {
        let mut counter = list::Counter::default();
        document.paragraphs.iter().map(|p| counter.next(p.format.item, &document.lists)).collect::<Vec<_>>()
    };
    let expected = ["1.", "\u{25e6}", "2.", "", "1.", "I."];
    assert_eq!(markers(&document), expected);
    let mut read = again(&write(&document));
    assert_eq!(markers(&read), expected);
    // Items of the file and new ones side by side.
    let item = Some(Item { marker: Marker::Decimal, level: 0, list: 0 });
    read.paragraphs.push(Paragraph { format: ParaFormat { item, ..Default::default() }, ..Default::default() });
    assert_eq!(markers(&again(&write(&read))).last().unwrap(), "1.");
}

#[test]
fn lists_of_wordpad() {
    let source = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}{\f1\fnil\fcharset2 Symbol;}}\viewkind4\uc1
        \pard{\pntext\f1\'B7\tab}{\*\pn\pnlvlblt\pnf1\pnindent0{\pntxtb\'B7}}\fi-720\li720 a\par{\pntext\f1\'B7\tab}b\par\pard c\par}";
    let document = again(source);
    assert_eq!(text(&document), "a\nb\nc\n");
    let items: Vec<_> = document.paragraphs.iter().map(|p| p.format.item.is_some()).collect();
    assert_eq!(items, [true, true, false]);
}

#[test]
fn tables() {
    let source = br"{\rtf1 before\par\trowd\trgaph70\clbrdrt\brdrs\brdrw10\clcbpat1\cellx2000\clmgf\cellx5000
        \pard\intbl a\par b\cell c\cell\row\trowd\cellx2000\cellx5000\pard\intbl\cell d\cell\row\pard after\par}";
    let document = again(source);
    let places: Vec<_> = document.paragraphs.iter().map(|p| p.cell.map(|c| (c.row, c.column))).collect();
    assert_eq!(places, [None, Some((0, 0)), Some((0, 0)), Some((0, 1)), Some((1, 0)), Some((1, 1)), None]);
    assert_eq!(text(&document), "before\na\nb\nc\n\nd\nafter\n");
    let words: Vec<_> = document.rows[0].cells[0].controls.iter().map(|c| c.word.as_str()).collect();
    assert_eq!(words, ["clbrdrt", "brdrs", "brdrw", "clcbpat"]);
}

#[test]
fn tables_with_mistakes() {
    // Without a description, without an end, and at the end of the file.
    let document = again(br"{\rtf1\pard\intbl a\cell b\cell\row}");
    assert_eq!(document.rows[0].cells.len(), 2);
    assert!(document.paragraphs.last().unwrap().cell.is_none());
    again(br"{\rtf1\trowd\cellx100\cellx50\cellx900\pard\intbl a\cell}");
    let nested = read(br"{\rtf1\trowd\cellx900\pard\intbl\itap2 a\nestcell b\nestcell{\*\nesttableprops\trowd\cellx5\nestrow}\pard\intbl\cell\row}").unwrap();
    assert!(nested.losses.has(Losses::NESTED_TABLES));
    assert!(text(&nested).starts_with("a\tb"));
}

#[test]
fn links_and_fields() {
    let source = br#"{\rtf1 {\field{\*\fldinst{HYPERLINK "https://example.org/?a=1&b" \\o "tip"}}{\fldrslt{\ul\cf1 here}}} and
        {\field{\*\fldinst HYPERLINK \\l "place"}{\fldrslt there}}{\field{\*\fldinst{ PAGE }}{\fldrslt 7}}.\par}"#;
    let document = again(source);
    let runs = runs(&document);
    let link = |name: &str| document.link(runs.iter().find(|r| r.0 == name).unwrap().1.link).to_string();
    assert_eq!(link("here"), "https://example.org/?a=1&b");
    assert_eq!(link("there"), "#place");
    assert_eq!(link("."), "");
    assert_eq!((objects(&document)[0].kind, objects(&document)[0].label.as_str()), (ObjectKind::Field, "7"));
}

#[test]
fn pictures() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03rest";
    let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
    let source = format!("{{\\rtf1 a{{\\*\\shppict{{\\pict{{\\*\\picprop x}}\\pngblip\\picwgoal300\\picscalex50 {hex}}}}}{{\\nonshppict{{\\pict\\wmetafile8 00}}}}{{\\pict\\wmetafile8\\picwgoal9 0102}}b\\par}}");
    let document = again(source.as_bytes());
    let Content::Picture(picture) = &document.paragraphs[0].runs[1].content else { panic!() };
    assert_eq!(picture.data, png);
    assert_eq!((picture.width, dimensions(&picture.data)), (150, Some((2, 3))));
    assert_eq!(objects(&document)[0].raw, br"{\pict\wmetafile8\picwgoal9 0102}");
    let mut binary = b"{\\rtf1{\\pict\\pngblip\\bin28 ".to_vec();
    binary.extend_from_slice(&png[..28]);
    binary.extend_from_slice(b"}x}");
    let Content::Picture(picture) = &read(&binary).unwrap().paragraphs[0].runs[0].content else { panic!() };
    assert_eq!(picture.data, png[..28]);
}

#[test]
fn what_is_not_shown_stays() {
    let source = br"{\rtf1\ansi{\fonttbl{\f0\froman{\*\panose 02020603050405020304}Times;}}{\colortbl;\red1\green2\blue3;}{\stylesheet{\s0 Normal;}{\s1\b Title;}}
        {\info{\title My text}{\author A}}\paperw11906\paperh16838\margl1417{\header\pard top\par}{\footerf\pard\chpgn\par}
        \pard\s1\outlinelevel0 Head{\super\chftn{\footnote\pard Note text}}\par\pard a{\*\atnid AB}{\*\atnauthor Ab}\chatn{\*\annotation\pard Hm}\page b\par}";
    let document = again(source);
    assert_eq!(document.settings.iter().map(|c| c.word.as_str()).collect::<Vec<_>>(), ["paperw", "paperh", "margl"]);
    let kinds: Vec<_> = objects(&document).iter().map(|o| o.kind).collect();
    assert_eq!(kinds, [ObjectKind::Note, ObjectKind::Comment, ObjectKind::PageBreak]);
    assert_eq!(objects(&document)[0].label, "Note text");
    let file = String::from_utf8(write(&document)).unwrap();
    for part in [r"{\info{\title My text}{\author A}}", r"{\header\pard top\par}", r"\s1\outlinelevel0", r"\chftn {\footnote\pard Note text}",
        r"{\*\atnid AB}{\*\atnauthor Ab}\chatn {\*\annotation\pard Hm}", r"{\*\panose 02020603050405020304}", r"{\s1\b Title;}"] {
        assert!(file.contains(part), "{part} in {file}");
    }
}

#[test]
fn losses_are_named() {
    let lost = |source: &str| read(source.as_bytes()).unwrap().losses.0;
    assert_eq!(lost(r"{\rtf1{\*\bkmkstart _GoBack}{\*\bkmkend _GoBack}a\par}"), 0);
    assert_eq!(lost(r"{\rtf1{\*\bkmkstart here}a\par}"), Losses::BOOKMARKS);
    assert_eq!(lost(r"{\rtf1\sectd a\sect\sectd\cols2 b\par}"), Losses::SECTIONS);
    assert_eq!(lost(r"{\rtf1 a\par {\b"), Losses::DAMAGED);
    assert_eq!(lost(r"{\rtf1{\fonttbl{\f0\fcharset128 Mincho;}}\f0\'82\'a0\par}"), Losses::ENCODING);
    assert_eq!(lost(r"{\rtf1 a{\*\unheard x}\par}"), Losses::OTHER);
    assert_eq!(read(b"hello"), Err(Error::NotRtf));
}

#[test]
fn text_files_keep_their_form() {
    use plain::{Encoding::*, *};
    for (data, encoding, text) in [
        ("Grüße\n".as_bytes(), Utf8, "Grüße\n"),
        (b"\xef\xbb\xbfa\r\nb", Utf8Mark, "a\nb"),
        (b"\xff\xfea\0\xfc\0", Utf16Little, "aü"),
        (b"\xfe\xff\0a\x20\xac", Utf16Big, "a€"),
        (b"Gr\xfc\xdfe \x80", Western, "Grüße €"),
    ] {
        let file = read(data).unwrap();
        assert_eq!((file.encoding, file.text.as_str()), (encoding, text));
        assert_eq!(write(&file), data);
    }
    assert_eq!(read(b"a\0b"), None);
    let mixed = Plain { text: "ł".into(), encoding: Western, windows_lines: false };
    assert_eq!(write(&mixed), "ł".as_bytes());
    // Also the bytes that Windows-1252 has no letters for
    let all: Vec<u8> = (1..=255).filter(|b| *b != b'\r').collect();
    assert_eq!(write(&read(&all).unwrap()), all);
    for damaged in [&b"\xef\xbb\xbfa\xff"[..], b"\xff\xfea\0b", b"\xff\xfe\0\xd8a\0", b"\xfe\xff\xdc\0"] {
        assert_eq!(read(damaged), None);
    }
}

#[test]
fn a_level_without_text_shows_nothing() {
    let source = br"{\rtf1{\*\listtable{\list{\listlevel\levelnfc255\levelstartat1{\leveltext \'00;}{\levelnumbers;}}\listid1}}{\*\listoverridetable{\listoverride\listid1\listoverridecount0\ls1}}\pard\ls1\ilvl0 Heading\par}";
    let document = read(source).unwrap();
    assert_eq!(librtf::list::Counter::default().next(document.paragraphs[0].format.item, &document.lists), "");
}
