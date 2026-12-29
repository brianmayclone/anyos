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
    impl std::fmt::Display for ConnError {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }

    pub struct TcpStream(std::io::Cursor<Vec<u8>>);
    impl TcpStream {
        pub fn connect(response: &str, _: u16, _: bool) -> Result<Self, ConnError> {
            let data = format!("* OK ready\r\nA0001 OK capabilities\r\n{response}");
            Ok(Self(std::io::Cursor::new(data.into_bytes())))
        }
        pub fn send_line(&self, cmd: &str) -> Result<(), ConnError> {
            assert!(
                cmd == "A0001 CAPABILITY"
                    || (cmd.starts_with("A0002 UID FETCH 42 ") && cmd.contains("BODY.PEEK[]"))
            );
            Ok(())
        }
        pub fn recv_line(&mut self) -> Result<String, ConnError> {
            use std::io::BufRead;
            let mut line = String::new();
            if self.0.read_line(&mut line).unwrap() == 0 {
                return Err(ConnError::Eof);
            }
            Ok(line.trim_end_matches(['\r', '\n']).into())
        }
        pub fn recv_exact(&mut self, n: usize) -> Result<Vec<u8>, ConnError> {
            use std::io::Read;
            let mut data = vec![0; n];
            // As in the socket adapter, EOF can return a short successful read.
            let count = self.0.read(&mut data).unwrap();
            data.truncate(count);
            Ok(data)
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
