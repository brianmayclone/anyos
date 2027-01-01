//! Grass that gives way: where somebody goes the blades bend aside, and they
//! stand up again within some seconds. The shader of the land bends them, see
//! `VS_TERRAIN`, here is known where and how much.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::math::*;
use libgl_client as gl;

/// Places the shader knows at a time, one uniform each.
pub const COUNT: usize = 8;
const NAMES: [&str; COUNT] = ["uTread0", "uTread1", "uTread2", "uTread3", "uTread4", "uTread5", "uTread6", "uTread7"];
/// Way between two places of a track, and seconds until grass stands again.
const APART: f32 = 0.55;
const LASTS: f32 = 4.5;
/// Nobody sees blades bend farther away.
const SEEN: f32 = 18.0;

struct Place {
    at: V3,
    wide: f32,
    age: f32,
}

/// Somebody in the grass: who, the feet, and half of the width.
pub type Foot = (u64, V3, f32);

#[derive(Default)]
pub struct Treads {
    tracks: Vec<Place>,
    last: BTreeMap<u64, V3>,
}

impl Treads {
    pub fn step(&mut self, feet: &[Foot], eye: V3, dt: f32) {
        self.tracks.iter_mut().for_each(|p| p.age += dt);
        self.tracks.retain(|p| p.age < LASTS);
        self.last.retain(|who, _| feet.iter().any(|f| f.0 == *who));
        for &(who, at, half) in feet.iter().filter(|f| length(sub(f.1, eye)) < SEEN) {
            let before = self.last.entry(who).or_insert(at);
            if length(sub(at, *before)) >= APART {
                self.tracks.push(Place { at: *before, wide: wide(half), age: 0.0 });
                *before = at;
            }
        }
    }

    /// The places that count most for an eye: where, and how much of the
    /// blades lies down. Those who stand in the grass come first.
    pub fn near(&self, feet: &[Foot], eye: V3) -> [[f32; 4]; COUNT] {
        let mut all: Vec<(f32, [f32; 4])> = feet.iter().map(|f| (length(sub(f.1, eye)) * 0.5, [f.1[0], f.1[1], f.1[2], wide(f.2)])).collect();
        all.extend(self.tracks.iter().map(|p| {
            let left = 1.0 - p.age / LASTS;
            // It gets up quickly at first and slowly at the end.
            let part = left * left * (0.4 + 0.6 * left);
            (length(sub(p.at, eye)) + p.age * 2.0, [p.at[0], p.at[1], p.at[2], p.wide * part])
        }));
        all.retain(|p| p.0 < SEEN);
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = [[0.0; 4]; COUNT];
        out.iter_mut().zip(all).for_each(|(o, p)| *o = p.1);
        out
    }
}

/// How far around a foot the grass gives way.
fn wide(half: f32) -> f32 {
    (half * 1.6 + 0.25).min(1.3)
}

pub fn show(program: u32, places: &[[f32; 4]; COUNT]) {
    for (name, p) in NAMES.iter().zip(places) {
        gl::uniform4f(gl::get_uniform_location(program, name), p[0], p[1], p[2], p[3]);
    }
}

#[test]
fn a_track_fades_and_the_walker_comes_first() {
    let mut t = Treads::default();
    let eye = [0.0, 1.6, 0.0];
    for i in 0..60 {
        t.step(&[(1, [i as f32 * 0.1, 0.0, 0.0], 0.3)], eye, 1.0 / 30.0);
    }
    let feet = [(1, [5.9, 0.0, 0.0], 0.3)];
    let now = t.near(&feet, eye);
    assert!(now.iter().any(|p| p[0] == 5.9 && p[3] == wide(0.3)) && now.iter().filter(|p| p[3] > 0.05).count() >= 6);
    // Where somebody went first the grass stands higher again.
    let mut tracks: Vec<_> = t.tracks.iter().map(|p| (p.at[0], p.age)).collect();
    tracks.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(tracks.windows(2).all(|w| w[0].1 > w[1].1));
    (0..200).for_each(|_| t.step(&feet, eye, 1.0 / 30.0));
    assert!(t.tracks.is_empty());
    // Standing still makes no track, and who has left is forgotten.
    t.step(&[], eye, 0.1);
    assert!(t.last.is_empty() && t.near(&[], eye) == [[0.0; 4]; COUNT]);
}
