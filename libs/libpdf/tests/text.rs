use libpdf::object::Value;
use libpdf::{font, Command, Document, Lack, Substitutes};

fn file(objects: &[&str]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    for (n, object) in objects.iter().enumerate() {
        out.extend(format!("{} 0 obj\n{object}\nendobj\n", n + 1).bytes());
    }
    out.extend(b"trailer << /Root 1 0 R >>\n%%EOF");
    out
}
fn page(contents: &str, resources: &str, more: &[&str]) -> Document {
    let stream = format!("<< /Length {} >>\nstream\n{contents}\nendstream", contents.len());
    let node = format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << {resources} >> >>");
    let mut all = vec!["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", &node, &stream];
    all.extend(more);
    let mut d = Document::open(file(&all)).unwrap();
    let load = |name: &str| font::load(std::fs::read(format!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/{}.ttf"), name)).unwrap());
    d.substitutes = Substitutes { sans: [load("inter-regular"), load("inter-bold"), None, None], symbols: load("dejavu-sans"), ..Default::default() };
    d
}
const FONT: &str = "/Font << /F << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>";

#[test]
fn letters_have_characters_places_and_outlines() {
    let shown = page("BT /F 10 Tf 20 50 Td (Gr\\374\\337e A) Tj 0 -12 Td [(ab) -1000 (c)] TJ ET", FONT, &[]).show(0);
    let text: String = shown.letters.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(text, "Grüße Aabc");
    // Helvetica has 778 thousandths for G, 556 for a and b.
    assert!((shown.letters[0].along[0] - 7.78).abs() < 1e-6 && shown.letters[0].at == [20., 50.]);
    let c = &shown.letters[9];
    assert!((c.at[0] - (20. + 5.56 * 2. + 10.)).abs() < 1e-6 && c.at[1] == 38., "{:?}", c.at);
    assert_eq!((shown.runs.len(), shown.runs[1].first, shown.runs[1].count), (2, 7, 3));
    assert_eq!(shown.lacks.iter().collect::<Vec<_>>(), [&Lack::Font("Helvetica".into())]);
    let fills = shown.commands.iter().filter(|c| matches!(c, Command::Fill { path, .. } if path.len() > 10)).count();
    assert_eq!(fills, 2);
}

#[test]
fn text_state_belongs_to_the_saved_state() {
    let shown = page("BT /F 10 Tf ET q 2 0 0 2 0 0 cm BT /F 5 Tf 10 10 Td (a) Tj ET Q BT 1 1 Td (a) Tj ET BT 3 Tr (a) Tj ET", FONT, &[]).show(0);
    let widths: Vec<f64> = shown.letters.iter().map(|l| (l.along[0] * 100.).round() / 100.).collect();
    assert_eq!((widths, shown.letters[0].at), (vec![5.56; 3], [20., 20.]));
    // Text that is not seen can still be selected.
    assert_eq!(shown.commands.iter().filter(|c| matches!(c, Command::Fill { .. })).count(), 2);
}

#[test]
fn text_that_is_not_seen_lacks_no_font() {
    let shown = page("BT 3 Tr /F 10 Tf 20 50 Td (ab) Tj ET", FONT, &[]).show(0);
    assert_eq!((shown.letters.len(), shown.lacks.len()), (2, 0));
}

#[test]
fn names_tables_and_joined_letters() {
    let shown = page("BT /F 10 Tf (AB) Tj /G 10 Tf <00010002> Tj ET",
        "/Font << /F << /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Differences [65 /fi /Zcaron] >> >>
          /G << /Subtype /Type0 /BaseFont /X /Encoding /Identity-H /ToUnicode 5 0 R /DescendantFonts [<< /Subtype /CIDFontType2 /DW 500 /W [2 [250]] >>] >> >>",
        &["<< /Length 74 >>\nstream\n1 beginbfrange <0001> <0002> [<00660066> <20AC>] endbfrange                 \nendstream"]).show(0);
    let text: Vec<&str> = shown.letters.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(text, ["fi", "Ž", "ff", "€"]);
    assert_eq!((shown.letters[2].along[0], shown.letters[3].along[0]), (5., 2.5));
}

#[test]
fn drawn_letters_patterns_and_pictures_between_commands() {
    let shown = page("BT /T 10 Tf (a) Tj ET /Pattern cs /P scn 0 0 20 10 re f BI /W 2 /H 1 /BPC 8 /CS /G ID \x01\x02 EI 0 g 0 0 1 1 re f",
        "/Font << /T << /Subtype /Type3 /FontMatrix [0.1 0 0 0.1 0 0] /FirstChar 97 /Widths [8] /Encoding << /Differences [97 /x] >> /CharProcs << /x 5 0 R >> >> >>
         /Pattern << /P 6 0 R >>",
        &["<< /Length 27 >>\nstream\n8 0 0 0 8 8 d1 0 0 7 7 re f\nendstream",
          "<< /PatternType 1 /PaintType 1 /BBox [0 0 5 5] /XStep 10 /YStep 10 /Length 14 >>\nstream\n0 0 5 5 re f  \nendstream"]).show(0);
    assert_eq!((shown.letters.len(), shown.letters[0].along[0]), (1, 8.));
    assert!(shown.commands.contains(&Command::Transform([1., 0., 0., 1., 10., 0.])));
    let picture = shown.commands.iter().find_map(|c| if let Command::Picture(p) = c { Some(p.pixels.to_vec()) } else { None });
    assert_eq!(picture.unwrap(), [1, 1, 1, 255, 2, 2, 2, 255]);
    assert!(matches!(&shown.commands[shown.commands.len() - 2], Command::Fill { path, .. } if path.len() == 5));
}

#[test]
fn a_later_object_wins_over_one_in_an_object_stream() {
    let inner = "3 0 << /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>";
    let mut data = file(&["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"]);
    data.extend(format!("\n9 0 obj << /Type /ObjStm /N 1 /First 4 /Length {} >>\nstream\n{inner}\nendstream\nendobj\n", inner.len()).bytes());
    assert_eq!(Document::open(data.clone()).unwrap().pages()[0].media, [0., 0., 10., 10.]);
    let mut later = data.clone();
    later.extend(b"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 77 10] >> endobj\n");
    assert_eq!(Document::open(later).unwrap().pages()[0].media, [0., 0., 77., 10.]);
    // And the other way round.
    let mut before = b"%PDF-1.7\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 77 10] >> endobj\n".to_vec();
    before.extend(&data[9..]);
    assert_eq!(Document::open(before).unwrap().pages()[0].media, [0., 0., 10., 10.]);
}

#[test]
fn circles_come_to_an_end() {
    let d = page("/X Do BT /T 1 Tf (aaaa) Tj ET /S gs 0 0 9 9 re f", "/XObject << /X 5 0 R >> /ExtGState << /S << /SMask << /S /Alpha /G 5 0 R >> >> >>
        /Font << /T << /Subtype /Type3 /Encoding << /Differences [97 /x] >> /CharProcs << /x 6 0 R >> /Resources 7 0 R >> >>", &[
        "<< /Subtype /Form /BBox [0 0 9 9] /Resources << /XObject << /X 5 0 R >> /ExtGState << /S << /SMask << /S /Alpha /G 5 0 R >> >> >> >> /Length 18 >>\nstream\n/X Do /S gs /X Do \nendstream",
        "<< /Length 20 >>\nstream\nBT /T 1 Tf (a) Tj ET\nendstream",
        "<< /Font << /T << /Subtype /Type3 /Encoding << /Differences [97 /x] >> /CharProcs << /x 6 0 R >> /Resources 7 0 R >> >> >>",
    ]);
    let start = std::time::Instant::now();
    d.show(0);
    let pages = Document::open(file(&["<< /Type /Catalog /Pages 2 0 R >>", "<< /Kids [2 0 R 3 0 R] /Parent 3 0 R >>", "<< /Kids [2 0 R] /Parent 2 0 R >>"])).unwrap();
    assert!(pages.pages().len() < 200_000 && start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// Files with every part this crate reads, cut off everywhere and with wrong bytes.
#[test]
fn damaged_files_do_no_harm() {
    let start = std::time::Instant::now();
    let inner = "8 0 << /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>";
    let mut data = file(&["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Annots [6 0 R] /Resources << /Font << /F 8 0 R /G << /Subtype /Type0 /DescendantFonts [<< /W [1 [500] 3 9 200] >>] /ToUnicode 5 0 R >> >> >> >>",
        "<< /Length 95 >>\nstream\nBT /F 9 Tf 5 5 Td (Text) Tj /G 9 Tf <00010002> Tj ET BI /W 2 /H 2 /BPC 8 /CS /G ID abcd EI 0 0 5 5 re f\nendstream",
        "<< /Length 60 >>\nstream\n1 beginbfrange <0001> <0002> <0041> endbfrange              \nendstream",
        "<< /Subtype /Square /Rect [0 0 9 9] /AP << /N 7 0 R >> >>", "<< /Subtype /Form /BBox [0 0 9 9] /Length 12 >>\nstream\n0 0 9 9 re f\nendstream"]);
    data.extend(format!("\n9 0 obj << /Type /ObjStm /N 1 /First 4 /Length {} >>\nstream\n{inner}\nendstream\nendobj\n", inner.len()).bytes());
    let look = |data: Vec<u8>| {
        if let Some(d) = Document::open(data) {
            for i in 0..d.pages().len().min(3) {
                d.show(i);
                d.annotations(i).into_iter().for_each(|n| { d.show_annotation(n); });
            }
        }
    };
    (0..data.len()).for_each(|n| look(data[..n].to_vec()));
    let mut seed = 7u32;
    for _ in 0..6000 {
        let mut bad = data.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let at = (seed >> 8) as usize % bad.len();
            bad[at] = b"0123456789<>[]()/ R\xff"[(seed >> 4) as usize % 20];
        }
        look(bad);
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

#[test]
fn damaged_fonts_do_no_harm() {
    let whole = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/inter-regular.ttf")).unwrap();
    let mut seed = 3u32;
    for round in 0..60 {
        let mut bad = whole.clone();
        for _ in 0..40 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            // Mostly the tables at the beginning, which lead everywhere.
            let at = (seed >> 7) as usize % if round % 2 == 0 { 400 } else { bad.len() };
            bad[at] = (seed >> 20) as u8;
        }
        if let Some(f) = font::load(bad) {
            for c in 32..400 {
                let glyph = f.character(c);
                f.outline(glyph);
                f.advance(glyph);
                f.used_by(glyph);
            }
        }
    }
    let _ = Value::Null;
}

#[test]
fn small_files_do_not_grow_without_limit() {
    // One letter of 40000 points takes 400 bytes, and it is shown many times.
    let mut glyph = vec![0u8, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    glyph.extend(39_999u16.to_be_bytes());
    glyph.extend([0, 0]);
    (0..157).for_each(|_| glyph.extend([57, 255]));
    let mut head = vec![0u8; 54];
    head[18..20].copy_from_slice(&[3, 232]);
    let mut loca = vec![0u8, 0];
    loca.extend((glyph.len() as u16 / 2).to_be_bytes());
    let mut data = vec![0u8, 1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0];
    let mut at = 12 + 48;
    for (tag, table) in [(b"glyf", &glyph), (b"head", &head), (b"loca", &loca)] {
        data.extend(tag);
        data.extend([0; 4]);
        data.extend((at as u32).to_be_bytes());
        data.extend((table.len() as u32).to_be_bytes());
        at += table.len();
    }
    [&glyph, &head, &loca].into_iter().for_each(|t| data.extend(t));
    let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
    let font = format!("<< /Filter /ASCIIHexDecode /Length {} >>\nstream\n{hex}>\nendstream", hex.len() + 1);
    let resources = "/Font << /F << /Subtype /Type0 /BaseFont /X /Encoding /Identity-H /DescendantFonts [<< /DW 500 /FontDescriptor << /FontFile2 5 0 R >> >>] >> >>";
    let shown = page(&format!("BT /F 10 Tf <{}> Tj ET", "0000".repeat(500)), resources, &[&font]).show(0);
    let parts: usize = shown.commands.iter().map(|c| if let Command::Fill { path, .. } = c { path.len() } else { 0 }).sum();
    assert!(parts > 100_000 && parts <= 2_000_000, "{parts}");
    assert!(shown.lacks.contains(&Lack::Limit) && shown.letters.len() == 500);
    // The tiles of a pattern share their picture.
    let shown = page("/Pattern cs /P scn 0 0 100 100 re f", "/Pattern << /P 5 0 R >>", &[
        "<< /PatternType 1 /PaintType 1 /BBox [0 0 9 9] /XStep 10 /YStep 10 /Length 33 >>\nstream\nBI /W 1 /H 1 /BPC 8 /CS /G ID a EI\nendstream"]).show(0);
    let pictures: Vec<_> = shown.commands.iter().filter_map(|c| if let Command::Picture(p) = c { Some(p.pixels.as_ptr()) } else { None }).collect();
    assert!(pictures.len() > 50 && pictures.iter().all(|p| *p == pictures[0]));
}

#[test]
fn a_range_of_letters_can_begin_at_zero() {
    let shown = page("BT /G 10 Tf <004100E4> Tj ET",
        "/Font << /G << /Subtype /Type0 /BaseFont /X /Encoding /Identity-H /ToUnicode 5 0 R /DescendantFonts [<< /Subtype /CIDFontType2 /DW 500 >>] >> >>",
        &["<< /Length 60 >>\nstream\n1 beginbfrange <0000> <00FF> <0000> endbfrange              \nendstream"]).show(0);
    let text: Vec<&str> = shown.letters.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(text, ["A", "ä"]);
}
