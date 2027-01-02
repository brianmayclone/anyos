//! The same world seen from afar. Ground, trees and buildings come from the
//! same blocks as nearby and carry the same materials, only their shape gets
//! coarser in steps. Every step of the ground knows the next one: the shader
//! moves the points there with the distance, so it never jumps. Trees have two
//! simple shapes, see `oak` and `spruce`: a crown of a few boughs, and at the
//! last step, where it is a handful of pixels high, a hull around it.

use alloc::vec::Vec;

use super::ground::{black, leaning, mark, marked, volcanic, Ground, SHORT};
use super::foliage::bare;
use super::{build, Kind, FLOATS_PER_VERTEX};
use crate::block;
use crate::math::{floor, normalize, scale};
use crate::textures::{slot, ATLAS_COLS, ATLAS_ROWS};
use crate::world::World;

/// Chunks along the side of a region, which is made and drawn at once.
pub const SIDE: i32 = 8;
const CHUNKS: usize = (SIDE * SIDE) as usize;
/// Blocks between two points of the ground.
const STEPS: [i32; 3] = [2, 4, 8];
/// Blocks the ground may move on its way to the next level, up and down.
const FALL: f32 = 28.0;

/// Note in the normals of what grows in a column where its root is. `Land`
/// makes of it how far the ground there lies off at every level: a tree would
/// float over a hillside that the next level cuts off.
pub(super) fn root(vertices: &mut [f32], x: i32, z: i32) {
    rate(vertices, (x & 15) as f32 + (z & 15) as f32 * 16.0);
}

/// The sum of the parts of a normal carries a number, from two upwards.
fn rate(vertices: &mut [f32], number: f32) {
    for v in vertices.chunks_exact_mut(FLOATS_PER_VERTEX) {
        let normal = [v[6], v[7], v[8]];
        v[6..9].copy_from_slice(&scale(normal, (2.0 + number) / sum(normal).max(0.001)));
    }
}

fn sum(normal: [f32; 3]) -> f32 {
    normal.iter().map(|n| n.abs()).sum()
}

/// How far the ground of the levels lies above the exact one, as one number.
/// The shader of the land takes it apart again.
fn pack([a, b, c]: [f32; 3]) -> f32 {
    let part = |v: f32, step: f32, half: f32| floor(v / step + 0.5).clamp(-half as i32, half as i32 - 1) as f32 + half;
    part(a, 0.25, 16.0) + part(b, 0.25, 32.0) * 32.0 + part(c, 0.5, 32.0) * 2048.0
}

/// Where a chunk has its part of the vertices, as first and end.
type Span = [u32; 2];

/// Ground of three levels, and what stands on it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Ground(usize),
    Crowns,
    Things,
    Hulls,
    Water,
    Glass,
}

/// What a level needs lies side by side, so that a region is one call.
const PARTS: [Part; 8] =
    [Part::Ground(0), Part::Ground(1), Part::Crowns, Part::Things, Part::Hulls, Part::Ground(2), Part::Water, Part::Glass];

/// Whether a part is drawn at a level of detail.
fn belongs(part: Part, level: usize, kind: Kind) -> bool {
    match part {
        Part::Ground(k) => kind == Kind::Terrain && k == level,
        Part::Things => kind == Kind::Terrain,
        Part::Crowns => kind == Kind::Terrain && level < 2,
        Part::Hulls => kind == Kind::Terrain && level == 2,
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

/// Shade of trees and houses around a point of a chunk, for squares of `step`
/// blocks. Points at the rim only look along it, there the chunk beside has
/// the same. Only the shader for graphics cards reads it.
fn shady(shade: &[f32], [x, z]: [i32; 2], step: i32) -> f32 {
    if shade.is_empty() {
        return 0.0;
    }
    let around = |v: i32| if v % 16 == 0 { v..=v } else { (v - step / 2).max(0)..=(v + step / 2).min(16) };
    let (mut lost, mut count) = (0.0, 0.0);
    for (x, z) in around(z).flat_map(|z| around(x).map(move |x| (x, z))) {
        lost += shade[(z * 17 + x) as usize];
        count += 1.0;
    }
    lost / count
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

    fn tile(&self, x: i32, z: i32) -> (block::Id, bool) {
        let (ground, x, z) = self.at(x, z);
        (ground.tile(x, z), ground.ashes(x, z))
    }

    /// Corners of a square of a level if it is drawn as one piece. Beside
    /// buildings and pits every column counts.
    fn square(&self, x: i32, z: i32, step: i32) -> Option<[f32; 4]> {
        let (own, lx, lz) = self.at(x, z);
        let whole = (0..step * step).all(|i| own.cell(lx + (i % step) as usize, lz + (i / step) as usize).is_some());
        let ends = [0, 1, 2, 3].map(|k| self.point(x + k % 2 * step, z + k / 2 * step));
        match ends {
            [Some(a), Some(b), Some(c), Some(d)] if whole => Some([a, b, c, d]),
            _ => None,
        }
    }

    /// How far the ground of every level lies above the exact one in the
    /// middle of a column.
    fn offsets(&self, x: i32, z: i32) -> [f32; 3] {
        let (own, lx, lz) = self.at(x, z);
        let Some(cell) = own.cell(lx, lz) else { return [0.0; 3] };
        let exact = own.height(x as f32 + 0.5, cell, z as f32 + 0.5);
        STEPS.map(|step| {
            let (from, to) = ([x & -step, z & -step], step as f32);
            let Some([a, b, c, d]) = self.square(from[0], from[1], step) else { return 0.0 };
            let (u, v) = (((x - from[0]) as f32 + 0.5) / to, ((z - from[1]) as f32 + 0.5) / to);
            // Split from the first to the last corner.
            let height = if u >= v { a + (b - a) * u + (d - b) * v } else { a + (d - c) * u + (c - a) * v };
            height - exact
        })
    }

    /// Replace the notes of `root` in the things of a chunk.
    fn seat(&self, things: &mut [f32], cx: i32, cz: i32) {
        let mut known = [None; 256];
        for v in things.chunks_exact_mut(FLOATS_PER_VERTEX) {
            let noted = sum([v[6], v[7], v[8]]);
            // Sloping ground around buildings has long normals of its own.
            if noted < 1.9 || marked(v[3], v[9]) {
                continue;
            }
            let i = floor(noted - 1.5) & 255;
            let number = *known[i as usize].get_or_insert_with(|| pack(self.offsets(cx * 16 + i % 16, cz * 16 + i / 16)));
            rate(v, number);
        }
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
    /// Share of the sun that trees and houses take away.
    shade: f32,
    tile: block::Id,
    /// Cinders of a volcano, see `ground::black`.
    ashes: bool,
}

/// Write a triangle with the material of its first corner, that runs into the
/// first other one.
fn triangle(out: &mut Vec<f32>, points: [Point; 3]) {
    let own = points[0].tile;
    let rest = if points.iter().any(|p| p.ashes) { block::BASALT } else { own };
    let other = points.iter().map(|p| p.tile).find(|t| *t != own).unwrap_or(rest);
    let own_slot = slot(own);
    let corners = points.each_ref().map(|p| p.at);
    for p in points {
        // The place on the tile follows from the land. The fraction tells
        // how far the point falls.
        let u = -((own_slot % ATLAS_COLS) as f32 + 0.5) / ATLAS_COLS as f32;
        let v = ((own_slot / ATLAS_COLS) as f32 + 0.5 + p.fall / 64.0) / ATLAS_ROWS as f32;
        out.extend(p.at);
        out.extend([u, v, 1.0]);
        out.extend(scale(leaning(corners, p.normal), 1.0 - SHORT * p.shade));
        let share = match p.tile {
            // A third material counts as the first.
            tile if other == own || tile != own && tile != other => 0.0,
            tile if volcanic(own, other) => {
                let dark = black(tile, p.ashes);
                if other == block::BASALT { dark } else { 1.0 - dark }
            }
            tile => (tile == other) as u32 as f32,
        };
        out.push(mark(other, share));
    }
}

/// The ground of a chunk with a point every `step` blocks.
fn ground(out: &mut Vec<f32>, land: &Land, shade: &[f32], cx: i32, cz: i32, step: i32) {
    let (x0, z0) = (cx * 16, cz * 16);
    let own = land.chunk(cx, cz);
    let material = |x: i32, z: i32| (own.tile(x as usize, z as usize), own.ashes(x as usize, z as usize));
    let mut quad = |x: i32, z: i32, side: i32, heights: [f32; 4], tiles: [(block::Id, bool); 4], moves: bool| {
        let points: [Point; 4] = core::array::from_fn(|k| {
            let (x, z) = (x + k as i32 % 2 * side, z + k as i32 / 2 * side);
            Point { at: [x as f32, heights[k], z as f32], normal: land.normal(x, z, step), fall: if moves { land.fall(x, z, step) } else { 0.0 }, shade: shady(shade, [x - x0, z - z0], step), tile: tiles[k].0, ashes: tiles[k].1 }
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
        if let Some(heights) = land.square(x0 + x, z0 + z, step) {
            let tiles = [0, 1, 2, 3].map(|k| {
                let tile = land.tile(x0 + x + k % 2 * step, z0 + z + k / 2 * step);
                if tile.0 == 0 { material(x, z) } else { tile }
            });
            quad(x0 + x, z0 + z, step, heights, tiles, true);
            continue;
        }
        // A building may occupy only part of a coarse square. Keep a
        // smaller square intact where every street corner is level and
        // of the same material. Never bridge a hole or smooth a step.
        let half = step / 2;
        for (dz, dx) in [(0, 0), (0, half), (half, 0), (half, half)] {
            let (x, z) = (x + dx, z + dz);
            let tile = material(x, z);
            if half > 1 {
                if let Some(y) = own.cell(x as usize, z as usize) {
                    let h = y as f32 + 1.0;
                    let level = (0..=half).all(|a| (0..=half).all(|b| {
                        let (u, v) = (x + a, z + b);
                        (a == half || b == half || own.cell(u as usize, v as usize) == Some(y) && material(u, v) == tile)
                            && own.point(u as usize, v as usize).and_then(|c| c.of(y)).unwrap_or(h) == h
                    }));
                    if level {
                        quad(x0 + x, z0 + z, half, [h; 4], [tile; 4], false);
                        continue;
                    }
                }
            }
            for i in 0..half * half {
                let (x, z) = (x + i % half, z + i / half);
                let Some(y) = own.cell(x as usize, z as usize) else { continue };
                let heights = [0, 1, 2, 3].map(|k| own.point(x as usize + k % 2, z as usize + k / 2).and_then(|c| c.of(y)).unwrap_or(y as f32 + 1.0));
                quad(x0 + x, z0 + z, 1, heights, [material(x, z); 4], false);
            }
        }
    }
}

/// Build a region. Its chunks and those around it have to be there.
pub fn region(world: &World, [rx, rz]: [i32; 2], fine: bool) -> Region {
    let land = Land::new(world, [rx, rz]);
    let mut parts: [Vec<f32>; PARTS.len()] = Default::default();
    let mut spans = [[[0; 2]; CHUNKS]; PARTS.len()];
    for i in 0..CHUNKS {
        let (cx, cz) = (rx * SIDE + i as i32 % SIDE, rz * SIDE + i as i32 / SIDE);
        let mesh = build(world, cx, cz, land.chunk(cx, cz), true, false, false);
        let of = |kind| {
            let (first, count) = mesh.ranges.all(kind);
            &mesh.vertices[first as usize * FLOATS_PER_VERTEX..(first + count) as usize * FLOATS_PER_VERTEX]
        };
        let shade = if bare() { Vec::new() } else { super::sunny::shade(world, cx, cz) };
        let begins = parts.each_ref().map(Vec::len);
        for ((part, out), spans) in PARTS.into_iter().zip(&mut parts).zip(&mut spans) {
            let first = (out.len() / FLOATS_PER_VERTEX) as u32;
            match part {
                Part::Ground(0) if !fine => {}
                Part::Ground(k) => ground(out, &land, &shade, cx, cz, STEPS[k]),
                Part::Things | Part::Crowns | Part::Hulls => {
                    let from = out.len();
                    out.extend_from_slice(of(match part {
                        Part::Crowns => Kind::Crowns,
                        Part::Hulls => Kind::Hulls,
                        _ => Kind::Terrain,
                    }));
                    land.seat(&mut out[from..], cx, cz);
                }
                Part::Water => out.extend_from_slice(of(Kind::Water)),
                Part::Glass => out.extend_from_slice(of(Kind::Glass)),
            }
            spans[i] = [first, (out.len() / FLOATS_PER_VERTEX) as u32];
        }
        for ((part, out), begin) in PARTS.into_iter().zip(&mut parts).zip(begins) {
            if !matches!(part, Part::Water | Part::Glass) {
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

/// Cinders give the same shares whichever corner a triangle begins with, and a
/// third material takes no part in them.
#[test]
fn cinders_do_not_depend_on_the_first_corner() {
    let shares = |corners: [(block::Id, bool); 3]| {
        let mut out = Vec::new();
        triangle(&mut out, [0, 1, 2].map(|k| Point {
            at: [(k == 1) as u32 as f32, 0.0, (k == 2) as u32 as f32],
            normal: [0.0, 1.0, 0.0],
            fall: 0.0,
            shade: 0.0,
            tile: corners[k].0,
            ashes: corners[k].1,
        }));
        let marks: Vec<f32> = out.chunks_exact(FLOATS_PER_VERTEX).map(|v| v[9]).collect();
        [0, 1, 2].map(|k| marks[k])
    };
    let (plain, burnt, rock, stone) = ((block::GRAVEL, false), (block::GRAVEL, true), (block::BASALT, false), (block::STONE, false));
    let near = |a: [f32; 3], b: [f32; 3]| assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-6), "{a:?} {b:?}");
    let [none, half, all] = [0.0, 0.55, 1.0].map(|share| mark(block::BASALT, share));
    near(shares([burnt, plain, plain]), [half, none, none]);
    near(shares([plain, burnt, plain]), [none, half, none]);
    near(shares([plain, plain, burnt]), [none, none, half]);
    near(shares([burnt, rock, plain]), [half, all, none]);
    near(shares([plain; 3]), [mark(block::GRAVEL, 0.0); 3]);
    // Seen from the rock the rest is gravel, and stone is none.
    near(shares([rock, burnt, stone]), [0.0, 0.45, 0.0].map(|share| mark(block::GRAVEL, share)));
    near(shares([rock, stone, burnt]), [0.0, 1.0, 0.0].map(|share| mark(block::STONE, share)));
}
