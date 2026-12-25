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

/// A piece of track seen from its end.
fn track(atlas: &[u8], x: f32, y: f32) -> Option<[f32; 3]> {
    let depth = (y - 5.0) / 26.0;
    if !(0.0..1.0).contains(&depth) {
        return None;
    }
    let wide = 6.0 + depth * 10.0;
    let across = (x - 18.0) / wide;
    if (across.abs() - 0.62).abs() < 0.13 {
        return Some(texel(atlas, RAIL, Face::Top, 0.5, 0.5).map(|v| v * 1.15));
    }
    let beam = (depth * depth * 2.2 + depth * 2.0) % 1.0;
    (across.abs() < 1.0 && beam < 0.5).then(|| texel(atlas, WOOD_LOG, Face::North, beam * 0.5, across * 0.5 + 0.5))
}

/// A vehicle from its side: boxes and wheels.
fn vehicle(atlas: &[u8], id: u8, x: f32, y: f32) -> Option<[f32; 3]> {
    let wheels: &[(f32, f32)] = if id == LOCO { &[(9.0, 4.2), (17.5, 4.2), (27.0, 4.2)] } else { &[(10.0, 3.6), (26.0, 3.6)] };
    for &(cx, r) in wheels {
        let (dx, dy) = ((x - cx) / r, (y - (31.0 - r)) / r);
        if dx * dx + dy * dy < 1.0 {
            return Some(texel(atlas, WHEEL, Face::North, dx * 0.49 + 0.5, dy * 0.49 + 0.5));
        }
    }
    // Left, top, right, bottom, material, light. The first one is in front.
    type Shape = (f32, f32, f32, f32, u8, f32);
    let loco: &[Shape] = &[(3.0, 25.0, 34.0, 28.0, textures::DARK, 1.5), (21.0, 11.0, 24.0, 17.0, AIR, 0.0), (26.0, 10.0, 31.0, 17.0, AIR, 0.0), (20.0, 5.0, 35.0, 8.0, textures::DARK, 1.6), (21.0, 8.0, 33.0, 25.0, LOCO, 1.3), (5.0, 6.0, 9.0, 14.0, textures::DARK, 1.5), (13.0, 11.0, 17.0, 14.0, CABLE, 1.2), (10.0, 14.0, 11.5, 25.0, CABLE, 1.2), (3.0, 14.0, 7.0, 25.0, textures::DARK, 1.8), (7.0, 14.0, 21.0, 25.0, LOCO, 1.3)];
    let coach: &[Shape] = &[(5.0, 11.0, 11.0, 17.0, AIR, 0.0), (15.0, 11.0, 21.0, 17.0, AIR, 0.0), (25.0, 11.0, 31.0, 17.0, AIR, 0.0), (1.0, 6.0, 35.0, 9.0, textures::DARK, 1.8), (3.0, 9.0, 33.0, 26.0, COACH, 1.15), (2.0, 26.0, 34.0, 28.0, textures::DARK, 1.5)];
    let hopper: &[Shape] = &[(6.0, 10.0, 30.0, 13.0, COAL_ORE, 0.6), (3.0, 13.0, 33.0, 26.0, HOPPER, 1.2), (4.0, 26.0, 32.0, 28.0, textures::DARK, 1.5)];
    let shapes = match id {
        LOCO => loco,
        COACH => coach,
        _ => hopper,
    };
    let &(x0, y0, x1, y1, tile, light) = shapes.iter().find(|s| (s.0..s.2).contains(&x) && (s.1..s.3).contains(&y))?;
    (tile != AIR).then(|| texel(atlas, tile, Face::North, (x - x0) / (x1 - x0), (y - y0) / (y1 - y0)).map(|v| v * light))
}

/// A block seen from above its corner. Small parts are flat boxes.
fn sample(atlas: &[u8], id: u8, x: f32, y: f32) -> Option<[f32; 3]> {
    const HALF: f32 = 15.5;
    if id == TORCH {
        let (u, v) = ((x - 15.0) / 6.0, (y - 4.0) / 28.0);
        let inside = (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v);
        return inside.then(|| texel(atlas, id, Face::North, 0.4 + u * 0.2, v));
    }
    if block::is_vehicle(id) {
        return vehicle(atlas, id, x, y);
    }
    if id == RAIL {
        return track(atlas, x, y);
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
