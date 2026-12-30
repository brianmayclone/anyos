#![allow(dead_code)]
//! What the shader of the land makes of a triangle, see `FS_TERRAIN` in
//! apps/forger/src/render/gpu_shaders.rs.

use forger_check::textures::{ATLAS_COLS, ATLAS_ROWS};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shown {
    /// Number of the tile, see `textures::slot`.
    Tile(usize),
    /// Rock or sandstone, whatever the tile says.
    Bare,
}

/// All kinds of land, each with a few seeds.
pub fn lands() -> impl Iterator<Item = (u32, u8)> {
    (0..=forger_check::land::NEWEST).flat_map(|land| [7, 4711, 90210].map(|seed| (seed, land)))
}

/// The first value is the normal as the shader sees it.
pub fn tile_of(triangle: &[f32], normal: [f32; 3]) -> Shown {
    let (u, mark) = (triangle[3], triangle[9]);
    if u < 0.0 && mark > 0.01 * 0.99 && mark < 0.085 && 0.57 - normal[1] > 0.1 {
        return Shown::Bare;
    }
    let middle = |k: usize| (0..3).map(|i| triangle[i * 10 + k].abs()).sum::<f32>() / 3.0;
    Shown::Tile((middle(4) * ATLAS_ROWS as f32) as usize * ATLAS_COLS + (middle(3) * ATLAS_COLS as f32) as usize)
}
