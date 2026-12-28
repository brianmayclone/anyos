//! Small insects that only fly about: butterflies over flowers, dragonflies
//! and midges over water, fireflies in warm nights, moths at lamps, and bees
//! on their way. Nobody keeps them or tells guests of them: where they are
//! follows from the land, the hour and the weather alone, so everybody in a
//! game sees the same swarms. Rules only.

use alloc::vec::Vec;

use super::bees;
use crate::block;
use crate::land::{dice, unit};
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// One swarm at most in a square of so many blocks.
const SQUARE: i32 = 13;
/// How far somebody scares butterflies.
const SHY: f32 = 2.6;
/// How far a net reaches around the place it hits.
const REACH: f32 = 6.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Butterflies,
    Dragonflies,
    Midges,
    Fireflies,
    Moths,
    Bees,
}

/// What insects feel of the time and the weather.
#[derive(Clone, Copy, Debug)]
pub struct Mood {
    pub hour: f32,
    /// 0 to 4, begins with spring.
    pub season: f32,
    pub cold: f32,
    pub fall: f32,
    /// Strength of the wind, a gale is 1.
    pub wind: f32,
}

/// 0 before `from`, 1 after `to`.
fn rise(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Mood {
    /// 1 between two times, with soft ends.
    fn within(x: f32, from: f32, to: f32, soft: f32) -> f32 {
        rise(from, from + soft, x) * (1.0 - rise(to - soft, to, x))
    }

    /// How many of a kind are out, 0 to 1.
    pub fn share(&self, kind: Kind) -> f32 {
        let day = Self::within(self.hour, 6.5, 18.5, 1.2);
        let night = 1.0 - Self::within(self.hour, 4.6, 19.6, 1.0);
        // Evening, and a little in the morning.
        let dusk = Self::within(self.hour, 16.5, 21.0, 1.2).max(Self::within(self.hour, 4.8, 8.0, 1.0) * 0.6);
        let (hours, [from, to], bears) = match kind {
            Kind::Butterflies => (day, [0.25, 2.4], 0.62),
            Kind::Dragonflies => (day, [0.7, 2.4], 0.75),
            Kind::Midges => (dusk.max(day * 0.25), [0.4, 2.7], 0.6),
            Kind::Fireflies => (night, [0.7, 2.2], 0.7),
            Kind::Moths => (night, [0.3, 2.7], 0.7),
            Kind::Bees => (day, [0.05, 2.7], 0.75),
        };
        let dry = 1.0 - rise(0.05, 0.25, self.fall);
        let calm = 1.0 - rise(bears, bears + 0.2, self.wind);
        hours * Self::within(self.season, from, to, 0.2) * dry * calm * (1.0 - self.cold)
    }
}

/// A swarm and where it belongs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swarm {
    pub kind: Kind,
    pub pos: V3,
    /// Bees fly there and back.
    pub to: V3,
    pub count: u32,
    pub seed: u32,
}

/// One insect in this picture.
#[derive(Clone, Copy, Debug)]
pub struct Insect {
    pub pos: V3,
    /// Level direction of its flight.
    pub ahead: V3,
    /// How far the wings are up, -1 to 1.
    pub wings: f32,
    /// Fireflies shine and go out again, 0 to 1.
    pub glow: f32,
}

/// Swarms around a place, `far` blocks to each side.
pub fn around(world: &World, eye: V3, far: f32, mood: &Mood) -> Vec<Swarm> {
    let mut out = Vec::new();
    let [butterflies, dragonflies, midges, fireflies] = [Kind::Butterflies, Kind::Dragonflies, Kind::Midges, Kind::Fireflies].map(|k| mood.share(k));
    if butterflies.max(dragonflies).max(midges).max(fireflies) > 0.02 {
        let square = |v: f32| floor(v).div_euclid(SQUARE);
        for qz in square(eye[2] - far)..=square(eye[2] + far) {
            for qx in square(eye[0] - far)..=square(eye[0] + far) {
                let n = dice(world.seed, qx, qz, 70);
                let (x, z) = (qx * SQUARE + (n % SQUARE as u32) as i32, qz * SQUARE + (n / 64 % SQUARE as u32) as i32);
                if !world.is_loaded(x, z) {
                    continue;
                }
                let y = world.top(x, z);
                let mut add = |kind, share: f32, at: Cell, up: f32, most: u32| {
                    let count = (most as f32 * share + 0.5) as u32;
                    let pos = [at[0] as f32 + 0.5, at[1] as f32 + up, at[2] as f32 + 0.5];
                    if count > 0 && (0..3).all(|k| (pos[k] - eye[k]).abs() < far) {
                        out.push(Swarm { kind, pos, to: pos, count, seed: n });
                    }
                };
                match world.get_block(x, y, z) {
                    block::WATER => {
                        if n >> 13 & 1 == 0 {
                            add(Kind::Midges, midges, [x, y, z], 1.9, 14 + n % 9);
                        } else {
                            add(Kind::Dragonflies, dragonflies, [x, y, z], 1.5, 1 + n % 3);
                        }
                    }
                    block::GRASS => {
                        if butterflies > 0.02 {
                            let bloom = bloom(world, [x, y, z]);
                            if bloom.is_some() || n >> 14 & 3 == 0 {
                                add(Kind::Butterflies, butterflies, bloom.unwrap_or([x, y + 1, z]), 0.75, if bloom.is_some() { 2 + n % 4 } else { 1 });
                            }
                        }
                        if fireflies > 0.02 && n >> 16 & 3 != 0 && edge(world, [x, y, z]) {
                            add(Kind::Fireflies, fireflies, [x, y + 1, z], 0.9, 7 + n % 8);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let share = mood.share(Kind::Bees);
    if share > 0.05 {
        let near = world.hives.range([floor(eye[0] - far), i32::MIN, i32::MIN]..=[floor(eye[0] + far), i32::MAX, i32::MAX]);
        for &at in near.filter(|c| (c[2] as f32 - eye[2]).abs() < far && block::combs(world.get_block(c[0], c[1], c[2])).is_some()) {
            let home = at.map(|v| v as f32 + 0.5);
            let seed = dice(world.seed, at[0], at[2], at[1] as u32);
            // Some hang around the entrance, the others have a flower each.
            out.push(Swarm { kind: Kind::Bees, pos: home, to: home, count: 3, seed });
            for (i, f) in bees::flowers(world, at).into_iter().enumerate().take((8.0 * share) as usize) {
                out.push(Swarm { kind: Kind::Bees, pos: home, to: add([0.5, 0.45, 0.5], f.map(|v| v as f32)), count: 1, seed: seed.wrapping_add(i as u32 * 7919) });
            }
        }
    }
    out
}

/// Moths at the lights, one swarm for each.
pub fn moths<'a>(lights: impl Iterator<Item = &'a V3>, eye: V3, far: f32, mood: &Mood) -> Vec<Swarm> {
    let share = mood.share(Kind::Moths);
    if share < 0.1 {
        return Vec::new();
    }
    let near = lights.filter(|p| length(sub(**p, eye)) < far);
    near.map(|&pos| Swarm { kind: Kind::Moths, pos, to: pos, count: (3.0 * share + 0.5) as u32, seed: dice(17, floor(pos[0]), floor(pos[2]), floor(pos[1]) as u32) }).collect()
}

/// The first flower close to a cell of the ground.
fn bloom(world: &World, [x, y, z]: Cell) -> Option<Cell> {
    let all = (-4..=4).flat_map(|dx| (-4..=4).flat_map(move |dz| (-1..=2).map(move |up| [x + dx, y + up, z + dz])));
    all.filter(|c| block::is_flower(world.get_block(c[0], c[1], c[2]))).min_by_key(|c| (c[0] - x).abs() + (c[2] - z).abs())
}

/// The edge of a wood or of water, where fireflies are.
fn edge(world: &World, [x, y, z]: Cell) -> bool {
    [(-8, 0), (8, 0), (0, -8), (0, 8), (-5, -5), (5, 5), (-5, 5), (5, -5)].iter().any(|(dx, dz)| {
        let (x, z) = (x + dx, z + dz);
        let top = world.top(x, z);
        let id = world.get_block(x, top, z);
        block::is_leaves(id) || id == block::WATER && (top - y).abs() < 6
    })
}

/// The swarm of a kind that somebody at a place could catch from.
pub fn reached(world: &World, at: V3, kind: Kind, mood: &Mood) -> Option<Swarm> {
    around(world, at, REACH, mood).into_iter().find(|s| s.kind == kind)
}

impl Swarm {
    /// Where one of them is after so many seconds. It keeps away from `eye`.
    pub fn insect(&self, i: u32, seconds: f32, eye: V3) -> Insect {
        let n = dice(self.seed, i as i32, 3, 71);
        let turn = unit(n) * core::f32::consts::TAU;
        let other = unit(dice(n, 1, 2, 72));
        // Slow curves on top of each other never look the same twice.
        let wave = |speed: f32, k: f32| sin_cos(seconds * speed + turn * k).0;
        let curve = |t: f32| -> V3 {
            let w = |speed: f32, k: f32| sin_cos((seconds + t) * speed * (0.8 + other * 0.4) + turn * k).0;
            let (wide, high, quick) = match self.kind {
                Kind::Butterflies => (2.6, 0.55, 0.55),
                Kind::Dragonflies => (4.5, 0.45, 0.8),
                Kind::Midges => (0.65, 0.6, 2.1),
                Kind::Fireflies => (3.6, 0.75, 0.24),
                Kind::Moths => (0.6, 0.4, 2.3),
                Kind::Bees => (0.35, 0.25, 3.0),
            };
            let up = w(quick * 1.3, 4.0) * 0.6 + w(quick * 3.1, 1.0) * 0.4;
            [(w(quick, 1.0) + w(quick * 2.3, 3.0) * 0.5) * wide * 0.7, up * high, (w(quick * 1.17, 2.0) + w(quick * 1.9, 5.0) * 0.5) * wide * 0.7]
        };
        let (mut pos, mut next) = (add(self.pos, curve(0.0)), add(self.pos, curve(0.05)));
        if self.kind == Kind::Bees && self.to != self.pos {
            // Out, a while at the flower, back, a while at home.
            let part = |t: f32| {
                let t = ((seconds + t) / (9.0 + other * 6.0) + unit(n)) % 1.0;
                if t < 0.5 { rise(0.05, 0.25, t) } else { 1.0 - rise(0.7, 0.92, t) }
            };
            let on = |t: f32| {
                let k = part(t);
                let lift = 4.0 * k * (1.0 - k) * 0.9;
                add(add(self.pos, scale(sub(self.to, self.pos), k)), [0.0, lift, 0.0])
            };
            pos = add(on(0.0), scale(curve(0.0), 0.35));
            next = add(on(0.05), scale(curve(0.05), 0.35));
        }
        if self.kind == Kind::Butterflies {
            let away = sub(pos, eye);
            let gap = length(away);
            if gap < SHY {
                let push = (SHY - gap) * 0.9;
                let off = add(scale(normalize([away[0], 0.0, away[2] + 0.001]), push), [0.0, push * 0.7, 0.0]);
                (pos, next) = (add(pos, off), add(next, off));
            }
        }
        let way = sub(next, pos);
        let ahead = normalize([way[0], 0.0, way[2] + 0.0001]);
        let beats = match self.kind {
            // They sail a little between the strokes.
            Kind::Butterflies => (wave(13.0 + other * 4.0, 1.0) + wave(1.7, 2.0).max(0.0) * 0.6).min(1.0),
            Kind::Moths => wave(26.0, 1.0),
            _ => wave(61.0, 1.0),
        };
        let glow = if self.kind == Kind::Fireflies { rise(0.35, 0.95, wave(0.9 + other * 0.5, 7.0)) } else { 0.0 };
        Insect { pos, ahead, wings: beats, glow }
    }
}
