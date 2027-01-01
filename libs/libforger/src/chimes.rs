//! Crystals ring when somebody brushes past, each with a note of its own.
//! Whoever plays enough different ones is answered by the whole cave.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::math::*;

/// How close one has to come, and how far to go until it rings again.
const TOUCH: f32 = 1.25;
const LEAVE: f32 = 1.9;
/// Notes of two octaves that sound well in any order, in half tones.
const NOTES: [i32; 10] = [0, 2, 4, 7, 9, 12, 14, 16, 19, 21];
/// So many different ones within so many seconds are a song.
const SONG: usize = 5;
const REMEMBERS: f32 = 14.0;
/// Who answers, how fast, and how long the cave is silent afterwards.
pub const ANSWERS: i32 = 11;
const MOST: usize = 26;
const PACE: f32 = 0.13;
const RESTS: f32 = 40.0;

pub type Cell = [i32; 3];

#[derive(Default)]
pub struct Chimes {
    /// Touched, and not left since.
    held: Vec<Cell>,
    played: BTreeMap<usize, f32>,
    /// Those that will ring: in how many seconds, and which.
    answer: Vec<(f32, Cell)>,
    rest: f32,
}

pub fn note([x, _, z]: Cell) -> usize {
    crate::land::dice(0xC4_13E5, x, z, 5) as usize % NOTES.len()
}

/// Factor on the pitch. A half tone is the twelfth root of two.
pub fn pitch(note: usize) -> f32 {
    (0..NOTES[note]).fold(1.0, |p, _| p * 1.059_463_1)
}

pub fn middle(c: Cell) -> V3 {
    c.map(|v| v as f32 + 0.5)
}

impl Chimes {
    /// Crystals next to somebody at `body`, and those that ring now.
    pub fn step(&mut self, near: &[Cell], body: V3, dt: f32) -> Vec<Cell> {
        self.rest = (self.rest - dt).max(0.0);
        self.played.values_mut().for_each(|age| *age += dt);
        self.played.retain(|_, age| *age < REMEMBERS);
        self.held.retain(|c| length(sub(middle(*c), body)) < LEAVE);
        let mut out = Vec::new();
        for c in near.iter().filter(|c| length(sub(middle(**c), body)) < TOUCH) {
            // All of one shoot ring as one.
            if !self.held.iter().any(|h| h[0] == c[0] && h[2] == c[2]) {
                out.push(*c);
                self.played.insert(note(*c), 0.0);
            }
            if !self.held.contains(c) {
                self.held.push(*c);
            }
        }
        self.answer.iter_mut().for_each(|a| a.0 -= dt);
        out.extend(self.answer.iter().filter(|a| a.0 <= 0.0).map(|a| a.1));
        self.answer.retain(|a| a.0 > 0.0);
        out
    }

    /// Whether the cave answers at the moment.
    pub fn answers(&self) -> bool {
        !self.answer.is_empty()
    }

    pub fn sung(&self) -> bool {
        self.rest <= 0.0 && self.played.len() >= SONG
    }

    /// All around ring one after the other, from the lowest to the highest.
    pub fn reply(&mut self, mut all: Vec<Cell>) {
        all.sort_by_key(|c| (note(*c), c[0], c[2], c[1]));
        all.dedup_by_key(|c| (c[0], c[2]));
        let skip = all.len().div_ceil(MOST).max(1);
        self.answer = all.into_iter().step_by(skip).enumerate().map(|(i, c)| (0.9 + i as f32 * PACE, c)).collect();
        self.played.clear();
        self.rest = RESTS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_is_answered_once() {
        let mut row: Vec<Cell> = Vec::new();
        for x in 0..200 {
            if !row.iter().any(|c| note(*c) == note([x * 5, 0, 0])) {
                row.push([x * 5, 0, 0]);
            }
        }
        assert_eq!(row.len(), NOTES.len());
        let mut c = Chimes::default();
        for (i, at) in row.iter().take(SONG).enumerate() {
            assert!(!c.sung());
            assert_eq!(c.step(&[*at], middle(*at), 0.1), [*at]);
            // Standing there does not ring again.
            assert!(c.step(&[*at], middle(*at), 0.1).is_empty());
            assert_eq!(c.sung(), i + 1 == SONG);
        }
        // More of the same shoots, they do not ring twice.
        let more = row.iter().flat_map(|c| [*c, [c[0], 1, 0], [c[0], 2, 0]]);
        let beside = row.iter().map(|c| [c[0], 1, 7]).filter(|c| note(*c) == note([c[0], 0, 0]));
        let twins = beside.clone().count();
        c.reply(more.chain(beside).collect());
        assert!(!c.sung() && c.answers());
        let far = [0.5, 90.0, 0.5];
        let heard: Vec<Cell> = (0..100).flat_map(|_| c.step(&[], far, 0.05)).collect();
        assert!(!c.answers());
        assert_eq!(heard.len(), row.len() + twins);
        assert!(heard.windows(2).all(|w| note(w[0]) <= note(w[1]) && (w[0][0], w[0][2]) != (w[1][0], w[1][2])));
        assert!((pitch(5) - 2.0).abs() < 0.001 && pitch(0) == 1.0);
    }

    #[test]
    fn a_slow_player_is_not_answered() {
        let mut c = Chimes::default();
        for x in 0..60 {
            let at = [x * 5, 0, 0];
            c.step(&[at], middle(at), REMEMBERS * 0.4);
            assert!(!c.sung());
        }
    }
}
