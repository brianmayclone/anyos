extern crate alloc;

#[path = "../../src/mail/attach_check.rs"]
pub mod attach_check;
#[path = "../../src/mail/base64.rs"]
pub mod base64;
#[path = "../../src/mail/quoted_printable.rs"]
pub mod quoted_printable;
#[path = "../../src/mail/rfc2047.rs"]
pub mod rfc2047;
#[path = "../../src/mail/rfc2822.rs"]
pub mod rfc2822;
#[path = "../../src/mail/message.rs"]
pub mod message;
#[path = "../../src/mail/mime.rs"]
pub mod mime;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_words_preserve_space_before_plain_text() {
        let raw = b"=?UTF-8?Q?Hello?= world";
        assert_eq!(rfc2047::decode_header_bytes(raw), "Hello world");
        assert_eq!(rfc2047::decode_header_bytes(b"=?UTF-8?Q?Hello?= =?UTF-8?Q?_world?="), "Hello world");
    }

    #[test]
    fn decodes_multipart_body_and_binary_attachment() {
        let raw = b"From: Alice <alice@example.invalid>\r\nSubject: =?UTF-8?Q?Gr=C3=BCsse?=\r\nContent-Type: multipart/mixed; boundary=test\r\n\r\n--test\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nGr=C3=BCsse\r\n--test\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=sample.bin\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n--test--\r\n";
        let full = mime::parse_message(raw);
        assert_eq!(full.summary.subject, "Grüsse");
        assert!(full.text_body.contains("Grüsse"));
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "sample.bin");
        assert_eq!(full.attachments[0].data, [0, 1, 2, 255]);
    }

    #[test]
    fn dates_with_a_zone_are_moments() {
        assert_eq!(rfc2822::moment(&rfc2822::parse_date("Thu, 1 Jan 1970 01:00:00 +0100")), Some(0));
        assert_eq!(rfc2822::moment("1969-12-31 19:30:00 -0530"), Some(3600));
        assert_eq!(rfc2822::moment("2026-01-03 11:00:00"), None);
        assert_eq!(rfc2822::moment("not a date at all, says Müller"), None);
    }

    #[test]
    fn truncated_and_non_utf8_messages_do_not_panic() {
        let samples: &[&[u8]] = &[b"", b"\xff\xfe\0", b"Subject: =?UTF-8?Q?broken", b"Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Transfer-Encoding: base64\r\n\r\n!a=", b"Subject: \xf0\x9f\x98\x80\r\n\r\nbody"];
        for raw in samples {
            for end in 0..=raw.len() {
                let _ = mime::parse_message(&raw[..end]);
                let _ = rfc2047::decode_header_bytes(&raw[..end]);
                let _ = quoted_printable::decode(&raw[..end]);
            }
        }
    }

    #[test]
    fn attachment_reference_is_detected() {
        use attach_check::mentioned_attachment as m;
        assert_eq!(m("", "Hallo Peter,\r\nanbei die Zahlen für Q3.\r\n"), Some("anbei"));
        assert!(m("", "Die Zahlen findest du im Anhang.").is_some());
        assert!(m("", "Ich habe dir die Datei angehängt.").is_some());
        assert!(m("", "Please find attached the report.").is_some());
        assert!(m("", "See the attachment.").is_some());
        assert!(m("", "Voir le fichier ci-joint.").is_some());
        assert!(m("Rechnung anbei", "").is_some());
    }

    #[test]
    fn no_false_positive_for_quotes_signature_and_plain_text() {
        use attach_check::mentioned_attachment as m;
        assert_eq!(m("Treffen", "Hallo,\r\nwir sehen uns morgen.\r\n"), None);
        // Word boundaries: "Solaranlage", "Bahnhang" must not match.
        assert_eq!(m("", "Die Solaranlage läuft. Der Bahnhang ist steil."), None);
        // Quoted original and attribution block.
        assert_eq!(m("Re: Zahlen", "Danke!\r\n\r\nOn Mon, Peter wrote:\r\n> anbei die Zahlen\r\n"), None);
        assert_eq!(m("", "Danke!\r\n> Anbei die Zahlen\r\n"), None);
        // Signature after the "-- " separator.
        assert_eq!(m("", "Bis morgen\r\n-- \r\nAttachments are confidential.\r\n"), None);
        // Forwarded original.
        assert_eq!(m("", "FYI\r\n---------- Forwarded message ----------\r\nanbei\r\n"), None);
    }
}
