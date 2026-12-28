//! Chambers below the old towers, and the chests in them and in temples.

use super::places::{Plot, Site};
use crate::block;

/// The first land with chambers and chests.
pub const SINCE: u8 = 3;
/// How far below the ground the chamber is, and its middle from the tower's.
const DEEP: i32 = 10;
const BACK: i32 = -15;
/// Half of the chamber inside of its walls.
const HALF: i32 = 4;

/// Steps, a chamber with pillars and tombs, and a room behind a wall of
/// other stones.
pub(super) fn below(p: &mut Plot, site: &Site) {
    let [x, h, z] = site.pos;
    let floor = h - DEEP;
    let hollow = |p: &mut Plot, low: [i32; 3], high: [i32; 3]| {
        for y in low[1]..=high[1] {
            for (dx, dz) in (low[0]..=high[0]).flat_map(|dx| (low[2]..=high[2]).map(move |dz| (dx, dz))) {
                let edge = dx == low[0] || dx == high[0] || y == low[1] || y == high[1] || dz == low[2] || dz == high[2];
                let id = if edge { p.worn(x + dx, y, z + dz, block::COBBLESTONE, block::STONE) } else { block::AIR };
                p.put(x + dx, y, z + dz, id);
            }
        }
    };
    let (n, s) = (BACK - HALF - 1, BACK + HALF + 1);
    hollow(p, [-HALF - 1, floor, n], [HALF + 1, floor + 6, s]);
    // The ceiling comes down to the walls, and rests on pillars.
    for (dx, dz) in (-HALF..=HALF).flat_map(|dx| (-HALF..=HALF).map(move |dz| (dx, dz))) {
        let pillar = dx.abs() == 2 && dz.abs() == 2;
        for y in 1..=5 {
            if pillar || y == 5 && (dx.abs() == HALF || dz.abs() == HALF) {
                p.put(x + dx, floor + y, z + BACK + dz, if pillar && y != 1 && y != 5 { block::STONE } else { block::COBBLESTONE });
            }
        }
    }
    // The west side stays free in the middle, there is more behind it.
    for (dx, dz) in [(-HALF, 2), (HALF, -1)] {
        for dz in [dz, dz + 1] {
            p.put(x + dx, floor + 1, z + BACK + dz, block::SANDSTONE);
        }
    }
    // Behind the wall in the west.
    hollow(p, [-HALF - 5, floor, BACK - 2], [-HALF - 1, floor + 4, BACK + 2]);
    for y in 1..=2 {
        p.put(x - HALF - 1, floor + y, z + BACK, block::BRICK);
    }
    p.put(x - HALF - 4, floor + 1, z + BACK - 1, block::GOLD_ORE);
    p.put(x - HALF - 4, floor + 1, z + BACK, chest(3));
    p.put(x - HALF - 4, floor + 1, z + BACK + 1, block::DIAMOND_ORE);
    // The best is on a step at the far end, between two lights.
    for dx in -1..=1 {
        p.put(x + dx, floor + 1, z + BACK - HALF, block::COBBLESTONE);
    }
    p.put(x, floor + 2, z + BACK - HALF, chest(0));
    for dx in [-1, 1] {
        p.put(x + dx, floor + 2, z + BACK - HALF, block::TORCH);
    }
    // Whoever sees the bricks may think of this.
    p.put(x - HALF, floor + 1, z + BACK - 3, block::CHARGE);
    stairs(p, site);
}

/// From the middle of the tower down to the chamber.
fn stairs(p: &mut Plot, site: &Site) {
    let [x, h, z] = site.pos;
    // Above the first steps the guards had left something.
    p.put(x, h + 1, z - 2, block::AIR);
    for down in 1..=DEEP {
        let (y, dz) = (h - down, 1 - down);
        // Open to the tower, below a ceiling outside of it.
        let top = if dz >= -3 { h } else { y + 3 };
        for dx in -1..=1 {
            for up in y..=top + 1 {
                if dx == 0 && (y + 1..=top).contains(&up) {
                    p.put(x, up, z + dz, block::AIR);
                } else if up <= h && (dx == 0 || !(up == h && dz >= -3)) {
                    let id = p.worn(x + dx, up, z + dz, block::COBBLESTONE, block::STONE);
                    p.put(x + dx, up, z + dz, id);
                }
            }
        }
    }
    for y in 1..=3 {
        p.put(x, h - DEEP + y, z + BACK + HALF + 1, block::AIR);
    }
}

/// A closed chest. Its front looks south with 0, and on to the west.
pub(super) fn chest(direction: u8) -> block::Id {
    block::set_cell(block::Set { item: block::CHEST, direction, second: false, open: false })
}
