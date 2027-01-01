//! A throat: cords that swing, a mouth that moves from sound to sound, breath
//! and teeth. `people` decides what is said with it, and nobody understands it.

use alloc::vec::Vec;

use super::voice::{Low, Noise};
use super::RATE;
use crate::math::{floor, PI};

const DT: f32 = 1.0 / RATE;
/// Samples between two moves of the mouth: a millisecond.
const MOVE: u32 = 24;

/// What the throat is on its way to, and for how long.
#[derive(Clone, Copy, Default)]
pub struct Sound {
    pub long: f32,
    /// The three pitches that ring in the mouth of a man.
    pub mouth: [f32; 3],
    /// How much there is of the cords, of breath and of hissing teeth.
    pub voice: f32,
    pub breath: f32,
    pub teeth: f32,
    /// Where the teeth hiss.
    pub bright: f32,
    /// The pitch as a part of the usual one.
    pub pitch: f32,
}

/// Whose throat it is.
#[derive(Clone, Copy)]
pub struct Person {
    pub pitch: f32,
    /// 1 for a man. Smaller heads ring higher.
    pub size: f32,
    /// Soft to sharp, 0 to 1.
    pub edge: f32,
    /// -1 left, 1 right.
    pub side: f32,
    /// 1 at the table, 0 at the other end of the room.
    pub near: f32,
}

/// Rings at one pitch and leaves deep tones as they are.
#[derive(Clone, Copy, Default)]
struct Ring {
    a: f32,
    b: f32,
    c: f32,
    last: [f32; 2],
}
impl Ring {
    fn tune(&mut self, pitch: f32, wide: f32) {
        // `math::cos` is too coarse for deep pitches, so by half the angle.
        let x = PI * pitch.min(RATE * 0.45) * DT;
        let (q, y) = (x * x, PI * wide * DT);
        let half = x * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0)));
        let fade = 1.0 / (1.0 + y + y * y / 2.0);
        self.c = -fade * fade;
        self.b = 2.0 * fade * (1.0 - 2.0 * half * half);
        self.a = 1.0 - self.b - self.c;
    }
    fn pass(&mut self, v: f32) -> f32 {
        let o = self.a * v + self.b * self.last[0] + self.c * self.last[1];
        // Too quiet to be heard, but slow to reckon with.
        self.last = [if o.abs() < 1e-12 { 0.0 } else { o }, self.last[0]];
        o
    }
}

#[derive(Clone)]
pub struct Throat {
    who: Person,
    sounds: Vec<Sound>,
    at: usize,
    /// Seconds until the next sound.
    left: f32,
    tick: u32,
    now: Sound,
    /// Where the cords are in their swing, and how this one differs.
    turn: f32,
    uneven: [f32; 2],
    drift: Low,
    step: f32,
    rings: [Ring; 4],
    teeth: Ring,
    soft: [Low; 3],
}

impl Throat {
    pub fn new(who: Person, sounds: Vec<Sound>) -> Throat {
        let now = Sound { voice: 0.0, breath: 0.0, teeth: 0.0, ..sounds.first().copied().unwrap_or_default() };
        let left = now.long;
        Throat { who, sounds, at: 0, left, tick: 0, now, turn: 0.0, uneven: [1.0; 2], drift: Low::default(), step: 0.0, rings: Default::default(), teeth: Ring::default(), soft: Default::default() }
    }
    /// Seconds until everything is said and the mouth is still.
    pub fn long(&self) -> f32 {
        self.sounds.iter().map(|s| s.long).sum::<f32>() + 0.08
    }
    pub fn side(&self) -> f32 {
        self.who.side
    }

    /// The mouth follows what it is to say, and never jumps.
    fn follow(&mut self, noise: &mut Noise) {
        self.left -= MOVE as f32 * DT;
        while self.left <= 0.0 && self.at < self.sounds.len() {
            self.at += 1;
            self.left += self.sounds.get(self.at).map_or(1.0, |s| s.long);
        }
        let to = self.sounds.get(self.at).copied().unwrap_or(Sound { voice: 0.0, breath: 0.0, teeth: 0.0, ..self.now });
        let now = &mut self.now;
        for (n, t) in now.mouth.iter_mut().zip(to.mouth) {
            *n += (t - *n) * 0.045;
        }
        now.voice += (to.voice - now.voice) * 0.10;
        now.breath += (to.breath - now.breath) * 0.08;
        now.teeth += (to.teeth - now.teeth) * 0.15;
        now.bright = to.bright;
        now.pitch += (to.pitch - now.pitch) * 0.030;
        let drift = self.drift.pass(noise.next(), 0.01);
        self.step = self.who.pitch * now.pitch * (1.0 + 0.4 * drift) * DT;
        let up = 1.0 / self.who.size;
        for ((ring, f), wide) in self.rings.iter_mut().zip(now.mouth).zip([75.0, 100.0, 150.0]) {
            ring.tune(f * up, wide);
        }
        self.rings[3].tune(3500.0 * up, 240.0);
        self.teeth.tune(now.bright.max(400.0), 1100.0);
    }

    pub fn next(&mut self, noise: &mut Noise) -> f32 {
        if self.tick == 0 {
            self.follow(noise);
            self.tick = MOVE;
        }
        self.tick -= 1;
        let white = noise.next();
        let step = self.step * self.uneven[0];
        self.turn += step;
        if self.turn >= 1.0 {
            self.turn -= floor(self.turn);
            // No two swings are quite the same.
            self.uneven = [1.0 + 0.010 * noise.next(), 1.0 + 0.08 * noise.next()];
        }
        // The cords open slowly and clap shut; a soft voice leaves them open longer.
        let open = 0.72 - 0.18 * self.who.edge;
        let x = self.turn / open;
        let mut cords = if x < 1.0 { x * (2.0 - 3.0 * x) } else { 0.0 };
        // The clap falls between two samples, or it would jar.
        let t = (self.turn - open) / step.max(1e-6);
        if (-1.0..0.0).contains(&t) {
            cords += (t + 1.0) * (t + 1.0) * 0.5;
        } else if (0.0..1.0).contains(&t) {
            cords -= (1.0 - t) * (1.0 - t) * 0.5;
        }
        let cords = self.soft[0].pass(cords * self.uneven[1], 0.42 + 0.45 * self.who.edge);
        // Air streams in gusts while the cords swing.
        let air = (white - self.soft[1].pass(white, 0.2)) * if x < 1.0 { 1.0 } else { 0.5 };
        let mut v = cords * self.now.voice + air * (self.now.breath * 0.5 + self.now.voice * 0.035);
        for ring in &mut self.rings {
            v = ring.pass(v);
        }
        let hiss = self.teeth.pass(white - self.soft[1].pass(white, 0.2)) * self.now.teeth * 0.35;
        // Far away only the dull part arrives.
        self.soft[2].pass(v * 0.55 + hiss * 0.7, 0.14 + 0.76 * self.who.near)
    }
}
