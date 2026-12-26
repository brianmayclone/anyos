// SPDX-License-Identifier: MIT
//! Record the screen of the foreground desktop. The user is asked once for
//! each recording and sees an indicator while it runs. The question shows the
//! name of the thread that asks, and only this thread can read.
use crate::raw::{syscall1, syscall4, SYS_SCREEN_RECORD};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Picture {
    /// The user has not answered yet.
    Waiting,
    /// The buffer holds the screen without padding between rows.
    Ready { width: u32, height: u32 },
    /// The buffer is too small for a screen of this size.
    TooSmall { width: u32, height: u32 },
}

/// Ask the user. False if nobody can answer or another program records.
pub fn request() -> bool {
    syscall1(SYS_SCREEN_RECORD, 0) == 0
}

/// The current picture as 0xAARRGGBB, or None once the recording was refused
/// or ended. An unused recording ends after a few seconds.
pub fn read(out: &mut [u32]) -> Option<Picture> {
    let mut info = [0u32; 3];
    let size = (out.len() * 4).min(u32::MAX as usize) as u64;
    let status = syscall4(SYS_SCREEN_RECORD, 1, out.as_mut_ptr() as u64, size, info.as_mut_ptr() as u64);
    let [width, height, _] = info;
    match status {
        0 => Some(Picture::Waiting),
        1 => Some(Picture::Ready { width, height }),
        2 => Some(Picture::TooSmall { width, height }),
        _ => None,
    }
}

pub fn stop() {
    syscall1(SYS_SCREEN_RECORD, 2);
}
