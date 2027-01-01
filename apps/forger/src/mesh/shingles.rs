//! Sloping roofs. Houses are made of blocks, so a roof is a stair on both
//! sides of a ridge. It is drawn as what it stands for: a slope with rows of
//! shingles, boards at the gables and a beam on the ridge. Only the picture
//! changes, the world keeps its blocks.

use alloc::vec::Vec;

use super::vegetation::{hash, unit};
use super::{push_vertex, MaskCell, CHUNK_X, CHUNK_Z, FACE_LIGHT};
use crate::block;
use crate::math::*;
use crate::textures;
use crate::world::World;

/// Farthest ridge from the eave, in blocks.
const REACH: i32 = 14;
/// Rows of shingles on the way of one block, and shingles side by side.
const ROWS: i32 = 4;
const BESIDE: i32 = 4;
/// How far the lower end of a shingle stands above the next row.
const LIFT: f32 = 0.055;
/// Height of the boards at the edge.
const THICK: f32 = 0.42;

/// How the roof goes across one column.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pitch {
    pub y: i32,
    pub id: block::Id,
    /// It slopes along x (0) or z (2).
    pub axis: usize,
    /// Heights above the foot of the cell at both edges and in the middle.
    pub high: [f32; 3],
}

impl Pitch {
    /// Height above the foot of the cell on the way across, 0 to 1.
    pub fn at(&self, s: f32) -> f32 {
        let [a, b, middle] = self.high;
        if s < 0.5 { a + (middle - a) * s * 2.0 } else { middle + (b - middle) * (s - 0.5) * 2.0 }
    }
}

fn made_of(id: block::Id) -> bool {
    matches!(id, block::WOOD_PLANKS | block::BRICK)
}

fn top(world: &World, x: i32, z: i32) -> Option<(i32, block::Id)> {
    let y = world.roof(x, z)?;
    Some((y, world.seen(x, y, z))).filter(|t| made_of(t.1))
}

/// The roof of a column if it is a part of a slope that has a ridge. Stairs
/// that lead up to a floor or a wall stay stairs.
pub fn pitch(world: &World, x: i32, z: i32) -> Option<Pitch> {
    let (y, id) = top(world, x, z)?;
    let step = |axis: usize, n: i32| {
        let (dx, dz) = if axis == 0 { (n, 0) } else { (0, n) };
        top(world, x + dx, z + dz).filter(|t| t.1 == id).map(|t| t.0 - y)
    };
    let slopes = |axis: usize| [-1, 1].iter().any(|n| step(axis, *n).is_some_and(|d| d.abs() == 1));
    let axis = match (slopes(0), slopes(2)) {
        (true, false) => 0,
        (false, true) => 2,
        _ => return None,
    };
    let lower = |d: Option<i32>| d.is_none_or(|d| d < 0);
    let (before, after) = (step(axis, -1), step(axis, 1));
    let high = match (before, after) {
        (a, b) if lower(a) && lower(b) => [0.5, 0.5, 1.0],
        // Two columns carry the ridge.
        (a, Some(0)) if lower(a) && lower(step(axis, 2)) => [0.5, 1.5, 1.0],
        (Some(0), b) if lower(b) && lower(step(axis, -2)) => [1.5, 0.5, 1.0],
        (a, Some(1)) if lower(a) && ends(&step, axis, 1) => [0.5, 1.5, 1.0],
        (Some(1), b) if lower(b) && ends(&step, axis, -1) => [1.5, 0.5, 1.0],
        _ => return None,
    };
    Some(Pitch { y, id, axis, high })
}

/// Whether the way up ends at a ridge and goes down again behind it.
fn ends(step: &impl Fn(usize, i32) -> Option<i32>, axis: usize, way: i32) -> bool {
    let mut n = 1;
    while n < REACH && step(axis, (n + 1) * way) == Some(n + 1) {
        n += 1;
    }
    let level = step(axis, (n + 1) * way) == Some(n);
    let behind = step(axis, (n + 1 + level as i32) * way);
    n < REACH && behind == Some(n - 1)
}

/// What the wall below a roof is made of. Roofs are two blocks thick, and the
/// lower one would show as a step in the gable.
fn lining(world: &World, [x, z]: [i32; 2], p: &Pitch) -> Option<block::Id> {
    let below = |down: i32| world.seen(x, p.y - down, z);
    let id = if below(1) == p.id { below(2) } else { below(1) };
    (id != block::AIR && !block::is_shaped(id) && !block::is_transparent(id)).then(|| textures::face_block_id(id, textures::Face::North))
}

/// A side of the lower block of a roof looks like the wall where it belongs to
/// a gable.
pub(super) fn clad(world: &World, slopes: &[([i32; 2], Pitch)], [x, y, z]: [i32; 3], mut cell: MaskCell) -> MaskCell {
    if made_of(cell.block_id) {
        // Sides that look along the ridge.
        let ends = |p: &Pitch| (cell.face >= 4) == (p.axis == 0);
        let own = slopes.iter().find(|(at, p)| *at == [x, z] && p.y == y + 1 && p.id == cell.block_id && ends(p));
        cell.tex_id = own.and_then(|(_, p)| lining(world, [x, z], p)).unwrap_or(cell.tex_id);
    }
    cell
}

struct Roofer<'a> {
    out: &'a mut Vec<f32>,
    foot: V3,
    axis: usize,
}

impl Roofer<'_> {
    /// Across the slope, up, and along the ridge.
    fn turn(&self, [s, h, r]: V3) -> V3 {
        if self.axis == 0 { [s, h, r] } else { [r, h, s] }
    }

    /// A flat convex piece with the grain of `tile` along `grain`.
    fn piece(&mut self, points: &[V3], normal: V3, tile: block::Id, light: f32, from: [f32; 2], grain: usize) {
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        let normal = normalize(self.turn(normal));
        let points: Vec<(V3, (f32, f32))> = points.iter().map(|&p| {
            let across = if grain == 2 { p[0] + p[1] } else { p[2] };
            let u = (from[0] + p[grain]).clamp(0.0, 1.0);
            let v = (from[1] + across).clamp(0.0, 1.0);
            (add(self.foot, self.turn(p)), (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v))
        }).collect();
        let [a, b, c] = [0, 1, 2].map(|i| points[i].0);
        let front = dot(cross(sub(b, a), sub(c, a)), normal) > 0.0;
        for i in 1..points.len() - 1 {
            for k in if front { [0, i, i + 1] } else { [0, i + 1, i] } {
                push_vertex(self.out, points[k].0, points[k].1, light, normal, 0.0);
            }
        }
    }

    /// Shingles between two places on the way across. The first is the lower.
    fn rows(&mut self, p: &Pitch, [low, high]: [f32; 2], seed: V3) {
        let count = ((high - low).abs() * ROWS as f32 + 0.5) as i32;
        let way = (high - low).signum();
        for row in 0..count {
            let at = |i: i32| low + (high - low) * i as f32 / count as f32;
            let (a, b) = (at(row), at(row + 1));
            let (ha, hb) = (p.at(a), p.at(b));
            let number = floor((seed[1] + ha) * ROWS as f32 + 0.5);
            let shift = if number & 1 == 0 { 0.0 } else { 0.5 };
            for i in 0..=BESIDE {
                let r = [i as f32 - shift, i as f32 + 1.0 - shift].map(|r| (r / BESIDE as f32).clamp(0.0, 1.0));
                if r[1] - r[0] < 0.01 {
                    continue;
                }
                // The two halves on both sides of a column are one shingle.
                let own = floor(seed[2]) * BESIDE + i;
                let h = hash(own, number, floor(seed[0]));
                let lift = LIFT + unit(h, 0) * 0.03;
                let light = 0.8 + unit(h, 8) * 0.2;
                let from = [unit(h, 12) * 0.6 - a.min(b), unit(h, 18) * 0.7 - r[0]];
                let slope = [-way, 1.0, 0.0];
                self.piece(&[[a, ha + lift, r[0]], [a, ha + lift, r[1]], [b, hb + 0.01, r[1]], [b, hb + 0.01, r[0]]], slope, p.id, light, from, 0);
                self.piece(&[[a, ha - 0.02, r[0]], [a, ha - 0.02, r[1]], [a, ha + lift, r[1]], [a, ha + lift, r[0]]], [-way, 0.2, 0.0], p.id, light * 0.8, from, 2);
            }
        }
    }

    /// The wall under the roof goes on up to the shingles.
    fn wall(&mut self, p: &Pitch, r: f32, forward: bool, above: f32, tile: block::Id) {
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        let normal = self.turn([0.0, 0.0, if forward { 1.0 } else { -1.0 }]);
        let light = FACE_LIGHT[if self.axis == 0 { 4 } else { 2 }];
        // Across and up make a right angle that looks along z, or against x.
        let front = forward == (self.axis == 0);
        for [a, b] in [[0.0, 0.5], [0.5, 1.0]] {
            let [ha, hb] = [p.at(a) + above, p.at(b) + above];
            // A tile ends with its cell, the next one begins above it. A slope
            // that comes through there is cut at that place.
            let cut = if (ha - 1.0) * (hb - 1.0) < 0.0 { a + (b - a) * (1.0 - ha) / (hb - ha) } else { b };
            for ([a, ha], [b, hb]) in [([a, ha], [cut, if cut < b { 1.0 } else { hb }]), ([cut, 1.0], [b, hb])] {
                for floor in [0.0, 1.0] {
                    let [ha, hb] = [ha, hb].map(|h: f32| h.clamp(floor, floor + 1.0));
                    if b - a < 0.0001 || ha.max(hb) - floor < 0.0001 {
                        continue;
                    }
                    let points = [[a, floor, r], [b, floor, r], [b, hb, r], [a, ha, r]].map(|q: V3| {
                        (add(self.foot, self.turn(q)), (-(u0 + (u1 - u0) * q[0]), v1 + (v0 - v1) * (q[1] - floor)))
                    });
                    // The half without a height of its own is empty.
                    for (_, half) in [(hb, [0, 1, 2]), (ha, [0, 2, 3])].iter().filter(|(h, _)| h - floor > 0.0001) {
                        for i in if front { [0, 1, 2] } else { [0, 2, 1] } {
                            push_vertex(self.out, points[half[i]].0, points[half[i]].1, light, normal, 0.0);
                        }
                    }
                }
            }
        }
    }

    /// The outline of the roof between two heights, seen along the ridge.
    fn gable(&mut self, p: &Pitch, r: f32, forward: bool, above: f32, tile: block::Id) {
        let normal = [0.0, 0.0, if forward { 1.0 } else { -1.0 }];
        for [a, b] in [[0.0, 0.5], [0.5, 1.0]] {
            let foot = |s: f32| p.at(s) - THICK;
            let points = [[a, foot(a), r], [b, foot(b), r], [b, p.at(b) + above, r], [a, p.at(a) + above, r]];
            self.piece(&points, normal, tile, 0.9, [0.0, 0.0], 0);
        }
    }
}

/// Draws the slopes of a chunk into its layers.
pub fn build(world: &World, slopes: &[([i32; 2], Pitch)], layers: &mut [Vec<f32>]) {
    for &([x, z], p) in slopes {
        let way = |s: i32, r: i32| if p.axis == 0 { (x + s, z + r) } else { (x + r, z + s) };
        let holds = |s: i32, r: i32, y: i32| {
            let (x, z) = way(s, r);
            world.is_solid(x, y - 1, z)
        };
        let next = |s: i32, r: i32| {
            let (x, z) = way(s, r);
            pitch(world, x, z)
        };
        let foot = [x as f32, p.y as f32, z as f32];
        let mut on = Roofer { out: &mut layers[p.y as usize / 16], foot, axis: p.axis };
        let seed = if p.axis == 0 { [foot[0], foot[1], foot[2]] } else { [foot[2], foot[1], foot[0]] };
        let ridge = p.high[2] > p.high[0].max(p.high[1]);
        if ridge {
            on.rows(&p, [0.0, 0.5], seed);
            on.rows(&p, [1.0, 0.5], seed);
        } else if p.high[0] < p.high[1] {
            on.rows(&p, [0.0, 1.0], seed);
        } else {
            on.rows(&p, [1.0, 0.0], seed);
        }
        // A beam covers where both sides meet.
        for (s, there) in [(0.5, ridge), (1.0, !ridge && p.high[1] > 1.4 && next(1, 0).is_some_and(|n| n.y == p.y)), (0.0, !ridge && p.high[0] > 1.4 && next(-1, 0).is_some_and(|n| n.y == p.y))] {
            if there {
                let h = p.at(s);
                for side in [-1.0, 1.0] {
                    on.piece(&[[s, h + 0.13, 0.0], [s, h + 0.13, 1.0], [s + side * 0.17, h - 0.05, 1.0], [s + side * 0.17, h - 0.05, 0.0]], [side, 1.0, 0.0], block::WOOD_LOG, 0.85, [0.0, 0.3], 2);
                }
            }
        }
        let held = holds(0, 0, p.y);
        let wall = lining(world, [x, z], &p).unwrap_or(p.id);
        for (r, n) in [(0.0, -1), (1.0, 1)] {
            let beside = next(0, n).filter(|b| b.y == p.y && b.axis == p.axis && b.high == p.high);
            if beside.is_none() {
                // The gable: closed down to the wall, and a board before it.
                if held {
                    on.wall(&p, r, n > 0, 0.0, wall);
                }
                on.gable(&p, r + n as f32 * 0.05, n > 0, 0.1, block::WOOD_LOG);
                for [a, b] in [[0.0, 0.5], [0.5, 1.0]] {
                    let edge = [r, r + n as f32 * 0.05];
                    on.piece(&[[a, p.at(a) + 0.1, edge[0]], [b, p.at(b) + 0.1, edge[0]], [b, p.at(b) + 0.1, edge[1]], [a, p.at(a) + 0.1, edge[1]]], [0.0, 1.0, 0.0], block::WOOD_LOG, 0.9, [0.0, 0.0], 0);
                }
            } else if held && !holds(0, n, p.y) {
                on.wall(&p, r, n > 0, -THICK, wall);
            }
        }
        for (s, n) in [(0.0, -1), (1.0, 1)] {
            let h = p.at(s);
            if h < 1.0 && next(n, 0).is_none_or(|b| b.y != p.y - 1) {
                // The board at the eave.
                let bottom = if held { 0.0 } else { h - THICK };
                on.piece(&[[s, bottom, 0.0], [s, bottom, 1.0], [s, h + 0.03, 1.0], [s, h + 0.03, 0.0]], [n as f32, 0.0, 0.0], block::WOOD_LOG, 0.85, [0.0, 0.0], 2);
            }
        }
        if !held {
            for [a, b] in [[0.0, 0.5], [0.5, 1.0]] {
                let points = [[a, p.at(a) - THICK, 0.0], [b, p.at(b) - THICK, 0.0], [b, p.at(b) - THICK, 1.0], [a, p.at(a) - THICK, 1.0]];
                on.piece(&points, [(p.at(b) - p.at(a)) * 2.0, -1.0, 0.0], block::WOOD_PLANKS, 0.7, [0.0, 0.0], 2);
            }
        }
    }
}

/// All slopes of a chunk.
pub fn find(world: &World, cx: i32, cz: i32) -> Vec<([i32; 2], Pitch)> {
    let from = [cx * CHUNK_X as i32, cz * CHUNK_Z as i32];
    let columns = (0..(CHUNK_X * CHUNK_Z) as i32).map(|i| [from[0] + i % CHUNK_X as i32, from[1] + i / CHUNK_X as i32]);
    columns.filter_map(|[x, z]| Some(([x, z], pitch(world, x, z)?))).collect()
}
