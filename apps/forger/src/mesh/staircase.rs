//! Open flights in city buildings. Each cell climbed by the player has
//! one full-height tread and a half step against the next riser. Keep the
//! original wood and climbable rungs in the world for movement and digging.
use super::{castle::cube, cells::Cells, textures, Vec, World};
use crate::block::{self, AIR, WOOD_PLANKS};
use crate::land::city::FIELD;
use crate::math::V3;

const LEVEL: [V3; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
const K: f32 = core::f32::consts::FRAC_1_SQRT_2;
const PITCH: [V3; 3] = [[1., 0., 0.], [0., K, -K], [0., K, K]];

/// Draw only the run in this chunk. The two sides of the seam share the
/// same line for the rails and stringers. Both landings keep their slabs.
fn flight(out: &mut Vec<f32>, [x, y, z]: [i32; 3], start: i32, end: i32) {
    let (x, y, z) = (x as f32, y as f32 + 1.0, z as f32);
    for half in (2 * start).max(1)..2 * end {
        let rise = half as f32 * 0.5;
        cube(
            out,
            [x + 1., y + rise - 0.075, z + rise + 0.235],
            LEVEL,
            [0.98, 0.075, 0.265],
            WOOD_PLANKS,
            0.95,
        );
    }
    let from = (start as f32).max(0.48);
    let to = end as f32;
    let mid = (from + to) * 0.5;
    let length = (to - from) * K;
    for side in [x + 0.10, x + 1.90] {
        cube(
            out,
            [side, y + mid - 0.54, z + mid],
            PITCH,
            [0.073, 0.105, length],
            textures::METAL,
            0.95,
        );
        cube(
            out,
            [side, y + mid + 0.73, z + mid],
            PITCH,
            [0.045, 0.048, length],
            WOOD_PLANKS,
            0.95,
        );
        for i in start..end {
            let at = i as f32 + 0.76;
            cube(
                out,
                [side, y + at + 0.09, z + at],
                LEVEL,
                [0.026, 0.64, 0.026],
                textures::METAL,
                0.95,
            );
        }
    }
}

/// A changed tread, missing rung or new obstruction leaves the entire flight
/// to the ordinary mesher. Never infer stairs from a player's stacked blocks.
fn intact(world: &World, [x, y, z]: [i32; 3], base: block::Id) -> bool {
    let rung = block::set_cell(block::Set {
        item: block::LADDER,
        direction: 2,
        second: false,
        open: false,
    });
    for i in 0..=5 {
        for lane in 0..2 {
            let tread = if i == 0 { base } else { WOOD_PLANKS };
            let above = if i < 5 && lane == 0 { rung } else { AIR };
            for (dy, id) in [tread, above, AIR].into_iter().enumerate() {
                let p = (x + lane, y + i + dy as i32, z + i);
                if world.seen(p.0, p.1, p.2) != id || world.modifications.contains_key(&p) {
                    return false;
                }
            }
        }
    }
    true
}

/// Return whether this chunk has a flight to resolve when entering a room.
pub(super) fn build(
    world: &World,
    cx: i32,
    cz: i32,
    rooms: bool,
    cells: &mut Cells,
    out: &mut Vec<f32>,
) -> bool {
    let (x0, z0) = (cx * 16, cz * 16);
    for city in &world.lines.cities {
        if !city.holds(x0, z0) {
            continue;
        }
        let [a, b] = city.corner;
        let (i, k) = ((x0 - a).div_euclid(FIELD), (z0 - b).div_euclid(FIELD));
        let Some(house) = city.house(i, k) else {
            continue;
        };
        let high = house.storeys >= 4;
        let x = a + i * FIELD + FIELD / 2 - if high { 4 } else { 3 };
        let z = b + k * FIELD + FIELD / 2 - 3;
        let (start, end) = ((z0 - z).max(0), (z0 + 16 - z).min(5));
        if !(x0..x0 + 16).contains(&x) || start >= end {
            continue;
        }
        if !rooms {
            return true;
        }
        let lot = city.lot(i, k);
        for floor in 0..house.storeys {
            let y = lot + floor * 5;
            let base = if high {
                block::CONCRETE
            } else if floor == 0 {
                house.wall
            } else {
                WOOD_PLANKS
            };
            if !intact(world, [x, y, z], base) {
                continue;
            }
            for n in start..end {
                if n != 0 {
                    cells.hide(x, y + n, z + n);
                    cells.hide(x + 1, y + n, z + n);
                }
                cells.hide(x, y + n + 1, z + n);
            }
            // The first solid riser used to occlude the slab below it.
            // With open treads the floor is visible through the gaps.
            if floor == 0 && start == 0 {
                for lane in x..x + 2 {
                    let id = cells.get(lane, y, z + 1);
                    if id == base {
                        super::emit_top_quad(
                            out,
                            &mut 0,
                            lane,
                            y,
                            z + 1,
                            1,
                            1,
                            super::facade::cell(id, 0),
                        );
                    }
                }
            }
            flight(out, [x, y, z], start, end);
        }
        return true;
    }
    false
}
