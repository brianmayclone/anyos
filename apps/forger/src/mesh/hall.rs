//! The hall of the old castle: four in armour on low stones, a book before
//! them, flags at the walls and beams below the roof.

use super::castle::cube;
use super::letters::carve;
use super::masonry::sheet;
use super::study::bar;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::block::{self, *};
use crate::land::castle::{BOOK, KNIGHTS, ROW};
use crate::math::*;

const TAU: f32 = core::f32::consts::TAU;
const UP: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
/// Right of who looks at something that faces south, up, and towards them.
const SOUTH: [V3; 3] = UP;
/// Upper side of the stones they stand on.
const STEP: f32 = 0.3;
const STEEL: block::Id = textures::METAL;
const GOLD: block::Id = textures::SHIRT + 2;
const BLUE_CLOTH: block::Id = WOOLS + BLUE;
const RED_CLOTH: block::Id = WOOLS + RED;

/// Somebody in armour: size and breadth, and what is special.
struct Knight {
    name: &'static str,
    tall: f32,
    wide: f32,
    belly: f32,
    trim: block::Id,
    cape: Option<block::Id>,
    crown: bool,
    plume: Option<block::Id>,
}

const WHO: [Knight; 4] = [
    Knight { name: "Florian", tall: 1.17, wide: 0.97, belly: 0.0, trim: textures::COPPER_LIVE, cape: None, crown: false, plume: None },
    Knight { name: "Andreas", tall: 1.03, wide: 1.06, belly: 0.05, trim: GOLD, cape: Some(BLUE_CLOTH), crown: false, plume: Some(BLUE_CLOTH) },
    Knight { name: "Bella", tall: 0.93, wide: 0.87, belly: 0.0, trim: GOLD, cape: Some(RED_CLOTH), crown: true, plume: None },
    Knight { name: "Christian", tall: 1.0, wide: 1.22, belly: 0.32, trim: textures::COPPER_LIVE, cape: None, crown: false, plume: None },
];

/// The shoes of the tall one, from the middle of the castle's floor.
pub fn shoes() -> [V3; 2] {
    [-1.0, 1.0].map(|side| [KNIGHTS[0] as f32 + side * 0.14, STEP + 0.13, -ROW as f32 + 0.2])
}

pub(super) fn build(out: &mut Vec<f32>, foot: V3) {
    for (who, a) in WHO.iter().zip(KNIGHTS) {
        let at = add(foot, [a as f32, 0.0, -ROW as f32]);
        pedestal(out, at, who.name);
        knight(out, add(at, [0.0, STEP, -0.02]), who);
    }
    lectern(out, add(foot, [BOOK[0] as f32, 0.0, -BOOK[1] as f32]));
    room(out, foot);
}

/// One ring of a body: its middle and two half axes.
type Ring = (V3, V3, V3);

/// A closed body around rings. Polished metal has a value below zero.
fn hull(out: &mut Vec<f32>, rings: &[Ring], tile: block::Id, polish: f32) {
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
                let (u, v) = (0.1 + 0.8 * (i as f32 / SIDES as f32), 0.1 + (y * 0.9) % 0.8);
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
fn limb(out: &mut Vec<f32>, points: &[(V3, f32)], tile: block::Id) {
    let last = points.len() - 1;
    let rings: Vec<Ring> = points.iter().enumerate().map(|(i, &(p, r))| {
        let way = normalize(sub(points[(i + 1).min(last)].0, points[i.saturating_sub(1)].0));
        let side = normalize(cross(way, if way[1].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] }));
        (p, scale(side, r), scale(cross(way, side), r))
    }).collect();
    hull(out, &rings, tile, if matches!(tile, STEEL | GOLD | textures::COPPER_LIVE) { SHINE } else { 0.0 });
}

const SHINE: f32 = -0.75;

fn knight(out: &mut Vec<f32>, foot: V3, k: &Knight) {
    let t = k.tall;
    let w = k.wide * (0.5 + 0.5 * t);
    let steel = |out: &mut Vec<f32>, x: f32, rings: &[[f32; 4]]| {
        let rings: Vec<_> = rings.iter().map(|&[y, a, b, z]| [y * t, a * w, b * w, z * w]).collect();
        hull(out, &upright(foot, x * w, &rings), STEEL, SHINE);
    };
    let band = |out: &mut Vec<f32>, x: f32, y: f32, a: f32, b: f32, z: f32, high: f32| {
        let ring = |y: f32, more: f32| [y * t, (a + more) * w, (b + more) * w, z * w];
        hull(out, &upright(foot, x * w, &[ring(y - high, 0.0), ring(y - high, 0.006), ring(y + high, 0.006), ring(y + high, 0.0)]), k.trim, SHINE);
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
        // Knees with a wing on the outer side.
        steel(out, x, &[[0.43, 0.04, 0.05, 0.0], [0.45, 0.07, 0.078, 0.004], [0.5, 0.078, 0.09, 0.012], [0.55, 0.07, 0.078, 0.004], [0.57, 0.04, 0.05, 0.0]]);
        let wing = add(foot, [(x + side * 0.082) * w, 0.5 * t, -0.012 * w]);
        hull(out, &[(wing, [0.0; 3], [0.0; 3]), (wing, [0.0, 0.052, 0.0], [0.0, 0.0, 0.052]), (add(wing, [side * 0.012, 0.0, 0.0]), [0.0, 0.046, 0.0], [0.0, 0.0, 0.046]), (add(wing, [side * 0.016, 0.0, 0.0]), [0.0; 3], [0.0; 3])], k.trim, SHINE);
        steel(out, x * 0.96, &[[0.54, 0.066, 0.072, 0.0], [0.62, 0.078, 0.085, 0.0], [0.76, 0.092, 0.1, -0.004], [0.88, 0.098, 0.106, -0.006]]);
        // Shoulders of three plates, then the arm to the hilt.
        let shoulder = [side * 0.232 * w, 1.375 * t, -0.01];
        let elbow = [side * 0.292 * w, 1.1 * t, 0.03 + 0.05 * k.belly];
        let hand = [side * 0.035, 1.02 + 0.02 * side, 0.235 + 0.3 * k.belly * w];
        let on = |p: V3| add(foot, p);
        let between = |a: V3, b: V3, k: f32| add(scale(a, 1.0 - k), scale(b, k));
        limb(out, &[(on(shoulder), 0.055 * w), (on(between(shoulder, elbow, 0.5)), 0.058 * w), (on(elbow), 0.046 * w)], STEEL);
        for (i, (y, a)) in [(0.02f32, 0.098f32), (-0.035, 0.09), (-0.085, 0.08)].into_iter().enumerate() {
            let c = add(shoulder, [side * 0.012 * i as f32, y * t, 0.0]);
            let cap = |r: f32, h: f32| (on(add(c, [0.0, h * t, 0.0])), [r * w, side * -0.28 * r * w, 0.0], [0.0, 0.0, r * 1.05 * w]);
            hull(out, &[cap(a, -0.05), cap(a * 1.02, -0.03), cap(a * 0.9, 0.022), cap(a * 0.55, 0.058), cap(0.0, 0.066)], STEEL, SHINE);
        }
        limb(out, &[(on(add(elbow, [0.0, 0.055 * t, -0.01])), 0.03 * w), (on(add(elbow, [0.0, 0.03 * t, 0.0])), 0.062 * w), (on(elbow), 0.068 * w), (on(add(elbow, [-side * 0.02, -0.035, 0.03])), 0.055 * w)], STEEL);
        let wrist = between(elbow, hand, 0.72);
        limb(out, &[(on(elbow), 0.046 * w), (on(between(elbow, hand, 0.35)), 0.053 * w), (on(wrist), 0.04 * w)], STEEL);
        limb(out, &[(on(between(elbow, hand, 0.5)), 0.068 * w), (on(between(elbow, hand, 0.56)), 0.064 * w), (on(wrist), 0.045)], k.trim);
        limb(out, &[(on(wrist), 0.036), (on(between(elbow, hand, 0.88)), 0.045), (on(hand), 0.047), (on(add(hand, [-side * 0.03, -0.02, 0.012])), 0.034), (on(add(hand, [-side * 0.042, -0.026, 0.014])), 0.0)], STEEL);
    }
    // Plates below the belt, one over the other.
    let b = k.belly;
    for (i, (y, more)) in [(0.82f32, 0.03f32), (0.88, 0.018), (0.94, 0.006)].into_iter().enumerate() {
        let wide = 0.198 + more + b * 0.03;
        let deep = 0.142 + more + b * 0.1;
        steel(out, 0.0, &[[y, wide - 0.012, deep - 0.012, 0.01 + b * 0.05], [y, wide, deep, 0.01 + b * 0.05], [y + 0.075, wide - 0.022, deep - 0.02, 0.008 + b * 0.05]]);
        if i == 0 {
            band(out, 0.0, 0.832, wide, deep, 0.01 + b * 0.05, 0.009);
        }
    }
    steel(out, 0.0, &[[1.0, 0.172 + b * 0.06, 0.122 + b * 0.16, 0.006 + b * 0.09], [1.06, 0.174 + b * 0.08, 0.128 + b * 0.2, 0.012 + b * 0.12], [1.16, 0.19 + b * 0.06, 0.148 + b * 0.18, 0.02 + b * 0.12], [1.27, 0.206 + b * 0.02, 0.16 + b * 0.08, 0.02 + b * 0.05], [1.36, 0.204, 0.15, 0.008], [1.42, 0.165, 0.12, -0.004], [1.455, 0.095, 0.088, -0.008]]);
    band(out, 0.0, 1.005, 0.172 + b * 0.06, 0.122 + b * 0.16, 0.006 + b * 0.09, 0.016);
    // A ridge down the middle of the breast.
    let ridge: Vec<_> = [(1.04f32, 0.13f32, 0.33f32), (1.16, 0.17, 0.3), (1.27, 0.182, 0.13), (1.36, 0.158, 0.0), (1.42, 0.115, 0.0)].into_iter().map(|(y, z, more)| (add(foot, [0.0, y * t, (z + more * b) * w]), 0.0065)).collect();
    limb(out, &ridge, k.trim);
    steel(out, 0.0, &[[1.44, 0.1, 0.095, -0.006], [1.47, 0.085, 0.082, -0.002], [1.52, 0.076, 0.078, 0.0]]);
    head(out, add(foot, [0.0, 1.5 * t, 0.0]), k);
    sword(out, foot, k, 0.235 + 0.3 * k.belly * w);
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
            let uv = [(0.1, 0.1), (0.3, 0.1), (0.3, 0.3), (0.1, 0.3)].map(|(u, v)| (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v));
            for i in [0, 1, 2, 0, 2, 3] {
                if dark {
                    push_vertex(out, p[i], (-(d0 + d1) * 0.5, (e0 + e1) * 0.5), 0.3, n, 0.0);
                } else {
                    push_vertex(out, p[i], uv[i], 0.95, n, SHINE);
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
        hull(out, &[(add(hinge, [-side * 0.01, 0.0, 0.0]), [0.0, 0.022, 0.0], [0.0, 0.0, 0.022]), (add(hinge, [side * 0.006, 0.0, 0.0]), [0.0, 0.02, 0.0], [0.0, 0.0, 0.02]), (add(hinge, [side * 0.011, 0.0, 0.0]), [0.0; 3], [0.0; 3])], k.trim, SHINE);
    }
    let comb: Vec<_> = (0..9).map(|i| { let (s, c) = sin_cos(0.35 + i as f32 / 8.0 * 2.5); (add(foot, [0.0, 0.17 + s * 0.158 * w, c * 0.135 * w - 0.01]), 0.0085) }).collect();
    limb(out, &comb, k.trim);
    if k.crown {
        let at = |i: usize, r: f32, y: f32| { let (s, c) = sin_cos(i as f32 / 16.0 * TAU); add(foot, [s * r, y, c * r * 1.12 - 0.006]) };
        for i in 0..16 {
            let tip = if i % 2 == 0 { 0.325 } else { 0.262 };
            let next = if i % 2 == 0 { 0.262 } else { 0.325 };
            let p = [at(i, 0.112, 0.215), at(i + 1, 0.112, 0.215), at(i + 1, 0.122, next), at(i, 0.122, tip)];
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            let (u0, v0, u1, v1) = textures::block_uv(GOLD);
            let uv = (-(u0 + (u1 - u0) * 0.3), v0 + (v1 - v0) * 0.3);
            for (order, n) in [([0, 1, 2, 0, 2, 3], n), ([0, 2, 1, 0, 3, 2], scale(n, -1.0))] {
                for i in order {
                    push_vertex(out, p[i], uv, 1.0, n, SHINE);
                }
            }
            if i % 2 == 0 {
                cube(out, at(i, 0.122, 0.331), UP, [0.0075; 3], if i % 4 == 0 { textures::RED } else { GOLD }, 1.0);
            }
        }
        limb(out, &(0..=16).map(|i| (at(i, 0.115, 0.217), 0.0075)).collect::<Vec<_>>(), GOLD);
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
fn sword(out: &mut Vec<f32>, foot: V3, k: &Knight, z: f32) {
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
                push_vertex(out, p[i], (-(u0 + (u1 - u0) * 0.3), v0 + (v1 - v0) * (0.2 + 0.5 * p[i][1].fract().abs())), 1.0, n, -0.9);
            }
        }
    }
    limb(out, &[(at(-0.13, 0.925), 0.0), (at(-0.125, 0.922), 0.014), (at(-0.05, 0.912), 0.011), (at(0.05, 0.912), 0.011), (at(0.125, 0.922), 0.014), (at(0.13, 0.925), 0.0)], k.trim);
    limb(out, &[(at(0.0, 0.91), 0.014), (at(0.0, 1.09), 0.013)], textures::HAIR);
    limb(out, &[(at(0.0, 1.085), 0.0), (at(0.0, 1.09), 0.02), (at(0.0, 1.11), 0.027), (at(0.0, 1.13), 0.02), (at(0.0, 1.137), 0.0)], k.trim);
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
                    push_vertex(out, p[i], uv[i], 0.9, n, 0.0);
                }
            }
        }
    }
}

fn pedestal(out: &mut Vec<f32>, foot: V3, name: &str) {
    cube(out, add(foot, [0.0, 0.05, 0.0]), UP, [0.56, 0.05, 0.5], STONE, 0.9);
    cube(out, add(foot, [0.0, 0.1 + (STEP - 0.1) * 0.5, 0.0]), UP, [0.49, (STEP - 0.1) * 0.5, 0.44], STONE, 1.0);
    let plate = add(foot, [0.0, 0.2, 0.444]);
    // Polished, with narrow edges.
    let [w, h] = [0.36f32, 0.082f32];
    let corner = |x: f32, y: f32, z: f32| add(plate, [x * w, y * h, z]);
    let (u0, v0, u1, v1) = textures::block_uv(GOLD);
    let side = |out: &mut Vec<f32>, p: [V3; 4], n: V3| for i in [0, 1, 2, 0, 2, 3] {
        push_vertex(out, p[i], (-(u0 + (u1 - u0) * 0.3), v0 + (v1 - v0) * 0.3), 1.15, n, -0.35);
    };
    side(out, [corner(-1.0, -1.0, 0.008), corner(1.0, -1.0, 0.008), corner(1.0, 1.0, 0.008), corner(-1.0, 1.0, 0.008)], [0.0, 0.0, 1.0]);
    side(out, [corner(-1.0, 1.0, 0.008), corner(1.0, 1.0, 0.008), corner(1.0, 1.0, -0.01), corner(-1.0, 1.0, -0.01)], [0.0, 1.0, 0.0]);
    side(out, [corner(1.0, -1.0, 0.008), corner(1.0, -1.0, -0.01), corner(1.0, 1.0, -0.01), corner(1.0, 1.0, 0.008)], [1.0, 0.0, 0.0]);
    side(out, [corner(-1.0, -1.0, -0.01), corner(-1.0, -1.0, 0.008), corner(-1.0, 1.0, 0.008), corner(-1.0, 1.0, -0.01)], [-1.0, 0.0, 0.0]);
    for (x, y) in [(-0.335, -0.06), (0.335, -0.06), (-0.335, 0.06), (0.335, 0.06)] {
        cube(out, add(plate, [x, y, 0.009]), SOUTH, [0.006, 0.006, 0.003], textures::DARK, 1.0);
    }
    carve(out, name, 0.105, add(plate, [0.0, -0.008, 0.0092]), SOUTH);
}

/// A stand of oak with an open book. Who reads looks at the four.
fn lectern(out: &mut Vec<f32>, foot: V3) {
    cube(out, add(foot, [0.0, 0.04, 0.0]), UP, [0.26, 0.04, 0.22], WOOD_LOG, 0.9);
    limb(out, &[(add(foot, [0.0, 0.08, 0.0]), 0.1), (add(foot, [0.0, 0.16, 0.0]), 0.055), (add(foot, [0.0, 0.5, 0.0]), 0.045), (add(foot, [0.0, 0.54, 0.0]), 0.065), (add(foot, [0.0, 0.58, 0.0]), 0.045), (add(foot, [0.0, 0.94, 0.0]), 0.06)], WOOD_LOG);
    let (s, c) = sin_cos(0.5);
    // Along the lines, up the page, and out of it.
    let axes = [[1.0, 0.0, 0.0], [0.0, s, -c], [0.0, c, s]];
    let middle = add(foot, [0.0, 1.0, 0.0]);
    let on = |x: f32, y: f32, z: f32| add(middle, add(add(scale(axes[0], x), scale(axes[1], y)), scale(axes[2], z)));
    cube(out, on(0.0, 0.0, 0.0), axes, [0.37, 0.27, 0.018], WOOD_PLANKS, 0.95);
    cube(out, on(0.0, -0.262, 0.03), axes, [0.37, 0.014, 0.028], WOOD_LOG, 0.95);
    cube(out, on(0.0, -0.01, 0.022), axes, [0.315, 0.215, 0.006], textures::RED, 0.9);
    // Pages bend down to the middle.
    let (u0, v0, u1, v1) = textures::block_uv(SNOW);
    for side in [-1.0f32, 1.0] {
        let rows: [[f32; 2]; 7] = [[0.0, 0.03], [0.02, 0.05], [0.06, 0.06], [0.12, 0.06], [0.2, 0.053], [0.29, 0.043], [0.3, 0.03]];
        for pair in rows.windows(2) {
            let p = [on(side * pair[0][0], -0.215, pair[0][1]), on(side * pair[1][0], -0.215, pair[1][1]), on(side * pair[1][0], 0.195, pair[1][1]), on(side * pair[0][0], 0.195, pair[0][1])];
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            let n = if dot(n, axes[2]) < 0.0 { scale(n, -1.0) } else { n };
            let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) > 0.0;
            for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                push_vertex(out, p[i], (-(u0 + (u1 - u0) * 0.4), v0 + (v1 - v0) * 0.4), 0.92, n, 0.0);
            }
        }
        for end in [-0.215f32, 0.195] {
            cube(out, on(side * 0.155, end, 0.036), axes, [0.145, 0.0015, 0.012], SNOW, 0.8);
        }
        // Lines of writing, too small to be read from here.
        for i in 0..15 {
            let y = 0.155 - i as f32 * 0.0225;
            let own = hash(i, side as i32, 82);
            let end = if own % 5 == 0 { 0.12 + 0.1 * unit(own, 8) } else { 0.262 };
            let mut x = 0.045;
            let mut n = 0;
            while x < end {
                let long = (0.012 + 0.026 * unit(hash(i, n, 83 + side as i32), 0)).min(end - x + 0.006);
                let z = 0.0615 - (x - 0.09).max(0.0) * 0.068;
                let from = if side > 0.0 { x } else { 0.31 - x - long };
                cube(out, on(side * 0.0 + if side > 0.0 { from + long * 0.5 } else { -0.31 + x + long * 0.5 }, y, if side > 0.0 { z } else { 0.0615 - ((0.31 - x) - 0.09).max(0.0) * 0.068 }), axes, [long * 0.5, 0.0028, 0.0008], textures::DARK, 0.8);
                x += long + 0.009;
                n += 1;
            }
        }
    }
    // A ribbon to find the page again.
    cube(out, on(0.006, -0.12, 0.052), axes, [0.006, 0.13, 0.001], BLUE_CLOTH, 0.95);
    cube(out, on(0.006, -0.292, 0.03), axes, [0.006, 0.05, 0.001], BLUE_CLOTH, 0.95);
}

/// Beams, chains for the lanterns, cloth at the walls and on the floor.
fn room(out: &mut Vec<f32>, foot: V3) {
    // Boards below the roof, from the walls up to the ridge.
    for (side, from) in [(-1.0f32, 0.5f32), (1.0, -7.5)] {
        let up = normalize([0.0, 1.0, side]);
        let n = normalize([0.0, -1.0, side]);
        let long = 4.0 * sqrt(2.0);
        sheet(out, &[[0.0, 0.0], [15.0, 0.0], [15.0, long], [0.0, long]], WOOD_PLANKS, |[u, v]| (add(add(foot, [-7.5 + u, 8.0, from]), scale(up, v)), n), |_| true);
    }
    for x in [-6.0f32, -2.0, 2.0, 6.0] {
        cube(out, add(foot, [x, 7.35, -3.5]), UP, [0.13, 0.15, 4.0], WOOD_LOG, 0.9);
        // Posts and struts up to the ridge.
        cube(out, add(foot, [x, 8.9, -3.5]), UP, [0.1, 1.4, 0.1], WOOD_LOG, 0.9);
        for side in [-1.0f32, 1.0] {
            bar(out, add(foot, [x, 7.5, -3.5 + side * 1.6]), add(foot, [x, 9.3, -3.5 + side * 0.1]), 0.07, WOOD_LOG);
        }
    }
    cube(out, add(foot, [0.0, 7.62, -3.0]), UP, [6.1, 0.09, 0.09], WOOD_LOG, 0.9);
    for x in [-6.0f32, -2.0, 2.0, 6.0] {
        for i in 0..30 {
            let y = 4.58 + i as f32 * 0.09;
            let half = if i % 2 == 0 { [0.018, 0.052, 0.006] } else { [0.006, 0.052, 0.018] };
            cube(out, add(foot, [x, y, -3.0]), UP, half, textures::DARK, 0.9);
        }
    }
    // Long cloths with a sunflower on the short walls and beside the way in.
    for (at, right, look, cloth) in [
        ([-7.47f32, 6.3f32, -1.6f32], [0.0f32, 0.0, -1.0], [1.0f32, 0.0, 0.0], BLUE_CLOTH),
        ([7.47, 6.3, -1.4], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], BLUE_CLOTH),
        ([0.4, 6.3, 0.47], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], RED_CLOTH),
        ([-4.4, 6.3, 0.47], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], RED_CLOTH),
    ] {
        banner(out, add(foot, at), right, look, cloth);
    }
    // A carpet before them with a border, where the book stands.
    let rug = add(foot, [0.0, 0.006, -3.2]);
    cube(out, rug, UP, [5.9, 0.006, 1.62], GOLD, 0.95);
    cube(out, add(rug, [0.0, 0.003, 0.0]), UP, [5.78, 0.006, 1.5], RED_CLOTH, 0.95);
    cube(out, add(rug, [0.0, 0.005, 0.0]), UP, [5.6, 0.006, 1.32], GOLD, 0.95);
    cube(out, add(rug, [0.0, 0.007, 0.0]), UP, [5.56, 0.006, 1.28], RED_CLOTH, 0.95);
}

fn banner(out: &mut Vec<f32>, top: V3, right: V3, look: V3, cloth: block::Id) {
    let at = |x: f32, y: f32, z: f32| add(top, add(add(scale(right, x), [0.0, y, 0.0]), scale(look, z)));
    bar(out, at(-0.72, 0.03, 0.05), at(0.72, 0.03, 0.05), 0.022, WOOD_LOG);
    let wave = |x: f32| 0.05 + sin_cos(x * 9.0).0 * 0.02;
    let tile = |id| { let (u0, v0, u1, v1) = textures::block_uv(id); move |u: f32, v: f32| (-(u0 + (u1 - u0) * (0.05 + 0.9 * u.rem_euclid(1.0))), v0 + (v1 - v0) * (0.05 + 0.9 * v.rem_euclid(1.0))) };
    const PARTS: usize = 16;
    for (id, half, more, shift) in [(GOLD, 0.62f32, 0.0f32, 0.0f32), (cloth, 0.56, 0.06, 0.022)] {
        let uv = tile(id);
        for i in 0..PARTS {
            let [a, b] = [i, i + 1].map(|i| (i as f32 / PARTS as f32 * 2.0 - 1.0) * half);
            // It ends in a point.
            let low = |x: f32| -3.0 + more + x.abs() * 0.75;
            let mut y = 0.0f32;
            while y > low(0.0) {
                let next = |x: f32| (y - 0.9).max(low(x));
                let here = |x: f32| y.max(low(x));
                let p = [(a, next(a)), (b, next(b)), (b, here(b)), (a, here(a))];
                for i in [0, 1, 2, 0, 2, 3] {
                    let (x, h) = p[i];
                    let slope = sin_cos(x * 9.0).1 * 0.18;
                    push_vertex(out, at(x, h, wave(x) + shift), uv((x + 0.62) * 0.8, (h + 3.0) / 0.9 * 0.999), 0.92, normalize(sub(look, scale(right, slope))), 0.0);
                }
                y -= 0.9;
            }
        }
    }
    // The flower: petals around a dark middle.
    let middle = at(0.0, -1.15, 0.1);
    let on = |turn: f32, r: f32, z: f32| { let (s, c) = sin_cos(turn); add(middle, add(add(scale(right, s * r), [0.0, c * r, 0.0]), scale(look, z))) };
    let petal = tile(textures::PETAL)(0.4, 0.4);
    let mut flower = Vec::new();
    for i in 0..16 {
        let turn = i as f32 / 16.0 * TAU;
        for p in [on(turn - 0.2, 0.17, 0.0), on(turn, 0.36, 0.0), on(turn + 0.2, 0.17, 0.0), on(turn - 0.2, 0.17, 0.0), on(turn + 0.2, 0.17, 0.0), on(turn, 0.1, 0.0)] {
            flower.push((p, petal));
        }
    }
    for i in 0..20 {
        let turn = |k: usize| k as f32 / 20.0 * TAU;
        let dark = tile(textures::DARK)(0.4, 0.4);
        for p in [on(0.0, 0.0, 0.004), on(turn(i + 1), 0.15, 0.004), on(turn(i), 0.15, 0.004)] {
            flower.push((p, dark));
        }
    }
    for t in flower.chunks_exact(3) {
        let faces = dot(cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0)), look) > 0.0;
        for i in if faces { [0, 1, 2] } else { [0, 2, 1] } {
            push_vertex(out, t[i].0, t[i].1, 0.95, look, 0.0);
        }
    }
}
