// SPDX-License-Identifier: MIT
//! Plays the sound of a video next to its picture. Independent of the decoder
//! and of the device, so tests/media/sound.rs runs it on the host.
use alloc::{vec, vec::Vec};

/// Interleaved 48 kHz stereo, as `AudioDecoder` delivers it.
pub trait PcmSource {
    /// Frame count and time of the first frame in ms, `None` at the end.
    fn next_pcm(&mut self, pcm: &mut [i16]) -> Result<Option<(usize, u64)>, ()>;
    fn seek_ms(&mut self, time: u64) -> bool;
}

const FRAMES: usize = 4096;
/// Sound that is later than this is left out, so that it catches up.
const LATE_MS: u64 = 120;

pub struct SoundTrack<S> {
    source: S,
    pcm: Vec<i16>,
    /// 0 to 1
    pub gain: f32,
    // The decoded packet, its time and the part that is already written
    start: u64,
    consumed: usize,
    available: usize,
    // Time at which the last written frame ends
    written: Option<u64>,
    floor: u64,
    ended: bool,
}

impl<S: PcmSource> SoundTrack<S> {
    pub fn new(source: S) -> Self {
        Self {
            source,
            pcm: vec![0; FRAMES * 2],
            gain: 1.,
            start: 0,
            consumed: 0,
            available: 0,
            written: None,
            floor: 0,
            ended: false,
        }
    }

    /// Go on at this time. The caller has emptied the device before.
    pub fn seek(&mut self, ms: u64) -> bool {
        self.consumed = 0;
        self.available = 0;
        self.written = None;
        self.floor = ms;
        self.ended = false;
        self.source.seek_ms(ms)
    }

    /// The decoder may land on an earlier packet. Its sound is left out.
    fn next_packet(&mut self) -> Result<(), ()> {
        let Some((frames, start)) = self.source.next_pcm(&mut self.pcm)? else {
            self.ended = true;
            return Ok(());
        };
        if self.gain != 1. {
            for sample in &mut self.pcm[..frames * 2] {
                *sample = (*sample as f32 * self.gain) as i16;
            }
        }
        let skip = self.floor.saturating_sub(start).saturating_mul(48);
        self.start = start;
        self.available = frames;
        self.consumed = skip.min(frames as u64) as usize;
        Ok(())
    }

    /// More of a growing file has arrived. Go on after its former end.
    pub fn resume(&mut self) {
        self.ended = false;
    }

    /// Decode up to the first frame that will be heard, without writing it.
    /// False if that needs another call. The end counts as ready.
    pub fn ready(&mut self) -> Result<bool, ()> {
        for _ in 0..8 {
            if self.ended || self.consumed < self.available {
                return Ok(true);
            }
            self.next_packet()?;
        }
        Ok(self.ended || self.consumed < self.available)
    }

    /// Write what belongs before `until`, with the picture at `now`. `write`
    /// gets samples and returns how many frames the device took.
    pub fn pump(&mut self, now: u64, until: u64, mut write: impl FnMut(&[i16]) -> usize) -> Result<(), ()> {
        // Bounded, a seek can need many packets.
        for _ in 0..16 {
            if self.consumed == self.available {
                if !self.ended {
                    self.next_packet()?;
                }
                if self.ended {
                    break;
                }
                continue;
            }
            let start = self.start + self.consumed as u64 / 48;
            if start > until {
                break;
            }
            if start + LATE_MS < now {
                self.consumed = self.available;
                continue;
            }
            let rest = self.available - self.consumed;
            let taken = write(&self.pcm[self.consumed * 2..self.available * 2]);
            if taken > rest {
                return Err(());
            }
            self.consumed += taken;
            if taken > 0 {
                self.written = Some(self.start + self.consumed as u64 / 48);
            }
            if taken < rest {
                break;
            }
        }
        Ok(())
    }

    /// Time of the sound that is heard now, while the device still has
    /// `queued` frames. `None` while nothing plays.
    pub fn heard(&self, queued: usize) -> Option<u64> {
        self.written.filter(|_| queued > 0).map(|end| end.saturating_sub(queued as u64 / 48))
    }
}
