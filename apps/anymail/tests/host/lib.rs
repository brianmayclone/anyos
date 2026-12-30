extern crate alloc;

#[cfg(test)]
extern crate self as libtls;
#[cfg(test)]
#[path = "../../../../libs/libtls/src/crypto/sha256.rs"]
pub mod sha256;
#[cfg(test)]
pub mod crypto {
    pub use crate::sha256;
}

// Stand in for the guest clock and message-ID sources.
#[cfg(test)]
extern crate self as anyos_std;
#[cfg(test)]
pub mod process {
    pub fn getpid() -> u32 {
        std::process::id()
    }
}
#[cfg(test)]
pub mod sys {
    pub fn uptime_ms() -> u32 {
        42
    }
    // Constant within a process to exercise the counter even with repeated bytes.
    pub fn random(buf: &mut [u8]) -> u32 {
        buf.fill(0x5a);
        buf[..4].copy_from_slice(&std::process::id().to_le_bytes());
        buf.len() as u32
    }

    pub fn time(buf: &mut [u8]) {
        buf.copy_from_slice(&[0xea, 7, 1, 2, 12, 0, 0, 0]);
    }
}
#[cfg(test)]
#[path = "../../src/mail/compose.rs"]
mod compose;

#[cfg(test)]
#[path = "../../src/ui/attachment_names.rs"]
mod attachment_names;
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
use message::MessageSummary;
#[cfg(test)]
#[path = "../../src/conversation.rs"]
mod conversation;
#[cfg(test)]
#[path = "../../src/ui/thread_rows.rs"]
mod thread_rows;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_identity_uses_the_stored_message_even_when_display_changes() {
        let original = b"Message-ID: <outer@example.invalid>\r\n\r\nStored";
        let shown = b"Message-ID: <inner@example.invalid>\r\n\r\nVisible";
        let mut row = mime::parse_headers_only(original);
        row.uid = 42;
        let msg = mime::parse_for_display(original, shown);
        assert_ne!(msg.summary.message_id, row.message_id);
        let id = compose::DraftId::new("local", row.uid, &msg.raw);
        let rows = [row];
        assert_eq!(id.position("local", &rows, Some(original)), Some(0));
        assert_eq!(id.position("local", &rows, Some(shown)), None);
    }

    #[test]
    fn display_parts_keep_the_original_source_for_export() {
        let original = b"Subject: Outer\r\nX-Trace: keep\r\nContent-Type: application/octet-stream\r\n\r\n\0\xff";
        let shown = b"Subject: Inner\r\nContent-Type: text/plain\r\n\r\nVisible";
        let msg = mime::parse_for_display(original, shown);
        assert_eq!(msg.raw, original);
        assert_eq!(msg.summary.size, original.len() as u64);
        assert_eq!(msg.summary.subject, "Inner");
        assert_eq!(msg.text_body, "Visible");

        let file = b"Content-Disposition: attachment; filename=inner.bin\r\n\
                     Content-Transfer-Encoding: base64\r\n\r\nAAH/";
        let msg = mime::parse_for_display(original, file);
        assert_eq!(msg.raw, original);
        assert_eq!(msg.attachments.len(), 1);
        assert_eq!(msg.attachments[0].data, [0, 1, 255]);
        assert!(msg.attachment_scan_complete);

        let truncated = mime::parse_for_display(original, b"Subject: No body");
        assert!(!truncated.attachment_scan_complete);
    }

    #[test]
    fn message_ids_use_fresh_input_and_a_concurrent_counter() {
        let workers: Vec<_> = (0..4).map(|_| std::thread::spawn(|| {
            (0..32).map(|_| compose::generate_message_id("author@example.invalid"))
                .collect::<Vec<_>>()
        })).collect();
        let mut seen = std::collections::BTreeSet::new();
        let nonce = u128::from_le_bytes({
            let mut bytes = [0; 16];
            sys::random(&mut bytes);
            bytes
        });
        for worker in workers {
            for id in worker.join().unwrap() {
                assert!(id.starts_with(&format!("{nonce:032x}.")));
                assert!(id.ends_with(".anymail@example.invalid"));
                assert!(seen.insert(id));
            }
        }
        assert_eq!(seen.len(), 128);
    }

    fn attachment_round_trip(name: &str) {
        let file = message::Attachment {
            filename: name.into(),
            content_type: "application/octet-stream".into(),
            data: vec![0, 1, 255],
            size: 3,
            content_id: String::new(),
            inline_resource: false,
        };
        let from = rfc2822::EmailAddress::new("author@example.invalid");
        let raw = compose::build_message(&from, &[], &[], "Files", "Hello", "", &[file], "", "");
        assert!(mime::draft_summary(&raw, 42, String::new()).has_attachment());
        let full = mime::parse_message(&raw);
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, name);
        assert_eq!(full.attachments[0].data, [0, 1, 255]);
    }

    #[test]
    fn copied_empty_attachment_stays_a_file() {
        let full = mime::parse_message(b"Content-Type: application/octet-stream\r\n\
            Content-Disposition: attachment; filename=empty.bin\r\n\r\n");
        let files = compose::file_attachments(&full);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].filename, "empty.bin");
        assert_eq!(files[0].size, 0);
        assert!(files[0].data.is_empty());
    }

    #[test]
    fn copied_attachment_with_id_is_not_an_editor_image() {
        let full = mime::parse_message(b"Content-Type: image/png\r\nContent-ID: <photo>\r\n\
            Content-Disposition: attachment; filename=photo.png\r\n\r\nxyz");
        let files = compose::file_attachments(&full);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content_id, "photo");
        assert_eq!(files[0].data, b"xyz");
        assert!(!files[0].inline_resource);
    }

    #[test]
    fn copied_files_keep_empty_and_identified_attachments() {
        let raw = b"Content-Type: multipart/mixed; boundary=part\r\n\r\n\
            --part\r\nContent-Type: application/octet-stream\r\n\
            Content-Disposition: attachment; filename=empty.bin\r\n\r\n\r\n\
            --part\r\nContent-Type: image/png\r\nContent-ID: <photo>\r\n\
            Content-Disposition: attachment; filename=photo.png\r\n\r\nxyz\r\n\
            --part\r\nContent-Type: image/png; name=inline.png\r\nContent-ID: <logo>\r\n\
            Content-Disposition: inline\r\n\r\nabc\r\n--part--\r\n";
        let full = mime::parse_message(raw);
        assert_eq!(full.attachments.len(), 3);
        assert_eq!(full.attachments[1].content_id, "photo");
        assert!(full.attachments[2].inline_resource);
        let files = compose::file_attachments(&full);
        assert_eq!(files.len(), 2);
        let from = rfc2822::EmailAddress::new("author@example.invalid");
        let inline: Vec<_> = full.attachments.iter()
            .filter(|a| a.inline_resource && !a.data.is_empty())
            .cloned()
            .collect();
        assert_eq!(inline.len(), 1);
        let extras = compose::Extras { inline: &inline, ..Default::default() };
        let bytes = compose::build_message_ex(
            &from, &[], &[], "Files", "Hello", r#"<img src="cid:logo">"#,
            &files, "", "", &extras,
        );
        let saved = mime::parse_message(&bytes);
        assert_eq!(saved.attachments.len(), 3);
        let logo = saved.attachments.iter().find(|a| a.inline_resource).unwrap();
        assert_eq!(logo.content_id, "logo");
        assert_eq!(logo.data, b"abc");
        let saved_files = compose::file_attachments(&saved);
        assert_eq!(saved_files.len(), 2);
        assert_eq!(saved_files[0].filename, "empty.bin");
        assert!(saved_files[0].data.is_empty());
        assert_eq!(saved_files[1].filename, "photo.png");
        assert_eq!(saved_files[1].data, b"xyz");
    }

    #[test]
    fn attachment_name_utf8() {
        attachment_round_trip("Grüße + 50%.txt");
    }

    #[test]
    fn attachment_name_quoted_semicolon() {
        attachment_round_trip("Budget; Q2.txt");
    }

    #[test]
    fn attachment_name_parameter_precedence() {
        let filename = |params: &str| {
            let raw = format!(
                "Content-Type: multipart/mixed; boundary=test\r\n\r\n\
                 --test\r\nContent-Type: application/pdf; name*=UTF-8''%C3%84.pdf\r\n\
                 Content-Disposition: attachment; {params}\r\n\r\n123\r\n--test--\r\n"
            );
            mime::parse_message(raw.as_bytes()).attachments.remove(0).filename
        };
        assert_eq!(filename("size=3"), "Ä.pdf");
        assert_eq!(
            filename("FILENAME*=utf-8'de'%c3%96+1.pdf; filename=plain.pdf"),
            "Ö+1.pdf"
        );
        for bad in ["UTF-8''%", "UTF-8''%FF", "UTF-8''%00", "UTF-8''", "other''abc"] {
            assert_eq!(filename(&format!("filename*= {bad}; filename=plain.pdf")), "plain.pdf");
        }
        assert_eq!(filename("filename=\"=?UTF-8?Q?=C3=9C.pdf?=\""), "Ü.pdf");
    }

    #[test]
    fn list_preview_uses_html_only_when_plain_text_is_missing() {
        let html = b"Content-Type: text/html; charset=UTF-8\r\n\r\n<p>Hello <b>world</b></p>";
        assert_eq!(mime::parse_message(html).list_preview(), "Hello world");
        let both = b"Content-Type: multipart/alternative; boundary=x\r\n\r\n\
            --x\r\nContent-Type: text/plain\r\n\r\nPlain\r\n\
            --x\r\nContent-Type: text/html\r\n\r\n<b>HTML</b>\r\n--x--\r\n";
        assert_eq!(mime::parse_message(both).list_preview(), "Plain");
        let file = b"Content-Type: text/html\r\nContent-Disposition: attachment\r\n\r\n<b>File</b>";
        assert!(mime::parse_message(file).list_preview().is_empty());
    }

    #[test]
    fn list_preview_limits_characters_and_flattens_lines() {
        let text = format!("Content-Type: text/plain; charset=UTF-8\r\n\r\nA\r\n{}", "ü".repeat(110));
        assert_eq!(mime::parse_message(text.as_bytes()).list_preview(), format!("A {}", "ü".repeat(98)));
    }

    #[test]
    fn html_preview_counts_visible_characters() {
        for letter in ["a", "ü", "文", "🌿"] {
            let html = format!("Content-Type: text/html; charset=UTF-8\r\n\r\n<p>{}</p>", letter.repeat(160));
            let full = mime::parse_message(html.as_bytes());
            assert_eq!(full.list_preview().chars().count(), 100, "{letter}");
            assert_eq!(full.summary.preview, letter.repeat(150));
        }
    }

    #[test]
    fn html_preview_skips_non_message_content() {
        let html = b"Content-Type: text/html\r\n\r\n<head><title>Title</title></head>\
            <style>p { color: red }</style><script>hidden</script><title>Hide</title><p>A &amp; B</p><p>C 1 < 2</p>";
        assert_eq!(mime::parse_message(html).list_preview(), "A & B C 1 < 2");
    }

    #[test]
    fn implicit_head_end_keeps_preview_and_text_view() {
        for head in [
            "<head><title>T</title>",
            "<HEAD><title>T</title>\n<meta charset='utf-8'>\
             <!-- <body> --> <style>body { color: red }</style>\
             <script>let t = '<body>'; hidden()</script>",
        ] {
            for body in ["<body><p>Hallo</p></body>", "<p>Hallo</p>", "Hallo"] {
                let html = format!("{head}{body}");
                let raw = format!("Content-Type: text/html\r\n\r\n{html}");
                assert_eq!(mime::parse_message(raw.as_bytes()).list_preview(), "Hallo");
                assert_eq!(mime::html_text::html_to_text(&html).trim(), "Hallo");
            }
        }
    }

    #[test]
    fn text_view_keeps_full_body_and_block_breaks() {
        let html = format!("<HEAD>Hide</HEAD><style>css</style><!-- <b>note</b> -->\
            <p title='a > b'>A&#x26;B</p><p>{}</p>", "字".repeat(180));
        assert_eq!(mime::html_text::html_to_text(&html).trim(), format!("A&B\n{}", "字".repeat(180)));
    }

    #[test]
    fn full_body_reconciles_only_the_attachment_bit() {
        let flags = message::FLAG_SEEN | message::FLAG_FLAGGED | message::FLAG_ANSWERED;
        for (kind, part, expected) in [
            ("mixed", "", false),
            ("related", "--x\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=x.bin\r\n\r\nX\r\n", true),
        ] {
            let raw = format!("Content-Type: multipart/{kind}; boundary=x\r\n\r\n\
                --x\r\nContent-Type: text/plain\r\n\r\nText\r\n{part}--x--\r\n");
            let mut row = mime::parse_headers_only(raw.as_bytes());
            assert_ne!(row.has_attachment(), expected);
            row.flags |= flags;
            row.preview = "Keep".into();
            mime::parse_message(raw.as_bytes()).update_summary(&mut row);
            assert_eq!(row.has_attachment(), expected);
            assert_eq!(row.flags & !message::FLAG_HAS_ATTACHMENT, flags);
            assert_eq!(row.preview, "Keep");
        }
    }

    #[test]
    fn incomplete_body_does_not_replace_attachment_hint() {
        for raw in [
            "",
            "Content-Type: multipart/mixed\r\n\r\nText",
            "Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nText\r\n--x\r\n",
            "Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: multipart/related; boundary=y\r\n\r\n--y\r\nText\r\n--x--",
        ] {
            let full = mime::parse_message(raw.as_bytes());
            for flags in [message::FLAG_SEEN, message::FLAG_HAS_ATTACHMENT] {
                assert_eq!(full.body_flags(flags), flags);
            }
        }
    }

    #[test]
    fn header_only_attachment_hints_match_media_type_and_disposition() {
        for (fields, expected) in [
            ("Content-Type: MultiPart/Mixed;\r\n boundary=abc", true),
            ("Content-Type: text/plain\r\nContent-Disposition: attachment;\r\n filename=test", true),
            ("Content-Type: text/plain\r\nContent-Disposition: inline", false),
            ("Content-Type: text/plain; name=\"multipart/mixed\"", false),
            ("Content-Type: multipart/alternative", false),
        ] {
            assert_eq!(mime::parse_headers_only(fields.as_bytes()).has_attachment(), expected, "{fields}");
        }
    }

    #[test]
    fn draft_index_matches_serialized_headers() {
        let from = rfc2822::EmailAddress::with_name("Müller, Jo", "jo@example.invalid");
        let to = [rfc2822::EmailAddress::new("reader@example.invalid")];
        for (parent, references) in [
            ("<parent>", "<root> <parent>"), ("<parent>", ""), ("", "<root>"), ("", ""),
        ] {
            let bytes = compose::build_message(
                &from, &to, &[], "Grüße", "Hello", "", &[], parent, references,
            );
            let index = mime::draft_summary(&bytes, 42, "local date".into());
            assert_eq!(index.uid, 42);
            assert_eq!(index.date, "local date");
            assert!(index.is_seen() && index.is_draft());
            let saved = mime::parse_message(&bytes);
            assert!(!index.message_id.is_empty());
            assert_eq!(index.message_id, saved.summary.message_id);
            assert_eq!(index.in_reply_to, parent);
            assert_eq!(index.references, references);
            assert_eq!(index.from.name, from.name);
            assert_eq!(index.to[0].address, to[0].address);
            assert_eq!(index.subject, "Grüße");
            assert_eq!(index.size, bytes.len() as u64);
            assert!(!index.has_attachment());
        }
    }

    #[test]
    fn resumed_draft_keeps_reply_chain_and_configured_alias() {
        use message::ComposeMode;
        let raw = b"From: Alias <ALIAS@example.invalid>\r\n\
            Message-ID: <draft>\r\nIn-Reply-To: <parent>\r\n\
            References: <root> <parent>\r\n\r\nHello";
        let full = mime::parse_message(raw);
        let senders = [
            ("other".into(), "Other".into(), "alias@example.invalid".into()),
            ("local".into(), "Main".into(), "main@example.invalid".into()),
            ("local".into(), "Alias".into(), "alias@example.invalid".into()),
        ];
        let (sender, parent, refs) =
            compose::draft_headers(ComposeMode::Draft, &full, "local", &senders);
        assert_eq!(sender, Some(2));
        let from = rfc2822::EmailAddress::with_name(&senders[2].1, &senders[2].2);
        let bytes = compose::build_message(&from, &[], &[], "", "Hello", "", &[], &parent, &refs);
        let saved = mime::parse_message(&bytes);
        assert_eq!(saved.summary.from.address, "alias@example.invalid");
        assert_eq!(saved.summary.in_reply_to, "<parent>");
        assert_eq!(saved.summary.references, "<root> <parent>");
        assert_eq!(
            compose::draft_headers(ComposeMode::Draft, &full, "local", &senders[..2]),
            (None, parent, refs)
        );
        assert_eq!(
            compose::draft_headers(ComposeMode::EditAsNew, &full, "local", &senders),
            (None, String::new(), String::new())
        );
    }

    #[test]
    fn reply_subject_keeps_existing_prefix() {
        let mut full = message::FullMessage::new();
        for subject in ["re: Plan", "rE: Übersicht", "Re:", "RE: Test"] {
            full.summary.subject = subject.into();
            for all in [false, true] {
                assert_eq!(compose::prepare_reply(&full, all).2, subject);
            }
        }
        for subject in ["Report", "Fwd: Plan", "你好", ""] {
            full.summary.subject = subject.into();
            assert_eq!(compose::prepare_reply(&full, false).2, format!("Re: {subject}"));
        }
    }

    #[test]
    fn forward_subject_keeps_existing_prefix() {
        let mut full = message::FullMessage::new();
        for subject in ["fwd: Plan", "FwD: Übersicht", "Fwd:", "FWD: Test"] {
            full.summary.subject = subject.into();
            assert_eq!(compose::prepare_forward(&full).0, subject);
        }
        for subject in ["Fwd plan", "Re: Plan", "你好", ""] {
            full.summary.subject = subject.into();
            assert_eq!(compose::prepare_forward(&full).0, format!("Fwd: {subject}"));
        }
    }

    fn check_recipient_name(name: &str) {
        use rfc2822::EmailAddress;
        let from = EmailAddress::with_name("Müller <Team>, Anna", "author@example.invalid");
        let to = [
            EmailAddress::with_name(name, "first@example.invalid"),
            EmailAddress::new("second@example.invalid"),
        ];
        let raw = compose::build_message(&from, &to, &[], "Subject", "Hello", "", &[], "", "");
        for summary in [mime::parse_headers_only(&raw), mime::parse_message(&raw).summary] {
            assert_eq!(summary.to.len(), 2);
            assert_eq!(summary.from.address, from.address);
            assert_eq!(summary.from.name, from.name);
            assert_eq!(summary.to[0].name, name);
            assert_eq!(summary.to[0].address, to[0].address);
            assert_eq!(summary.to[1].address, to[1].address);
        }
    }

    #[test]
    fn recipient_name_field_preserves_quoted_separators() {
        let first = rfc2822::EmailAddress::with_name(
            r#"Team <West>; "Sales, UK" \ Europe"#, "first@example.invalid",
        );
        let field = format!("{}; second@example.invalid, third@example.invalid", first.to_header_string());
        let list = rfc2822::parse_address_field(&field);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].name, first.name);
        assert_eq!(list[0].address, first.address);
        assert_eq!(list[1].address, "second@example.invalid");
        assert_eq!(list[2].address, "third@example.invalid");
    }

    #[test]
    fn recipient_name_quoted_comma() {
        check_recipient_name(r#"Smith, "Jo" \ Team"#);
    }

    #[test]
    fn recipient_name_encoded_comma() {
        check_recipient_name("Müller, Anna");
    }

    #[test]
    fn reply_all_keeps_each_address_once_in_header_order() {
        let full = mime::parse_message(b"From: author@example.invalid\r\n\
            Reply-To: Team <team@example.invalid>, TEAM@example.invalid, other@example.invalid\r\n\
            To: First <one@example.invalid>, team@example.invalid, two@example.invalid\r\n\
            Cc: Second <ONE@example.invalid>, three@example.invalid, other@example.invalid\r\n\
            Bcc: hidden@example.invalid\r\n\r\nHello");
        let (to, cc, ..) = compose::prepare_reply(&full, true);
        assert_eq!(to.len(), 2);
        assert_eq!(to[0].name, "Team");
        assert_eq!(to[0].address, "team@example.invalid");
        assert_eq!(to[1].address, "other@example.invalid");
        assert_eq!(cc.len(), 3);
        assert_eq!(cc[0].name, "First");
        assert_eq!(cc[0].address, "one@example.invalid");
        assert_eq!(cc[1].address, "two@example.invalid");
        assert_eq!(cc[2].address, "three@example.invalid");
    }

    #[test]
    fn reply_all_excludes_the_sender_from_copies_without_reply_to() {
        let full = mime::parse_message(b"From: author@example.invalid\r\n\
            To: AUTHOR@example.invalid, friend@example.invalid\r\n\
            Cc: friend@example.invalid, author@example.invalid\r\n\r\nHello");
        let (to, cc, ..) = compose::prepare_reply(&full, true);
        assert_eq!(to.len(), 1);
        assert_eq!(to[0].address, "author@example.invalid");
        assert_eq!(cc.len(), 1);
        assert_eq!(cc[0].address, "friend@example.invalid");
        let (_, cc, ..) = compose::prepare_reply(&full, false);
        assert!(cc.is_empty());
    }

    #[test]
    fn blind_recipients_round_trip_in_drafts_only() {
        use rfc2822::EmailAddress;
        let from = EmailAddress::new("author@example.invalid");
        let blind = [EmailAddress::new("blind@example.invalid")];
        for visible in [false, true] {
            let to = [EmailAddress::new("to@example.invalid")];
            let cc = [EmailAddress::new("copy@example.invalid")];
            let n = usize::from(visible);
            for draft in [false, true] {
                let extras = compose::Extras {
                    bcc: if draft { &blind } else { &[] },
                    ..Default::default()
                };
                let bytes = compose::build_message_ex(
                    &from, &to[..n], &cc[..n], "Subject", "Hello", "", &[], "", "", &extras,
                );
                let raw = String::from_utf8_lossy(&bytes);
                assert_eq!(raw.contains("blind@example.invalid"), draft);
                let full = mime::parse_message(&bytes);
                assert_eq!(full.cc.len(), n);
                assert_eq!(full.bcc.len(), usize::from(draft));
                if draft {
                    assert_eq!(full.bcc[0].address, blind[0].address);
                }
                let (reply, copies, ..) = compose::prepare_reply(&full, false);
                assert_eq!(reply[0].address, from.address);
                assert!(copies.is_empty());
                let (_, copies, ..) = compose::prepare_reply(&full, true);
                assert_eq!(copies.len(), 2 * n);
                assert!(copies.iter().all(|c| c.address != blind[0].address));
                let (_, body) = compose::prepare_forward(&full);
                assert!(body.contains("Hello"));
                assert!(!body.contains("blind@example.invalid"));
            }
        }
    }

    #[test]
    fn encoded_words_preserve_space_before_plain_text() {
        let raw = b"=?UTF-8?Q?Hello?= world";
        assert_eq!(rfc2047::decode_header_bytes(raw), "Hello world");
        assert_eq!(rfc2047::decode_header_bytes(b"=?UTF-8?Q?Hello?= =?UTF-8?Q?_world?="), "Hello world");
    }

    #[test]
    fn single_part_attachment_keeps_binary_data_and_name() {
        let raw = b"Subject: Report\r\nContent-Type: application/octet-stream\r\n\
                    Content-Disposition: Attachment; filename=report.bin\r\n\
                    Content-Transfer-Encoding: base64\r\n\r\nAAEC/w==";
        let full = mime::parse_message(raw);
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "report.bin");
        assert_eq!(full.attachments[0].data, [0, 1, 2, 255]);
        assert_eq!(full.attachments[0].size, 4);
        assert!(full.text_body.is_empty() && full.summary.preview.is_empty());
        assert!(full.summary.has_attachment());
        assert!(mime::parse_headers_only(raw).has_attachment());
    }

    #[test]
    fn single_part_attachment_distinguishes_text_from_inline_body() {
        let raw = b"Content-Disposition: attachment; filename=notes.txt\r\n\r\nNotes";
        let full = mime::parse_message(raw);
        assert!(full.text_body.is_empty());
        assert_eq!(full.attachments[0].data, b"Notes");
        let inline = b"Content-Disposition: inline; filename=notes.txt\r\n\r\nNotes";
        let full = mime::parse_message(inline);
        assert_eq!(full.text_body, "Notes");
        assert!(full.attachments.is_empty());
        assert!(!mime::parse_headers_only(inline).has_attachment());
    }

    #[test]
    fn multipart_preserves_latin1_and_following_file() {
        let raw = b"Content-Type: multipart/mixed; boundary=test\r\n\r\n\
                    --test\r\nContent-Type: text/plain; charset=ISO-8859-1\r\n\
                    Content-Transfer-Encoding: 8bit\r\n\r\nGr\xfc\xdfe\r\n\
                    --test\r\nContent-Type: application/octet-stream; name=file.bin\r\n\
                    Content-Transfer-Encoding: binary\r\n\r\n\x00\xff\r\n\r\n--test--\r\n";
        let full = mime::parse_message(raw);
        assert_eq!(full.text_body, "Grüße");
        assert_eq!(full.attachments.len(), 1);
        assert_eq!(full.attachments[0].filename, "file.bin");
        assert_eq!(full.attachments[0].data, b"\x00\xff\r\n");
    }

    #[test]
    fn multipart_accepts_padded_delimiters_and_keeps_similar_lines() {
        let raw = b"Content-Type: multipart/mixed; boundary=part\n\n\
                    preamble\n--part \t\nContent-Type: text/plain\n\n\
                    A\n--partial\nB\n--part--\t \nepilogue";
        assert_eq!(mime::parse_message(raw).text_body, "A\n--partial\nB");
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

#[cfg(test)]
#[path = "../../src/mail/unified.rs"]
mod unified;

#[cfg(test)]
mod unified_tests {
    use super::{message::MessageSummary, unified};

    fn inbox(account: &str) -> Vec<MessageSummary> {
        let mut row = MessageSummary::new();
        row.uid = 42;
        row.message_id = "<shared>".into();
        row.date = if account == "first" { "2026-01-01" } else { "2026-01-02" }.into();
        row.preview = account.into();
        vec![row]
    }

    #[test]
    fn draft_uid_stays_with_its_account() {
        let raw = b"Message-ID: <shared>\r\n\r\nDraft";
        let saved = super::compose::DraftId::new("first", 42, raw);
        assert_eq!(saved.uid_for("first"), Some(42));
        assert_eq!(saved.uid_for("second"), None);
        assert_eq!(saved.uid_for("first"), Some(42));
        let copy = super::compose::DraftId::new("second", 42, raw);
        assert_eq!(copy.uid_for("first"), None);
        assert_eq!(copy.uid_for("second"), Some(42));
    }

    #[test]
    fn draft_position_requires_the_original_bytes_and_account() {
        let raw = b"Message-ID: <draft>\r\n\r\nFirst";
        let changed = b"Message-ID: <draft>\r\n\r\nOther";
        let id = super::compose::DraftId::new("first", 42, raw);
        let rows = [
            super::mime::draft_summary(raw, 41, String::new()),
            super::mime::draft_summary(raw, 42, String::new()),
        ];
        assert_eq!(id.position("first", &rows, Some(raw)), Some(1));
        assert_eq!(id.position("second", &rows, Some(raw)), None);
        assert_eq!(id.position("", &rows, Some(raw)), None);
        assert_eq!(id.position("first", &rows, Some(changed)), None);
        assert_eq!(id.position("first", &rows, None), None);
        assert_eq!(id.position("first", &rows, Some(b"")), None);
    }

    #[test]
    fn draft_position_rejects_missing_replaced_and_duplicate_rows() {
        let raw = b"Message-ID: <draft>\r\n\r\nBody";
        let id = super::compose::DraftId::new("first", 42, raw);
        let row = super::mime::draft_summary(raw, 42, String::new());
        let mut other = row.clone();
        other.uid = 43;
        assert_eq!(id.position("first", &[], Some(raw)), None);
        assert_eq!(id.position("first", &[other.clone()], Some(raw)), None);
        other.uid = 42;
        other.message_id = "<replacement>".into();
        assert_eq!(id.position("first", &[other.clone()], Some(raw)), None);
        assert_eq!(id.position("first", &[row.clone(), other], Some(raw)), None);
        assert_eq!(id.position("first", &[row.clone(), row], Some(raw)), None);
    }

    #[test]
    fn draft_without_message_id_requires_matching_nonempty_bytes() {
        let raw = b"Subject: Draft\r\n\r\nBody";
        let rows = [super::mime::draft_summary(raw, 42, String::new())];
        assert!(rows[0].message_id.is_empty());
        let id = super::compose::DraftId::new("first", 42, raw);
        assert_eq!(id.position("first", &rows, Some(raw)), Some(0));
        assert_eq!(id.position("first", &rows, Some(b"Subject: Draft\r\n\r\nEdit")), None);
        let empty = super::compose::DraftId::new("first", 42, b"");
        assert_eq!(empty.position("first", &rows, Some(b"")), None);
    }

    #[test]
    fn draft_uid_comes_from_the_folder_row() {
        let raw = b"Subject: Draft\r\nMessage-ID: <same@example.invalid>\r\n\r\nBody";
        for uid in [42, 73] {
            let mut row = MessageSummary::new();
            row.uid = uid;
            let full = unified::from_row(super::mime::parse_message(raw), &row);
            assert_eq!(full.summary.uid, uid);
            assert_eq!(full.summary.subject, "Draft");
            assert_eq!(full.summary.message_id, "<same@example.invalid>");
        }
    }

    #[test]
    fn unified_selection_keeps_the_source_account() {
        let accounts = ["first", "second"];
        let rows = unified::collect(accounts.into_iter(), inbox);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].preview, "second");
        let filtered: Vec<_> = rows.iter().filter(|m| m.preview == "second").cloned().collect();
        let selected = &filtered[0];
        assert_eq!(unified::owner(selected, accounts.into_iter()), Some(1));
        assert_eq!(unified::owner(&rows[1], accounts.into_iter()), Some(0));
        assert_eq!(unified::owner(selected, ["second", "first"].into_iter()), Some(0));
        assert_eq!(unified::owner(selected, ["first"].into_iter()), None);
    }

    #[test]
    fn unified_utc_order_keeps_equal_instants_in_account_order() {
        let rows = unified::collect(["first", "second", "third"].into_iter(), |id| {
            let mut rows = inbox(id);
            rows[0].date = match id {
                "first" => "2026-01-02 00:15:00 +0200",
                "second" => "2026-01-01 18:30:00 -0500",
                _ => "2026-01-01 23:30:00 +0000",
            }.into();
            rows
        });
        let owners: Vec<_> = rows.iter().map(|m| m.inbox_account.as_deref().unwrap()).collect();
        assert_eq!(owners, ["second", "third", "first"]);
        assert_eq!(rows[0].date, "2026-01-01 18:30:00 -0500");
    }

    #[test]
    fn unified_identical_rows_keep_distinct_accounts() {
        let accounts = ["first", "second"];
        let rows = unified::collect(accounts.into_iter(), |_| inbox("same"));
        assert_eq!(unified::owner(&rows[0], accounts.into_iter()), Some(0));
        assert_eq!(unified::owner(&rows[1], accounts.into_iter()), Some(1));
        assert_eq!(unified::owner(&inbox("same")[0], accounts.into_iter()), None);
    }

    #[test]
    fn unified_reply_does_not_follow_the_current_mailbox() {
        let accounts = ["first", "second"];
        let rows = unified::collect(accounts.into_iter(), inbox);
        let raw = b"Message-ID: <shared>\r\nSubject: copy\r\n\r\nfirst body";
        let full = super::mime::parse_message(raw);
        let mut tab = unified::from_row(full, &rows[1]);
        assert_eq!(unified::sender(Some(&tab), 1, accounts.into_iter()), Some(0));
        let window = core::mem::replace(&mut tab, super::message::FullMessage::new());
        assert_eq!(unified::sender(Some(&window), 1, accounts.into_iter()), Some(0));
        assert_eq!(unified::sender(Some(&window), 0, ["second"].into_iter()), None);
        assert_eq!(unified::sender(None, 1, accounts.into_iter()), Some(1));
    }

    #[test]
    fn unified_flags_only_change_selected_accounts() {
        use super::message::{FLAG_FLAGGED, FLAG_SEEN};
        let mut rows = unified::collect(["first", "second"].into_iter(), inbox);
        let mut visible = rows.clone();
        let ids = unified::selected_uids(&visible, &[0], "second");
        assert_eq!(ids, [42]);
        assert!(unified::selected_uids(&visible, &[0, 99], "first").is_empty());
        for list in [&mut rows, &mut visible] {
            unified::apply_flag(list, "second", &ids, FLAG_SEEN, true);
            assert!(list[0].is_seen());
            assert!(!list[1].is_seen());
            unified::apply_flag(list, "second", &ids, FLAG_FLAGGED, true);
            unified::apply_flag(list, "second", &ids, FLAG_SEEN, false);
            assert!(list[0].is_flagged() && !list[0].is_seen());
            assert!(!list[1].is_flagged());
        }
        for account in ["first", "second"] {
            assert_eq!(unified::selected_uids(&visible, &[0, 1], account), [42]);
        }
    }
}

#[test]
fn downloaded_body_only_changes_its_own_attachment_bit() {
    use message::{MessageSummary, FLAG_FLAGGED, FLAG_HAS_ATTACHMENT, FLAG_SEEN};
    let mut rows = unified::collect(["one", "two"].into_iter(), |_| {
        let mut row = MessageSummary::new();
        row.uid = 42;
        row.flags = FLAG_SEEN | FLAG_FLAGGED;
        vec![row]
    });
    let mut source = rows[1].clone();
    source.flags = 0;
    let file = mime::parse_message(b"Content-Disposition: attachment; filename=x.txt\r\n\r\nX");
    unified::apply_attachment(&mut rows, source.inbox_account.as_deref(), source.uid, file.body_flags(source.flags));
    assert_eq!(rows[0].flags, FLAG_SEEN | FLAG_FLAGGED);
    assert_eq!(rows[1].flags, FLAG_SEEN | FLAG_FLAGGED | FLAG_HAS_ATTACHMENT);
    source.flags = FLAG_HAS_ATTACHMENT;
    let broken = mime::parse_message(b"Content-Type: multipart/mixed; boundary=X\r\n\r\n--X");
    unified::apply_attachment(&mut rows, source.inbox_account.as_deref(), source.uid, broken.body_flags(source.flags));
    assert!(rows[1].has_attachment());
    rows[1].inbox_account = None;
    source.inbox_account = None;
    let plain = mime::parse_message(b"Content-Type: text/plain\r\n\r\nText");
    unified::apply_attachment(&mut rows, source.inbox_account.as_deref(), source.uid, plain.body_flags(source.flags));
    assert_eq!(rows[1].flags, FLAG_SEEN | FLAG_FLAGGED);
}

#[cfg(test)]
#[path = "../../../../tests/anymail/pop3_wire.rs"]
mod pop3_wire;

#[cfg(test)]
mod imap_fetch;
#[cfg(test)]
use imap_fetch as protocol;
#[cfg(test)]
use imap_fetch::{applog, mail, oauth, storage};

#[cfg(test)]
#[path = "../../src/ui/message_drag.rs"]
mod message_drag;

#[cfg(test)]
mod drag_tests {
    use super::message_drag::{MessageDrag, Selection};

    fn selected(ids: &[u32]) -> Option<Selection> {
        Some(Selection {
            account: "first".into(),
            folder: "Inbox".into(),
            messages: ids.iter().map(|&uid| (uid, format!("<{uid}>"))).collect(),
        })
    }

    #[test]
    fn drag_requires_the_original_selection() {
        let mut drag = MessageDrag::default();
        for changed in [selected(&[42]), selected(&[41, 42]), selected(&[]), None] {
            let token = drag.begin(selected(&[41])).unwrap();
            assert!(!drag.accept(&token, changed));
        }
        let token = drag.begin(selected(&[41, 42])).unwrap();
        assert!(drag.accept(&token, selected(&[41, 42])));
        assert!(!drag.accept(&token, selected(&[41, 42])));
    }

    #[test]
    fn drag_rejects_reused_uids() {
        let mut drag = MessageDrag::default();
        for field in 0..3 {
            let token = drag.begin(selected(&[41])).unwrap();
            let mut changed = selected(&[41]).unwrap();
            match field {
                0 => changed.account = "second".into(),
                1 => changed.folder = "Archive".into(),
                _ => changed.messages[0].1 = "<replacement>".into(),
            }
            assert!(!drag.accept(&token, Some(changed)));
        }
    }

    #[test]
    fn drag_rejects_cancelled_and_stale_payloads() {
        let mut drag = MessageDrag::default();
        let old = drag.begin(selected(&[41])).unwrap();
        drag.cancel();
        assert!(!drag.accept(&old, selected(&[41])));
        let new = drag.begin(selected(&[41])).unwrap();
        assert_ne!(old, new);
        assert!(!drag.accept(&old, selected(&[41])));
        assert!(drag.begin(selected(&[])).is_none());
        assert!(drag.begin(None).is_none());
    }
}

#[cfg(test)]
mod message_zoom;

#[cfg(test)]
mod printing;
#[cfg(test)]
use printing::{dates, i18n, print, text, Window};
#[cfg(test)]
extern crate self as libanyui_client;
#[cfg(test)]
extern crate self as libprint;

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../src/link.rs"]
mod link;
#[cfg(test)]
mod dropped_files;

#[cfg(test)]
mod folder_search {
    use super::{message::*, rfc2822::EmailAddress};

    #[test]
    fn metadata_matches_without_a_matching_subject() {
        let mut row = MessageSummary::new();
        row.from = EmailAddress::with_name("Alice", "sender@example.invalid");
        row.to.push(EmailAddress::with_name("Bob", "dest@example.invalid"));
        row.preview = "Heute 50%_Rabatt".into();
        row.references = "<parent@example.invalid>".into();
        for word in ["", "alice", "sender@", "BOB", "dest@", "50%_", "PARENT@"] {
            assert!(row.matches_summary(word), "{word}");
        }
        assert!(!row.matches_summary("50abc"));
        assert!(!row.matches_summary("unknown"));
    }

    #[test]
    fn same_uid_in_another_folder_does_not_supply_attachment_flags() {
        let mut row = MessageSummary::new();
        row.uid = 1;
        row.subject = "Meeting".into();
        let sent = [row.clone()];
        row.flags = FLAG_HAS_ATTACHMENT;
        row.in_reply_to = "<previous>".into();
        let inbox = [row];
        let attachments = |folder: &[MessageSummary]| folder.iter()
            .filter(|m| m.matches_summary("meeting") && m.has_attachment())
            .map(|m| (m.uid, m.in_reply_to.clone())).collect::<Vec<_>>();
        assert_eq!(attachments(&inbox), [(1, String::from("<previous>"))]);
        assert!(attachments(&sent).is_empty());
    }
}

#[cfg(test)]
#[path = "../../../../bin/anymail-mcp/src/search.rs"]
mod mcp_search;

#[cfg(test)]
pub use std::{format, string::String, vec::Vec};
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../system/daemons/testmaild/src/assets.rs"]
mod assets;
#[cfg(test)]
#[path = "../../../../system/daemons/testmaild/src/examples.rs"]
mod examples;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../system/daemons/testmaild/src/store.rs"]
mod store;
#[cfg(test)]
mod sample_mail;

#[cfg(test)]
#[path = "../../src/date_label.rs"]
mod date_label;
