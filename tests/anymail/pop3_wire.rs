// SPDX-License-Identifier: MIT
//! Exercise fragmented and buffered responses through the production POP3 reader.
#![allow(dead_code)]

use alloc::vec::Vec;

#[path = "../../apps/anymail/src/protocol/pop3.rs"]
mod pop3;

#[path = "../../apps/anymail/src/protocol/tcp_stream"]
mod tcp_stream {
    mod lines;
    use alloc::{string::String, vec::Vec};

    #[derive(Debug)]
    pub enum ConnError {
        Trusted { host: String, port: u16 },
        Closed,
        RecvFailed,
    }

    impl core::fmt::Display for ConnError {
        fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
            write!(f, "{self:?}")
        }
    }

    pub struct TcpStream {
        read_buf: Vec<u8>,
        read_pos: usize,
        read_len: usize,
        input: alloc::vec::IntoIter<u8>,
        commands: &'static [&'static str],
    }

    impl TcpStream {
        pub fn connect(host: &str, _: u16, _: bool) -> Result<Self, ConnError> {
            let mut wire = b"+OK ready\r\n".to_vec();
            let mut commands: &'static [&str] = &["RETR 9"];
            match host {
                _ if host.starts_with("greeting:") => {
                    wire = host["greeting:".len()..].as_bytes().to_vec();
                    commands = &[];
                }
                _ if host.starts_with("UIDL:") || host.starts_with("LIST:") => {
                    commands = if host.starts_with("UIDL:") { &["UIDL", "NOOP"] } else { &["LIST", "NOOP"] };
                    wire.extend_from_slice(host[5..].as_bytes());
                }
                "message" => {
                    wire.extend_from_slice(b"+OK\r\nSubject: Test\r\n\r\n\xff\x80\0\r\n");
                    wire.extend_from_slice(&alloc::vec![b'x'; 65537]);
                    // A fragment boundary must not turn this dot into a terminator.
                    wire.extend_from_slice(b".\r\n..\r\n...abc\r\n.\r\n+OK next\r\n");
                    commands = &["RETR 9", "NOOP"];
                }
                "status" => wire.extend_from_slice(b"+OK partial"),
                "reject" => {
                    wire.extend_from_slice(b"-ERR missing\r\n+OK\r\nSubject: Top\r\n\r\n..a\r\n\xfe\r\n.\r\n");
                    commands = &["RETR 9", "TOP 9 2"];
                }
                suffix => {
                    wire.extend_from_slice(b"+OK\r\npartial\r\n");
                    wire.extend_from_slice(suffix.as_bytes());
                }
            }
            // Supply the entire nonempty listing and the following NOOP reply
            // in one read. Empty and interrupted listings split every CRLF.
            let buffered = host == "reject" || host.contains(":+OK ready") || host.contains(":-ERR");
            Ok(Self {
                read_buf: alloc::vec![0; if buffered { 128 } else { 1 }],
                read_pos: 0,
                read_len: 0,
                input: wire.into_iter(),
                commands,
            })
        }

        fn refill(&mut self) -> Result<(), ConnError> {
            self.read_pos = 0;
            self.read_len = 0;
            for byte in &mut self.read_buf {
                let Some(next) = self.input.next() else { break };
                *byte = next;
                self.read_len += 1;
            }
            Ok(())
        }

        pub(super) fn check_text() {
            let mut stream = Self::connect("reject", 0, false).unwrap();
            stream.input = alloc::vec![b'a'; 65537].into_iter();
            let (line, done) = stream.recv_line_with_end().unwrap();
            assert!(!done && line.len() == 65537);
            stream.input = b"end\r\n\xe4\npartial".to_vec().into_iter();
            assert_eq!(stream.recv_line_with_end().unwrap(), ("end".into(), true));
            assert_eq!(stream.recv_line().unwrap(), "ä");
            assert_eq!(stream.recv_line_with_end().unwrap(), ("partial".into(), false));
        }

        pub fn send_line(&mut self, command: &str) -> Result<(), ConnError> {
            let (expected, rest) = self.commands.split_first().expect("unexpected POP3 command");
            assert_eq!(command, *expected);
            self.commands = rest;
            Ok(())
        }

        pub fn upgrade_to_tls(&mut self) -> Result<(), ConnError> {
            unreachable!()
        }

        pub fn close(&mut self) {}
    }
}

fn client(host: &str) -> pop3::Pop3Client {
    let mut client = pop3::Pop3Client::new();
    client.connect(host, 0, false).unwrap();
    client
}

pub fn sample() -> (Vec<u8>, Vec<u8>) {
    let mut client = client("message");
    let actual = client.retr(9).unwrap();
    client.noop().unwrap();
    let mut expected = b"Subject: Test\r\n\r\n\xff\x80\0\r\n".to_vec();
    expected.extend_from_slice(&alloc::vec![b'x'; 65537]);
    expected.extend_from_slice(b".\r\n.\r\n..abc\r\n");
    (actual, expected)
}

pub fn check() {
    tcp_stream::TcpStream::check_text();
    for suffix in ["", "tail", ".", ".\r", "status"] {
        let mut client = client(suffix);
        assert!(client.retr(9).is_err());
        assert!(!client.is_connected());
        assert!(client.dele(9).is_err());
        client.quit();
    }
    let mut client = client("reject");
    assert!(matches!(client.retr(9), Err(pop3::Pop3Error::ServerError(_))));
    assert!(client.is_connected());
    assert_eq!(client.top(9, 2).unwrap(), b"Subject: Top\r\n\r\n.a\r\n\xfe\r\n");
}

#[test]
fn pop3_reads_complete_wire_bytes() {
    let (actual, expected) = sample();
    assert_eq!(actual.len(), expected.len());
    assert!(actual == expected);
    check();
}

fn check_greeting() {
    let mut client = client("message");
    let long = alloc::format!("+OK {}\r\n", "a".repeat(65537));
    for text in ["+OK", "+OK ready\r", &long, "-ERR unavailable\r\n", "+OKAY\r\n"] {
        assert!(client.connect(&alloc::format!("greeting:{text}"), 0, false).is_err());
        assert!(!client.is_connected());
    }
}

fn check_list(command: &str) {
    let read = |client: &mut pop3::Pop3Client| {
        if command == "UIDL" {
            client.uidl().map(|rows| rows.len())
        } else {
            client.list().map(|rows| rows.len())
        }
    };
    let long = alloc::format!("2 {}\r\n.\r\n", "x".repeat(65537));
    for tail in [".", ".\r", "", "2 4", &long] {
        let mut client = client(&alloc::format!("{command}:+OK\r\n1 42\r\n{tail}"));
        assert!(read(&mut client).is_err());
        assert!(!client.is_connected());
        assert!(client.dele(1).is_err());
        client.quit();
    }
    for (response, count) in [
        ("+OK\r\n.\r\n", Some(0)),
        ("+OK ready\r\n1 42\r\n2 10\r\n.\r\n", Some(2)),
        ("-ERR unavailable\r\n", None),
    ] {
        let mut client = client(&alloc::format!("{command}:{response}+OK\r\n"));
        assert_eq!(read(&mut client).ok(), count);
        client.noop().unwrap();
    }
}

pub fn check_lists() {
    check_greeting();
    check_list("UIDL");
    check_list("LIST");
}

#[test]
fn greeting_requires_a_complete_status() { check_greeting(); }
#[test]
fn uidl_requires_a_complete_list() { check_list("UIDL"); }
#[test]
fn list_requires_a_complete_list() { check_list("LIST"); }
