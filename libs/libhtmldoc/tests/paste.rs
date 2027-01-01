// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What other programs put into the clipboard has to arrive as people saw it.

use std::rc::Rc;

use libdocument::length::{points, POINT};
use libdocument::*;
use libhtmldoc::{read, write};

fn paste(html: &str) -> (Document, Vec<Block>) {
    let mut document = Document::new();
    let blocks = read(html, &mut document).blocks;
    (document, blocks)
}

fn paragraph(block: &Block) -> &Paragraph {
    match block {
        Block::Paragraph(p) => p,
        other => panic!("{other:?}"),
    }
}

fn table(block: &Block) -> &Table {
    match block {
        Block::Table(t) => t,
        other => panic!("{other:?}"),
    }
}

/// Text with "1." or "•" before items, and cells in brackets.
fn text(document: &Document, blocks: &[Block]) -> Vec<String> {
    fn put(document: &Document, blocks: &[Block], numbers: &mut list::Numbers, out: &mut Vec<String>) {
        for block in blocks {
            match block {
                Block::Paragraph(p) => {
                    let item = document.styles.shape(p.style).item;
                    let item = p.own.item.unwrap_or(item);
                    let mark = item.and_then(|i| Some(format!("{}{} ", " ".repeat(i.level as usize), numbers.next(&document.lists, i)?)));
                    out.push(mark.unwrap_or_default() + p.text());
                }
                Block::Table(t) => {
                    for row in &t.rows {
                        for cell in &row.cells {
                            out.push(format!("[{}{}", cell.span, if cell.merge == Merge::Above { "^" } else { "" }));
                            put(document, &cell.blocks, numbers, out);
                        }
                        out.push("/".into());
                    }
                }
                Block::Kept(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    put(document, blocks, &mut Default::default(), &mut out);
    out
}

fn texts(html: &str) -> Vec<String> {
    let (document, blocks) = paste(html);
    text(&document, &blocks)
}

/// The same after writing and reading once more.
fn again(html: &str) -> (Document, Vec<Block>) {
    let (first, blocks) = paste(html);
    let written = write(&blocks, &first);
    let (second, new) = paste(&written);
    assert_eq!(text(&first, &blocks), text(&second, &new), "{written}");
    // Styles have become values of the letters now, and nothing changes any more.
    let written = write(&new, &second);
    let (third, last) = paste(&written);
    assert_eq!(write(&last, &third), written);
    (second, new)
}

#[test]
fn letters() {
    let (_, blocks) = again("a <b>bold <i>both</i></b> <u>u</u><s>s</s> x<sup>2</sup> <span style='color:#f00;font-size:20px;font-family:\"EB Garamond\", serif'>red</span>");
    let p = paragraph(&blocks[0]);
    assert_eq!(p.text(), "a bold both us x2 red");
    let own: Vec<_> = p.runs().map(|(r, s)| (&p.text()[r], &*s.own)).collect();
    assert!(own.iter().any(|(t, o)| *t == "both" && o.bold == Some(true) && o.italic == Some(true)));
    assert!(own.iter().any(|(t, o)| *t == "2" && o.shift == Some(Shift::Super)));
    let red = own.last().unwrap().1;
    assert_eq!((red.colour, red.size, red.font.as_deref()), (Some(Colour::Rgb(0xFF0000)), Some(30), Some("EB Garamond")));
    // Nothing is set that the document has anyway.
    let (_, blocks) = paste("<span style='color:rgb(0, 0, 0);font-weight:400;font-style:normal;text-decoration:none;background-color:#fff;font-size:11pt'>plain</span>");
    assert!(paragraph(&blocks[0]).spans()[0].own.is_empty());
}

#[test]
fn spaces_and_breaks() {
    assert_eq!(texts("<p>  a \n b <b> c</b> </p>\n <p>d<br>\n e<br></p><p><br></p><p>&nbsp;</p><p></p>"), ["a b c", "d\u{2028}e", "", ""]);
    assert_eq!(texts("<div>a</div>b<div>c<div>d</div></div>e"), ["a", "b", "c", "d", "e"]);
    assert_eq!(texts("<pre>\ta  b\n c</pre>"), ["\ta  b\u{2028} c"]);
    assert_eq!(texts("a<span class='Apple-converted-space'>&nbsp;</span>b&nbsp;c"), ["a b\u{a0}c"]);
    assert_eq!(texts("<p style='white-space:pre-wrap'>a  b </p>"), ["a  b "]);
    again("<p style='white-space:pre-wrap'> a\t b  </p><p>x<br><br></p>");
}

#[test]
fn broken_html_is_read_as_browsers_do() {
    assert_eq!(texts("<p>a<p>b <i>c</p>d</i> 1 < 2 &amp; &unknown; &#8364;&#x41;&#150;"), ["a", "b c", "d 1 < 2 & &unknown; €A–"]);
    assert_eq!(texts("<p>a<b>b<p>c</b>d"), ["ab", "cd"]);
    assert_eq!(texts("a</div></p></table></td>b<table>c<tr><td>d"), ["ab", "c", "[1", "d", "/"]);
    assert_eq!(texts("a<script>if (a<b) '</p>'</script><style>p{color:red}</style><!-- x > --><title>t</title>b<![if x]>c<![endif]>"), ["abc"]);
}

#[test]
fn headings_and_blocks() {
    let (document, blocks) = again("<h1>One</h1><h2 style='text-align:center'>Two</h2><h5>Five</h5><blockquote>Said</blockquote><p style='margin:6pt 0 0 12pt;line-height:1.5'>x</p>");
    let style = |n: usize| paragraph(&blocks[n]).style.map(|s| document.styles.get(s).unwrap().key.as_str());
    assert_eq!((style(0), style(1), style(2)), (Some("Heading1"), Some("Heading2"), None));
    assert_eq!(paragraph(&blocks[1]).own.align, Some(Align::Centre));
    let last = &paragraph(&blocks[4]).own;
    assert_eq!((last.before, last.after, last.left, last.line), (Some(points(6)), Some(0), Some(points(12)), Some(LineHeight::Factor(300))));
}

#[test]
fn lists() {
    let html = "<ul><li>a<li>b<ol><li>c</li><li>d</li></ol></li><li><p>e</p><p>f</p></li></ul><ol start=3 type=a><li>g<li></ol><ol><li>h</ol>";
    assert_eq!(texts(html), ["• a", "• b", " 1. c", " 2. d", "• e", "f", "c. g", "d. ", "1. h"]);
    again(html);
    // Google Docs puts lists directly into lists.
    let html = "<ol><li>a</li><ol><li style='list-style-type:lower-alpha'>b</li></ol><li>c</li><ul><li>d</li></ul><li>e</li></ol>";
    assert_eq!(texts(html), ["1. a", " a. b", "2. c", " • d", "3. e"]);
    again(html);
    assert_eq!(texts("<ul><li><ul><li>x</ul></ul>"), ["• ", " • x"]);
    again("<ol><li>a<li><h2>b</h2><li>c</ol>");
}

#[test]
fn lists_of_word() {
    let item = |level, mark, text| {
        format!("<p class=MsoListParagraph style='margin-left:36.0pt;text-indent:-18.0pt;mso-list:l0 level{level} lfo1'><![if !supportLists]><span style='mso-list:Ignore'>{mark}<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp; </span></span><![endif]>{text}<o:p></o:p></p>")
    };
    let html = ["<html xmlns:o=x><head><style><!-- @page Section1 {size:1cm;} p.MsoNormal, li.x {color:red;} --></style></head><body><!--StartFragment-->",
        &item(1, "1.", "a"), &item(2, "a)", "b"), &item(1, "2.", "c"), "<p class=MsoNormal>d<span style='mso-tab-count:1'>&nbsp;&nbsp; </span>e<o:p>&nbsp;</o:p></p></body>"].concat();
    assert_eq!(texts(&html), ["1. a", " a. b", "2. c", "d\te\u{a0}"]);
    let (_, blocks) = paste(&html);
    assert_eq!(paragraph(&blocks[3]).spans()[0].own.colour, Some(Colour::Rgb(0xFF0000)));
}

#[test]
fn tables() {
    let html = "<table><thead><tr><th>A<th>B<th>C<tbody><tr><td rowspan=2>x<td colspan=2>y<tr><td>z</table>";
    assert_eq!(texts(html), ["[1", "A", "[1", "B", "[1", "C", "/", "[1", "x", "[2", "y", "/", "[1^", "", "[1", "z", "[1", "", "/"]);
    let (_, blocks) = again(html);
    let t = table(&blocks[0]);
    assert!(t.rows[0].header && !t.rows[1].header && t.grid.len() == 3);
    // Cells that reach out of the table, and into each other.
    again("<table><tr><td rowspan=9>a<td>b<tr><td colspan=99 rowspan=0>c<tr><tr><td>d</table>");
    assert_eq!(texts("<table><tr><td>a<table><tr><td>b</table>c</table>"), ["[1", "a", "[1", "b", "/", "c", "/"]);
}

#[test]
fn cells_of_anycal() {
    let html = "<table style=\"border-collapse:collapse\"><tr><td style=\"font-weight:bold;background:#ffcc00;border-bottom:1px solid #ff0000;\">Sum</td>\
        <td style=\"text-align:right;\">1.5</td></tr><tr><td></td><td>a<br>b</td></tr></table>";
    let (_, blocks) = again(html);
    let t = table(&blocks[0]);
    let first = &t.rows[0].cells[0];
    assert_eq!(first.ground, Colour::Rgb(0xFFCC00));
    assert_eq!(first.bottom, Some(Border { width: 9525, colour: Colour::Rgb(0xFF0000), gap: 0 }));
    assert_eq!(paragraph(&first.blocks[0]).spans()[0].own.bold, Some(true));
    assert_eq!(paragraph(&t.rows[0].cells[1].blocks[0]).own.align, Some(Align::Right));
    assert_eq!(paragraph(&t.rows[1].cells[1].blocks[0]).text(), "a\u{2028}b");
    let (_, blocks) = again("<center><table width='50%'><col width='1*'><col width='3*'><tr><td>a<td>b</table></center><table style='margin-left:9pt;width:90pt'><tr><td>c</table>");
    let [first, second] = [0, 1].map(|n| table(&blocks[n]));
    assert_eq!((first.format.align, first.grid[0] * 3), (Align::Centre, first.grid[1]));
    assert_eq!((second.format.left, &second.grid[..]), (points(9), &[points(90)][..]));
    // No wider than the page.
    let wide = format!("<table><tr>{}</table>", "<td width=300>x".repeat(20));
    let (document, blocks) = paste(&wide);
    let page = &document.section.page;
    assert!(table(&blocks[0]).grid.iter().sum::<i64>() <= page.width - page.left - page.right);
}

#[test]
fn words_fit_into_their_columns() {
    let grid = |html: &str| table(&paste(html).1[0]).grid.clone();
    // A column of a sheet, narrower than its word in the letters of a document.
    let own = grid("<table><colgroup><col width=30><col width=200></colgroup><tr><td>Summe<td>x</table>");
    assert!(own[0] > points(33) && own[0] < points(60), "{own:?}");
    assert_eq!(own[1], points(150));
    // Large letters need more, spaces end a word.
    let large = grid("<table><col width=30><tr><td style='font-size:22pt'>Summe</table>");
    assert!(large[0] > own[0] * 3 / 2);
    assert_eq!(grid("<table><col width=80><tr><td>one two three four five six</table>"), [points(60)]);
    // The table keeps its width if the words have room in it.
    let fixed = grid("<table style='width:150pt'><col width=20><col width=180><tr><td>Summe<td>x</table>");
    assert!(fixed[0] > points(33) && (points(150) - fixed.iter().sum::<i64>()).abs() < 10, "{fixed:?}");
    // One endless word leaves the others their place.
    let (document, blocks) = paste(&format!("<table><tr><td>{}<td>Summe</table>", "x".repeat(5000)));
    let (page, grid) = (&document.section.page, &table(&blocks[0]).grid);
    assert!(grid[1] > points(33) && grid.iter().sum::<i64>() <= page.width - page.left - page.right, "{grid:?}");
}

#[test]
fn links_lead_only_out() {
    let (_, blocks) = again("<a href='https://example.org/?a=1&amp;b=2' style='color:blue'><span style='color:blue;text-decoration:underline'>x</span></a>");
    let span = &paragraph(&blocks[0]).spans()[0];
    assert_eq!(span.link.as_deref(), Some("https://example.org/?a=1&b=2"));
    assert!(span.own.is_empty());
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "#here", "data:text/html,x", " java\nscript:x", "page.html"] {
        let (_, blocks) = paste(&format!("<a href='{bad}'>x</a>"));
        assert_eq!(paragraph(&blocks[0]).spans()[0].link, None, "{bad}");
    }
}

#[test]
fn pictures_only_from_the_copy_itself() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAGAAAAAwCAIAAAA=";
    let (document, blocks) = again(&format!("a<img width=48 alt='A \"b\"' src='data:image/gif;base64,{png}'>b"));
    let Some(Object::Picture(picture)) = paragraph(&blocks[0]).objects().first() else { panic!() };
    assert_eq!((picture.width, picture.height, picture.about.as_str()), (36 * POINT, 18 * POINT, "A \"b\""));
    assert_eq!((document.media[0].kind.as_str(), document.media[0].data.len()), ("png", 29));
    let mut document = Document::new();
    let pasted = read("<img src='https://example.org/a.png' alt='Sun'><img src='file:///a.png'><img src='x' width=1 height=1>", &mut document);
    assert_eq!(text(&document, &pasted.blocks), ["Sun"]);
    assert_eq!(pasted.losses, [Loss::Other("Pictures that are not part of the copy".into())]);
    assert!(document.media.is_empty());
}

#[test]
fn text_of_dark_pages_is_seen_on_paper() {
    let (_, blocks) = paste("<span style='color:#eee'>a</span><span style='color:#eee;background:#222'>b</span>");
    let p = paragraph(&blocks[0]);
    assert_eq!(p.spans()[0].own.colour, None);
    assert_eq!(p.spans()[1].own.colour, Some(Colour::Rgb(0xEEEEEE)));
}

#[test]
fn styles_are_written_out() {
    let document = Document::new();
    let heading = document.styles.by_key("Heading1", StyleKind::Paragraph).unwrap();
    let mut hidden = Paragraph::styled("Title", heading);
    hidden.push("secret", Span { own: Rc::new(Letters { hidden: Some(true), ..Default::default() }), ..Default::default() });
    let html = write(&[Block::Paragraph(Rc::new(hidden))], &document);
    assert!(html.starts_with("<h1 ") && html.contains("font-size:18pt") && html.contains("font-weight:bold"), "{html}");
    assert!(!html.contains("secret"));
}

/// HTML that was made to take long or much memory.
#[test]
fn prepared_input_ends() {
    let start = std::time::Instant::now();
    let many = 100_000;
    let rules = format!("<style>{}</style>{}", ".a{color:red}".repeat(many), "<p class=a>x".repeat(many));
    let (_, blocks) = paste(&rules);
    assert_eq!(paragraph(&blocks[0]).spans()[0].own.colour, Some(Colour::Rgb(0xFF0000)));
    // Rows that have only cells from above are not there.
    let (_, blocks) = paste(&format!("<table><tr>{}{}", "<td rowspan=0>".repeat(63), "<tr>".repeat(many)));
    assert_eq!(table(&blocks[0]).rows.len(), 1);
    // Few letters, but many cells.
    let mut document = Document::new();
    let html = format!("<table><tr>{}{}", "<td rowspan=0>".repeat(62), "<tr><td>".repeat(many));
    let pasted = read(&html, &mut document);
    assert!(table(&pasted.blocks[0]).rows.len() < 10_000 && !pasted.losses.is_empty());
    paste(&"x <br>".repeat(many));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn large_input_ends() {
    let start = std::time::Instant::now();
    for piece in ["<div>", "<table><tr><td>", "<b>", "<li>", "<p><br>", "<!--", "<a b='", "&", "<tr><td rowspan=999>", "<ul>", "</b>", "<td colspan=63>", "<br>", "<style>", "a<i>b</i>"] {
        let html = piece.repeat((4 << 20) / piece.len());
        let mut document = Document::new();
        read(&html, &mut document);
        read(&format!("<table>{html}"), &mut document);
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
