// SPDX-License-Identifier: MIT
//! Round-trip a delayed anyMail print job through the PDF writer and reader.
use super::{printing, FullMessage, PrintOptions, Window, PENDING};
use libpdf::{
    layout::{Glyph, Sheet},
    Command, Document, Segment,
};

/// The PDF stores outlines. Encode each test character in the triangle width
/// so the reader can tell two equally long messages apart without system fonts.
pub(super) fn glyph(c: char, _emoji: bool) -> Glyph {
    assert!(c as u32 <= 255);
    let width = c as u32 as f64 / 1000.;
    let path = vec![
        Segment::Move([0., 0.]),
        Segment::Line([width, 0.]),
        Segment::Line([0., 0.7]),
        Segment::Close,
    ];
    Glyph { advance: 0.6, path, picture: None }
}

fn lines(pdf: &Document, page: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut y = None;
    let mut body = false;
    for command in pdf.draw(page) {
        match command {
            // Ignore the identity transform inside each glyph form.
            Command::Transform(m) if m[0] != 1. => {
                // The page title and page numbers are smaller than the body.
                body = m[0] == 10.;
                if body && y != Some(m[5]) {
                    y = Some(m[5]);
                    lines.push(String::new());
                }
            }
            Command::Fill { path, .. } if body => {
                let Segment::Line([width, _]) = path[1] else {
                    panic!("unexpected outline")
                };
                lines
                    .last_mut()
                    .unwrap()
                    .push((width * 1000.).round() as u8 as char);
            }
            _ => {}
        }
    }
    lines
}

fn render(range: Option<(u32, u32)>) -> Option<Document> {
    let mut full = FullMessage::new();
    full.summary.subject = "Termin".into();
    full.text_body = "Raum Süd\u{c}14 Uhr".into();
    printing::show(&Window(42), &full);
    full.text_body = "Raum Ost\u{c}17 Uhr".into();
    let job = PENDING.with(|slot| slot.take().unwrap());
    let bytes = job(&PrintOptions::Pdf(Sheet {
        size: (400., 300.),
        range,
    }))?;
    Some(Document::open(bytes).expect("print job must produce a readable PDF"))
}

#[test]
fn original_message_survives_pdf_pagination() {
    let pdf = render(None).unwrap();
    assert_eq!(pdf.pages().len(), 2);
    assert_eq!(
        lines(&pdf, 0),
        [
            "From: ",
            "To: (none)",
            "Subject: Termin",
            "Date: ",
            "Raum Süd"
        ]
    );
    assert_eq!(lines(&pdf, 1), ["14 Uhr"]);
}

#[test]
fn pdf_range_selects_only_the_requested_page() {
    let pdf = render(Some((2, 2))).unwrap();
    assert_eq!(pdf.pages().len(), 1);
    assert_eq!(lines(&pdf, 0), ["14 Uhr"]);
    assert!(render(Some((3, 3))).is_none());
}
