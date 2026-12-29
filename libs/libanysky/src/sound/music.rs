//! A slow waltz for music box, harmonium and strings. Chords follow each other
//! by simple habits, the melody walks over their tones and comes back to what
//! it said before. Between two pieces it is quiet for a while.

use alloc::vec::Vec;

use super::voice::{Noise, Voice, Wave};
use crate::math::hash;

/// Steps of the scale in half tones: D minor with a bright sixth.
const SCALE: [i32; 7] = [0, 2, 3, 5, 7, 9, 10];
/// Which chord likes to follow which.
const NEXT: [[usize; 4]; 7] = [[3, 5, 6, 2], [4, 6, 4, 0], [5, 3, 6, 5], [0, 4, 6, 1], [0, 5, 2, 0], [3, 2, 6, 1], [0, 2, 5, 0]];
const EIGHTH: f32 = 0.36;
/// Eighths in a bar and bars in a piece.
const BAR: u32 = 6;
const BARS: u32 = 32;

pub struct Music {
    random: u32,
    voices: Vec<Voice>,
    wait: f32,
    beat: u32,
    chord: usize,
    chords: [usize; 8],
    /// What the melody plays in two bars, as steps above the chord.
    motif: [Option<i32>; 12],
    key: f32,
}

impl Default for Music {
    fn default() -> Self {
        Music { random: 77, voices: Vec::new(), wait: 2.0, beat: 0, chord: 0, chords: [0; 8], motif: [None; 12], key: 146.83 }
    }
}

fn pitch(key: f32, step: i32) -> f32 {
    const HALF: f32 = 1.059_463_1;
    let half = SCALE[step.rem_euclid(7) as usize] + 12 * step.div_euclid(7);
    let mut f = key;
    for _ in 0..half.abs() {
        f = if half > 0 { f * HALF } else { f / HALF };
    }
    f
}

impl Music {
    pub fn seed(&mut self, seed: u32) {
        self.random ^= hash(seed ^ 0x3A17);
    }
    fn dice(&mut self, n: u32) -> u32 {
        self.random = hash(self.random);
        (self.random >> 7) % n
    }

    /// Another piece.
    fn compose(&mut self) {
        self.key = [130.81, 146.83, 164.81, 110.0][self.dice(4) as usize];
        self.chords[0] = 0;
        for i in 1..8 {
            self.chords[i] = NEXT[self.chords[i - 1]][self.dice(4) as usize];
        }
        self.chords[7] = [4, 6][self.dice(2) as usize];
        self.think();
    }
    fn think(&mut self) {
        let mut at = [0, 2, 4][self.dice(3) as usize];
        for i in 0..12 {
            let plays = i % 6 == 0 || self.dice(100) < if i % 2 == 0 { 62 } else { 30 };
            at = (at + [-2, -1, -1, 1, 1, 2, 3][self.dice(7) as usize]).clamp(-2, 8);
            // Heavy beats rest on tones of the chord.
            let tone = if i % 6 == 0 { at / 2 * 2 } else { at };
            self.motif[i as usize] = plays.then_some(tone);
        }
    }

    pub fn step(&mut self, dt: f32, signal: bool, space: bool) {
        self.voices.retain(|v| !v.over());
        self.wait -= dt;
        if self.wait > 0.0 {
            return;
        }
        // Above the weather everything takes its time.
        self.wait += if space { EIGHTH * 1.5 } else { EIGHTH };
        if self.beat == 0 {
            self.compose();
        }
        let (bar, at) = (self.beat / BAR, self.beat % BAR);
        self.beat += 1;
        if self.beat > BARS * BAR {
            self.beat = 0;
            self.wait += 14.0 + self.dice(20) as f32;
            return;
        }
        if at == 0 {
            self.chord = self.chords[(bar % 8) as usize];
            if bar % 8 == 4 && bar < 24 && self.dice(2) == 0 {
                self.think();
            }
        }
        let chord = self.chord as i32;
        let part = bar / 8;
        let last = bar + 1 == BARS;
        let mut add = |v: Voice| {
            if self.voices.len() < 32 {
                self.voices.push(v);
            }
        };
        let long = EIGHTH * BAR as f32;
        if at == 0 {
            // The harmonium breathes with the bars.
            let loud = if part == 0 && bar < 4 { 0.030 } else { 0.042 };
            for (i, n) in [0, 2, 4].into_iter().enumerate() {
                add(Voice::new(Wave::Reed, pitch(self.key, chord + n), loud, long * 1.12, 0.0).swell(0.5).side(i as f32 * 0.5 - 0.5));
            }
            if part > 0 && !space {
                add(Voice::new(Wave::Pluck, pitch(self.key / 2.0, chord), 0.20, 1.5, 0.0));
            }
        }
        if part > 0 && !space && !last && (at == 2 || at == 4) {
            for n in [2, 4] {
                add(Voice::new(Wave::Pluck, pitch(self.key, chord + n), 0.055, 0.5, 0.0).side(-0.4));
            }
        }
        if signal && !last {
            // The signals run along as quick, thin tones.
            for (i, n) in [[0, 4], [7, 9], [4, 11], [2, 7], [9, 4], [11, 14]][at as usize].into_iter().enumerate() {
                add(Voice::new(Wave::Sine, pitch(self.key * 2.0, chord + n), 0.030, 0.22, i as f32 * EIGHTH / 2.0).side(0.6 - 1.2 * i as f32));
            }
        }
        // The music box speaks, answers and leaves the third part to the others.
        let sings = matches!(part, 0 | 1 | 3) && bar >= 2;
        if let Some(n) = self.motif[((bar % 2) * BAR + at) as usize].filter(|_| sings && !(space && at % 2 == 1)) {
            let step = if last { 0 } else { chord + n };
            if !last || at == 0 {
                add(Voice::new(Wave::Bell, pitch(self.key * 2.0, step), 0.13, 1.9, 0.0).side(0.3));
                if part == 3 {
                    add(Voice::new(Wave::Bell, pitch(self.key * 2.0, step + 2), 0.05, 1.5, 0.02).side(-0.3));
                }
            }
        }
    }

    pub fn sample(&mut self, noise: &mut Noise) -> [f32; 2] {
        let mut out = [0.0; 2];
        for v in &mut self.voices {
            let s = v.next(noise);
            out = [out[0] + s[0], out[1] + s[1]];
        }
        out.map(|v| v * 1.6)
    }
}
