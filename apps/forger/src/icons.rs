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
fn texel(atlas: &[u8], id: block::Id, face: Face, u: f32, v: f32) -> [f32; 3] {
    let tile = textures::slot(textures::face_block_id(id, face));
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
fn vehicle(atlas: &[u8], id: block::Id, x: f32, y: f32) -> Option<[f32; 3]> {
    let wheels: &[(f32, f32)] = if id == LOCO { &[(9.0, 4.2), (17.5, 4.2), (27.0, 4.2)] } else { &[(10.0, 3.6), (26.0, 3.6)] };
    for &(cx, r) in wheels {
        let (dx, dy) = ((x - cx) / r, (y - (31.0 - r)) / r);
        if dx * dx + dy * dy < 1.0 {
            return Some(texel(atlas, WHEEL, Face::North, dx * 0.49 + 0.5, dy * 0.49 + 0.5));
        }
    }
    // Left, top, right, bottom, material, light. The first one is in front.
    type Shape = (f32, f32, f32, f32, Id, f32);
    let loco: &[Shape] = &[(3.0, 25.0, 34.0, 28.0, textures::DARK, 1.5), (21.0, 11.0, 24.0, 17.0, AIR, 0.0), (26.0, 10.0, 31.0, 17.0, AIR, 0.0), (20.0, 5.0, 35.0, 8.0, textures::DARK, 1.6), (21.0, 8.0, 33.0, 25.0, LOCO, 1.3), (5.0, 6.0, 9.0, 14.0, textures::DARK, 1.5), (13.0, 11.0, 17.0, 14.0, CABLE, 1.2), (10.0, 14.0, 11.5, 25.0, CABLE, 1.2), (3.0, 14.0, 7.0, 25.0, textures::DARK, 1.8), (7.0, 14.0, 21.0, 25.0, LOCO, 1.3)];
    let coach: &[Shape] = &[(5.0, 11.0, 11.0, 17.0, AIR, 0.0), (15.0, 11.0, 21.0, 17.0, AIR, 0.0), (25.0, 11.0, 31.0, 17.0, AIR, 0.0), (1.0, 6.0, 35.0, 9.0, textures::DARK, 1.8), (3.0, 9.0, 33.0, 26.0, COACH, 1.15), (2.0, 26.0, 34.0, 28.0, textures::DARK, 1.5)];
    let hopper: &[Shape] = &[(6.0, 10.0, 30.0, 13.0, COAL_ORE, 0.6), (3.0, 13.0, 33.0, 26.0, HOPPER, 1.2), (4.0, 26.0, 32.0, 28.0, textures::DARK, 1.5)];
    let layer: &[Shape] = &[(1.0, 8.0, 24.0, 10.5, textures::DARK, 1.8), (2.0, 10.5, 3.0, 19.0, CABLE, 1.0), (0.0, 19.0, 9.0, 21.0, textures::METAL, 1.2), (20.0, 8.0, 23.0, 24.0, block::LAYER, 1.3), (24.0, 17.0, 34.0, 19.0, textures::METAL, 1.2), (24.0, 20.0, 34.0, 22.0, textures::METAL, 1.0), (12.0, 23.0, 34.0, 26.0, block::LAYER, 1.2), (12.0, 26.0, 34.0, 28.0, textures::DARK, 1.5)];
    const RED: Id = textures::RED;
    let express: &[Shape] = &[(18.0, 2.0, 27.0, 3.2, textures::METAL, 1.2), (21.5, 3.2, 23.0, 8.0, textures::METAL, 1.0), (5.0, 12.5, 9.5, 16.0, textures::DARK, 1.0), (13.0, 12.5, 18.0, 17.0, textures::DARK, 1.0), (20.0, 12.5, 25.0, 17.0, textures::DARK, 1.0), (27.0, 12.5, 32.0, 17.0, textures::DARK, 1.0), (1.0, 21.0, 35.0, 22.6, RED, 1.3), (8.0, 8.0, 35.0, 26.0, block::EXPRESS, 1.0), (4.5, 12.0, 8.0, 26.0, block::EXPRESS, 0.96), (1.0, 17.0, 4.5, 26.0, block::EXPRESS, 0.92), (3.0, 26.0, 35.0, 28.0, textures::DARK, 1.5)];
    let saloon: &[Shape] = &[(3.0, 12.5, 8.5, 17.0, textures::DARK, 1.0), (10.5, 12.5, 16.5, 17.0, textures::DARK, 1.0), (19.0, 12.5, 25.0, 17.0, textures::DARK, 1.0), (27.0, 12.5, 32.5, 17.0, textures::DARK, 1.0), (1.0, 21.0, 35.0, 22.6, RED, 1.3), (1.0, 8.0, 35.0, 26.0, block::EXPRESS, 1.0), (2.0, 26.0, 34.0, 28.0, textures::DARK, 1.5)];
    let shapes = match id {
        block::EXPRESS => express,
        block::SALOON => saloon,
        block::LAYER => layer,
        LOCO => loco,
        COACH => coach,
        _ => hopper,
    };
    let &(x0, y0, x1, y1, tile, light) = shapes.iter().find(|s| (s.0..s.2).contains(&x) && (s.1..s.3).contains(&y))?;
    (tile != AIR).then(|| texel(atlas, tile, Face::North, (x - x0) / (x1 - x0), (y - y0) / (y1 - y0)).map(|v| v * light))
}

/// A block seen from above its corner. Small parts are flat boxes.
fn sample(atlas: &[u8], id: block::Id, x: f32, y: f32) -> Option<[f32; 3]> {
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

/// A picture of a thing made of triangles, seen from above its corner.
fn model(atlas: &[u8], points: &[f32]) -> [u32; SIZE * SIZE] {
    const FINE: usize = SIZE * 3;
    let flat = |v: &[f32]| [(v[0] - v[2]) * 0.866, (v[0] + v[2]) * 0.42 - v[1], v[0] + v[2] + v[1] * 0.84];
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in points.chunks_exact(10) {
        let p = flat(v);
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let unit = (FINE as f32 - 9.0) / (high[0] - low[0]).max(high[1] - low[1]).max(0.1);
    let mut canvas = alloc::vec![(f32::MIN, [0.0f32; 3]); FINE * FINE];
    for t in points.chunks_exact(30) {
        let p = [0, 1, 2].map(|i| {
            let v = flat(&t[i * 10..]);
            let place = |k: usize| (v[k] - (low[k] + high[k]) * 0.5) * unit + FINE as f32 * 0.5;
            [place(0), place(1), v[2]]
        });
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 0.01 {
            continue;
        }
        let light = if t[7] > 0.5 { 1.15 } else if t[8].abs() > t[6].abs() { 0.95 } else { 0.68 };
        let range = |k: usize| {
            let v = [p[0][k], p[1][k], p[2][k]];
            let (a, b) = (v.iter().fold(f32::MAX, |a, b| a.min(*b)), v.iter().fold(0.0f32, |a, b| a.max(*b)));
            a.max(0.0) as usize..(b as usize + 1).min(FINE)
        };
        for y in range(1) {
            for x in range(0) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let part = |a: usize, b: usize| ((p[a][0] - px) * (p[b][1] - py) - (p[b][0] - px) * (p[a][1] - py)) / area;
                let w = [part(1, 2), part(2, 0), part(0, 1)];
                if w.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let mix = |f: [f32; 3]| f[0] * w[0] + f[1] * w[1] + f[2] * w[2];
                let depth = mix([p[0][2], p[1][2], p[2][2]]);
                let dot = &mut canvas[y * FINE + x];
                if depth <= dot.0 {
                    continue;
                }
                let u = (mix([t[3], t[13], t[23]]).abs() * textures::ATLAS_W as f32) as usize;
                let v = (mix([t[4], t[14], t[24]]) * textures::ATLAS_H as f32) as usize;
                let i = (v.min(textures::ATLAS_H - 1) * textures::ATLAS_W + u.min(textures::ATLAS_W - 1)) * 4;
                *dot = (depth, [0, 1, 2].map(|k| atlas[i + k] as f32 * light));
            }
        }
    }
    core::array::from_fn(|i| {
        let (x, y) = (i % SIZE * 3, i / SIZE * 3);
        let (mut sum, mut n) = ([0.0f32; 3], 0);
        for k in 0..9 {
            let (depth, c) = canvas[(y + k / 3) * FINE + x + k % 3];
            if depth > f32::MIN {
                n += 1;
                (0..3).for_each(|k| sum[k] += c[k]);
            }
        }
        if n == 0 {
            return 0;
        }
        let c = sum.map(|v| (v / n as f32).min(255.0) as u32);
        (n * 255 / 9) << 24 | c[0] << 16 | c[1] << 8 | c[2]
    })
}

impl Icons {
    pub fn new(atlas: &[u8]) -> Self {
        let pixels = (0..KINDS as Id)
            .map(|id| {
                if id >= PICKAXE && !is_collectible(id) {
                    return [0; SIZE * SIZE];
                }
                if id >= PICKAXE && !matches!(id, CONCRETE_WET..=AMBER_GLASS | LIMESTONE..=GUANO) {
                    return model(atlas, &crate::mesh::furniture::shown(id));
                }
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
                    let part = if is_glass(id) { 0.72 } else { 1.0 };
                    let c = [0, 1, 2].map(|k| (sum[k] / sum[3]).min(255.0) as u32);
                    ((sum[3] / 9.0 * part * 255.0) as u32) << 24 | c[0] << 16 | c[1] << 8 | c[2]
                })
            })
            .collect();
        Self { pixels }
    }

    pub fn get(&self, id: block::Id) -> &[u32] {
        self.pixels.get(id as usize).map_or(&[], |p| p)
    }
}
