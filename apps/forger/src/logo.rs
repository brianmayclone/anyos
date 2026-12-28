//! The name of the game, built from its own blocks: stone letters that
//! glow like iron in the forge, with grass on their upper edges.

use alloc::vec::Vec;

use crate::textures::{self, store, Atlas, Face};
use crate::{block, math};

const LETTERS: [[u8; 7]; 6] = [
    [0b11111, 0b11111, 0b11000, 0b11110, 0b11110, 0b11000, 0b11000], // F
    [0b01110, 0b11111, 0b11011, 0b11011, 0b11011, 0b11111, 0b01110], // O
    [0b11110, 0b11111, 0b11011, 0b11111, 0b11110, 0b11011, 0b11011], // R
    [0b01111, 0b11111, 0b11000, 0b11011, 0b11011, 0b11111, 0b01111], // G
    [0b11111, 0b11111, 0b11000, 0b11110, 0b11000, 0b11111, 0b11111], // E
    [0b11110, 0b11111, 0b11011, 0b11111, 0b11110, 0b11011, 0b11011], // R
];
const COLUMNS: i32 = 6 * 6 - 1;
const ROWS: i32 = 7;
/// Edge of a block, and how far its sides reach back.
pub const CELL: i32 = 14;
const DEPTH: i32 = 9;
const RIM: i32 = 6;
pub const WIDTH: u32 = (COLUMNS * CELL + DEPTH + 2 * RIM) as u32;
pub const HEIGHT: u32 = (ROWS * CELL + DEPTH + 2 * RIM) as u32;

fn filled(x: i32, y: i32) -> bool {
    (0..COLUMNS).contains(&x)
        && (0..ROWS).contains(&y)
        && x % 6 < 5
        && LETTERS[(x / 6) as usize][y as usize] >> (4 - x % 6) & 1 == 1
}

/// Colour of a point of a block side, in parts of one.
fn material(atlas: &Atlas, id: block::Id, face: Face, u: f32, v: f32) -> [f32; 3] {
    let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(id, face));
    let x = ((u0 + (u1 - u0) * u) * textures::ATLAS_W as f32) as usize;
    let y = ((v0 + (v1 - v0) * v) * textures::ATLAS_H as f32) as usize;
    let at = (y.min(textures::ATLAS_H - 1) * textures::ATLAS_W + x.min(textures::ATLAS_W - 1)) * 4;
    [0, 1, 2].map(|i| atlas.color[at + i] as f32 / 255.0)
}

/// The colour at a point with the origin at the upper left letter block.
fn paint(atlas: &Atlas, px: f32, py: f32) -> Option<[f32; 3]> {
    let cell = CELL as f32;
    let at = |x: f32, y: f32| (math::floor(x / cell), math::floor(y / cell));
    let part = |v: f32| v / cell - math::floor(v / cell) as f32;
    let (cx, cy) = at(px, py);
    if filled(cx, cy) {
        let (u, v) = (part(px), part(py));
        // The letters are hottest at the foot and lit from the upper left.
        let heat = ((cy as f32 + v) / ROWS as f32).clamp(0.0, 1.0);
        let grass = !filled(cx, cy - 1);
        let id = if grass { block::GRASS } else { block::COBBLESTONE };
        let mut c = material(atlas, id, Face::North, u, v);
        if grass && v > 0.42 {
            c = material(atlas, block::COBBLESTONE, Face::North, u, v);
        }
        let glow = heat * if grass && v <= 0.42 { 0.0 } else { 1.0 };
        let light = c[0] * 0.5 + c[1] * 0.4 + 0.25;
        let hot = [1.0, 0.27 + 0.42 * heat, 0.05 + 0.17 * heat * heat].map(|k| k * light * 1.45);
        let mut edge = 1.12;
        if u < 0.09 && !filled(cx - 1, cy) || v < 0.09 && !filled(cx, cy - 1) {
            edge = 1.5;
        } else if u > 0.93 || v > 0.93 {
            edge = 0.8;
        }
        return Some([0, 1, 2].map(|i| (c[i] * (1.0 - glow) + hot[i] * glow) * edge));
    }
    // Walk to the front along the depth, which runs down and to the right.
    for back in 1..=DEPTH {
        let (fx, fy) = (px - back as f32, py - back as f32);
        let (cx, cy) = at(fx, fy);
        if filled(cx, cy) {
            let under = !filled(cx, cy + 1) && part(fy) > part(fx);
            let id = block::COBBLESTONE;
            let c = material(atlas, id, Face::East, part(if under { fx } else { fy }), back as f32 / cell);
            let shade = if under { 0.3 } else { 0.46 };
            return Some(c.map(|v| v * shade));
        }
    }
    None
}

/// Pixels as ARGB, `scale` points of the screen per point of the logo.
pub fn draw(atlas: &Atlas, scale: u32) -> Vec<u32> {
    let (w, h) = (WIDTH * scale, HEIGHT * scale);
    let mut out = Vec::with_capacity((w * h) as usize);
    // Coverage of the plain shape around a point, for the dark rim.
    let solid = |x: f32, y: f32| {
        (0..=DEPTH).step_by(3).any(|b| {
            let cell = CELL as f32;
            filled(math::floor((x - b as f32) / cell), math::floor((y - b as f32) / cell))
        })
    };
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut hits) = ([0.0f32; 3], 0.0f32);
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let px = (x as f32 + dx) / scale as f32 - RIM as f32;
                let py = (y as f32 + dy) / scale as f32 - RIM as f32;
                if let Some(c) = paint(atlas, px, py) {
                    sum = math::add(sum, c);
                    hits += 0.25;
                }
            }
            let px = (x as f32 + 0.5) / scale as f32 - RIM as f32;
            let py = (y as f32 + 0.5) / scale as f32 - RIM as f32;
            let mut rim = 0.0f32;
            if hits < 1.0 {
                for r in 1..=RIM - 1 {
                    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)] {
                        if solid(px + dx * r as f32, py + dy * r as f32) {
                            rim = rim.max(1.0 - (r - 1) as f32 / RIM as f32);
                        }
                    }
                }
            }
            let alpha = hits + (1.0 - hits) * rim * 0.75;
            let c = if alpha > 0.0 { sum.map(|v| (v * 0.25 / alpha).clamp(0.0, 1.0)) } else { [0.0; 3] };
            let byte = |v: f32| (v * 255.0) as u32;
            out.push(byte(alpha) << 24 | byte(c[0]) << 16 | byte(c[1]) << 8 | byte(c[2]));
        }
    }
    out
}

/// The finished logo in both sizes, painted by the build.
pub const FILE: &str = "logo.tex";
const POINTS: usize = (WIDTH * HEIGHT) as usize;

pub fn both(atlas: &Atlas) -> [Vec<u32>; 2] {
    [draw(atlas, 1), draw(atlas, 2)]
}

#[allow(dead_code)] // For the tool that paints the textures.
pub fn pack(logos: &[Vec<u32>; 2]) -> Vec<u8> {
    let [small, large] = logos.each_ref().map(|l| l.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>());
    store::pack(&[&small, &large])
}

pub fn open(file: &[u8]) -> Option<[Vec<u32>; 2]> {
    let (small, large) = store::open(file, POINTS * 5 * 4)?.split_at(POINTS * 4);
    Some([small, large].map(|l| l.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect()))
}
