// SPDX-License-Identifier: MIT
//! Buffered protocol lines. Text commands and raw message data share the
//! socket cursor, including any bytes already read past a line boundary.

use super::{ConnError, TcpStream};
use alloc::{string::String, vec::Vec};

impl TcpStream {
    pub fn recv_line(&mut self) -> Result<String, ConnError> {
        self.recv_line_with_end().map(|(line, _)| line)
    }

    /// The second result is true only when the line feed was consumed.
    pub(crate) fn recv_line_with_end(&mut self) -> Result<(String, bool), ConnError> {
        let mut line = Vec::with_capacity(512);
        let complete = match self.read_line_into(&mut line, 65537) {
            Ok(complete) => complete,
            Err(ConnError::Closed) if !line.is_empty() => {
                return Ok((String::from_utf8(line).unwrap_or_default(), false));
            }
            Err(error) => return Err(error),
        };
        if complete {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        let text = String::from_utf8(line).unwrap_or_else(|err| {
            err.into_bytes().into_iter().map(char::from).collect()
        });
        Ok((text, complete))
    }

    /// Append through LF without character conversion or changing line endings.
    pub(crate) fn recv_raw_line(&mut self, data: &mut Vec<u8>) -> Result<(), ConnError> {
        self.read_line_into(data, usize::MAX).map(|_| ())
    }

    fn read_line_into(&mut self, data: &mut Vec<u8>, mut left: usize) -> Result<bool, ConnError> {
        while left > 0 {
            if self.read_pos == self.read_len {
                self.refill()?;
                if self.read_len == 0 {
                    return Err(ConnError::Closed);
                }
            }
            let take = left.min(self.read_len - self.read_pos);
            let bytes = &self.read_buf[self.read_pos..self.read_pos + take];
            let end = bytes.iter().position(|&b| b == b'\n');
            let n = end.map_or(take, |i| i + 1);
            data.extend_from_slice(&bytes[..n]);
            self.read_pos += n;
            if end.is_some() {
                return Ok(true);
            }
            left -= n;
        }
        Ok(false)
    }
}
