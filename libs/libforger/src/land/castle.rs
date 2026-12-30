//! A small old castle on the rise above the sunflowers: a room behind the
//! gate, one beside it and a hall behind both. Its plan looks from the middle:
//! `a` to the east, `b` to the back, which is the north, and `y` up from the
//! floor. What is not made of blocks is drawn by `mesh/castle.rs`.

use super::{dice, unit};
use crate::block::{self, Id, AIR};

/// Half of the outer walls.
pub const HALF: i32 = 8;
/// Walls of the front rooms and of the hall, without what stands on them.
pub const LOW: i32 = 6;
pub const HIGH: i32 = 8;
/// The wall between the front rooms and the hall, and the one between the two
/// front rooms.
pub const CROSS: i32 = -1;
pub const BESIDE: i32 = -1;
/// The gate, two blocks wide, and the way into the hall behind it.
pub const GATE: [i32; 2] = [3, 4];
/// Middle, radius and height of the round towers, then the height of the roof.
pub const TOWERS: [([i32; 2], f32, i32, i32); 2] = [([-11, -10], 3.9, 12, 7), ([10, 10], 2.9, 15, 6)];
/// Highest cell of the plan, and the lowest of the foundation.
pub const TOP: i32 = 24;
pub const DEEP: i32 = -7;

/// Windows have a lattice and no glass, nobody gets through: wall, first cell along it, width, sill and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Cells of the wall: `a` or `b` stays the same.
    pub at: i32,
    pub along_a: bool,
    pub from: i32,
    pub wide: i32,
    pub sill: i32,
    pub tall: i32,
}

const fn window(along_a: bool, at: i32, from: i32, wide: i32, sill: i32, tall: i32) -> Window {
    Window { at, along_a, from, wide, sill, tall }
}

pub const WINDOWS: [Window; 10] = [
    // Over the field to the lake.
    window(true, -HALF, -5, 2, 2, 2),
    window(true, -HALF, 6, 1, 2, 2),
    window(false, HALF, -5, 2, 2, 2),
    window(false, -HALF, -4, 1, 2, 2),
    window(true, HALF, -5, 1, 3, 3),
    window(true, HALF, -1, 3, 3, 3),
    window(true, HALF, 5, 1, 3, 3),
    window(false, -HALF, 2, 1, 3, 3),
    window(false, -HALF, 5, 1, 3, 3),
    window(false, HALF, 3, 1, 3, 3),
];

impl Window {
    fn holds(&self, a: i32, b: i32, y: i32) -> bool {
        let (across, along) = if self.along_a { (b, a) } else { (a, b) };
        across == self.at && (self.from..self.from + self.wide).contains(&along) && (self.sill..self.sill + self.tall).contains(&y)
    }
}

/// Height of the hall's roof over a row, the highest cell of it.
pub fn roof(b: i32) -> i32 {
    HIGH + (b - CROSS + 1).min(HALF + 1 - b)
}

/// Blocks from a column to the outside of the walls, zero in it.
pub fn beside(a: i32, b: i32) -> i32 {
    (a.abs() - HALF).max(b.abs() - HALF).max(0)
}

fn tower(a: i32, b: i32, y: i32) -> Option<Id> {
    TOWERS.iter().find_map(|&([ta, tb], radius, tall, roof)| {
        let far = ((a - ta).pow(2) + (b - tb).pow(2)) as f32;
        // The round wall and the round roof lie around these.
        let inside = |r: f32| r > 0.9 && far <= (r - 0.72) * (r - 0.72);
        let up = (y - tall) as f32 + 1.0;
        if y < tall {
            inside(radius).then_some(block::COBBLESTONE)
        } else {
            (up <= roof as f32 && inside((radius + 0.5) * (1.0 - up / roof as f32))).then_some(block::WOOLS + block::RED)
        }
    })
}

/// The computer on the bench, and the glass at the window beside it.
pub const COMPUTER: [i32; 3] = [-3, -7, 2];
pub const GLASS: [f32; 3] = [-5.1, -7.2, 1.95];

/// The stone in the hall that the four stand on: half its width and its first
/// row, then the lamps beside it and the book before it.
pub const STONE: [i32; 2] = [2, 6];
pub const STAND: [i32; 2] = [4, 5];
pub const BOOK: [i32; 3] = [0, 2, 1];

/// What stands in the rooms.
fn fitting(a: i32, b: i32, y: i32) -> Option<Id> {
    match (a, b, y) {
        // The bench goes around the corner.
        (-7..=-3, -7, 1) | (-7, -6..=-5, 1) => Some(block::CASTLE),
        _ if [a, b, y] == COMPUTER => Some(block::CASTLE),
        (-7, -7, 2) | (-6, -2, 3) => Some(block::LANTERN),
        // Books at the wall to the hall.
        (-7..=-5, -2, 1..=2) => Some(block::SHELF),
        (-3, -6, 1) => Some(block::turned(block::CHAIR, 2)),
        (_, _, 1..=4) if a.abs() <= STONE[0] && (STONE[1]..HALF).contains(&b) => Some(block::CASTLE),
        (_, _, 1..=2) if a.abs() == STAND[0] && b == STAND[1] => Some(block::CASTLE),
        (_, _, 3) if a.abs() == STAND[0] && b == STAND[1] => Some(block::LANTERN),
        _ if [a, b, y] == BOOK => Some(block::CASTLE),
        // They hang from the beams.
        (-6 | 6, 3, 5) => Some(block::LANTERN),
        _ => None,
    }
}

/// What stands in a cell, `None` where the land stays as it is.
pub fn cell(seed: u32, a: i32, b: i32, y: i32) -> Option<Id> {
    if let Some(id) = fitting(a, b, y) {
        return Some(id);
    }
    let luck = unit(dice(seed ^ (y as u32).wrapping_mul(0x9E37), a, b, 124));
    let wall = block::COBBLESTONE;
    if let Some(id) = tower(a, b, y) {
        return Some(id);
    }
    let (outer, inside) = (a.abs().max(b.abs()) == HALF, a.abs().max(b.abs()) < HALF);
    let hall = b >= CROSS;
    // The roof of the hall reaches one block over its walls.
    if (CROSS - 1..=HALF + 1).contains(&b) && a.abs() <= HALF && y == roof(b) {
        return Some(block::BRICK);
    }
    if !outer && !inside {
        // Room in front of the walls.
        return (beside(a, b) <= 2 && (1..=TOP).contains(&y)).then_some(AIR);
    }
    if y < 0 {
        return outer.then_some(block::COBBLESTONE);
    }
    let gate = GATE.contains(&a);
    if outer {
        let top = if !hall { LOW } else if a.abs() == HALF { roof(b) - 1 } else { HIGH };
        return match y {
            _ if y > top => Some(AIR),
            _ if b == -HALF && gate && (1..=3).contains(&y) => Some(AIR),
            _ if WINDOWS.iter().any(|w| w.holds(a, b, y)) => Some(block::CASTLE),
            _ => Some(wall),
        };
    }
    if y == 0 {
        // Boards in the room beside the gate, flat stones elsewhere.
        return Some(if a < BESIDE && b < CROSS { block::WOOD_PLANKS } else if luck < 0.5 { block::STONE } else { block::COBBLESTONE });
    }
    if b == CROSS {
        // The way into the hall is higher than it would have to be.
        return Some(if gate && y <= 5 { AIR } else if y < roof(b) { wall } else { AIR });
    }
    if !hall {
        if y == LOW {
            return Some(block::WOOD_PLANKS);
        }
        if a == BESIDE && y < LOW {
            return Some(if (-5..=-4).contains(&b) && y <= 3 { AIR } else { wall });
        }
    }
    Some(AIR)
}
