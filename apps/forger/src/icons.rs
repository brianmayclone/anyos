//! Pictures of the materials for the hotbar and the backpack, made from the
//! textures of the world.

use alloc::vec::Vec;

use crate::block::{self, *};
use crate::textures::{self, Face};

pub const SIZE: usize = 36;

pub struct Icons {
    pixels: Vec<[u32; SIZE * SIZE]>,
}

/// Colour of a face at `u`, `v` from 0 to 1.
fn texel(atlas: &[u8], id: u8, face: Face, u: f32, v: f32) -> [f32; 3] {
    let tile = textures::face_block_id(id, face) as usize;
    let side = textures::TEX_SIZE;
    let at = |t: f32| ((t * side as f32) as usize).min(side - 1);
    let per_row = textures::ATLAS_W / side;
    let (x, y) = (tile % per_row * side + at(u), tile / per_row * side + at(v));
    let i = (y * textures::ATLAS_W + x) * 4;
    [0, 1, 2].map(|k| atlas[i + k] as f32)
}

/// A block seen from above its corner. Small parts are flat boxes.
fn sample(atlas: &[u8], id: u8, x: f32, y: f32) -> Option<[f32; 3]> {
    const HALF: f32 = 15.5;
    if id == TORCH {
        let (u, v) = ((x - 15.0) / 6.0, (y - 4.0) / 28.0);
        let inside = (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v);
        return inside.then(|| texel(atlas, id, Face::North, 0.4 + u * 0.2, v));
    }
    let (top, height) = if block::is_slim(id) { (19.0, 5.0) } else { (9.5, 17.5) };
    let (dx, dy) = ((x - 18.0) / HALF, (y - top) / (HALF * 0.5));
    let (a, b) = ((dx + dy) * 0.5 + 0.5, (dy - dx) * 0.5 + 0.5);
    let tint = |c: [f32; 3], k: f32| Some(c.map(|v| v * k));
    if (0.0..1.0).contains(&a) && (0.0..1.0).contains(&b) {
        return tint(texel(atlas, id, Face::Top, a, b), 1.12);
    }
    if dx.abs() >= 1.0 || dy < 0.0 {
        return None;
    }
    let edge = top + HALF * 0.5 * (1.0 - dx.abs());
    let v = (y - edge) / height;
    if !(0.0..1.0).contains(&v) {
        return None;
    }
    let v = if block::is_slim(id) { v * 0.15 } else { v };
    if dx < 0.0 {
        tint(texel(atlas, id, Face::North, dx + 1.0, v), 0.82)
    } else {
        tint(texel(atlas, id, Face::North, dx, v), 0.6)
    }
}

impl Icons {
    pub fn new(atlas: &[u8]) -> Self {
        let pixels = (0..BLOCK_COUNT as u8)
            .map(|id| {
                core::array::from_fn(|i| {
                    let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
                    let mut sum = [0.0f32; 4];
                    for (ox, oy) in [(0.17, 0.17), (0.5, 0.17), (0.83, 0.17), (0.17, 0.5), (0.5, 0.5), (0.83, 0.5), (0.17, 0.83), (0.5, 0.83), (0.83, 0.83)] {
                        if let Some(c) = sample(atlas, id, x + ox, y + oy) {
                            for (s, c) in sum.iter_mut().zip([c[0], c[1], c[2], 1.0]) {
                                *s += c;
                            }
                        }
                    }
                    if sum[3] == 0.0 {
                        return 0;
                    }
                    let part = if id == GLASS { 0.72 } else { 1.0 };
                    let c = [0, 1, 2].map(|k| (sum[k] / sum[3]).min(255.0) as u32);
                    ((sum[3] / 9.0 * part * 255.0) as u32) << 24 | c[0] << 16 | c[1] << 8 | c[2]
                })
            })
            .collect();
        Self { pixels }
    }

    pub fn get(&self, id: u8) -> &[u32] {
        self.pixels.get(id as usize).map_or(&[], |p| p)
    }
}
