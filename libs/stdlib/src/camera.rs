// SPDX-License-Identifier: MIT
//! Foreground desktop camera access. Declare `camera` in Info.conf.
//! A one-time grant is bound to the requester thread and desktop session.
//! The monitor must publish its active camera indicator before streaming.
use crate::audio::Asker;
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
    request_for(Asker::Myself)
}

pub fn request_for(asker: Asker) -> Result<(), Error> {
    let (text, length) = asker.words();
    (syscall3(SYS_CAMERA, 0, text, length) == 0)
        .then_some(())
        .ok_or(Error::Unavailable)
}

/// The mode that `request` would offer, without asking the user or opening the
/// camera. `frame_capacity` is 0, as it is agreed on when the camera opens.
pub fn available() -> Option<Mode> {
    let mut b = [0u8; 16];
    (syscall3(SYS_CAMERA, 4, b.as_mut_ptr() as u64, 16) == 16).then(|| parse(&b))?
}

/// Poll until the grant is visible and the negotiated mode is ready.
pub fn mode() -> Result<Option<Mode>, Error> {
    let mut b = [0u8; 16];
    match syscall3(SYS_CAMERA, 1, b.as_mut_ptr() as u64, 16) {
        0 => Ok(None),
        16 => parse(&b)
            .filter(|m| (4..=8 * 1024 * 1024).contains(&m.frame_capacity))
            .map(Some)
            .ok_or(Error::InvalidMode),
        _ => Err(Error::Unavailable),
    }
}

fn parse(b: &[u8; 16]) -> Option<Mode> {
    let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let mode = Mode {
        format: match b[0] {
            1 => Format::Mjpeg,
            2 => Format::Yuy2,
            _ => return None,
        },
        width: word(4) as u16,
        height: (word(4) >> 16) as u16,
        interval_100ns: word(8),
        frame_capacity: word(12) as usize,
    };
    (mode.width != 0 && mode.height != 0 && mode.interval_100ns != 0).then_some(mode)
}

/// Return only complete frames. None means pending approval or that no new
/// frame is complete yet. No partial data is copied.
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
