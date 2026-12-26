//! A mine that came down: steps into a hill, a gallery with props, three
//! falls of rubble in it and a chamber at its end where people wait.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::{hollow, places, wild, Lines};
use crate::block::{self, Id};
use crate::world::SEA_LEVEL;

type Cell = [i32; 3];

/// Steps down, the end of the gallery and of the chamber, along its way.
const DOWN: i32 = 16;
const END: i32 = 58;
const BACK: i32 = 66;
const HALF: i32 = 4;
/// Where the roof came down, and how high the hole above it is full of rubble.
const FALLS: [(i32, i32); 3] = [(24, 29), (37, 43), (52, 56)];
const PILE: i32 = 4;
/// The village it belongs to, and how far from the well it is looked for.
pub const STOP: i32 = 3;
const NEAR: i32 = 90;
const FAR: i32 = 420;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mine {
    /// Ground in front of the first step.
    from: Cell,
    dir: [i32; 2],
}

impl Mine {
    fn at(&self, a: i32, b: i32, y: i32) -> Cell {
        let [dx, dz] = self.dir;
        [self.from[0] + dx * a - dz * b, y, self.from[2] + dz * a + dx * b]
    }

    /// Height of the floor below the feet.
    fn floor(&self, a: i32) -> i32 {
        self.from[1] - a.clamp(0, DOWN)
    }

    /// Where somebody stands who has come out.
    pub fn mouth(&self) -> Cell {
        self.at(-3, 0, self.from[1] + 1)
    }

    /// Where the buried ones wait.
    pub fn waits(&self) -> [Cell; 3] {
        [(61, -1), (63, 1), (62, 2)].map(|(a, b)| self.at(a, b, self.floor(a) + 1))
    }

    fn rubble(a: i32) -> bool {
        FALLS.iter().any(|(from, to)| (*from..=*to).contains(&a))
    }

    pub fn cells(&self) -> Vec<(Cell, Id)> {
        let mut all = Vec::new();
        // Level ground to stand on, and nothing in the way.
        for (a, b) in (-5..=0).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
            all.push((self.at(a, b, self.from[1]), block::GRAVEL));
            all.push((self.at(a, b, self.from[1] - 1), block::STONE));
            (1..=5).for_each(|up| all.push((self.at(a, b, self.from[1] + up), block::AIR)));
        }
        for (a, b) in (1..END).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
            let (y, tall) = (self.floor(a), if a <= DOWN + 1 { 4 } else { 3 });
            let falls = Self::rubble(a);
            let prop = a % 4 == 2 && !falls;
            for up in 1..=tall {
                let id = match () {
                    _ if falls => block::GRAVEL,
                    _ if prop && up == tall => block::WOOD_PLANKS,
                    _ if prop && b != 0 => block::WOOD_LOG,
                    _ => block::AIR,
                };
                all.push((self.at(a, b, y + up), id));
            }
            // More comes after when it is dug away.
            if falls {
                (1..=PILE - b.abs()).for_each(|up| all.push((self.at(a, b, y + tall + up), block::GRAVEL)));
            }
        }
        for (a, b) in (END..=BACK).flat_map(|a| (-HALF..=HALF).map(move |b| (a, b))) {
            let y = self.floor(a);
            let prop = (a == END + 2 || a == BACK - 2) && b.abs() == 3;
            let coal = |a: i32, b: i32| (a * 7 + b * 5).rem_euclid(9) < 4;
            for up in 1..=4 {
                all.push((self.at(a, b, y + up), if prop { block::WOOD_LOG } else { block::AIR }));
            }
            // The seam they were after.
            if a == BACK && coal(a, b) {
                (1..=2).for_each(|up| all.push((self.at(a + 1, b, y + up), block::COAL_ORE)));
            }
        }
        let y = self.floor(END) + 1;
        for (a, b) in [(END + 3, -3), (BACK - 3, 3)] {
            all.push((self.at(a, b, y), block::TORCH));
        }
        // Lights as far as somebody has gone in before.
        for a in [5, 13, 20, 33, 48] {
            all.push((self.at(a, 1, self.floor(a) + 1), block::TORCH));
        }
        // What comes later replaces what was there, each cell counts once.
        let last: BTreeMap<Cell, Id> = all.into_iter().collect();
        last.into_iter().collect()
    }
}

fn fits(lines: &Lines, m: &Mine) -> bool {
    let seed = lines.of.seed;
    let height = |a: i32, b: i32| {
        let [x, _, z] = m.at(a, b, 0);
        wild(seed, x, z).height
    };
    // Flat before the steps, and enough rock over everything behind them.
    let flat = [(-5, -2), (-5, 2), (-1, -2), (-1, 2)].iter().all(|(a, b)| (height(*a, *b) - m.from[1]).abs() <= 2);
    flat && (2..=BACK + 1).step_by(4).all(|a| {
        [-HALF - 1, 0, HALF + 1].iter().all(|&b| {
            let [x, y, z] = m.at(a, b, m.floor(a));
            let over = if a <= DOWN { 2 } else { 9 };
            let free = places::near(lines.of, x, z).is_none_or(|s| s.reach(x, z) <= 0.0) && lines.bed(x, z).is_none();
            height(a, b) > (y + over).max(SEA_LEVEL) && free
        })
    }) && (2..=BACK + 2).step_by(2).all(|a| {
        // No cave leads in from the side.
        let wide = if a < END - 1 { 2 } else { HALF + 1 };
        [-wide, 0, wide].iter().all(|&b| {
            let [x, y, z] = m.at(a, b, m.floor(a));
            (0..=PILE + 4).all(|up| !hollow(seed, x, y + up, z))
        })
    })
}

/// The mine of the village at its stop, the nearest place that has room.
pub fn mine(lines: &Lines) -> Option<Mine> {
    let [wx, _, wz] = lines.village(STOP)?;
    let steps = || (-FAR..=FAR).step_by(10);
    let mut spots: Vec<[i32; 2]> = steps().flat_map(|a| steps().map(move |b| [a, b])).filter(|c| c[0].abs().max(c[1].abs()) >= NEAR).collect();
    spots.sort_by_key(|c| c[0] * c[0] + c[1] * c[1]);
    spots.into_iter().find_map(|[a, b]| {
        let (x, z) = (wx + a, wz + b);
        let y = wild(lines.of.seed, x, z).height;
        if y <= SEA_LEVEL + 2 {
            return None;
        }
        [[1, 0], [-1, 0], [0, 1], [0, -1]].into_iter().map(|dir| Mine { from: [x, y, z], dir }).find(|m| fits(lines, m))
    })
}
