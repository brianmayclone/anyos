//! Round bodies are closed, smooth and as fine as asked for, and the light
//! remembered for corners is the light of their place.
#![allow(dead_code)]
extern crate alloc;

#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/render/skin.rs"]
mod skin;

use math::*;
use skin::{Ring, Skin, Stand};
use std::collections::BTreeMap;

const CORNER: usize = 10;
const TILE: [f32; 4] = [0.125, 0.25, 0.1875, 0.3125];

fn stand(sides: usize) -> Stand {
    Stand { pos: [10.0, 64.0, -30.0], turn: Turn::facing([1.0, 0.0, 0.4]), size: 0.9, hurt: false, sides }
}

fn body() -> Vec<Ring> {
    vec![([0.0, 0.0, 0.0], 0.2, 0.2), ([0.0, 0.3, 0.0], 0.3, 0.25), ([0.0, 0.6, -0.1], 0.28, 0.2), ([0.0, 0.8, -0.1], 0.1, 0.1), ([0.0, 0.9, -0.1], 0.05, 0.05)]
}

fn skin_of(skin: &mut Skin, sides: usize, rough: f32) -> Vec<f32> {
    let mut out = vec![];
    skin.tube(&mut out, &stand(sides), &body(), TILE, rough);
    out
}

/// Every edge belongs to two triangles, so nobody can look inside.
#[test]
fn a_body_has_no_holes() {
    for (sides, rough) in [(12, 0.0), (12, 0.055), (5, 0.0), (4, 0.0)] {
        let out = skin_of(&mut Skin::default(), sides, rough);
        let place = |v: &[f32]| [v[0], v[1], v[2]].map(|c| (c * 8192.0).round() as i64);
        let mut edges: BTreeMap<_, i32> = BTreeMap::new();
        for t in out.chunks_exact(3 * CORNER) {
            let p: Vec<_> = t.chunks_exact(CORNER).map(place).collect();
            for k in 0..3 {
                *edges.entry((p[k], p[(k + 1) % 3])).or_default() += 1;
                *edges.entry((p[(k + 1) % 3], p[k])).or_default() -= 1;
            }
        }
        assert!(edges.values().all(|n| *n == 0), "{sides} sides");
    }
}

#[test]
fn far_bodies_are_coarser_and_stay_on_their_tile() {
    let mut skin = Skin::default();
    let count = |out: &[f32]| out.len() / CORNER;
    // Four tubes between five rings and two ends.
    assert_eq!(count(&skin_of(&mut skin, 12, 0.0)), 4 * 12 * 6 + 2 * 12 * 3);
    // Only the ends and the middle are left.
    assert_eq!(count(&skin_of(&mut skin, 4, 0.0)), 2 * 4 * 6 + 2 * 4 * 3);
    for v in skin_of(&mut skin, 8, 0.055).chunks_exact(CORNER) {
        assert!((TILE[0]..=TILE[2]).contains(&-v[3]) && (TILE[1]..=TILE[3]).contains(&v[4]));
        assert!((length([v[6], v[7], v[8]]) - 1.0).abs() < 1e-3);
    }
}

/// Tables of the last tube must not show in the next one.
#[test]
fn what_is_kept_changes_nothing() {
    let mut kept = Skin::default();
    for sides in [12, 4, 8, 12, 5, 4, 14] {
        for rough in [0.0, 0.055] {
            assert_eq!(skin_of(&mut kept, sides, rough), skin_of(&mut Skin::default(), sides, rough));
        }
    }
}

/// Graphics cards leave out triangles that face away. The visible side is the
/// outer one, whichever way a tube goes.
#[test]
fn the_outside_is_what_one_sees() {
    let ways = [[0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [-1.0, 0.2, 0.0], [0.0, -0.8, -0.6]];
    for way in ways {
        let rings: Vec<Ring> = (0..4).map(|i| (scale(way, i as f32 * 0.3), 0.2, 0.15)).collect();
        let mut out = vec![];
        Skin::default().tube(&mut out, &stand(12), &rings, TILE, 0.0);
        for t in out.chunks_exact(3 * CORNER) {
            let p = |k: usize| [t[k * CORNER], t[k * CORNER + 1], t[k * CORNER + 2]];
            let faces = cross(sub(p(1), p(0)), sub(p(2), p(0)));
            assert!(dot(faces, [t[6], t[7], t[8]]) > 0.0, "inside out along {way:?}");
        }
    }
}

/// Hair and cloth read one grain per corner, in the same order.
#[test]
fn the_grain_follows_the_corners() {
    for sides in [12, 5, 4] {
        let mut skin = Skin::default();
        let out = skin_of(&mut skin, sides, 0.0);
        let mut grain = vec![];
        skin.grain(1.0, &body(), 2.0, [0.5; 3], &mut grain);
        assert_eq!(grain.len() / 9, out.len() / CORNER, "{sides}");
        for g in grain.chunks_exact(9) {
            assert!((length([g[0], g[1], g[2]]) - 1.0).abs() < 1e-3 && g[3] == 2.0 && g[7] >= 0.0 && g[8] >= 0.0);
        }
    }
}
