extern crate alloc;

#[path = "../../../apps/anymail/src/rules/engine.rs"]
pub mod rules_engine;
#[path = "../../../apps/anymail/src/mail/base64.rs"]
pub mod base64;
#[path = "../../../apps/anymail/src/mail/message.rs"]
pub mod message;
#[path = "../../../apps/anymail/src/mail/mime.rs"]
pub mod mime;
#[path = "../../../apps/anymail/src/mail/quoted_printable.rs"]
pub mod quoted_printable;
#[path = "../../../apps/anymail/src/mail/rfc2047.rs"]
pub mod rfc2047;
#[path = "../../../apps/anymail/src/mail/rfc2822.rs"]
pub mod rfc2822;

#[cfg(test)]
mod rules_tests {
    use super::rules_engine::*;

    fn facts() -> Facts {
        Facts {
            from_name: "Shop News".into(),
            from_addr: "news@shop.de".into(),
            to: vec![("Me".into(), "me@example.org".into())],
            cc: vec![],
            subject: "Your invoice 2024-001 is ready".into(),
            body: "Hello, total 12,00 EUR".into(),
            size: 300 * 1024,
            has_attachment: true,
            age_days: Some(40),
            read: false,
            starred: true,
            answered: false,
            attach_count: Some(6),
            cc_count: Some(2),
            text_len: Some(5000),
            html: Some(true),
            headers: Some(vec![
                ("list-id".into(), "<news.shop.de>".into()),
                ("x-mailer".into(), "Foo 1.0".into()),
                ("received".into(), "from a".into()),
                ("received".into(), "from b".into()),
            ]),
            attach_names: Some(vec!["Invoice.PDF".into(), "setup.exe".into()]),
            attach_types: Some(vec!["application/pdf".into()]),
            from_known: false,
        }
    }
    fn leaf(field: Field, op: Op, value: &str) -> Node {
        Node::Leaf(Leaf { field, arg: String::new(), op, value: value.into(), negate: false })
    }
    fn matches(g: Group) -> bool {
        compile(&g).unwrap().matches(&facts())
    }
    fn group(logic: Logic, children: Vec<Node>) -> Group {
        Group { logic, negate: false, children }
    }

    #[test]
    fn in_list_matches_address_wildcard_and_domain() {
        assert!(matches(group(Logic::And, vec![leaf(Field::From, Op::In, "mail1@x.de, news@shop.de, mail3@y.de")])));
        assert!(matches(group(Logic::And, vec![leaf(Field::From, Op::In, "a@b.de; *@shop.de")])));
        assert!(matches(group(Logic::And, vec![leaf(Field::From, Op::In, "shop.de")])));
        assert!(!matches(group(Logic::And, vec![leaf(Field::From, Op::In, "mail1, mail2, mail3")])));
        assert!(!matches(group(Logic::And, vec![leaf(Field::From, Op::In, "hop.de")])));
    }

    #[test]
    fn operators() {
        let m = |f, o, v: &str| matches(group(Logic::And, vec![leaf(f, o, v)]));
        assert!(m(Field::Subject, Op::Contains, "INVOICE"));
        assert!(m(Field::Subject, Op::StartsWith, "your"));
        assert!(m(Field::Subject, Op::EndsWith, "ready"));
        assert!(m(Field::From, Op::Equals, "News@Shop.de"));
        assert!(m(Field::From, Op::Wildcard, "*@shop.??"));
        assert!(!m(Field::From, Op::Wildcard, "shop.de"));
        assert!(m(Field::Subject, Op::Regex, r"invoice \d{4}-\d+"));
        assert!(!m(Field::Subject, Op::Regex, r"^invoice"));
        assert!(m(Field::Body, Op::Contains, "12,00"));
        assert!(m(Field::Size, Op::Greater, "200"));
        assert!(!m(Field::Size, Op::Less, "200"));
        assert!(m(Field::Attachment, Op::Is, "yes"));
        assert!(m(Field::To, Op::Contains, "example.org"));
    }

    #[test]
    fn groups_and_negation() {
        let g = group(Logic::And, vec![
            leaf(Field::From, Op::EndsWith, "@shop.de"),
            Node::Group(group(Logic::Or, vec![
                leaf(Field::Subject, Op::Contains, "newsletter"),
                leaf(Field::Subject, Op::Contains, "invoice"),
            ])),
        ]);
        assert!(matches(g.clone()));
        let mut not_group = g.clone();
        not_group.negate = true;
        assert!(!matches(not_group));
        let mut negated_leaf = group(Logic::And, vec![Node::Leaf(Leaf { field: Field::Subject, arg: String::new(), op: Op::Contains, value: "spam".into(), negate: true })]);
        assert!(matches(negated_leaf.clone()));
        negated_leaf.children.clear();
        assert!(compile(&negated_leaf).is_err());
    }

    #[test]
    fn invalid_input_is_rejected() {
        assert!(compile(&group(Logic::And, vec![leaf(Field::Subject, Op::Regex, "(unclosed")])).is_err());
        assert!(compile(&group(Logic::And, vec![leaf(Field::Size, Op::Greater, "big")])).is_err());
        assert!(compile(&group(Logic::And, vec![leaf(Field::Subject, Op::Greater, "1")])).is_err());
        assert!(compile(&group(Logic::And, vec![leaf(Field::From, Op::In, " , ")])).is_err());
        assert!(compile(&group(Logic::And, vec![leaf(Field::Subject, Op::Contains, "")])).is_err());
    }

    #[test]
    fn count_and_flag_filters() {
        let m = |f, o, v: &str| matches(group(Logic::And, vec![leaf(f, o, v)]));
        assert!(m(Field::AttachCount, Op::Greater, "5"));
        assert!(!m(Field::AttachCount, Op::Greater, "6"));
        assert!(m(Field::AttachCount, Op::Equals, "6"));
        assert!(m(Field::ToCount, Op::Equals, "1"));
        assert!(m(Field::CcCount, Op::Greater, "1"));
        assert!(m(Field::RcptCount, Op::Equals, "3"));
        assert!(m(Field::TextSize, Op::Less, "10000"));
        assert!(m(Field::Html, Op::Is, "yes"));
        assert!(!m(Field::Html, Op::Is, "no"));
        assert!(m(Field::Read, Op::Is, "no"));
        assert!(m(Field::Starred, Op::Is, "yes"));
        assert!(!m(Field::Answered, Op::Is, "yes"));
        assert!(m(Field::Size, Op::Equals, "300"));
        assert!(compile(&group(Logic::And, vec![leaf(Field::Html, Op::Contains, "x")])).is_err());
        assert!(compile(&group(Logic::And, vec![leaf(Field::CcCount, Op::Is, "1")])).is_err());
        assert!(compile(&group(Logic::And, vec![leaf(Field::Read, Op::Is, "maybe")])).is_err());
        // Full-message facts not loaded: never match.
        let mut f = facts();
        f.attach_count = None;
        f.html = None;
        let c = |fl, o, v: &str| compile(&group(Logic::And, vec![leaf(fl, o, v)])).unwrap().matches(&f);
        assert!(!c(Field::AttachCount, Op::Less, "100"));
        assert!(!c(Field::Html, Op::Is, "no"));
    }

    #[test]
    fn header_attachment_and_unknown_data() {
        let hdr = |name: &str, op, v: &str| {
            Node::Leaf(Leaf { field: Field::Header, arg: name.into(), op, value: v.into(), negate: false })
        };
        assert!(matches(group(Logic::And, vec![hdr("List-Id", Op::Contains, "shop.de")])));
        assert!(matches(group(Logic::And, vec![hdr("list-id", Op::Exists, "")])));
        assert!(!matches(group(Logic::And, vec![hdr("List-Unsubscribe", Op::Exists, "")])));
        assert!(matches(group(Logic::And, vec![hdr("X-Mailer", Op::Regex, r"^foo \d")])));
        assert!(matches(group(Logic::And, vec![hdr("Received", Op::Equals, "from b")])));
        assert!(compile(&group(Logic::And, vec![hdr("", Op::Contains, "x")])).is_err());
        assert!(compile(&group(Logic::And, vec![hdr("a b", Op::Contains, "x")])).is_err());
        assert!(matches(group(Logic::And, vec![leaf(Field::AttachName, Op::Wildcard, "*.exe")])));
        assert!(matches(group(Logic::And, vec![leaf(Field::AttachName, Op::EndsWith, ".pdf")])));
        assert!(matches(group(Logic::And, vec![leaf(Field::AttachType, Op::Equals, "application/pdf")])));
        assert!(!matches(group(Logic::And, vec![leaf(Field::FromKnown, Op::Is, "yes")])));
        // Not loaded: no match even when negated.
        let mut f = facts();
        f.headers = None;
        f.attach_names = None;
        let neg = Node::Leaf(Leaf { field: Field::Header, arg: "list-id".into(), op: Op::Contains, value: "x".into(), negate: true });
        assert!(!compile(&group(Logic::And, vec![neg])).unwrap().matches(&f));
        let neg = Node::Leaf(Leaf { field: Field::AttachName, arg: String::new(), op: Op::Contains, value: "x".into(), negate: true });
        assert!(!compile(&group(Logic::And, vec![neg])).unwrap().matches(&f));
    }

    #[test]
    fn folders_actions_and_headers() {
        assert!(folder_matches("", "inbox"));
        assert!(!folder_matches("", "Archive"));
        assert!(folder_matches("INBOX, News*", "newsletters"));
        assert!(folder_matches("*", "Archive"));
        assert!(!folder_matches("*", "Trash"));
        assert!(folder_matches("*, Trash", "Trash"));
        assert!(valid_address("a.b@x.de"));
        assert!(!valid_address("a@x"));
        assert!(!valid_address("a b@x.de"));
        assert!(!valid_address("a@x.de, b@y.de"));
        assert!(!valid_address("<a@x.de>"));
        let mut r = Rule::new("t");
        assert!(r.check_actions().is_err());
        r.actions = vec![Action::Tag("pink".into())];
        assert!(r.check_actions().is_err());
        r.actions = vec![Action::Tag("red".into()), Action::Redirect("a@x.de".into()), Action::MoveTo("X".into())];
        assert!(r.check_actions().is_ok());
        r.actions = vec![Action::MoveToAccount("".into(), "Werbung".into())];
        assert!(r.check_actions().is_err());
        r.actions = vec![Action::MoveToAccount("ab12cd34".into(), "Werbung".into())];
        assert!(r.check_actions().is_ok());
        r.actions = vec![Action::CopyTo("A".into()), Action::MoveTo("B".into())];
        assert!(r.check_actions().is_ok());
        r.actions = vec![Action::CopyToAccount("x1".into(), "A".into()), Action::CopyTo("C".into()), Action::Trash];
        assert!(r.check_actions().is_ok());
        r.actions = vec![Action::MoveTo("B".into()), Action::Trash];
        assert!(r.check_actions().is_err());
        r.actions = vec![Action::CopyTo(" ".into())];
        assert!(r.check_actions().is_err());
        let h = parse_headers(b"Subject: hi\r\nList-Id: <a.b>\r\n  more\r\nReceived: x\r\nReceived: y\r\n\r\nBody: not a header\r\n");
        assert_eq!(h.len(), 4);
        assert_eq!(h[1], ("list-id".to_string(), "<a.b> more".to_string()));
    }

    #[test]
    fn age_filter() {
        let m = |o, v: &str| matches(group(Logic::And, vec![leaf(Field::Age, o, v)]));
        assert!(m(Op::Greater, "30"));
        assert!(!m(Op::Greater, "40"));
        assert!(m(Op::Less, "41"));
        assert!(compile(&group(Logic::And, vec![leaf(Field::Age, Op::Contains, "3")])).is_err());
        let mut f = facts();
        f.age_days = None;
        assert!(!compile(&group(Logic::And, vec![leaf(Field::Age, Op::Greater, "1")])).unwrap().matches(&f));
        assert_eq!(age_in_days("2026-12-01 10:00:00", "2026-12-17 08:00"), Some(16));
        assert_eq!(age_in_days("2025-12-17 00:00:00", "2026-12-17 00:00"), Some(365));
        assert_eq!(age_in_days("2024-02-28 00:00:00", "2024-03-01 00:00"), Some(2));
        assert_eq!(age_in_days("2027-01-01 00:00:00", "2026-12-17 00:00"), Some(0));
        assert_eq!(age_in_days("garbage", "2026-12-17 00:00"), None);
    }

    #[test]
    fn glob_basics() {
        assert!(glob("a*c", "abbbc"));
        assert!(glob("*", ""));
        assert!(glob("a?c", "abc"));
        assert!(!glob("a?c", "ac"));
        assert!(glob("*a*b*", "xxaxxbxx"));
        assert!(!glob("a*b", "abx"));
    }
}

#[cfg(test)]
mod tests {
    use super::{mime, quoted_printable, rfc2047};

    #[test]
    fn quoted_printable_decodes_soft_breaks_and_preserves_damage() {
        assert_eq!(
            quoted_printable::decode(b"Gr=C3=BC=C3=9Fe=20aus=\r\nZ=C3=BCrich"),
            "Grüße ausZürich".as_bytes()
        );
        assert_eq!(quoted_printable::decode(b"broken=QZ tail="), b"broken=QZ tail=");
    }

    #[test]
    fn rfc2047_decodes_adjacent_mixed_encoded_words() {
        let header = "=?ISO-8859-1?Q?J=F6rg?=  =?UTF-8?B?TcO8bGxlcg==?=";
        assert_eq!(rfc2047::decode_header(header), "JörgMüller");
    }

    #[test]
    fn unicode_subject_matches_in_index_and_open_message() {
        let raw = "Subject: Grüße aus =?UTF-8?Q?Z=C3=BCrich?= – 東京 📩\r\n\r\nBody";
        let expected = "Grüße aus Zürich – 東京 📩";
        assert_eq!(mime::parse_headers_only(raw.as_bytes()).subject, expected);
        assert_eq!(mime::parse_message(raw.as_bytes()).summary.subject, expected);
    }

    #[test]
    fn malformed_second_word_preserves_the_separator() {
        let raw = "=?UTF-8?Q?Hallo?= \t=?UTF-8?Q?unfinished";
        let expected = "Hallo \t=?UTF-8?Q?unfinished";
        assert_eq!(rfc2047::decode_header(raw), expected);
        assert_eq!(rfc2047::decode_header_bytes(raw.as_bytes()), expected);
    }

    #[test]
    fn rfc2047_leaves_truncated_word_readable() {
        let damaged = "Invoice =?UTF-8?Q?missing-end";
        assert_eq!(rfc2047::decode_header(damaged), damaged);
    }

    #[test]
    fn mime_parses_real_world_multipart_with_attachment() {
        let raw = concat!(
            "From: =?UTF-8?Q?J=C3=B6rg?= <sender@example.test>\r\n",
            "To: Receiver <receiver@example.test>\r\n",
            "Subject: =?UTF-8?B?UmVjaG51bmcgw7xiZXIgMTAsMDAg4oKs?=\r\n",
            "Date: Tue, 17 Dec 2026 10:15:00 +0100\r\n",
            "Message-ID: <fixture@example.test>\r\n",
            "Content-Type: multipart/mixed; boundary=mail-boundary\r\n\r\n",
            "--mail-boundary\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n\r\n",
            "Hallo,\r\ndas kostet 10,00 =E2=82=AC.\r\n",
            "--mail-boundary\r\n",
            "Content-Type: application/pdf; name=invoice.pdf\r\n",
            "Content-Disposition: attachment; filename=invoice.pdf\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "JVBERi0xLjQK\r\n",
            "--mail-boundary--\r\n"
        );
        let parsed = mime::parse_message(raw.as_bytes());
        assert_eq!(parsed.summary.from.name, "Jörg");
        assert_eq!(parsed.summary.subject, "Rechnung über 10,00 €");
        assert!(parsed.text_body.contains("10,00 €"));
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "invoice.pdf");
        assert_eq!(parsed.attachments[0].data, b"%PDF-1.4\n");
    }

    #[test]
    fn mime_survives_truncated_multipart_and_bad_encodings() {
        let raw = b"From: bad@example.test\nSubject: =?UTF-8?Q?broken\nContent-Type: multipart/mixed; boundary=oops\n\n--oops\nContent-Type: text/plain\nContent-Transfer-Encoding: quoted-printable\n\nunfinished=4Z\n--oops\nContent-Transfer-Encoding: base64\n\n%%%";
        let parsed = mime::parse_message(raw);
        assert_eq!(parsed.summary.from.address, "bad@example.test");
        assert!(parsed.text_body.contains("unfinished=4Z"));
    }
}
