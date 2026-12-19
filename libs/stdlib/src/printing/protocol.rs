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
            _ => return None,
        })
    }
}
