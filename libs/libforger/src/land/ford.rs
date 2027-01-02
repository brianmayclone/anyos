//! A small town at the ford of a river, one in every world. Its place, its
//! streets and its square stay the same, while every house on it is put up
//! anew from one age to the next: from planks and dust to gardens in the air.

use alloc::vec::Vec;

use super::city::Rows;
use super::clearing::Taken;
use super::{dice, line, smooth, unit, wild, Column, Lines, Region};
use crate::block::{self, Id};
use crate::world::{Chunk, SEA_LEVEL};

#[path = "ford/houses.rs"]
mod houses;

/// The number it has in the rows of cities.
pub const NUMBER: i32 = 100;
/// The last of its ages, from 1.
pub const LAST: u8 = 5;
/// Blocks from the first station, and how much further to look if need be.
const NEAR: i32 = 1100;
const WIDER: i32 = 800;
const RINGS: i32 = 6;
/// Places of it that may be water, and how hilly it may be.
const KINDS: [(usize, i32); 2] = [(3, 9), (8, 20)];
/// Rows that tell where it is.
const PLACE: i32 = 1000;
/// Nothing of it comes closer to the still lake, and to cities.
const QUIET: i32 = 900;
const APART: i32 = 200;
/// Level ground along the river and away from it, and the slope around it.
const ALONG: i32 = 132;
const BANK: i32 = 23;
const DEEP: i32 = 158;
const SLOPE: i32 = 30;
/// Everything that changes with its age.
const TOWN: i32 = DEEP + SLOPE;
/// Its river leaves the town this far from the ford, and then goes to the
/// next water, which is not further away than that.
const LEAVES: i32 = 170;
const WATER: i32 = 430;
/// The sides of the valley it has cut, and everything different from the land.
const VALLEY: f32 = 46.0;
const REACH: i32 = WATER + VALLEY as i32;
/// Middle of the streets on both sides of the square.
pub const SIDE: i32 = 56;
/// The road on the other side goes on as far as this.
const ROAD: i32 = 76;
/// The streets stand this high.
const LEVEL: i32 = SEA_LEVEL + 3;

/// What a house is for. It keeps its place, whatever it looks like.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Hall,
    Belfry,
    Inn,
    Smith,
    Store,
    Show,
    Home,
    Station,
}

impl Role {
    /// Width of the front, and depth.
    pub fn size(self) -> [i32; 2] {
        match self {
            Role::Hall => [39, 25],
            Role::Belfry => [9, 9],
            Role::Inn => [17, 15],
            Role::Smith => [15, 13],
            Role::Store | Role::Home => [13, 13],
            Role::Show => [21, 19],
            Role::Station => [27, 13],
        }
    }
}

/// Where a house stands, along the river and away from it.
#[derive(Clone, Copy, Debug)]
pub struct Plot {
    pub role: Role,
    /// Its middle.
    pub at: [i32; 2],
    /// Quarters to the right from looking at the river.
    turn: u8,
    /// The age it is first built in.
    since: u8,
}

const fn plot(role: Role, u: i32, v: i32, turn: u8, since: u8) -> Plot {
    Plot { role, at: [u, v], turn, since }
}

/// The square opens from the ford to the hall, with shops wall to wall on both
/// sides and houses along the streets around them.
pub const PLOTS: [Plot; 42] = [
    plot(Role::Hall, 0, 111, 0, 1),
    plot(Role::Belfry, -20, 84, 0, 1),
    plot(Role::Inn, -24, 40, 1, 1),
    plot(Role::Smith, -29, 57, 1, 1),
    plot(Role::Show, -41, 76, 1, 1),
    plot(Role::Home, -43, 94, 1, 1),
    plot(Role::Store, 22, 38, 3, 1),
    plot(Role::Store, 27, 52, 3, 1),
    plot(Role::Store, 33, 66, 3, 1),
    plot(Role::Store, 38, 80, 3, 2),
    plot(Role::Home, 43, 94, 3, 1),
    plot(Role::Station, 0, 140, 2, 2),
    plot(Role::Home, 27, 118, 2, 1),
    plot(Role::Home, -27, 118, 2, 1),
    plot(Role::Home, 41, 118, 2, 2),
    plot(Role::Home, -41, 118, 2, 2),
    plot(Role::Home, 21, 140, 0, 1),
    plot(Role::Home, -21, 140, 0, 1),
    plot(Role::Home, 35, 140, 0, 1),
    plot(Role::Home, -35, 140, 0, 1),
    plot(Role::Home, 49, 140, 0, 2),
    plot(Role::Home, -49, 140, 0, 2),
    plot(Role::Home, 66, 140, 0, 3),
    plot(Role::Home, -66, 140, 0, 3),
    plot(Role::Home, 80, 140, 0, 3),
    plot(Role::Home, -80, 140, 0, 3),
    plot(Role::Store, 68, 38, 0, 1),
    plot(Role::Store, -68, 38, 0, 2),
    plot(Role::Home, 82, 38, 0, 2),
    plot(Role::Home, -82, 38, 0, 1),
    plot(Role::Home, 68, 53, 3, 1),
    plot(Role::Home, -68, 53, 1, 1),
    plot(Role::Home, 68, 67, 3, 2),
    plot(Role::Home, -68, 67, 1, 2),
    plot(Role::Home, 68, 81, 3, 1),
    plot(Role::Home, -68, 81, 1, 1),
    plot(Role::Home, 68, 95, 3, 2),
    plot(Role::Home, -68, 95, 1, 2),
    plot(Role::Home, 68, 109, 3, 3),
    plot(Role::Home, -68, 109, 1, 3),
    plot(Role::Inn, 98, 39, 0, 3),
    plot(Role::Home, -96, 38, 0, 3),
];

#[derive(Clone, Debug)]
pub struct Ford {
    /// The middle of the ford, as high as the streets.
    pub pos: [i32; 3],
    /// Quarters to the right from a town south of its river.
    turn: u8,
    seed: u32,
    /// Where its river meets other water on both sides.
    ends: [[i32; 2]; 2],
    /// Height of the land where the road over the river ends.
    beyond: i32,
    /// How old every house is, 0 before it is built.
    pub eras: [u8; PLOTS.len()],
    /// The age of the streets.
    pub age: f32,
}

/// A turn to the right by quarters, seen from above.
fn turned([u, v]: [i32; 2], quarters: u8) -> [i32; 2] {
    match quarters & 3 {
        0 => [u, v],
        1 => [-v, u],
        2 => [-u, -v],
        _ => [v, -u],
    }
}

/// The place for it in a world. Cities must be known already. An older world
/// has things in the way, see `taken`, and keeps the place it once got.
pub fn find(lines: &Lines, taken: Option<&Taken>, place: Option<[i32; 2]>) -> Option<Ford> {
    let o = lines.of;
    if o.land < line::SINCE || super::campaign(o.land) {
        return None;
    }
    let home = line::stop(o, 0, 0).pos;
    let town = |x, z, turn| Ford { pos: [x, LEVEL, z], turn, seed: o.seed, ends: [[0; 2]; 2], beyond: LEVEL, eras: [0; PLOTS.len()], age: 0.0 };
    if let Some([x, z]) = place {
        return KINDS.into_iter().find_map(|(wet, rough)| (0..4).find_map(|turn| town(x, z, turn).fits(lines, wet, rough)));
    }
    let spin = unit(dice(o.seed, 0, 0, 150)) * core::f32::consts::TAU;
    // Level land first, then whatever a ring has.
    (0..RINGS).flat_map(|ring| KINDS.map(|kind| (ring, kind))).find_map(|(ring, (wet, rough))| {
        let (from, step) = (NEAR + ring * WIDER, 20.0);
        (0..WIDER / 20).find_map(|r| {
            let far = (from + r * 20) as f32;
            let around = (core::f32::consts::TAU * far / step) as i32;
            (0..around).find_map(|n| {
                let (s, c) = crate::math::sin_cos((spin + n as f32 * step / far) % core::f32::consts::TAU);
                let (x, z) = (home[0] + (s * far) as i32, home[2] + (c * far) as i32);
                (0..4).find_map(|turn| town(x, z, turn).fits(lines, wet, rough)).filter(|_| taken.is_none_or(|t| t.free(x, z, REACH, false)))
            })
        })
    })
}

impl Ford {
    /// The town with its river, if nobody else is near. `wet` places of it
    /// may be water, and hills `rough` higher than its streets.
    fn fits(mut self, lines: &Lines, wet: usize, rough: i32) -> Option<Self> {
        let land = |p: [i32; 2]| {
            let [x, z] = self.world(p);
            wild(self.seed, x, z).height
        };
        // In the green at first, sand and snow only where nothing else is left.
        let good = |p: [i32; 2]| {
            let [x, z] = self.world(p);
            let c = wild(self.seed, x, z);
            (SEA_LEVEL + 1..=LEVEL + rough).contains(&c.height) && (wet > 3 || matches!(c.region, Region::Meadow | Region::Forest))
        };
        // A quick look first, most of the places are no good.
        if ![[0, 60], [0, 110], [-90, 90], [90, 90]].into_iter().all(good) {
            return None;
        }
        let heights: Vec<i32> = (-3..=3).flat_map(|i| (-1..5).map(move |k| [i * 42, 26 + k * 32])).map(land).collect();
        if heights.iter().filter(|h| **h <= SEA_LEVEL).count() > wet || heights.iter().filter(|h| **h > LEVEL + rough).count() > 2 {
            return None;
        }
        // The next water on both sides, as straight on as there is.
        let next = |side: i32| {
            let all = (LEAVES / 10 + 2..=WATER / 10).flat_map(|i| (-20..=20).map(move |k| [side * i * 10, k * 10]));
            all.filter(|p| p[1].abs() <= p[0].abs() - LEAVES + 30 && land(*p) <= SEA_LEVEL - 3).min_by_key(|p| p[0].abs() + p[1].abs())
        };
        let (ends, beyond) = ([next(-1)?, next(1)?], land([0, -ROAD]));
        (self.ends, self.beyond) = (ends, beyond);
        let far = |p: [i32; 3]| (p[0] - self.pos[0]).abs().max((p[2] - self.pos[2]).abs());
        if lines.cove().is_some_and(|c| far(c.pos) < QUIET) || lines.cities.iter().any(|c| far(c.middle) < super::city::FIELD * super::city::SIDE / 2 + REACH + APART) {
            return None;
        }
        let mut all = (-7..=7).flat_map(|i| (-3..=8).map(move |k| [i * 24, k * 24]));
        let free = |p: [i32; 2]| {
            let [x, z] = self.world(p);
            lines.bed(x, z).is_none() && lines.near(x, z).is_none_or(|s| s.reach(x, z) <= 0.0) && lines.volcano(x, z).is_none()
        };
        let mut river = self.ends.iter().flat_map(|e| (0..=12).map(move |i| [e[0] * (i + 6) / 18, e[1] * i / 12])).flat_map(|[u, v]| (-2..=2).map(move |k| [u, v + k * 20]));
        (all.all(free) && river.all(free)).then_some(self)
    }

    /// The column of the world for a place in the town.
    pub fn world(&self, at: [i32; 2]) -> [i32; 2] {
        let [x, z] = turned(at, self.turn);
        [self.pos[0] + x, self.pos[2] + z]
    }

    /// And back.
    fn local(&self, x: i32, z: i32) -> [i32; 2] {
        turned([x - self.pos[0], z - self.pos[2]], (4 - self.turn) & 3)
    }

    /// Whether anything of it can be in or beside this column.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        (x - self.pos[0]).abs() <= REACH && (z - self.pos[2]).abs() <= REACH
    }

    /// The same for what changes with its age.
    pub fn lives(&self, x: i32, z: i32) -> bool {
        (x - self.pos[0]).abs() <= TOWN && (z - self.pos[2]).abs() <= TOWN
    }

    /// How far a house is in a town of this age. Neighbours do not build in
    /// the same year, the hall comes last.
    pub fn due(&self, n: usize, age: f32) -> u8 {
        let late = if n < 2 { 0.6 } else { unit(dice(self.seed, n as i32, 0, 151)) * 0.55 };
        let era = ((age - late).max(1.0) as u8).min(LAST);
        if age <= 0.0 || era < PLOTS[n].since { 0 } else { era }
    }

    /// Everything as old as this.
    pub fn grow(&mut self, age: f32) {
        for n in 0..PLOTS.len() {
            self.eras[n] = self.eras[n].max(self.due(n, age));
        }
        self.age = self.age.max(age);
    }

    /// The age of its streets, from 1. They come when half of it has passed.
    pub fn era(&self) -> u8 {
        ((self.age - 0.3).max(1.0) as u8).min(LAST)
    }

    /// The square around a house in the world, its lowest corner and sides.
    pub fn ground(&self, n: usize) -> ([i32; 2], [i32; 2]) {
        let p = PLOTS[n];
        let half = turned(p.role.size().map(|s| s / 2), p.turn + self.turn).map(i32::abs);
        let [x, z] = self.world(p.at);
        ([x - half[0] - 1, z - half[1] - 1], half.map(|h| h * 2 + 3))
    }

    /// The ground beside the well.
    pub fn well(&self) -> [i32; 3] {
        let [x, z] = self.world([0, 61]);
        [x, LEVEL, z]
    }

    /// Where the people of a house stand before its door, and inside.
    pub fn doorway(&self, n: usize) -> Option<[[i32; 3]; 2]> {
        let p = PLOTS[n];
        if self.eras[n] == 0 || matches!(p.role, Role::Hall | Role::Belfry | Role::Station) {
            return None;
        }
        let front = p.role.size()[1] / 2;
        Some([-front - 2, 3 - front].map(|v| {
            let [a, b] = turned([0, v], p.turn);
            let [x, z] = self.world([p.at[0] + a, p.at[1] + b]);
            [x, LEVEL + 1, z]
        }))
    }

    pub fn rows(&self) -> Rows {
        let place = [0, 1].map(|n| [NUMBER, self.pos[n * 2], PLACE + n as i32]);
        let mut all = alloc::vec![[!NUMBER, (self.age * 1000.0) as i32, 0], place[0], place[1]];
        all.extend(self.eras.iter().enumerate().filter(|(_, e)| **e > 0).map(|(n, e)| [NUMBER, n as i32, *e as i32]));
        all
    }

    /// Where the town of these rows is.
    pub fn place(rows: &Rows) -> Option<[i32; 2]> {
        let find = |n: i32| rows.iter().find(|r| r[0] == NUMBER && r[2] == PLACE + n).map(|r| r[1]);
        Some([find(0)?, find(1)?])
    }

    /// Take over a row. Gives the house that is different now.
    pub fn take(&mut self, [n, what, era]: [i32; 3]) -> Option<usize> {
        if n < 0 {
            self.age = self.age.max((what as f32 / 1000.0).clamp(0.0, 20.0));
            return None;
        }
        let era = u8::try_from(era).ok().filter(|e| (1..=LAST).contains(e))?;
        let old = self.eras.get_mut(usize::try_from(what).ok()?).filter(|old| **old < era)?;
        *old = era;
        Some(what as usize)
    }

    /// A number for what it looks like, if it can be seen in a square.
    pub fn mark(&self, [x, z]: [i32; 2], side: i32) -> u32 {
        let near = |v: i32, at: i32| v <= at + REACH && v + side >= at - REACH;
        if !near(x, self.pos[0]) || !near(z, self.pos[2]) {
            return 0;
        }
        self.eras.iter().fold(self.era() as u32, |sum, e| (sum ^ *e as u32).wrapping_mul(0x9E37_79B1).rotate_left(5))
    }

    /// The house in a column, and the place of the column in it.
    fn house(&self, at: [i32; 2]) -> Option<(usize, [i32; 2])> {
        PLOTS.iter().enumerate().filter(|(n, _)| self.eras[*n] > 0).find_map(|(n, p)| {
            let size = p.role.size();
            let [a, b] = turned([at[0] - p.at[0], at[1] - p.at[1]], (4 - p.turn) & 3);
            let inside = [a + size[0] / 2, b + size[1] / 2];
            (0..2).all(|i| (0..size[i]).contains(&inside[i])).then_some((n, inside))
        })
    }

    /// Blocks from the middle of its river.
    fn stream(&self, [u, v]: [i32; 2]) -> f32 {
        let (u, v) = (u as f32, v as f32);
        if u.abs() <= LEAVES as f32 {
            let calm = 1.0 - smooth(120.0, LEAVES as f32, u.abs());
            return (v - crate::math::sin_cos(u / 31.0).0 * 4.0 * calm).abs();
        }
        let side = if u < 0.0 { -1.0 } else { 1.0 };
        let end = self.ends[(u > 0.0) as usize];
        let (a, b) = (u - side * LEAVES as f32, v);
        let (ea, eb) = (end[0] as f32 - side * LEAVES as f32, end[1] as f32);
        let t = ((a * ea + b * eb) / (ea * ea + eb * eb)).clamp(0.0, 1.0);
        let bend = crate::math::sin_cos(t * core::f32::consts::TAU).0 * 9.0;
        let (da, db) = (a - ea * t, b - eb * t - bend);
        crate::math::sqrt(da * da + db * db)
    }

    /// How much of the land here belongs to the town, 0 to 1.
    fn share([u, v]: [i32; 2]) -> f32 {
        let out = (u.abs() - ALONG).max(v - DEEP).max(0) as f32;
        smooth(0.0, 1.0, 1.0 - out / SLOPE as f32)
    }

    /// Level the land on its side of the river, and make the ford.
    pub(super) fn shape(&self, x: i32, z: i32, c: &mut Column) {
        if self.age == 0.0 || !self.holds(x, z) {
            return;
        }
        let at = self.local(x, z);
        let [u, v] = at;
        let (share, river) = (Self::share(at), self.stream(at));
        let mut height = c.height as f32;
        if v > -BANK && share > 0.0 {
            height += (LEVEL as f32 - height) * share * smooth(-BANK as f32, 0.0, v as f32);
        }
        if river < VALLEY {
            let bed = SEA_LEVEL as f32 - 5.0 + smooth(2.0, 20.0, river) * 8.0;
            let low = if river < 20.0 { bed } else { LEVEL as f32 + (height - LEVEL as f32).max(0.0) * smooth(20.0, VALLEY, river) };
            // It never fills up what is deeper.
            height = height.min(low);
            c.trees *= smooth(20.0, 30.0, river);
        }
        // The way down to the water, through it and up again.
        if (-BANK..BANK).contains(&v) && (-11..=4).contains(&u) {
            height = SEA_LEVEL as f32 - 1.0 + smooth(9.0, BANK as f32, v.abs() as f32) * 4.0;
            c.trees = 0.0;
        } else if (-ROAD..-BANK).contains(&v) {
            // Gently up to the land beyond, with slopes on both sides.
            let part = smooth(5.0, 30.0, (u.abs() as f32).max(0.0));
            let way = LEVEL as f32 + (self.beyond - LEVEL) as f32 * (-v - BANK) as f32 / (ROAD - BANK) as f32;
            height = way + (height - way) * part;
            c.trees *= part;
        }
        if v > -BANK && share > 0.0 {
            c.trees *= 1.0 - share;
        }
        c.height = (height + 0.5) as i32;
    }

    /// Put the part of the town in a chunk on its land.
    pub(super) fn build(&self, x0: i32, z0: i32, land: &dyn Fn(i32, i32) -> i32, chunk: &mut Chunk) {
        if self.age == 0.0 || !self.lives(x0, z0) && !self.lives(x0 + 15, z0 + 15) {
            return;
        }
        for (x, z) in (0..256).map(|n| (x0 + n % 16, z0 + n / 16)) {
            let at = self.local(x, z);
            let cell = [(x - x0) as usize, (z - z0) as usize];
            if let Some((n, [u, v])) = self.house(at) {
                self.raise(n, [u, v], chunk, cell);
            } else {
                self.pave(at, land(x, z), chunk, cell);
            }
        }
    }

    fn raise(&self, n: usize, [u, v]: [i32; 2], chunk: &mut Chunk, [lx, lz]: [usize; 2]) {
        let p = PLOTS[n];
        (1..5).for_each(|d| chunk.set(lx, (LEVEL - d) as usize, lz, block::COBBLESTONE));
        (1..4).for_each(|up| chunk.set(lx, (LEVEL + up) as usize, lz, block::AIR));
        let quarters = (p.turn + self.turn) & 3;
        for up in 0..250 - LEVEL {
            if let Some(id) = houses::cell(p.role, self.eras[n], [u, up, v], dice(self.seed, n as i32, 0, 152)) {
                chunk.set(lx, (LEVEL + up) as usize, lz, block::turned(id, quarters));
            }
        }
        chunk.wall(lx, lz);
    }

    /// Streets, the square and what stands on it.
    fn pave(&self, [u, v]: [i32; 2], height: i32, chunk: &mut Chunk, [lx, lz]: [usize; 2]) {
        let era = self.era();
        let mut put = |up: i32, id: Id| chunk.set(lx, (height + up) as usize, lz, id);
        // Over the river: through the water first, later on a bridge.
        if (-BANK..BANK).contains(&v) && (-11..=4).contains(&u) {
            put(0, block::GRAVEL);
            if era >= 2 && (-3..=3).contains(&u) {
                let deck = [block::WOOD_PLANKS, block::COBBLESTONE, block::CONCRETE, block::CONCRETE, block::LIMESTONE][era as usize - 1];
                let (top, rim) = (LEVEL - height, u.abs() == 3);
                put(top, deck);
                (1..=3).for_each(|up| put(top + up, block::AIR));
                if rim {
                    put(top + 1, block::FENCE);
                    if v.rem_euclid(8) == 4 {
                        (1..top).for_each(|up| put(up, block::COBBLESTONE));
                        put(top + 2, block::LANTERN);
                    }
                }
                chunk.span(lx, lz);
            }
            return;
        }
        let (road, walk, square) = match era {
            // Nothing but dust.
            1 => (block::DIRT, block::GRAVEL, block::DIRT),
            2 => (block::COBBLESTONE, block::GRAVEL, block::COBBLESTONE),
            3 => (block::BASALT, block::CONCRETE, block::COBBLESTONE),
            4 => (block::BASALT, block::LIMESTONE, block::LIMESTONE),
            // Nothing rolls any more, so the streets have become meadows.
            _ => (block::GRASS, block::LIMESTONE, block::CONCRETE),
        };
        // Stripes lead over the paved square to the hall, and rings around the well.
        let round = u * u + (v - 66) * (v - 66);
        let stripe = u.rem_euclid(9) == 4 || (v - 66).rem_euclid(9) == 0 || (30..=42).contains(&round) || (90..=110).contains(&round);
        let square = match era {
            1 => square,
            2 if stripe => block::BRICK,
            3 if stripe => block::BRICK,
            4 if stripe => block::COBBLESTONE,
            LAST if stripe => block::GREEN_GLASS,
            _ => square,
        };
        let wide = |far: i32| match far {
            0..=2 => Some(road),
            3..=4 => Some(walk),
            _ => None,
        };
        let inside = v >= BANK && u.abs() <= ALONG;
        let along = [27, 129].into_iter().filter(|_| inside).filter_map(|at| wide((v - at).abs())).min_by_key(|id| *id != road);
        let across = if (27..=129).contains(&v) { wide((u.abs() - SIDE).abs()) } else { None };
        let way = if v < 0 && v > -ROAD || (BANK..27).contains(&v) { wide(u.abs()) } else { None };
        let edge = 9 + (v - 31) * 2 / 5;
        let open = (32..=98).contains(&v) && u.abs() <= edge + 8 && !(v > 88 && u.abs() > edge + 1);
        let ground = along.or(across).or(way).or(open.then_some(square));
        let Some(ground) = ground else { return self.garden([u, v], height, chunk, [lx, lz]) };
        put(0, ground);
        (1..=2).for_each(|up| put(up, block::AIR));
        (1..3).for_each(|d| put(-d, block::COBBLESTONE));
        if !open {
            // Lamps along the streets, where nobody has to go around them.
            let post = (v - 129).abs() == 4 && (u + 9 * 20).rem_euclid(20) == 10 || v == 23 && (u + 9 * 20).rem_euclid(20) == 10;
            if post && inside && era >= 2 {
                (1..=3).for_each(|up| put(up, block::FENCE));
                put(4, if era == 2 { block::LANTERN } else { block::LAMP_ON });
                chunk.span(lx, lz);
            }
            return;
        }
        // A footway before the shops, of planks at first.
        if u.abs() > edge && v < 88 {
            put(0, [block::WOOD_PLANKS, block::BRICK, block::CONCRETE, block::LIMESTONE, block::CONCRETE][era as usize - 1]);
            return;
        }
        if era == 1 {
            // Water for the horses, and a wagon that has come a long way.
            if (-13..=-9).contains(&u) && v == 44 {
                put(if u.abs() == 11 { 0 } else { 1 }, if u.abs() == 11 { block::WATER } else { block::WOOD_LOG });
                return;
            }
            if (8..=12).contains(&u) && (60..=62).contains(&v) {
                let (end, mid) = (u == 8 || u == 12, v == 61);
                put(1, if end || !mid { block::WOOD_PLANKS } else { block::HAY });
                if !mid && !end {
                    (2..=2).for_each(|up| put(up, block::WOOL));
                } else if mid && !end {
                    put(3, block::WOOL);
                }
                chunk.wall(lx, lz);
                return;
            }
        }
        // The well in the middle never moves.
        let far = u.abs().max((v - 66).abs());
        match far {
            0 => (1..=3).for_each(|up| put(up, block::LIMESTONE)),
            1..=2 => put(0, block::WATER),
            3 => put(1, block::LIMESTONE),
            _ => {}
        }
        if far <= 3 {
            put(-1, block::LIMESTONE);
            chunk.wall(lx, lz);
            return;
        }
        // Beds of flowers around the well, once there is time for them.
        if era >= 2 && (5..=7).contains(&far) && u.abs() >= 3 && (v - 66).abs() >= 3 {
            put(0, block::GRASS);
            let kind = (u * 3 + v * 5).rem_euclid(7) as Id;
            put(1, if far == 6 || era == LAST { block::FLOWERS + kind } else { block::FERN });
            return;
        }
        // Stalls of the market, with cloth over them.
        for [a, b] in [[14, 71], [-20, 70], [17, 88]] {
            let (du, dv) = (u - a, v - b);
            if (0..5).contains(&du) && (0..3).contains(&dv) {
                let corner = (du == 0 || du == 4) && dv != 1;
                if corner {
                    (1..=3).for_each(|up| put(up, block::FENCE));
                } else if dv == 0 {
                    put(1, if du == 2 { block::HAY } else { block::WOOD_PLANKS });
                }
                put(4, if du % 2 == 0 { block::WOOL } else { block::WOOLS + [0, 4, 3][(a + b).rem_euclid(3) as usize] });
                chunk.wall(lx, lz);
                return;
            }
        }
        // Old trees, higher in every age, and rows of younger ones.
        for (n, [a, b]) in [[10, 53], [-12, 75], [11, 80], [-11, 40], [11, 40], [-16, 53], [-17, 63], [26, 79], [30, 91], [-30, 92]].into_iter().enumerate() {
            if n > 2 && era < 2 {
                break;
            }
            let tall = if n > 2 { 2 + era as i32 / 2 } else { 3 + era as i32 };
            let (du, dv) = ((u - a).abs(), (v - b).abs());
            if du + dv == 0 {
                put(0, block::GRASS);
                (1..=tall).for_each(|up| put(up, block::WOOD_LOG));
            }
            for up in tall - 1..=tall + 2 {
                let wide = [2, 3, 2, 1][(up - tall + 1) as usize];
                if du * du + dv * dv <= wide * wide + 1 && (du + dv > 0 || up > tall) {
                    put(up, block::LEAVES);
                }
            }
        }
        if era >= 2 && [[13, 47], [-13, 47], [17, 60], [-17, 58], [24, 84], [-26, 79], [14, 95], [-14, 95]].contains(&[u, v]) {
            // No lamp stands on glass.
            put(0, block::LIMESTONE);
            (1..=3).for_each(|up| put(up, block::FENCE));
            put(4, if era == 2 { block::LANTERN } else { block::LAMP_ON });
            chunk.span(lx, lz);
        }
    }

    /// Yards and gardens in the gaps between the houses.
    fn garden(&self, [u, v]: [i32; 2], height: i32, chunk: &mut Chunk, [lx, lz]: [usize; 2]) {
        const BED: i32 = 9;
        if !(32..=150).contains(&v) || u.abs() > 104 || height != LEVEL {
            return;
        }
        let era = self.era();
        let mut put = |up: i32, id: Id| chunk.set(lx, (height + up) as usize, lz, id);
        // Nobody plants right before a door or a wall.
        let free = PLOTS.iter().all(|p| {
            let half = turned(p.role.size().map(|s| s / 2 + 1), p.turn).map(i32::abs);
            (u - p.at[0]).abs() > half[0] || (v - p.at[1]).abs() > half[1]
        });
        if !free {
            return;
        }
        let ([i, k], [a, b]) = ([u.div_euclid(BED), v.div_euclid(BED)], [u.rem_euclid(BED), v.rem_euclid(BED)]);
        let n = dice(self.seed, i, k, 153);
        put(0, block::GRASS);
        (1..=2).for_each(|up| put(up, block::AIR));
        // A hedge or a fence on two sides, with a gap to walk through.
        if a == 0 || b == 0 {
            if a + b != 4 && a + b != 5 {
                put(1, if era < 3 || n & 64 == 0 { block::FENCE } else { block::LEAVES });
            }
            return;
        }
        let middle = [(a - 4).abs(), (b - 4).abs()];
        match n % 6 {
            // Beans and corn, later flowers.
            0 | 1 if a >= 2 && b >= 2 && a % 3 != 1 => {
                if era < 3 {
                    put(0, block::WET_FIELD);
                    put(1, block::wheat_cell(3 + (n >> 8) as u8 % 4));
                } else {
                    put(1, block::FLOWERS + ((n >> 8) as i32 + b) as Id % 7);
                }
            }
            // A tree for apples.
            2 | 3 => {
                let wide = middle[0] + middle[1];
                if wide == 0 {
                    (1..=3).for_each(|up| put(up, block::WOOD_LOG));
                }
                for up in 3..=5 {
                    if wide <= [2, 2, 1][up as usize - 3] && (wide > 0 || up > 3) {
                        put(up, block::LEAVES);
                    }
                }
            }
            // Somebody works out here.
            4 => match [a, b] {
                [2 | 3, 2] | [2, 3] => (1..=2).for_each(|up| put(up, if era < 3 { block::WOOD_LOG } else { block::BRICK })),
                [6, 6] => put(1, block::WORKBENCH),
                [6, 3] | [7, 3] => put(1, block::HAY),
                _ => put(0, if (a + b) % 3 == 0 { block::GRASS } else { block::GRAVEL }),
            },
            _ => {
                if (n >> (a + b)) & 3 == 0 {
                    put(1, block::FLOWERS + (n >> 12) as Id % 7);
                }
            }
        }
    }
}
