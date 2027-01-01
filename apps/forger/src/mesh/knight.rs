//! Somebody in armour: plates of steel over mail, leather and brass.

use super::castle::cube;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec, FLOATS_PER_VERTEX};
use crate::block::{self, *};
use crate::math::*;

const TAU: f32 = core::f32::consts::TAU;
const UP: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const STEEL: block::Id = textures::METAL;
pub(super) const BRASS: block::Id = SANDSTONE;
const LEATHER: block::Id = textures::HAIR;
/// Small rings, dark and close together.
const MAIL: block::Id = textures::TROUSERS;
/// Bare metal in a room, see FS_TERRAIN.
pub(super) const SHINE: f32 = -1.3;

/// Size and breadth, and what is special.
pub(super) struct Knight {
    pub name: &'static str,
    pub tall: f32,
    pub wide: f32,
    pub belly: f32,
    pub cape: Option<block::Id>,
    pub crown: bool,
    pub plume: Option<block::Id>,
}

/// Puts one up: where the feet are, turned from the south to the east, and how
/// much larger than life.
pub(super) fn stand(out: &mut Vec<f32>, at: V3, turn: f32, size: f32, who: &Knight) {
    let mut own = Vec::new();
    knight(&mut own, [0.0; 3], who);
    for v in own.chunks_exact_mut(FLOATS_PER_VERTEX) {
        let p = place(at, turn, size, [v[0], v[1], v[2]]);
        let n = place([0.0; 3], turn, 1.0, [v[6], v[7], v[8]]);
        v[..3].copy_from_slice(&p);
        v[6..9].copy_from_slice(&n);
    }
    out.append(&mut own);
}

pub(super) fn place(at: V3, turn: f32, size: f32, [x, y, z]: V3) -> V3 {
    let (s, c) = sin_cos(turn);
    add(at, scale([x * c + z * s, y, z * c - x * s], size))
}

/// One ring of a body: its middle and two half axes.
pub(super) type Ring = (V3, V3, V3);

/// A closed body around rings. Polished metal has a value below zero.
pub(super) fn hull(out: &mut Vec<f32>, rings: &[Ring], tile: block::Id, polish: f32) {
    const SIDES: usize = 16;
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let at = |r: &Ring, i: usize| { let (s, c) = sin_cos(i as f32 / SIDES as f32 * TAU); add(r.0, add(scale(r.1, c), scale(r.2, s))) };
    let normal = |k: usize, i: usize| {
        let (low, high) = (rings[k.saturating_sub(1)], rings[(k + 1).min(rings.len() - 1)]);
        let (s, c) = sin_cos(i as f32 / SIDES as f32 * TAU);
        let round = add(scale(rings[k].1, -s), scale(rings[k].2, c));
        let along = sub(at(&high, i), at(&low, i));
        let n = cross(round, along);
        let away = sub(at(&rings[k], i), rings[k].0);
        let ahead = sub(high.0, low.0);
        let n = if length(n) < 1e-7 { if k == 0 { scale(ahead, -1.0) } else { ahead } } else { n };
        let n = normalize(n);
        if length(away) > 1e-3 && dot(n, away) < 0.0 { scale(n, -1.0) } else { n }
    };
    let mut far = 0.0;
    for k in 0..rings.len() - 1 {
        let long = length(sub(rings[k + 1].0, rings[k].0));
        for i in 0..SIDES {
            let corners = [(k, i, far), (k, i + 1, far), (k + 1, i + 1, far + long), (k + 1, i, far + long)];
            let p = corners.map(|(k, i, y)| {
                let (u, v) = skin(tile, i as f32 / SIDES as f32, y);
                (at(&rings[k], i), normal(k, i), (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v))
            });
            let faces = dot(cross(sub(p[1].0, p[0].0), sub(p[2].0, p[0].0)), add(p[0].1, p[2].1));
            for i in if faces >= 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                push_vertex(out, p[i].0, p[i].2, 0.92, p[i].1, polish);
            }
        }
        far += long;
    }
}

/// Rings around an upright body: height, half breadth, half depth, and how far
/// to the front.
fn upright(foot: V3, x: f32, rings: &[[f32; 4]]) -> Vec<Ring> {
    rings.iter().map(|&[y, a, b, z]| (add(foot, [x, y, z]), [a, 0.0, 0.0], [0.0, 0.0, b])).collect()
}

/// A limb from place to place with a radius at each.
pub(super) fn limb(out: &mut Vec<f32>, points: &[(V3, f32)], tile: block::Id) {
    let last = points.len() - 1;
    let rings: Vec<Ring> = points.iter().enumerate().map(|(i, &(p, r))| {
        let way = normalize(sub(points[(i + 1).min(last)].0, points[i.saturating_sub(1)].0));
        let side = normalize(cross(way, if way[1].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] }));
        (p, scale(side, r), scale(cross(way, side), r))
    }).collect();
    hull(out, &rings, tile, if matches!(tile, STEEL | BRASS | MAIL) { SHINE } else { 0.0 });
}

/// Place on the tile: around a body from 0 to 1 and along it in metres.
fn skin(tile: block::Id, around: f32, along: f32) -> (f32, f32) {
    // There and back, so the ends meet.
    let turn = |x: f32| 1.0 - ((x - floor(x) as f32) * 2.0 - 1.0).abs();
    match tile {
        // Between two seams of the plates.
        STEEL => (0.55 + 0.4 * turn(around), 0.55 + 0.4 * turn(along * 1.1)),
        BRASS => (0.4 + 0.06 * turn(around), 0.4 + 0.06 * turn(along)),
        _ => (0.05 + 0.9 * turn(around), 0.05 + 0.9 * turn(along * 1.2)),
    }
}

/// The round head of a rivet.
fn rivet(out: &mut Vec<f32>, at: V3, look: V3, r: f32) {
    let side = normalize(cross(look, if look[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let over = cross(side, look);
    let (u0, v0, u1, v1) = textures::block_uv(BRASS);
    let uv = (-(u0 + (u1 - u0) * 0.43), v0 + (v1 - v0) * 0.43);
    let on = |i: usize| { let (s, c) = sin_cos(i as f32 / 6.0 * TAU); add(scale(side, c), scale(over, s)) };
    for i in 0..6 {
        let (a, b) = (on(i), on(i + 1));
        let p = [(add(at, scale(a, r)), a), (add(at, scale(look, r * 0.8)), look), (add(at, scale(b, r)), b)];
        let faces = dot(cross(sub(p[1].0, p[0].0), sub(p[2].0, p[0].0)), look) > 0.0;
        for i in if faces { [0, 1, 2] } else { [0, 2, 1] } {
            push_vertex(out, p[i].0, uv, 0.95, normalize(add(p[i].1, look)), SHINE);
        }
    }
}

fn knight(out: &mut Vec<f32>, foot: V3, k: &Knight) {
    let t = k.tall;
    let w = k.wide * (0.5 + 0.5 * t);
    let steel = |out: &mut Vec<f32>, x: f32, rings: &[[f32; 4]]| {
        let rings: Vec<_> = rings.iter().map(|&[y, a, b, z]| [y * t, a * w, b * w, z * w]).collect();
        hull(out, &upright(foot, x * w, &rings), STEEL, SHINE);
    };
    let band = |out: &mut Vec<f32>, x: f32, y: f32, a: f32, b: f32, z: f32, high: f32| {
        let ring = |y: f32, more: f32| [y * t, (a + more) * w, (b + more) * w, z * w];
        hull(out, &upright(foot, x * w, &[ring(y - high, 0.0), ring(y - high, 0.006), ring(y + high, 0.006), ring(y + high, 0.0)]), BRASS, SHINE);
    };
    let wrap = |out: &mut Vec<f32>, x: f32, y: f32, a: f32, b: f32, z: f32, high: f32, tile: block::Id, thick: f32| {
        let ring = |y: f32, more: f32| [y * t, (a + more) * w, (b + more) * w, z * w];
        hull(out, &upright(foot, x * w, &[ring(y - high, -0.004), ring(y - high, thick), ring(y + high, thick), ring(y + high, -0.004)]), tile, 0.0);
    };
    for side in [-1.0f32, 1.0] {
        let x = side * 0.125;
        // The shoe is made of plates that lie over each other.
        let shoe = |z: f32, a: f32, h: f32| (add(foot, [(x + side * z * 0.12) * w, h * t, z * w]), [a * w, 0.0, 0.0], [0.0, h * t, 0.0]);
        hull(out, &[shoe(-0.1, 0.0, 0.03), shoe(-0.095, 0.042, 0.04), shoe(-0.03, 0.06, 0.062), shoe(0.06, 0.063, 0.052), shoe(0.15, 0.054, 0.036), shoe(0.215, 0.03, 0.022), shoe(0.245, 0.0, 0.016)], STEEL, SHINE);
        for i in 0..4 {
            let z = 0.045 + i as f32 * 0.042;
            let h = 0.058 - i as f32 * 0.0065;
            hull(out, &[shoe(z, 0.062, h), shoe(z, 0.066 - i as f32 * 0.003, h + 0.004), shoe(z + 0.012, 0.064 - i as f32 * 0.003, h + 0.001)], STEEL, SHINE);
        }
        steel(out, x, &[[0.08, 0.052, 0.06, -0.02], [0.14, 0.05, 0.056, -0.02], [0.26, 0.068, 0.078, -0.026], [0.36, 0.072, 0.08, -0.024], [0.45, 0.062, 0.066, -0.01]]);
        band(out, x, 0.1, 0.052, 0.06, -0.02, 0.012);
        wrap(out, x, 0.2, 0.06, 0.068, -0.022, 0.013, LEATHER, 0.005);
        wrap(out, x, 0.385, 0.072, 0.08, -0.022, 0.013, LEATHER, 0.004);
        wrap(out, x, 0.435, 0.063, 0.068, -0.008, 0.012, textures::DARK, 0.002);
        wrap(out, x, 0.572, 0.066, 0.072, 0.0, 0.012, textures::DARK, 0.002);
        for y in [0.16f32, 0.3] {
            rivet(out, add(foot, [(x + side * 0.062) * w, y * t, -0.02 * w]), [side, 0.0, 0.2], 0.007);
        }
        // Knees with a wing on the outer side.
        steel(out, x, &[[0.43, 0.04, 0.05, 0.0], [0.45, 0.07, 0.078, 0.004], [0.5, 0.078, 0.09, 0.012], [0.55, 0.07, 0.078, 0.004], [0.57, 0.04, 0.05, 0.0]]);
        let wing = add(foot, [(x + side * 0.082) * w, 0.5 * t, -0.012 * w]);
        hull(out, &[(wing, [0.0; 3], [0.0; 3]), (wing, [0.0, 0.052, 0.0], [0.0, 0.0, 0.052]), (add(wing, [side * 0.012, 0.0, 0.0]), [0.0, 0.046, 0.0], [0.0, 0.0, 0.046]), (add(wing, [side * 0.016, 0.0, 0.0]), [0.0; 3], [0.0; 3])], BRASS, SHINE);
        rivet(out, add(foot, [(x + side * 0.099) * w, 0.5 * t, -0.012 * w]), [side, 0.0, 0.0], 0.012);
        steel(out, x * 0.96, &[[0.54, 0.066, 0.072, 0.0], [0.62, 0.078, 0.085, 0.0], [0.76, 0.092, 0.1, -0.004], [0.88, 0.098, 0.106, -0.006]]);
        // Shoulders of three plates, then the arm to the hilt.
        let shoulder = [side * 0.232 * w, 1.375 * t, -0.01];
        let elbow = [side * 0.292 * w, 1.1 * t, 0.03 + 0.05 * k.belly];
        let hand = [side * 0.035, 1.02 + 0.02 * side, 0.235 + 0.3 * k.belly * w];
        let on = |p: V3| add(foot, p);
        let between = |a: V3, b: V3, k: f32| add(scale(a, 1.0 - k), scale(b, k));
        // Mail shows between the breast and the arm.
        limb(out, &[(on([side * 0.13 * w, 1.36 * t, -0.01]), 0.075 * w), (on(add(shoulder, [side * 0.005, -0.03, 0.0])), 0.078 * w), (on(between(shoulder, elbow, 0.45)), 0.069 * w), (on(between(shoulder, elbow, 0.62)), 0.06 * w)], MAIL);
        limb(out, &[(on(shoulder), 0.055 * w), (on(between(shoulder, elbow, 0.5)), 0.058 * w), (on(elbow), 0.046 * w)], STEEL);
        for (i, (y, a)) in [(0.03f32, 0.112f32), (-0.022, 0.106), (-0.068, 0.098), (-0.11, 0.089)].into_iter().enumerate() {
            let c = add(shoulder, [side * 0.012 * i as f32, y * t, 0.0]);
            let ring = |r: f32, h: f32| (on(add(c, [0.0, h * t, 0.0])), [r * w, side * -0.28 * r * w, 0.0], [0.0, 0.0, r * 1.08 * w]);
            // The gap below each plate is dark, its rim is of brass.
            hull(out, &[ring(a * 0.9, -0.056), ring(a * 0.985, -0.05), ring(a * 0.985, -0.03)], textures::DARK, 0.0);
            hull(out, &[ring(a * 0.99, -0.046), ring(a * 1.035, -0.046), ring(a * 1.035, -0.037), ring(a * 0.99, -0.034)], BRASS, SHINE);
            hull(out, &[ring(a, -0.04), ring(a * 1.02, -0.026), ring(a * 0.93, 0.02), ring(a * 0.6, 0.056), ring(0.0, 0.068)], STEEL, SHINE);
            for z in [-0.6f32, 0.0, 0.6] {
                let (s, c2) = sin_cos(z);
                rivet(out, on(add(c, [side * a * 1.02 * c2 * w, (-0.022 - 0.28 * a * c2 * w / t) * t, a * 1.09 * s * w])), normalize([side * c2, 0.1, s]), 0.0075);
            }
        }
        limb(out, &[(on(add(elbow, [0.0, 0.055 * t, -0.01])), 0.03 * w), (on(add(elbow, [0.0, 0.03 * t, 0.0])), 0.062 * w), (on(elbow), 0.068 * w), (on(add(elbow, [-side * 0.02, -0.035, 0.03])), 0.055 * w)], STEEL);
        let wrist = between(elbow, hand, 0.72);
        limb(out, &[(on(elbow), 0.046 * w), (on(between(elbow, hand, 0.35)), 0.053 * w), (on(wrist), 0.04 * w)], STEEL);
        limb(out, &[(on(between(elbow, hand, 0.5)), 0.068 * w), (on(between(elbow, hand, 0.56)), 0.064 * w), (on(wrist), 0.045)], BRASS);
        for (a, r) in [(0.62f32, 0.056f32), (0.7, 0.05)] {
            limb(out, &[(on(between(elbow, hand, a - 0.012)), r * 0.95), (on(between(elbow, hand, a)), r + 0.004), (on(between(elbow, hand, a + 0.012)), r * 0.95)], BRASS);
        }
        limb(out, &[(on(wrist), 0.036), (on(between(elbow, hand, 0.86)), 0.043), (on(between(elbow, hand, 0.97)), 0.043), (on(hand), 0.03)], STEEL);
        // Plates over the back of the hand, then four fingers and a thumb around
        // the hilt.
        for a in [0.84f32, 0.9, 0.96] {
            let (p, q) = (between(elbow, hand, a), between(elbow, hand, a + 0.03));
            limb(out, &[(on(p), 0.047), (on(q), 0.045)], STEEL);
            limb(out, &[(on(between(elbow, hand, a - 0.006)), 0.045), (on(p), 0.0445)], textures::DARK);
        }
        for i in 0..4 {
            let y = 0.034 - i as f32 * 0.021;
            let knuckle = add(hand, [side * 0.012, y, 0.018]);
            let joints = [knuckle, add(hand, [-side * 0.012, y - 0.003, 0.04]), add(hand, [-side * 0.042, y - 0.005, 0.036]), add(hand, [-side * 0.054, y - 0.006, 0.014])];
            for (n, pair) in joints.windows(2).enumerate() {
                let r = 0.0128 - 0.0012 * n as f32;
                limb(out, &[(on(pair[0]), 0.0), (on(between(pair[0], pair[1], 0.06)), r), (on(between(pair[0], pair[1], 0.9)), r * 0.93), (on(pair[1]), r * 0.5)], STEEL);
            }
            rivet(out, on(add(knuckle, [side * 0.004, 0.0, 0.012])), [side * 0.3, 0.0, 1.0], 0.0055);
        }
        limb(out, &[(on(add(hand, [0.0, 0.03, -0.012])), 0.016), (on(add(hand, [-side * 0.03, 0.052, 0.006])), 0.013), (on(add(hand, [-side * 0.045, 0.05, 0.022])), 0.0)], STEEL);
    }
    let b = k.belly;
    hull(out, &upright(foot, 0.0, &[[0.74 * t, 0.222 * w, (0.162 + b * 0.1) * w, (0.01 + b * 0.05) * w], [0.9 * t, 0.2 * w, (0.145 + b * 0.1) * w, (0.01 + b * 0.05) * w]]), MAIL, SHINE);
    // Plates below the belt, one over the other.
    for (i, (y, more)) in [(0.82f32, 0.03f32), (0.88, 0.018), (0.94, 0.006)].into_iter().enumerate() {
        let wide = 0.198 + more + b * 0.03;
        let deep = 0.142 + more + b * 0.1;
        steel(out, 0.0, &[[y, wide - 0.012, deep - 0.012, 0.01 + b * 0.05], [y, wide, deep, 0.01 + b * 0.05], [y + 0.075, wide - 0.022, deep - 0.02, 0.008 + b * 0.05]]);
        band(out, 0.0, y + 0.01, wide, deep, 0.01 + b * 0.05, 0.005 + 0.003 * (i == 0) as u32 as f32);
        wrap(out, 0.0, y - 0.006, wide - 0.012, deep - 0.012, 0.01 + b * 0.05, 0.006, textures::DARK, 0.001);
        for n in 0..9 {
            let (s, c) = sin_cos((n as f32 - 4.0) * 0.34);
            rivet(out, add(foot, [s * wide * w, (y + 0.03) * t, (c * deep + 0.01 + b * 0.05) * w]), [s, 0.1, c], 0.0065);
        }
    }
    steel(out, 0.0, &[[1.0, 0.172 + b * 0.06, 0.122 + b * 0.16, 0.006 + b * 0.09], [1.06, 0.174 + b * 0.08, 0.128 + b * 0.2, 0.012 + b * 0.12], [1.16, 0.19 + b * 0.06, 0.148 + b * 0.18, 0.02 + b * 0.12], [1.27, 0.206 + b * 0.02, 0.16 + b * 0.08, 0.02 + b * 0.05], [1.36, 0.204, 0.15, 0.008], [1.42, 0.165, 0.12, -0.004], [1.455, 0.095, 0.088, -0.008]]);
    band(out, 0.0, 1.005, 0.172 + b * 0.06, 0.122 + b * 0.16, 0.006 + b * 0.09, 0.016);
    wrap(out, 0.0, 1.04, 0.174 + b * 0.075, 0.127 + b * 0.19, 0.01 + b * 0.11, 0.017, LEATHER, 0.008);
    let buckle = add(foot, [0.05 * w, 1.04 * t, (0.142 + b * 0.31) * w]);
    for (x, y, half) in [(0.0f32, 0.022f32, [0.024f32, 0.004f32, 0.005f32]), (0.0, -0.022, [0.024, 0.004, 0.005]), (-0.022, 0.0, [0.004, 0.024, 0.005]), (0.022, 0.0, [0.004, 0.024, 0.005]), (0.006, 0.0, [0.018, 0.003, 0.006])] {
        cube(out, add(buckle, [x, y, 0.0]), UP, half, BRASS, 1.0);
    }
    for side in [-1.0f32, 1.0] {
        // Straps over the shoulders hold breast and back together.
        let strap: Vec<_> = [(1.3f32, 0.158f32), (1.36, 0.152), (1.415, 0.11), (1.44, 0.03), (1.425, -0.08)].into_iter().map(|(y, z)| (add(foot, [side * 0.118 * w, y * t, z * w + b * 0.02]), 0.013)).collect();
        limb(out, &strap, LEATHER);
        rivet(out, add(foot, [side * 0.118 * w, 1.31 * t, 0.172 * w + b * 0.02]), [0.0, 0.0, 1.0], 0.011);
        for (x, y, z) in [(0.17f32, 1.2f32, 0.1f32), (0.182, 1.28, 0.086)] {
            rivet(out, add(foot, [side * x * w, y * t, (z + b * 0.2) * w]), normalize([side * 0.8, 0.0, 0.6]), 0.007);
        }
    }
    // A ridge down the middle of the breast.
    let ridge: Vec<_> = [(1.04f32, 0.13f32, 0.33f32), (1.16, 0.17, 0.3), (1.27, 0.182, 0.13), (1.36, 0.158, 0.0), (1.42, 0.115, 0.0)].into_iter().map(|(y, z, more)| (add(foot, [0.0, y * t, (z + more * b) * w]), 0.0065)).collect();
    limb(out, &ridge, BRASS);
    hull(out, &upright(foot, 0.0, &[[1.405 * t, 0.158 * w, 0.125 * w, -0.004], [1.45 * t, 0.112 * w, 0.106 * w, -0.004], [1.53 * t, 0.088 * w, 0.092 * w, 0.0]]), MAIL, SHINE);
    band(out, 0.0, 1.445, 0.1, 0.094, -0.006, 0.006);
    head(out, add(foot, [0.0, 1.5 * t, 0.0]), k);
    sword(out, foot, 0.235 + 0.3 * k.belly * w);
    if let Some(cloth) = k.cape {
        cape(out, foot, t, w, cloth);
    }
}

/// A closed helmet with a slit to look through.
fn head(out: &mut Vec<f32>, foot: V3, k: &Knight) {
    let w = 0.94 + 0.06 * k.wide;
    let ring = |y: f32, a: f32, b: f32, z: f32| [y, a * w, b * w, z];
    hull(out, &upright(foot, 0.0, &[ring(0.0, 0.082, 0.092, 0.0), ring(0.03, 0.098, 0.112, 0.004), ring(0.1, 0.112, 0.128, 0.004), ring(0.18, 0.115, 0.132, 0.0), ring(0.25, 0.1, 0.116, -0.006), ring(0.3, 0.064, 0.078, -0.012), ring(0.325, 0.0, 0.0, -0.016)]), STEEL, SHINE);
    // The visor comes to a blunt point.
    let visor = |y: f32, wide: f32, z: f32| [[-wide, y, 0.05], [-wide * 0.62, y, z * 0.8], [0.0, y, z], [wide * 0.62, y, z * 0.8], [wide, y, 0.05]].map(|p| add(foot, scale(p, w)));
    let rows = [visor(0.035, 0.1, 0.125), visor(0.09, 0.117, 0.172), visor(0.138, 0.121, 0.166)];
    let (u0, v0, u1, v1) = textures::block_uv(STEEL);
    let (d0, e0, d1, e1) = textures::block_uv(textures::DARK);
    let mut plate = |low: [V3; 5], high: [V3; 5], dark: bool| {
        for i in 0..4 {
            let p = [low[i], low[i + 1], high[i + 1], high[i]];
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            // Bent, not folded.
            let bent = |k: usize| normalize(add(n, [(k as f32 - 2.0) * 0.32 - n[0] * 0.5, 0.0, 0.0]));
            let round = [bent(i), bent(i + 1), bent(i + 1), bent(i)];
            let uv = [(0.6, 0.6), (0.8, 0.6), (0.8, 0.8), (0.6, 0.8)].map(|(u, v)| (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v));
            for i in [0, 1, 2, 0, 2, 3] {
                if dark {
                    push_vertex(out, p[i], (-(d0 + d1) * 0.5, (e0 + e1) * 0.5), 0.3, n, 0.0);
                } else {
                    push_vertex(out, p[i], uv[i], 0.95, round[i], SHINE);
                }
            }
        }
    };
    plate(rows[0], rows[1], false);
    plate(rows[1], rows[2], false);
    plate(visor(0.136, 0.121, 0.156), visor(0.16, 0.121, 0.148), true);
    plate(visor(0.158, 0.121, 0.158), visor(0.2, 0.117, 0.136), false);
    // It is dark behind the small holes.
    for side in [-1.0f32, 1.0] {
        for i in 0..6 {
            let (x, y) = (side * (0.022 + (i % 3) as f32 * 0.018) * w, 0.075 + (i / 3) as f32 * 0.022);
            let z = (0.166 - x.abs() * 0.52) * w;
            cube(out, add(foot, [x, y, z]), UP, [0.0045, 0.0045, 0.004], textures::DARK, 0.4);
        }
        let hinge = add(foot, [side * 0.119 * w, 0.165, 0.028]);
        hull(out, &[(add(hinge, [-side * 0.01, 0.0, 0.0]), [0.0, 0.022, 0.0], [0.0, 0.0, 0.022]), (add(hinge, [side * 0.006, 0.0, 0.0]), [0.0, 0.02, 0.0], [0.0, 0.0, 0.02]), (add(hinge, [side * 0.011, 0.0, 0.0]), [0.0; 3], [0.0; 3])], BRASS, SHINE);
    }
    // Rivets along the edge of the visor and around the neck.
    for i in 0..7 {
        let x = (i as f32 - 3.0) * 0.032;
        rivet(out, add(foot, [x * w, 0.19, (0.142 - x * x * 5.0) * w]), [x * 4.0, 0.2, 1.0], 0.0048);
    }
    for i in 0..12 {
        let (s, c) = sin_cos((i as f32 + 0.5) / 12.0 * TAU);
        rivet(out, add(foot, [s * 0.092 * w, 0.016, c * 0.104 * w]), [s, 0.0, c], 0.005);
    }
    let comb: Vec<_> = (0..9).map(|i| { let (s, c) = sin_cos(0.35 + i as f32 / 8.0 * 2.5); (add(foot, [0.0, 0.17 + s * 0.158 * w, c * 0.135 * w - 0.01]), 0.0085) }).collect();
    limb(out, &comb, BRASS);
    if k.crown {
        let at = |i: usize, r: f32, y: f32| { let (s, c) = sin_cos(i as f32 / 16.0 * TAU); add(foot, [s * r, y, c * r * 1.12 - 0.006]) };
        for i in 0..16 {
            let tip = if i % 2 == 0 { 0.325 } else { 0.262 };
            let next = if i % 2 == 0 { 0.262 } else { 0.325 };
            let p = [at(i, 0.112, 0.215), at(i + 1, 0.112, 0.215), at(i + 1, 0.122, next), at(i, 0.122, tip)];
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            let (u0, v0, u1, v1) = textures::block_uv(BRASS);
            let uv = (-(u0 + (u1 - u0) * 0.43), v0 + (v1 - v0) * 0.43);
            for (order, n) in [([0, 1, 2, 0, 2, 3], n), ([0, 2, 1, 0, 3, 2], scale(n, -1.0))] {
                for i in order {
                    push_vertex(out, p[i], uv, 1.0, n, SHINE);
                }
            }
            if i % 2 == 0 {
                cube(out, at(i, 0.122, 0.331), UP, [0.0075; 3], if i % 4 == 0 { textures::RED } else { BRASS }, 1.0);
            }
        }
        limb(out, &(0..=16).map(|i| (at(i, 0.115, 0.217), 0.0075)).collect::<Vec<_>>(), BRASS);
    }
    if let Some(cloth) = k.plume {
        // Long feathers that fall to the back.
        for i in 0..9 {
            let own = hash(i, 4, 81);
            let (side, long) = ((i as f32 - 4.0) * 0.014, 0.85 + 0.3 * unit(own, 0));
            let p = |z: f32, y: f32, k: f32| add(foot, [side * (0.6 + k), 0.29 + y * long, -0.02 - z * long]);
            limb(out, &[(p(0.0, 0.0, 0.0), 0.006), (p(0.03, 0.1, 0.6), 0.02), (p(0.11, 0.14, 1.0), 0.024), (p(0.2, 0.08, 1.6), 0.022), (p(0.25, -0.05, 2.0), 0.015), (p(0.27, -0.13, 2.2), 0.0)], cloth);
        }
    }
}

/// It stands on its point before them, both hands on the hilt.
fn sword(out: &mut Vec<f32>, foot: V3, z: f32) {
    let at = |x: f32, y: f32| add(foot, [x, y, z + 0.012]);
    // Four faces that meet in a ridge.
    let (u0, v0, u1, v1) = textures::block_uv(STEEL);
    let rows = [(0.004f32, 0.002f32), (0.08, 0.021), (0.9, 0.027)];
    for pair in rows.windows(2) {
        let [(ya, wa), (yb, wb)] = [pair[0], pair[1]];
        for (side, face) in [(1.0f32, 1.0f32), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            let edge = |y: f32, w: f32| at(side * w, y);
            let ridge = |y: f32, w: f32| add(at(0.0, y), [0.0, 0.0, face * w * 0.28]);
            let p = [ridge(ya, wa), edge(ya, wa), edge(yb, wb), ridge(yb, wb)];
            let n = normalize([side * 0.27, 0.0, face]);
            let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) > 0.0;
            for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                push_vertex(out, p[i], (-(u0 + (u1 - u0) * 0.7), v0 + (v1 - v0) * (0.55 + 0.4 * (p[i][1] % 1.0).abs())), 1.0, n, SHINE);
            }
        }
    }
    limb(out, &[(at(-0.13, 0.925), 0.0), (at(-0.125, 0.922), 0.014), (at(-0.05, 0.912), 0.011), (at(0.05, 0.912), 0.011), (at(0.125, 0.922), 0.014), (at(0.13, 0.925), 0.0)], BRASS);
    limb(out, &[(at(0.0, 0.91), 0.014), (at(0.0, 1.09), 0.013)], textures::HAIR);
    limb(out, &[(at(0.0, 1.085), 0.0), (at(0.0, 1.09), 0.02), (at(0.0, 1.11), 0.027), (at(0.0, 1.13), 0.02), (at(0.0, 1.137), 0.0)], BRASS);
}

fn cape(out: &mut Vec<f32>, foot: V3, t: f32, w: f32, cloth: block::Id) {
    let (u0, v0, u1, v1) = textures::block_uv(cloth);
    const WIDE: usize = 24;
    const HIGH: usize = 10;
    let at = |i: usize, j: usize| {
        let (u, k) = (i as f32 / WIDE as f32 * 2.0 - 1.0, j as f32 / HIGH as f32);
        let half = (0.235 + 0.12 * k) * w;
        let fold = sin_cos(u * 15.0 + 0.6 * k).0 * 0.028 * (k * 1.4).min(1.0);
        add(foot, [u * half, (1.41 - 1.385 * k) * t, -0.145 * w - 0.06 * k + (1.0 - (1.0 - u * u).max(0.0)) * 0.12 * (1.0 - 0.4 * k) + fold])
    };
    for j in 0..HIGH {
        for i in 0..WIDE {
            let p = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            let uv = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| (-(u0 + (u1 - u0) * (0.05 + 0.9 * i as f32 / WIDE as f32)), v0 + (v1 - v0) * (0.05 + 0.9 * j as f32 / HIGH as f32)));
            for (order, n) in [([0, 1, 2, 0, 2, 3], n), ([0, 2, 1, 0, 3, 2], scale(n, -1.0))] {
                for i in order {
                    push_vertex(out, p[i], uv[i], 0.9, n, super::vault::FADED);
                }
            }
        }
    }
}
