//! What lies between a place and the sky. Rain and snow stay away below any
//! roof, and the shaders tell it by the light of the sky, see `FS_TERRAIN`.

use alloc::vec::Vec;

use crate::block;
use crate::world::World;

/// Below this much light nothing gets wet or white.
const DRY: f32 = 0.6;
/// Brighter things shine by themselves.
const GLOWS: f32 = 1.5;
/// Where the light of a vertex is.
const LIGHT: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shelter {
    Open,
    Glass,
    Roof,
}

impl Shelter {
    /// Share of the light of the sky.
    pub fn light(self) -> f32 {
        match self {
            Self::Open => 1.0,
            Self::Glass => DRY,
            Self::Roof => 0.5,
        }
    }

    /// Darken what was built as if it stood outside.
    pub fn cover(self, vertices: &mut [f32]) {
        if self == Self::Open {
            return;
        }
        for v in vertices.chunks_exact_mut(super::FLOATS_PER_VERTEX).filter(|v| v[LIGHT] < GLOWS) {
            v[LIGHT] = (v[LIGHT] * self.light()).min(DRY);
        }
    }
}

/// The highest roof and the highest pane of each column of a chunk, with a
/// margin of one.
pub struct Roofs {
    tops: Vec<[i32; 2]>,
    corner: [i32; 2],
}

impl Roofs {
    pub fn new(world: &World, cx: i32, cz: i32) -> Self {
        let corner = [cx * 16 - 1, cz * 16 - 1];
        let solid = |id| block::is_solid(id) && !block::is_furniture(id) && !block::is_leaves(id) && !block::is_glass(id);
        let tops = (0..18 * 18)
            .map(|i| {
                let (x, z) = (corner[0] + i % 18, corner[1] + i / 18);
                let top = world.top(x, z);
                let roof = (0..=top).rev().find(|&y| solid(world.get_block(x, y, z))).unwrap_or(0);
                let pane = (roof + 1..=top).rev().find(|&y| block::is_glass(world.get_block(x, y, z))).unwrap_or(0);
                [roof, pane]
            })
            .collect();
        Self { tops, corner }
    }

    pub fn over(&self, x: i32, y: i32, z: i32) -> Shelter {
        match self.tops.get(((z - self.corner[1]) * 18 + x - self.corner[0]) as usize) {
            Some(&[roof, _]) if y < roof => Shelter::Roof,
            Some(&[_, pane]) if y < pane => Shelter::Glass,
            _ => Shelter::Open,
        }
    }
}
