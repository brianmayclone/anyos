//! The same world seen from afar. Ground, trees and buildings come from the
//! same blocks as nearby and carry the same materials, only their shape gets
//! coarser in steps. Every step knows the next one: the shader moves the
//! points there with the distance, so nothing is ever exchanged in view.

use alloc::vec::Vec;

use super::ground::{leaning, mark, Ground};
use super::{build, Kind, FLOATS_PER_VERTEX};
use crate::block;
use crate::math::normalize;
use crate::textures::{slot, ATLAS_COLS, ATLAS_ROWS};
use crate::world::World;

/// Chunks along the side of a region, which is made and drawn at once.
pub const SIDE: i32 = 8;
const CHUNKS: usize = (SIDE * SIDE) as usize;
/// Blocks between two points of the ground.
const STEPS: [i32; 3] = [2, 4, 8];
/// Leaves lie on the corners of cubes of this size. Any larger ones would tear
/// a tree into sheets and spikes.
pub const LEAVES: f32 = 2.0;
/// Above this value of the last number a vertex belongs to leaves.
const LEAF: f32 = 0.4;
/// Blocks the ground may move on its way to the next level, up and down.
const FALL: f32 = 28.0;

/// Where a chunk has its part of the vertices, as first and end.
type Span = [u32; 2];

/// Ground of three levels, and what stands on it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Ground(usize),
    Things,
    Water,
    Glass,
}

const PARTS: [Part; 6] = [Part::Ground(0), Part::Ground(1), Part::Things, Part::Ground(2), Part::Water, Part::Glass];

/// Whether a part is drawn at a level of detail.
fn belongs(part: Part, level: usize, kind: Kind) -> bool {
    match part {
        Part::Ground(k) => kind == Kind::Terrain && k == level,
        Part::Things => kind == Kind::Terrain,
        Part::Water => kind == Kind::Water,
        Part::Glass => kind == Kind::Glass,
    }
}

/// The finished vertices of a region.
pub struct Region {
    pub vertices: Vec<f32>,
    pub index: Index,
}

/// What is where in the vertices of a region.
pub struct Index {
    spans: [[Span; CHUNKS]; PARTS.len()],
    /// Lowest and highest point.
    pub height: [f32; 2],
    /// Whether it has the finest level.
    pub fine: bool,
}

impl Index {
    /// Runs of vertices for the chunks that have this level.
    pub fn runs(&self, levels: &[Option<u8>; CHUNKS], level: Option<usize>, kind: Kind, mut draw: impl FnMut(u32, u32)) {
        let mut run: Span = [0, 0];
        for (part, spans) in PARTS.into_iter().zip(&self.spans) {
            if !belongs(part, level.unwrap_or(0), kind) {
                continue;
            }
            for (own, span) in levels.iter().zip(spans) {
                if own.is_none() || level.is_some_and(|l| *own != Some(l as u8)) || span[0] == span[1] {
                    continue;
                }
                if span[0] != run[1] {
                    if run[1] > run[0] {
                        draw(run[0], run[1] - run[0]);
                    }
                    run[0] = span[0];
                }
                run[1] = span[1];
            }
        }
        if run[1] > run[0] {
            draw(run[0], run[1] - run[0]);
        }
    }
}

/// The ground of a region with a margin of one chunk.
struct Land {
    /// First chunk, margin included.
    from: [i32; 2],
    grounds: Vec<Ground>,
}

impl Land {
    fn new(world: &World, [rx, rz]: [i32; 2]) -> Self {
        let from = [rx * SIDE - 1, rz * SIDE - 1];
        let wide = SIDE + 2;
        let grounds = (0..wide * wide).map(|i| Ground::new(world, from[0] + i % wide, from[1] + i / wide).plain()).collect();
        Self { from, grounds }
    }

    fn chunk(&self, cx: i32, cz: i32) -> &Ground {
        &self.grounds[((cz - self.from[1]) * (SIDE + 2) + cx - self.from[0]) as usize]
    }

    fn at(&self, x: i32, z: i32) -> (&Ground, usize, usize) {
        (self.chunk(x.div_euclid(16), z.div_euclid(16)), x.rem_euclid(16) as usize, z.rem_euclid(16) as usize)
    }

    /// Height of a point the columns around it share.
    fn point(&self, x: i32, z: i32) -> Option<f32> {
        let (ground, x, z) = self.at(x, z);
        ground.point(x, z).map(|c| c.height)
    }

    fn tile(&self, x: i32, z: i32) -> block::Id {
        let (ground, x, z) = self.at(x, z);
        ground.tile(x, z)
    }

    /// How the land lies at a point, measured over `step` blocks.
    fn normal(&self, x: i32, z: i32, step: i32) -> [f32; 3] {
        let own = self.point(x, z);
        let slope = |dx: i32, dz: i32| match (self.point(x - dx, z - dz), own, self.point(x + dx, z + dz)) {
            (Some(a), _, Some(b)) => (a - b) / (2 * step) as f32,
            (Some(a), Some(b), None) | (None, Some(a), Some(b)) => (a - b) / step as f32,
            _ => 0.0,
        };
        normalize([slope(step, 0), 1.0, slope(0, step)])
    }

    /// How far a point has to move until it lies on the ground of the next
    /// level, whose points are `2 * step` apart.
    fn fall(&self, x: i32, z: i32, step: i32) -> f32 {
        let (dx, dz) = (x & (2 * step - 1), z & (2 * step - 1));
        if dx == 0 && dz == 0 {
            return 0.0;
        }
        // The squares are split from the first to the last corner.
        match (self.point(x - dx, z - dz), self.point(x, z), self.point(x + dx, z + dz)) {
            (Some(a), Some(own), Some(b)) => ((a + b) * 0.5 - own).clamp(-FALL, FALL),
            _ => 0.0,
        }
    }
}

/// One corner of a triangle of the ground.
#[derive(Clone, Copy)]
struct Point {
    at: [f32; 3],
    normal: [f32; 3],
    fall: f32,
    tile: block::Id,
}

/// Write a triangle with the material of its first corner, that runs into the
/// first other one.
fn triangle(out: &mut Vec<f32>, points: [Point; 3]) {
    let own = points[0].tile;
    let other = points.iter().map(|p| p.tile).find(|t| *t != own).unwrap_or(own);
    let own_slot = slot(own);
    let corners = points.each_ref().map(|p| p.at);
    for p in points {
        // The place on the tile follows from the land. The fraction tells
        // how far the point falls.
        let u = -((own_slot % ATLAS_COLS) as f32 + 0.5) / ATLAS_COLS as f32;
        let v = ((own_slot / ATLAS_COLS) as f32 + 0.5 + p.fall / 64.0) / ATLAS_ROWS as f32;
        out.extend(p.at);
        out.extend([u, v, 1.0]);
        out.extend(leaning(corners, p.normal));
        out.push(mark(other, if other != own && p.tile == other { 1.0 } else { 0.0 }));
    }
}

/// The ground of a chunk with a point every `step` blocks.
fn ground(out: &mut Vec<f32>, land: &Land, cx: i32, cz: i32, step: i32) {
    let (x0, z0) = (cx * 16, cz * 16);
    let own = land.chunk(cx, cz);
    let mut quad = |x: i32, z: i32, side: i32, heights: [f32; 4], tiles: [block::Id; 4], moves: bool| {
        let points: [Point; 4] = core::array::from_fn(|k| {
            let (x, z) = (x + k as i32 % 2 * side, z + k as i32 / 2 * side);
            Point { at: [x as f32, heights[k], z as f32], normal: land.normal(x, z, step), fall: if moves { land.fall(x, z, step) } else { 0.0 }, tile: tiles[k] }
        });
        for [a, b, c] in [[0, 3, 1], [0, 2, 3]] {
            triangle(out, [points[a], points[b], points[c]]);
        }
        // An edge down at the rim of the chunk: beside it the land may have
        // another level.
        for (rim, a, b) in [(z == z0, 1, 0), (z + side == z0 + 16, 2, 3), (x == x0, 0, 2), (x + side == x0 + 16, 3, 1)] {
            if rim {
                let below = |p: Point| Point { at: [p.at[0], p.at[1] - 1.0 - step as f32, p.at[2]], ..p };
                let (p, q) = (points[a], points[b]);
                triangle(out, [p, below(p), q]);
                triangle(out, [q, below(p), below(q)]);
            }
        }
    };
    for (z, x) in (0..16 / step).flat_map(|z| (0..16 / step).map(move |x| (z * step, x * step))) {
        let whole = (0..step * step).all(|i| own.cell((x + i % step) as usize, (z + i / step) as usize).is_some());
        let ends = [0, 1, 2, 3].map(|k| land.point(x0 + x + k % 2 * step, z0 + z + k / 2 * step));
        if let ([Some(a), Some(b), Some(c), Some(d)], true) = (ends, whole) {
            let tiles = [0, 1, 2, 3].map(|k| {
                let tile = land.tile(x0 + x + k % 2 * step, z0 + z + k / 2 * step);
                if tile == 0 { own.tile(x as usize, z as usize) } else { tile }
            });
            quad(x0 + x, z0 + z, step, [a, b, c, d], tiles, true);
            continue;
        }
        // Beside buildings and pits every column counts.
        for i in 0..step * step {
            let (x, z) = (x + i % step, z + i / step);
            let Some(y) = own.cell(x as usize, z as usize) else { continue };
            let heights = [0, 1, 2, 3].map(|k| own.point(x as usize + k % 2, z as usize + k / 2).and_then(|c| c.of(y)).unwrap_or(y as f32 + 1.0));
            quad(x0 + x, z0 + z, 1, heights, [own.tile(x as usize, z as usize); 4], false);
        }
    }
}

/// Where a point of the leaves lies in a coarser level. The shader computes
/// the same.
fn snap(v: f32, size: f32) -> f32 {
    crate::math::floor(v / size + 0.5) as f32 * size
}

/// Things with their leaves on the corners of larger cubes. What has lost its
/// extent on the way is gone.
fn coarser(things: &[f32], size: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(things.len() / 2);
    for face in things.chunks_exact(3 * FLOATS_PER_VERTEX) {
        if face[3] >= 0.0 || face[9] < LEAF {
            out.extend_from_slice(face);
            continue;
        }
        let p: [[f32; 3]; 3] = core::array::from_fn(|i| core::array::from_fn(|k| snap(face[i * FLOATS_PER_VERTEX + k], size)));
        if p[0] == p[1] || p[1] == p[2] || p[2] == p[0] {
            continue;
        }
        for (v, p) in face.chunks_exact(FLOATS_PER_VERTEX).zip(p) {
            out.extend(p);
            out.extend_from_slice(&v[3..]);
        }
    }
    out
}

/// Build a region. Its chunks and those around it have to be there.
pub fn region(world: &World, [rx, rz]: [i32; 2], fine: bool) -> Region {
    let land = Land::new(world, [rx, rz]);
    let mut parts: [Vec<f32>; PARTS.len()] = Default::default();
    let mut spans = [[[0; 2]; CHUNKS]; PARTS.len()];
    for i in 0..CHUNKS {
        let (cx, cz) = (rx * SIDE + i as i32 % SIDE, rz * SIDE + i as i32 / SIDE);
        let mesh = build(world, cx, cz, land.chunk(cx, cz), true);
        let of = |kind| {
            let (first, count) = mesh.ranges.all(kind);
            &mesh.vertices[first as usize * FLOATS_PER_VERTEX..(first + count) as usize * FLOATS_PER_VERTEX]
        };
        let things = coarser(of(Kind::Terrain), LEAVES);
        let begins = parts.each_ref().map(Vec::len);
        for ((part, out), spans) in PARTS.into_iter().zip(&mut parts).zip(&mut spans) {
            let first = (out.len() / FLOATS_PER_VERTEX) as u32;
            match part {
                Part::Ground(0) if !fine => {}
                Part::Ground(k) => ground(out, &land, cx, cz, STEPS[k]),
                Part::Things => out.extend_from_slice(&things),
                Part::Water => out.extend_from_slice(of(Kind::Water)),
                Part::Glass => out.extend_from_slice(of(Kind::Glass)),
            }
            spans[i] = [first, (out.len() / FLOATS_PER_VERTEX) as u32];
        }
        for ((part, out), begin) in PARTS.into_iter().zip(&mut parts).zip(begins) {
            if belongs(part, if let Part::Ground(k) = part { k } else { 0 }, Kind::Terrain) {
                super::sunlight::mark(world, cx, cz, &mut out[begin..]);
            }
        }
    }
    let mut vertices = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for (part, spans) in parts.iter_mut().zip(&mut spans) {
        let first = (vertices.len() / FLOATS_PER_VERTEX) as u32;
        spans.iter_mut().flatten().for_each(|v| *v += first);
        vertices.append(part);
    }
    let heights = vertices.chunks_exact(FLOATS_PER_VERTEX).map(|v| v[1]);
    let height = heights.fold([f32::MAX, f32::MIN], |[low, high], y| [low.min(y), high.max(y)]);
    Region { vertices, index: Index { spans, height, fine } }
}
