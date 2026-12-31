//! Two stereo queues for a sample-accurate transition between recordings.
use super::RATE;
use alloc::collections::VecDeque;

const FADE: u32 = RATE * 8;

#[derive(Default)]
struct Channel {
    frames: VecDeque<[i16; 2]>,
    gain: u32,
    playing: bool,
}

#[derive(Default)]
pub struct Music {
    channels: [Channel; 2],
    /// In addition to master volume and the automatic reduction for speech.
    pub volume: f32,
}

impl Music {
    /// Start an eight-second fade to one recording, or to silence.
    pub fn select(&mut self, slot: Option<usize>) {
        for (i, c) in self.channels.iter_mut().enumerate() {
            c.playing = Some(i) == slot;
            if c.playing {
                c.frames.clear();
                c.gain = 0;
            }
        }
    }

    pub fn active(&self, slot: usize) -> bool {
        let c = &self.channels[slot];
        c.playing || c.gain > 0
    }

    pub fn left(&self, slot: usize) -> usize {
        self.channels[slot].frames.len()
    }

    pub fn add(&mut self, slot: usize, stereo: &[i16]) {
        self.channels[slot]
            .frames
            .extend(stereo.chunks_exact(2).map(|p| [p[0], p[1]]));
    }

    pub fn stop(&mut self) {
        for c in &mut self.channels {
            c.frames.clear();
            c.gain = 0;
            c.playing = false;
        }
    }

    pub(super) fn silent(&self) -> bool {
        !self.active(0) && !self.active(1)
    }

    pub(super) fn mix(&mut self, out: &mut [[f32; 2]]) {
        for c in &mut self.channels {
            if !c.playing && c.gain == 0 {
                continue;
            }
            for frame in out.iter_mut() {
                if c.playing {
                    c.gain = (c.gain + 1).min(FADE);
                } else {
                    c.gain -= 1;
                    if c.gain == 0 {
                        c.frames.clear();
                        break;
                    }
                }
                if let Some([l, r]) = c.frames.pop_front() {
                    let t = c.gain as f32 / FADE as f32;
                    let level = self.volume * (t * t * (3.0 - 2.0 * t)) / 32768.0;
                    frame[0] += l as f32 * level;
                    frame[1] += r as f32 * level;
                }
            }
        }
    }
}
