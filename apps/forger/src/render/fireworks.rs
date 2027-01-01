//! Rockets for a feast: they rise with a tail, burst into a ball of sparks,
//! and the sparks sink, slowed by the air, until they are cold. Rules only.

use alloc::vec::Vec;

use crate::math::*;

/// Colours the smoke shader knows: warm fire, violet and blue.
const COLORS: [f32; 3] = [4.95, 8.0, -1.0];
const SPARKS: usize = 90;
const MOST: usize = 900;
/// Seconds between two rockets.
const PAUSE: f32 = 1.1;
const FALLS: f32 = 4.2;

pub struct Spark {
    pub pos: V3,
    vel: V3,
    age: f32,
    life: f32,
    pub color: f32,
    pub size: f32,
    /// What it carries: a rocket still has to burst.
    loaded: bool,
}

impl Spark {
    /// How bright it is, 0 to 1.
    pub fn glow(&self) -> f32 {
        let left = (1.0 - self.age / self.life).clamp(0.0, 1.0);
        if self.loaded { 1.0 } else { left * (2.0 - left) }
    }
}

pub struct Fireworks {
    pub sparks: Vec<Spark>,
    /// Where rockets have just burst, for their bang.
    pub bangs: Vec<V3>,
    random: Random,
    wait: f32,
}

impl Fireworks {
    pub fn new(seed: u32) -> Self {
        Self { sparks: Vec::new(), bangs: Vec::new(), random: Random(seed | 1), wait: 0.0 }
    }

    /// Small sparks that rise around something, none right before the eye.
    pub fn glitter(&mut self, at: V3, eye: V3) {
        for i in 0..14 {
            let (sin, cos) = sin_cos(i as f32 * 2.399_963);
            let pos = add(add(at, [cos * 0.55, 0.0, sin * 0.55]), [0.0, self.random.around(0.6), 0.0]);
            let far = length(sub(pos, eye));
            if far < 0.9 {
                continue;
            }
            let vel = add([cos * 0.5, 1.9, sin * 0.5], self.random.vector(0.5));
            let life = 0.9 + self.random.unit() * 0.9;
            self.sparks.push(Spark { pos, vel, age: 0.0, life, color: COLORS[0], size: (0.018 + far * 0.011).min(0.13), loaded: false });
        }
    }

    /// `from` is the ground rockets rise from while it is celebrated.
    pub fn step(&mut self, from: Option<V3>, wind: [f32; 2], dt: f32) {
        self.bangs.clear();
        self.wait -= dt;
        if let Some(ground) = from.filter(|_| self.wait <= 0.0 && self.sparks.len() < MOST) {
            self.wait = PAUSE * (0.5 + self.random.unit());
            let pos = add(ground, [self.random.around(16.0), 0.0, self.random.around(16.0)]);
            let vel = [self.random.around(2.0), 21.0 + self.random.unit() * 5.0, self.random.around(2.0)];
            self.sparks.push(Spark { pos, vel, age: 0.0, life: 1.5 + self.random.unit() * 0.4, color: COLORS[0], size: 0.16, loaded: true });
        }
        let (mut tails, mut bursts) = (Vec::new(), Vec::new());
        for s in &mut self.sparks {
            s.age += dt;
            let drag = if s.loaded { 0.25 } else { 1.5 };
            let keep = 1.0 - (drag * dt).min(1.0);
            s.vel = [wind[0] + (s.vel[0] - wind[0]) * keep, s.vel[1] * keep - FALLS * dt, wind[1] + (s.vel[2] - wind[1]) * keep];
            s.pos = add(s.pos, scale(s.vel, dt));
            if s.loaded && s.age >= s.life {
                bursts.push((s.pos, s.vel));
            } else if s.loaded {
                tails.push(s.pos);
            }
        }
        self.sparks.retain(|s| s.age < s.life);
        for pos in tails {
            let vel = add([0.0, -2.0, 0.0], self.random.vector(0.5));
            self.sparks.push(Spark { pos, vel, age: 0.0, life: 0.55, color: COLORS[0], size: 0.09, loaded: false });
        }
        for (pos, vel) in bursts {
            self.bangs.push(pos);
            let color = COLORS[(self.random.unit() * 2.999) as usize];
            let force = 10.0 + self.random.unit() * 5.0;
            for i in 0..SPARKS {
                // Evenly over a ball, a little uneven like by hand.
                let up = 1.0 - 2.0 * (i as f32 + 0.5) / SPARKS as f32;
                let (sin, cos) = sin_cos(i as f32 * 2.399_963);
                let flat = sqrt((1.0 - up * up).max(0.0));
                let away = add([cos * flat, up, sin * flat], self.random.vector(0.07));
                let life = 1.6 + self.random.unit() * 1.1;
                self.sparks.push(Spark { pos, vel: add(scale(vel, 0.3), scale(away, force)), age: 0.0, life, color, size: 0.2, loaded: false });
            }
        }
    }
}
