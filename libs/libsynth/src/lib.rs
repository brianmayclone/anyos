//! Sound effects without recordings: short layers of tones and noise, and
//! endless ambient noise, mixed to 48 kHz stereo. Needs neither the system
//! nor memory after `Mixer::new`. Somebody can speak over it, see `Speech`.
#![no_std]
extern crate alloc;

use alloc::vec::Vec;

#[path = "music.rs"]
mod music;
pub use music::Music;

/// Cover the last frame plus a third, easing back to 100 ms as rendering
/// recovers. Keep below one second, even after a suspension or clock wrap.
pub fn lookahead(previous: usize, elapsed_ms: u32) -> usize {
    let need = elapsed_ms.min(750) as usize * 64;
    need.max(previous.saturating_sub(previous / 8)).clamp(4800, 48000)
}
#[path = "speech.rs"]
mod speech;
pub use speech::Speech;

pub const RATE: u32 = 48_000;
/// Layers heard at the same time. The quietest one makes room.
const VOICES: usize = 32;
const LOOPS: usize = 8;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wave {
    Sine,
    Triangle,
    Square,
    Noise,
}

/// One part of a sound. It begins after `delay` seconds, swells for `attack`
/// and then fades until `length`.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub wave: Wave,
    /// Pitch at the beginning and at the end in Hz. Noise ignores it.
    pub pitch: (f32, f32),
    /// Only what lies between these frequencies stays.
    pub band: (f32, f32),
    pub delay: f32,
    pub attack: f32,
    pub length: f32,
    pub gain: f32,
    /// Trembling of the pitch: times per second and part of the pitch.
    pub wobble: (f32, f32),
}

impl Layer {
    pub const fn noise(low: f32, high: f32, length: f32, gain: f32) -> Self {
        Self { wave: Wave::Noise, pitch: (0.0, 0.0), band: (low, high), delay: 0.0, attack: 0.002, length, gain, wobble: (0.0, 0.0) }
    }

    pub const fn tone(wave: Wave, from: f32, to: f32, length: f32, gain: f32) -> Self {
        Self { wave, pitch: (from, to), band: (0.0, 20_000.0), delay: 0.0, attack: 0.004, length, gain, wobble: (0.0, 0.0) }
    }

    pub const fn after(mut self, delay: f32) -> Self {
        self.delay = delay;
        self
    }

    pub const fn swell(mut self, attack: f32) -> Self {
        self.attack = attack;
        self
    }

    pub const fn within(mut self, low: f32, high: f32) -> Self {
        self.band = (low, high);
        self
    }

    pub const fn trembling(mut self, times: f32, depth: f32) -> Self {
        self.wobble = (times, depth);
        self
    }
}

/// Endless noise between two frequencies that comes and goes in waves.
#[derive(Clone, Copy, Debug)]
pub struct Ambience {
    pub band: (f32, f32),
    /// Waves per second and how deep they are, 0 to 1.
    pub waves: (f32, f32),
}

/// How loud a sound is and where it comes from.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub volume: f32,
    /// -1 is left, 1 is right.
    pub side: f32,
    /// Factor on every pitch and the speed of the sound.
    pub speed: f32,
}

impl Place {
    pub const HERE: Place = Place { volume: 1.0, side: 0.0, speed: 1.0 };
}

/// Keeps what lies between two frequencies.
#[derive(Clone, Copy, Default)]
struct Filter {
    low: f32,
    low2: f32,
    base: f32,
}

/// Share of the way a simple filter goes per sample.
fn share(hz: f32) -> f32 {
    let x = hz * (6.2832 / RATE as f32);
    (x / (1.0 + x)).clamp(0.0, 1.0)
}

impl Filter {
    fn run(&mut self, x: f32, (cut, keep): (f32, f32)) -> f32 {
        self.low += (x - self.low) * keep;
        self.low2 += (self.low - self.low2) * keep;
        self.base += (self.low2 - self.base) * cut;
        self.low2 - self.base
    }
}

struct Voice {
    layer: Layer,
    left: f32,
    right: f32,
    /// Samples since the start, below zero while it waits.
    at: i32,
    total: i32,
    phase: f32,
    speed: f32,
    filter: Filter,
}

#[derive(Clone, Copy)]
struct Loop {
    ambience: Ambience,
    now: [f32; 2],
    goal: [f32; 2],
    phase: f32,
    filters: [Filter; 2],
}

pub struct Mixer {
    voices: Vec<Voice>,
    loops: [Option<Loop>; LOOPS],
    pub volume: f32,
    /// What somebody says, over everything else.
    pub speech: Speech,
    pub music: Music,
    seed: u32,
}

/// Sine of a phase from 0 to 1.
fn sine(phase: f32) -> f32 {
    let x = phase * 2.0 - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(y + 0.225 * (y * y.abs() - y))
}

fn sides(volume: f32, side: f32) -> [f32; 2] {
    let side = side.clamp(-1.0, 1.0) * 0.7;
    [volume * (1.0 - side.max(0.0)), volume * (1.0 + side.min(0.0))]
}

fn noise(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed as i32) as f32 / 2_147_483_648.0
}

impl Mixer {
    pub fn new(seed: u32) -> Self {
        Self { voices: Vec::with_capacity(VOICES), loops: [None; LOOPS], volume: 1.0, speech: Speech::new(), music: Music::default(), seed: seed | 1 }
    }

    pub fn silent(&self) -> bool {
        self.music.silent() && self.speech.silent() && self.voices.is_empty() && self.loops.iter().flatten().all(|l| l.goal == [0.0; 2] && l.now[0] + l.now[1] < 0.0005)
    }

    pub fn play(&mut self, sound: &[Layer], place: Place) {
        let speed = place.speed.clamp(0.25, 4.0);
        for layer in sound {
            let loud = layer.gain * place.volume;
            // Also refuses values that are no numbers.
            if !(loud > 0.001) {
                continue;
            }
            if self.voices.len() >= VOICES {
                let rest = |v: &Voice| (v.left + v.right) * (1.0 - v.at.max(0) as f32 / v.total as f32);
                let quietest = (0..self.voices.len()).min_by(|&a, &b| rest(&self.voices[a]).total_cmp(&rest(&self.voices[b])));
                self.voices.swap_remove(quietest.unwrap_or(0));
            }
            let [left, right] = sides(loud.min(4.0), place.side);
            let samples = |seconds: f32| (seconds.clamp(0.0, 60.0) / speed * RATE as f32) as i32;
            self.voices.push(Voice {
                layer: *layer,
                left,
                right,
                at: -samples(layer.delay),
                total: samples(layer.length).max(64),
                phase: 0.0,
                speed,
                filter: Filter::default(),
            });
        }
    }

    /// Bring an endless noise slowly to this volume. Zero ends it.
    pub fn ambience(&mut self, slot: usize, ambience: Ambience, volume: f32, side: f32) {
        let Some(entry) = self.loops.get_mut(slot) else { return };
        let goal = sides(volume.clamp(0.0, 2.0), side);
        match entry {
            Some(l) => (l.goal, l.ambience) = (goal, ambience),
            None if volume > 0.0 => {
                *entry = Some(Loop { ambience, now: [0.0; 2], goal, phase: 0.0, filters: [Filter::default(); 2] });
            }
            None => {}
        }
    }

    /// Fill `out` with interleaved samples, left and right.
    pub fn render(&mut self, out: &mut [i16]) {
        let mut mix = [[0.0f32; 2]; 256];
        for part in out.chunks_mut(512) {
            let mix = &mut mix[..part.len() / 2];
            mix.fill([0.0; 2]);
            self.music.mix(mix);
            let seed = &mut self.seed;
            self.voices.retain_mut(|v| {
                v.add(mix, seed);
                v.at < v.total
            });
            for entry in &mut self.loops {
                if let Some(l) = entry {
                    l.add(mix, seed);
                    if l.goal == [0.0; 2] && l.now[0] + l.now[1] < 0.0005 {
                        *entry = None;
                    }
                }
            }
            for (pair, m) in part.chunks_exact_mut(2).zip(mix.iter()) {
                let (said, others) = self.speech.step();
                for (sample, x) in pair.iter_mut().zip(m) {
                    // Loud places bend instead of breaking off.
                    let x = x * self.volume * others;
                    *sample = (x / (1.0 + x.abs()) * 32_000.0 + said).clamp(-32_768.0, 32_767.0) as i16;
                }
            }
        }
    }
}

impl Voice {
    fn add(&mut self, mix: &mut [[f32; 2]], seed: &mut u32) {
        let l = &self.layer;
        let band = (share(l.band.0 * self.speed), share(l.band.1 * self.speed));
        let attack = (l.attack / self.speed * RATE as f32).max(1.0);
        let total = self.total as f32;
        for m in mix {
            self.at += 1;
            if self.at <= 0 {
                continue;
            }
            if self.at >= self.total {
                return;
            }
            let at = self.at as f32;
            let gone = at / total;
            let raw = if l.wave == Wave::Noise {
                noise(seed)
            } else {
                let seconds = at / RATE as f32;
                let tremble = if l.wobble.1 > 0.0 { 1.0 + l.wobble.1 * sine((seconds * l.wobble.0) % 1.0) } else { 1.0 };
                let pitch = (l.pitch.0 + (l.pitch.1 - l.pitch.0) * gone) * self.speed * tremble;
                self.phase = (self.phase + pitch / RATE as f32) % 1.0;
                match l.wave {
                    Wave::Sine => sine(self.phase),
                    Wave::Triangle => 1.0 - 4.0 * (self.phase - 0.5).abs(),
                    _ => if self.phase < 0.5 { 0.6 } else { -0.6 },
                }
            };
            let fade = (1.0 - gone) * (1.0 - gone) * (at / attack).min(1.0);
            let x = self.filter.run(raw, band) * fade;
            m[0] += x * self.left;
            m[1] += x * self.right;
        }
    }
}

impl Loop {
    fn add(&mut self, mix: &mut [[f32; 2]], seed: &mut u32) {
        let a = self.ambience;
        let band = (share(a.band.0), share(a.band.1));
        for m in mix {
            self.phase = (self.phase + a.waves.0 / RATE as f32) % 1.0;
            let wave = 1.0 - a.waves.1 * (0.5 + 0.5 * sine(self.phase));
            for side in 0..2 {
                // About a third of a second for a change of volume.
                self.now[side] += (self.goal[side] - self.now[side]) * 0.00007;
                m[side] += self.filters[side].run(noise(seed), band) * self.now[side] * wave;
            }
        }
    }
}
