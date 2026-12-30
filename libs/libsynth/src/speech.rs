//! A voice that is played from finished samples. Everything else gets quieter
//! while somebody speaks, and comes back slowly.

use alloc::collections::VecDeque;

/// What is left of all other sounds meanwhile.
const OTHERS: f32 = 0.38;
/// Way per sample towards that, about a seventh of a second.
const DUCK: f32 = 0.00015;
/// Way per sample for a voice that is cut off, a few thousandths of a second.
const CUT: f32 = 0.004;
/// The same for one that fades away, a good half of a second.
const FADE: f32 = 0.000035;

pub struct Speech {
    /// One channel at 48 kHz that was not heard yet.
    waiting: VecDeque<i16>,
    /// 0 to 1.
    pub volume: f32,
    /// It waits in the middle of a word, and nothing else changes.
    pub held: bool,
    /// More samples will follow, so a short gap is not the end.
    pub more: bool,
    /// A longer text goes on after a pause, all others stay quieter meanwhile.
    pub reads: bool,
    /// Samples of this voice that were heard.
    heard: usize,
    ends: bool,
    cut: f32,
    clear: f32,
    others: f32,
}

impl Speech {
    pub(crate) const fn new() -> Self {
        Self { waiting: VecDeque::new(), volume: 1.0, held: false, more: false, reads: false, heard: 0, ends: false, cut: CUT, clear: 1.0, others: 1.0 }
    }

    /// Begin with nothing left of what was said before.
    pub fn begin(&mut self) {
        self.waiting.clear();
        (self.more, self.ends, self.clear, self.heard) = (true, false, 1.0, 0);
    }

    pub fn add(&mut self, samples: impl Iterator<Item = i16>) {
        if !self.ends {
            self.waiting.extend(samples);
        }
    }

    /// Samples that wait.
    pub fn left(&self) -> usize {
        self.waiting.len()
    }

    /// Fall silent at once, but without a crack.
    pub fn hush(&mut self) {
        (self.more, self.ends, self.held, self.cut) = (false, true, false, CUT);
    }

    /// Fall silent like somebody who walks away.
    pub fn fade(&mut self) {
        self.hush();
        self.cut = FADE;
    }

    /// Milliseconds of this voice that were heard.
    pub fn told(&self) -> u32 {
        (self.heard / 48) as u32
    }

    pub fn speaks(&self) -> bool {
        self.more || !self.waiting.is_empty()
    }

    pub(crate) fn silent(&self) -> bool {
        (self.held || !self.speaks() && !self.reads) && self.others > 0.999
    }

    /// The next sample of the voice, and the share of all others.
    pub(crate) fn step(&mut self) -> (f32, f32) {
        let quiet = (self.reads || self.speaks() && !self.ends) && !self.held && self.volume > 0.0;
        self.others += (if quiet { OTHERS } else { 1.0 } - self.others) * DUCK;
        if self.held {
            return (0.0, self.others);
        }
        if self.ends {
            self.clear -= self.cut;
            if self.clear <= 0.0 {
                self.waiting.clear();
            }
        }
        let next = self.waiting.pop_front();
        self.heard += next.is_some() as usize;
        let said = next.unwrap_or(0) as f32;
        (said * self.volume * self.clear.max(0.0), self.others)
    }
}
