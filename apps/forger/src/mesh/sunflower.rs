//! Sunflowers: a rough stalk with broad leaves and a heavy head that looks to
//! the sun. The light value of a point is also how far the wind moves it.

use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec, World};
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

/// The seeds of a ripe head, a calm dark brown.
const SEEDS: block::Id = textures::HAIR;

/// How far something moves in the wind, below the value where the shader makes
/// a blade of grass of it.
const SWAYS: f32 = 0.2;
/// The same for a whole head: it moves as the end of its stalk does, however
/// dark its parts are. `VS_TERRAIN` knows this.
const HEAD: f32 = 0.22;

/// A cut one with a short stalk, in a room without wind.
pub(super) fn cut(out: &mut Vec<f32>, foot: V3, look: V3) {
    const SEED: u32 = 0x1200_0000;
    const SIZE: f32 = 0.85;
    const TALL: f32 = 0.5;
    let mut whole = Vec::new();
    plant(&mut whole, [0.0; 3], SEED, look, 1.0);
    const POINT: usize = super::FLOATS_PER_VERTEX;
    // Its head sits on another stalk.
    let top = 1.45 + 0.6 * unit(SEED, 0);
    let (s, c) = sin_cos(unit(SEED, 8) * core::f32::consts::TAU);
    let lean = [s * 0.12 * unit(SEED, 16), top, c * 0.12 * unit(SEED, 16)];
    let still = |v: &[f32], p: V3, out: &mut Vec<f32>| {
        out.extend_from_slice(&p);
        out.extend_from_slice(&v[3..POINT - 1]);
        out.push(0.09);
    };
    let middle = add(foot, [0.03, TALL, -0.04]);
    for side in whole.chunks_exact(3 * POINT).filter(|t| t.chunks_exact(POINT).all(|v| v[1] > top - 0.3)) {
        for v in side.chunks_exact(POINT) {
            still(v, add(middle, scale(sub([v[0], v[1], v[2]], lean), SIZE)), out);
        }
    }
    let mut rest = Vec::new();
    stalk(&mut rest, foot, middle, [1.0, 0.0, 0.0]);
    stalk(&mut rest, foot, middle, [0.0, 0.0, 1.0]);
    for (up, side, long) in [(0.62f32, [0.9f32, 0.0, -0.44f32], 0.15f32), (0.74, [-0.8, 0.0, -0.6], 0.12)] {
        let from = add(foot, scale(sub(middle, foot), up));
        let beside = [side[2], 0.0, -side[0]];
        let p = |far: f32, rise: f32, wide: f32| (add(from, add(add(scale(side, long * far), scale(beside, long * wide)), [0.0, long * rise, 0.0])), 0.85);
        let leaf = [p(0.0, 0.0, 0.0), p(0.45, 0.24, 0.32), p(1.1, 0.02, 0.0), p(0.45, 0.24, -0.32)];
        let [a, b, c, d] = leaf;
        face(&mut rest, &leaf, [0.0, 1.0, 0.0], block::LEAVES, [0.3, 0.3], SWAYS);
        face(&mut rest, &[a, d, c, b], [0.0, -1.0, 0.0], block::LEAVES, [0.3, 0.3], SWAYS);
    }
    rest.chunks_exact(POINT).for_each(|v| still(v, [v[0], v[1], v[2]], out));
}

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

/// The back of petals. The sun shines through, so it is lit from the front.
fn shine(out: &mut Vec<f32>, points: &[(V3, f32)], n: V3, spot: [f32; 2]) {
    let mut back = [([0.0; 3], 0.0); 4];
    for (to, (p, light)) in back.iter_mut().zip(points) {
        *to = (*p, light * 0.84);
    }
    face(out, &back[..points.len()], n, textures::PETAL, spot, HEAD);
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
            let rise = -0.015 + 0.075 * row as f32 + 0.06 * (unit(own, 16) - 0.4);
            let tone = 0.76 + 0.08 * unit(own, 24);
            let bright = |r: f32| light(1.0) * (0.93 + 0.25 * r) * tone;
            let half = 0.2;
            let petal = [(on(turn, 0.09, 0.0), bright(0.05)), (on(turn - half, 0.16, rise * 0.7), bright(0.15)), (on(turn, long, rise), bright(0.26)), (on(turn + half, 0.16, rise * 0.7), bright(0.15))];
            let (n, spot) = (normalize(add(up, scale(sub(on(turn, 1.0, 0.0), middle), 0.2))), [0.1 + 0.7 * unit(own, 4), 0.1 + 0.7 * unit(own, 12)]);
            face(out, &petal, n, textures::PETAL, spot, HEAD);
            let [a, b, c, d] = petal;
            // From behind and from the side they show around the green.
            shine(out, &[a, d, c, b], n, spot);
        }
    }
    // The seeds: a high round cushion, dark at its rim.
    const SIDES: usize = 12;
    for i in 0..SIDES {
        let [a, b] = [i, i + 1].map(|k| k as f32 / SIDES as f32 * core::f32::consts::TAU);
        let n = |t: f32, k: f32| normalize(add(up, scale(sub(on(t, 1.0, 0.0), middle), k)));
        let l = light(1.0);
        let k = l * 0.62;
        face(out, &[(on(a, 0.114, -0.012), k * 0.55), (on(b, 0.114, -0.012), k * 0.55), (on(b, 0.085, 0.045), k), (on(a, 0.085, 0.045), k)], n(a, 2.4), SEEDS, [0.4, 0.4], HEAD);
        face(out, &[(on(a, 0.085, 0.045), k), (on(b, 0.085, 0.045), k), (on(b, 0.04, 0.062), k * 0.85), (on(a, 0.04, 0.062), k * 0.85)], n(a, 1.9), SEEDS, [0.4, 0.4], HEAD);
        face(out, &[(on(a, 0.04, 0.062), k * 0.85), (on(b, 0.04, 0.062), k * 0.85), (on(0.0, 0.0, 0.056), k * 0.6)], n(a, 1.6), SEEDS, [0.4, 0.4], HEAD);
        // Green behind, seen from the other side of the field.
        face(out, &[(on(b, 0.12, -0.006), l), (on(a, 0.12, -0.006), l), (on(a, 0.05, -0.05), l), (on(b, 0.05, -0.05), l)], scale(n(a, -0.8), -1.0), block::LEAVES, [0.5, 0.5], HEAD);
        face(out, &[(on(b, 0.05, -0.05), l), (on(a, 0.05, -0.05), l), (on(0.0, 0.0, -0.06), l)], scale(up, -1.0), block::LEAVES, [0.5, 0.5], HEAD);
    }
}

/// The same from some steps away: petals in one star, fewer leaves.
fn medium(out: &mut Vec<f32>, foot: V3, seed: u32, look: V3) {
    let tall = 1.45 + 0.6 * unit(seed, 0);
    let top = add(foot, [0.0, tall + 0.03, 0.0]);
    let will = [(unit(seed, 12) - 0.5) * 0.8, (unit(seed, 20) - 0.5) * 0.45, (unit(seed, 6) - 0.5) * 0.5];
    let up = normalize(add(look, will));
    let u = normalize(cross(up, [0.0, 1.0, 0.0]));
    let v = cross(up, u);
    stalk(out, foot, top, u);
    for i in 0..4 {
        let own = hash(seed as i32, i, 31);
        let (k, (s, c)) = (0.25 + 0.17 * i as f32, sin_cos(i as f32 * 2.4 + unit(seed, 4) * 6.0));
        let (stem, long, light) = (add(foot, [0.0, tall * k, 0.0]), 0.4 + 0.12 * unit(own, 8), 0.5 + 0.42 * k);
        let at = |far: f32, up: f32, side: f32| (add(stem, [s * far * long + c * side * long, up * long, c * far * long - s * side * long]), light);
        face(out, &[at(0.0, 0.0, 0.0), at(0.55, 0.15, 0.4), at(1.1, -0.2, 0.0), at(0.55, 0.15, -0.4)], [0.0, 1.0, 0.0], block::LEAVES, [0.3, 0.3], SWAYS);
    }
    let size = 0.82 + 0.4 * unit(seed, 2);
    let on = |turn: f32, r: f32, h: f32| {
        let (s, c) = sin_cos(turn * core::f32::consts::TAU);
        (add(top, scale(add(add(scale(u, c * r), scale(v, s * r)), scale(up, h)), size)), 0.88)
    };
    // One petal bends back, the next one forward, so that the head is never flat.
    const PETALS: usize = 16;
    for i in 0..PETALS {
        let [a, m, b] = [-0.35, 0.5, 1.35].map(|k| (i as f32 + k) / PETALS as f32);
        let tip = on(m, 0.29, if i % 2 == 0 { 0.015 } else { 0.12 });
        face(out, &[on(a, 0.11, 0.045), tip, on(b, 0.11, 0.045)], up, textures::PETAL, [0.4, 0.4], HEAD);
        shine(out, &[on(b, 0.11, 0.045), tip, on(a, 0.11, 0.045)], up, [0.4, 0.4]);
    }
    let dim = |(p, l): (V3, f32), k: f32| (p, l * k);
    for i in 0..7 {
        let [a, b] = [i, i + 1].map(|k| k as f32 / 7.0);
        let n = normalize(add(up, scale(sub(on(a, 1.0, 0.0).0, top), 0.5)));
        face(out, &[dim(on(a, 0.12, 0.03), 0.4), dim(on(b, 0.12, 0.03), 0.4), dim(on(0.0, 0.0, 0.11), 0.6)], n, SEEDS, [0.4, 0.4], HEAD);
        face(out, &[on(b, 0.13, 0.04), on(a, 0.13, 0.04), on(0.0, 0.0, -0.03)], scale(up, -1.0), block::LEAVES, [0.4, 0.4], HEAD);
    }
}

fn stalk(out: &mut Vec<f32>, foot: V3, top: V3, side: V3) {
    for side in [side, [side[2], 0.0, -side[0]]] {
        let w = scale(side, 0.02);
        for (w, n) in [(w, 1.0), (scale(w, -1.0), -1.0)] {
            face(out, &[(sub(foot, w), 0.5), (add(foot, w), 0.5), (add(top, w), 0.86), (sub(top, w), 0.86)], [side[2] * n, 0.0, -side[0] * n], block::LEAVES, [0.3, 0.3], SWAYS);
        }
    }
}

/// The same from afar: a stalk and a yellow head with a dark middle.
fn small(out: &mut Vec<f32>, foot: V3, seed: u32, look: V3) {
    let top = add(foot, [0.0, 1.45 + 0.6 * unit(seed, 0), 0.0]);
    let u = normalize(cross(look, [0.0, 1.0, 0.0]));
    let v = cross(look, u);
    stalk(out, foot, top, u);
    // Leaves on both sides, or a field would be nothing but sticks.
    let tall = top[1] - foot[1];
    for i in 0..2 {
        let (s, c) = sin_cos(unit(seed, 4) * 6.0 + i as f32 * 1.7);
        let at = |far: f32, k: f32, l: f32| (add(foot, [s * far, tall * k, c * far]), l);
        let leaf = [at(0.0, 0.2, 0.5), at(0.42, 0.34 + 0.1 * i as f32, 0.62), at(0.0, 0.86, 0.8), at(-0.42, 0.5 - 0.1 * i as f32, 0.62)];
        let [a, b, d, e] = leaf;
        face(out, &leaf, normalize([c, 0.8, -s]), block::LEAVES, [0.3, 0.3], SWAYS);
        face(out, &[a, e, d, b], normalize([-c, 0.8, s]), block::LEAVES, [0.3, 0.3], SWAYS);
    }
    // Petals like a shallow cup around a dark dome, yellow from every side.
    let at = |turn: f32, radius: f32, lift: f32, light: f32| {
        let (s, c) = sin_cos(turn * core::f32::consts::TAU);
        (add(top, add(scale(look, lift), add(scale(u, c * radius), scale(v, s * radius)))), light)
    };
    for i in 0..6 {
        let [a, m, b] = [0.0, 0.5, 1.0].map(|k| (i as f32 + k) / 6.0);
        let tip = if i % 2 == 0 { 0.13 } else { 0.02 };
        let petal = [at(0.0, 0.0, 0.04, 0.88), at(a, 0.2, 0.075, 0.88), at(m, 0.29, tip, 0.9), at(b, 0.2, 0.075, 0.88)];
        let [p, q, r, t] = petal;
        face(out, &petal, look, textures::PETAL, [0.4, 0.4], HEAD);
        shine(out, &[p, t, r, q], look, [0.4, 0.4]);
    }
    // It begins below the petals, or it would float above them.
    for i in 0..6 {
        let [a, b] = [i, i + 1].map(|k| k as f32 / 6.0);
        let n = normalize(add(look, scale(sub(at(a, 1.0, 0.0, 0.0).0, top), 0.5)));
        face(out, &[at(a, 0.11, 0.025, 0.35), at(b, 0.11, 0.025, 0.35), at(0.0, 0.0, 0.11, 0.5)], n, SEEDS, [0.4, 0.4], HEAD);
    }
}

/// The plants of a cell far away, as they stand in the evening.
pub(super) fn distant(out: &mut Vec<f32>, [x, y, z]: [i32; 3]) {
    spread([x, y, z], 2, |foot, seed| small(out, foot, seed, facing(step(18.0))));
}

/// One plant of a field.
#[derive(Clone, Copy)]
pub struct Plant {
    foot: V3,
    seed: u32,
    ripe: bool,
}

impl Plant {
    /// Whether a grown one stands within some blocks of a place.
    pub fn near(&self, at: V3, far: f32) -> bool {
        self.ripe && length(sub(self.foot, at)) < far
    }
}

/// All sunflowers of a chunk.
pub fn find(world: &World, cx: i32, cz: i32) -> Vec<Plant> {
    let Some(chunk) = world.chunks.get(&(cx, cz)).filter(|c| c.sunflowers) else { return Vec::new() };
    let ground = super::ground::Ground::new(world, cx, cz);
    let mut all = Vec::new();
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        for y in 1..=chunk.max_y {
            let id = chunk.get(x, y, z);
            if matches!(id, block::SUNFLOWER | block::SPROUT) {
                let at = [cx * 16 + x as i32, y as i32, cz * 16 + z as i32];
                let ripe = id == block::SUNFLOWER;
                let many = if !ripe { 1 } else if world.blooming { 3 } else { 1 + (hash(at[0], 5, at[2]) % 3 > 0) as u32 };
                spread(at, many, |foot, seed| all.push(Plant { foot: [foot[0], ground.height(foot[0], at[1] - 1, foot[2]) - 0.03, foot[2]], seed, ripe }));
            }
        }
    }
    all
}

/// Draw them, with every petal for level 0 and less for 1 and 2.
pub fn draw(plants: &[Plant], look: V3, level: u8) -> Vec<f32> {
    let mut out = Vec::with_capacity(plants.len() * [660, 220, 140][level as usize] * super::FLOATS_PER_VERTEX);
    for p in plants {
        match level {
            _ if !p.ripe => plant(&mut out, p.foot, p.seed, look, 0.3),
            0 => plant(&mut out, p.foot, p.seed, look, 1.0),
            1 => medium(&mut out, p.foot, p.seed, look),
            _ => small(&mut out, p.foot, p.seed, look),
        }
    }
    out
}

/// Where the plants of a cell stand.
fn spread([x, y, z]: [i32; 3], many: u32, mut each: impl FnMut(V3, u32)) {
    let seed = hash(x, 40 + y, z);
    for i in 0..many {
        let own = hash(seed as i32, i as i32, 41);
        each([x as f32 + 0.22 + 0.56 * unit(own, 0), y as f32, z as f32 + 0.22 + 0.56 * unit(own, 8)], hash(own as i32, 1, 1));
    }
}

/// A single plant, as a thing or on its own.
pub(super) fn one(out: &mut Vec<f32>, cell: [i32; 3], ripe: f32) {
    spread(cell, 1, |foot, seed| plant(out, foot, seed, [0.25, 0.85, 0.45], ripe));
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
