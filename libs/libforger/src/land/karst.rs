//! Caves as water makes them in limestone: wide passages, shafts, crevices and
//! halls. Dripstone, lakes, old bones and paintings are in them. A hollow
//! follows from its place alone. What is larger than a column keeps within its
//! own square of the map, so chunks can be made in any order.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::{dice, volcano, wild, Column, Lines, Region};
use crate::block::{self, Id};
use crate::noise::{noise2d, noise3d};
use crate::world::{Chunk, SEA_LEVEL};

type Cell = [i32; 3];

/// The first land with these caves. Older ones keep theirs.
pub const SINCE: u8 = 7;
/// Side of a square with one find at most, a whole number of chunks.
pub const WIDE: i32 = 64;
/// Middles lie so far from the border of a square, finds are never wider.
const EDGE: i32 = 26;
/// Floors of finds, and how much rock stays between them and the open land.
const LOW: i32 = 20;
const HIGH: i32 = 42;
const COVER: i32 = 14;
/// How deep lakes are, below the floor they were found at.
const DEPTH: i32 = 4;
/// Bad air gathers so far around the lowest place, and so high above it.
const GAS_WIDE: i32 = 8;
const GAS_HIGH: i32 = 1;

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    super::smooth(from, to, x)
}

/// Where the fields of a world begin.
fn shift(seed: u32) -> f32 {
    (seed & 0xFFF) as f32 * 0.37
}

/// Whether water has washed the rock away here.
pub fn hollow(seed: u32, x: i32, y: i32, z: i32) -> bool {
    let (fx, fy, fz) = (x as f32 + shift(seed), y as f32, z as f32 - shift(seed));
    let a = noise3d(fx * 0.021, fy * 0.034, fz * 0.021);
    // Passages are wider the deeper they lie.
    let deep = 1.0 - smooth(38.0, 74.0, fy);
    if a.abs() < 0.075 + 0.035 * deep && noise3d(fx * 0.023 + 90.0, fy * 0.036, fz * 0.023 - 50.0).abs() < 0.095 + 0.04 * deep {
        return true;
    }
    if y < 48 && a > 0.5 && noise3d(fx * 0.05, fy * 0.08 + 30.0, fz * 0.05) > -0.28 {
        return true;
    }
    crevice(fx, fy, fz) || shaft(seed, x, y, z)
}

/// Narrow and high, with walls that lean a little.
fn crevice(x: f32, y: f32, z: f32) -> bool {
    if !(13.0..54.0).contains(&y) {
        return false;
    }
    let lean = (y - 34.0) * 0.12;
    let line = noise2d((x + lean) * 0.013 + 210.0, (z - lean) * 0.013 - 35.0).abs();
    // They close towards both ends.
    let wide = 0.016 * (1.0 - ((y - 33.0) / 21.0) * ((y - 33.0) / 21.0));
    line < wide && noise2d(x * 0.006 - 80.0, z * 0.006 + 44.0) > 0.42
}

/// A round shaft that joins what lies above each other. Few reach the grass.
fn shaft(seed: u32, x: i32, y: i32, z: i32) -> bool {
    const SQUARE: i32 = 40;
    let (gx, gz) = (x.div_euclid(SQUARE), z.div_euclid(SQUARE));
    let n = dice(seed, gx, gz, 81);
    if n % 100 >= 26 {
        return false;
    }
    let m = super::mix(n);
    let top = if m % 7 == 0 { 255 } else { 40 + (m >> 4 & 15) as i32 };
    let low = 13 + (m >> 8 & 7) as i32;
    if y < low || y > top {
        return false;
    }
    let (dx, dz) = ((x - gx * SQUARE - 6 - (n >> 8) as i32 % 28) as f32, (z - gz * SQUARE - 6 - (n >> 16) as i32 % 28) as f32);
    if dx * dx + dz * dz > 14.0 {
        return false;
    }
    let r = 1.7 + (m >> 12 & 7) as f32 * 0.16 + noise2d(y as f32 * 0.11, (n & 1023) as f32) * 0.6;
    dx * dx + dz * dz < r * r
}

/// Whether the caves around a column are damp enough for dripstone, above 0.
fn damp(seed: u32, x: i32, z: i32) -> f32 {
    noise2d((x as f32 + shift(seed)) * 0.016 + 17.0, (z as f32 - shift(seed)) * 0.016 - 61.0)
}

fn is_rock(id: Id) -> bool {
    matches!(id, block::STONE | block::LIMESTONE)
}

/// Limestone, and all that stands and hangs in the caves of a column.
pub(super) fn dress(seed: u32, x: i32, z: i32, c: &Column, chunk: &mut Chunk, (lx, lz): (usize, usize)) {
    let field = |scale: f32, by: f32| noise2d(x as f32 * scale + by, z as f32 * scale - by);
    let bed = field(0.009, 140.0) * 9.0;
    for y in 13..=(c.height - 7).min(60) {
        if chunk.get(lx, y as usize, lz) == block::STONE && y as f32 > 15.0 + bed && (y as f32) < 52.0 + bed {
            chunk.set(lx, y as usize, lz, block::LIMESTONE);
        }
    }
    let damp = damp(seed, x, z);
    let mut y = 6;
    while y <= c.height {
        if chunk.get(lx, y as usize, lz) != block::AIR {
            y += 1;
            continue;
        }
        let low = y;
        while y <= c.height && chunk.get(lx, y as usize, lz) == block::AIR {
            y += 1;
        }
        let run = Run { low, high: y - 1, open: y > c.height };
        run.dress(seed, [x, z], c, damp, &field, chunk, (lx, lz));
    }
}

/// Free cells above each other.
struct Run {
    low: i32,
    high: i32,
    /// Nothing but the sky above.
    open: bool,
}

impl Run {
    #[allow(clippy::too_many_arguments)]
    fn dress(&self, seed: u32, [x, z]: [i32; 2], c: &Column, damp: f32, field: &dyn Fn(f32, f32) -> f32, chunk: &mut Chunk, (lx, lz): (usize, usize)) {
        let (low, high, tall) = (self.low, self.high, self.high - self.low + 1);
        let at = |chunk: &Chunk, y: i32| chunk.get(lx, y as usize, lz);
        let n = dice(seed ^ (low as u32).wrapping_mul(7919), x, z, 90);
        let m = super::mix(n);
        // What falls down here every now and then lies in patches.
        let patch = field(0.07, 11.0 + (low / 6) as f32 * 3.7);
        let stands = is_rock(at(chunk, low - 1));
        let mouth = self.open || c.height - low < 11;
        if mouth {
            if stands && low > SEA_LEVEL && c.region != Region::Desert && c.region != Region::North {
                if patch > -0.35 {
                    chunk.set(lx, low as usize - 1, lz, block::MOSS);
                }
                if n % 100 < 16 && patch > -0.1 {
                    chunk.set(lx, low as usize, lz, block::FERN);
                }
            }
            return;
        }
        let hangs = is_rock(at(chunk, high + 1));
        let set = |chunk: &mut Chunk, y: i32, id| chunk.set(lx, y as usize, lz, id);
        // The cold of the north goes deep.
        let ice = c.region == Region::North && low > 26;
        if ice {
            if stands && patch > -0.3 {
                set(chunk, low - 1, block::CAVE_ICE);
            }
            if hangs && patch > 0.1 {
                set(chunk, high + 1, block::CAVE_ICE);
            }
            if hangs && tall > 2 && n % 100 < 13 {
                (0..1 + (m % 3) as i32).filter(|i| *i < tall - 2).for_each(|i| set(chunk, high - i, block::ICICLE));
            }
            return;
        }
        let bats = tall >= 6 && field(0.045, 70.0) > 0.5;
        if stands {
            let floor = match () {
                _ if bats => block::GUANO,
                _ if damp > 0.12 && patch > 0.05 => block::FLOWSTONE,
                _ if patch > 0.42 => block::CLAY,
                _ if patch < -0.62 => block::SAND,
                _ if patch < -0.45 => block::GRAVEL,
                _ => at(chunk, low - 1),
            };
            // Sand needs something to lie on.
            if low > 7 && at(chunk, low - 2) != block::AIR {
                set(chunk, low - 1, floor);
            }
        }
        let share = if damp > 0.05 { 7 + (damp * 34.0) as u32 } else { 1 };
        let drips = n % 100 < share;
        if drips && stands && hangs && (2..=6).contains(&tall) && m % 9 == 0 {
            (low..=high).for_each(|y| set(chunk, y, block::DRIPSTONE));
        } else if drips && hangs && tall >= 3 {
            let long = (1 + (m >> 4) as i32 % 3).min(tall / 3).max(1);
            (0..long).for_each(|i| set(chunk, high - i, block::STALACTITE));
            // What drips down grows towards it.
            if stands && !bats && m >> 8 & 3 != 0 {
                let long = (1 + (m >> 12) as i32 % 2).min(tall - long - 1).max(1);
                (0..long).for_each(|i| set(chunk, low + i, block::STALAGMITE));
            }
        } else if stands && tall >= 2 {
            // Blocks from the ceiling, and mushrooms where it is damp and deep.
            if tall >= 4 && m % 1000 < 14 {
                set(chunk, low, block::COBBLESTONE);
            } else if low < 46 && field(0.05, -30.0) > 0.42 && m % 100 < 9 {
                set(chunk, low, block::GLOWCAP);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Lake,
    /// A lake with a flooded passage to a chamber nobody sees.
    Siphon,
    /// Where bears died in their winter sleep.
    Den,
    /// Somebody made fire here and painted the walls.
    Hearth,
    Grave,
    /// A hall of large crystals.
    Crystals,
    /// A hollow with bad air.
    Gas,
}

/// Something in the caves that is larger than a column.
#[derive(Debug)]
pub struct Find {
    pub kind: Kind,
    /// The free cell on the floor in its middle.
    pub at: Cell,
    pub cells: BTreeMap<Cell, Id>,
}

pub fn square(x: i32, z: i32) -> [i32; 2] {
    [x.div_euclid(WIDE), z.div_euclid(WIDE)]
}

/// Lays out one find.
struct Plan<'a> {
    seed: u32,
    lines: &'a Lines,
    n: u32,
    cells: BTreeMap<Cell, Id>,
}

const ROUND: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

impl Plan<'_> {
    fn free(&self, [x, y, z]: Cell) -> bool {
        hollow(self.seed, x, y, z)
    }

    fn put(&mut self, at: Cell, id: Id) {
        self.cells.insert(at, id);
    }

    /// The floor of the cave beside a height.
    fn floor(&self, x: i32, y: i32, z: i32) -> Option<i32> {
        [0, 1, -1, 2, -2, 3, -3].into_iter().map(|d| y + d).find(|&y| y > 7 && self.free([x, y, z]) && self.free([x, y + 1, z]) && !self.free([x, y - 1, z]))
    }

    fn next(&mut self) -> u32 {
        self.n = super::mix(self.n.wrapping_add(0x9E37_79B9));
        self.n
    }

    /// Things on the floor around a place.
    fn strew(&mut self, [x, y, z]: Cell, count: u32, far: u32, id: Id) {
        for _ in 0..count {
            let n = self.next();
            let (x, z) = (x + (n % (far * 2 + 1)) as i32 - far as i32, z + (n / 64 % (far * 2 + 1)) as i32 - far as i32);
            if let Some(y) = self.floor(x, y, z) {
                self.cells.entry([x, y, z]).or_insert(id);
            }
        }
    }

    /// Stone that closes a hollow, where nothing has been laid out yet.
    fn seal(&mut self, inside: &[Cell]) {
        for &[x, y, z] in inside {
            for [a, b, c] in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                let at = [x + a, y + b, z + c];
                if !self.cells.contains_key(&at) {
                    self.put(at, block::FLOWSTONE);
                }
            }
        }
    }

    /// A basin that water has built for itself: nothing runs out of it.
    fn lake(&mut self, [x, y, z]: Cell) -> bool {
        let (r, turn) = (5.0 + (self.next() % 5) as f32, self.next() % 1000);
        let inside = |dx: i32, dz: i32| {
            let wave = noise2d(dx as f32 * 0.13 + turn as f32, dz as f32 * 0.13) * 1.6;
            ((dx * dx + dz * dz) as f32) < (r + wave) * (r + wave)
        };
        let reach = r as i32 + 3;
        let level = y + 1;
        let mut wet = Vec::new();
        for (dx, dz) in (-reach..=reach).flat_map(|a| (-reach..=reach).map(move |b| (a, b))).filter(|(a, b)| inside(*a, *b)) {
            wet.extend((level - DEPTH..=level).map(|y| [x + dx, y, z + dz]).filter(|c| self.free(*c)));
        }
        if wet.len() < 24 {
            return false;
        }
        for c in &wet {
            self.put(*c, block::WATER);
        }
        // Rims and holes in the floor. Rock is there already.
        for &[x, y, z] in &wet {
            for [a, b, c] in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, -1, 0]] {
                let at = [x + a, y + b, z + c];
                if !self.cells.contains_key(&at) && self.free(at) {
                    self.put(at, block::FLOWSTONE);
                }
            }
        }
        true
    }

    /// Water that falls out of the ceiling into a lake.
    fn falls(&mut self, [x, y, z]: Cell) {
        let top = (y + 2..y + 24).take_while(|&up| self.free([x, up, z])).last();
        if let Some(top) = top.filter(|top| top - y >= 5) {
            (y + 2..=top).for_each(|y| self.put([x, y, z], block::CASCADE));
        }
    }

    /// Down from the bottom of a lake, along and up again into a dry chamber.
    fn siphon(&mut self, [x, y, z]: Cell) {
        let [dx, dz] = ROUND[self.next() as usize % 4];
        let (level, deep, far) = (y + 1, y - 6, 15);
        let at = |a: i32, b: i32, y: i32| [x + dx * a - dz * b, y, z + dz * a + dx * b];
        let mut tube = Vec::new();
        let both = [0, 1];
        for b in both {
            for a in both {
                tube.extend((deep..level - DEPTH).map(|y| at(a, b, y)));
                tube.extend((deep..=level).map(|y| at(far + a, b, y)));
            }
            tube.extend((0..=far + 1).flat_map(|a| both.map(|h| at(a, b, deep + h))));
        }
        // Where the floor of the lake is higher, the way down begins there.
        for (a, b) in both.into_iter().flat_map(|a| both.map(|b| (a, b))) {
            tube.extend((level - DEPTH..level).map(|y| at(a, b, y)));
        }
        let mut room = Vec::new();
        for (a, b) in (-4..=5).flat_map(|a| (-4..=5).map(move |b| (a, b))) {
            let far2 = (a * 2 - 1) * (a * 2 - 1) + (b * 2 - 1) * (b * 2 - 1);
            let tall = if far2 < 30 { 5 } else if far2 < 60 { 4 } else if far2 < 82 { 2 } else { 0 };
            room.extend((1..=tall).map(|up| at(far + a, b, level + up)));
        }
        let lake: Vec<Cell> = self.cells.iter().filter(|(_, id)| **id == block::WATER).map(|(c, _)| *c).collect();
        for c in &tube {
            self.put(*c, block::WATER);
        }
        for c in room.iter().filter(|c| !lake.contains(c)) {
            self.put(*c, block::AIR);
        }
        // The way out of the lake stays open above.
        let shut: Vec<Cell> = tube.iter().filter(|c| c[1] < level - DEPTH || !lake.contains(c)).chain(&room).copied().collect();
        self.seal(&shut);
        for (a, b, id) in [(4, 2, block::GLOWCAP), (-2, 3, block::GLOWCAP), (2, -2, block::GLOWCAP), (3, 3, block::BONES)] {
            self.put(at(far + a, b, level + 1), id);
        }
        self.put(at(far + 4, 0, level + 1), block::CHEST + [3, 1, 0, 2][ROUND.iter().position(|r| *r == [dx, dz]).unwrap_or(0)]);
        self.paint(at(far, 0, level + 1));
    }

    /// Pictures on the walls around a place.
    fn paint(&mut self, from: Cell) {
        for [dx, dz] in ROUND {
            let open = |p: &Self, [x, y, z]: Cell| p.cells.get(&[x, y, z]).map_or_else(|| p.free([x, y, z]), |id| *id == block::AIR);
            let [x, y, z] = from;
            let Some(far) = (1..12).find(|a| !open(self, [x + dx * a, y + 1, z + dz * a])) else { continue };
            for b in -2i32..=2 {
                let n = self.next();
                let up = 1 + (n >> 4) as i32 % 2;
                let near = |a: i32| [x + dx * a - dz * b, y + up, z + dz * a + dx * b];
                // The wall is not straight.
                let Some(a) = (far - 2..far + 3).find(|a| *a > 0 && open(self, near(a - 1)) && !open(self, near(*a))) else { continue };
                if n % 100 < 62 && self.cells.get(&near(a)).is_none_or(|id| *id == block::FLOWSTONE) {
                    self.put(near(a), block::PAINTING + (n >> 8) as Id % block::MOTIFS);
                }
            }
        }
    }

    /// A hall somebody could have grown for a very long time.
    fn crystals(&mut self, [x, y, z]: Cell) {
        let mut inside = Vec::new();
        for (dx, dz) in (-9..=9).flat_map(|a: i32| (-9..=9).map(move |b: i32| (a, b))) {
            for dy in -2..=7i32 {
                let far = ((dx * dx + dz * dz) as f32) / 81.0 + ((dy as f32 - 1.5) * (dy as f32 - 1.5)) / 36.0;
                if far < 1.0 + noise2d((dx + x) as f32 * 0.2, (dz + z) as f32 * 0.2 + dy as f32 * 0.1) * 0.16 {
                    inside.push([x + dx, y + dy, z + dz]);
                }
            }
        }
        inside.iter().for_each(|c| self.put(*c, block::AIR));
        let hall = self.cells.clone();
        for &[x, y, z] in &inside {
            let ground = !hall.contains_key(&[x, y - 1, z]) && !self.free([x, y - 1, z]);
            let ceiling = !hall.contains_key(&[x, y + 1, z]) && !self.free([x, y + 1, z]);
            let n = self.next();
            let way = if ground { 1 } else { -1 };
            if (ground || ceiling) && n % 100 < 15 {
                for i in 0..1 + (n >> 8) as i32 % 5 {
                    let at = [x, y + way * i, z];
                    if hall.contains_key(&at) {
                        self.put(at, block::CRYSTAL);
                    }
                }
            } else if ground && n % 100 < 19 {
                self.put([x, y, z], block::GLOWCAP);
            }
        }
        // Somebody has to be able to stand somewhere.
        (0..3).for_each(|up| self.put([x, y + up, z], block::AIR));
    }

    fn grave(&mut self, [x, y, z]: Cell) {
        let n = self.next();
        self.put([x, y, z], block::CHEST + (n & 3) as Id);
        for i in 0..8 {
            let (dx, dz) = [(2, 0), (2, 1), (-2, 0), (-2, -1), (0, 2), (1, 2), (0, -2), (-1, -2)][i];
            if let Some(y) = self.floor(x + dx, y, z + dz) {
                self.put([x + dx, y, z + dz], block::COBBLESTONE);
            }
        }
        self.strew([x, y, z], 3, 1, block::BONES);
        self.paint([x, y, z]);
    }
}

/// What the caves of a square have to offer.
fn find(lines: &Lines, [gx, gz]: [i32; 2]) -> Option<Find> {
    let seed = lines.of.seed;
    let n = dice(seed, gx, gz, 95);
    let mut plan = Plan { seed, lines, n, cells: BTreeMap::new() };
    let kind = match n % 100 {
        0..=39 => Kind::Lake,
        40..=51 => Kind::Siphon,
        52..=62 => Kind::Den,
        63..=74 => Kind::Hearth,
        75..=82 => Kind::Grave,
        83..=88 => Kind::Crystals,
        _ => Kind::Gas,
    };
    let at = plan.place([gx, gz])?;
    match kind {
        Kind::Lake | Kind::Siphon => {
            if !plan.lake(at) {
                return None;
            }
            if kind == Kind::Siphon {
                plan.siphon(at);
            } else if n >> 8 & 3 == 0 {
                plan.falls(at);
            }
        }
        Kind::Den => plan.strew(at, 16, 5, block::BONES),
        Kind::Hearth => {
            plan.put(at, block::ASHES);
            plan.strew(at, 4, 4, block::BONES);
            plan.paint(at);
        }
        Kind::Grave => plan.grave(at),
        Kind::Crystals => plan.crystals(at),
        // Whoever looks is warned.
        Kind::Gas => plan.strew(at, 6, 5, block::BONES),
    }
    Some(Find { kind, at, cells: plan.cells })
}

impl Plan<'_> {
    /// A floor with room above it, deep enough and away from what people built.
    fn place(&mut self, [gx, gz]: [i32; 2]) -> Option<Cell> {
        for _ in 0..14 {
            let n = self.next();
            let wide = (WIDE - 2 * EDGE) as u32;
            let (x, z) = (gx * WIDE + EDGE + (n % wide) as i32, gz * WIDE + EDGE + (n / 256 % wide) as i32);
            let found = (LOW..=HIGH).rev().find(|&y| (0..3).all(|up| self.free([x, y + up, z])) && !self.free([x, y - 1, z]));
            let Some(y) = found else { continue };
            let safe = [(0, 0), (-20, -20), (20, -20), (-20, 20), (20, 20), (-20, 0), (20, 0), (0, -20), (0, 20)].iter().all(|(a, b)| {
                let (x, z) = (x + a, z + b);
                wild(self.seed, x, z).height > y + COVER && self.lines.bed(x, z).is_none() && self.lines.near(x, z).is_none_or(|s| s.reach(x, z) <= 0.0) && self.lines.volcano(x, z).is_none_or(|v| v.far(x, z) > volcano::FOOT as f32 + 8.0)
            });
            if safe {
                return Some([x, y, z]);
            }
        }
        None
    }
}

/// Finds that were looked for, by their square.
pub type Memory = core::cell::RefCell<BTreeMap<[i32; 2], Option<Arc<Find>>>>;

impl Lines {
    /// The find in the square of a column.
    pub fn find(&self, x: i32, z: i32) -> Option<Arc<Find>> {
        if self.of.land < SINCE {
            return None;
        }
        let key = square(x, z);
        if let Some(known) = self.finds.borrow().get(&key) {
            return known.clone();
        }
        let new = find(self, key).map(Arc::new);
        let mut finds = self.finds.borrow_mut();
        if finds.len() > 128 {
            finds.clear();
        }
        finds.insert(key, new.clone());
        new
    }

    /// Whether the air in a cell is bad. Water and rock have none.
    pub fn stale(&self, [x, y, z]: Cell) -> bool {
        self.find(x, z).is_some_and(|f| {
            let [dx, dy, dz] = [x - f.at[0], y - f.at[1], z - f.at[2]];
            f.kind == Kind::Gas && (-3..=GAS_HIGH).contains(&dy) && dx * dx + dz * dz <= GAS_WIDE * GAS_WIDE
        })
    }
}

/// Put the part of a find into a chunk.
pub(super) fn furnish(lines: &Lines, x0: i32, z0: i32, chunk: &mut Chunk) {
    let Some(find) = lines.find(x0, z0) else { return };
    for (&[x, y, z], &id) in &find.cells {
        if (x0..x0 + 16).contains(&x) && (z0..z0 + 16).contains(&z) {
            chunk.set((x - x0) as usize, y as usize, (z - z0) as usize, id);
        }
    }
}
