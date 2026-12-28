// SPDX-License-Identifier: MIT
//! Recording of the whole screen, with the same consent as microphone and
//! camera. Nothing of the picture leaves the kernel before the user has
//! allowed it and the desktop shows the indicator.
use super::control;
use crate::syscall::handlers::{display::capture_screen, helpers::is_user_range_writable};

pub(super) const ASK: u32 = 26;
pub(super) const CHECK: u32 = 27;
pub(super) const END: u32 = 28;

/// SYS_SCREEN_RECORD: 0 asks, 1 reads a picture, 2 ends the recording.
/// Reading returns 0 while the user has not answered, 1 with a picture, 2 if
/// the buffer is too small and u32::MAX when it was refused or ended.
pub(crate) fn sys_screen_record(op: u32, buf: u64, size: u32, info: u64) -> u32 {
    match op {
        0 => control(ASK, buf, size),
        1 => match control(CHECK, 0, 0) {
            1 => read(buf, size, info),
            status => status,
        },
        2 => control(END, 0, 0),
        _ => u32::MAX,
    }
}

fn read(buf: u64, size: u32, info: u64) -> u32 {
    let bytes = match capture_screen(buf, size, info) {
        Ok(bytes) => bytes,
        Err(2) => return 2,
        Err(_) => return u32::MAX,
    };
    if control(CHECK, 0, 0) == 1 {
        return 1;
    }
    // The consent ended during the copy, perhaps with the session. Another
    // thread of the program could have seen a part of this one picture.
    if is_user_range_writable(buf, bytes) {
        // SAFETY: checked above, and any byte is valid there.
        unsafe { core::ptr::write_bytes(buf as *mut u8, 0, bytes as usize) };
    }
    u32::MAX
}
