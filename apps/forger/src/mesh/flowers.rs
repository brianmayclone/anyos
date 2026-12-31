//! Wild flowers: stalks with leaves, and a head for every kind.

use super::crops::blade;
use super::vegetation::{hash, unit};
use super::{block, textures, Vec};
use crate::math::*;

/// The shape of a head.
enum Head {
    /// Petals around a middle: how many, how long, how wide, how far they
    /// stand up, and the size of the middle.
    Star(usize, f32, f32, f32, f32),
    /// Petals that close to a cup.
    Cup,
    /// Small blossoms along the upper part of the stalk.
    Spike(usize, f32),
    /// Bells that hang on one side.
    Bells(usize, f32),
    /// A flat bunch of round buttons.
    Buttons,
    /// Three petals stand, three hang.
    Iris,
}

struct Look {
    head: Head,
    /// Height, and stalks in a cell.
    tall: f32,
    stalks: u32,
    heart: block::Id,
    /// Length and width of its leaves, how many, and where the last one is.
    leaf: [f32; 2],
    leaves: usize,
    up: f32,
}

const GOLD: block::Id = textures::SHIRT + 2;

fn look(id: block::Id) -> Look {
    let of = |head, tall, stalks, heart, leaf, leaves, up| Look { head, tall, stalks, heart, leaf, leaves, up };
    match id {
        block::POPPY => of(Head::Star(5, 0.095, 0.075, 0.55, 0.026), 0.5, 3, textures::DARK, [0.13, 0.014], 4, 0.4),
        block::CORNFLOWER => of(Head::Star(9, 0.075, 0.02, 0.45, 0.022), 0.52, 3, block::WOOLS + block::VIOLET, [0.16, 0.009], 5, 0.7),
        block::DANDELION => of(Head::Star(16, 0.06, 0.013, 0.35, 0.03), 0.2, 4, GOLD, [0.17, 0.02], 5, 0.02),
        block::DAISY => of(Head::Star(12, 0.062, 0.014, 0.1, 0.025), 0.26, 5, GOLD, [0.1, 0.016], 4, 0.05),
        block::LAVENDER => of(Head::Spike(9, 0.4), 0.5, 7, block::GRASS, [0.14, 0.007], 5, 0.25),
        block::MARIGOLD => of(Head::Star(15, 0.07, 0.019, 0.4, 0.032), 0.34, 3, textures::HAIR, [0.12, 0.022], 5, 0.7),
        block::FOXGLOVE => of(Head::Bells(11, 0.055), 0.95, 2, block::GRASS, [0.22, 0.04], 6, 0.3),
        block::SUNFLOWER => of(Head::Star(18, 0.13, 0.03, 0.12, 0.095), 1.32, 1, textures::HAIR, [0.26, 0.08], 6, 0.8),
        block::HEATHER => of(Head::Spike(7, 0.55), 0.3, 11, block::GRASS, [0.05, 0.006], 5, 0.4),
        block::EDELWEISS => of(Head::Star(8, 0.068, 0.017, 0.08, 0.02), 0.17, 4, GOLD, [0.09, 0.012], 4, 0.3),
        block::BELLFLOWER => of(Head::Bells(5, 0.05), 0.46, 3, block::GRASS, [0.11, 0.016], 5, 0.5),
        block::TULIP => of(Head::Cup, 0.4, 3, block::GRASS, [0.26, 0.026], 3, 0.02),
        block::IRIS => of(Head::Iris, 0.62, 3, GOLD, [0.42, 0.018], 4, 0.02),
        _ => of(Head::Buttons, 0.55, 3, GOLD, [0.14, 0.018], 6, 0.75),
    }
}

/// Flowers of a cell. `ground` tells how high it is at a place.
pub fn flower(out: &mut Vec<f32>, [x, y, z]: [i32; 3], id: block::Id, ground: &dyn Fn(f32, f32) -> f32) {
    let look = look(id);
    let seed = hash(x, y, z);
    for i in 0..look.stalks {
        let own = hash(seed as i32, i as i32, 11);
        // They stand in a loose bunch.
        let far = if look.stalks == 1 { 0.08 } else { 0.1 + 0.2 * unit(own, 0) };
        let (s, c) = sin_cos((i as f32 + unit(own, 8) * 0.7) / look.stalks as f32 * core::f32::consts::TAU + unit(seed, 0) * 6.0);
        let (cx, cz) = (x as f32 + 0.5 + c * far, z as f32 + 0.5 + s * far);
        stalk(out, [cx, ground(cx, cz) - 0.01, cz], [c, s], own, id, &look);
    }
}

/// A block of land full of flowers. Of each kind many stand together, with a
/// few others among them.
pub fn meadow(out: &mut Vec<f32>, [x, y, z]: [i32; 3], ground: &dyn Fn(f32, f32) -> f32) {
    const KINDS: [block::Id; 8] = [block::DAISY, block::TULIP, block::DAISY, block::CORNFLOWER, block::DANDELION, block::DAISY, block::POPPY, block::BELLFLOWER];
    for i in 0..7 {
        let own = hash(x * 7 + i, y, z);
        // Borders between the patches are not straight.
        let (a, b) = (unit(own, 0), unit(own, 8));
        let near = |v: i32, k: f32| floor((v as f32 + k * 3.0) / 3.5);
        let kind = if own >> 27 < 9 { own >> 5 } else { hash(near(x, a), 6, near(z, b)) >> 3 };
        let id = KINDS[kind as usize % KINDS.len()];
        let (cx, cz) = (x as f32 + (i % 3) as f32 / 3.0 + a * 0.33, z as f32 + (i / 3) as f32 / 3.0 + b * 0.33);
        let (s, c) = sin_cos(unit(own, 16) * core::f32::consts::TAU);
        stalk(out, [cx, ground(cx, cz) - 0.01, cz], [c, s], own, id, &look(id));
    }
}

fn stalk(out: &mut Vec<f32>, foot: V3, [dx, dz]: [f32; 2], own: u32, id: block::Id, look: &Look) {
    let tall = look.tall * (0.78 + 0.34 * unit(own, 16));
    let lean = tall * (0.06 + 0.16 * unit(own, 4));
    let at = |k: f32| add(foot, [dx * lean * k * k, tall * k, dz * lean * k * k]);
    let thick = 0.006 + 0.008 * look.tall;
    let light = |k: f32| 0.5 + 0.5 * k;
    for side in [[dz, 0.0, -dx], [dx, 0.0, dz]] {
        blade(out, at(0.0), at(0.5), side, [thick, thick * 0.85], [light(0.0), light(0.5)], block::GRASS);
        blade(out, at(0.5), at(1.0), side, [thick * 0.85, thick * 0.6], [light(0.5), light(1.0)], block::GRASS);
    }
    for i in 0..look.leaves {
        let k = look.up * (i as f32 + 0.4) / look.leaves as f32;
        let (s, c) = sin_cos(i as f32 * 2.4 + unit(own, 12) * 6.0);
        let [long, wide] = look.leaf;
        let long = long * (0.75 + 0.4 * unit(own, i as u32 * 3));
        // Leaves at the foot of a tulip or an iris stand up.
        let steep = if look.up < 0.03 && long > 0.2 { 0.9 } else { 0.42 };
        let (a, side) = (at(k), [s, 0.0, -c]);
        let b = add(a, [c * long * 0.5, long * steep, s * long * 0.5]);
        let e = add(b, [c * long * 0.5, long * (steep * 0.6 - 0.25), s * long * 0.5]);
        blade(out, a, b, side, [wide * 0.4, wide], [light(k) * 0.9, light(k) + 0.1], block::GRASS);
        blade(out, b, e, side, [wide, 0.002], [light(k) + 0.1, light(k) + 0.25], block::GRASS);
    }
    let petal = block::WOOLS + block::flower_dye(id);
    let turn = unit(own, 20) * 6.0;
    let top = at(1.0);
    match look.head {
        Head::Star(n, long, wide, rise, heart) => {
            // Heads look to the sky and a little to the side they lean to.
            let tilt = if id == block::SUNFLOWER { 1.1 } else { 0.35 };
            let up = normalize([dx * tilt, 1.0, dz * tilt]);
            let u = normalize(cross(up, [dz, 0.0, -dx]));
            star(out, top, [u, cross(up, u), up], turn, (n, long, wide, rise), petal);
            disc(out, add(top, scale(up, 0.012)), up, u, heart, look.heart);
            if matches!(id, block::DANDELION | block::MARIGOLD | block::CORNFLOWER) {
                star(out, add(top, scale(up, 0.008)), [u, cross(up, u), up], turn + 0.3, (n * 2 / 3, long * 0.66, wide, rise + 0.7), petal);
            }
        }
        Head::Cup => {
            for i in 0..6 {
                let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / 6.0 + turn);
                let r = if i % 2 == 0 { 0.052 } else { 0.044 };
                let (a, b, e) = (top, add(top, [c * r, 0.05, s * r]), add(top, [c * r * 0.75, 0.13, s * r * 0.75]));
                blade(out, a, b, [s, 0.0, -c], [0.008, 0.034], [0.75, 0.95], petal);
                blade(out, b, e, [s, 0.0, -c], [0.034, 0.006], [0.95, 1.15], petal);
            }
        }
        Head::Spike(n, part) => {
            for i in 0..n {
                let k = 1.0 - part * (1.0 - i as f32 / n as f32);
                let r = 0.02 * (1.25 - (i as f32 / n as f32) * 0.8);
                let (s, c) = sin_cos(i as f32 * 2.4 + turn);
                for (s, c) in [(s, c), (-s, -c), (c, -s)] {
                    let a = at(k);
                    blade(out, a, add(a, [c * r * 1.3, r * 1.1, s * r * 1.3]), [s, 0.0, -c], [r * 0.3, r * 0.75], [0.8, 1.05], petal);
                }
            }
        }
        Head::Bells(n, size) => {
            for i in 0..n {
                let part = i as f32 / n as f32;
                let k = 0.42 + 0.56 * part;
                let size = size * (1.15 - 0.6 * part);
                let (s, c) = sin_cos(turn + (i % 3) as f32 * 0.8 + if id == block::BELLFLOWER { i as f32 * 2.1 } else { 0.0 });
                let a = add(at(k), [c * 0.015, 0.0, s * 0.015]);
                let way = [c * size * 0.8, -size * 0.95, s * size * 0.8];
                let e = add(a, way);
                // Three sides of a bell that gets wider.
                let side = [s, 0.0, -c];
                let over = normalize(cross(way, side));
                for side in [side, add(scale(side, 0.5), scale(over, 0.86)), add(scale(side, 0.5), scale(over, -0.86))] {
                    blade(out, a, e, side, [size * 0.18, size * 0.46], [0.8, 1.05], petal);
                }
            }
        }
        Head::Buttons => {
            for i in 0..8 {
                let (s, c) = sin_cos(i as f32 * 2.4 + turn);
                let r = 0.075 * sqrt((i as f32 + 0.3) / 8.0);
                let to = add(top, [c * r, 0.05 - r * 0.25, s * r]);
                blade(out, at(0.86), to, [s, 0.0, -c], [0.003, 0.003], [0.8, 0.9], block::GRASS);
                disc(out, to, [0.0, 1.0, 0.0], [c, 0.0, s], 0.022, petal);
            }
        }
        Head::Iris => {
            for i in 0..6 {
                let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / 6.0 + turn);
                let hangs = i % 2 == 0;
                let (r, h) = if hangs { (0.075, 0.03) } else { (0.035, 0.07) };
                let b = add(top, [c * r, h, s * r]);
                let e = if hangs { add(b, [c * 0.03, -0.075, s * 0.03]) } else { add(b, [-c * 0.02, 0.055, -s * 0.02]) };
                blade(out, top, b, [s, 0.0, -c], [0.006, 0.03], [0.8, 1.0], petal);
                blade(out, b, e, [s, 0.0, -c], [0.03, 0.008], [1.0, 1.1], petal);
                if hangs {
                    blade(out, add(top, [0.0, 0.006, 0.0]), add(b, [0.0, 0.006, 0.0]), [s, 0.0, -c], [0.003, 0.009], [0.9, 1.05], look.heart);
                }
            }
        }
    }
}

/// Petals around a point. The axes are two of its plane and its direction.
pub(super) fn star(out: &mut Vec<f32>, middle: V3, [u, v, up]: [V3; 3], turn: f32, (n, long, wide, rise): (usize, f32, f32, f32), tile: block::Id) {
    for i in 0..n {
        let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / n as f32 + turn);
        let away = add(scale(u, c), scale(v, s));
        let side = add(scale(u, -s), scale(v, c));
        let b = add(middle, add(scale(away, long * 0.6), scale(up, long * rise * 0.7)));
        let e = add(middle, add(scale(away, long), scale(up, long * rise * 0.75)));
        blade(out, middle, b, side, [wide * 0.3, wide * 0.5], [0.8, 1.0], tile);
        blade(out, b, e, side, [wide * 0.5, wide * 0.16], [1.0, 1.12], tile);
    }
}

/// A small dome of three blades across each other.
fn disc(out: &mut Vec<f32>, middle: V3, up: V3, u: V3, radius: f32, tile: block::Id) {
    let v = cross(up, u);
    for i in 0..3 {
        let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / 6.0);
        let (way, side) = (add(scale(u, c), scale(v, s)), add(scale(u, -s), scale(v, c)));
        let (a, b, top) = (add(middle, scale(way, -radius)), add(middle, scale(way, radius)), add(middle, scale(up, radius * 0.35)));
        blade(out, a, top, side, [radius * 0.5, radius * 0.55], [0.9, 1.05], tile);
        blade(out, top, b, side, [radius * 0.55, radius * 0.5], [1.05, 0.9], tile);
    }
}
