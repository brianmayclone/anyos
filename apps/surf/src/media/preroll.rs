// SPDX-License-Identifier: MIT
//! Interleave both decoders without advancing the presentation clock.
//! A batch is one video clock tick (up to four frames) or eight PCM packets.

pub(super) enum Track {
    Audio,
    Video,
}

/// Each track retains its first presentable data across calls. Neither may
/// present before this function reports that both tracks are ready.
pub(super) fn step(
    mut now: impl FnMut() -> u32,
    mut batch: impl FnMut(Track) -> Result<bool, ()>,
) -> Result<bool, ()> {
    let start = now();
    let mut audio = false;
    let mut video = false;
    // Keep a hard cap even when timer resolution is coarse. Give each
    // pending track a turn before testing the wall-time budget.
    for _ in 0..8 {
        if !audio {
            audio = batch(Track::Audio)?;
        }
        if !video {
            video = batch(Track::Video)?;
        }
        if audio && video {
            return Ok(true);
        }
        if now().wrapping_sub(start) >= 3 {
            break;
        }
    }
    Ok(false)
}
