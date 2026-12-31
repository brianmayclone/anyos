// SPDX-License-Identifier: MIT
//! Settings of the screen saver of the virtual display. They only keep what
//! programs set. The desktop decides when the real screen rests, and a window
//! that fills the screen keeps it on.
use super::{error, put16, reply};
use alloc::vec::Vec;

/// Timeout and interval in seconds, prefer blanking, allow exposures.
type Settings = (u16, u16, u8, u8);
const DEFAULT: Settings = (600, 600, 1, 1);

pub(super) struct Saver(Settings);

impl Default for Saver {
    fn default() -> Self {
        Self(DEFAULT)
    }
}

impl Saver {
    /// SetScreenSaver (107), GetScreenSaver (108) and ForceScreenSaver (115)
    pub fn request(&mut self, seq: u16, b: &[u8]) -> Option<Vec<u8>> {
        let fail = |code, value| Some(error(seq, code, b[0], value).to_vec());
        if b.len() != if b[0] == 107 { 12 } else { 4 } {
            return fail(16, 0);
        }
        match b[0] {
            107 => {
                let time = |at: usize, default| match i16::from_le_bytes([b[at], b[at + 1]]) {
                    -1 => Ok(default),
                    n => u16::try_from(n).map_err(|_| n as u32),
                };
                let choice = |n: u8, default| match n {
                    0 | 1 => Ok(n),
                    2 => Ok(default),
                    _ => Err(n as u32),
                };
                let next = || Ok((time(4, DEFAULT.0)?, time(6, DEFAULT.1)?,
                                  choice(b[8], DEFAULT.2)?, choice(b[9], DEFAULT.3)?));
                match next() {
                    Ok(settings) => self.0 = settings,
                    Err(value) => return fail(2, value),
                }
                None
            }
            108 => {
                let mut out = reply(seq, 0);
                put16(&mut out, 8, self.0.0);
                put16(&mut out, 10, self.0.1);
                out[12..14].copy_from_slice(&[self.0.2, self.0.3]);
                Some(out)
            }
            // There is nothing to start or to end.
            _ if b[1] > 1 => fail(2, b[1] as u32),
            _ => None,
        }
    }
}
