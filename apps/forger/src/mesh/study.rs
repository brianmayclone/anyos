//! What is in the room beside the gate of the old castle: a bench below the
//! window, an old computer, tools, plans, screws in jars and a flower.

use super::castle::{cube, quad};
use super::masonry::sheet;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::block::{self, *};
use crate::land::castle::{COMPUTER, GLASS as VASE};
use crate::math::*;

const UP: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const PLASTER: block::Id = SNOW;
/// Upper side of the bench.
const TOP: f32 = 0.95;
/// Half of the picture on the screen, seen by who sits before it.
pub const PICTURE: [f32; 2] = [0.2, 0.15];

/// Axes of something that looks into the room: right for who looks at it, up,
/// and towards them.
const FACING: [V3; 3] = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];

/// Foot of the computer, from the middle of the castle's floor.
fn machine() -> V3 {
    [COMPUTER[0] as f32 + 0.02, TOP, -COMPUTER[1] as f32 + 0.1]
}

/// Middle of the picture on the screen.
pub fn screen() -> V3 {
    add(machine(), [0.0, 0.4, -0.213])
}

pub(super) fn build(out: &mut Vec<f32>, foot: V3) {
    walls(out, foot);
    bench(out, foot);
    computer(out, add(foot, machine()));
    iron(out, add(foot, [-6.1, TOP, 6.95]));
    plans(out, foot);
    jars(out, foot);
    let [a, b, y] = VASE;
    vase(out, add(foot, [a, y - 1.0, -b]));
}

/// A round body from rings of radius and height.
fn lathe(out: &mut Vec<f32>, foot: V3, rings: &[[f32; 2]], tile: block::Id, light: f32) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    const SIDES: usize = 14;
    for pair in rings.windows(2) {
        let [[ra, ya], [rb, yb]] = [pair[0], pair[1]];
        for i in 0..SIDES {
            let [k, l] = [i, i + 1].map(|i| sin_cos(i as f32 / SIDES as f32 * core::f32::consts::TAU));
            let at = |(s, c): (f32, f32), r: f32, y: f32| add(foot, [s * r, y, c * r]);
            let n = |(s, c): (f32, f32)| normalize([s * (yb - ya), ra - rb, c * (yb - ya)]);
            let (u, w) = (i as f32 / SIDES as f32, 1.0 / SIDES as f32);
            let uv = |k: f32, y: f32| (-(u0 + (u1 - u0) * (0.05 + 0.9 * k)), v0 + (v1 - v0) * (0.05 + (y * 1.7).abs() % 0.9));
            let p = [(at(k, ra, ya), n(k), uv(u, ya)), (at(l, ra, ya), n(l), uv(u + w, ya)), (at(l, rb, yb), n(l), uv(u + w, yb)), (at(k, rb, yb), n(k), uv(u, yb))];
            for i in [0, 1, 2, 0, 2, 3] {
                push_vertex(out, p[i].0, p[i].2, light, p[i].1, 0.0);
            }
        }
    }
}

/// A thin bar between two places.
pub(super) fn bar(out: &mut Vec<f32>, a: V3, b: V3, thick: f32, tile: block::Id) {
    let way = sub(b, a);
    let long = length(way).max(1e-4);
    let along = scale(way, 1.0 / long);
    let side = normalize(cross(along, if along[1].abs() > 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    cube(out, scale(add(a, b), 0.5), [side, along, cross(side, along)], [thick, long * 0.5, thick], tile, 0.9);
}

fn bench(out: &mut Vec<f32>, foot: V3) {
    // Thick boards that have seen much work, also around the corner.
    for (k, z) in [6.64f32, 6.94, 7.24].into_iter().enumerate() {
        cube(out, add(foot, [-5.0, TOP - 0.035, z]), UP, [2.5, 0.035 + 0.003 * (k % 2) as f32, 0.146], WOOD_PLANKS, 0.95);
    }
    for x in [-7.35f32, -7.05, -6.75] {
        cube(out, add(foot, [x, TOP - 0.036, 5.48]), UP, [0.146, 0.035, 0.99], WOOD_PLANKS, 0.95);
    }
    for (x, z) in [(-2.62, 6.62), (-2.62, 7.3), (-5.2, 6.62), (-5.2, 7.3), (-6.72, 4.62), (-7.38, 4.62), (-7.38, 7.3)] {
        cube(out, add(foot, [x, 0.44, z]), UP, [0.055, 0.44, 0.055], WOOD_LOG, 0.9);
    }
    cube(out, add(foot, [-3.9, 0.8, 6.56]), UP, [1.24, 0.075, 0.02], WOOD_PLANKS, 0.9);
    // Two drawers, one is not quite closed.
    for (x, open) in [(-4.55f32, 0.0f32), (-3.3, 0.05)] {
        cube(out, add(foot, [x, 0.8, 6.53 - open]), UP, [0.42, 0.066, 0.025 + open * 0.5], WOOD_PLANKS, 0.95);
        cube(out, add(foot, [x, 0.8, 6.485 - open * 1.5]), UP, [0.05, 0.012, 0.014], textures::METAL, 0.95);
    }
    // A board below with boxes.
    cube(out, add(foot, [-3.9, 0.2, 6.96]), UP, [1.26, 0.02, 0.33], WOOD_PLANKS, 0.9);
    for (x, half, tile) in [(-4.7f32, [0.24, 0.15, 0.2], WOOD_PLANKS), (-4.05, [0.17, 0.11, 0.16], textures::METAL), (-3.1, [0.2, 0.17, 0.2], WOOD_PLANKS)] {
        cube(out, add(foot, [x, 0.22 + half[1], 6.98]), UP, half, tile, 0.85);
        cube(out, add(foot, [x, 0.22 + half[1] * 1.3, 6.98 - half[2]]), UP, [0.06, 0.014, 0.012], textures::DARK, 0.9);
    }
}

/// Strokes of a digit in a box of the size 0.6 by 1.
fn digit(c: char) -> &'static [&'static [[f32; 2]]] {
    match c {
        '0' => &[&[[0.15, 0.0], [0.45, 0.0], [0.6, 0.2], [0.6, 0.8], [0.45, 1.0], [0.15, 1.0], [0.0, 0.8], [0.0, 0.2], [0.15, 0.0]]],
        '1' => &[&[[0.12, 0.8], [0.32, 1.0], [0.32, 0.0]]],
        '6' => &[&[[0.52, 0.94], [0.3, 1.0], [0.08, 0.78], [0.0, 0.3], [0.15, 0.0], [0.45, 0.0], [0.6, 0.2], [0.6, 0.38], [0.45, 0.56], [0.15, 0.56], [0.02, 0.4]]],
        '9' => &[&[[0.08, 0.06], [0.3, 0.0], [0.52, 0.22], [0.6, 0.7], [0.45, 1.0], [0.15, 1.0], [0.0, 0.8], [0.0, 0.62], [0.15, 0.44], [0.45, 0.44], [0.58, 0.6]]],
        _ => &[],
    }
}

fn computer(out: &mut Vec<f32>, foot: V3) {
    let [right, up, near] = FACING;
    let at = |r: f32, u: f32, o: f32| add(foot, add(add(scale(right, r), scale(up, u)), scale(near, o)));
    // The lower part with its front plate, between two sides of wood.
    cube(out, at(0.0, 0.09, -0.04), FACING, [0.3, 0.07, 0.24], textures::METAL, 0.9);
    for r in [-0.32f32, 0.32] {
        cube(out, at(r, 0.09, -0.04), FACING, [0.02, 0.085, 0.26], WOOD_LOG, 0.95);
    }
    for (r, o) in [(-0.26, 0.15), (0.26, 0.15), (-0.26, -0.22), (0.26, -0.22)] {
        cube(out, at(r, 0.01, o), FACING, [0.025, 0.012, 0.025], textures::DARK, 0.9);
    }
    // Four wheels with numbers.
    cube(out, at(-0.12, 0.09, 0.2), FACING, [0.1, 0.034, 0.004], textures::DARK, 0.8);
    for i in 0..4 {
        for k in 0..5 {
            let (s, c) = sin_cos((k as f32 - 2.0) * 0.55);
            cube(out, at(-0.186 + i as f32 * 0.044, 0.09 + s * 0.028, 0.18 + c * 0.032), [right, add(scale(up, c), scale(near, -s)), add(scale(near, c), scale(up, s))], [0.016, 0.008, 0.004], SNOW, 0.8);
        }
    }
    // A switch, and the plate of who built it.
    cube(out, at(0.24, 0.09, 0.205), FACING, [0.014, 0.024, 0.012], textures::RED, 0.95);
    cube(out, at(0.1, 0.09, 0.2015), FACING, [0.075, 0.03, 0.002], textures::SHIRT + 2, 0.95);
    let mut x = 0.052;
    for c in "1960".chars() {
        for stroke in digit(c) {
            for pair in stroke.windows(2) {
                let on = |[a, b]: [f32; 2]| at(x + a * 0.034, 0.072 + b * 0.036, 0.2042);
                bar(out, on(pair[0]), on(pair[1]), 0.0021, textures::DARK);
            }
        }
        x += 0.027;
    }
    // The case of the screen gets narrow to the back.
    let ring = |o: f32, w: f32, low: f32, high: f32| [at(-w, low, o), at(w, low, o), at(w, high, o), at(-w, high, o)];
    let hull = [ring(0.2, 0.275, 0.17, 0.61), ring(0.0, 0.275, 0.17, 0.61), ring(-0.27, 0.17, 0.19, 0.5)];
    let (u0, v0, u1, v1) = textures::block_uv(textures::METAL);
    let uv = [(0.1, 0.1), (0.4, 0.1), (0.4, 0.4), (0.1, 0.4)].map(|(u, v)| (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v));
    for pair in hull.windows(2) {
        for (i, n) in [scale(up, -1.0), right, up, scale(right, -1.0)].into_iter().enumerate() {
            let j = (i + 1) % 4;
            let p = [pair[0][i], pair[0][j], pair[1][j], pair[1][i]];
            let face = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            quad(out, p, uv, 0.9, if dot(face, n) < 0.0 { scale(face, -1.0) } else { face });
        }
    }
    quad(out, hull[2], uv, 0.8, scale(near, -1.0));
    for i in 0..6 {
        cube(out, at(0.0, 0.6125, 0.12 - i as f32 * 0.045), FACING, [0.18, 0.002, 0.009], textures::DARK, 0.8);
    }
    // A frame, and a screen that bulges a little.
    let [w, h] = [PICTURE[0] + 0.02, PICTURE[1] + 0.02];
    for (r, u, half) in [(0.0, 0.4 + h + 0.02, [w + 0.045, 0.024, 0.03]), (0.0, 0.4 - h - 0.02, [w + 0.045, 0.024, 0.03]), (-w - 0.02, 0.4, [0.024, h + 0.04, 0.03]), (w + 0.02, 0.4, [0.024, h + 0.04, 0.03])] {
        cube(out, at(r, u, 0.215), FACING, half, textures::METAL, 1.0);
    }
    let (u0, v0, u1, v1) = textures::block_uv(textures::DARK);
    const PARTS: usize = 6;
    for i in 0..PARTS {
        for j in 0..PARTS {
            let on = |i: usize, j: usize| {
                let (a, b) = (i as f32 / PARTS as f32 * 2.0 - 1.0, j as f32 / PARTS as f32 * 2.0 - 1.0);
                (at(a * w, 0.4 + b * h, 0.203 + 0.008 * (1.0 - a * a) * (1.0 - b * b)), normalize(add(near, add(scale(right, a * 0.12), scale(up, b * 0.1)))))
            };
            for (i, j) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j), (i + 1, j + 1), (i, j + 1)] {
                let (p, n) = on(i, j);
                // Below zero light polishes.
                push_vertex(out, p, (-(u0 + (u1 - u0) * 0.4), v0 + (v1 - v0) * 0.4), 0.9, n, -0.8);
            }
        }
    }
    // Keys before it, on a plate that leans to who writes.
    let (s, c) = sin_cos(0.13);
    let lean = [right, add(scale(up, c), scale(near, s)), add(scale(near, c), scale(up, -s))];
    let key = |r: f32, u: f32, o: f32| add(at(0.0, 0.034, 0.33), add(add(scale(lean[0], r), scale(lean[1], u)), scale(lean[2], o)));
    cube(out, key(0.0, 0.0, 0.0), lean, [0.27, 0.018, 0.105], textures::METAL, 0.9);
    for row in 0..4 {
        for i in 0..13 {
            let r = -0.234 + i as f32 * 0.038 + row as f32 * 0.005;
            cube(out, key(r, 0.024, -0.075 + row as f32 * 0.037), lean, [0.0155, 0.009, 0.015], if (i + row) % 12 == 0 { textures::HAIR } else { SNOW }, 0.85);
        }
    }
    cube(out, key(0.0, 0.023, 0.078), lean, [0.12, 0.008, 0.013], SNOW, 0.85);
}

/// A soldering iron in its stand, and a roll of tin.
fn iron(out: &mut Vec<f32>, foot: V3) {
    cube(out, add(foot, [0.0, 0.012, 0.0]), UP, [0.09, 0.012, 0.075], textures::DARK, 0.9);
    let way = normalize([0.55, 0.62, -0.5]);
    let hold = add(foot, [-0.02, 0.05, 0.02]);
    let side = normalize(cross(way, [0.0, 1.0, 0.0]));
    let over = cross(side, way);
    // The wire of the stand winds around the hot end.
    const TURNS: usize = 72;
    let coil = |i: usize| { let k = i as f32 / TURNS as f32; let (s, c) = sin_cos(k * 6.0 * core::f32::consts::TAU); let r = 0.02 + 0.014 * k; add(add(hold, scale(way, k * 0.15)), add(scale(side, s * r), scale(over, c * r))) };
    for i in 0..TURNS {
        bar(out, coil(i), coil(i + 1), 0.0022, textures::METAL);
    }
    let on = |k: f32| add(hold, scale(way, k));
    bar(out, on(0.0), on(0.17), 0.005, textures::COPPER_LIVE);
    bar(out, on(0.17), on(0.2), 0.016, textures::METAL);
    bar(out, on(0.2), on(0.34), 0.0155, textures::RED);
    // Its cord lies over the bench.
    let cord = [on(0.34), add(foot, [0.3, 0.16, -0.12]), add(foot, [0.38, 0.03, 0.0]), add(foot, [0.33, 0.006, 0.18]), add(foot, [0.12, 0.006, 0.3]), add(foot, [-0.1, 0.006, 0.4])];
    for pair in cord.windows(2) {
        bar(out, pair[0], pair[1], 0.006, textures::DARK);
    }
    let roll = add(foot, [-0.3, 0.0, 0.1]);
    lathe(out, roll, &[[0.0, 0.006], [0.055, 0.006], [0.055, 0.014], [0.03, 0.014], [0.042, 0.02], [0.042, 0.06], [0.03, 0.066], [0.055, 0.066], [0.055, 0.074], [0.0, 0.074]], textures::METAL, 0.95);
}

/// Plans with thin lines: one lies under the tools, one hangs at the wall.
fn plans(out: &mut Vec<f32>, foot: V3) {
    let (s, c) = sin_cos(0.12);
    plan(out, add(foot, [-4.05, TOP + 0.004, 6.82]), [[-c, 0.0, s], [-s, 0.0, -c], [0.0, 1.0, 0.0]], [0.24, 0.17], 1);
    let (s, c) = sin_cos(-0.3);
    plan(out, add(foot, [-7.02, TOP + 0.004, 5.0]), [[-s, 0.0, -c], [c, 0.0, -s], [0.0, 1.0, 0.0]], [0.24, 0.17], 2);
    plan(out, add(foot, [-7.488, 1.75, 5.0]), [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]], [0.36, 0.26], 3);
    // A pencil on the first.
    let (a, b) = (add(foot, [-4.16, TOP + 0.014, 6.72]), add(foot, [-4.01, TOP + 0.014, 6.78]));
    bar(out, a, b, 0.0045, textures::SHIRT + 2);
}

/// Paper with a circuit drawn on it.
fn plan(out: &mut Vec<f32>, middle: V3, axes: [V3; 3], half: [f32; 2], seed: i32) {
    cube(out, middle, axes, [half[0], half[1], 0.0015], SNOW, 0.95);
    let at = |x: f32, y: f32| add(middle, add(add(scale(axes[0], x * half[0]), scale(axes[1], y * half[1])), scale(axes[2], 0.0018)));
    let thin = 0.0014 + half[0] * 0.0022;
    let mut line = |a: [f32; 2], b: [f32; 2]| bar(out, at(a[0], a[1]), at(b[0], b[1]), thin, textures::TROUSERS);
    for y in [-0.7f32, 0.72] {
        line([-0.82, y], [0.82, y]);
    }
    // Branches between the two rails, each with one or two parts.
    for i in 0..7 {
        let own = hash(i, seed, 71);
        let x = -0.78 + i as f32 * 0.26;
        let y = -0.35 + 0.6 * unit(own, 0);
        let (w, h) = (0.045, 0.13);
        line([x, -0.7], [x, y - h]);
        line([x, y + h], [x, 0.72]);
        match own >> 12 & 3 {
            0 | 1 => {
                for (a, b) in [([x - w, y - h], [x + w, y - h]), ([x + w, y - h], [x + w, y + h]), ([x + w, y + h], [x - w, y + h]), ([x - w, y + h], [x - w, y - h])] {
                    line(a, b);
                }
            }
            2 => {
                line([x - w * 1.6, y - 0.03], [x + w * 1.6, y - 0.03]);
                line([x - w * 1.6, y + 0.03], [x + w * 1.6, y + 0.03]);
                line([x, y - h], [x, y - 0.03]);
                line([x, y + 0.03], [x, y + h]);
            }
            _ => {
                line([x - w * 1.4, y - h], [x + w * 1.4, y - h]);
                line([x - w * 1.4, y - h], [x, y + h]);
                line([x + w * 1.4, y - h], [x, y + h]);
            }
        }
        if i < 6 && own >> 16 & 1 == 0 {
            let k = -0.55 + 0.14 * unit(own, 20);
            line([x, k], [x + 0.26, k]);
        }
    }
    line([0.42, -0.88], [0.86, -0.88]);
}

/// Screws, nuts and other small parts, every kind in a jar of its own.
fn jars(out: &mut Vec<f32>, foot: V3) {
    // Two boards at the wall beside the window of the short side.
    for (n, y) in [1.42f32, 1.86].into_iter().enumerate() {
        cube(out, add(foot, [-7.36, y, 6.35]), UP, [0.14, 0.018, 0.78], WOOD_PLANKS, 0.95);
        for z in [5.75f32, 6.95] {
            cube(out, add(foot, [-7.47, y - 0.08, z]), UP, [0.02, 0.08, 0.02], WOOD_LOG, 0.9);
            bar(out, add(foot, [-7.46, y - 0.15, z]), add(foot, [-7.27, y - 0.02, z]), 0.013, WOOD_LOG);
        }
        for i in 0..7 {
            let own = hash(i, n as i32, 72);
            let at = add(foot, [-7.36 + 0.02 * (unit(own, 0) - 0.5), y + 0.018, 5.72 + i as f32 * 0.205 + 0.02 * unit(own, 8)]);
            jar(out, at, 0.074, 0.19, own);
        }
    }
}

const PARTS: [block::Id; 5] = [textures::METAL, textures::COPPER_LIVE, textures::DARK, textures::SHIRT + 2, textures::METAL];

fn jar(out: &mut Vec<f32>, foot: V3, r: f32, tall: f32, own: u32) {
    let tile = PARTS[own as usize % PARTS.len()];
    let full = tall * (0.3 + 0.45 * unit(own, 4));
    lathe(out, foot, &[[r * 0.88, 0.006], [r * 0.88, full], [0.0, full + 0.006]], tile, 0.5);
    // They lie across each other.
    for i in 0..70 {
        let n = hash(i, own as i32, 73);
        let (s, c) = sin_cos(unit(n, 0) * core::f32::consts::TAU);
        let on_top = i < 22;
        let far = if on_top { r * 0.8 * sqrt(unit(n, 8)) } else { r * 0.885 };
        let y = if on_top { full + 0.004 } else { 0.012 + (full - 0.012) * unit(n, 8) };
        let middle = add(foot, [s * far, y, c * far]);
        let lean = (unit(n, 16) - 0.5) * 2.6;
        let (ls, lc) = sin_cos(lean);
        let way = if on_top { normalize([lc, 0.3 * (unit(n, 24) - 0.3), ls]) } else { normalize([c * lc, ls, -s * lc]) };
        let long = scale(way, 0.011 + 0.007 * unit(own, 20));
        bar(out, sub(middle, long), add(middle, long), 0.0028, tile);
        let head = add(middle, long);
        bar(out, head, add(head, scale(way, 0.003)), 0.0058, tile);
    }
    pane(out, foot, &[[r, 0.0], [r, tall * 0.86], [r * 0.8, tall * 0.95]], 5);
    lathe(out, add(foot, [0.0, tall * 0.93, 0.0]), &[[0.0, 0.0], [r * 0.86, 0.0], [r * 0.86, 0.026], [0.0, 0.03]], if own >> 9 & 1 == 0 { textures::METAL } else { textures::RED }, 0.95);
}

/// The glass of a round thing: only where it catches the light.
fn pane(out: &mut Vec<f32>, foot: V3, rings: &[[f32; 2]], many: usize) {
    let ([low, a], [high, b]) = (rings[0], rings[rings.len() - 1]);
    for [r, y] in [[low, a + 0.004], [high, b]] {
        lathe(out, add(foot, [0.0, y - 0.002, 0.0]), &[[r - 0.004, 0.0], [r, 0.0], [r, 0.004], [r - 0.004, 0.004]], SNOW, 1.0);
    }
    for i in 0..many {
        let (s, c) = sin_cos((i as f32 + 0.35) / many as f32 * core::f32::consts::TAU);
        for pair in rings.windows(2) {
            let at = |[r, y]: [f32; 2]| add(foot, [s * r, y, c * r]);
            bar(out, at(pair[0]), at(pair[1]), 0.0011, SNOW);
        }
    }
}

/// Plaster on the walls, boards at their foot and beams below the ceiling.
fn walls(out: &mut Vec<f32>, foot: V3) {
    const HIGH: f32 = 4.99;
    // Where each wall begins, which way it goes, where it looks to, how long it
    // is, and the hole in it: from, to, low and high.
    let sides: [(V3, V3, V3, f32, Option<[f32; 4]>); 4] = [
        ([-1.5, 0.0, 7.5], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], 6.0, Some([2.0, 4.0, 1.0, 3.0])),
        ([-7.5, 0.0, 7.5], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], 6.0, Some([3.0, 4.0, 1.0, 3.0])),
        ([-7.5, 0.0, 1.5], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 6.0, None),
        ([-1.5, 0.0, 1.5], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], 6.0, Some([2.0, 4.0, 0.0, 3.0])),
    ];
    for (from, way, look, long, hole) in sides {
        let mut part = |a: f32, b: f32, low: f32, high: f32, tile: block::Id, off: f32| {
            if b - a > 0.01 && high - low > 0.01 {
                sheet(out, &[[a, low], [b, low], [b, high], [a, high]], tile, |[u, v]| (add(add(foot, from), add(add(scale(way, u), [0.0, v, 0.0]), scale(look, off))), look), |_| true);
            }
        };
        let [a, b, low, high] = hole.unwrap_or([long, long, 0.0, HIGH]);
        for (tile, bottom, top, off) in [(PLASTER, 0.0f32, HIGH, 0.012), (WOOD_PLANKS, 0.0, 0.94, 0.03)] {
            part(0.0, a, bottom, top, tile, off);
            part(b, long, bottom, top, tile, off);
            part(a, b, bottom, low.min(top), tile, off);
            part(a, b, high.min(top), top, tile, off);
        }
        // A rail on the boards, and a frame around the hole.
        let mut wood = |a: f32, b: f32, low: f32, high: f32, thick: f32| {
            let middle = add(add(foot, from), add(add(scale(way, (a + b) * 0.5), [0.0, (low + high) * 0.5, 0.0]), scale(look, thick * 0.5)));
            cube(out, middle, [way, [0.0, 1.0, 0.0], look], [(b - a) * 0.5, (high - low) * 0.5, thick * 0.5], WOOD_LOG, 0.95);
        };
        wood(0.0, a, 0.94, 0.985, 0.06);
        wood(b, long, 0.94, 0.985, 0.06);
        if hole.is_some() {
            wood(a - 0.11, a, low, high, 0.075);
            wood(b, b + 0.11, low, high, 0.075);
            wood(a - 0.16, b + 0.16, high, high + 0.13, 0.09);
        }
    }
    for z in [2.5f32, 4.5, 6.5] {
        cube(out, add(foot, [-4.5, HIGH - 0.11, z]), UP, [3.0, 0.11, 0.1], WOOD_LOG, 0.9);
    }
}

/// One sunflower in a glass of water. It looks into the room.
fn vase(out: &mut Vec<f32>, foot: V3) {
    pane(out, foot, &[[0.066, 0.0], [0.08, 0.25]], 9);
    lathe(out, foot, &[[0.0, 0.004], [0.064, 0.004], [0.064, 0.012], [0.0, 0.014]], SNOW, 0.7);
    super::sunflower::cut(out, add(foot, [0.02, 0.01, 0.0]), normalize([-0.25, 0.3, -1.0]));
}
