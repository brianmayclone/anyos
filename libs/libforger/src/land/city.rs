//! Towns that may grow into big cities. Each has a fixed area around the
//! village of a railway stop, a few in a world and far from each other. Nothing
//! of them is kept block by block: one number for every field tells how far it
//! has grown, and everything else follows from the seed.

use alloc::vec::Vec;

use super::line::{self, Bed};
use super::{dice, unit, wild, Column, Lines};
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
/// Fields beyond the last houses where roads begin to wind.
const EDGE: f32 = 2.0;
/// How far a city can grow.
pub const LAST: u8 = 6;

/// Nothing stands on a field.
pub const EMPTY: u8 = 0;
/// Nothing ever will. Only big streets go over water and rails, and none
/// through steep hills and what belongs to somebody.
pub const BARRED: u8 = 252;
const WET: u8 = 253;
const RAILS: u8 = 254;
const OWNED: u8 = 255;
/// Fields from one big street to the next.
const BIG: i32 = 5;
/// One in so many squares of this many fields is a park.
const GREEN: i32 = 3;
const NODES: usize = (SIDE + 1) as usize;

/// What has become of cities, to be kept and sent: the number of the city,
/// the first field and how many follow, and how far they are. With the number
/// inverted it is the age of the city in thousandths.
pub type Rows = Vec<[i32; 3]>;

#[derive(Clone)]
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
    /// How old it is, see `due`. It has no streets before it begins.
    pub age: f32,
}

/// A piece of street.
#[derive(Clone, Copy)]
struct Street {
    y: i32,
    /// How good it is, like the houses beside it.
    grown: u8,
    /// Over water.
    bridge: bool,
    /// Over rails on the ground.
    crossing: bool,
    /// Blocks from the line the street follows, like in a field.
    at: [i32; 2],
}

pub use super::building::House;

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
        // Nobody builds a city below a volcano.
        let inside = |v: i32, n: usize| (corner[n]..corner[n] + WIDE).contains(&v);
        let mut spots = (0..=8).flat_map(|i| (0..=8).map(move |k| [i, k]));
        if spots.any(|[i, k]| lines.volcano(corner[0] + i * WIDE / 8, corner[1] + k * WIDE / 8).is_some_and(|v| inside(v.pos[0], 0) && inside(v.pos[2], 1))) {
            return None;
        }
        // What each field can be, and how high the rails lie.
        let mut kinds = alloc::vec![EMPTY; (SIDE * SIDE) as usize];
        let mut pins: Vec<Option<f32>> = alloc::vec![None; NODES * NODES];
        for (i, k) in (0..SIDE).flat_map(|k| (0..SIDE).map(move |i| (i, k))) {
            let (x, z) = (corner[0] + i * FIELD, corner[1] + k * FIELD);
            let spots = || (0..25).map(move |j| (x + j % 5 * 8, z + j / 5 * 8));
            let kind = &mut kinds[(k * SIDE + i) as usize];
            if spots().any(|(x, z)| lines.near(x, z).is_some_and(|s| s.reach(x, z) > 0.0) || lines.volcano(x, z).is_some_and(|v| v.far(x, z) < super::volcano::FOOT as f32)) {
                *kind = OWNED;
            } else if let Some(bed) = spots().find_map(|(x, z)| lines.bed(x, z)) {
                *kind = if bed.open().is_some() { RAILS } else { OWNED };
                if *kind == RAILS {
                    (0..4).for_each(|j| pins[(k + j / 2) as usize * NODES + (i + j % 2) as usize] = Some(bed.top() as f32));
                }
            }
        }
        // Streets are smoother than the land, and level enough for trams.
        let mut nodes: Vec<f32> = land.iter().zip(&pins).map(|(c, pin)| pin.unwrap_or(c.height.clamp(SEA_LEVEL + 3, middle[1] + 22) as f32)).collect();
        for _ in 0..4 {
            let old = nodes.clone();
            for (i, v) in nodes.iter_mut().enumerate().filter(|(i, _)| pins[*i].is_none()) {
                let (x, z) = ((i % NODES) as i32, (i / NODES) as i32);
                let at = |x: i32, z: i32| old[z.clamp(0, SIDE) as usize * NODES + x.clamp(0, SIDE) as usize];
                let sum: f32 = (0..9).map(|j| at(x + j % 3 - 1, z + j / 3 - 1)).sum();
                *v = sum / 9.0;
            }
        }
        for (i, k) in (0..SIDE).flat_map(|k| (0..SIDE).map(move |i| (i, k))) {
            let four = || (0..4).map(move |j| (k + j / 2) as usize * NODES + (i + j % 2) as usize);
            let kind = &mut kinds[(k * SIDE + i) as usize];
            if *kind != EMPTY {
                continue;
            }
            if four().any(|at| land[at].height as f32 - nodes[at] > CUT) {
                *kind = BARRED;
            } else if four().filter(|at| land[*at].height <= SEA_LEVEL - SHOAL).count() > 1 {
                *kind = WET;
            }
        }
        let city = Self { middle, corner, seed, nodes, grown: kinds, age: 0.0 };
        (city.room() * 10 >= (SIDE * SIDE) as usize * 5).then_some(city)
    }

    /// The field in the middle.
    fn core(&self) -> [i32; 2] {
        [0, 1].map(|n| (self.middle[n * 2] - self.corner[n]).div_euclid(FIELD))
    }

    /// How far a field gets in a city of this age. An age of 1 is a hamlet of
    /// wood, at 6 the first towers stand in the middle, and at 9 the city fills
    /// its area. Outer fields come later and stay lower.
    pub fn due(&self, i: i32, k: i32, age: f32) -> u8 {
        let core = self.core();
        let (u, v) = ((i - core[0]) as f32, (k - core[1]) as f32);
        let n = dice(self.seed, self.corner[0] + i, self.corner[1] + k, 142);
        // Nobody builds the same on both sides of a fence.
        let far = crate::math::sqrt(u * u + v * v) + unit(n) * 2.4 - 1.2;
        let left = age - far.max(0.0) / (1.1 + age * 0.31);
        // Few houses ever become a tower, more of them in the middle. Whole
        // quarters stay low.
        let quarter = dice(self.seed, (self.corner[0] >> 5) + i.div_euclid(7), (self.corner[1] >> 5) + k.div_euclid(6), 146) % 16;
        let most = if far < 5.0 { LAST } else { [2, 3, 3, 3, 4, 4, 4, 5, 5][quarter.min(8) as usize] + u8::from(quarter > 8) };
        let high = LAST as f32 - 1.0 + if unit(super::mix(n)) < (left - 4.6) * 0.17 { 1.0 } else { 0.0 };
        if left <= 0.0 { EMPTY } else { ((left + 0.999).min(high) as u8).min(most) }
    }

    /// Everything as old as this. Fields never go back.
    pub fn grow(&mut self, age: f32) {
        for at in 0..(SIDE * SIDE) as usize {
            if self.grown[at] < BARRED {
                self.grown[at] = self.grown[at].max(self.due(at as i32 % SIDE, at as i32 / SIDE, age));
            }
        }
        self.age_to(age);
    }

    pub fn age_to(&mut self, age: f32) {
        self.age = self.age.max(age);
    }

    /// Fields from the middle to where houses end. Full steps, so that roads
    /// are not made anew all the time.
    pub fn reach(&self) -> f32 {
        (self.age * (1.1 + self.age * 0.31)) as i32 as f32
    }

    /// Whether houses stand around a place.
    pub fn lived(&self, x: i32, z: i32) -> bool {
        let ([i, k], _) = self.split(x, z);
        (-2..=2).any(|a| (-2..=2).any(|b| self.built(i + a, k + b)))
    }

    /// How many fields have something on them.
    pub fn houses(&self) -> usize {
        self.grown.iter().filter(|g| (1..BARRED).contains(*g)).count()
    }

    /// Fields that are behind for a city of this age, and how far they are.
    /// Those furthest behind come first.
    pub fn wanting(&self, age: f32) -> impl Iterator<Item = ([i32; 2], u8)> {
        let all = (0..SIDE * SIDE).map(|n| ([n % SIDE, n / SIDE], self.grown[n as usize])).filter(|f| f.1 < LAST);
        let mut all: Vec<_> = all.filter_map(|(f, old)| (self.due(f[0], f[1], age)).checked_sub(old + 1).map(|d| (LAST - d, dice(self.seed, f[0], f[1], 145), f, old))).collect();
        all.sort_unstable();
        all.into_iter().map(|(_, _, f, old)| (f, old))
    }

    /// Everything about it that does not follow from the land.
    pub fn rows(&self, n: i32) -> Rows {
        let mut all = alloc::vec![[!n, (self.age * 1000.0) as i32, 0]];
        let mut at = 0;
        while at < self.grown.len() {
            let here = self.grown[at];
            let run = self.grown[at..].iter().take_while(|g| **g == here).count();
            if (1..BARRED).contains(&here) {
                all.push([n, at as i32 | (run as i32) << 12, here as i32]);
            }
            at += run;
        }
        all
    }

    /// Take over a row, and tell which fields are different now. `None` if
    /// there is no sense in it.
    pub fn take(&mut self, [n, what, stage]: [i32; 3]) -> Option<Vec<[i32; 2]>> {
        if n < 0 {
            self.age_to((what as f32 / 1000.0).clamp(0.0, 20.0));
            return Some(Vec::new());
        }
        let (at, run) = ((what & 0xFFF) as usize, (what >> 12).clamp(0, SIDE * SIDE) as usize);
        let stage = u8::try_from(stage).ok().filter(|s| (1..=LAST).contains(s))?;
        let fields = self.grown.get_mut(at..at + run)?;
        let mut fresh = Vec::new();
        for (i, g) in fields.iter_mut().enumerate().filter(|(_, g)| **g < stage) {
            *g = stage;
            fresh.push([(at + i) as i32 % SIDE, (at + i) as i32 / SIDE]);
        }
        Some(fresh)
    }

    /// Whether a chunk could have a part of a big street.
    pub fn beside_road(&self, x: i32, z: i32) -> bool {
        let core = self.core();
        let near = |v: i32, n: usize| {
            let v = (v + 8 - self.corner[n] - core[n] * FIELD).rem_euclid(BIG * FIELD);
            v.min(BIG * FIELD - v) < 40
        };
        self.holds(x, z) && (near(x, 0) || near(z, 1))
    }

    /// A number for what it is like in a square of the land.
    pub fn mark(&self, [x, z]: [i32; 2], side: i32) -> u32 {
        let [i, k] = [x - self.corner[0], z - self.corner[1]].map(|v| (v - FIELD).div_euclid(FIELD));
        let fields = side / FIELD + 2;
        let inside = |v: i32| v <= SIDE && v + fields >= -1;
        if self.age == 0.0 || !inside(i) || !inside(k) {
            return 0;
        }
        let all = (i..=i + fields).flat_map(|i| (k..=k + fields).map(move |k| (i, k)));
        all.fold(self.reach() as u32 + 1, |sum, (i, k)| (sum ^ self.field(i, k) as u32).wrapping_mul(0x9E37_79B1).rotate_left(7))
    }

    /// Fields something may stand on.
    pub fn room(&self) -> usize {
        self.grown.iter().filter(|g| **g < BARRED).count()
    }

    /// Whether something has been built on a field.
    fn built(&self, i: i32, k: i32) -> bool {
        (1..BARRED).contains(&self.field(i, k))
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

    /// The street in a column, if one goes there.
    fn street(&self, x: i32, z: i32) -> Option<Street> {
        let ([i, k], [a, b]) = self.split(x, z);
        // A street belongs to the fields on both of its sides.
        let beside = |v: i32| if v < WALK { -1 } else if v >= FIELD - WALK { 1 } else { 0 };
        let (p, q) = (beside(a), beside(b));
        if let Some(way) = self.country(x, z) {
            return Some(way);
        }
        if p == 0 && q == 0 {
            return None;
        }
        let here = self.field(i, k);
        let street = |grown| Street { y: (self.level(x, z) + 0.5) as i32, grown, bridge: here == WET, crossing: here == RAILS, at: [a, b] };
        let best = [(0, 0), (p, 0), (0, q), (p, q)].map(|(p, q)| self.field(i + p, k + q)).into_iter().filter(|g| *g < BARRED).max().unwrap_or(EMPTY);
        // Big streets go on over water and rails, and far out into the land.
        let core = self.core();
        let big = |v: i32, p: i32, n: usize| p != 0 && (v + (p + 1) / 2 - core[n]).rem_euclid(BIG) == 0;
        let (along, across) = (big(i, p, 0), big(k, q, 1));
        let main = along && i + (p + 1) / 2 == core[0] || across && k + (q + 1) / 2 == core[1];
        let far = |v: i32, n: usize| ((v - self.corner[n]) as f32 / FIELD as f32 - core[n] as f32).abs();
        let out = far(x, 0).max(far(z, 1)) / self.reach().max(0.01);
        let clear = !matches!(here, BARRED | OWNED);
        if clear && here != EMPTY && best == EMPTY || clear && here > BARRED {
            // No house anywhere near.
            return ((along || across) && out < if main { 1.7 } else { 0.8 }).then(|| street(if out < 0.45 { 3 } else if out < 0.85 { 2 } else { 1 }));
        }
        if best != EMPTY {
            // Out where houses are small there is no grid. A lane leads past
            // the doors from one big street to the next.
            let lane = |v: i32| v.min(FIELD - 1 - v) < LANE;
            let doors = q != 0 && lane(b) && (self.built(i, if b < WALK { k } else { k + 1 }) || p != 0);
            // It has no walks, so no trees either.
            let whole = best >= 3 || along || across;
            return (whole || doors).then(|| street(if whole { best } else { best.min(1) }));
        }
        // In the open only the lane is left, see `country`.
        let lane = |v: i32| v.min(FIELD - 1 - v) < LANE;
        let from = self.reach() + EDGE;
        (clear && main && far(x, 0).max(far(z, 1)) < from && (along && lane(a) || across && lane(b))).then(|| street(1))
    }

    /// The four roads that lead out of a city. They wind through the land and
    /// end bit by bit.
    fn country(&self, x: i32, z: i32) -> Option<Street> {
        let core = self.core();
        let way = [x - self.corner[0] - core[0] * FIELD, z - self.corner[1] - core[1] * FIELD];
        let from = (self.reach() + EDGE) * FIELD as f32;
        for n in 0..2 {
            let (along, beside) = (way[1 - n], way[n]);
            let far = along.abs() as f32 - from;
            if far < 0.0 || beside.abs() > 24 || along.abs() > WIDE / 2 - FIELD {
                continue;
            }
            let turn = unit(dice(self.seed, n as i32, along.signum(), 147)) * 6.0;
            let wave = |length: f32, shift: f32| crate::math::sin_cos(far / length + shift).0 - crate::math::sin_cos(shift).0;
            let aside = (wave(41.0, turn) * 8.0 + wave(17.0, turn * 2.0) * 2.0) * (far / 64.0).min(1.0);
            let off = beside - crate::math::floor(aside);
            let ([i, k], _) = self.split(x, z);
            let here = self.field(i, k);
            let gone = unit(dice(self.seed, x, z, 143)) < (far / from - 0.5) * 2.5;
            if (-LANE..LANE).contains(&off) && !gone && !matches!(here, BARRED | OWNED) && !self.built(i, k) {
                let at = [off.rem_euclid(FIELD), FIELD / 2];
                return Some(Street { y: (self.level(x, z) + 0.5) as i32, grown: 1, bridge: here == WET, crossing: here == RAILS, at });
            }
        }
        None
    }

    /// Height of the ground the city needs here. `None` where the land is free.
    fn wants(&self, x: i32, z: i32) -> Option<i32> {
        if let Some(street) = self.street(x, z) {
            return (!street.bridge).then_some(street.y);
        }
        let ([i, k], [a, b]) = self.split(x, z);
        let lot = |v: i32| (WALK..FIELD - WALK).contains(&v);
        if !self.built(i, k) || !lot(a) || !lot(b) {
            return None;
        }
        // The yard follows the street, but never buries a window.
        let (floor, street) = (self.lot(i, k), (self.level(x, z) + 0.5) as i32);
        let (u, v) = (a - FIELD / 2, b - FIELD / 2);
        let level = self.house(i, k).is_some_and(|h| h.covers(u, v) || u.abs() <= 2 && v < 0);
        Some(if level { floor } else { street.min(floor) })
    }

    /// Level the ground below streets and houses, and lead the land to them.
    pub(super) fn shape(&self, x: i32, z: i32, bed: Option<Bed>, c: &mut Column) {
        // The land right beside rails is theirs.
        if self.age == 0.0 || !self.holds(x, z) || bed.is_some_and(|b| b.open().is_none_or(|far| far <= 5)) {
            return;
        }
        if let Some(y) = self.wants(x, z) {
            let ([i, k], _) = self.split(x, z);
            let green = self.street(x, z).is_none() && self.park(i, k);
            (c.height, c.trees) = (y, if green { 22.0 } else { 0.0 });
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

    /// Whether a field stays green for everybody: two by three of them, here
    /// and there.
    pub fn park(&self, i: i32, k: i32) -> bool {
        let side = GREEN * 3;
        let (u, v) = (i.div_euclid(side), k.div_euclid(side));
        let n = dice(self.seed, u, v, 144);
        let from = [1 + (n % 5) as i32, 1 + (n >> 8) as i32 % 5];
        let (a, b) = (i.rem_euclid(side) - from[0], k.rem_euclid(side) - from[1]);
        self.field(i, k) >= 2 && self.field(i, k) < BARRED && (0..2).contains(&a) && (0..3).contains(&b)
    }

    /// Whether somebody grows wheat on a field instead of living there.
    pub fn farm(&self, i: i32, k: i32) -> bool {
        matches!(self.field(i, k), 1 | 2) && dice(self.seed, self.corner[0] + i, self.corner[1] + k, 148) % 100 < 38
    }

    /// What is on the ground around small houses: a fence with a gate towards
    /// the lane, and wheat on the fields between them.
    fn yard(&self, [i, k]: [i32; 2], [a, b]: [i32; 2]) -> Option<(Id, Id)> {
        if !matches!(self.field(i, k), 1 | 2) {
            return None;
        }
        let edge = a.min(FIELD - 1 - a).min(b.min(FIELD - 1 - b));
        let gate = b < FIELD / 2 && (a - FIELD / 2).abs() <= 1;
        match edge {
            _ if edge < WALK || gate => None,
            WALK => Some((block::GRASS, block::FENCE)),
            _ if !self.farm(i, k) => None,
            5 => None,
            // A path between the beds.
            _ if a % 8 == 3 => None,
            _ => Some((block::WET_FIELD, block::wheat_cell(block::RIPE))),
        }
    }

    /// What stands on a field. Towers grow in the middle, houses around them.
    pub fn house(&self, i: i32, k: i32) -> Option<House> {
        let grown = self.field(i, k);
        if !self.built(i, k) || self.park(i, k) || self.farm(i, k) {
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
    pub(super) fn build(&self, x0: i32, z0: i32, land: &dyn Fn(i32, i32) -> (i32, Option<Bed>), chunk: &mut Chunk) {
        if self.age == 0.0 || !self.holds(x0, z0) && !self.holds(x0 + 15, z0 + 15) {
            return;
        }
        // The borders of fields are borders of chunks.
        let ([i, k], _) = self.split(x0, z0);
        let (house, lot) = (self.house(i, k), self.lot(i, k));
        for (x, z) in (0..256).map(|n| (x0 + n % 16, z0 + n / 16)) {
            let (_, [a, b]) = self.split(x, z);
            let (lx, lz) = ((x - x0) as usize, (z - z0) as usize);
            if let Some(street) = self.street(x, z) {
                self.pave(street, land(x, z), chunk, [lx, lz]);
                continue;
            }
            if let Some((ground, above)) = self.yard([i, k], [a, b]) {
                let y = land(x, z).0;
                if ground != block::GRASS {
                    chunk.set(lx, y as usize, lz, ground);
                }
                chunk.set(lx, y as usize + 1, lz, above);
                continue;
            }
            let (Some(house), true) = (house, self.built(i, k)) else { continue };
            let (u, v) = (a - FIELD / 2, b - FIELD / 2);
            // No flowers in front of the door.
            if u.abs() <= 1 && v < 0 {
                (1..=2).for_each(|up| chunk.set(lx, (lot + up) as usize, lz, block::AIR));
            }
            if house.covers(u, v) {
                (1..8).for_each(|d| chunk.set(lx, (lot - d) as usize, lz, block::COBBLESTONE));
                (0..=house.top() + 5).for_each(|up| {
                    if let Some(id) = house.cell([u, up, v], self.seed ^ (i * 64 + k) as u32).filter(|_| lot + up < 250) {
                        chunk.set(lx, (lot + up) as usize, lz, id);
                    }
                });
                chunk.wall(lx, lz);
            }
        }
    }

    fn pave(&self, street: Street, (height, bed): (i32, Option<Bed>), chunk: &mut Chunk, [lx, lz]: [usize; 2]) {
        let Street { mut y, grown, bridge, at: [a, b], .. } = street;
        let edge = [a, b].map(|v| v.min(FIELD - 1 - v));
        let lane = edge[0] < LANE || edge[1] < LANE;
        if street.crossing {
            match bed.map(|b| b.open()) {
                // The rails themselves stay as they are.
                Some(Some(far)) if far <= 1 => return,
                Some(Some(_)) | None => y = height,
                Some(None) => return,
            }
        }
        let id = match (grown, lane) {
            (1, _) if bridge => block::WOOD_PLANKS,
            (0 | 1, true) => block::GRAVEL,
            (0 | 1, false) => return,
            _ if bridge || street.crossing => if lane { block::BASALT } else { block::CONCRETE },
            // All of these follow a slope without steps.
            (2, true) => block::GRAVEL,
            (_, true) => block::BASALT,
            _ => block::LIMESTONE,
        };
        chunk.set(lx, y as usize, lz, id);
        (1..=2).for_each(|up| chunk.set(lx, y as usize + up, lz, block::AIR));
        let rim = edge[0].min(edge[1]) == WALK - 1;
        if bridge && height < y {
            // A deck on piers, with a rail on both sides.
            chunk.set(lx, y as usize - 1, lz, if grown < 3 { block::WOOD_LOG } else { block::CONCRETE });
            if rim {
                chunk.set(lx, y as usize + 1, lz, block::FENCE);
                if a % 8 == 4 || b % 8 == 4 {
                    (height.max(1)..y - 1).for_each(|y| chunk.set(lx, y as usize, lz, block::COBBLESTONE));
                }
            }
            chunk.span(lx, lz);
            return;
        }
        (1..4).for_each(|d| chunk.set(lx, (y - d).max(1) as usize, lz, block::COBBLESTONE));
        // A row of trees between the walk and the houses.
        let open = edge[0].max(edge[1]) >= WALK;
        let [near, along] = if edge[0] < WALK { [edge[0], b] } else { [edge[1], a] };
        if grown >= 2 && !street.crossing && open && near >= 1 {
            // Doors look to this side, and nothing stands in front of them.
            let door = edge[0] >= WALK && b < WALK;
            let side = [5, 16, 27].into_iter().filter(|at| !(door && *at == 16)).map(|at: i32| (along - at).abs()).min().unwrap_or(9);
            let stem = near == WALK - 2 && side == 0;
            (1..=7).for_each(|up| {
                let crown = up >= 5 && side + (near - (WALK - 2)).abs() <= if up == 6 { 2 } else { 1 };
                if stem && up <= 5 {
                    chunk.set(lx, y as usize + up as usize, lz, block::WOOD_LOG);
                } else if crown {
                    chunk.set(lx, y as usize + up as usize, lz, block::LEAVES);
                }
            });
        }
        // Lamps along the walks, where no street comes in.
        let post = |near: i32, along: i32| near == LANE && (along == 10 || along == 21);
        if grown >= 3 && !street.crossing && (post(edge[0], b) || post(edge[1], a)) {
            (1..=3).for_each(|up| chunk.set(lx, y as usize + up, lz, block::FENCE));
            chunk.set(lx, y as usize + 4, lz, block::LAMP_ON);
            // The street goes on below the post.
            chunk.span(lx, lz);
        }
    }
}
