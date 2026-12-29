// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! POP3 client implementation (RFC 1939).

use super::tcp_stream::{ConnError, TcpStream};
use alloc::string::String;
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum Pop3Error {
    Connection(ConnError),
    AuthFailed(String),
    ServerError(String),
    NotConnected,
}

impl core::fmt::Display for Pop3Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Pop3Error::Connection(e) => write!(f, "{}", e),
            Pop3Error::AuthFailed(m) => write!(f, "login rejected: {}", m),
            Pop3Error::ServerError(m) => write!(f, "server error: {}", m),
            Pop3Error::NotConnected => f.write_str("not connected"),
        }
    }
}

impl From<ConnError> for Pop3Error {
    fn from(e: ConnError) -> Self {
        Pop3Error::Connection(e)
    }
}

/// POP3 message listing entry.
pub struct Pop3Message {
    pub num: u32,
    pub size: u32,
    pub uidl: String,
}

// ---------------------------------------------------------------------------
// POP3 Client
// ---------------------------------------------------------------------------

pub struct Pop3Client {
    stream: Option<TcpStream>,
}

pub(crate) fn valid_id(number: u32, uidl: &str) -> bool {
    number != 0 && (1..=70).contains(&uidl.len()) && uidl.bytes().all(|b| b.is_ascii_graphic())
}

fn decimal(field: &str) -> Option<u32> {
    if !field.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

impl Pop3Client {
    pub fn new() -> Self {
        Self { stream: None }
    }

    /// Connect to a POP3 server.
    pub fn connect(&mut self, host: &str, port: u16, use_tls: bool) -> Result<String, Pop3Error> {
        self.stream = None;
        self.stream = Some(TcpStream::connect(host, port, use_tls)?);
        let greeting = self.read_status()?;
        if !greeting.starts_with("+OK") {
            self.stream = None;
            return Err(Pop3Error::ServerError(greeting));
        }
        Ok(greeting)
    }

    /// STLS (STARTTLS upgrade).
    pub fn starttls(&mut self) -> Result<(), Pop3Error> {
        if let Err(error) = self.upgrade()? {
            let ConnError::Trusted { host, port } = error else { return Err(error.into()) };
            self.connect(&host, port, false)?;
            self.upgrade()??;
        }
        Ok(())
    }

    fn upgrade(&mut self) -> Result<Result<(), ConnError>, Pop3Error> {
        let resp = self.send_command("STLS")?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }
        Ok(self.stream_mut()?.upgrade_to_tls())
    }

    /// Login with USER/PASS commands.
    pub fn login(&mut self, user: &str, pass: &str) -> Result<(), Pop3Error> {
        let cmd = alloc::format!("USER {}", user);
        let resp = self.send_command(&cmd)?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::AuthFailed(resp));
        }

        let cmd = alloc::format!("PASS {}", pass);
        let resp = self.send_command(&cmd)?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::AuthFailed(resp));
        }

        Ok(())
    }

    /// STAT - Get mailbox statistics.
    /// Returns (message_count, total_size).
    pub fn stat(&mut self) -> Result<(u32, u32), Pop3Error> {
        let resp = self.send_command("STAT")?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }

        let mut fields = resp.split_ascii_whitespace().skip(1);
        let count = fields.next().and_then(decimal);
        let size = fields.next().and_then(decimal);
        count.zip(size).ok_or_else(|| Pop3Error::ServerError(String::from("Invalid STAT response")))
    }

    /// LIST - Get message sizes.
    pub fn list(&mut self) -> Result<Vec<Pop3Message>, Pop3Error> {
        self.listing("LIST", |num, fields| {
            let size = decimal(fields.split_ascii_whitespace().next()?)?;
            Some(Pop3Message { num, size, uidl: String::new() })
        })
    }

    /// UIDL - Get unique IDs for all messages.
    pub fn uidl(&mut self) -> Result<Vec<(u32, String)>, Pop3Error> {
        self.listing("UIDL", |num, id| valid_id(num, id).then(|| (num, String::from(id))))
    }

    fn listing<T>(
        &mut self, command: &str, parse: impl Fn(u32, &str) -> Option<T>,
    ) -> Result<Vec<T>, Pop3Error> {
        let resp = self.send_command(command)?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }

        // Session numbers must be unambiguous. Identical message copies may
        // share a UIDL, so check numbers independently of the payload.
        let mut seen = alloc::collections::BTreeSet::new();
        let mut rows = Vec::new();
        loop {
            let line = self.read_line()?;
            if line == "." {
                return Ok(rows);
            }
            let row = line.split_once(' ').and_then(|(number, fields)| {
                let num = decimal(number)?;
                if num == 0 || !seen.insert(num) {
                    return None;
                }
                parse(num, fields)
            });
            let Some(row) = row else {
                // There may still be unread data before the terminating dot.
                self.stream = None;
                return Err(Pop3Error::ServerError(alloc::format!("Invalid {command} listing")));
            };
            rows.push(row);
        }
    }

    /// TOP - Get message headers (and optionally first N lines of body).
    pub fn top(&mut self, msg_num: u32, lines: u32) -> Result<Vec<u8>, Pop3Error> {
        let cmd = alloc::format!("TOP {} {}", msg_num, lines);
        let resp = self.send_command(&cmd)?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }

        self.read_multiline_response()
    }

    /// RETR - Retrieve a full message.
    pub fn retr(&mut self, msg_num: u32) -> Result<Vec<u8>, Pop3Error> {
        let cmd = alloc::format!("RETR {}", msg_num);
        let resp = self.send_command(&cmd)?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }

        self.read_multiline_response()
    }

    /// DELE - Mark a message for deletion.
    pub fn dele(&mut self, msg_num: u32) -> Result<(), Pop3Error> {
        let cmd = alloc::format!("DELE {}", msg_num);
        let resp = self.send_command(&cmd)?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }
        Ok(())
    }

    /// RSET - Unmark all messages marked for deletion.
    pub fn rset(&mut self) -> Result<(), Pop3Error> {
        let resp = self.send_command("RSET")?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }
        Ok(())
    }

    /// NOOP - Keep-alive.
    pub fn noop(&mut self) -> Result<(), Pop3Error> {
        let resp = self.send_command("NOOP")?;
        if !resp.starts_with("+OK") {
            return Err(Pop3Error::ServerError(resp));
        }
        Ok(())
    }

    /// QUIT - Disconnect (commits deletions).
    pub fn quit(&mut self) {
        if self.stream.is_some() {
            let _ = self.send_command("QUIT");
            if let Some(mut s) = self.stream.take() {
                s.close();
            }
        }
    }

    /// Check if connected.
    pub fn is_connected(&self) -> bool {
        self.stream.is_some()
    }

    // --- Internal helpers ---

    fn stream_mut(&mut self) -> Result<&mut TcpStream, Pop3Error> {
        self.stream.as_mut().ok_or(Pop3Error::NotConnected)
    }

    fn send_command(&mut self, cmd: &str) -> Result<String, Pop3Error> {
        if let Err(error) = self.stream_mut()?.send_line(cmd) {
            self.stream = None;
            return Err(error.into());
        }
        self.read_status()
    }

    fn read_status(&mut self) -> Result<String, Pop3Error> {
        let line = self.read_line()?;
        match line.split(' ').next() {
            Some("+OK" | "-ERR") => Ok(line),
            _ => {
                self.stream = None;
                Err(Pop3Error::ServerError(line))
            }
        }
    }

    /// A prefix at EOF or the text limit cannot end a response. Discard
    /// the stream so a later command cannot consume a leftover list row.
    fn read_line(&mut self) -> Result<String, Pop3Error> {
        let error = match self.stream_mut()?.recv_line_with_end() {
            Ok((line, true)) => return Ok(line),
            Ok((_, false)) => ConnError::RecvFailed,
            Err(error) => error,
        };
        self.stream = None;
        Err(error.into())
    }

    /// Read dot-stuffed RETR and TOP data without passing MIME bytes through text.
    fn read_multiline_response(&mut self) -> Result<Vec<u8>, Pop3Error> {
        let mut data = Vec::new();
        loop {
            let start = data.len();
            if let Err(error) = self.stream_mut()?.recv_raw_line(&mut data) {
                // A later command must never consume the remainder of this response.
                self.stream = None;
                return Err(error.into());
            }
            let line = &data[start..];
            if line == b".\r\n" || line == b".\n" {
                data.truncate(start);
                return Ok(data);
            }
            if line.starts_with(b"..") {
                data.remove(start);
            }
        }
    }
}
