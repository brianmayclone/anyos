//! Sunflowers: a rough stalk with broad leaves and a heavy head that looks to
//! the sun. The light value of a point is also how far the wind moves it.

use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::block;
use crate::math::*;

/// Steps of the heads in a day.
pub const STEPS: u32 = 120;

/// Which step the heads have at an hour.
pub fn step(hour: f32) -> u8 {
    (hour / 24.0 * STEPS as f32) as u32 as u8
}

/// Where they look to: from sunrise in the north around to sunset over the
/// lake. They rest like that until the end of the night and turn back.
pub fn facing(step: u8) -> V3 {
    let hour = step as f32 * 24.0 / STEPS as f32;
    let k = if hour < 2.0 || hour > 18.0 { 1.0 } else if hour < 6.0 { 1.0 - (hour - 2.0) / 4.0 } else { (hour - 6.0) / 12.0 };
    let (s, c) = sin_cos(k * core::f32::consts::PI);
    normalize([s, 0.32 + 0.3 * s, -c])
}

/// How far something moves in the wind, below the value where the shader makes
/// a blade of grass of it.
const SWAYS: f32 = 0.2;

/// Triangles of one material. Light is given per corner.
fn face(out: &mut Vec<f32>, points: &[(V3, f32)], n: V3, tile: block::Id, spot: [f32; 2], thin: f32) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let own = points[0].0;
    for i in 1..points.len() - 1 {
        for k in [0, i, i + 1] {
            let (p, light) = points[k];
            let away = sub(p, own);
            // The picture lies on it, small enough to stay in its tile.
            let along = |a: f32, b: f32| (a + (away[0] + away[1] * 0.7) * b).clamp(0.03, 0.97);
            let uv = (-(u0 + (u1 - u0) * along(spot[0], 0.5)), v0 + (v1 - v0) * (spot[1] + (away[2] + away[1]) * 0.5).clamp(0.03, 0.97));
            push_vertex(out, p, uv, light, n, thin);
        }
    }
}

/// A plant with its foot at a place. `ripe` is 1 for a grown one.
pub fn plant(out: &mut Vec<f32>, foot: V3, seed: u32, look: V3, ripe: f32) {
    let tall = (1.45 + 0.6 * unit(seed, 0)) * (0.28 + 0.72 * ripe);
    let (s, c) = sin_cos(unit(seed, 8) * core::f32::consts::TAU);
    let lean = [s * 0.12 * unit(seed, 16), 0.0, c * 0.12 * unit(seed, 16)];
    let at = |k: f32| add(foot, add(scale(lean, k * k), [0.0, tall * k, 0.0]));
    let light = |k: f32| 0.46 + 0.42 * k;
    let thick = 0.012 + 0.01 * ripe;
    for i in 0..3 {
        let side = |i: usize| { let (s, c) = sin_cos(i as f32 * 2.0944); [s, 0.0, c] };
        let (a, b) = (side(i), side((i + 1) % 3));
        let n = normalize(add(a, b));
        for (low, high) in [(0.0f32, 0.55f32), (0.55, 1.0)] {
            let p = |k: f32, side: V3| (add(at(k), scale(side, thick * (1.25 - 0.5 * k))), light(k));
            face(out, &[p(low, a), p(low, b), p(high, b), p(high, a)], n, block::LEAVES, [0.2, 0.3], SWAYS);
        }
    }
    // Broad leaves in a spiral, the lower ones hang.
    let leaves = if ripe < 1.0 { 3 } else { 6 };
    for i in 0..leaves {
        let own = hash(seed as i32, i, 31);
        let k = 0.2 + 0.62 * (i as f32 + 0.5 * unit(own, 0)) / leaves as f32;
        let (s, c) = sin_cos(i as f32 * 2.4 + unit(seed, 4) * 6.0);
        let (out_of, side) = ([s, 0.0, c], [c, 0.0, -s]);
        let long = (0.36 + 0.15 * unit(own, 8)) * (1.15 - 0.45 * k) * (0.5 + 0.5 * ripe);
        let wide = long * 0.44;
        let stem = at(k);
        let point = |far: f32, up: f32, beside: f32| (add(stem, add(add(scale(out_of, long * far), scale(side, wide * beside)), [0.0, long * up, 0.0])), light(k) + 0.1 * far);
        let droop = 0.3 - 0.25 * k;
        let n = normalize(add([0.0, 1.0, 0.0], scale(out_of, 0.25)));
        let spot = [0.15 + 0.6 * unit(own, 16), 0.15 + 0.6 * unit(own, 24)];
        for half in [-1.0f32, 1.0] {
            let n = normalize(add(n, scale(side, -0.35 * half)));
            face(out, &[point(0.0, 0.0, 0.0), point(0.42, 0.22, half), point(0.75, 0.16 - droop * 0.5, half * 0.72), point(1.12, -droop, 0.0), point(0.5, 0.15, 0.0)], n, block::LEAVES, spot, SWAYS);
        }
    }
    let top = at(1.0);
    if ripe < 1.0 {
        // A closed bud.
        for i in 0..4 {
            let (s, c) = sin_cos(i as f32 * core::f32::consts::FRAC_PI_2);
            let p = |r: f32, y: f32| (add(top, [s * r + c * r, y, c * r - s * r]), light(1.0));
            let q = |r: f32, y: f32| (add(top, [s * r - c * r, y, c * r + s * r]), light(1.0));
            face(out, &[p(0.02, -0.01), p(0.032, 0.04), (add(top, [0.0, 0.09, 0.0]), light(1.0)), q(0.032, 0.04), q(0.02, -0.01)], [s, 0.4, c], block::LEAVES, [0.4, 0.4], SWAYS);
        }
        return;
    }
    // Every head has a will of its own, but only a little.
    let will = [(unit(seed, 12) - 0.5) * 0.8, (unit(seed, 20) - 0.5) * 0.45, (unit(seed, 6) - 0.5) * 0.5];
    let up = normalize(add(look, will));
    let u = normalize(cross(up, if up[1].abs() > 0.95 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let v = cross(up, u);
    let size = 0.82 + 0.4 * unit(seed, 2);
    let middle = add(top, add(scale(up, 0.045), [0.0, 0.03, 0.0]));
    let on = |turn: f32, r: f32, h: f32| {
        let (s, c) = sin_cos(turn);
        add(middle, add(add(scale(u, c * r * size), scale(v, s * r * size)), scale(up, h * size)))
    };
    const PETALS: usize = 14;
    for row in 0..2 {
        for i in 0..PETALS {
            let own = hash(seed as i32, (i + row * 40) as i32, 33);
            let turn = (i as f32 + row as f32 * 0.5 + 0.3 * (unit(own, 0) - 0.5)) / PETALS as f32 * core::f32::consts::TAU;
            let long = 0.245 + 0.035 * unit(own, 8) - 0.025 * row as f32;
            let rise = 0.012 + 0.022 * row as f32 + 0.05 * (unit(own, 16) - 0.4);
            let tone = 0.86 + 0.08 * unit(own, 24);
            let bright = |r: f32| light(1.0) * (0.93 + 0.25 * r) * tone;
            let half = 0.2;
            let petal = [(on(turn, 0.09, 0.0), bright(0.05)), (on(turn - half, 0.16, rise * 0.7), bright(0.15)), (on(turn, long, rise), bright(0.26)), (on(turn + half, 0.16, rise * 0.7), bright(0.15))];
            let (n, spot) = (normalize(add(up, scale(sub(on(turn, 1.0, 0.0), middle), 0.2))), [0.1 + 0.7 * unit(own, 4), 0.1 + 0.7 * unit(own, 12)]);
            face(out, &petal, n, textures::PETAL, spot, SWAYS);
            if row == 0 {
                // From behind they show around the green.
                let [a, b, c, d] = petal;
                face(out, &[a, d, c, b], scale(n, -1.0), textures::PETAL, spot, SWAYS);
            }
        }
    }
    // The seeds: a dark cushion with a lighter ring.
    const SIDES: usize = 8;
    for i in 0..SIDES {
        let [a, b] = [i, i + 1].map(|k| k as f32 / SIDES as f32 * core::f32::consts::TAU);
        let n = |t: f32, k: f32| normalize(add(up, scale(sub(on(t, 1.0, 0.0), middle), k)));
        let l = light(1.0);
        face(out, &[(on(a, 0.108, 0.012), l), (on(b, 0.108, 0.012), l), (on(b, 0.066, 0.034), l), (on(a, 0.066, 0.034), l)], n(a, 0.5), textures::DARK, [0.3, 0.5], SWAYS);
        face(out, &[(on(a, 0.066, 0.034), l), (on(b, 0.066, 0.034), l), (on(0.0, 0.0, 0.024), l)], up, textures::HAIR, [0.6, 0.2], SWAYS);
        // Green behind, seen from the other side of the field.
        face(out, &[(on(b, 0.12, -0.006), l), (on(a, 0.12, -0.006), l), (on(a, 0.05, -0.05), l), (on(b, 0.05, -0.05), l)], scale(n(a, -0.8), -1.0), block::LEAVES, [0.5, 0.5], SWAYS);
    }
}

/// The same from afar: a stalk and a yellow head with a dark middle.
fn small(out: &mut Vec<f32>, foot: V3, seed: u32, look: V3) {
    let top = add(foot, [0.0, 1.45 + 0.6 * unit(seed, 0), 0.0]);
    let u = normalize(cross(look, [0.0, 1.0, 0.0]));
    let v = cross(look, u);
    for side in [u, [u[2], 0.0, -u[0]]] {
        let w = scale(side, 0.03);
        face(out, &[(sub(foot, w), 0.5), (add(foot, w), 0.5), (add(top, w), 0.8), (sub(top, w), 0.8)], look, block::LEAVES, [0.3, 0.3], SWAYS);
    }
    for (radius, lift, tile, n) in [(0.24, 0.05, textures::PETAL, look), (0.11, 0.08, textures::HAIR, look), (0.2, 0.03, block::LEAVES, scale(look, -1.0))] {
        let ring: [(V3, f32); 6] = core::array::from_fn(|i| {
            let (s, c) = sin_cos(i as f32 * core::f32::consts::FRAC_PI_3 * if radius == 0.2 { -1.0 } else { 1.0 });
            (add(top, add(scale(look, lift), add(scale(u, c * radius), scale(v, s * radius)))), 0.88)
        });
        face(out, &ring, n, tile, [0.4, 0.4], SWAYS);
    }
}

/// The plants of a cell far away.
pub(super) fn distant(out: &mut Vec<f32>, [x, y, z]: [i32; 3], look: V3) {
    small(out, [x as f32 + 0.5, y as f32, z as f32 + 0.5], hash(x, 40 + y, z), look);
}

/// The plants of a cell.
pub(super) fn cell(out: &mut Vec<f32>, [x, y, z]: [i32; 3], look: V3, many: u32, ripe: f32, ground: &dyn Fn(f32, f32) -> f32) {
    let seed = hash(x, 40 + y, z);
    for i in 0..many {
        let own = hash(seed as i32, i as i32, 41);
        let (cx, cz) = (x as f32 + 0.22 + 0.56 * unit(own, 0), z as f32 + 0.22 + 0.56 * unit(own, 8));
        plant(out, [cx, ground(cx, cz) - 0.03, cz], hash(own as i32, 1, 1), look, ripe);
    }
}

/// Some seeds, as a thing.
pub(super) fn seeds(out: &mut Vec<f32>) {
    for i in 0..9 {
        let own = hash(i, 3, 51);
        let (s, c) = sin_cos(i as f32 * 2.4);
        let far = 0.12 * sqrt(i as f32);
        let middle = [0.5 + s * far, 0.05 + 0.03 * unit(own, 0), 0.5 + c * far];
        let (s, c) = sin_cos(unit(own, 8) * 6.0);
        let (long, wide) = ([s * 0.1, 0.0, c * 0.1], [c * 0.045, 0.0, -s * 0.045]);
        for (part, tile) in [(1.0f32, textures::DARK), (0.35, textures::WOOL)] {
            let up = [0.0, if part < 1.0 { 0.034 } else { 0.03 }, 0.0];
            for half in [-1.0f32, 1.0] {
                let side = scale(wide, half * part);
                let p = [add(middle, long), add(middle, side), sub(middle, long), add(middle, up)];
                face(out, &[(p[3], 1.0), (p[0], 0.9), (p[1], 0.85), (p[2], 0.9)], normalize(add([0.0, 1.0, 0.0], scale(side, 9.0))), tile, [0.5, 0.5], 0.0);
            }
        }
    }
}
