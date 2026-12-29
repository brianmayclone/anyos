// SPDX-License-Identifier: MIT
//! Feed synthetic server responses through the production IMAP reader.
#![allow(dead_code)]

#[path = "../../src/protocol/imap.rs"]
pub(crate) mod imap;
#[path = "../../src/rules/imap_update.rs"]
mod imap_update;

pub(crate) mod mail {
    pub use crate::{message, mime, rfc2822};
}
pub(crate) mod applog {
    pub fn trace(_: &str) {}
}
pub(crate) mod oauth {
    pub fn xoauth2_response(_: &str, _: &str) -> String {
        unreachable!()
    }
}

mod tcp_stream {
    #[derive(Debug)]
    pub enum ConnError {
        Trusted { host: String, port: u16 },
        Eof,
    }
    impl core::fmt::Display for ConnError {
        fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
            write!(f, "{self:?}")
        }
    }

    pub struct TcpStream(Vec<u8>);
    impl TcpStream {
        pub fn connect(response: &str, _: u16, _: bool) -> Result<Self, ConnError> {
            let data = format!("* OK ready\r\nA0001 OK capabilities\r\n{response}");
            Ok(Self(data.into_bytes()))
        }
        pub fn send_line(&mut self, cmd: &str) -> Result<(), ConnError> {
            // Mutation tests interleave expected commands with replies.
            // Any extra command after a rejection fails immediately.
            if self.0.starts_with(b"> ") {
                self.0.drain(..2);
                let expected = self.recv_line()?;
                assert_eq!(expected, cmd);
                return Ok(());
            }
            if cmd.is_empty() && self.0.starts_with(b"! end") {
                return Err(ConnError::Eof);
            }
            assert!(
                cmd == "A0001 CAPABILITY"
                    || cmd == r#"A0002 LIST "" "*""#
                    || cmd == "A0002 UID SEARCH ALL"
                    || cmd == "A0002 SELECT \"INBOX\""
                    || (cmd.starts_with("A0002 UID FETCH ") && cmd.contains("BODY.PEEK["))
            );
            Ok(())
        }
        pub fn recv_line(&mut self) -> Result<String, ConnError> {
            self.recv_line_with_end().map(|(line, _)| line)
        }
        pub fn recv_line_with_end(&mut self) -> Result<(String, bool), ConnError> {
            assert!(
                !self.0.starts_with(b"> "),
                "expected a write before reading"
            );
            // Match the socket adapter: a TLS EOF or the length limit
            // can return bytes without a terminating line feed.
            if self.0.is_empty() {
                return Err(ConnError::Eof);
            }
            let end = self
                .0
                .iter()
                .position(|&b| b == b'\n')
                .map_or(self.0.len(), |i| i + 1)
                .min(65537);
            let line = String::from_utf8(self.0.drain(..end).collect()).unwrap();
            Ok((
                line.trim_end_matches(['\r', '\n']).into(),
                line.ends_with('\n'),
            ))
        }
        pub fn recv_exact(&mut self, n: usize) -> Result<Vec<u8>, ConnError> {
            // As in the socket adapter, EOF can return a short successful read.
            Ok(self.0.drain(..n.min(self.0.len())).collect())
        }
        pub fn close(&mut self) {}
        pub fn send_all(&mut self, data: &[u8]) -> Result<(), ConnError> {
            // Model a transport that accepted a prefix before disconnecting.
            // Any retry must fail the next expected-write check.
            if self.0.starts_with(b"! partial ") {
                self.0.drain(..10);
                assert!(!self.0.is_empty() && self.0.len() < data.len());
                assert!(data.starts_with(&self.0));
                self.0.clear();
                return Err(ConnError::Eof);
            }
            if self.0.starts_with(b"! write") {
                return Err(ConnError::Eof);
            }
            assert!(self.0.starts_with(b"> bytes "));
            self.0.drain(..8);
            assert_eq!(self.recv_exact(data.len())?, data);
            Ok(())
        }
        pub fn wait_readable(&self, _: u32) -> Result<bool, ConnError> {
            unreachable!()
        }
        pub fn upgrade_to_tls(&self) -> Result<(), ConnError> {
            unreachable!()
        }
    }
}

fn fetch(response: &str) -> Result<Vec<u8>, imap::ImapError> {
    let mut client = imap::ImapClient::new();
    client.connect(response, 0, false)?;
    client.fetch_body(42)
}

#[test]
fn literal_only_with_uid_before_or_after() {
    for reply in [
        "* 1 FETCH (UID 42 BODY[] {5}\r\na\0b\r\n)\r\n",
        "* 1 fetch (uid 42 body[] {5}\r\na\0b\r\n)\r\n",
        "* 1 FETCH (BODY[] {5}\r\na\0b\r\n UID 42)\r\n",
    ] {
        let wire = format!("* 5 EXISTS\r\n{reply}A0002 OK done\r\n");
        assert_eq!(fetch(&wire).unwrap(), b"a\0b\r\n");
    }
}

#[test]
fn failed_or_missing_fetch_cannot_supply_a_body() {
    for reply in [
        "A0002 NO denied\r\n",
        "A0002 OK no match\r\n",
        "* 1 FETCH (UID 42 BODY[] {1}\r\nx)\r\nA0002 BAD failed\r\n",
        "* 1 FETCH (UID 43 BODY[] {1}\r\nx)\r\nA0002 OK done\r\n",
        "* 1 FETCH (UID 42 BODY[HEADER] {1}\r\nx)\r\nA0002 OK done\r\n",
        "* 1 FETCH (BODY[] {1}\r\nx)\r\nA0002 OK done\r\n",
    ] {
        assert!(fetch(reply).is_err(), "{reply:?}");
    }
}

#[test]
fn short_literal_is_rejected_before_reading_the_tail() {
    assert!(matches!(
        fetch("* 1 FETCH (UID 42 BODY[] {5}\r\nx"),
        Err(imap::ImapError::ParseError(_))
    ));
}

fn headers(response: &str) -> Result<Vec<crate::message::MessageSummary>, imap::ImapError> {
    let mut client = imap::ImapClient::new();
    client.connect(response, 0, false)?;
    client.fetch_headers("42")
}

fn header_reply(prefix: &str, tail: &str, status: &str) -> String {
    let data = "Subject: Test\r\nContent-Type: multipart/mixed; boundary=X\r\n\r\n";
    format!("* 3 FETCH ({prefix}BODY[HEADER.FIELDS (SUBJECT CONTENT-TYPE)] {{{}}}\r\n{data}{tail})\r\nA0002 {status} done\r\n", data.len())
}

#[test]
fn headers_require_success_even_after_a_literal() {
    for status in ["NO", "BAD"] {
        let wire = header_reply("UID 42 ", "", status);
        assert!(matches!(
            headers(&wire),
            Err(imap::ImapError::ServerError(_))
        ));
    }
}

#[test]
fn header_metadata_can_follow_the_literal() {
    let wire = header_reply("", " UID 42 FLAGS (\\Seen \\Flagged) RFC822.SIZE 500", "OK");
    let rows = headers(&wire).unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!((row.uid, row.size), (42, 500));
    assert!(row.is_seen() && row.is_flagged() && row.has_attachment());
    assert_eq!(row.subject, "Test");
}

#[test]
fn unsolicited_flags_do_not_create_header_rows() {
    let wire = header_reply("UID 42 RFC822.SIZE 500 FLAGS (\\Seen) ", "", "OK");
    let rows = headers(&format!(
        "* 8 FETCH (UID 85 FLAGS (\\Seen))\r\n* OK notice {{5}}\r\n{wire}"
    ))
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].uid, 42);
    assert!(rows[0].is_seen() && rows[0].has_attachment());
}

#[test]
fn flag_keywords_are_not_fetch_metadata() {
    let wire = header_reply(
        "FLAGS (UID 43 RFC822.SIZE 7 \\Seen) UID 42 RFC822.SIZE 500 ",
        "",
        "OK",
    );
    let rows = headers(&wire).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].uid, rows[0].size), (42, 500));
    assert!(rows[0].is_seen());
}

#[test]
fn skip_headers_with_missing_or_unrequested_uid() {
    for prefix in ["", "UID 0 ", "UID 85 "] {
        assert!(headers(&header_reply(prefix, "", "OK")).unwrap().is_empty());
    }
}

#[test]
fn header_literal_must_be_complete() {
    assert!(matches!(
        headers("* 1 FETCH (UID 42 BODY[HEADER.FIELDS (SUBJECT)] {100}\r\nSubject: X"),
        Err(imap::ImapError::ParseError(_))
    ));
}

#[test]
fn header_batch_keeps_only_requested_uids_in_server_order() {
    let first = header_reply("uid 45 ", " flags (\\flagged)", "OK");
    let last = header_reply("UID 42 ", "", "OK");
    let wire = format!(
        "{}* 2 FETCH (UID 8 FLAGS (\\Seen))\r\n{last}",
        first.split_once("A0002").unwrap().0
    );
    let mut client = imap::ImapClient::new();
    client.connect(&wire, 0, false).unwrap();
    let rows = client.fetch_headers("42,44:46").unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].uid, rows[1].uid), (45, 42));
    assert!(rows[0].is_flagged() && !rows[1].is_flagged());
}

fn mailbox(wire: &str) -> imap::ImapClient {
    let mut client = imap::ImapClient::new();
    client.connect(wire, 0, false).unwrap();
    client
}

#[test]
fn search_rejects_failed_commands_even_with_partial_hits() {
    for status in ["NO", "bad"] {
        let wire = format!("* SEARCH 42\r\nA0002 {status} cannot search\r\n");
        assert!(matches!(
            mailbox(&wire).search("ALL"),
            Err(imap::ImapError::ServerError(_))
        ));
    }
}

#[test]
fn search_only_reads_hits_and_the_exact_command_tag() {
    let wire =
        "* OK SEARCH 85 complete\r\nA00020 NO unrelated\r\n* search 42 46\r\nA0002 ok done\r\n";
    assert_eq!(mailbox(wire).search("ALL").unwrap(), [42, 46]);
    assert!(mailbox("* SEARCH\r\nA0002 OK done\r\n")
        .search("ALL")
        .unwrap()
        .is_empty());
}

#[test]
fn select_uses_status_fields_instead_of_server_prose() {
    let wire = "* 8 exists\r\n* 2 RECENT\r\n* OK [UNSEEN 3] first unread\r\n\
                * OK [uidvalidity 125] valid\r\n* OK [UIDNEXT 90] next\r\n\
                * OK 55 EXISTS in another mailbox\r\nA0002 OK [READ-ONLY] NO new mail\r\n";
    let mut client = mailbox(wire);
    let status = client.select("INBOX").unwrap();
    assert_eq!((status.exists, status.recent, status.unseen), (8, 2, 3));
    assert_eq!((status.uid_validity, status.uid_next), (125, 90));
    assert_eq!(client.selected_folder.as_deref(), Some("INBOX"));
}

#[test]
fn failed_select_clears_the_previous_folder() {
    for status in ["no", "BAD"] {
        let mut client = mailbox(&format!("A0002 {status} selection failed\r\n"));
        client.selected_folder = Some("Archive".into());
        assert!(matches!(
            client.select("INBOX"),
            Err(imap::ImapError::ServerError(_))
        ));
        assert!(client.selected_folder.is_none());
    }
}

#[test]
fn empty_mailbox_does_not_inherit_counts_from_server_text() {
    let wire = "* 0 EXISTS\r\n* 0 RECENT\r\n* OK 99 EXISTS elsewhere\r\n\
                * OK UIDNEXT 85 is only text\r\nA0002 OK selected\r\n";
    let status = mailbox(wire).select("INBOX").unwrap();
    assert_eq!((status.exists, status.recent, status.uid_next), (0, 0, 0));
}

#[test]
fn search_discards_notifications_and_keeps_real_hits() {
    let wire = "* OK SEARCH 85 done\r\n* 42 EXISTS\r\n* SEARCH 10 12\r\nA0002 OK complete\r\n";
    assert_eq!(mailbox(wire).search("ALL").unwrap(), [10, 12]);
}

#[test]
fn list_rejects_partial_results_and_allows_empty_success() {
    assert!(mailbox("A0002 OK empty\r\n")
        .list_folders()
        .unwrap()
        .is_empty());
    for code in ["NO", "bad"] {
        let wire = format!("* LIST () NIL INBOX\r\nA0002 {code} failed\r\n");
        assert!(matches!(
            mailbox(&wire).list_folders(),
            Err(imap::ImapError::ServerError(_))
        ));
    }
}

#[test]
fn list_reads_atom_after_quoted_delimiter() {
    let wire = "* LIST () \".\" Projects.2026\r\n* LIST () \".\" INBOX\r\nA0002 OK done\r\n";
    let rows = mailbox(wire).list_folders().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "INBOX");
    assert_eq!(rows[1].name, "Projects.2026");
    assert_eq!(rows[1].delimiter, '.');
}

#[test]
fn list_decodes_escaped_names_before_extension_fields() {
    let wire = concat!(
        r#"* LIST () "/" "Team \"Alpha\" \\ 2026" ("OLDNAME" ("Earlier"))"#,
        "\r\nA0002 OK done\r\n"
    );
    let rows = mailbox(wire).list_folders().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, r#"Team "Alpha" \ 2026"#);
}

#[test]
fn list_recognizes_only_the_list_token_and_ignores_flag_case() {
    let wire = "* LISTING () NIL Other\r\n* LiSt (\\hAsChiLdReN \\sEnT) NIL \"Outgoing\"\r\nA0002 OK done\r\n";
    let rows = mailbox(wire).list_folders().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Outgoing");
    assert!(rows[0].has_children && rows[0].special_use == imap::SpecialUse::Sent);
}

#[test]
fn list_preserves_spaces_and_escaped_hierarchy_separator() {
    let wire = concat!(
        r#"* LIST (\HasNoChildren) "\\" "Team\\Project A ""#,
        "\r\n",
        r#"* LIST () nil "Inbox""#,
        "\r\nA0002 OK done\r\n"
    );
    let rows = mailbox(wire).list_folders().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Inbox");
    assert_eq!(rows[1].name, "Team\\Project A ");
    assert_eq!(rows[1].delimiter, '\\');
    assert!(!rows[1].has_children);
}

#[test]
fn list_does_not_invent_names_from_incomplete_lines() {
    let wire = concat!(
        "* LIST () \"/\"\r\n",
        "* LIST () \"/\" \"unclosed\r\n",
        "* LIST ) (\r\n",
        "* LIST () NIL Projects\r\nA0002 OK done\r\n"
    );
    let rows = mailbox(wire).list_folders().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Projects");
}

#[test]
fn list_reads_literal_bytes_before_extensions_and_next_row() {
    let name = "Büro \"A\" \\ 2026";
    let wire = format!(
        "* LIST (\\HasChildren \\Sent) \".\" {{{}}}\r\n{name} (\"OLDNAME\" (\"Before )\"))\r\n\
         * LIST () NIL INBOX\r\nA0002 OK listed\r\n",
        name.len()
    );
    let rows = mailbox(&wire).list_folders().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "INBOX");
    assert_eq!(rows[1].name, name);
    assert_eq!(rows[1].delimiter, '.');
    assert!(rows[1].has_children && rows[1].special_use == imap::SpecialUse::Sent);
}

#[test]
fn list_literal_can_begin_with_the_command_tag() {
    let wire = "* LIST () NIL {10}\r\nA0002 Work\r\nA0002 OK done\r\n";
    let rows = mailbox(wire).list_folders().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "A0002 Work");
}

#[test]
fn list_short_literal_rejects_the_whole_response() {
    let wire = "* LIST () NIL INBOX\r\n* LIST () NIL {8}\r\nWork";
    assert!(matches!(
        mailbox(wire).list_folders(),
        Err(imap::ImapError::ParseError(_))
    ));
}

#[test]
fn list_literal_needs_both_line_end_and_completion() {
    for tail in ["", "\r\n", "A0002 OK done\r\n", " ("] {
        let wire = format!("* LIST () NIL {{4}}\r\nWork{tail}");
        assert!(mailbox(&wire).list_folders().is_err());
    }
}

#[test]
fn list_literal_rejects_bad_lengths_and_truncated_extension() {
    for reply in [
        "{4\r\nWork\r\n",
        "{3}\r\nWork\r\n",
        "{5}\r\nWork\r\n",
        "{65537}\r\n",
        "{4}\r\nWork (\"OLDNAME\" (\"Before\")\r\n",
    ] {
        let wire = format!("* LIST () NIL {reply}A0002 OK done\r\n");
        assert!(
            matches!(
                mailbox(&wire).list_folders(),
                Err(imap::ImapError::ParseError(_))
            ),
            "{reply:?}"
        );
    }
}

#[test]
fn list_literal_with_failed_completion_is_discarded() {
    let wire = "* LIST () NIL {4}\r\nWork\r\nA0002 NO failed\r\n";
    assert!(matches!(
        mailbox(wire).list_folders(),
        Err(imap::ImapError::ServerError(_))
    ));
}

#[test]
fn list_drops_unfinished_stream_but_keeps_completed_rejection() {
    let mut broken = mailbox("* LIST () NIL {3}\r\nWork\r\nA0002 OK listed\r\n");
    broken.selected_folder = Some("INBOX".into());
    assert!(broken.list_folders().is_err());
    assert!(!broken.is_connected());
    assert!(broken.selected_folder.is_none());

    let mut rejected = mailbox("* LIST () NIL {4}\r\nWork\r\nA0002 NO failed\r\n");
    rejected.selected_folder = Some("INBOX".into());
    assert!(rejected.list_folders().is_err());
    assert!(rejected.is_connected());
    assert_eq!(rejected.selected_folder.as_deref(), Some("INBOX"));
}

#[test]
fn interrupted_fetch_drops_connection_and_folder() {
    for wire in [
        "* 1 FETCH (UID 42 BODY[] {4}\r\na",
        "* 1 FETCH (UID 42 BODY[] {1}\r\na",
        "* 1 FETCH (UID 42 BODY[] {1}\r\na)\r\n",
    ] {
        let mut client = mailbox(wire);
        client.selected_folder = Some("INBOX".into());
        assert!(client.fetch_body(42).is_err());
        assert!(!client.is_connected(), "{wire:?}");
        assert!(client.selected_folder.is_none());
    }
}

#[test]
fn interrupted_fetch_headers_discards_earlier_rows() {
    let first = header_reply("UID 42 ", "", "OK");
    let wire = format!(
        "{}* 2 FETCH (UID 43 BODY[HEADER.FIELDS (SUBJECT)] {{9}}\r\nSub",
        first.split_once("A0002").unwrap().0
    );
    let mut client = mailbox(&wire);
    client.selected_folder = Some("INBOX".into());
    assert!(client.fetch_headers("42,43").is_err());
    assert!(!client.is_connected());
    assert!(client.selected_folder.is_none());
}

#[test]
fn broken_fetch_tail_cannot_turn_partial_bytes_into_success() {
    for tail in ["", "more)", " more)", " UID)", " X a(b)", " FLAGS (\\Seen)"] {
        let mut client = mailbox(&format!(
            "* 1 FETCH (UID 42 BODY[] {{1}}\r\na{tail}\r\nA0002 OK done\r\n"
        ));
        assert!(client.fetch_body(42).is_err(), "{tail:?}");
        assert!(!client.is_connected());
    }
}

#[test]
fn completed_fetch_rejection_keeps_the_selected_folder() {
    for status in ["NO", "BAD"] {
        let wire = header_reply("UID 42 ", "", status);
        let mut client = mailbox(&wire);
        client.selected_folder = Some("INBOX".into());
        assert!(matches!(
            client.fetch_headers("42"),
            Err(imap::ImapError::ServerError(_))
        ));
        assert!(client.is_connected());
        assert_eq!(client.selected_folder.as_deref(), Some("INBOX"));
    }
}

#[test]
fn invalid_fetch_length_cannot_hide_a_later_result() {
    for length in ["{4", "{+1}", "{x}"] {
        let wire = format!("* 1 FETCH (UID 42 BODY[] {length}\r\n* 2 FETCH (UID 42 BODY[] {{1}}\r\nx)\r\nA0002 OK done\r\n");
        let mut client = mailbox(&wire);
        assert!(matches!(
            client.fetch_body(42),
            Err(imap::ImapError::ParseError(_))
        ));
        assert!(!client.is_connected());
    }
}

#[test]
fn fetch_with_trailing_flags_and_uid_stays_connected() {
    let mut client =
        mailbox("* 1 FETCH (BODY[] {1}\r\nx FLAGS (\\Seen) UID 42)\r\nA0002 OK done\r\n");
    assert_eq!(client.fetch_body(42).unwrap(), b"x");
    assert!(client.is_connected());
}

#[test]
fn fetch_rejects_unterminated_completion_at_eof() {
    for suffix in ["", "\r"] {
        let wire = format!("* 1 FETCH (UID 42 BODY[] {{1}}\r\nx)\r\nA0002 OK done{suffix}");
        let mut client = mailbox(&wire);
        client.selected_folder = Some("INBOX".into());
        assert!(client.fetch_body(42).is_err());
        assert!(!client.is_connected());
        assert!(client.selected_folder.is_none());
    }
}

#[test]
fn fetch_rejects_a_completion_cut_at_the_line_limit() {
    let wire = format!(
        "* 1 FETCH (UID 42 BODY[] {{1}}\r\nx)\r\nA0002 OK {}\r\n",
        "z".repeat(65537)
    );
    let mut client = mailbox(&wire);
    assert!(client.fetch_body(42).is_err());
    assert!(!client.is_connected());
}

#[test]
fn fetch_accepts_a_complete_line_at_the_limit() {
    let wire = format!(
        "* 1 FETCH (UID 42 BODY[] {{1}}\r\nx)\r\nA0002 OK {}\r\n",
        "z".repeat(65536 - 10)
    );
    assert_eq!(fetch(&wire).unwrap(), b"x");
}

#[test]
fn list_does_not_assign_roles_to_partial_matches() {
    for name in [
        "Presentations",
        "Draft review",
        "Deleted research",
        "Junkers",
        "Spam reports",
        "Archivierung",
        "Trash/2026",
        "Sent/Projects",
        "Projects/INBOX",
    ] {
        let wire = format!("* LIST () \"/\" \"{name}\"\r\nA0002 OK done\r\n");
        let rows = mailbox(&wire).list_folders().unwrap();
        assert!(rows[0].special_use == imap::SpecialUse::None, "{name}");
    }
}

#[test]
fn list_uses_declared_delimiter_only_for_role_names() {
    for wire in [
        "* LIST () NIL \"Work/Sent\"\r\nA0002 OK done\r\n",
        "* LIST () \".\" \"Work/Sent\"\r\nA0002 OK done\r\n",
    ] {
        let rows = mailbox(wire).list_folders().unwrap();
        assert!(rows[0].special_use == imap::SpecialUse::None);
    }
}

#[test]
fn list_keeps_standard_roles_and_prefers_explicit_flags() {
    use imap::SpecialUse;
    for (name, role) in [
        ("Inbox", SpecialUse::Inbox),
        ("[Gmail].Sent Mail", SpecialUse::Sent),
        ("INBOX.Drafts", SpecialUse::Drafts),
        ("Entwürfe", SpecialUse::Drafts),
        ("Papierkorb", SpecialUse::Trash),
        ("Deleted Items", SpecialUse::Trash),
        ("Junk E-mail", SpecialUse::Spam),
        ("Archiv", SpecialUse::Archive),
        ("Sent Items", SpecialUse::Sent),
    ] {
        let wire = format!("* LIST () \".\" \"{name}\"\r\nA0002 OK done\r\n");
        let rows = mailbox(&wire).list_folders().unwrap();
        assert!(rows[0].special_use == role, "{name}");
        assert_eq!(rows[0].name, name);
    }
    let wire = "* LIST (\\tRaSh) \"/\" \"Sent\"\r\nA0002 OK done\r\n";
    assert!(mailbox(wire).list_folders().unwrap()[0].special_use == SpecialUse::Trash);
}

#[test]
fn search_keeps_uids_across_multiple_line_chunks() {
    let mut wire = String::from("* SEARCH");
    for uid in 1..=30000 {
        wire.push_str(&format!(" {uid}"));
    }
    wire.push_str("\r\nA0002 OK done\r\n");
    let mut client = mailbox(&wire);
    let hits = client.search("ALL").unwrap();
    assert_eq!(hits.len(), 30000);
    assert!(hits.into_iter().eq(1..=30000));
    assert!(client.is_connected());
}

#[test]
fn search_rejects_an_unterminated_status() {
    let mut client = mailbox("* SEARCH 1 2\r\nA0002 OK done");
    client.selected_folder = Some("INBOX".into());
    assert!(client.search("ALL").is_err());
    assert!(!client.is_connected());
    assert!(client.selected_folder.is_none());
}

#[test]
fn search_rejects_long_incomplete_results() {
    let mut client = mailbox(&format!("* SEARCH {}", "42 ".repeat(23000)));
    assert!(client.search("ALL").is_err());
    assert!(!client.is_connected());
}

#[test]
fn search_does_not_read_a_status_inside_a_continued_notice() {
    let wire = format!(
        "* OK {}A0002 OK prose\r\n* SEARCH 27\r\nA0002 NO failed\r\n",
        "x".repeat(65532)
    );
    let mut client = mailbox(&wire);
    assert!(matches!(
        client.search("ALL"),
        Err(imap::ImapError::ServerError(line)) if line == "A0002 NO failed"
    ));
    assert!(client.is_connected());
}

#[test]
fn search_splits_a_ten_digit_uid_at_the_limit() {
    // The first chunk ends after 42949, followed by 67295 in the next.
    let wire = format!(
        "* SEARCH {}4294967295 4294967296 0 42\r\n* SEARCH 90\r\nA0002 OK done\r\n",
        " ".repeat(65523)
    );
    assert_eq!(mailbox(&wire).search("ALL").unwrap(), [u32::MAX, 42, 90]);
}

#[test]
fn search_rejection_after_long_results_discards_hits_only() {
    let wire = format!("* SEARCH {}\r\nA0002 BAD rejected\r\n", "42 ".repeat(23000));
    let mut client = mailbox(&wire);
    client.selected_folder = Some("INBOX".into());
    assert!(matches!(
        client.search("ALL"),
        Err(imap::ImapError::ServerError(_))
    ));
    assert!(client.is_connected());
    assert_eq!(client.selected_folder.as_deref(), Some("INBOX"));
}

#[test]
fn select_rejects_an_unterminated_completion() {
    for suffix in ["", "\r"] {
        let wire = format!("* 8 EXISTS\r\nA0002 OK selected{suffix}");
        let mut client = mailbox(&wire);
        client.selected_folder = Some("Archive".into());
        assert!(client.select("INBOX").is_err());
        assert!(client.selected_folder.is_none());
        assert!(!client.is_connected());
    }
}

#[test]
fn select_does_not_read_a_tag_in_a_continued_notice() {
    let wire = format!(
        "* OK {}A0002 OK prose\r\nA0002 NO refused\r\n",
        "x".repeat(65532)
    );
    let mut client = mailbox(&wire);
    assert!(client.select("INBOX").is_err());
    assert!(client.selected_folder.is_none());
    assert!(!client.is_connected());
}

#[test]
fn select_drops_connection_if_interrupted_after_counts() {
    let mut client = mailbox("* 8 EXISTS\r\n* 2 RECENT\r\n");
    client.selected_folder = Some("Archive".into());
    assert!(client.select("INBOX").is_err());
    assert!(client.selected_folder.is_none());
    assert!(!client.is_connected());
}

#[test]
fn select_keeps_connection_after_complete_rejection() {
    for status in ["NO", "bad"] {
        let wire = format!("* 8 EXISTS\r\nA0002 {status} refused\r\n");
        let mut client = mailbox(&wire);
        client.selected_folder = Some("Archive".into());
        assert!(matches!(
            client.select("INBOX"),
            Err(imap::ImapError::ServerError(_))
        ));
        assert!(client.selected_folder.is_none());
        assert!(client.is_connected());
    }
}

#[test]
fn store_uses_status_instead_of_explanation() {
    let wire = "* 1 FETCH (UID 42 FLAGS (\\Seen))\r\nA0002 ok NO CHANGE\r\n";
    assert!(
        mailbox(&format!("> A0002 UID STORE 42 +FLAGS (\\Seen)\r\n{wire}"))
            .mark_seen(42)
            .is_ok()
    );
    assert!(mailbox(&format!(
        "> A0002 UID STORE 42 -FLAGS (\\Flagged)\r\n{wire}"
    ))
    .mark_flagged(42, false)
    .is_ok());
    assert!(mailbox(&format!(
        "> A0002 UID STORE 42,46 +FLAGS (\\Seen)\r\n{wire}"
    ))
    .store_flags_many(&[42, 46], "+FLAGS", "\\Seen")
    .is_ok());
}

#[test]
fn store_rejects_failed_and_incomplete_commands() {
    for status in ["no", "bAd", "OKAY"] {
        let wire = format!("> A0002 UID STORE 42 +FLAGS (\\Seen)\r\nA0002 {status} refused\r\n");
        assert!(matches!(
            mailbox(&wire).mark_seen(42),
            Err(imap::ImapError::ServerError(_))
        ));
        assert!(matches!(
            mailbox(&wire.replace("42 ", "42,46 ")).store_flags_many(&[42, 46], "+FLAGS", "\\Seen"),
            Err(imap::ImapError::ServerError(_))
        ));
    }
}

#[test]
fn store_drops_connection_on_interrupted_completion() {
    let mut client = mailbox("> A0002 UID STORE 42 +FLAGS (\\Seen)\r\nA0002 OK partial");
    client.selected_folder = Some("INBOX".into());
    assert!(client.mark_seen(42).is_err());
    assert!(!client.is_connected());
    assert!(client.selected_folder.is_none());
}

#[test]
fn move_stops_after_rejected_copy() {
    for set in ["42", "42,46"] {
        let mut client = mailbox(&format!(
            "> A0002 UID COPY {set} \"Archive\"\r\nA0002 no refused\r\n"
        ));
        let result = if set == "42" {
            client.move_message(42, "Archive")
        } else {
            client.move_messages(&[42, 46], "Archive")
        };
        assert!(matches!(result, Err(imap::ImapError::ServerError(_))));
        assert!(client.is_connected());
    }
}

#[test]
fn move_stops_after_rejected_store() {
    let mut client = mailbox(concat!(
        "> A0002 UID COPY 42,46 \"Archive\"\r\nA0002 OK copied\r\n",
        "> A0003 UID STORE 42,46 +FLAGS (\\Deleted)\r\nA0003 bad refused\r\n"
    ));
    assert!(matches!(
        client.move_messages(&[42, 46], "Archive"),
        Err(imap::ImapError::ServerError(_))
    ));
}

#[test]
fn move_checks_the_native_command_status() {
    for (status, success) in [("no refused", false), ("OK NO changes", true)] {
        let mut client = mailbox(&format!(
            "> A0002 UID MOVE 42,46 \"Archive\"\r\nA0002 {status}\r\n"
        ));
        client.capabilities.push("MOVE".into());
        assert_eq!(client.move_messages(&[42, 46], "Archive").is_ok(), success);
    }
}

#[test]
fn expunge_rejects_no_even_after_updates() {
    let mut client = mailbox("> A0002 EXPUNGE\r\n* 12 EXPUNGE\r\nA0002 NO refused\r\n");
    assert!(matches!(
        client.expunge(),
        Err(imap::ImapError::ServerError(_))
    ));
}

#[test]
fn empty_delete_does_not_expunge() {
    assert!(mailbox("").delete_messages(&[]).is_ok());
}

#[test]
fn move_fallback_checks_expunge_after_successful_copy_and_store() {
    for (status, success) in [("NO refused", false), ("OK done", true)] {
        let mut client = mailbox(&format!(
            "> A0002 UID COPY 42,46 \"Archive\"\r\nA0002 OK copied\r\n\
             > A0003 UID STORE 42,46 +FLAGS (\\Deleted)\r\nA0003 OK marked\r\n\
             > A0004 EXPUNGE\r\n* 12 EXPUNGE\r\nA0004 {status}\r\n"
        ));
        assert_eq!(client.move_messages(&[42, 46], "Archive").is_ok(), success);
    }
}

#[test]
fn empty_batches_do_not_send_commands() {
    let mut client = mailbox("");
    client.store_flags_many(&[], "+FLAGS", "\\Seen").unwrap();
    client.move_messages(&[], "Archive").unwrap();
    client.capabilities.push("MOVE".into());
    client.move_messages(&[], "Archive").unwrap();
    client.delete_messages(&[]).unwrap();
    assert!(client.is_connected());
}

#[test]
fn single_move_checks_store_before_expunge() {
    let mut client = mailbox(concat!(
        "> A0002 UID COPY 42 \"Archive\"\r\nA0002 OK copied\r\n",
        "> A0003 UID STORE 42 +FLAGS (\\Deleted)\r\nA0003 nO refused\r\n"
    ));
    assert!(
        matches!(client.move_message(42,"Archive"), Err(imap::ImapError::ServerError(line)) if line == "A0003 nO refused")
    );
    assert!(client.is_connected());
}

#[test]
fn move_fallback_drops_connection_if_copy_is_interrupted() {
    let mut client = mailbox("> A0002 UID COPY 42,46 \"Archive\"\r\nA0002 OK copied");
    client.selected_folder = Some("INBOX".into());
    assert!(client.move_messages(&[42, 46], "Archive").is_err());
    assert!(!client.is_connected());
    assert!(client.selected_folder.is_none());
}

fn check_folder_updates(
    response: &str,
    check: impl Fn(&imap::ImapClient, Result<(), imap::ImapError>),
) {
    for verb in ["CREATE", "DELETE", "RENAME"] {
        let target = if verb == "RENAME" {
            " \"Team \\\\ Beta\""
        } else {
            ""
        };
        let mut client = mailbox(&format!(
            "> A0002 {verb} \"Team \\\"A\\\"\"{target}\r\n{response}"
        ));
        client.selected_folder = Some("INBOX".into());
        let result = match verb {
            "CREATE" => client.create_folder("Team \"A\""),
            "DELETE" => client.delete_folder("Team \"A\""),
            _ => client.rename_folder("Team \"A\"", "Team \\ Beta"),
        };
        check(&client, result);
    }
}

#[test]
fn folder_updates_ignore_status_words_in_explanations() {
    check_folder_updates(
        "* 3 EXISTS\r\nA0002 ok BAD and NO are text\r\n",
        |client, result| {
            assert!(result.is_ok());
            assert_eq!(client.selected_folder.as_deref(), Some("INBOX"));
        },
    );
}

#[test]
fn folder_updates_require_an_exact_success_status() {
    for status in ["no", "bAd", "OKAY"] {
        let reply = format!("A0002 {status} refused");
        check_folder_updates(
            &format!("A00020 OK unrelated\r\n{reply}\r\n"),
            |client, result| {
                assert!(matches!(result, Err(imap::ImapError::ServerError(line)) if line == reply));
                assert!(client.is_connected());
                assert_eq!(client.selected_folder.as_deref(), Some("INBOX"));
            },
        );
    }
}

#[test]
fn folder_updates_drop_interrupted_responses() {
    for response in ["A0002 OK partial", "* 3 EXISTS\r\n"] {
        check_folder_updates(response, |client, result| {
            assert!(result.is_err());
            assert!(!client.is_connected());
            assert!(client.selected_folder.is_none());
        });
    }
}

const APPEND_DATA: &str = "ä\r\nA0002 OK body\r\n\0";

fn append_client(wire: &str) -> imap::ImapClient {
    let mut client = mailbox(&format!(
        "> A0002 APPEND \"Sent Mail\" (\\Seen) {{{}}}\r\n{wire}",
        APPEND_DATA.len()
    ));
    client.selected_folder = Some("INBOX".into());
    client
}

fn append_test_message(client: &mut imap::ImapClient) -> Result<(), imap::ImapError> {
    client.append("Sent Mail", "\\Seen", APPEND_DATA.as_bytes())
}

fn append_exchange(status: &str) -> String {
    format!("+ ready\r\n> bytes {APPEND_DATA}> \r\n{status}")
}

#[test]
fn append_allows_notifications_before_and_after_the_literal() {
    let wire = append_exchange("* 9 EXISTS\r\nA0002 OK saved\r\n");
    let mut client = append_client(&format!("* 8 EXISTS\r\n{wire}"));
    append_test_message(&mut client).unwrap();
    assert!(client.is_connected());
}

#[test]
fn append_checks_the_exact_tag() {
    let mut client = append_client(&append_exchange("A00020 OK other\r\nA0002 NO refused\r\n"));
    assert!(
        matches!(append_test_message(&mut client), Err(imap::ImapError::ServerError(line)) if line == "A0002 NO refused")
    );
}

#[test]
fn append_ignores_status_words_in_success_text() {
    let mut client = append_client(&append_exchange("A0002 ok [APPENDUID 4 9] NO error\r\n"));
    append_test_message(&mut client).unwrap();
}

#[test]
fn append_preserves_selection_after_completed_rejections() {
    for reply in ["A0002 no refused\r\n", "A0002 bAd failed\r\n"] {
        for wire in [String::from(reply), append_exchange(reply)] {
            let mut client = append_client(&wire);
            assert!(matches!(
                append_test_message(&mut client),
                Err(imap::ImapError::ServerError(_))
            ));
            assert!(client.is_connected());
            assert_eq!(client.selected_folder.as_deref(), Some("INBOX"));
        }
    }
}

#[test]
fn append_never_writes_before_a_complete_continuation() {
    for wire in ["+ ready", "+bad\r\n", "* BYE closing\r\n+ ready\r\n"] {
        let mut client = append_client(wire);
        assert!(append_test_message(&mut client).is_err());
        assert!(!client.is_connected());
        assert!(client.selected_folder.is_none());
    }
}

#[test]
fn append_drops_interrupted_transfers() {
    for wire in [
        String::from("+ ready\r\n! write"),
        String::from("+ ready\r\n! partial ä\r\nA000"),
        format!("+ ready\r\n> bytes {APPEND_DATA}! end"),
        append_exchange(""),
        append_exchange("A0002 OK incomplete"),
    ] {
        let mut client = append_client(&wire);
        assert!(append_test_message(&mut client).is_err());
        assert!(!client.is_connected());
        assert!(client.selected_folder.is_none());
    }
}

#[test]
fn append_rejects_a_second_continuation() {
    let mut client = append_client(&append_exchange("+ again\r\nA0002 OK done\r\n"));
    assert!(append_test_message(&mut client).is_err());
    assert!(!client.is_connected());
}

#[test]
fn append_needs_a_write_before_success() {
    let mut client = append_client("A0002 OK premature\r\n");
    assert!(append_test_message(&mut client).is_err());
    assert!(!client.is_connected());
}

#[test]
fn append_allows_an_empty_message_with_a_bare_continuation() {
    let mut client =
        mailbox("> A0002 APPEND \"Drafts\" () {0}\r\n+\r\n> bytes > \r\nA0002 OK saved\r\n");
    client.append("Drafts", "", b"").unwrap();
    assert!(client.is_connected());
}

fn rule_append(client: &mut imap::ImapClient, create: bool) -> Result<(), imap::ImapError> {
    client.append_to_folder("Sent Mail", "\\Seen", APPEND_DATA.as_bytes(), create)
}

#[test]
fn rule_append_creates_only_on_a_missing_mailbox_response() {
    for reply in [
        "A0002 NO [OVERQUOTA] full\r\n",
        "A0002 BAD [TRYCREATE] invalid\r\n",
        "A0002 NO text [TRYCREATE] later\r\n",
        "A0002 NO [TRYCREATE]suffix\r\n",
    ] {
        for wire in [String::from(reply), append_exchange(reply)] {
            let mut client = append_client(&wire);
            assert!(matches!(rule_append(&mut client, true),
                Err(imap::ImapError::ServerError(line)) if line == reply.trim_end()));
            assert!(client.is_connected());
        }
    }
}

#[test]
fn rule_append_respects_disabled_creation_and_failed_create() {
    let refusal = "A0002 NO [TRYCREATE] missing\r\n";
    assert!(rule_append(&mut append_client(refusal), false).is_err());
    let mut client = append_client(&format!(
        "{refusal}> A0003 CREATE \"Sent Mail\"\r\nA0003 NO denied\r\n"
    ));
    assert!(matches!(rule_append(&mut client, true),
        Err(imap::ImapError::ServerError(line)) if line == "A0003 NO denied"));
}

#[test]
fn rule_append_retries_once_with_the_same_mailbox_flags_and_bytes() {
    for (status, success) in [("OK saved", true), ("NO [TRYCREATE] still missing", false)] {
        let wire = format!(
            "A0002 no [TryCreate] missing\r\n> A0003 CREATE \"Sent Mail\"\r\nA0003 OK created\r\n> A0004 APPEND \"Sent Mail\" (\\Seen) {{{}}}\r\n{}",
            APPEND_DATA.len(), append_exchange(&format!("A0004 {status}\r\n"))
        );
        let mut client = append_client(&wire);
        assert_eq!(rule_append(&mut client, true).is_ok(), success);
        assert!(client.is_connected());
    }
}

#[test]
fn rule_append_preserves_interruption_instead_of_attempting_create() {
    let mut client = append_client(&append_exchange("A0002 NO [TRYCREATE] missing"));
    assert!(matches!(
        rule_append(&mut client, true),
        Err(imap::ImapError::ParseError(_))
    ));
    assert!(!client.is_connected());
    rule_append(
        &mut append_client(&append_exchange("A0002 OK saved\r\n")),
        true,
    )
    .unwrap();
}

#[test]
fn rule_flags_rejected_undo_stops_before_move() {
    for status in ["NO refused\r\n", "BAD invalid\r\n", "OK truncated"] {
        let wire = format!("> A0002 UID STORE 42 -FLAGS (\\Seen)\r\nA0002 {status}");
        let mut client = mailbox(&wire);
        let result = imap_update::update(
            &mut client,
            42,
            crate::message::FLAG_SEEN,
            true,
            Some("Inbox"),
        );
        if status.ends_with('\n') {
            assert!(matches!(result, Err(imap::ImapError::ServerError(_))));
        } else {
            assert!(matches!(result, Err(imap::ImapError::ParseError(_))));
        }
    }
}

#[test]
fn rule_flags_undo_reports_failure_without_a_move() {
    let mut client = mailbox("> A0002 UID STORE 42 -FLAGS (\\Flagged)\r\nA0002 NO denied\r\n");
    assert!(
        imap_update::update(&mut client, 42, crate::message::FLAG_FLAGGED, true, None).is_err()
    );
}

#[test]
fn rule_flags_combine_both_changes_and_stop_on_refusal() {
    for (undo, sign) in [(false, "+"), (true, "-")] {
        for status in ["OK", "NO", "BAD"] {
            let wire = format!(
                "> A0002 UID STORE 42 {sign}FLAGS (\\Seen \\Flagged)\r\nA0002 {status} done\r\n"
            );
            let flags = crate::message::FLAG_SEEN
                | crate::message::FLAG_FLAGGED
                | crate::message::FLAG_DELETED;
            let mut client = mailbox(&wire);
            let dest = (status != "OK").then_some("Trash");
            let result = imap_update::update(&mut client, 42, flags, undo, dest);
            assert_eq!(result.is_ok(), status == "OK");
        }
    }
}

#[test]
fn rule_flags_skip_empty_and_move_only_after_success() {
    let mut client = mailbox(concat!(
        "> A0002 UID STORE 42 +FLAGS (\\Flagged)\r\nA0002 OK marked\r\n",
        "> A0003 UID COPY 42 \"Remote Mail\"\r\nA0003 OK copied\r\n",
        "> A0004 UID STORE 42 +FLAGS (\\Deleted)\r\nA0004 OK deleted\r\n",
        "> A0005 EXPUNGE\r\nA0005 OK done\r\n"
    ));
    imap_update::update(&mut client, 42, crate::message::FLAG_DELETED, false, None).unwrap();
    imap_update::update(
        &mut client,
        42,
        crate::message::FLAG_FLAGGED,
        false,
        Some("Remote Mail"),
    )
    .unwrap();
}

pub(crate) mod storage {
    pub(crate) mod account {
        use alloc::string::String;
        pub struct Account(pub bool);
        impl Account {
            pub fn is_imap(&self) -> bool {
                self.0
            }
            pub fn remote_folder(&self, name: &str) -> String {
                match name {
                    "Archive" => "Archiv 2026",
                    "Sent" => "Gesendet",
                    "Drafts" => "Entwürfe",
                    other => other,
                }
                .into()
            }
        }
    }
}

#[test]
fn rule_folder_recognizes_mapped_destination_without_creation() {
    let mut client = mailbox("");
    let mut list = Vec::from([String::from("Archiv 2026")]);
    for create in [false, true] {
        assert!(imap_update::ensure_folder(
            &mut client,
            Some(&mut list),
            &storage::account::Account(true),
            "Archive",
            create
        ));
    }
    assert_eq!(list.len(), 1);
}

#[test]
fn rule_folder_local_name_does_not_replace_server_name() {
    let mut client = mailbox("");
    let mut list = Vec::from([String::from("Archive")]);
    assert!(!imap_update::ensure_folder(
        &mut client,
        Some(&mut list),
        &storage::account::Account(true),
        "Archive",
        false
    ));
}

#[test]
fn rule_folder_creates_and_remembers_mapped_name_once() {
    let mut client = mailbox("> A0002 CREATE \"Archiv 2026\"\r\nA0002 OK created\r\n");
    let mut list = Vec::new();
    for _ in 0..2 {
        assert!(imap_update::ensure_folder(
            &mut client,
            Some(&mut list),
            &storage::account::Account(true),
            "Archive",
            true
        ));
    }
    assert_eq!(list, ["Archiv 2026"]);
}

#[test]
fn rule_folder_does_not_cache_failure_or_create_without_list() {
    let mut client = mailbox("> A0002 CREATE \"Projects\"\r\nA0002 NO refused\r\n");
    let mut list = Vec::new();
    assert!(imap_update::ensure_folder(
        &mut client,
        None,
        &storage::account::Account(true),
        "Projects",
        true
    ));
    assert!(!imap_update::ensure_folder(
        &mut client,
        Some(&mut list),
        &storage::account::Account(true),
        "Projects",
        true
    ));
    assert!(list.is_empty());
}

#[test]
fn rule_flags_only_send_incremental_changes_for_the_requested_marks() {
    use crate::message::*;
    let unrelated = FLAG_ANSWERED | FLAG_DELETED | FLAG_DRAFT | FLAG_JUNK | FLAG_HAS_ATTACHMENT;
    for (marks, names) in [
        (FLAG_SEEN, r"\Seen"),
        (FLAG_FLAGGED, r"\Flagged"),
        (FLAG_SEEN | FLAG_FLAGGED, r"\Seen \Flagged"),
    ] {
        // A bare FLAGS would replace even server keywords unknown to anyMail.
        let mut client = mailbox(&format!(
            "> A0002 UID STORE 42 +FLAGS ({names})\r\n* 1 FETCH (UID 42 FLAGS (\\Answered $Work {names}))\r\nA0002 OK set\r\n\
             > A0003 UID STORE 42 -FLAGS ({names})\r\n* 1 FETCH (UID 42 FLAGS (\\Answered $Work))\r\nA0003 OK unset\r\n"
        ));
        for undo in [false, true] {
            imap_update::update(&mut client, 42, unrelated, undo, None).unwrap();
            imap_update::update(&mut client, 42, marks | unrelated, undo, None).unwrap();
        }
    }
}

#[test]
fn rule_moves_ignore_aliases_only_for_imap() {
    for imap in [true, false] {
        let account = storage::account::Account(imap);
        for (src, dst) in [("Archive", "Archiv 2026"), ("Archiv 2026", "Archive")] {
            assert_eq!(imap_update::same_folder(&account, src, dst), imap);
        }
        assert!(imap_update::same_folder(&account, "Archive", "ARCHIVE"));
        assert!(!imap_update::same_folder(
            &account,
            "Archive",
            "Archiv 2025"
        ));
        assert!(!imap_update::same_folder(
            &account,
            "Archive",
            "Archiv 2026/Sub"
        ));
    }
}

#[test]
fn rule_moves_from_local_sent_keep_the_other_local_folder() {
    let account = storage::account::Account(true);
    assert!(!imap_update::same_folder(&account, "Sent", "Gesendet"));
    assert!(imap_update::same_folder(&account, "Sent", "Sent"));
    assert!(imap_update::same_folder(&account, "Gesendet", "Sent"));
}

#[test]
fn rule_moves_from_local_drafts_keep_the_other_local_folder() {
    let account = storage::account::Account(true);
    assert!(!imap_update::same_folder(&account, "Drafts", "Entwürfe"));
    assert!(imap_update::same_folder(&account, "Drafts", "Drafts"));
    assert!(imap_update::same_folder(&account, "Entwürfe", "Drafts"));
}
