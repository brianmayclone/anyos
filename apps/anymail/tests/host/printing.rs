// SPDX-License-Identifier: MIT
//! Exercise message selection at dialog time without a printer or a desktop.

use crate::message::FullMessage;
use std::cell::RefCell;

#[path = "../../src/ui/printing.rs"]
mod printing;

#[path = "../../src/ui/header.rs"]
mod header;

// Keep translated labels and dates stable across host locales.
pub(crate) mod i18n {
    pub fn t(label: &str) -> &str {
        label
    }
}

pub(crate) mod dates {
    pub fn shown(date: &str) -> String {
        date.to_owned()
    }
}

pub(crate) struct Window(u32);
pub(crate) enum PrintOptions {
    Text,
    #[cfg(feature = "pdf")]
    Pdf(libpdf::layout::Sheet),
}
type Render = Box<dyn FnOnce(&PrintOptions) -> Option<Vec<u8>>>;

thread_local! {
    static PENDING: RefCell<Option<Render>> = const { RefCell::new(None) };
}

pub(crate) fn print(
    owner: Option<&Window>,
    title: &str,
    render: impl FnOnce(&PrintOptions) -> Option<Vec<u8>> + 'static,
) {
    assert_eq!(owner.map(|w| w.0), Some(42));
    assert_eq!(title, "anyMail");
    PENDING.with(|slot| assert!(slot.replace(Some(Box::new(render))).is_none()));
}

pub(crate) fn text(title: &str, body: &str, tab: usize, options: &PrintOptions) -> Option<Vec<u8>> {
    assert_eq!((title, tab), ("anyMail", 4));
    match options {
        PrintOptions::Text => Some(body.as_bytes().to_vec()),
        #[cfg(feature = "pdf")]
        PrintOptions::Pdf(sheet) => libpdf::layout::text_pages(title, body, 10., tab, sheet, pdf::glyph),
    }
}

#[test]
fn delayed_print_keeps_the_original_message_and_a_fixed_job_title() {
    let mut full = FullMessage::new();
    full.summary.subject = "../../test.pdf".into();
    full.text_body = "First message".into();
    printing::show(&Window(42), &full);
    full.summary.subject = "Changed".into();
    full.text_body = "Second message".into();
    drop(full);
    let render = PENDING.with(|slot| slot.take().unwrap());
    assert_eq!(
        render(&PrintOptions::Text).unwrap(),
        b"From: \nTo: (none)\nSubject: ../../test.pdf\nDate: \n\nFirst message"
    );
}

#[test]
fn plain_body_wins_and_printing_adds_no_raw_headers_or_attachment_data() {
    let mut full = crate::mime::parse_message(
        b"From: Alex <alex@example.invalid>\r\n\
          To: Pat <pat@example.invalid>, team@example.invalid\r\n\
          Cc: copy@example.invalid\r\n\
          Subject: Report\r\nBcc: hidden@example.invalid\r\n\
          Content-Type: multipart/mixed; boundary=b\r\n\r\n\
          --b\r\nContent-Type: text/plain\r\n\r\nReport body\r\n\
          --b\r\nContent-Type: application/octet-stream\r\n\
          Content-Disposition: attachment; filename=hidden.bin\r\n\r\nSECRET\r\n--b--\r\n",
    );
    assert_eq!(full.bcc.len(), 1);
    assert_eq!(full.attachments.len(), 1);
    assert_eq!(full.text_body.trim(), "Report body");
    full.html_body = "<p>Alternative</p>".into();
    full.summary.date = "2026-12-29 09:00:00".into();
    assert_eq!(
        printing::document(&full).trim_end(),
        concat!(
            "From: \"Alex\" <alex@example.invalid>\n",
            "To: Pat, team@example.invalid\n",
            "Cc: copy@example.invalid\n",
            "Subject: Report\n",
            "Date: 2026-12-29 09:00:00\n",
            "Attachments: 1 attachment(s)\n\nReport body",
        )
    );
}

#[test]
fn whitespace_only_plain_body_uses_readable_html_text() {
    let mut full = FullMessage::new();
    full.summary.subject = "HTML".into();
    full.text_body = " \t\r\n".into();
    full.html_body = "<style>ignored</style><b>Öl &amp; Salz</b><script>hidden</script>".into();
    let document = printing::document(&full);
    let body = document.split_once("\n\n").unwrap().1;
    assert_eq!(body.trim(), "Öl & Salz");
}

#[cfg(feature = "pdf")]
#[path = "print_pdf.rs"]
mod pdf;
