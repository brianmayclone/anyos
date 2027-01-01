//! A torch: a stick that somebody cut, a head of cloth wound around it, and
//! the heart of its flame. The tongues around that one live, see
//! `render/smoke.rs`.

use super::vegetation::hash;
use super::{block, push_vertex, textures, Vec};
use crate::math::*;

/// Sides of everything round.
const SIDES: usize = 6;

/// A ring: height, radius, and how far it is off the middle.
type Ring = (f32, f32, f32);

const STICK: [Ring; 3] = [(0.0, 0.046, 0.0), (0.26, 0.04, 0.006), (0.56, 0.05, 0.0)];
const HEAD: [Ring; 5] = [(0.5, 0.05, 0.0), (0.54, 0.088, 0.004), (0.66, 0.092, -0.004), (0.72, 0.086, 0.0), (0.76, 0.05, 0.0)];
const FLAME: [Ring; 5] = [(0.69, 0.05, 0.0), (0.76, 0.076, 0.0), (0.85, 0.054, 0.012), (0.93, 0.024, 0.014), (0.99, 0.002, 0.02)];

/// Where its flame begins.
pub const WICK: f32 = 0.74;

pub fn torch(out: &mut Vec<f32>, [x, y, z]: [i32; 3], lit: bool) {
    let turn = (hash(x, y, z) % 64) as f32 * 0.1;
    let middle = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
    lathe(out, middle, turn, &STICK, block::WOOD_LOG, [0.95; 2]);
    // The cloth is black above, where it has burnt. Embers show in a lit one.
    lathe(out, middle, turn, &HEAD[..3], textures::WOOL, [0.62, 0.5]);
    lathe(out, middle, turn, &HEAD[2..], if lit { block::LAVA } else { textures::DARK }, if lit { [1.6, 2.2] } else { [0.9; 2] });
    if lit {
        lathe(out, middle, turn, &FLAME, textures::FLAME, [5.0; 2]);
    }
}

/// Something round that stands upright, lit from one value below to one above.
fn lathe(out: &mut Vec<f32>, middle: V3, turn: f32, rings: &[Ring], tile: block::Id, light: [f32; 2]) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let last = rings.len() - 1;
    let spot = |i: usize, k: usize| {
        let (high, wide, off) = rings[i];
        let (s, c) = sin_cos(turn + k as f32 / SIDES as f32 * core::f32::consts::TAU);
        // How the outline leans tells which way the surface looks.
        let (below, above) = (rings[i.saturating_sub(1)], rings[(i + 1).min(last)]);
        let slope = (below.1 - above.1) / (above.0 - below.0).max(0.01);
        let (up, side) = (i as f32 / last as f32, (k as f32 * 2.0 / SIDES as f32 - 1.0).abs());
        let uv = (-(u0 + (u1 - u0) * (0.05 + side * 0.9)), v1 + (v0 - v1) * (0.05 + up * 0.9));
        (add(middle, [c * wide + off, high, s * wide]), uv, light[0] + (light[1] - light[0]) * up, normalize([c, slope, s]))
    };
    for (i, k) in (0..last).flat_map(|i| (0..SIDES).map(move |k| (i, k))) {
        for (i, k) in [(i, k), (i + 1, k), (i + 1, k + 1), (i, k), (i + 1, k + 1), (i, k + 1)] {
            let (at, uv, light, normal) = spot(i, k);
            push_vertex(out, at, uv, light, normal, 0.0);
        }
    }
}

#[test]
fn a_torch_is_round_and_looks_outwards() {
    for lit in [false, true] {
        let mut out = Vec::new();
        torch(&mut out, [3, 20, -4], lit);
        let mut high = 0.0f32;
        for t in out.chunks_exact(30) {
            let p: [V3; 3] = core::array::from_fn(|i| [t[i * 10], t[i * 10 + 1], t[i * 10 + 2]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            assert!(dot(n, [t[6], t[7], t[8]]) > 0.0 || dot(n, n) < 1e-9, "{p:?}");
            for p in p {
                assert!((p[0] - 3.5).abs() < 0.13 && (p[2] + 3.5).abs() < 0.13 && (20.0..21.0).contains(&p[1]));
                high = high.max(p[1]);
            }
        }
        assert_eq!(high > 20.9, lit);
    }
}
