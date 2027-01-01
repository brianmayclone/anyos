//! One tone or noise that begins, sounds and dies away.

use alloc::boxed::Box;

use super::throat::Throat;
use super::RATE;
use crate::math::{floor, hash};

/// White noise.
pub struct Noise(pub u32);
impl Noise {
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

/// Chance, 0 to 1.
pub struct Dice(pub u32);
impl Dice {
    pub fn next(&mut self) -> f32 {
        self.0 = hash(self.0);
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
    /// 0 to `n` - 1.
    pub fn of(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n - 1)
    }
}

/// Lets only slow changes through.
#[derive(Clone, Copy, Default)]
pub struct Low(f32);
impl Low {
    pub fn pass(&mut self, v: f32, k: f32) -> f32 {
        self.0 += (v - self.0) * k;
        self.0
    }
}

/// A wave of one turn, for 0 to 1. Close enough to a sine for the ear.
pub fn sine(p: f32) -> f32 {
    let x = p * 2.0 - 1.0;
    let y = -4.0 * x * (1.0 - x.abs());
    y * (0.775 + 0.225 * y.abs())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wave {
    Sine,
    /// Struck metal and music boxes.
    Bell,
    /// Harmonium and horns.
    Reed,
    /// A plucked string.
    Pluck,
    /// Noise around a pitch.
    Hiss,
    /// A flute with some breath in it.
    Flute,
    /// Bowed strings.
    Bow,
    /// Horns that open while they sound.
    Brass,
    /// Struck wood.
    Wood,
    /// Glass, rubbed or touched.
    Glass,
    /// A drum: the pitch falls at once.
    Drum,
    /// Somebody talks or laughs, see `throat`.
    Talk,
}

#[derive(Clone)]
pub struct Voice {
    wave: Wave,
    pitch: f32,
    loud: f32,
    /// Seconds: how long it is, when it begins, how long it swells.
    long: f32,
    wait: f32,
    swell: f32,
    slide: f32,
    side: f32,
    age: f32,
    phase: [f32; 3],
    low: [Low; 2],
    throat: Option<Box<Throat>>,
}

/// Seconds in which a held tone ends, and turns of a trembling hand a second.
const RELEASE: f32 = 0.12;
const TREMBLE: f32 = 5.3;

/// Long tones hold until just before their end.
fn held(long: f32, age: f32) -> f32 {
    ((long - age) / RELEASE.min(long * 0.4)).clamp(0.0, 1.0)
}

impl Voice {
    pub fn new(wave: Wave, pitch: f32, loud: f32, long: f32, wait: f32) -> Voice {
        Voice { wave, pitch, loud, long, wait, swell: 0.002, slide: 0.0, side: 0.0, age: 0.0, phase: [0.0; 3], low: [Low::default(); 2], throat: None }
    }
    /// Everything somebody says in one go.
    pub fn speech(throat: Throat, loud: f32, wait: f32) -> Voice {
        let (long, side) = (throat.long(), throat.side());
        Voice { throat: Some(Box::new(throat)), ..Voice::new(Wave::Talk, 0.0, loud, long, wait).side(side) }
    }
    pub fn swell(mut self, seconds: f32) -> Voice {
        self.swell = seconds;
        self
    }
    /// Changes the pitch by this part of it in a second.
    pub fn slide(mut self, by: f32) -> Voice {
        self.slide = by;
        self
    }
    /// -1 left, 1 right.
    pub fn side(mut self, side: f32) -> Voice {
        self.side = side;
        self
    }
    /// The same, but not so loud.
    pub fn quiet(mut self, by: f32) -> Voice {
        self.loud *= by;
        self
    }
    pub fn over(&self) -> bool {
        self.age > self.long
    }

    pub fn next(&mut self, noise: &mut Noise) -> [f32; 2] {
        const DT: f32 = 1.0 / RATE;
        if self.wait > 0.0 {
            self.wait -= DT;
            return [0.0; 2];
        }
        if self.age > self.long {
            return [0.0; 2];
        }
        self.age += DT;
        let left = 1.0 - (self.age / self.long).min(1.0);
        let up = (self.age / self.swell).min(1.0);
        let pitch = self.pitch * (1.0 + self.slide * self.age).max(0.1);
        let turn = |p: &mut f32, f: f32| {
            *p += f * DT;
            *p -= floor(*p);
            *p
        };
        let v = match self.wave {
            Wave::Sine => sine(turn(&mut self.phase[0], pitch)) * left * left,
            Wave::Bell => {
                // A second wave bends the first, less and less.
                let m = sine(turn(&mut self.phase[1], pitch * 3.53)) * 0.22 * left * left * left;
                let p = turn(&mut self.phase[0], pitch) + m + 1.0;
                sine(p - floor(p)) * left * left * left
            }
            Wave::Reed => {
                let p = turn(&mut self.phase[0], pitch);
                let q = turn(&mut self.phase[1], pitch * 1.004);
                let k = (pitch * 5.0 / RATE).min(0.6);
                // Long tones hold until they end.
                self.low[0].pass(p + q - 1.0, k) * (left * 6.0).min(1.0)
            }
            Wave::Pluck => {
                let p = turn(&mut self.phase[0], pitch);
                self.low[0].pass(p * 2.0 - 1.0, (0.04 + 0.35 * left * left * left) * (pitch / 200.0).min(1.6)) * left * left
            }
            Wave::Hiss => {
                let k = (pitch * 6.0 / RATE).min(0.9);
                let v = self.low[0].pass(noise.next(), k);
                // Deep noise loses much of its force in the filter.
                (v - self.low[1].pass(v, k * 0.12)) * left * left * (0.55 / (k + 0.02)).min(5.0)
            }
            Wave::Flute => {
                let shake = 1.0 + 0.006 * sine(turn(&mut self.phase[1], TREMBLE)) * (self.age * 2.0).min(1.0);
                let p = turn(&mut self.phase[0], pitch * shake);
                let q = turn(&mut self.phase[2], pitch * shake * 2.0);
                let air = self.low[0].pass(noise.next(), 0.4) * 0.05;
                (sine(p) + sine(q) * 0.16 + air) * held(self.long, self.age)
            }
            Wave::Bow => {
                let shake = 1.0 + 0.005 * sine(turn(&mut self.phase[1], TREMBLE)) * (self.age * 1.5).min(1.0);
                let p = turn(&mut self.phase[0], pitch * shake);
                let q = turn(&mut self.phase[2], pitch * 1.003);
                let k = (pitch * 7.0 / RATE).min(0.55);
                let v = self.low[0].pass(p + q - 1.0, k);
                self.low[1].pass(v, 0.5) * held(self.long, self.age)
            }
            Wave::Brass => {
                let p = turn(&mut self.phase[0], pitch);
                let q = turn(&mut self.phase[1], pitch * 1.002);
                let open = (self.age * 9.0).min(1.0) * (0.4 + 0.6 * left);
                self.low[0].pass(p + q - 1.0, (pitch * (2.0 + 9.0 * open) / RATE).min(0.7)) * held(self.long, self.age)
            }
            Wave::Wood => {
                let short = left * left * left;
                let p = sine(turn(&mut self.phase[0], pitch));
                (p + sine(turn(&mut self.phase[1], pitch * 3.93)) * 0.35 * short * short) * short
            }
            Wave::Glass => {
                let p = sine(turn(&mut self.phase[0], pitch));
                let q = sine(turn(&mut self.phase[1], pitch * 2.76)) * 0.18 * left;
                (p + q) * left * left
            }
            Wave::Drum => {
                let bend = 1.0 + 1.6 / (1.0 + self.age * 60.0);
                sine(turn(&mut self.phase[0], pitch * bend)) * left * left * left
            }
            Wave::Talk => self.throat.as_mut().map_or(0.0, |t| t.next(noise)) * (left * self.long * 30.0).min(1.0),
        } * up * self.loud;
        [v * (1.0 - self.side.max(0.0)), v * (1.0 + self.side.min(0.0))]
    }
}
