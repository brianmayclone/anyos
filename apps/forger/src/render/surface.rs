//! A voxel volume for upward rays from the sea. Each chunk stores two
//! 16³ tiles. Empty texels record the size of their largest aligned empty
//! cube, so one fetch is enough to skip to its exit plane.

use crate::block;
use crate::textures::{face_block_id, slot, Face};
use crate::world::{Chunk, SEA_LEVEL};
use alloc::boxed::Box;

pub(crate) const SIZE: usize = 8 * 16;
pub(crate) const HEIGHT: usize = 32;
pub(crate) const BASE: usize = (SEA_LEVEL + 1) as usize;
pub(crate) type Tile = Box<[[u8; 4]]>;
// Store both side and reciprocal side as exact byte ratios. This avoids
// three divisions per empty-space step in both fragment backends.
const fn skip(side: u8) -> [u8; 4] {
    [0, 0, 128 / side, side]
}

pub(crate) const EMPTY: [u8; 4] = skip(16);

fn index(x: usize, y: usize, z: usize) -> usize {
    (y * 16 + z) * 16 + x
}

/// R and G store the side and underside atlas tiles of the solid voxel.
/// Thin torch geometry is not a full reflecting block. A tile with no
/// occupied voxels needs no storage and leaving it out invalidates old data.
pub(crate) fn build(chunk: &Chunk) -> Option<Tile> {
    if chunk.max_y < BASE {
        return None;
    }
    let mut tile = alloc::vec![skip(1); 16 * 16 * HEIGHT];
    let mut occupied = false;
    for y in 0..HEIGHT.min(chunk.max_y + 1 - BASE) {
        for z in 0..16 {
            for x in 0..16 {
                let id = chunk.get(x, y + BASE, z);
                if block::is_solid(id) {
                    tile[index(x, y, z)] = [
                        slot(face_block_id(id, Face::North)) as u8,
                        slot(face_block_id(id, Face::Bottom)) as u8,
                        0,
                        0,
                    ];
                    occupied = true;
                }
            }
        }
    }
    if !occupied {
        return None;
    }
    // Merge only if all eight child cubes are entirely empty. The first
    // texel of each child then carries exactly the previous level's size.
    for side in [2usize, 4, 8, 16] {
        let half = side / 2;
        let children = [0, 1, 16, 17, 256, 257, 272, 273].map(|i| i * half);
        for y in (0..HEIGHT).step_by(side) {
            for z in (0..16).step_by(side) {
                for x in (0..16).step_by(side) {
                    let i = index(x, y, z);
                    if children.iter().all(|&d| tile[i + d][3] == half as u8) {
                        for iy in y..y + side {
                            for iz in z..z + side {
                                let row = index(x, iy, iz);
                                tile[row..row + side].fill(skip(side as u8));
                            }
                        }
                    }
                }
            }
        }
    }
    Some(tile.into_boxed_slice())
}

/// Lay out horizontal slices vertically in one nearest-sampled 2D texture.
/// A texel maps to (x, y * SIZE + z). Both dimensions are powers of two.
pub(crate) fn copy_tile(out: &mut [[u8; 4]], cx: usize, cz: usize, tile: &Tile) {
    for (row, src) in tile.chunks_exact(16).enumerate() {
        let y = row / 16;
        let z = cz * 16 + row % 16;
        let start = (y * SIZE + z) * SIZE + cx * 16;
        out[start..start + 16].copy_from_slice(src);
    }
}
