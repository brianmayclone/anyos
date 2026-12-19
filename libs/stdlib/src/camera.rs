// SPDX-License-Identifier: MIT
//! Foreground desktop camera access. Declare `camera` in Info.conf.
//! A one-time grant is bound to the requester thread and desktop session.
//! The monitor must publish its active camera indicator before streaming.
use crate::raw::{syscall1, syscall3, SYS_CAMERA};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Mjpeg,
    Yuy2,
}

#[derive(Clone, Copy, Debug)]
pub struct Mode {
    pub format: Format,
    pub width: u16,
    pub height: u16,
    pub interval_100ns: u32,
    pub frame_capacity: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Unavailable,
    InvalidMode,
    BufferTooSmall,
}

/// Request the first compatible xHCI bulk camera. This only posts a
/// prompt. It never accepts a grant on behalf of the desktop user.
pub fn request() -> Result<(), Error> {
    (syscall1(SYS_CAMERA, 0) == 0)
        .then_some(())
        .ok_or(Error::Unavailable)
}

/// Poll until the grant is visible and the negotiated mode is ready.
pub fn mode() -> Result<Option<Mode>, Error> {
    let mut b = [0u8; 16];
    match syscall3(SYS_CAMERA, 1, b.as_mut_ptr() as u64, 16) {
        0 => Ok(None),
        16 => {
            let format = match b[0] {
                1 => Format::Mjpeg,
                2 => Format::Yuy2,
                _ => return Err(Error::InvalidMode),
            };
            let width = u16::from_le_bytes([b[4], b[5]]);
            let height = u16::from_le_bytes([b[6], b[7]]);
            let interval_100ns = u32::from_le_bytes(b[8..12].try_into().unwrap());
            let frame_capacity = u32::from_le_bytes(b[12..].try_into().unwrap()) as usize;
            if width == 0
                || height == 0
                || interval_100ns == 0
                || !(4..=8 * 1024 * 1024).contains(&frame_capacity)
            {
                return Err(Error::InvalidMode);
            }
            Ok(Some(Mode {
                format,
                width,
                height,
                interval_100ns,
                frame_capacity,
            }))
        }
        _ => Err(Error::Unavailable),
    }
}

/// Consume one USB payload and return only complete frames. None means
/// pending approval or an incomplete frame. No partial data is copied.
pub fn read<'a>(mode: &Mode, buffer: &'a mut [u8]) -> Result<Option<&'a [u8]>, Error> {
    if buffer.len() < mode.frame_capacity {
        return Err(Error::BufferTooSmall);
    }
    let n = syscall3(
        SYS_CAMERA,
        2,
        buffer.as_mut_ptr() as u64,
        buffer.len().min(8 * 1024 * 1024) as u64,
    );
    if n == 0 {
        return Ok(None);
    }
    buffer.get(..n as usize).map(Some).ok_or(Error::Unavailable)
}

/// End the calling thread's camera session, or cancel its pending request.
pub fn stop() {
    syscall1(SYS_CAMERA, 3);
}
