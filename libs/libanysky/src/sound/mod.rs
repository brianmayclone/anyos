//! All that is to be heard, made from numbers while the game runs: steam,
//! wheels, wind, storms, bells, voices and music. The program around the game fetches
//! finished samples with `fill`, 48000 a second for each ear.

mod deeds;
mod engine;
mod music;
mod people;
mod sheets;
mod spots;
mod throat;
mod tunes;
mod voice;

use alloc::vec;
use alloc::vec::Vec;

use crate::math::{hash, smooth};
use music::Music;
pub use spots::{Spot, SPOTS};
pub use tunes::{Tune, TUNES};
use voice::{Low, Noise, Voice, Wave};

/// Everything is made at half the rate, the rest is filled in between.
const RATE: f32 = 24_000.0;
/// Samples between two looks at levels and notes.
const STEP: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Click, Build, Lay, Remove, Refuse, Study, Coin, Storm, Horn, Rocket, Whistle, Wish, Plate,
}

/// How much there is of everything around the camera, 0 to 1.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Scene {
    pub steam: f32,
    pub wheels: f32,
    pub hum: f32,
    pub wind: f32,
    pub storm: f32,
    pub stream: f32,
    /// A train nearby and how fast it is, in fields a second.
    pub train: f32,
    pub pace: f32,
    /// The view of the signals.
    pub signal: bool,
    /// The music that belongs here.
    pub tune: Tune,
    /// Inside which building the player listens, and whether it works.
    pub spot: Option<Spot>,
    pub busy: bool,
    /// The airship ahead on a flight: how near it is and how hard it works.
    pub ship: f32,
    pub drive: f32,
}

impl Scene {
    fn list(&self) -> [f32; 7] {
        [self.steam, self.wheels, self.hum, self.wind, self.storm, self.stream, self.train]
    }
}

pub struct Sound {
    scene: Scene,
    /// The levels follow the scene softly.
    level: [f32; 7],
    /// Volume of the works and of the music, and where they are now.
    want: [f32; 2],
    loud: [f32; 2],
    noise: Noise,
    filters: [Low; 8],
    /// Beats of engine, train, wheels and hum, 0 to 1.
    beats: [f32; 5],
    slow: f32,
    random: u32,
    music: Music,
    place: spots::Place,
    engine: engine::Engine,
    effects: Vec<Voice>,
    room: Room,
    last: [f32; 2],
}

impl Default for Sound {
    fn default() -> Self {
        Sound {
            scene: Scene::default(), level: [0.0; 7], want: [0.0; 2], loud: [0.0; 2], noise: Noise(1), filters: Default::default(), beats: [0.0; 5],
            slow: 0.0, random: 5, music: Music::default(), place: spots::Place::default(), engine: engine::Engine::default(), effects: Vec::new(), room: Room::new(), last: [0.0; 2],
        }
    }
}

impl Sound {
    pub fn volume(&mut self, sound: f32, music: f32) {
        self.want = [sound, music];
    }
    pub fn place(&mut self, scene: Scene) {
        self.scene = scene;
    }
    /// Other notes from now on.
    pub fn seed(&mut self, seed: u32) {
        self.random ^= hash(seed);
        self.music.seed(seed);
    }
    /// Nothing to hear, so nobody needs to fetch it.
    pub fn silent(&self) -> bool {
        self.want == [0.0; 2] && self.loud.iter().all(|l| *l < 0.001)
    }

    pub fn play(&mut self, e: Effect) {
        use Wave::*;
        let v = Voice::new;
        // Wave, pitch, loudness, seconds until it is quiet, seconds until it begins.
        let list: &[Voice] = &match e {
            Effect::Click => vec![v(Hiss, 2600.0, 0.10, 0.02, 0.0), v(Bell, 1900.0, 0.05, 0.05, 0.0)],
            Effect::Plate => {
                // The spring tightens at the crank. The pawl slows as the plate seats.
                let mut plate = vec![
                    v(Wood, 435.0, 0.13, 0.075, 0.0).side(0.40),
                    v(Bell, 760.0, 0.05, 0.14, 0.0).slide(3.0).side(0.40),
                    v(Hiss, 1100.0, 0.10, 0.30, 0.018).swell(0.060).slide(1.8).side(0.25),
                ];
                for at in [0.065, 0.105, 0.150, 0.200, 0.26, 0.33, 0.41, 0.50, 0.60, 0.71, 0.83, 0.96, 1.10, 1.25] {
                    plate.push(v(Wood, 1320.0, 0.050, 0.030, at).side(0.30));
                    plate.push(v(Hiss, 3100.0, 0.060, 0.018, at).side(0.30));
                }
                // Meanwhile the pistons go up and down in their glass.
                for (i, at) in [0.30, 0.47, 0.63, 0.80, 0.96, 1.12].into_iter().enumerate() {
                    let side = [-0.15, 0.0, 0.15][i % 3];
                    plate.push(v(Hiss, 620.0, 0.055, 0.130, at).swell(0.045).slide(1.2).side(side));
                    plate.push(v(Sine, 300.0 + 60.0 * (i % 3) as f32, 0.040, 0.070, at + 0.06).slide(6.0).side(side));
                    plate.push(v(Bell, 2350.0 + 210.0 * (i % 3) as f32, 0.018, 0.160, at + 0.09).side(side));
                }
                // Stop against the frame, latch in place, then vent on the left.
                plate.push(v(Drum, 82.0, 0.24, 0.150, 1.500));
                plate.push(v(Hiss, 750.0, 0.18, 0.048, 1.500));
                plate.push(v(Bell, 487.0, 0.10, 0.170, 1.504));
                plate.push(v(Wood, 880.0, 0.10, 0.040, 1.527).side(-0.20));
                plate.push(v(Hiss, 3100.0, 0.12, 0.140, 1.530).swell(0.012).slide(-3.5).side(-0.45));
                plate
            }
            Effect::Lay => vec![v(Hiss, 700.0, 0.16, 0.05, 0.0), v(Sine, 170.0, 0.14, 0.07, 0.0)],
            Effect::Build => vec![
                v(Sine, 74.0, 0.40, 0.25, 0.0).slide(-0.6), v(Hiss, 420.0, 0.28, 0.12, 0.0), v(Bell, 610.0, 0.13, 0.35, 0.10), v(Bell, 655.0, 0.11, 0.35, 0.26), v(Hiss, 3200.0, 0.10, 0.45, 0.34),
            ],
            Effect::Remove => vec![v(Hiss, 500.0, 0.30, 0.30, 0.0), v(Hiss, 260.0, 0.30, 0.25, 0.12), v(Sine, 62.0, 0.30, 0.30, 0.05).slide(-0.8)],
            Effect::Refuse => vec![v(Reed, 98.0, 0.12, 0.16, 0.0), v(Reed, 92.0, 0.12, 0.22, 0.14)],
            Effect::Study => vec![v(Bell, 587.3, 0.16, 1.2, 0.0), v(Bell, 740.0, 0.16, 1.2, 0.14), v(Bell, 880.0, 0.16, 1.4, 0.28), v(Bell, 1174.7, 0.18, 2.0, 0.42)],
            Effect::Coin => vec![v(Bell, 1568.0, 0.09, 0.35, 0.0), v(Bell, 2093.0, 0.09, 0.55, 0.08)],
            Effect::Storm => vec![v(Reed, 220.0, 0.12, 1.6, 0.0).swell(0.5).slide(0.35), v(Reed, 222.0, 0.12, 1.6, 1.5).swell(0.5).slide(0.35)],
            Effect::Horn => vec![v(Reed, 87.3, 0.20, 1.5, 0.0).swell(0.12), v(Reed, 130.8, 0.14, 1.5, 0.0).swell(0.16), v(Hiss, 900.0, 0.05, 1.3, 0.0).swell(0.2)],
            Effect::Rocket => vec![v(Hiss, 160.0, 0.55, 5.0, 0.0).swell(0.8), v(Hiss, 900.0, 0.22, 4.0, 0.2).swell(0.9), v(Sine, 41.0, 0.30, 4.5, 0.0).swell(0.7)],
            Effect::Whistle => vec![v(Reed, 587.0, 0.06, 0.8, 0.0).swell(0.08), v(Reed, 740.0, 0.05, 0.8, 0.0).swell(0.08), v(Reed, 880.0, 0.05, 0.8, 0.0).swell(0.1), v(Hiss, 2400.0, 0.06, 0.8, 0.0).swell(0.1)],
            // The signal of LOTSE counts to three.
            Effect::Wish => vec![v(Sine, 880.0, 0.07, 0.09, 0.0), v(Sine, 880.0, 0.07, 0.09, 0.18), v(Sine, 1318.5, 0.07, 0.30, 0.36)],
        };
        if self.want[0] > 0.0 && self.effects.len() < 40 {
            self.effects.extend_from_slice(list);
        }
    }

    fn chance(&mut self) -> f32 {
        self.random = hash(self.random);
        (self.random >> 8) as f32 / 16_777_216.0
    }

    /// Finished samples, left and right in turn.
    pub fn fill(&mut self, out: &mut [i16]) {
        for part in out.chunks_mut(STEP * 4) {
            self.follow(part.len() as f32 / 4.0 / RATE);
            for four in part.chunks_mut(4) {
                let now = self.sample();
                // Halfway from the last one, then this one.
                let all = [(self.last[0] + now[0]) / 2.0, (self.last[1] + now[1]) / 2.0, now[0], now[1]];
                for (o, v) in four.iter_mut().zip(all) {
                    // Loud places bend instead of breaking.
                    let v = (v * 1.9).clamp(-3.0, 3.0);
                    *o = (v * (27.0 + v * v) / (27.0 + 9.0 * v * v) * 30_000.0) as i16;
                }
                self.last = now;
            }
        }
    }

    /// Levels, and whatever happens now and then.
    fn follow(&mut self, dt: f32) {
        for (l, w) in self.level.iter_mut().zip(self.scene.list()) {
            *l += (w - *l) * (dt * 2.5).min(1.0);
        }
        for (l, w) in self.loud.iter_mut().zip(self.want) {
            *l += (w - *l) * (dt * 6.0).min(1.0);
        }
        self.slow = (self.slow + dt * 0.13) % 1.0;
        let [_, wheels, _, _, storm, ..] = self.level;
        if self.chance() < wheels * dt * 2.6 {
            // Somewhere a hammer or a ratchet.
            let f = 480.0 + 900.0 * self.chance();
            let loud = 0.030 * wheels * (0.4 + self.chance());
            let side = self.chance() * 1.6 - 0.8;
            let long = 0.10 + 0.2 * self.chance();
            self.effects.push(Voice::new(Wave::Bell, f, loud, long, 0.0).side(side));
        }
        if storm > 0.4 && self.chance() < dt * 0.10 * storm {
            let side = self.chance() * 1.2 - 0.6;
            let loud = storm * (0.35 + 0.4 * self.chance());
            self.effects.push(Voice::new(Wave::Hiss, 130.0, loud, 2.6, 0.0).swell(0.03).side(side));
            self.effects.push(Voice::new(Wave::Hiss, 75.0, loud, 4.0, 0.3).swell(0.2).side(-side / 2.0));
        }
        if storm > 0.9 && self.chance() < dt * 0.05 {
            // In the noise of heavy storms somebody seems to count.
            let n = 1 + (self.chance() * 7.0) as usize;
            for i in 0..n {
                self.effects.push(Voice::new(Wave::Sine, 1046.5, 0.012, 0.07, i as f32 * 0.24).side(0.5));
            }
        }
        self.effects.truncate(64);
        self.effects.retain(|v| !v.over());
        if self.loud[0] > 0.0005 || self.want[0] > 0.0 {
            self.place.step(dt, self.scene.spot, self.scene.busy);
            self.engine.step(dt, self.scene.ship, self.scene.drive);
        }
        if self.loud[1] > 0.0005 || self.want[1] > 0.0 {
            self.music.step(dt, self.scene.tune, self.scene.signal);
        }
    }

    fn sample(&mut self) -> [f32; 2] {
        // Whoever listens inside hears less of the rest.
        let (inside, left) = (self.place.much(), if self.loud[0] > 0.0005 { self.place.music() } else { 1.0 });
        let mut works = self.works().map(|v| v * (1.0 - 0.65 * inside));
        let mut echo = 0.0;
        for v in &mut self.effects {
            let s = v.next(&mut self.noise);
            works = [works[0] + s[0], works[1] + s[1]];
            echo += (s[0] + s[1]) * 0.5;
        }
        if inside > 0.0 && self.loud[0] > 0.0005 {
            let s = self.place.sample(&mut self.noise);
            works = [works[0] + s[0], works[1] + s[1]];
            echo += (s[0] + s[1]) * 0.35;
        }
        if self.loud[0] > 0.0005 {
            let s = self.engine.sample(&mut self.noise);
            works = [works[0] + s[0], works[1] + s[1]];
            echo += (s[0] + s[1]) * 0.2;
        }
        let tune = if self.loud[1] > 0.0005 { self.music.sample(&mut self.noise).map(|v| v * left) } else { [0.0; 2] };
        let far = self.room.pass(echo * 0.35 * self.loud[0] + (tune[0] + tune[1]) * 0.30 * self.loud[1]);
        let mix = |i: usize| works[i] * self.loud[0] + tune[i] * self.loud[1] + far[i];
        [mix(0), mix(1)]
    }

    /// The works as one hears them from above.
    fn works(&mut self) -> [f32; 2] {
        let [steam, wheels, hum, wind, storm, stream, train] = self.level;
        if self.loud[0] < 0.0005 {
            return [0.0; 2];
        }
        let white = self.noise.next();
        let dt = 1.0 / RATE;
        let speeds = [1.7, 1.15 + self.scene.pace * 2.2, 0.85, 50.0, 100.0];
        for (b, s) in self.beats.iter_mut().zip(speeds) {
            *b += s * dt;
            *b -= if *b >= 1.0 { 1.0 } else { 0.0 };
        }
        let mut out = [0.0; 2];
        let mut add = |v: f32, side: f32| {
            out[0] += v * (1.0 - side);
            out[1] += v * (1.0 + side);
        };
        let f = &mut self.filters;
        if steam > 0.002 {
            // Every stroke lets steam out, the second one a little softer.
            let b = (self.beats[0] * 2.0) % 1.0;
            let puff = (1.0 - b) * (1.0 - b) * smooth(0.0, 0.06, b) * if self.beats[0] < 0.5 { 1.0 } else { 0.7 };
            let v = f[0].pass(white, 0.16) - f[1].pass(white, 0.03);
            add(v * (0.05 + 0.30 * puff) * steam, -0.2);
        }
        if train > 0.002 {
            let b = (self.beats[1] * 4.0) % 1.0;
            let first = if self.beats[1] < 0.25 { 1.0 } else { 0.72 };
            let v = f[2].pass(white, 0.11) - f[3].pass(white, 0.02);
            add(v * (1.0 - b) * (1.0 - b) * smooth(0.0, 0.08, b) * first * 0.75 * train, 0.15);
        }
        if wheels > 0.002 {
            let b = self.beats[2];
            let turn = voice::sine(b) * 0.5 + 0.5;
            add(f[4].pass(white, 0.012) * (0.4 + 0.6 * turn) * 0.7 * wheels, 0.25);
        }
        if hum > 0.002 {
            add((voice::sine(self.beats[3]) * 0.5 + voice::sine(self.beats[4]) * 0.35 + voice::sine((self.beats[4] * 3.0) % 1.0) * 0.10) * 0.030 * hum, -0.3);
        }
        let breath = 0.6 + 0.4 * voice::sine(self.slow) * voice::sine((self.slow * 3.0 + 0.2) % 1.0);
        if wind + storm > 0.002 {
            let v = f[5].pass(white, 0.018 + 0.03 * breath * (wind + storm));
            add(v * breath * (0.55 * wind + 1.0 * storm), 0.3 * voice::sine((self.slow * 2.0) % 1.0));
        }
        if storm > 0.002 {
            // Rain on tin roofs.
            add((white - f[6].pass(white, 0.35)) * 0.055 * storm, 0.0);
        }
        if stream > 0.002 {
            let v = f[7].pass(white, 0.22);
            add((v - white * 0.10) * (0.10 + 0.03 * voice::sine((self.slow * 7.0) % 1.0)) * stream, 0.35);
        }
        out
    }
}

/// A hall of brick around everything: four echoes that feed themselves.
struct Room {
    lines: [Vec<f32>; 4],
    at: [usize; 4],
    soft: [f32; 4],
}

impl Room {
    fn new() -> Room {
        Room { lines: [887, 1031, 1187, 1373].map(|n| vec![0.0; n]), at: [0; 4], soft: [0.0; 4] }
    }
    fn pass(&mut self, v: f32) -> [f32; 2] {
        let mut o = [0.0; 4];
        for (i, o) in o.iter_mut().enumerate() {
            let line = &mut self.lines[i];
            *o = line[self.at[i]];
            self.soft[i] += (*o - self.soft[i]) * 0.45;
            // Too quiet to be heard, but slow to reckon with.
            let next = v + self.soft[i] * 0.80;
            line[self.at[i]] = if next.abs() < 1e-9 { 0.0 } else { next };
            self.at[i] = (self.at[i] + 1) % line.len();
        }
        [(o[0] - o[2]) * 0.5 + o[1] * 0.25, (o[1] - o[3]) * 0.5 + o[0] * 0.25]
    }
}
