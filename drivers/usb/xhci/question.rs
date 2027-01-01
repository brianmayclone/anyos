// SPDX-License-Identifier: MIT
//! One question to a device over its control endpoint, and how it ended.
//!
//! The controller reports the end of the last part, or an error in any part.
//! If the device sent less than asked for, it reports this before the end
//! (xHCI 4.11.2.2).

const SUCCESS: u8 = 1;
const SHORT: u8 = 13;

pub(super) struct Question {
    /// Entries of the ring: setup, data if there is any, status
    parts: [u64; 3],
    count: usize,
    bytes: usize,
    end: Option<Result<usize, u8>>,
    cleared: bool,
}

impl Question {
    pub(super) fn new(parts: &[u64], bytes: usize) -> Self {
        let mut own = [0; 3];
        own[..parts.len()].copy_from_slice(parts);
        Self { parts: own, count: parts.len(), bytes, end: None, cleared: false }
    }

    /// `rest` are the bytes that were not transferred.
    pub(super) fn complete(&mut self, entry: u64, code: u8, rest: usize) {
        let Some(part) = self.parts[..self.count].iter().position(|p| *p == entry) else {
            return;
        };
        if self.end.is_some() {
            return;
        }
        let last = part + 1 == self.count;
        match code {
            SHORT if part == 1 && !last => self.bytes = self.bytes.saturating_sub(rest),
            SUCCESS | SHORT => {}
            _ => self.end = Some(Err(code)),
        }
        if last && self.end.is_none() {
            self.end = Some(Ok(self.bytes));
        }
    }

    /// The code of an error for whoever comes first, to clear the endpoint once
    pub(super) fn clear(&mut self) -> Option<u8> {
        let code = self.end?.err()?;
        (!core::mem::replace(&mut self.cleared, true)).then_some(code)
    }

    /// The bytes of the answer, or the completion code of the error
    pub(super) fn end(&self) -> Option<Result<usize, u8>> {
        self.end
    }
}
