//! Water that gives way: a field of waves around the eye. Whoever moves in it
//! pushes it up in front and leaves a hollow behind, whatever falls into it
//! makes rings, and they come back from banks and blocks. Only the picture
//! knows of it, the water of the world stays as it is.

use alloc::vec::Vec;

use crate::math::*;

/// Places along a block, blocks along the field, and places along it.
pub const FINE: i32 = 4;
pub const BLOCKS: i32 = 20;
pub const SIDE: usize = (FINE * BLOCKS) as usize;
/// Seconds of a step, and how fast waves run in blocks a second.
const STEP: f32 = 1.0 / 90.0;
const SPEED: f32 = 3.2;
/// What is left of a wave after a second.
const LASTS: f32 = 0.42;
/// No wave is higher.
pub const HIGH: f32 = 0.34;
/// Below this the water counts as calm.
const CALM: f32 = 0.0012;
/// Blocks the eye may leave the middle before the field follows.
const LOOSE: i32 = 3;

/// Something that is in the water.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub at: V3,
    pub vel: V3,
    /// Its width at the surface, and how deep it reaches, both in blocks.
    pub wide: f32,
    pub deep: f32,
}

pub struct Waves {
    /// The block of the first place, and the height of the surface.
    pub from: [i32; 2],
    pub level: f32,
    height: Vec<f32>,
    speed: Vec<f32>,
    /// Where there is water. Waves come back from everything else.
    water: Vec<bool>,
    left: f32,
    awake: bool,
}

impl Waves {
    pub fn new() -> Self {
        let all = SIDE * SIDE;
        Self { from: [0; 2], level: f32::MIN, height: alloc::vec![0.0; all], speed: alloc::vec![0.0; all], water: alloc::vec![false; all], left: 0.0, awake: false }
    }

    /// Whether there is anything to see.
    pub fn awake(&self) -> bool {
        self.awake
    }

    /// Follow the eye. `wet` tells whether a block has its surface at the
    /// level of the field. Everything is asked again when something changed.
    pub fn follow(&mut self, eye: V3, level: f32, changed: bool, wet: impl Fn(i32, i32) -> bool) {
        let middle = [floor(eye[0]), floor(eye[2])];
        let fresh = (level - self.level).abs() > 0.01;
        let gone = [0, 1].map(|k| middle[k] - BLOCKS / 2 - self.from[k]);
        let moves = fresh || gone.iter().any(|g| g.abs() > LOOSE);
        if fresh {
            self.height.fill(0.0);
            self.speed.fill(0.0);
            (self.level, self.awake) = (level, false);
        }
        if moves {
            if !fresh {
                self.height = shifted(&self.height, gone);
                self.speed = shifted(&self.speed, gone);
            }
            self.from = [0, 1].map(|k| middle[k] - BLOCKS / 2);
        }
        if moves || changed {
            for (x, z) in (0..BLOCKS).flat_map(|z| (0..BLOCKS).map(move |x| (x, z))) {
                let is = wet(self.from[0] + x, self.from[1] + z);
                for i in 0..FINE * FINE {
                    let at = ((z * FINE + i / FINE) as usize) * SIDE + (x * FINE + i % FINE) as usize;
                    self.water[at] = is;
                    if !is {
                        (self.height[at], self.speed[at]) = (0.0, 0.0);
                    }
                }
            }
        }
    }

    /// Places within a distance of a point, with the way from it.
    fn around(&self, x: f32, z: f32, reach: f32) -> impl Iterator<Item = (usize, [f32; 2])> {
        let (u, w) = ((x - self.from[0] as f32) * FINE as f32 - 0.5, (z - self.from[1] as f32) * FINE as f32 - 0.5);
        let r = reach * FINE as f32;
        let range = |m: f32| (floor(m - r).max(0) as usize)..(floor(m + r + 1.0).clamp(0, SIDE as i32) as usize);
        let (us, ws) = (range(u), range(w));
        ws.flat_map(move |j| us.clone().map(move |i| (j * SIDE + i, [(i as f32 - u) / FINE as f32, (j as f32 - w) / FINE as f32])))
    }

    /// A body on its way: water piles up before it and is missing behind.
    pub fn push(&mut self, body: &Body, dt: f32) {
        let fast = sqrt(body.vel[0] * body.vel[0] + body.vel[2] * body.vel[2]);
        if fast < 0.15 || body.deep <= 0.0 {
            return;
        }
        let r = (body.wide * 0.5).max(0.14);
        let [dx, dz] = [body.vel[0] / fast, body.vel[2] / fast];
        // Something wide takes longer to pass a place, so it pushes less hard.
        let ease = (0.42 / r).min(1.0);
        let force = fast.min(7.0) * body.deep.min(1.2) * 15.0 * dt / r.max(0.25) * ease * ease;
        for (i, [x, z]) in self.around(body.at[0], body.at[2], r * 2.6) {
            if self.water[i] {
                let (ahead, off) = ((x * dx + z * dz) / r, (x * x + z * z) / (r * r));
                self.speed[i] += force * ahead * bell(off);
            }
        }
        self.awake = true;
    }

    /// Something falls in or comes out: a hollow that fills with rings.
    pub fn drop(&mut self, x: f32, z: f32, wide: f32, strength: f32) {
        let r = wide.max(0.16);
        for (i, [x, z]) in self.around(x, z, r * 3.0) {
            if self.water[i] {
                let off = (x * x + z * z) / (r * r);
                // As much water rises around it as is pressed down.
                self.speed[i] -= strength * (1.0 - off) * bell(off);
            }
        }
        self.awake = true;
    }

    pub fn step(&mut self, dt: f32) {
        if !self.awake {
            return;
        }
        self.left = (self.left + dt).min(0.1);
        while self.left >= STEP {
            self.left -= STEP;
            self.once();
        }
        self.awake = self.height.iter().zip(&self.speed).any(|(h, v)| h.abs() > CALM || v.abs() > CALM * 8.0);
    }

    fn once(&mut self) {
        let pull = (SPEED * FINE as f32) * (SPEED * FINE as f32) * STEP;
        let fade = 1.0 - (1.0 - LASTS) * STEP * 1.6;
        for z in 0..SIDE {
            for x in 0..SIDE {
                let i = z * SIDE + x;
                if !self.water[i] {
                    continue;
                }
                let own = self.height[i];
                // A wall gives back what comes, so nothing flows through it.
                let of = |is: bool, j: usize| if is && self.water[j] { self.height[j] - own } else { 0.0 };
                let sum = of(x > 0, i.wrapping_sub(1)) + of(x + 1 < SIDE, i + 1) + of(z > 0, i.wrapping_sub(SIDE)) + of(z + 1 < SIDE, i + SIDE);
                // The rim of the field swallows, or waves would come back from it.
                let rim = x.min(z).min(SIDE - 1 - x).min(SIDE - 1 - z) as f32 / 12.0;
                let keep = if rim < 1.0 { 0.80 + 0.20 * rim } else { 1.0 };
                self.speed[i] = (self.speed[i] + sum * pull) * fade * keep;
            }
        }
        for (i, h) in self.height.iter_mut().enumerate() {
            let rim = (i % SIDE).min(i / SIDE).min(SIDE - 1 - i % SIDE).min(SIDE - 1 - i / SIDE) as f32 / 12.0;
            *h = ((*h + self.speed[i] * STEP) * rim.clamp(0.0, 1.0).max(0.9)).clamp(-HIGH, HIGH);
        }
        // Nothing stands out at the edge, the calm water goes on there.
        for k in 0..SIDE {
            for i in [k, (SIDE - 1) * SIDE + k, k * SIDE, k * SIDE + SIDE - 1] {
                self.height[i] = 0.0;
            }
        }
    }

    /// Height of the water above its level at a point, and how it slopes.
    pub fn at(&self, x: f32, z: f32) -> [f32; 3] {
        let (u, w) = ((x - self.from[0] as f32) * FINE as f32 - 0.5, (z - self.from[1] as f32) * FINE as f32 - 0.5);
        let (i, j) = (floor(u), floor(w));
        let (s, t) = (u - i as f32, w - j as f32);
        let place = |a: i32, b: i32| ((0..SIDE as i32).contains(&a) && (0..SIDE as i32).contains(&b)).then(|| b as usize * SIDE + a as usize);
        // Beside a wall the nearest water counts.
        let own = place(floor(u + 0.5), floor(w + 0.5)).filter(|i| self.water[*i]).map(|i| self.height[i]);
        let get = |a: i32, b: i32| place(a, b).filter(|i| self.water[*i]).map(|i| self.height[i]).or(own);
        let four = [get(i, j), get(i + 1, j), get(i, j + 1), get(i + 1, j + 1)];
        let known = four.iter().flatten().count().max(1) as f32;
        let mean = four.iter().flatten().sum::<f32>() / known;
        let [a, b, c, d] = four.map(|h| h.unwrap_or(mean));
        let high = (a + (b - a) * s) * (1.0 - t) + (c + (d - c) * s) * t;
        let along = ((b - a) * (1.0 - t) + (d - c) * t) * FINE as f32;
        let across = ((c - a) * (1.0 - s) + (d - b) * s) * FINE as f32;
        [high, along, across]
    }
}

/// Close to e to the power of `-off`, and nothing far away.
fn bell(off: f32) -> f32 {
    let k = (1.0 - off * 0.125).max(0.0);
    let k = k * k * k * k;
    k * k
}

fn shifted(from: &[f32], [dx, dz]: [i32; 2]) -> Vec<f32> {
    let side = SIDE as i32;
    (0..side * side)
        .map(|i| {
            let (x, z) = (i % side + dx * FINE, i / side + dz * FINE);
            if (0..side).contains(&x) && (0..side).contains(&z) { from[(z * side + x) as usize] } else { 0.0 }
        })
        .collect()
}

#[cfg(test)]
fn pool(wet: impl Fn(i32, i32) -> bool) -> Waves {
    let mut w = Waves::new();
    w.follow([0.5, 5.0, 0.5], 5.0, false, wet);
    w
}

#[test]
fn a_walker_pushes_water_up_ahead_and_leaves_a_hollow() {
    let mut w = pool(|_, _| true);
    for i in 0..60 {
        let x = -2.0 + i as f32 / 60.0 * 4.0;
        w.push(&Body { at: [x, 4.5, 0.0], vel: [4.0, 0.0, 0.0], wide: 0.6, deep: 0.9 }, 1.0 / 60.0);
        w.step(1.0 / 60.0);
    }
    let (ahead, behind) = (w.at(2.3, 0.0)[0], w.at(1.4, 0.0)[0]);
    assert!(ahead > 0.03 && behind < -0.02, "{ahead} {behind}");
    // To both sides alike.
    for (x, z) in [(0.5, 0.8), (-0.5, 1.6), (1.5, 0.5)] {
        assert!((w.at(x, z)[0] - w.at(x, -z)[0]).abs() < 1e-3);
    }
}

#[test]
fn a_ship_makes_a_large_wave_but_no_wall() {
    let mut w = pool(|_, _| true);
    let mut most = 0.0f32;
    for i in 0..90 {
        w.push(&Body { at: [-5.0 + i as f32 / 60.0 * 5.0, 4.0, 0.0], vel: [5.0, 0.0, 0.0], wide: 4.0, deep: 1.0 }, 1.0 / 60.0);
        w.step(1.0 / 60.0);
        most = w.height.iter().fold(most, |m, h| m.max(h.abs()));
    }
    assert!(most > 0.08 && most < HIGH * 0.95, "{most}");
}

#[test]
fn rings_run_come_back_from_a_wall_and_fade() {
    let most = |w: &Waves, x: f32| (0..8).map(|i| w.at(x, i as f32 * 0.1 - 0.4)[0].abs()).fold(0.0, f32::max);
    let run = |wall: bool| {
        let mut w = pool(|x, _| !wall || x < 3);
        w.drop(0.0, 0.0, 0.4, 3.0);
        let mut late = 0.0f32;
        for i in 0..150 {
            w.step(1.0 / 60.0);
            if i > 100 {
                late = late.max(most(&w, 0.0));
            }
        }
        (w, late)
    };
    let ((_, open), (walled, back)) = (run(false), run(true));
    assert!(back > open * 1.5, "{back} {open}");
    assert!(walled.at(5.0, 0.0)[0] == 0.0, "no water behind the wall");
    let (mut w, _) = run(false);
    (0..900).for_each(|_| w.step(1.0 / 60.0));
    assert!(!w.awake() && w.height.iter().all(|h| h.abs() <= CALM));
}

#[test]
fn the_field_follows_and_stays_bounded() {
    let mut w = pool(|_, _| true);
    w.drop(1.0, 1.0, 0.4, 3.0);
    (0..10).for_each(|_| w.step(1.0 / 60.0));
    let before = w.at(1.3, 1.1);
    w.follow([5.5, 5.0, 0.5], 5.0, false, |_, _| true);
    assert!(w.from == [-5, -10] && (0..3).all(|k| (w.at(1.3, 1.1)[k] - before[k]).abs() < 1e-5));
    // Whatever somebody does, nothing explodes and the edge stays level.
    for i in 0..600 {
        w.push(&Body { at: [5.0 + sin_cos(i as f32 * 0.3).0, 4.0, 0.0], vel: [30.0, 0.0, -30.0], wide: 3.0, deep: 4.0 }, 0.05);
        w.drop(4.0, 1.0, 1.0, 40.0);
        w.step(0.05);
    }
    assert!(w.height.iter().all(|h| h.is_finite() && h.abs() <= HIGH));
    assert!((0..SIDE).all(|k| w.height[k] == 0.0 && w.height[k * SIDE] == 0.0));
}
