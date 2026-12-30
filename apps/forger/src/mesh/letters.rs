//! Letters cut into wood and metal.

use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::math::*;

/// Letters cut with a knife, in the middle of a board.
pub fn carve(out: &mut Vec<f32>, words: &str, tall: f32, middle: V3, axes: [V3; 3]) {
    cut(out, words, tall, middle, axes, 0.07, [(textures::DARK, 0.42), (textures::STRAW, 1.0)]);
}

/// Broad letters filled with black, in a plate of metal.
pub fn engrave(out: &mut Vec<f32>, words: &str, tall: f32, middle: V3, axes: [V3; 3]) {
    cut(out, words, tall, middle, axes, 0.085, [(textures::DARK, 0.3), (textures::DARK, 0.3)]);
}

fn cut(out: &mut Vec<f32>, words: &str, tall: f32, middle: V3, axes: [V3; 3], broad: f32, sides: [(crate::block::Id, f32); 2]) {
    let wide: f32 = words.chars().map(|c| letter(c).0 + GAP).sum::<f32>() - GAP;
    // A cut has a steep wall in the shadow and one of fresh wood that takes the
    // light.
    let spot = |tile| { let (u0, v0, u1, v1) = textures::block_uv(tile); (-(u0 + (u1 - u0) * 0.52), v0 + (v1 - v0) * 0.12) };
    let walls = [(spot(sides[0].0), sides[0].1, 1.0), (spot(sides[1].0), sides[1].1, -0.62)];
    let mut x = -wide * 0.5;
    for (i, c) in words.chars().enumerate() {
        let (width, strokes) = letter(c);
        // No hand cuts every letter alike.
        let n = hash(i as i32, c as i32, 5);
        let (rise, tilt) = ((unit(n, 0) - 0.5) * 0.09, (unit(n, 8) - 0.5) * 0.12);
        for stroke in strokes {
            for pair in stroke.windows(2) {
                let point = |[a, b]: [f32; 2]| [(x + a + tilt * b) * tall, (b + rise - 0.4) * tall];
                let (a, b) = (point(pair[0]), point(pair[1]));
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let long = sqrt(dx * dx + dy * dy).max(1e-5);
                // The blade goes in and comes out in a point.
                let over = 0.047 * tall / long;
                let deep = broad * tall * (0.85 + 0.3 * unit(n, 16));
                // To the upper side of the board.
                let (sx, sy) = if dx > 0.0 { (-dy / long, dx / long) } else { (dy / long, -dx / long) };
                let on = |t: f32, k: f32| add(middle, add(scale(axes[0], a[0] + dx * t + sx * k * deep), scale(axes[1], a[1] + dy * t + sy * k * deep)));
                for (uv, light, side) in walls {
                    let p = [on(-over, 0.0), on(1.0 + over, 0.0), on(0.86, side), on(0.12, side)];
                    let tilt = add(scale(axes[0], -sx * side), scale(axes[1], -sy * side));
                    let n = normalize(add(axes[2], scale(tilt, 0.9)));
                    let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), axes[2]) > 0.0;
                    for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                        push_vertex(out, p[i], uv, light, n, 0.0);
                    }
                }
            }
        }
        x += width + GAP;
    }
}

/// Between two letters, as a part of their height.
const GAP: f32 = 0.2;

/// Width and cuts of a letter, for a capital of the height 1.
fn letter(c: char) -> (f32, &'static [&'static [[f32; 2]]]) {
    match c {
        'L' => (0.5, &[&[[0.0, 1.0], [0.02, 0.0], [0.5, 0.03]]]),
        'i' => (0.04, &[&[[0.0, 0.62], [0.02, 0.0]], &[[0.0, 0.84], [0.01, 0.92]]]),
        'e' => (0.42, &[&[[0.05, 0.32], [0.42, 0.37], [0.35, 0.6], [0.15, 0.62], [0.02, 0.34], [0.1, 0.05], [0.4, 0.06]]]),
        'b' => (0.42, &[&[[0.0, 1.0], [0.02, 0.0]], &[[0.02, 0.48], [0.24, 0.62], [0.42, 0.36], [0.3, 0.03], [0.02, 0.04]]]),
        'r' => (0.32, &[&[[0.0, 0.62], [0.02, 0.0]], &[[0.02, 0.42], [0.16, 0.61], [0.32, 0.57]]]),
        'm' => (0.6, &[&[[0.0, 0.62], [0.02, 0.0]], &[[0.02, 0.48], [0.18, 0.62], [0.3, 0.5], [0.31, 0.0]], &[[0.31, 0.48], [0.46, 0.62], [0.58, 0.5], [0.6, 0.0]]]),
        't' => (0.3, &[&[[0.13, 0.92], [0.13, 0.1], [0.3, 0.02]], &[[0.0, 0.62], [0.3, 0.63]]]),
        'd' => (0.42, &[&[[0.42, 1.0], [0.41, 0.0]], &[[0.41, 0.48], [0.18, 0.62], [0.0, 0.34], [0.12, 0.03], [0.41, 0.07]]]),
        'A' => (0.6, &[&[[0.0, 0.0], [0.29, 1.0], [0.6, 0.0]], &[[0.1, 0.34], [0.5, 0.35]]]),
        'B' => (0.5, &[&[[0.0, 1.0], [0.02, 0.0]], &[[0.0, 0.99], [0.3, 0.98], [0.42, 0.78], [0.3, 0.55], [0.02, 0.53]], &[[0.3, 0.55], [0.5, 0.28], [0.34, 0.02], [0.02, 0.0]]]),
        'C' => (0.56, &[&[[0.55, 0.85], [0.34, 1.0], [0.08, 0.8], [0.0, 0.45], [0.12, 0.1], [0.35, 0.0], [0.56, 0.14]]]),
        'F' => (0.46, &[&[[0.0, 1.0], [0.02, 0.0]], &[[0.0, 0.99], [0.46, 0.98]], &[[0.02, 0.54], [0.36, 0.55]]]),
        'M' => (0.7, &[&[[0.0, 0.0], [0.04, 1.0], [0.35, 0.34], [0.66, 1.0], [0.7, 0.0]]]),
        'a' => (0.42, &[&[[0.4, 0.5], [0.2, 0.62], [0.0, 0.34], [0.12, 0.03], [0.4, 0.12]], &[[0.41, 0.62], [0.42, 0.0]]]),
        'c' => (0.38, &[&[[0.38, 0.52], [0.2, 0.62], [0.0, 0.34], [0.12, 0.04], [0.38, 0.09]]]),
        'g' => (0.42, &[&[[0.41, 0.48], [0.2, 0.62], [0.0, 0.34], [0.12, 0.05], [0.41, 0.14]], &[[0.41, 0.62], [0.42, -0.18], [0.24, -0.32], [0.04, -0.24]]]),
        'h' => (0.4, &[&[[0.0, 1.0], [0.02, 0.0]], &[[0.02, 0.46], [0.22, 0.62], [0.38, 0.48], [0.4, 0.0]]]),
        'l' => (0.05, &[&[[0.0, 1.0], [0.03, 0.0]]]),
        'n' => (0.4, &[&[[0.0, 0.62], [0.02, 0.0]], &[[0.02, 0.46], [0.22, 0.62], [0.38, 0.48], [0.4, 0.0]]]),
        'o' => (0.44, &[&[[0.2, 0.62], [0.0, 0.34], [0.14, 0.03], [0.36, 0.08], [0.44, 0.36], [0.2, 0.62]]]),
        's' => (0.34, &[&[[0.33, 0.54], [0.16, 0.62], [0.03, 0.48], [0.3, 0.22], [0.18, 0.02], [0.0, 0.08]]]),
        'u' => (0.4, &[&[[0.0, 0.62], [0.02, 0.16], [0.18, 0.02], [0.38, 0.16]], &[[0.39, 0.62], [0.4, 0.0]]]),
        'v' => (0.4, &[&[[0.0, 0.62], [0.2, 0.0], [0.4, 0.62]]]),
        'w' => (0.6, &[&[[0.0, 0.62], [0.16, 0.0], [0.3, 0.46], [0.45, 0.0], [0.6, 0.62]]]),
        'x' => (0.4, &[&[[0.0, 0.62], [0.4, 0.0]], &[[0.39, 0.62], [0.01, 0.0]]]),
        'y' => (0.4, &[&[[0.0, 0.62], [0.2, 0.06]], &[[0.4, 0.62], [0.08, -0.3]]]),
        '.' => (0.04, &[&[[0.0, 0.0], [0.01, 0.07]]]),
        _ => (0.2, &[]),
    }
}
