//! Towns that may grow into big cities. Each has a fixed area around the
//! village of a railway stop, a few in a world and far from each other. Nothing
//! of them is kept block by block: one number for every field tells how far it
//! has grown, and everything else follows from the seed.

use alloc::vec::Vec;

use super::{dice, line, wild, Column, Lines};
use crate::block::{self, Id};
use crate::world::{Chunk, SEA_LEVEL};

/// Blocks along the side of a field: a house, and half a street around it.
pub const FIELD: i32 = 32;
/// Fields along the side of an area.
pub const SIDE: i32 = 64;
const WIDE: i32 = FIELD * SIDE;
/// Cities in a world, and blocks between the edges of their areas.
pub const MOST: usize = 3;
const APART: i32 = 8192;
/// Nothing of a city comes closer to the still lake.
const QUIET: i32 = 2048;
/// Blocks from the middle of a street to the lots beside it, and its lane.
pub const WALK: i32 = 4;
const LANE: i32 = 2;
/// Blocks over which land beside a street comes up or down to it.
const SKIRT: i32 = 14;
/// Water not deeper than this gets filled up, and hills are cut this deep.
const SHOAL: i32 = 6;
const CUT: f32 = 26.0;
/// Blocks from one storey to the next.
pub const STOREY: i32 = 5;
/// How far a city can grow.
pub const LAST: u8 = 6;

/// Nothing stands on a field.
pub const EMPTY: u8 = 0;
/// Nothing ever will: water, a slope, rails or somebody's own.
pub const BARRED: u8 = 255;
const NODES: usize = (SIDE + 1) as usize;

pub struct City {
    /// The stop it belongs to.
    pub middle: [i32; 3],
    /// Its corner with the lowest numbers.
    pub corner: [i32; 2],
    seed: u32,
    /// Height of the streets where they cross.
    nodes: Vec<f32>,
    /// What has become of every field, row by row.
    pub grown: Vec<u8>,
}

/// What stands on a lot.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct House {
    /// Half of its sides.
    pub half: [i32; 2],
    pub storeys: i32,
    pub wall: Id,
    pub glass: Id,
    /// Storeys from which on it gets slimmer, and by how much.
    pub step: [i32; 2],
    /// Columns from one pillar to the next.
    pub bay: i32,
}

/// The areas of a world, the one closest to the first stop first.
pub fn find(lines: &Lines) -> Vec<City> {
    let o = lines.of;
    if o.land < line::SINCE || super::campaign(o.land) {
        return Vec::new();
    }
    let home = line::stop(o, 0, 0).pos;
    let far = |p: [i32; 3], q: [i32; 3]| (p[0] - q[0]).abs().max((p[2] - q[2]).abs());
    let mut stops: Vec<[i32; 3]> = (-2..=2).flat_map(|band| (-7..=7).map(move |k| (band, k))).filter_map(|(band, k)| line::stop(o, band, k).village).map(|v| v.pos).collect();
    stops.retain(|p| far(*p, home) >= WIDE);
    stops.sort_by_key(|p| (far(*p, home), p[0], p[2]));
    let mut all: Vec<City> = Vec::new();
    for middle in stops {
        if all.iter().any(|c| far(c.middle, middle) < WIDE + APART + FIELD) || lines.cove().is_some_and(|c| far(c.pos, middle) < WIDE / 2 + QUIET + FIELD) {
            continue;
        }
        if let Some(city) = City::new(lines, middle) {
            all.push(city);
            if all.len() == MOST {
                break;
            }
        }
    }
    all
}

impl City {
    /// `None` where too little of the land is good for it.
    fn new(lines: &Lines, middle: [i32; 3]) -> Option<Self> {
        let seed = lines.of.seed;
        let corner = [middle[0], middle[2]].map(|v| (v - WIDE / 2).div_euclid(FIELD) * FIELD);
        let natural = |i: i32, k: i32| wild(seed, corner[0] + i * FIELD, corner[1] + k * FIELD);
        // A quick look first, most of the places are no good.
        let good = |c: &Column| c.height > SEA_LEVEL - SHOAL && c.height < middle[1] + 46;
        let inner = (18..=46).step_by(4).flat_map(|i| (18..=46).step_by(4).map(move |k| (i, k)));
        if inner.filter(|&(i, k)| !good(&natural(i, k))).count() > 20 {
            return None;
        }
        let land: Vec<Column> = (0..NODES * NODES).map(|i| natural((i % NODES) as i32, (i / NODES) as i32)).collect();
        // Streets are smoother than the land, and level enough for trams.
        let mut nodes: Vec<f32> = land.iter().map(|c| c.height.clamp(SEA_LEVEL + 3, middle[1] + 22) as f32).collect();
        for _ in 0..4 {
            let old = nodes.clone();
            for (i, v) in nodes.iter_mut().enumerate() {
                let (x, z) = ((i % NODES) as i32, (i / NODES) as i32);
                let at = |x: i32, z: i32| old[z.clamp(0, SIDE) as usize * NODES + x.clamp(0, SIDE) as usize];
                let sum: f32 = (0..9).map(|j| at(x + j % 3 - 1, z + j / 3 - 1)).sum();
                *v = sum / 9.0;
            }
        }
        let mut city = Self { middle, corner, seed, nodes, grown: alloc::vec![EMPTY; (SIDE * SIDE) as usize] };
        for (i, k) in (0..SIDE).flat_map(|k| (0..SIDE).map(move |i| (i, k))) {
            let wet = (0..4).filter(|j| land[(k + j / 2) as usize * NODES + (i + j % 2) as usize].height <= SEA_LEVEL - SHOAL).count();
            let steep = (0..4).any(|j| {
                let at = (k + j / 2) as usize * NODES + (i + j % 2) as usize;
                (land[at].height as f32 - city.nodes[at]).abs() > CUT
            });
            let (x, z) = (corner[0] + i * FIELD, corner[1] + k * FIELD);
            let taken = (0..25).any(|j| {
                let (x, z) = (x + j % 5 * 8, z + j / 5 * 8);
                lines.bed(x, z).is_some() || lines.near(x, z).is_some_and(|s| s.reach(x, z) > 0.0) || lines.volcano(x, z).is_some_and(|v| v.far(x, z) < super::volcano::FOOT as f32)
            });
            if wet > 1 || steep || taken {
                city.grown[(k * SIDE + i) as usize] = BARRED;
            }
        }
        (city.room() * 10 >= (SIDE * SIDE) as usize * 5).then_some(city)
    }

    /// How far a field gets in a city of this age. An age of 1 is a hamlet of
    /// wood, at 6 there are towers in the middle. Outer fields come later.
    pub fn due(&self, i: i32, k: i32, age: f32) -> u8 {
        let middle = [0, 1].map(|n| (self.middle[n * 2] - self.corner[n]) as f32 / FIELD as f32 - 0.5);
        let (u, v) = (i as f32 - middle[0], k as f32 - middle[1]);
        let n = dice(self.seed, self.corner[0] + i, self.corner[1] + k, 142);
        // Nobody builds the same on both sides of a fence.
        let far = crate::math::sqrt(u * u + v * v) + super::unit(n) * 2.4 - 1.2;
        let left = age - far.max(0.0) / (0.6 + age * 0.45);
        if left <= 0.0 { EMPTY } else { ((left + 0.999) as u8).clamp(1, LAST) }
    }

    /// Everything as old as this. Fields never go back.
    pub fn grow(&mut self, age: f32) {
        for at in 0..(SIDE * SIDE) as usize {
            if self.grown[at] != BARRED {
                self.grown[at] = self.grown[at].max(self.due(at as i32 % SIDE, at as i32 / SIDE, age));
            }
        }
    }

    /// Fields something may stand on.
    pub fn room(&self) -> usize {
        self.grown.iter().filter(|g| **g != BARRED).count()
    }

    fn field(&self, i: i32, k: i32) -> u8 {
        if (0..SIDE).contains(&i) && (0..SIDE).contains(&k) { self.grown[(k * SIDE + i) as usize] } else { BARRED }
    }

    /// Whether anything of it can be in or beside this column.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        let inside = |v: i32, from: i32| (from - SKIRT..from + WIDE + SKIRT).contains(&v);
        inside(x, self.corner[0]) && inside(z, self.corner[1])
    }

    /// Height of the streets at a place, without steps.
    fn level(&self, x: i32, z: i32) -> f32 {
        let (u, v) = (((x - self.corner[0]) as f32 / FIELD as f32).clamp(0.0, SIDE as f32 - 0.01), ((z - self.corner[1]) as f32 / FIELD as f32).clamp(0.0, SIDE as f32 - 0.01));
        let (i, k) = (u as usize, v as usize);
        let (u, v) = (u - i as f32, v - k as f32);
        let at = |i: usize, k: usize| self.nodes[k * NODES + i];
        (at(i, k) * (1.0 - u) + at(i + 1, k) * u) * (1.0 - v) + (at(i, k + 1) * (1.0 - u) + at(i + 1, k + 1) * u) * v
    }

    /// The ground a house stands on: as high as the street in front of it.
    pub fn lot(&self, i: i32, k: i32) -> i32 {
        let (x, z) = (self.corner[0] + i * FIELD, self.corner[1] + k * FIELD);
        (self.level(x + FIELD / 2, z) + 0.5) as i32
    }

    /// The field of a column, and the place of the column on it.
    fn split(&self, x: i32, z: i32) -> ([i32; 2], [i32; 2]) {
        let (x, z) = (x - self.corner[0], z - self.corner[1]);
        ([x.div_euclid(FIELD), z.div_euclid(FIELD)], [x.rem_euclid(FIELD), z.rem_euclid(FIELD)])
    }

    /// Height of the ground the city needs here. `None` where the land is free.
    fn wants(&self, x: i32, z: i32) -> Option<i32> {
        let ([i, k], [a, b]) = self.split(x, z);
        let built = |i, k| !matches!(self.field(i, k), EMPTY | BARRED);
        // The street belongs to the fields on both of its sides.
        let lot = |v: i32| (WALK..FIELD - WALK).contains(&v);
        if built(i, k) {
            return Some(if lot(a) && lot(b) { self.lot(i, k) } else { (self.level(x, z) + 0.5) as i32 });
        }
        let beside = |v: i32| if v < WALK { -1 } else if v >= FIELD - WALK { 1 } else { 0 };
        let (p, q) = (beside(a), beside(b));
        let street = p != 0 && built(i + p, k) || q != 0 && built(i, k + q) || p != 0 && q != 0 && built(i + p, k + q);
        street.then(|| (self.level(x, z) + 0.5) as i32)
    }

    /// Level the ground below streets and houses, and lead the land to them.
    pub(super) fn shape(&self, x: i32, z: i32, c: &mut Column) {
        if !self.holds(x, z) {
            return;
        }
        if let Some(y) = self.wants(x, z) {
            (c.height, c.trees) = (y, 0.0);
            return;
        }
        // The closest street, straight or across a corner.
        for far in (2..=SKIRT).step_by(2) {
            let around = [(far, 0), (-far, 0), (0, far), (0, -far), (far, far), (-far, far), (far, -far), (-far, -far)];
            if let Some(y) = around.into_iter().find_map(|(dx, dz)| self.wants(x + dx, z + dz)) {
                let t = far as f32 / (SKIRT + 2) as f32;
                c.height = (y as f32 + (c.height - y) as f32 * t * t * (3.0 - 2.0 * t) + 0.5) as i32;
                c.trees = if far < 6 { 0.0 } else { c.trees };
                return;
            }
        }
    }

    /// What stands on a field. Towers grow in the middle, houses around them.
    pub fn house(&self, i: i32, k: i32) -> Option<House> {
        let grown = self.field(i, k);
        if matches!(grown, EMPTY | BARRED) {
            return None;
        }
        let n = dice(self.seed, self.corner[0] + i, self.corner[1] + k, 140);
        let pick = |shift: u32, most: u32| (n >> shift) % most;
        // Some fields stay green once there are real streets.
        if grown >= 3 && pick(0, 11) == 0 {
            return None;
        }
        let side = |low: i32, more: u32, shift: u32| low + pick(shift, more) as i32;
        let (half, storeys, step) = match grown {
            1 => ([side(4, 2, 4), side(4, 2, 8)], 1, [99, 0]),
            2 => ([side(5, 4, 4), side(5, 3, 8)], side(1, 2, 12), [99, 0]),
            3 => ([side(8, 4, 4), side(7, 4, 8)], side(2, 2, 12), [99, 0]),
            4 => ([side(9, 3, 4), side(9, 3, 8)], side(4, 3, 12), [99, 0]),
            5 => ([side(9, 3, 4), side(9, 3, 8)], side(8, 7, 12), [6 + pick(16, 3) as i32, pick(20, 2) as i32]),
            _ => {
                let storeys = side(16, 15, 12);
                ([side(9, 3, 4), side(9, 3, 8)], storeys, [storeys * (5 + pick(16, 3) as i32) / 10, 2 + pick(20, 2) as i32])
            }
        };
        let (wall, glass) = match grown {
            1 => (block::WOOD_PLANKS, block::GLASS),
            2 | 3 => ([block::BRICK, block::BRICK, block::SANDSTONE, block::CLAY][pick(22, 4) as usize], block::GLASS),
            4 => ([block::BRICK, block::SANDSTONE, block::CONCRETE, block::BRICK][pick(22, 4) as usize], block::GLASS),
            _ => ([block::CONCRETE, block::CONCRETE, block::SANDSTONE, block::BRICK, block::CONCRETE][pick(22, 5) as usize], block::GLASS),
        };
        Some(House { half, storeys, wall, glass, step, bay: 3 + pick(26, 3) as i32 })
    }

    /// Put the part of the city in a chunk on its land.
    pub(super) fn build(&self, x0: i32, z0: i32, chunk: &mut Chunk) {
        if !self.holds(x0, z0) && !self.holds(x0 + 15, z0 + 15) {
            return;
        }
        // The borders of fields are borders of chunks.
        let ([i, k], _) = self.split(x0, z0);
        let (house, lot) = (self.house(i, k), self.lot(i, k));
        for (lx, lz) in (0..256).map(|n| (n % 16, n / 16)) {
            let (x, z) = (x0 + lx, z0 + lz);
            let Some(y) = self.wants(x, z) else { continue };
            let (_, [a, b]) = self.split(x, z);
            let (lx, lz) = (lx as usize, lz as usize);
            let edge = [a, b].map(|v| v.min(FIELD - 1 - v));
            if edge[0] >= WALK && edge[1] >= WALK {
                let Some(house) = house else { continue };
                let (u, v) = (a - FIELD / 2, b - FIELD / 2);
                if house.covers(u, v) {
                    (1..8).for_each(|d| chunk.set(lx, (lot - d) as usize, lz, block::COBBLESTONE));
                    (0..=house.top() + 4).for_each(|up| {
                        if let Some(id) = house.cell([u, up, v], self.seed ^ (i * 64 + k) as u32).filter(|_| lot + up < 250) {
                            chunk.set(lx, (lot + up) as usize, lz, id);
                        }
                    });
                    chunk.wall(lx, lz);
                }
                continue;
            }
            // The street is as good as the better of its two sides.
            let beside = |v: i32| if v < WALK { -1 } else if v >= FIELD - WALK { 1 } else { 0 };
            let sides = [(0, 0), (beside(a), 0), (0, beside(b)), (beside(a), beside(b))].map(|(p, q)| self.field(i + p, k + q));
            let grown = sides.into_iter().filter(|g| *g != BARRED).max().unwrap_or(1);
            let lane = edge[0] < LANE || edge[1] < LANE;
            let id = match (grown, lane) {
                (0 | 1, true) => block::GRAVEL,
                (0 | 1, false) => continue,
                (2, true) => block::COBBLESTONE,
                (2, false) => block::GRAVEL,
                (_, true) => block::BASALT,
                _ => block::CONCRETE,
            };
            chunk.set(lx, y as usize, lz, id);
            chunk.set(lx, y as usize - 1, lz, block::COBBLESTONE);
            // Lamps along the walks, where no street comes in.
            let post = |near: i32, along: i32| near == LANE && (along == 10 || along == 21);
            if grown >= 3 && (post(edge[0], b) || post(edge[1], a)) {
                (1..=3).for_each(|up| chunk.set(lx, y as usize + up, lz, block::FENCE));
                chunk.set(lx, y as usize + 4, lz, block::LAMP_ON);
            }
            chunk.wall(lx, lz);
        }
    }
}

impl House {
    fn covers(&self, u: i32, v: i32) -> bool {
        u.abs() <= self.half[0] && v.abs() <= self.half[1]
    }

    /// Blocks from the ground to the roof.
    pub fn top(&self) -> i32 {
        self.storeys * STOREY
    }

    /// A block of it, from the middle of its ground. `None` leaves the place as
    /// it is.
    pub fn cell(&self, [u, up, v]: [i32; 3], seed: u32) -> Option<Id> {
        let storey = up / STOREY;
        let slim = |storey: i32| if storey >= self.step[0] { self.step[1] } else { 0 };
        let [w, d] = self.half.map(|h| h - slim(storey));
        let out = (w - u.abs()).min(d - v.abs());
        let floor = up % STOREY == 0;
        // A roof lies over the wider part below as well.
        let below = self.half.map(|h| h - slim((storey - 1).max(0)));
        let roof = floor && u.abs() <= below[0] && v.abs() <= below[1];
        if up > self.top() {
            // A low wall around the roof, and a house for the lift.
            let hut = self.storeys >= 5 && u.abs() <= 2 && v.abs() <= 2;
            return (out == 0 && up == self.top() + 1 || hut).then_some(self.wall);
        }
        if roof {
            return Some(if self.wall == block::WOOD_PLANKS || self.storeys < 4 && up > 0 && up < self.top() { block::WOOD_PLANKS } else { self.wall });
        }
        if out < 0 {
            return None;
        }
        if out > 0 {
            // Somebody is still awake behind some of the windows.
            let lit = up % STOREY == STOREY - 1 && u.rem_euclid(6) == 3 && v.rem_euclid(6) == 3;
            let awake = dice(seed, storey * 64 + u, v, 141) % 100 < 45;
            return Some(if lit && awake { block::LAMP_ON } else { block::AIR });
        }
        // Windows stand in columns, between pillars that go up to the roof.
        let along = if w - u.abs() == 0 { v } else { u };
        let end = if w - u.abs() == 0 { d } else { w };
        let door = up < 4 && v == -d && u.abs() <= 1;
        let pillar = along.abs() == end || (along + 60).rem_euclid(self.bay + 1) == 0;
        Some(match () {
            _ if door && up <= 2 => block::AIR,
            _ if pillar => self.wall,
            // Shops have glass down to the ground, other rooms a low wall.
            _ if up % STOREY == 1 && !(storey == 0 && self.storeys >= 3) && self.storeys < 8 => self.wall,
            _ => self.glass,
        })
    }
}
