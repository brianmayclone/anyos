//! A voice that is played from finished samples. Everything else gets quieter
//! while somebody speaks, and comes back slowly.

use alloc::collections::VecDeque;

/// What is left of all other sounds meanwhile.
const OTHERS: f32 = 0.38;
/// Way per sample towards that, about a seventh of a second.
const DUCK: f32 = 0.00015;
/// Way per sample for a voice that is cut off, a few thousandths of a second.
const CUT: f32 = 0.004;

pub struct Speech {
    /// One channel at 48 kHz that was not heard yet.
    waiting: VecDeque<i16>,
    /// 0 to 1.
    pub volume: f32,
    /// It waits in the middle of a word, and nothing else changes.
    pub held: bool,
    /// More samples will follow, so a short gap is not the end.
    pub more: bool,
    ends: bool,
    clear: f32,
    others: f32,
}

impl Speech {
    pub(crate) const fn new() -> Self {
        Self { waiting: VecDeque::new(), volume: 1.0, held: false, more: false, ends: false, clear: 1.0, others: 1.0 }
    }

    /// Begin with nothing left of what was said before.
    pub fn begin(&mut self) {
        self.waiting.clear();
        (self.more, self.ends, self.clear) = (true, false, 1.0);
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
        (self.more, self.ends, self.held) = (false, true, false);
    }

    pub fn speaks(&self) -> bool {
        self.more || !self.waiting.is_empty()
    }

    pub(crate) fn silent(&self) -> bool {
        (self.held || !self.speaks()) && self.others > 0.999
    }

    /// The next sample of the voice, and the share of all others.
    pub(crate) fn step(&mut self) -> (f32, f32) {
        let quiet = self.speaks() && !self.ends && !self.held && self.volume > 0.0;
        self.others += (if quiet { OTHERS } else { 1.0 } - self.others) * DUCK;
        if self.held {
            return (0.0, self.others);
        }
        if self.ends {
            self.clear -= CUT;
            if self.clear <= 0.0 {
                self.waiting.clear();
            }
        }
        let said = self.waiting.pop_front().unwrap_or(0) as f32;
        (said * self.volume * self.clear.max(0.0), self.others)
    }
}
