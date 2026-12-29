// SPDX-License-Identifier: MIT
//! Feed synthetic server responses through the production IMAP reader.
#![allow(dead_code)]

#[path = "../../src/protocol/imap.rs"]
mod imap;

pub(crate) mod mail {
    pub use crate::{message, mime};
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
        pub fn send_line(&self, cmd: &str) -> Result<(), ConnError> {
            assert!(
                cmd == "A0001 CAPABILITY"
                    || (cmd.starts_with("A0002 UID FETCH ") && cmd.contains("BODY.PEEK["))
            );
            Ok(())
        }
        pub fn recv_line(&mut self) -> Result<String, ConnError> {
            let end = self
                .0
                .iter()
                .position(|&b| b == b'\n')
                .ok_or(ConnError::Eof)?;
            let line = String::from_utf8(self.0.drain(..=end).collect()).unwrap();
            Ok(line.trim_end_matches(['\r', '\n']).into())
        }
        pub fn recv_exact(&mut self, n: usize) -> Result<Vec<u8>, ConnError> {
            // As in the socket adapter, EOF can return a short successful read.
            Ok(self.0.drain(..n.min(self.0.len())).collect())
        }
        pub fn close(&mut self) {}
        pub fn send_all(&self, _: &[u8]) -> Result<(), ConnError> {
            unreachable!()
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
