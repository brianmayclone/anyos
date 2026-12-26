// SPDX-License-Identifier: MIT
//! Recording of the whole screen, with the same consent as microphone and
//! camera. Nothing of the picture leaves the kernel before the user has
//! allowed it and the desktop shows the indicator.
use super::control;
use crate::syscall::handlers::sys_capture_screen;

pub(super) const ASK: u32 = 26;
pub(super) const CHECK: u32 = 27;
pub(super) const END: u32 = 28;

/// SYS_SCREEN_RECORD: 0 asks, 1 reads a picture, 2 ends the recording.
/// Reading returns 0 while the user has not answered, 1 with a picture, 2 if
/// the buffer is too small and u32::MAX when it was refused or ended.
pub(crate) fn sys_screen_record(op: u32, buf: u64, size: u32, info: u64) -> u32 {
    match op {
        0 => control(ASK, 0, 0),
        1 => match control(CHECK, 0, 0) {
            1 => match sys_capture_screen(buf, size, info) {
                0 => 1,
                2 => 2,
                _ => u32::MAX,
            },
            status => status,
        },
        2 => control(END, 0, 0),
        _ => u32::MAX,
    }
}
