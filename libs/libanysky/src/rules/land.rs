//! How high the ground is. Heights belong to the corners between the fields,
//! in whole steps, so neighbours always share them and no gap can open. What
//! is level by itself - platforms, water, buildings on their base - keeps one
//! height for the whole field in `Field::level`.

use alloc::vec::Vec;

use super::island::{index, inside, place, Field, Ground, SIDE};
use super::kinds::Kind;
use super::world::{Building, World};
use super::Refused;

/// The height of the valley around the heart, and of all isles of old games.
pub const BASE: u8 = 4;
/// Nothing is higher.
pub const TOP: u8 = 20;
/// Fields that one step is high.
pub const RISE: f32 = 0.4;
/// Wind that every step above the valley adds, in hundredths.
const AIRY: i32 = 5;
/// Steps from which on one looks over the valley, and what people give for it.
const LOFTY: u8 = 4;
const VIEW: u8 = 4;
/// More steps than this do not help a wheel.
const FALLS: u8 = 3;
/// Corners along each side.
pub const ROW: i32 = SIDE + 1;

pub fn corner(x: i32, y: i32) -> usize {
    (y * ROW + x) as usize
}
/// All corners at the height of the valley.
pub fn flat() -> Vec<u8> {
    alloc::vec![BASE; (ROW * ROW) as usize]
}
/// Height of a step in the picture, the valley is 0.
pub fn high(level: u8) -> f32 {
    (f32::from(level) - f32::from(BASE)) * RISE
}

/// How a field lies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lie {
    Flat,
    /// Goes up by one step towards this side of `AROUND`.
    Ramp(u8),
    /// One step between some of its corners.
    Rough,
    Cliff,
}

impl World {
    pub fn level(&self, x: i32, y: i32) -> u8 {
        if (0..ROW).contains(&x) && (0..ROW).contains(&y) { self.land.get(corner(x, y)).copied().unwrap_or(BASE) } else { BASE }
    }
    /// The four corners of the bare ground: at x y, one right, across, one down.
    pub fn soil(&self, x: i32, y: i32) -> [u8; 4] {
        [self.level(x, y), self.level(x + 1, y), self.level(x + 1, y + 1), self.level(x, y + 1)]
    }
    /// The same for what one stands on.
    pub fn corners(&self, x: i32, y: i32) -> [u8; 4] {
        let f = self.field(x, y);
        if f.building > 0 || matches!(f.ground, Ground::Deck | Ground::Water) { [f.level; 4] } else { self.soil(x, y) }
    }
    pub fn lie(&self, x: i32, y: i32) -> Lie {
        let c = self.corners(x, y);
        let (low, most) = (c.iter().min().copied().unwrap_or(0), c.iter().max().copied().unwrap_or(0));
        match most - low {
            0 => Lie::Flat,
            1 => match c.map(|v| v > low) {
                [false, true, true, false] => Lie::Ramp(0),
                [false, false, true, true] => Lie::Ramp(1),
                [true, false, false, true] => Lie::Ramp(2),
                [true, true, false, false] => Lie::Ramp(3),
                _ => Lie::Rough,
            },
            _ => Lie::Cliff,
        }
    }
    /// Both ends of one side of a field, the left or upper one first.
    pub fn rim(&self, x: i32, y: i32, side: u8) -> [u8; 2] {
        let [a, b, c, d] = self.corners(x, y);
        [[b, c], [d, c], [a, d], [a, b]][side as usize % 4]
    }
    /// Whether one gets over this side without a step.
    pub fn joins(&self, x: i32, y: i32, side: u8) -> bool {
        let [nx, ny] = World::neighbour(x, y, side);
        self.rim(x, y, side) == self.rim(nx, ny, side + 2)
    }
    /// Whether people can hand something over here, one step up or down at most.
    pub fn touches(&self, x: i32, y: i32, side: u8) -> bool {
        let [nx, ny] = World::neighbour(x, y, side);
        let (a, b) = (self.rim(x, y, side), self.rim(nx, ny, side + 2));
        a.iter().all(|a| b.iter().all(|b| a.abs_diff(*b) <= 1))
    }
    /// The floor of a building.
    pub fn floor(&self, b: &Building) -> u8 {
        self.field(b.x, b.y).level
    }
    /// How high a floor on these fields would be. A step is filled with stones,
    /// only fields need ground that is flat by itself.
    pub fn floor_for(&self, kind: Kind, fields: impl Iterator<Item = [i32; 2]>) -> Result<u8, Refused> {
        let (mut low, mut most, mut deck) = (u8::MAX, 0, None);
        for [x, y] in fields {
            for v in self.corners(x, y) {
                (low, most) = (low.min(v), most.max(v));
            }
            if self.field(x, y).ground == Ground::Deck {
                deck = Some(self.field(x, y).level);
            }
        }
        let step = if kind == Kind::Acre { 0 } else { 1 };
        if most - low.min(most) > step || deck.is_some_and(|d| d != most) { Err(Refused::Steep) } else { Ok(most) }
    }

    /// Height of the ground in the picture at any place.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = (crate::math::floor(x), crate::math::floor(z));
        if !inside(fx as i32, fz as i32) {
            return 0.0;
        }
        let [a, b, c, d] = self.corners(fx as i32, fz as i32).map(high);
        let (u, v) = (x - fx, z - fz);
        // As the two triangles of the picture lie.
        if u + v <= 1.0 { a + u * (b - a) + v * (d - a) } else { c + (1.0 - u) * (d - c) + (1.0 - v) * (b - c) }
    }
    /// Height in the middle of a field, and how it goes up along both axes.
    pub fn plane(&self, x: i32, y: i32) -> [f32; 3] {
        let [a, b, c, d] = self.corners(x, y).map(high);
        [(a + b + c + d) / 4.0, (b + c - a - d) / 2.0, (c + d - a - b) / 2.0]
    }

    /// How much wind there is up here, in hundredths of that in the valley.
    pub fn breeze(&self, b: &Building) -> i32 {
        100 + AIRY * i32::from(self.floor(b).saturating_sub(BASE))
    }
    /// Points a house gets for its view over the valley.
    pub fn view(&self, b: &Building) -> u8 {
        if b.kind == Kind::House && self.floor(b) >= BASE + LOFTY { VIEW } else { 0 }
    }
    /// Whether a hill stands between the two, two steps above both of them.
    pub(super) fn hidden(&self, a: &Building, b: &Building) -> bool {
        let middle = |b: &Building| b.size().map(|n| n as f32 / 2.0);
        let ([aw, ah], [bw, bh]) = (middle(a), middle(b));
        let (ax, ay, bx, by) = (a.x as f32 + aw, a.y as f32 + ah, b.x as f32 + bw, b.y as f32 + bh);
        let most = self.floor(a).max(self.floor(b)) + 2;
        (1..16).any(|i| {
            let k = i as f32 / 16.0;
            let (x, y) = ((ax + (bx - ax) * k) as i32, (ay + (by - ay) * k) as i32);
            inside(x, y) && self.corners(x, y).iter().all(|c| *c >= most)
        })
    }
    /// Every step of a stream turns one wheel, the first that was built there.
    pub(super) fn share_falls(&mut self) {
        if !self.all().any(|(_, b)| b.kind == Kind::WaterWheel) {
            return;
        }
        let mut falls: Vec<([i32; 2], [i32; 2], u8)> = Vec::new();
        for (i, side) in self.drains() {
            let [x, y] = place(i);
            let to = World::neighbour(x, y, side.unwrap_or(0));
            let next = self.field(to[0], to[1]);
            if side.is_some() && next.ground == Ground::Water && next.level < self.fields[i].level {
                falls.push(([x, y], to, self.fields[i].level - next.level));
            }
        }
        for n in 0..self.buildings.len() as u16 {
            let Some(b) = self.building(n).filter(|b| b.kind == Kind::WaterWheel) else { continue };
            let beside: Vec<[i32; 2]> = b.around().map(|(p, _)| p).collect();
            let mut fall = 0;
            falls.retain(|(from, to, steps)| {
                let mine = fall < FALLS && (beside.contains(from) || beside.contains(to));
                fall += if mine { *steps } else { 0 };
                !mine
            });
            if let Some(b) = self.building_mut(n) {
                b.fall = fall.min(FALLS);
            }
        }
    }

    /// See below.
    pub fn drains(&self) -> Vec<(usize, Option<u8>)> {
        drains(&self.fields)
    }

    /// Set the height of a building's fields, before it stands there.
    pub(super) fn level_floor(&mut self, b: &Building) {
        let floor = b.fields().flat_map(|[x, y]| self.corners(x, y)).max().unwrap_or(BASE);
        for [x, y] in b.fields() {
            self.fields[index(x, y)].level = floor;
        }
    }
}

/// The fields of all streams, and to which side the water leaves each one:
/// the shortest way to the rim that never goes up.
pub fn drains(fields: &[Field]) -> Vec<(usize, Option<u8>)> {
    let at = |[x, y]: [i32; 2]| if inside(x, y) { fields[index(x, y)] } else { Field::default() };
    let mut list: Vec<(usize, Option<u8>)> = Vec::new();
    for i in (0..fields.len()).filter(|i| fields[*i].ground == Ground::Water) {
        let [x, y] = place(i);
        if let Some(side) = (0..4u8).rev().find(|s| at(World::neighbour(x, y, *s)).ground == Ground::Sky) {
            list.push((i, Some(side)));
        }
    }
    let mut known = alloc::vec![false; fields.len()];
    list.iter().for_each(|d| known[d.0] = true);
    let mut next = 0;
    while let Some((i, _)) = list.get(next).copied() {
        next += 1;
        let [x, y] = place(i);
        for side in 0..4u8 {
            let [a, b] = World::neighbour(x, y, side);
            if at([a, b]).ground == Ground::Water && !known[index(a, b)] && at([a, b]).level >= at([x, y]).level {
                known[index(a, b)] = true;
                list.push((index(a, b), Some((side + 2) % 4)));
            }
        }
    }
    list.extend((0..fields.len()).filter(|i| fields[*i].ground == Ground::Water && !known[*i]).map(|i| (i, None)));
    list
}
