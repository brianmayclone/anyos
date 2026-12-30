//! Waves on open water. Everything that floats and the shaders of the water
//! know the same ones. The date alone tells where they are, so everybody in a
//! game sees them at the same place.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::{chunk_coord, World, SEA_LEVEL};
use crate::block;
use crate::math::{cell, floor, sin_cos};

/// Direction times wave number, turns in a year and height in a storm. The
/// shaders have the same numbers.
pub const WAVES: [([f32; 2], f32, f32); 3] = [([0.395, 0.143], 3056.0, 0.40), ([0.475, -0.455], 3820.0, 0.23), ([0.20, 0.98], 4737.0, 0.13)];
/// From this depth on waves are as high as they get.
const DEEP: i32 = 5;

#[derive(Clone, Copy, Default, Debug)]
pub struct Sea {
    /// 0 is a mirror, 1 a storm.
    pub force: f32,
    /// How far each wave is, in radians.
    pub phases: [f32; 3],
    /// Whether the surface needs a corner on every block to show them.
    pub fine: bool,
}

impl Sea {
    pub fn follow(&mut self, season: f32, force: f32) {
        self.force = force;
        self.phases = WAVES.map(|(_, turns, _)| {
            let t = season * 0.25 * turns;
            (t - floor(t) as f32) * 2.0 * core::f32::consts::PI
        });
    }

    /// Height of the waves over deep water.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let wave = |i: usize| {
            let ([kx, kz], _, high) = WAVES[i];
            sin_cos((x * kx + z * kz - self.phases[i]) % (2.0 * core::f32::consts::PI)).0 * high
        };
        (wave(0) + wave(1) + wave(2)) * self.force
    }
}

impl World {
    /// The block to draw in a cell. Ships at anchor are drawn elsewhere.
    pub fn seen(&self, x: i32, y: i32, z: i32) -> block::Id {
        if !self.moored.is_empty() {
            if let Some(&id) = self.moored.get(&[x, y, z]) {
                return id;
            }
        }
        self.get_block(x, y, z)
    }

    /// Take over the cells of the ships at anchor.
    pub fn moor(&mut self, cells: BTreeMap<[i32; 3], block::Id>) {
        let before = core::mem::replace(&mut self.moored, cells);
        let other = |a: &BTreeMap<[i32; 3], block::Id>, b: &BTreeMap<[i32; 3], block::Id>| a.iter().filter(|(c, id)| b.get(*c) != Some(*id)).map(|(c, _)| *c).collect::<Vec<_>>();
        for [x, _, z] in other(&before, &self.moored).into_iter().chain(other(&self.moored, &before)) {
            self.rain.column_changed(x, z);
            if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x), chunk_coord(z))) {
                chunk.dirty = true;
            }
            self.mark_neighbor_chunks_dirty(x, z);
        }
    }

    /// How far waves lift the surface at a place, they fade out in shallows.
    pub fn swell(&self, x: f32, z: f32) -> f32 {
        if self.sea.force <= 0.0 {
            return 0.0;
        }
        self.sea.height(x, z) * self.fathom(x, z, DEEP) / DEEP as f32
    }

    /// Blocks of water below a place, at most `most`: the mean of the columns
    /// around a corner, and between the corners without steps.
    pub fn fathom(&self, x: f32, z: f32, most: i32) -> f32 {
        let [x0, _, z0] = cell([x, 0.0, z]);
        let deep = |x: i32, z: i32| (0..most).take_while(|d| self.seen(x, SEA_LEVEL - d, z) == block::WATER).count() as i32;
        let columns: [i32; 9] = core::array::from_fn(|i| deep(x0 + i as i32 % 3 - 1, z0 + i as i32 / 3 - 1));
        let corner = |i: usize| {
            let wet = [0, 1, 3, 4].map(|k| columns[i + k]).into_iter().filter(|d| *d > 0);
            let (sum, n) = wet.fold((0, 0), |(sum, n), d| (sum + d, n + 1));
            sum as f32 / n.max(1) as f32
        };
        let (u, v) = (x - x0 as f32, z - z0 as f32);
        let (a, b) = (corner(0) + (corner(1) - corner(0)) * u, corner(3) + (corner(4) - corner(3)) * u);
        a + (b - a) * v
    }
}
