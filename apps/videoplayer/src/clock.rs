// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Two reusable decode slots. The decoder returns frames in presentation
//! order, including delayed B-frames when the input packets are exhausted.

use core::task::Poll;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Update {
    Wait,
    Present,
    End,
}

pub fn frame_ms(index: u32, fps_milli: u32) -> u64 {
    let rate = fps_milli.max(1) as u64;
    (index as u64 * 1_000_000 + rate / 2) / rate
}

pub struct Playback {
    pub playing: bool,
    pub ended: bool,
    pub position: u64,
    pub duration: u64,
    pub displayed: u64,
    pub dropped: u64,
    pub front: usize,
    pub pts: Option<u64>,
    last_tick: u32,
    period: u64,
    origin: Option<u64>,
    pending: Option<u64>,
    priming: bool,
    eof: bool,
    last_present: u64,
}

impl Playback {
    pub fn new(fps_milli: u32, duration: u64) -> Self {
        Self {
            playing: true,
            ended: false,
            position: 0,
            duration,
            displayed: 0,
            dropped: 0,
            front: 0,
            pts: None,
            last_tick: 0,
            period: if fps_milli == 0 {
                40
            } else {
                frame_ms(1, fps_milli).max(1)
            },
            origin: None,
            pending: None,
            priming: true,
            eof: false,
            last_present: 0,
        }
    }

    fn advance(&mut self, now: u32) {
        if self.playing && !self.priming {
            self.position = self
                .position
                .saturating_add(now.wrapping_sub(self.last_tick) as u64);
        }
        self.last_tick = now;
    }

    pub fn set_playing(&mut self, now: u32, playing: bool) {
        self.advance(now);
        self.playing = playing;
    }

    pub fn seek_target(&self, ms: u64) -> u64 {
        if self.duration == 0 {
            ms
        } else {
            ms.min(self.duration - 1)
        }
    }

    /// The caller has moved the decoder back to a suitable keyframe.
    /// Keep the timeline frozen until the requested picture has been found.
    pub fn seek(&mut self, ms: u64) {
        self.position = self.seek_target(ms);
        self.pts = None;
        self.pending = None;
        self.priming = true;
        self.eof = false;
        self.ended = false;
    }

    /// Where the time of the file starts on this clock
    pub fn origin(&self) -> u64 {
        self.origin.unwrap_or(0)
    }

    /// Let the picture follow the sound that is heard now. The clock of the
    /// sound device runs a little differently, and an interrupted sound cannot
    /// be hurried. Small steps, so that no picture visibly jumps.
    pub fn follow(&mut self, heard: u64) {
        if !self.playing || self.priming || self.ended {
            return;
        }
        let ahead = self.position as i64 - heard as i64;
        if ahead.abs() >= 12 {
            self.position = self.position.saturating_add_signed((-ahead / 8).clamp(-8, 8));
        }
    }

    pub fn visible(&self) -> bool {
        !self.priming && self.pts.is_some()
    }

    /// Compatibility entry for decoders that complete every request immediately.
    #[allow(dead_code)]
    pub fn tick(
        &mut self,
        now: u32,
        mut next: impl FnMut(usize) -> Result<Option<u64>, ()>,
    ) -> Result<Update, ()> {
        self.tick_poll(now, |slot| next(slot).map(Poll::Ready))
    }

    /// Decode into the back slot. Retain future frames and yield on Pending
    /// so the UI can handle input before trying the same slot again.
    pub fn tick_poll(
        &mut self,
        now: u32,
        mut next: impl FnMut(usize) -> Result<Poll<Option<u64>>, ()>,
    ) -> Result<Update, ()> {
        self.advance(now);
        if self.ended || (!self.playing && !self.priming) {
            return Ok(Update::Wait);
        }
        let mut changed = false;
        for _ in 0..4 {
            if self.eof {
                break;
            }
            if self.pending.is_none() {
                let raw = match next(1 - self.front)? {
                    Poll::Ready(Some(raw)) => raw,
                    Poll::Ready(None) => {
                        self.eof = true;
                        break;
                    }
                    // During seek, the most recent slot may still be preroll.
                    Poll::Pending if self.priming => return Ok(Update::Wait),
                    // A catch-up frame already selected this tick is presentable.
                    Poll::Pending => break,
                };
                // Some containers, especially MPEG program streams, begin
                // with a non-zero timestamp. Keep the offset across seeks.
                let origin = *self
                    .origin
                    .get_or_insert(if self.position == 0 { raw } else { 0 });
                self.pending = Some(raw.saturating_sub(origin));
            }
            let pts = self.pending.unwrap();
            if pts > self.position && self.pts.is_some() {
                break;
            }
            if changed {
                self.dropped += 1;
            }
            self.pending = None;
            self.pts = Some(pts);
            self.front = 1 - self.front;
            changed = true;
            // After a single late UI callback (e.g. resizing the video),
            // allow one short catch-up interval instead of discarding a frame
            // just as its successor becomes due. Never slow the media clock,
            // extend preroll, or accumulate this allowance across slow ticks.
            let gap = self.position.saturating_sub(self.last_present);
            let grace = if gap >= self.period + self.period / 2 {
                (self.period / 2).min(12)
            } else {
                0
            };
            if pts >= self.position
                || (!self.priming && self.position - pts < self.period + grace)
            {
                break;
            }
        }

        if self.priming {
            let pts = self.pts.ok_or(())?;
            if !self.eof && pts < self.position && self.pending.is_none() {
                // Preroll reached the work limit. Do not flash intermediate
                // keyframes while seeking, including when paused.
                return Ok(Update::Wait);
            }
            self.position = self.position.max(pts);
            self.priming = false;
            changed = true;
        }
        if changed {
            self.last_present = self.position;
            self.displayed += 1;
            return Ok(Update::Present);
        }
        if self.eof {
            let pts = self.pts.ok_or(())?;
            // Even after the clock has fallen behind, give the final picture
            // a full display interval. Loop only on a later callback.
            let hold = self.last_present.saturating_add(self.period);
            let end = if self.duration > pts {
                self.duration
            } else {
                pts.saturating_add(self.period)
            };
            if self.position >= end.max(hold) {
                self.position = end;
                self.ended = true;
                self.playing = false;
                return Ok(Update::End);
            }
        }
        Ok(Update::Wait)
    }
}

/// Largest centered viewport preserving the source aspect ratio.
pub fn fit(sw: usize, sh: usize, w: usize, h: usize) -> (usize, usize) {
    if sw == 0 || sh == 0 || w == 0 || h == 0 {
        return (0, 0);
    }
    if w * sh <= h * sw {
        (w, (w * sh / sw).max(1))
    } else {
        ((h * sw / sh).max(1), h)
    }
}

/// Compute a pixel-center mapping once per canvas size, outside the hot loop.
pub fn columns(source: usize, out: &mut [usize]) {
    let width = out.len();
    for (x, sx) in out.iter_mut().enumerate() {
        *sx = (2 * x + 1) * source / (2 * width);
    }
}

pub fn scale(src: &[u32], sw: usize, dst: &mut [u32], w: usize, cols: &[usize], rh: usize) {
    let sh = src.len() / sw;
    let x = (w - cols.len()) / 2;
    let y = (dst.len() / w - rh) / 2;
    let mut previous = None;
    for row in 0..rh {
        let sy = (2 * row + 1) * sh / (2 * rh);
        let start = (y + row) * w + x;
        // Upscaling often repeats an entire scanline. Reuse its contiguous
        // pixels instead of sampling every source column again.
        if previous == Some(sy) && cols.len() != sw {
            dst.copy_within(start - w..start - w + cols.len(), start);
            continue;
        }
        previous = Some(sy);
        let input = &src[sy * sw..][..sw];
        let output = &mut dst[start..][..cols.len()];
        if cols.len() == sw {
            output.copy_from_slice(input);
        } else {
            for (p, &sx) in output.iter_mut().zip(cols) {
                *p = input[sx];
            }
        }
    }
}
