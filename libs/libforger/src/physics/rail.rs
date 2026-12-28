//! Rails: how they lie, how they join each other and how switches are set.
//! The shape of every rail is its block in the world, so it is saved and
//! sent to guests like any other change.

use super::{step, Cell};
use crate::block::{self, PIECES, RAMP};
use crate::math::*;
use crate::world::World;

/// North, east, south and west.
pub const AHEAD: [Cell; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
/// How high the wheels stand above the ground.
pub const TOP: f32 = 0.16;
const HALF: f32 = 0.5;

/// One end of a rail: its side, and whether it lies a block higher.
pub type End = (usize, bool);

/// How high both ends lie in their cell.
fn heights(shape: u8) -> [f32; 2] {
    match shape {
        0..=5 => [0.0; 2],
        6..=9 => [1.0, 0.0],
        _ => {
            let low = ((shape - RAMP) % PIECES) as f32 / PIECES as f32;
            [low + 1.0 / PIECES as f32, low]
        }
    }
}

/// Straight on, curves to the next side, slopes up to one side.
pub fn ends(shape: u8) -> [End; 2] {
    let s = shape as usize;
    match s {
        0 | 1 => [(s, false), (s + 2, false)],
        2..=5 => [(s - 2, false), ((s - 1) % 4, false)],
        6..=9 => [(s - 6, true), ((s - 4) % 4, false)],
        _ => {
            let (to, piece) = ((s - RAMP as usize) / 8 % 4, (s - RAMP as usize) % 8);
            [(to, piece == 7), ((to + 2) % 4, false)]
        }
    }
}

fn shape_of(a: End, b: End) -> Option<u8> {
    let ((a, high_a), (b, high_b)) = (a, b);
    match (b + 4 - a) % 4 {
        2 if high_a && high_b => None,
        2 if high_a => Some(6 + a as u8),
        2 if high_b => Some(6 + b as u8),
        2 => Some(a as u8 % 2),
        1 if !high_a && !high_b => Some(2 + a as u8),
        3 if !high_a && !high_b => Some(2 + b as u8),
        _ => None,
    }
}

/// Rails are changes of the world or part of a line, so they are known
/// beyond the loaded land.
pub fn shape(world: &World, c: Cell) -> Option<u8> {
    match world.modifications.get(&(c[0], c[1], c[2])) {
        Some(id) => block::rail(*id),
        None => world.lines.rail(c),
    }
}

fn lay(world: &mut World, [x, y, z]: Cell, shape: u8) {
    world.set_block(x, y, z, block::rail_cell(shape));
}

/// Whether the rail in `c` has this end.
fn has(world: &World, c: Cell, end: End) -> Option<usize> {
    ends(shape(world, c)?).iter().position(|e| *e == end)
}

/// The rail behind an end, and which of its ends is there.
pub fn beyond(world: &World, c: Cell, (d, high): End) -> Option<(Cell, usize)> {
    let next = step(step(c, AHEAD[d]), [0, high as i32, 0]);
    let back = (d + 2) % 4;
    let below = step(next, [0, -1, 0]);
    has(world, next, (back, false)).map(|e| (next, e)).or_else(|| has(world, below, (back, true)).map(|e| (below, e)))
}

/// Follows the rails of the first line a little at a time, over and over.
#[derive(Default)]
pub struct Inspector {
    /// Cell, the end it goes on at, and rails so far.
    at: Option<(Cell, usize, u32)>,
    /// What was found on the way, a bit for each.
    found: u32,
    /// How often it has waited at the end of the track.
    waits: u32,
}

impl Inspector {
    /// Go on for so many rails to the east. At the end of the track comes the
    /// furthest stop it reaches.
    pub fn go(&mut self, world: &World, steps: usize) -> Option<i32> {
        let stop = |c| world.lines.at_platform(c).filter(|k| (0..32).contains(k)).map_or(0, |k| 1 << k);
        self.follow(world, 1, steps, stop).map(|bits| 31 - (bits | 1).leading_zeros() as i32)
    }

    /// The same from one end of the first station, for whatever `look` finds
    /// beside the rails. It waits at the end of the track for new rails for a
    /// while, so a long track that grows is not followed from its beginning
    /// each time.
    pub fn follow(&mut self, world: &World, start: usize, steps: usize, look: impl Fn(Cell) -> u32) -> Option<u32> {
        let home = world.lines.home()?;
        let there = self.at.take().filter(|at| self.waits < 24 && shape(world, at.0).is_some());
        let (mut c, mut out, mut n) = match there {
            Some(at) => at,
            None => {
                self.waits = 0;
                self.found = 0;
                (home, ends(shape(world, home)?).iter().position(|e| e.0 == start)?, 0)
            }
        };
        for _ in 0..steps {
            let next = shape(world, c).and_then(|shape| beyond(world, c, ends(shape)[out]));
            n += 1;
            if n % 16 == 0 || next.is_none() {
                self.found |= look(c);
            }
            match next {
                Some((next, into)) if next != home && n < 40_000 => (c, out) = (next, 1 - into),
                None => {
                    self.at = Some((c, out, n));
                    self.waits += 1;
                    return Some(self.found);
                }
                _ => return Some(self.found),
            }
        }
        self.at = Some((c, out, n));
        None
    }
}

/// What the neighbour in `c` becomes to get this end, `None` if it is in use
/// on both sides or cannot bend that way.
fn bent(world: &World, c: Cell, end: End) -> Option<u8> {
    let now = shape(world, c)?;
    let own = ends(now);
    if own.contains(&end) {
        return Some(now);
    }
    let mut used = own.into_iter().filter(|e| beyond(world, c, *e).is_some());
    match (used.next(), used.next()) {
        (None, _) => shape_of(end, ((end.0 + 2) % 4, false)),
        (Some(keep), None) => shape_of(keep, end),
        _ => None,
    }
}

/// Put a rail into a free cell. It joins the ends around it, else it lies
/// the way somebody looks. Rails under a vehicle stay as they are.
pub fn put(world: &mut World, c: Cell, look: V3, busy: &dyn Fn(Cell) -> bool) {
    // Ends to join: side, height of the neighbour, its cell and new shape.
    let mut near: alloc::vec::Vec<(usize, i32, Cell, u8)> = alloc::vec::Vec::new();
    for d in 0..4 {
        let side = step(c, AHEAD[d]);
        let back = (d + 2) % 4;
        let found = [0, 1, -1].into_iter().find_map(|up| {
            let next = step(side, [0, up, 0]);
            let new = bent(world, next, (back, up < 0))?;
            (Some(new) == shape(world, next) || !busy(next)).then_some((d, up, next, new))
        });
        near.extend(found);
    }
    if let Some(old) = world.lines.planned(c) {
        // A gap in one of the old lines closes as it was.
        return lay(world, c, old);
    }
    let along = if look[0].abs() > look[2].abs() { 1 } else { 0 };
    let up = |d: usize| near.iter().any(|n| n.0 == d && n.1 > 0);
    let there = |d: usize| near.iter().any(|n| n.0 == d);
    let straight = |axis: usize| {
        let high = [axis, axis + 2].into_iter().find(|d| up(*d));
        high.map_or(axis as u8, |d| 6 + d as u8)
    };
    let new = if let Some(axis) = [along, 1 - along].into_iter().find(|a| there(*a) && there(*a + 2)) {
        straight(axis)
    } else if let Some(k) = (0..4).find(|&k| there(k) && there((k + 1) % 4) && !up(k) && !up((k + 1) % 4)) {
        2 + k as u8
    } else {
        near.first().map_or(along as u8, |n| straight(n.0 % 2))
    };
    lay(world, c, new);
    for (d, _, next, shape_there) in near {
        let own = ends(new).into_iter().find(|e| e.0 == d);
        let meets = own.is_some_and(|e| {
            let [_, y, _] = step(step(c, AHEAD[d]), [0, e.1 as i32, 0]);
            let end = ends(shape_there).into_iter().find(|e| e.0 == (d + 2) % 4);
            end.is_some_and(|e| next[1] + e.1 as i32 == y)
        });
        if meets && shape(world, next) != Some(shape_there) {
            lay(world, next, shape_there);
        }
    }
}

/// Sides from which level rails lead here.
fn arms(world: &World, c: Cell) -> impl Iterator<Item = usize> + '_ {
    (0..4).filter(move |&d| beyond(world, c, (d, false)).is_some())
}

/// Whether three or more tracks meet in a cell.
pub fn is_switch(world: &World, c: Cell) -> bool {
    shape(world, c).is_some_and(|s| s < 6) && arms(world, c).count() > 2
}

/// Throw a switch by hand: the next way that leads somewhere.
pub fn throw(world: &mut World, c: Cell) -> bool {
    let Some(now) = shape(world, c).filter(|_| is_switch(world, c)) else { return false };
    let open: alloc::vec::Vec<usize> = arms(world, c).collect();
    let fits = |s: u8| ends(s).iter().all(|e| open.contains(&e.0));
    let Some(new) = (1..6).map(|i| (now + i) % 6).find(|s| fits(*s)) else { return false };
    lay(world, c, new);
    true
}

/// Set a switch entered from side `from`: `turn` -1 is the leftmost way,
/// 1 the rightmost, 0 straight on if possible.
pub fn set(world: &mut World, c: Cell, from: usize, turn: i32) {
    let Some(now) = shape(world, c).filter(|s| *s < 6) else { return };
    // Left of somebody who comes in from the south, going north, is west.
    let ways = [(from + 1) % 4, (from + 2) % 4, (from + 3) % 4];
    let order = match turn {
        -1 => [0, 1, 2],
        1 => [2, 1, 0],
        _ => [1, 0, 2],
    };
    let open: alloc::vec::Vec<usize> = arms(world, c).collect();
    let Some(way) = order.into_iter().map(|i| ways[i]).find(|d| open.contains(d)) else { return };
    let new = shape_of((from, false), (way, false));
    if let Some(new) = new.filter(|n| *n != now) {
        lay(world, c, new);
    }
}

/// A place on the rails and the direction of travel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub cell: Cell,
    pub shape: u8,
    /// The end it came in by.
    pub from: usize,
    /// Way from there.
    pub way: f32,
}

fn long(shape: u8) -> f32 {
    match shape {
        0 | 1 => 1.0,
        2..=5 => core::f32::consts::FRAC_PI_4,
        _ => {
            let [a, b] = heights(shape);
            sqrt(1.0 + (a - b) * (a - b))
        }
    }
}

fn side(d: usize) -> V3 {
    AHEAD[d].map(|v| v as f32)
}

impl Spot {
    /// The middle of a rail, on the way that is nearest to `look`.
    pub fn middle(world: &World, cell: Cell, look: V3) -> Option<Self> {
        let shape = shape(world, cell)?;
        let mut spot = Self { cell, shape, from: 0, way: long(shape) * 0.5 };
        if dot(spot.ahead(), look) < 0.0 {
            spot = spot.back();
        }
        Some(spot)
    }

    /// The same place, looking the other way.
    pub fn back(self) -> Self {
        Self { from: 1 - self.from, way: long(self.shape) - self.way, ..self }
    }

    /// The end that is reached next.
    pub fn exit(&self) -> End {
        ends(self.shape)[1 - self.from]
    }

    pub fn left(&self) -> f32 {
        long(self.shape) - self.way
    }

    /// Way from the first end of the shape.
    fn measure(&self) -> f32 {
        if self.from == 0 { self.way } else { long(self.shape) - self.way }
    }

    pub fn point(&self) -> V3 {
        let [x, y, z] = self.cell.map(|v| v as f32);
        let middle = [x + HALF, y + TOP, z + HALF];
        let [(a, _), (b, _)] = ends(self.shape);
        let way = self.measure();
        if (2..6).contains(&self.shape) {
            let (s, c) = sin_cos(way / HALF);
            let corner = add(middle, scale(add(side(a), side(b)), HALF));
            return sub(corner, scale(add(scale(side(b), c), scale(side(a), s)), HALF));
        }
        let part = way / long(self.shape);
        let p = add(middle, scale(side(a), HALF - part));
        let [ha, hb] = heights(self.shape);
        add(p, [0.0, ha + (hb - ha) * part, 0.0])
    }

    pub fn ahead(&self) -> V3 {
        let [(a, _), (b, _)] = ends(self.shape);
        let [ha, hb] = heights(self.shape);
        let way = if (2..6).contains(&self.shape) {
            let (s, c) = sin_cos(self.measure() / HALF);
            sub(scale(side(b), s), scale(side(a), c))
        } else {
            normalize(sub([0.0, hb - ha, 0.0], side(a)))
        };
        if self.from == 0 { way } else { scale(way, -1.0) }
    }

    /// Go on along the rails, backwards with a negative way. `None` where
    /// the track ends.
    pub fn go(self, world: &World, way: f32) -> Option<Self> {
        if way < 0.0 {
            return self.back().go(world, -way).map(Self::back);
        }
        let mut spot = self;
        spot.way += way;
        for _ in 0..64 {
            let over = -spot.left();
            if over <= 0.0 {
                return Some(spot);
            }
            let (cell, from) = beyond(world, spot.cell, spot.exit())?;
            spot = Self { cell, shape: shape(world, cell)?, from, way: over };
        }
        None
    }

    /// Whether the rail is still the one it stood on. A bent one is taken
    /// over in the direction that is nearest to the old one.
    pub fn renewed(self, world: &World) -> Option<Self> {
        let now = shape(world, self.cell)?;
        if now == self.shape {
            return Some(self);
        }
        let part = self.way / long(self.shape);
        let mut spot = Self { shape: now, way: part * long(now), ..self };
        if dot(spot.ahead(), self.ahead()) < 0.0 {
            spot.from = 1 - spot.from;
        }
        Some(spot)
    }
}
