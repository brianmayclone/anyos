//! What is left of the company's plant, far in the north: a hall with a hole
//! in its roof, a cooling tower, a few houses and dead trees. It is laid into
//! a land that was made long before, so its plan only needs the ground.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::{dice, places, unit, wild, Lines, Region};
use crate::block::{self, Id, AIR};
use crate::math::{sin_cos, sqrt};
use crate::world::SEA_LEVEL;

type Cell = [i32; 3];

/// Diaries that lie in it.
pub const PAGES: usize = 4;
/// Half of the levelled ground, and how far the dead trees go.
const HALF: [i32; 2] = [29, 24];
pub const WIDE: i32 = 40;
/// Half of the hall inside of its walls, and how high they are.
const HALL: [i32; 2] = [9, 8];
const HIGH: i32 = 11;
/// Where the hall burst open, and how far.
const BURST: Cell = [6, 11, -6];
const FORCE: f32 = 8.5;
const TOWER: [i32; 2] = [19, -9];
const TALL: i32 = 21;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ruin {
    /// The ground below its core.
    pub middle: Cell,
    seed: u32,
}

/// Cells of the plan, seen from the middle.
struct Draft {
    cells: BTreeMap<Cell, Id>,
    seed: u32,
}

impl Draft {
    fn luck(&self, [x, y, z]: Cell, n: u32) -> f32 {
        unit(dice(self.seed ^ (y as u32).wrapping_mul(0x9E37), x, z, n))
    }

    fn put(&mut self, at: Cell, id: Id) {
        self.cells.insert(at, id);
    }

    /// Four walls. Doors and windows are cut out afterwards.
    fn walls(&mut self, low: [i32; 2], high: [i32; 2], tall: i32, stuff: [Id; 2]) {
        for (x, z) in (low[0]..=high[0]).flat_map(|x| (low[1]..=high[1]).map(move |z| (x, z))) {
            let edge = x == low[0] || x == high[0] || z == low[1] || z == high[1];
            self.put([x, 0, z], block::CONCRETE);
            for y in 1..=tall {
                let id = if !edge { AIR } else if self.luck([x, y, z], 71) < 0.16 { stuff[1] } else { stuff[0] };
                self.put([x, y, z], id);
            }
        }
    }

    /// A small house, with a roof that lets the rain in.
    fn house(&mut self, low: [i32; 2], high: [i32; 2], tall: i32, wall: [Id; 2], door: [i32; 2]) {
        self.walls(low, high, tall, wall);
        for (x, z) in (low[0]..=high[0]).flat_map(|x| (low[1]..=high[1]).map(move |z| (x, z))) {
            if self.luck([x, 40, z], 72) > 0.22 {
                self.put([x, tall + 1, z], block::WOOD_PLANKS);
            }
            let long = (x == low[0] || x == high[0]) && (z - low[1]) % 3 == 2 || (z == low[1] || z == high[1]) && (x - low[0]) % 3 == 2;
            let corner = (x == low[0] || x == high[0]) && (z == low[1] || z == high[1]);
            if long && !corner {
                // Most panes are broken.
                let id = if self.luck([x, 2, z], 73) < 0.3 { block::GLASS } else { AIR };
                self.put([x, 2, z], id);
            }
        }
        (1..=2).for_each(|y| self.put([door[0], y, door[1]], AIR));
    }
}

fn far(a: Cell, b: Cell) -> f32 {
    sqrt((0..3).map(|i| ((a[i] - b[i]) * (a[i] - b[i])) as f32).sum())
}

impl Ruin {
    /// Level, dry ground north of the last station.
    pub fn of(lines: &Lines) -> Option<Self> {
        let [nx, _, nz] = lines.north()?.pos;
        let seed = lines.of.seed;
        let mut best: Option<(i32, Cell)> = None;
        for i in 0..220 {
            let n = dice(seed, i, 0, 70);
            let (x, z) = (nx - 420 + (n % 840) as i32, nz - 460 - (n >> 12) as i32 % 520);
            let here = wild(seed, x, z);
            let (h, region) = (here.height, here.region);
            let around = (-2..=2).flat_map(|a| (-2..=2).map(move |b| (x + a * 15, z + b * 12)));
            let heights: Vec<i32> = around.clone().map(|(x, z)| wild(seed, x, z).height).collect();
            let rough = heights.iter().map(|v| (v - h).abs()).max().unwrap_or(0);
            let wet = heights.iter().any(|v| *v <= SEA_LEVEL + 2);
            let taken = around.clone().any(|(x, z)| places::near(lines.of, x, z).is_some_and(|s| s.reach(x, z) > 0.0));
            if wet || taken || h > 150 {
                continue;
            }
            // Snow suits it, and sand does not.
            let cost = rough * 4 + match region { Region::North => 0, Region::Desert => 40, _ => 5 };
            if best.is_none_or(|b| cost < b.0) {
                best = Some((cost, [x, h, z]));
            }
        }
        best.map(|(_, middle)| Self { middle, seed })
    }

    fn at(&self, [x, y, z]: Cell) -> Cell {
        [self.middle[0] + x, self.middle[1] + y, self.middle[2] + z]
    }

    pub fn core(&self) -> Cell {
        self.at([0, 1, 0])
    }

    /// The gate, a house to sleep in, the office, and beside the core.
    pub fn journals(&self) -> [Cell; PAGES] {
        [[12, 1, 19], [-21, 1, 12], [-4, 1, 14], [-14, 1, -3]].map(|c| self.at(c))
    }

    /// Everything that is different from the land as it was. `was` gives a
    /// cell of that land and `ground` the height of its columns.
    pub fn cells(&self, ground: &dyn Fn(i32, i32) -> i32, was: &dyn Fn(Cell) -> Id) -> Vec<(Cell, Id)> {
        let mut d = Draft { cells: BTreeMap::new(), seed: self.seed };
        self.level(&mut d, ground, was);
        tower(&mut d);
        hall(&mut d);
        houses(&mut d);
        self.trees(&mut d, ground);
        d.put([0, 1, 0], block::MELT);
        for at in self.journals() {
            let at = [0, 1, 2].map(|i| at[i] - self.middle[i]);
            d.put(at, block::JOURNAL);
            d.put([at[0], at[1] + 1, at[2]], AIR);
        }
        d.cells.into_iter().map(|(c, id)| (self.at(c), id)).filter(|(c, id)| was(*c) != *id).collect()
    }

    /// Level ground that runs out into the land around it.
    fn level(&self, d: &mut Draft, ground: &dyn Fn(i32, i32) -> i32, was: &dyn Fn(Cell) -> Id) {
        const EDGE: i32 = 6;
        let [mx, my, mz] = self.middle;
        for (x, z) in (-HALF[0] - EDGE..=HALF[0] + EDGE).flat_map(|x| (-HALF[1] - EDGE..=HALF[1] + EDGE).map(move |z| (x, z))) {
            let out = (x.abs() - HALF[0]).max(z.abs() - HALF[1]).max(0);
            let own = ground(mx + x, mz + z) - my;
            let to = own.clamp(-out, out);
            let top = was([mx + x, my + own, mz + z]);
            for y in own + 1..to {
                d.put([x, y, z], block::DIRT);
            }
            let worn = d.luck([x, 0, z], 74);
            let id = match worn {
                _ if out > 0 => top,
                w if w < 0.22 => block::GRAVEL,
                w if w < 0.38 => block::DIRT,
                _ => top,
            };
            d.put([x, to, z], id);
            // Hills and trees that stood here.
            // They would also stand in the way to the gate.
            let road = z > 0 && (x - 7).abs() <= 4;
            let bare = if out == 0 || road { 14 } else { 0 };
            for y in to + 1..=own.max(to + bare) {
                d.put([x, y, z], AIR);
            }
        }
    }

    /// Nothing green came back.
    fn trees(&self, d: &mut Draft, ground: &dyn Fn(i32, i32) -> i32) {
        for i in 0..70 {
            let n = dice(self.seed, i, 5, 75);
            let (x, z) = ((n % 73) as i32 - 36, (n >> 8) as i32 % 73 - 36);
            if x.abs() <= HALF[0] + 1 && z.abs() <= HALF[1] + 1 {
                continue;
            }
            let own = ground(self.middle[0] + x, self.middle[2] + z) - self.middle[1];
            let out = (x.abs() - HALF[0]).max(z.abs() - HALF[1]).max(0);
            let foot = if out <= 6 { own.clamp(-out, out) } else { own };
            for y in 1..=3 + (n >> 20) as i32 % 5 {
                d.put([x, foot + y, z], block::WOOD_LOG);
            }
        }
    }
}

/// The hall around the core. One corner of it lies all over the place.
fn hall(d: &mut Draft) {
    let [w, l] = HALL;
    d.walls([-w - 1, -l - 1], [w + 1, l + 1], HIGH, [block::CONCRETE, block::COBBLESTONE]);
    for (x, z) in (-w - 1..=w + 1).flat_map(|x| (-l - 1..=l + 1).map(move |z| (x, z))) {
        d.put([x, HIGH + 1, z], block::CONCRETE);
        let edge = x.abs() == w + 1 || z.abs() == l + 1;
        if edge && (x + z).rem_euclid(4) == 0 && x.abs() != z.abs() {
            (7..=9).for_each(|y| d.put([x, y, z], if d.luck([x, y, z], 73) < 0.35 { block::GLASS } else { AIR }));
        }
        // Posts carry the roof.
        if x.abs() == 6 && z.abs() == 5 {
            (1..=HIGH).for_each(|y| d.put([x, y, z], block::CONCRETE));
        }
        // The rim of the basin, with a gap to look in.
        if x.abs().max(z.abs()) == 3 && (x.abs() == 3 && z.abs() == 3 || d.luck([x, 1, z], 76) < 0.7) {
            d.put([x, 1, z], block::CONCRETE);
        }
    }
    // Pipes along the wall in the west, and into the next room.
    for z in -l..=l {
        d.put([-w, 3, z], block::PIPE);
    }
    // The burst.
    let torn: Vec<Cell> = d.cells.iter().filter(|(c, id)| c[1] > 0 && c[0].abs() <= w + 1 && c[2].abs() <= l + 1 && **id != AIR).map(|(c, _)| *c).collect();
    for c in torn {
        if far(c, BURST) + d.luck(c, 77) * 1.3 < FORCE {
            d.put(c, AIR);
        }
    }
    for (x, z) in (-w..=w + 9).flat_map(|x| (-l - 8..=l).map(move |z| (x, z))) {
        let near = far([x, 0, z], [BURST[0] + 2, 0, BURST[2] - 2]);
        let edge = x.abs() == w + 1 || z.abs() == l + 1;
        if near > 9.5 || edge || x.abs().max(z.abs()) <= 3 || d.cells.get(&[x, 1, z]).is_some_and(|id| *id != AIR) {
            continue;
        }
        let high = ((1.0 - near / 9.5) * 3.4 * d.luck([x, 1, z], 78)) as i32;
        for y in 1..=high {
            let id = [block::CONCRETE, block::COBBLESTONE, block::GRAVEL][(d.luck([x, y, z], 79) * 2.99) as usize];
            d.put([x, y, z], if y < high && id == block::GRAVEL { block::COBBLESTONE } else { id });
        }
    }
    // The gate for wagons, towards the road.
    for (x, y) in (-1..=1).flat_map(|x| (1..=4).map(move |y| (x, y))) {
        d.put([x, y, l + 1], AIR);
    }
}

/// A shell of concrete that is narrow above its middle. Its rim is broken.
fn tower(d: &mut Draft) {
    let turns = 72;
    for y in 1..=TALL {
        let bend = (y - 13) as f32 / 13.0;
        let r = 5.8 + 2.6 * bend * bend;
        for i in 0..turns {
            let (s, c) = sin_cos(i as f32 / turns as f32 * core::f32::consts::TAU);
            let at = [TOWER[0] + (c * r + 100.5) as i32 - 100, y, TOWER[1] + (s * r + 100.5) as i32 - 100];
            // It stands on legs, and lost most of its height on one side.
            let leg = y <= 2 && i % 9 > 3;
            let most = TALL as f32 - 9.5 * (c * 0.55 + s * 0.83).max(0.0) - d.luck([at[0], 0, at[2]], 80) * 2.2;
            if !leg && y as f32 <= most {
                let id = if d.luck(at, 81) < 0.1 { block::COBBLESTONE } else { block::CONCRETE };
                d.put(at, id);
            }
        }
    }
}

fn houses(d: &mut Draft) {
    // The room with the levers, wall to wall with the hall.
    d.house([-17, -6], [-HALL[0] - 1, 3], 4, [block::CONCRETE, block::COBBLESTONE], [-14, 3]);
    (1..=2).for_each(|y| d.put([-HALL[0] - 1, y, 0], AIR));
    // Here they slept, there they wrote, and somebody watched the gate.
    d.house([-25, 9], [-15, 16], 4, [block::BRICK, block::COBBLESTONE], [-15, 13]);
    d.house([-8, 12], [3, 19], 4, [block::BRICK, block::COBBLESTONE], [3, 16]);
    d.house([10, 17], [14, 21], 3, [block::WOOD_PLANKS, block::WOOD_LOG], [10, 19]);
    for (at, id) in [
        ([-16, 1, -2], block::SHELF), ([-16, 1, -3], block::SHELF), ([-13, 1, -5], block::TABLE), ([-12, 1, -5], block::TABLE), ([-13, 1, -4], block::CHAIR),
        ([-24, 1, 10], block::TABLE), ([-23, 1, 10], block::CHAIR), ([-19, 1, 15], block::SHELF), ([-18, 1, 15], block::SHELF), ([-17, 1, 10], block::CHAIR),
        ([-7, 1, 18], block::SHELF), ([-6, 1, 18], block::SHELF), ([-5, 1, 18], block::SHELF), ([-2, 1, 13], block::TABLE), ([-1, 1, 13], block::TABLE), ([-1, 1, 14], block::CHAIR),
        ([13, 1, 18], block::CHAIR), ([-22, 1, 15], super::crypt::chest(0)), ([1, 1, 18], super::crypt::chest(0)),
    ] {
        d.put(at, id);
    }
    // The road from the hall to the gate in the fence.
    for z in HALL[1] + 2..=HALF[1] {
        let x = ((z - HALL[1] - 2).min(7)).max(0);
        (x - 1..=x + 1).for_each(|x| d.put([x, 0, z], block::GRAVEL));
    }
    for (x, z) in (-HALF[0]..=HALF[0]).flat_map(|x| (-HALF[1]..=HALF[1]).map(move |z| (x, z))) {
        let rim = x.abs() == HALF[0] || z.abs() == HALF[1];
        let gate = z == HALF[1] && (5..=9).contains(&x);
        if rim && !gate && d.luck([x / 3, 1, z / 3], 82) > 0.3 {
            d.put([x, 1, z], block::FENCE);
        }
    }
}
