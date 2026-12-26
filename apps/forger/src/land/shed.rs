//! An engine shed that fell in: brick walls with holes, half a roof, and an
//! engine below the rubble. A few old rails lead out of its door.

use alloc::vec::Vec;

use super::{hollow, places, wild, Lines};
use crate::block::{self, Id};
use crate::world::SEA_LEVEL;

type Cell = [i32; 3];

/// The village it belongs to, and how far from the line it may stand.
pub const STOP: i32 = 2;
const NEAR: i32 = 34;
const FAR: i32 = 90;
const LONG: i32 = 13;
const HALF: i32 = 3;
const TALL: i32 = 4;
/// Rails in front of the door that are left.
const YARD: i32 = 7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shed {
    /// Ground below the door, and which way the shed goes on from there.
    door: Cell,
    dir: i32,
}

/// The same chance for the same place, from 0 to 99.
fn chance(a: i32, b: i32, up: i32) -> u32 {
    let n = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ (up as u32).wrapping_mul(0xC2B2_AE3D);
    ((n ^ n >> 15).wrapping_mul(0x2545_F491) >> 16) % 100
}

impl Shed {
    fn at(&self, a: i32, b: i32, up: i32) -> Cell {
        [self.door[0] + self.dir * a, self.door[1] + up, self.door[2] + b]
    }

    /// The rail below the engine, and the way it looks: out of the door.
    pub fn engine(&self) -> (Cell, [f32; 3]) {
        (self.at(6, 0, 1), [-self.dir as f32, 0.0, 0.0])
    }

    /// Where somebody stands in front of it.
    pub fn yard(&self) -> Cell {
        self.at(-4, 2, 1)
    }

    pub fn holds(&self, [x, _, z]: [f32; 3]) -> bool {
        let a = (x - self.door[0] as f32) * self.dir as f32;
        (-1.0..LONG as f32 + 1.0).contains(&a) && (z - self.door[2] as f32 - 0.5).abs() < HALF as f32
    }

    /// Cells inside that rubble has filled.
    pub fn inside(&self) -> impl Iterator<Item = Cell> + '_ {
        (1..LONG).flat_map(move |a| (1 - HALF..HALF).flat_map(move |b| (1..=TALL).map(move |up| self.at(a, b, up))))
    }

    pub fn cells(&self) -> Vec<(Cell, Id)> {
        let mut all = Vec::new();
        for a in -YARD..=LONG {
            for b in -HALF..=HALF {
                all.push((self.at(a, b, 0), if a < 0 { block::GRAVEL } else { block::STONE }));
                all.push((self.at(a, b, -1), block::STONE));
                for up in 1..=TALL + 3 {
                    all.push((self.at(a, b, up), self.part(a, b, up)));
                }
            }
        }
        all
    }

    fn part(&self, a: i32, b: i32, up: i32) -> Id {
        let luck = chance(a, b, up);
        if b == 0 && up == 1 && a < LONG {
            return block::rail_cell(1);
        }
        if a < 0 {
            return block::AIR;
        }
        let door = a == 0 && b.abs() < 2;
        let wall = b.abs() == HALF || a == LONG || a == 0;
        if wall && up <= TALL {
            // The higher, the more has fallen out.
            let stays = !door && (up == 1 || luck > 8 * up as u32);
            return if stays { block::BRICK } else { block::AIR };
        }
        if up == TALL + 1 {
            // The roof is left at the back, and some beams elsewhere.
            let stays = a > 9 || b.abs() == HALF || a % 4 == 1;
            return if stays && luck > 12 { block::WOOD_PLANKS } else { block::AIR };
        }
        // Rubble, highest over the engine and flat towards the door.
        let pile = ((a - 1).min(LONG - a + 1).min(4) - (b.abs() - 1).max(0)).min(TALL);
        if !wall && up <= pile && (b != 0 || up > 1) {
            return if luck < 10 { block::WOOD_PLANKS } else { block::GRAVEL };
        }
        block::AIR
    }
}

fn fits(lines: &Lines, s: &Shed) -> bool {
    let seed = lines.of.seed;
    (-YARD..=LONG).step_by(5).chain([LONG]).all(|a| {
        [-HALF, 0, HALF].iter().all(|&b| {
            let [x, y, z] = s.at(a, b, 0);
            let free = places::near(lines.of, x, z).is_none_or(|p| p.reach(x, z) <= 0.0) && lines.bed(x, z).is_none();
            (wild(seed, x, z).height - y).abs() <= 4 && y > SEA_LEVEL + 1 && free && !(-4..=1).any(|up| hollow(seed, x, y + up, z))
        })
    })
}

/// The shed near its village, as close to the line as there is level ground.
pub fn shed(lines: &Lines) -> Option<Shed> {
    let [sx, _, sz] = lines.village(STOP)?;
    let mut spots = Vec::new();
    // Along the line to both sides of the village.
    for east in [1, -1] {
        let mut last = sz;
        for off in (0..=1000).step_by(16) {
            let x = sx + off * east;
            let across = (0..=if off == 0 { 200 } else { 60 }).step_by(3).flat_map(|d| [last + d, last - d]);
            let Some(z) = across.into_iter().find(|z| lines.bed(x, *z).is_some()) else { continue };
            last = z;
            for side in (NEAR..=FAR).step_by(6).flat_map(|d| [d, -d]) {
                spots.push((off / 2 + side.abs(), [x, z + side]));
            }
        }
    }
    spots.sort_unstable();
    spots.into_iter().find_map(|(_, [x, z])| {
        let y = wild(lines.of.seed, x, z).height;
        [1, -1].into_iter().map(|dir| Shed { door: [x, y, z], dir }).find(|s| fits(lines, s))
    })
}
