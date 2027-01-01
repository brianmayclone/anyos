//! Now and then a flange of the steam pipes does not hold quite tight: a thin
//! jet hisses out of it for a few seconds. That is only to be seen, no steam
//! is lost. It needs no memory, everything follows from place and time.

use alloc::vec::Vec;

use super::ground::PIPE_HEIGHT;
use super::models::Looker;
use super::sprites::{Face, Sprites};
use crate::math::*;
use crate::rules::island::{index, inside, place, BURIED, PIPE};
use crate::rules::World;

/// A flange gets its chance once in so many seconds.
const ROUND: f32 = 24.0;
/// One of so many uses it.
const RARE: u32 = 14;
/// Seconds from the flange until a puff is gone, and how many there are.
const LIFE: f32 = 1.3;
const PUFFS: usize = 20;
/// Larger pixels do not show it.
const COARSE: f32 = 0.045;

pub struct Leak {
    pub at: V3,
    /// Away from the pipe, to one of its sides.
    pub out: V3,
    /// Seconds since it began, and how long it blows.
    pub since: f32,
    pub lasts: f32,
    seed: u32,
}

fn piped(world: &World, x: i32, y: i32) -> bool {
    inside(x, y) && world.field(x, y).above & (PIPE | BURIED) == PIPE
}

/// Whether there is steam in the pipe above this field: the first machine
/// along it that belongs to a net knows.
fn hot(world: &World, x: i32, y: i32) -> bool {
    let mut seen = alloc::vec![index(x, y)];
    let mut next = 0;
    while let Some(&i) = seen.get(next) {
        next += 1;
        let [x, y] = place(i);
        for side in 0..4 {
            let [a, b] = World::neighbour(x, y, side);
            if !inside(a, b) {
                continue;
            }
            let net = world.field(a, b).building.checked_sub(1).and_then(|n| world.net_of(n, false));
            if let Some(net) = net {
                return net.supply > 0;
            }
            if piped(world, a, b) && !seen.contains(&index(a, b)) {
                seen.push(index(a, b));
            }
        }
    }
    false
}

/// All flanges that leak at this time.
pub fn leaks(world: &World, t: f32) -> Vec<Leak> {
    let mut list = Vec::new();
    for (i, _) in world.fields.iter().enumerate().filter(|(_, f)| f.above & (PIPE | BURIED) == PIPE) {
        let [x, y] = place(i);
        // Every seam belongs to two fields, the first one counts it.
        for side in 0..2u8 {
            let [a, b] = World::neighbour(x, y, side);
            if !piped(world, a, b) {
                continue;
            }
            let own = hash2(x, y, 0x57EA + u32::from(side));
            let run = t / ROUND + unit(own);
            let seed = hash(own ^ floor(run) as i32 as u32);
            let lasts = 2.0 + 3.5 * unit(hash(seed ^ 1));
            let since = fract(run) * ROUND;
            if seed % RARE != 0 || since > lasts + LIFE || !hot(world, x, y) {
                continue;
            }
            let (dx, dz) = ((a - x) as f32, (b - y) as f32);
            let [m, gx, gz] = world.plane(x, y);
            let way = if seed & 64 == 0 { 1.0 } else { -1.0 };
            list.push(Leak {
                at: [x as f32 + 0.5 + dx * 0.5, PIPE_HEIGHT + m + (gx * dx + gz * dz) * 0.5, y as f32 + 0.5 + dz * 0.5],
                out: normalize([-dz * way, 0.35 + 0.9 * unit(hash(seed ^ 2)), dx * way]),
                since, lasts, seed,
            });
        }
    }
    list
}

/// A jet that is fast and thin at the flange, then slows down, spreads and rises.
pub(super) fn draw(world: &World, by: &Looker, smoke: &mut Sprites, face: Face, t: f32, light: V3) {
    for l in leaks(world, t) {
        if by.dot(l.at, 1.0).is_none_or(|dot| dot > COARSE) {
            continue;
        }
        for i in 0..PUFFS {
            let run = l.since / LIFE + i as f32 / PUFFS as f32;
            let age = fract(run);
            let born = l.since - age * LIFE;
            if !(0.0..l.lasts).contains(&born) {
                continue;
            }
            let h = hash(l.seed ^ (floor(run) as i32 as u32) << 8 ^ i as u32);
            let far = 0.06 + 0.66 * (1.0 - (1.0 - age) * (1.0 - age));
            let (a, b) = ((unit(h) - 0.5) * 0.3 * age, (unit(hash(h)) - 0.5) * 0.3 * age);
            let p = add(l.at, [l.out[0] * far + a + age * age * 0.25, l.out[1] * far + age * age * 0.45, l.out[2] * far + b + age * age * 0.12]);
            // It swells at the beginning and dies away at the end.
            let force = smooth(0.0, 0.4, born) * (1.0 - 0.7 * smooth(l.lasts * 0.6, l.lasts, born));
            smoke.puff(face, p, 0.17 + 0.42 * age, h, [light[0], light[1], light[2], 0.85 * (1.0 - age) * force]);
        }
    }
}
