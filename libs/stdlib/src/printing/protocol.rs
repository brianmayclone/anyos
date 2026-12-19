// SPDX-License-Identifier: MIT
//! Native spooler wire format. All integers use little endian.
pub const BEGIN: u8 = 1;
pub const APPEND: u8 = 2;
pub const COMMIT: u8 = 3;
pub const LIST: u8 = 4;
pub const CANCEL: u8 = 5;
pub const RELEASE: u8 = 6;
pub const CHUNK: usize = 32768;
pub const LIMIT: usize = 8 * 1024 * 1024;
pub const MAX_REQUEST: usize = CHUNK + 5;
pub const ERROR: u8 = 1;
pub const BUSY: u8 = 2;
pub const NO_QUEUE: u8 = 3;
pub const UNKNOWN: u8 = 4;
pub const WRONG_STATE: u8 = 5;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Receiving = 1,
    Held,
    Queued,
    Sending,
    Accepted,
    Failed,
    Sent,
}
impl State {
    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            1 => Self::Receiving,
            2 => Self::Held,
            3 => Self::Queued,
            4 => Self::Sending,
            5 => Self::Accepted,
            6 => Self::Failed,
            7 => Self::Sent,
            _ => return None,
        })
    }
}
pub const SET_PRINTER: u8 = 7;
pub const GET_PRINTER: u8 = 8;
pub const BEGIN_TEXT: u8 = 9;
pub const ADMIN_REQUIRED: u8 = 6;
pub const MISMATCH: u8 = 7;
pub const BAD_ADDRESS: u8 = 8;
pub const PERSIST_FAILED: u8 = 9;
pub const TEXT_LIMIT: usize = 256 * 1024;
