//! Sails: sheets of cloth over many cells that hang between two spars and
//! belly out together.

use super::{push_vertex, textures, Vec, FLOATS_PER_VERTEX};
use crate::block::{self, SAIL, WOOD_LOG};
use crate::circuit::AHEAD;
use crate::math::*;
use crate::physics::{step, Cell};

/// Pieces of a side of one cell.
const FINE: usize = 5;
/// Cells looked at to find the edge of a sheet.
const WIDEST: i32 = 16;

/// How a sheet stands: its axis, and cells of the same sheet to the left, to
/// the right, below and above.
#[derive(Clone, Copy)]
pub struct Sheet {
    axis: usize,
    left: i32,
    right: i32,
    below: i32,
    above: i32,
}

/// 0 for a sheet that faces north and south, 1 for one that faces the sides.
pub fn axis(id: block::Id) -> Option<usize> {
    block::set(id).filter(|s| s.item == SAIL).map(|s| s.direction as usize & 1)
}

impl Sheet {
    pub fn of(cell: Cell, id: block::Id, at: impl Fn(Cell) -> block::Id) -> Option<Sheet> {
        let axis = axis(id)?;
        let run = |way: Cell| {
            let mut c = cell;
            (0..WIDEST).take_while(|_| {
                c = step(c, way);
                self::axis(at(c)) == Some(axis)
            }).count() as i32
        };
        let right = AHEAD[axis + 1];
        Some(Sheet { axis, left: run([-right[0], 0, -right[2]]), right: run(right), below: run([0, -1, 0]), above: run([0, 1, 0]) })
    }

    /// Where the cloth looks to.
    pub fn normal(&self) -> V3 {
        AHEAD[self.axis].map(|v| v as f32)
    }

    /// The cloth of one cell around its middle. `belly` goes from -1 to 1,
    /// against or along `normal`; loose cloth flaps with `beat`, in radians.
    pub fn cloth(&self, out: &mut Vec<f32>, belly: f32, beat: f32) {
        let (n, right) = (self.normal(), AHEAD[self.axis + 1].map(|v| v as f32));
        let (wide, high) = ((self.left + self.right + 1) as f32, (self.below + self.above + 1) as f32);
        let deep = belly * (0.26 * wide.min(high)).min(0.95);
        let loose = 0.07 * (1.0 - belly.abs()).max(0.12) * (beat != 0.0) as u8 as f32;
        let part = |i: usize| i as f32 / FINE as f32;
        let out_at = |i: usize, k: usize| {
            let (u, v) = ((self.left as f32 + part(i)) / wide, (self.below as f32 + part(k)) / high);
            // Deepest below the middle, tight at the spars.
            let full = 4.0 * u * (1.0 - u) * 0.75 + 0.25;
            let hang = 4.0 * v * (1.0 - v) * (1.25 - 0.5 * v);
            deep * full * hang + loose * sin_cos(beat + u * wide * 2.1 - v * high * 1.3).0 * hang.min(1.0)
        };
        let spot = |i: usize, k: usize| add(add(scale(right, part(i) - 0.5), [0.0, part(k) - 0.5, 0.0]), scale(n, out_at(i, k)));
        let (u0, v0, u1, v1) = textures::block_uv(textures::WOOL);
        let uv = |i: usize, k: usize| (-(u0 + (u1 - u0) * part(i)), v1 + (v0 - v1) * part(k));
        for (i, k) in (0..FINE).flat_map(|i| (0..FINE).map(move |k| (i, k))) {
            let around = [(i, k), (i + 1, k), (i + 1, k + 1), (i, k + 1)];
            let p = around.map(|(a, b)| spot(a, b));
            let up = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            for (order, normal) in [([0, 1, 2, 0, 2, 3], up), ([0, 2, 1, 0, 3, 2], scale(up, -1.0))] {
                for j in order {
                    let (a, b) = around[j];
                    push_vertex(out, p[j], uv(a, b), 0.95, normal, 0.0);
                }
            }
        }
        for (edge, y) in [(self.above, 0.47), (self.below, -0.47)] {
            if edge == 0 {
                let end = |k: f32| add(scale(right, k), [0.0, y - 0.05, 0.0]);
                super::devices::beam(out, end(-0.5), end(0.5), 0.05, 0.1, WOOD_LOG);
            }
        }
    }
}

/// A sail in the world, slack as it hangs.
pub(super) fn moored(out: &mut Vec<f32>, world: &super::World, cell: Cell, id: block::Id) {
    let Some(sheet) = Sheet::of(cell, id, |[x, y, z]| world.get_block(x, y, z)) else { return };
    let from = out.len();
    sheet.cloth(out, 0.18, 0.0);
    for v in out[from..].chunks_exact_mut(FLOATS_PER_VERTEX) {
        (0..3).for_each(|k| v[k] += cell[k] as f32 + 0.5);
    }
}
