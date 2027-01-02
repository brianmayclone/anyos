//! The open world: regions with their own ground, plants and weathered
//! stone, rivers that cut through them, and places people built long ago.
//! Everything follows from the seed, so chunks can be made in any order.

#[path = "land/building.rs"]
pub mod building;
#[path = "land/line.rs"]
pub mod line;
#[path = "land/cabin.rs"]
pub mod cabin;
#[path = "land/crypt.rs"]
mod crypt;
#[path = "land/hoard.rs"]
pub mod hoard;
#[path = "land/places.rs"]
mod places;
#[path = "land/atlas.rs"]
pub mod atlas;
#[path = "land/leak.rs"]
pub mod leak;
#[path = "land/ruin.rs"]
pub mod ruin;
#[path = "land/route.rs"]
pub mod route;
#[path = "land/shore.rs"]
pub mod shore;
#[path = "land/remote.rs"]
pub mod remote;
#[path = "land/shed.rs"]
pub mod shed;
#[path = "land/mine.rs"]
pub mod mine;
#[path = "land/town.rs"]
pub mod town;
#[path = "land/karst.rs"]
pub mod karst;
#[path = "land/dell.rs"]
mod dell;
#[path = "land/kept.rs"]
pub mod kept;
#[path = "land/wayside.rs"]
pub mod wayside;
#[path = "land/flora.rs"]
pub mod flora;
#[path = "land/river.rs"]
pub mod river;
#[path = "land/volcano.rs"]
pub mod volcano;
#[path = "land/castle.rs"]
pub mod castle;
#[path = "land/cove.rs"]
pub mod cove;
#[path = "land/city.rs"]
pub mod city;
#[path = "land/ford.rs"]
pub mod ford;
#[path = "land/clearing.rs"]
pub mod clearing;

use crate::block;
use crate::math::sin_cos;
use crate::noise::{fbm2d, noise2d, noise3d};
use crate::world::{Chunk, SEA_LEVEL};
use line::Bed;
pub use line::{stop, Lines, Stop};
pub use places::{houses, near, Kind, Site, SQUARE};

/// Number of the way land is made. Kept with a world, so that it stays the
/// same when newer ways follow. 0 is the land of the first worlds.
/// 2 has railways, and villages far apart.
/// 3 has chambers below the old towers, and chests.
/// 5 has volcanoes, and lava in deep caves.
/// 6 has wild flowers and nests of bees.
/// 7 has caves of limestone, see `land/karst.rs`.
/// 9 has a still lake, see `land/cove.rs`. 8 is a campaign.
pub const NEWEST: u8 = 9;
/// The land of the campaign: like 3, but somebody has taken up the rails, a
/// viaduct is broken and a tunnel buried, and every stop nearby has a village.
pub const STORY: u8 = 4;
/// Campaigns with an exposed coal seam. Free worlds still use NEWEST.
pub const EIKDAL: u8 = 8;

pub fn campaign(land: u8) -> bool {
    matches!(land, STORY | EIKDAL)
}

pub fn known(value: u64) -> u8 {
    value.min(NEWEST as u64) as u8
}

/// What a land is made from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Origin {
    pub seed: u32,
    pub land: u8,
}

impl From<u32> for Origin {
    fn from(seed: u32) -> Self {
        Self { seed, land: NEWEST }
    }
}

/// The next land from `seed` on that has all the story needs: a village at
/// every stop nearby, a viaduct to mend and a tunnel to dig free, and a
/// village straight in the north.
pub fn for_story(seed: u32) -> Origin {
    let fits = |of: &Origin| {
        let lines = Lines::new(*of);
        let [x, _, z] = stop(*of, 0, 0).pos;
        // Check the well, the station and both approaches before planning bridges.
        if [(0, 0), (0, line::PASS), (-24, line::PASS), (32, line::PASS)].iter()
            .any(|&(dx, dz)| region(of.seed, x + dx, z + dz) == Region::Desert) {
            return false;
        }
        let (gone, buried) = lines.broken();
        gone > 10 && buried > 8 && stop(*of, 0, 0).village.is_some_and(|v| houses(&v).count() >= 4) && (0..=line::NEAR).all(|k| stop(*of, 0, k).village.is_some())
            && lines.home().zip(lines.north()).is_some_and(|(home, north)| (home[0] - north.pos[0]).abs() < line::HOP / 2)
    };
    let from = |i: u32| Origin { seed: seed.wrapping_add(i), land: EIKDAL };
    (0..400).map(from).find(fits).unwrap_or(Origin { seed: 44, land: EIKDAL })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Meadow,
    Forest,
    Desert,
    Mountains,
    /// Snow the whole year and pines.
    North,
}

#[derive(Clone, Copy)]
pub struct Column {
    /// The highest block of the ground.
    pub height: i32,
    pub region: Region,
    /// Trees per hundred places of four by four blocks.
    trees: f32,
    /// How far the column belongs to the mountains.
    rock: f32,
    /// The same for a volcano.
    fire: f32,
}

pub fn mix(mut x: u32) -> u32 {
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x = (x ^ (x >> 15)).wrapping_mul(0x8461_96A5);
    x ^ (x >> 16)
}

/// A number for a place that has nothing to do with those around it.
pub fn dice(seed: u32, x: i32, z: i32, what: u32) -> u32 {
    mix(mix((x as u32).wrapping_mul(0x9E37_79B1) ^ seed).wrapping_add((z as u32).wrapping_mul(0x85EB_CA77)) ^ what.wrapping_mul(0xC2B2_AE3D))
}

pub fn unit(n: u32) -> f32 {
    (n >> 8) as f32 / 16_777_216.0
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The land before anybody built on it.
fn wild(seed: u32, wx: i32, wz: i32) -> Column {
    // Every field looks at another part of the noise.
    let at = |k: u32, scale: f32| {
        let n = mix(seed ^ k.wrapping_mul(0x9E37_79B9));
        (wx as f32 * scale + (n & 1023) as f32 + 0.37, wz as f32 * scale + (n >> 10 & 1023) as f32 + 0.71)
    };
    let noise = |k, scale| {
        let (x, z) = at(k, scale);
        noise2d(x, z)
    };
    let layers = |k, scale, n| {
        let (x, z) = at(k, scale);
        fbm2d(x, z, n, 0.5)
    };
    let fray = noise(9, 0.03) * 0.05;
    let heat = noise(1, 0.0021) + fray;
    let rain = noise(2, 0.0025) - fray;
    let rock = smooth(0.18, 0.58, noise(3, 0.0023) + fray);
    let desert = smooth(0.16, 0.34, heat) * smooth(-0.28, -0.06, 0.12 - rain) * (1.0 - rock);
    let north = smooth(0.24, 0.32, -heat);

    let mut height = 69.0 + layers(4, 0.0019, 3) * 13.0 + layers(5, 0.012, 4) * (7.5 - desert * 3.0);
    if rock > 0.0 {
        let (x, z) = at(6, 0.0085);
        let sharp = 1.0 - (noise2d(x, z) * 0.75 + noise2d(x * 2.1 + 40.0, z * 2.1) * 0.25).abs();
        height += rock * (8.0 + sharp * sharp * 62.0 + layers(7, 0.045, 2) * 7.0 * rock);
    }
    if desert > 0.0 {
        let crest = 1.0 - noise(8, 0.021).abs();
        height += desert * (3.0 + crest * crest * 7.0);
    }
    let stream = river::stream(seed, wx, wz).abs();
    let bank = smooth(0.030, 0.105 + rock * 0.05, stream);
    let bed = 58.5 + smooth(0.0, 0.034, stream) * 5.0;
    if bank < 1.0 && height > bed {
        height = bed + (height - bed) * bank;
    }
    let region = if rock > 0.5 {
        Region::Mountains
    } else if north > 0.5 {
        Region::North
    } else if desert > 0.5 {
        Region::Desert
    } else if rain > 0.05 {
        Region::Forest
    } else {
        Region::Meadow
    };
    let trees = match region {
        Region::Meadow => 5.0 + smooth(-0.2, 0.05, rain) * 12.0,
        Region::Forest => 40.0 + smooth(0.05, 0.4, rain) * 32.0,
        Region::Desert => 7.0,
        Region::Mountains => 30.0 * (1.0 - smooth(86.0, 104.0, height)),
        Region::North => 12.0 + smooth(-0.3, 0.3, rain) * 40.0,
    };
    Column { height: (height + 0.5).clamp(36.0, 168.0) as i32, region, trees, rock, fire: 0.0 }
}

/// The ground of a column. `site` is the one of `near` for this place, and
/// `bed` the railway beside it.
pub fn column(seed: u32, x: i32, z: i32, site: Option<&Site>, bed: Option<Bed>) -> Column {
    let mut c = wild(seed, x, z);
    if let Some(site) = site {
        let k = site.reach(x, z);
        if k > 0.0 {
            let flat = c.height as f32 + (site.pos[1] - c.height) as f32 * k;
            c.height = (flat + 0.5) as i32;
            c.trees *= (1.0 - k * 1.5).max(0.0);
        }
    }
    if let Some(bed) = bed {
        bed.shape(&mut c);
    }
    c
}

impl Lines {
    pub fn height(&self, x: i32, z: i32) -> i32 {
        self.column(x, z, self.near(x, z).as_ref()).height
    }

    /// The ground with everything people and mountains of fire did to it.
    /// They keep away from each other.
    fn column(&self, x: i32, z: i32, site: Option<&Site>) -> Column {
        let mut c = column(self.of.seed, x, z, site, self.bed(x, z));
        if let Some(volcano) = self.volcano(x, z) {
            volcano.shape(x, z, &mut c);
        }
        if let Some(cove) = self.cove() {
            cove.shape(x, z, &mut c);
        }
        self.cities.iter().for_each(|city| city.shape(x, z, self.bed(x, z), &mut c));
        self.ford.iter().for_each(|ford| ford.shape(x, z, &mut c));
        c
    }

    /// The land of the first versions, which has nothing but the lake.
    pub fn first_ground(&self, x: i32, z: i32) -> i32 {
        let height = crate::world::terrain_height(x, z, self.of.seed);
        let Some(cove) = self.cove() else { return height };
        let mut c = Column { height, region: Region::Meadow, trees: 0.0, rock: 0.0, fire: 0.0 };
        cove.shape(x, z, &mut c);
        c.height
    }

    /// Put the lake into a chunk of the first land.
    pub fn first_lake(&self, x0: i32, z0: i32, chunk: &mut Chunk) {
        self.wayside().build(self, [x0 >> 4, z0 >> 4], &|x, z| self.first_ground(x, z), chunk);
        if let Some(cove) = self.cove() {
            cove.build(x0, z0, &|x, z| self.first_ground(x, z), chunk);
        }
    }

    /// The ground without villages, for whoever looks for a place.
    #[allow(dead_code)] // Tests and tours ask it.
    pub fn open(&self, x: i32, z: i32) -> Column {
        self.column(x, z, None)
    }
}

/// What kind of land a place belongs to.
pub fn region(seed: u32, x: i32, z: i32) -> Region {
    wild(seed, x, z).region
}

/// A good place to begin: dry and not far from a village.
pub fn start(lines: &Lines) -> (i32, i32) {
    let Some(site) = line::first(lines.of).filter(|_| lines.of.land >= line::SINCE) else { return beside_a_village(lines.of) };
    // On the side of the station, with the train in view.
    let spots = [(21, 21), (-21, 21), (24, 12), (-24, 12), (12, 24), (0, 26)];
    let dry = |(dx, dz): &(i32, i32)| lines.height(site.pos[0] + dx, site.pos[2] + dz) == site.pos[1];
    let (dx, dz) = spots.into_iter().find(dry).unwrap_or((0, 26));
    (site.pos[0] + dx, site.pos[2] + dz)
}

fn beside_a_village(o: Origin) -> (i32, i32) {
    let seed = o.seed;
    for ring in 0i32..8 {
        for rz in -ring..=ring {
            for rx in -ring..=ring {
                if rx.abs().max(rz.abs()) != ring {
                    continue;
                }
                let Some(site) = places::site(o, rx, rz).filter(|s| s.kind == Kind::Village) else { continue };
                // Around the village, where nothing hides it.
                for turn in 0..12 {
                    let (s, c) = sin_cos(turn as f32 * 0.5236);
                    let (x, z) = (site.pos[0] + (s * 36.0) as i32, site.pos[2] + (c * 36.0) as i32);
                    let ground = column(seed, x, z, Some(&site), None);
                    if ground.height > SEA_LEVEL + 1 && (ground.height - site.pos[1]).abs() < 5 && ground.trees < 45.0 {
                        return (x, z);
                    }
                }
            }
        }
    }
    (0, 0)
}

/// Columns around the chunk that reach into it with a tree.
const MARGIN: i32 = 3;
const WIDE: i32 = 16 + 2 * MARGIN;

pub fn fill(lines: &Lines, cx: i32, cz: i32, shallow: bool, chunk: &mut Chunk) {
    let seed = lines.of.seed;
    let (x0, z0) = (cx * 16, cz * 16);
    // Sites keep away from the borders of their regions, which are borders
    // of chunks too.
    let site = lines.near(x0, z0);
    let columns: alloc::vec::Vec<Column> = (0..WIDE * WIDE)
        .map(|i| {
            let (x, z) = (x0 - MARGIN + i % WIDE, z0 - MARGIN + i / WIDE);
            lines.column(x, z, site.as_ref())
        })
        .collect();
    let at = |lx: i32, lz: i32| &columns[((lz + MARGIN) * WIDE + lx + MARGIN) as usize];
    let near = |v: i32| (-MARGIN..16 + MARGIN).contains(&v);
    let height = |x: i32, z: i32| if near(x - x0) && near(z - z0) { at(x - x0, z - z0).height } else { lines.height(x, z) };
    let closes = !shallow && lines.closes(cx, cz);
    for lz in 0..16 {
        for lx in 0..16 {
            let around = [at(lx - 1, lz), at(lx + 1, lz), at(lx, lz - 1), at(lx, lz + 1)];
            let steep = around.iter().map(|c| (c.height - at(lx, lz).height).abs()).max().unwrap_or(0);
            let (x, z, cell) = (x0 + lx, z0 + lz, (lx as usize, lz as usize));
            let volcano = lines.volcano(x, z);
            let roof = match volcano {
                Some(v) if v.tight(x, z) => 0,
                // No shaft of the limestone opens in its slopes.
                Some(v) if lines.of.land >= karst::SINCE && v.far(x, z) < volcano::FOOT as f32 + 8.0 => v.pos[1] - 26,
                _ => i32::MAX,
            };
            let lid = if closes { dell::lid(lines.of, [x, z], &height).unwrap_or(i32::MAX) } else { i32::MAX };
            let caves = Caves { roof: roof.min(lid.saturating_sub(1)), lava: lines.of.land >= volcano::SINCE };
            ground(lines.of, x, z, at(lx, lz), steep, site.as_ref(), lines.bed(x, z), shallow, caves, chunk, cell);
            if lines.of.land >= karst::SINCE && !shallow {
                karst::dress(seed, x, z, at(lx, lz), chunk, cell);
            }
            if let Some(volcano) = volcano {
                volcano.melt(x, z, at(lx, lz).height, shallow, chunk, cell);
            }
        }
    }
    if lines.of.land >= karst::SINCE && !shallow {
        karst::furnish(lines, x0, z0, chunk);
    }
    lines.outcrop(x0, z0, chunk);
    chunk.ground = Some(core::array::from_fn(|i| at(i as i32 % 16, i as i32 / 16).height as i16));
    if lines.of.land >= karst::SINCE && !shallow {
        for (lx, lz) in (0..256).map(|i| (i % 16, i / 16)) {
            let h = at(lx, lz).height;
            if h > SEA_LEVEL + 2 && !block::is_solid(chunk.get(lx as usize, h as usize, lz as usize)) && dell::soft(lines.of, [x0 + lx, z0 + lz], &height) {
                chunk.soften(lx as usize, lz as usize);
            }
        }
    }
    plant(lines.of, x0, z0, &|x, z| *at(x, z), site.as_ref(), chunk);
    if let Some(site) = &site {
        chunk.survey();
        places::build(lines.of.land, site, x0, z0, chunk);
        chunk.keep_walls();
    }
    lines.build(x0, z0, &|x, z| at(x - x0, z - z0).height, chunk);
    if lines.of.land >= flora::SINCE {
        bloom(seed, [cx, cz], &|lx, lz| *at(lx, lz), chunk);
    }
    lines.wayside().build(lines, [cx, cz], &|x, z| at(x - x0, z - z0).height, chunk);
    if let Some(cove) = lines.cove() {
        cove.build(x0, z0, &|x, z| at(x - x0, z - z0).height, chunk);
    }
    lines.cities.iter().for_each(|city| city.build(x0, z0, &|x, z| (at(x - x0, z - z0).height, lines.bed(x, z)), chunk));
    lines.ford.iter().for_each(|ford| ford.build(x0, z0, &|x, z| at(x - x0, z - z0).height, chunk));
}

/// How high caves may reach in a column, and whether lava stands in them.
#[derive(Clone, Copy)]
struct Caves {
    roof: i32,
    lava: bool,
}

fn ground(o: Origin, x: i32, z: i32, c: &Column, steep: i32, site: Option<&Site>, bed: Option<Bed>, shallow: bool, caves: Caves, chunk: &mut Chunk, (lx, lz): (usize, usize)) {
    let (h, seed) = (c.height, o.seed);
    let speck = unit(dice(seed, x, z, 1)) * 5.0;
    let patch = noise2d(x as f32 * 0.06, z as f32 * 0.06);
    let bare = c.rock > 0.3 && (steep >= 3 || h as f32 > 98.0 + speck + patch * 5.0);
    // What lies on top, below it and how deep.
    let (top, under, depth) = if let Some(ash) = volcano::slope(c.fire, speck * 0.2, patch) {
        ash
    } else if h <= SEA_LEVEL + 1 && c.rock < 0.8 {
        // River beds and shores.
        if patch > 0.55 && h < SEA_LEVEL - 1 { (block::CLAY, block::CLAY, 3) } else if c.region == Region::North || patch < -0.5 { (block::GRAVEL, block::GRAVEL, 3) } else { (block::SAND, block::SAND, 4) }
    } else if c.rock > 0.3 && h as f32 > 116.0 + speck + patch * 4.0 && steep < 5 {
        (block::SNOW, block::STONE, 1)
    } else if bare {
        (if patch > 0.62 { block::GRAVEL } else { block::STONE }, block::STONE, 1)
    } else {
        match c.region {
            Region::Desert => (block::SAND, block::SAND, 4),
            Region::North => (block::SNOW, block::DIRT, 3),
            // Little soil on the slopes.
            _ if c.rock > 0.3 && steep >= 2 => (block::GRASS, block::STONE, 1),
            _ => (block::GRASS, block::DIRT, 4),
        }
    };
    chunk.set(lx, 0, lz, block::BEDROCK);
    let dry = h > SEA_LEVEL + 2;
    // Tunnels stay below water and below houses.
    let roof = match site {
        Some(s) if s.reach(x, z) > 0.0 => h - 9,
        _ if dry => h,
        _ => h - 6,
    };
    let roof = bed.and_then(|b| b.firm()).map_or(roof, |y| roof.min(y)).min(caves.roof);
    for y in if shallow { (h - 3).max(1) } else { 1 }..=h {
        if !shallow && y > 5 && y <= roof && hollow(o, x, y, z) {
            if caves.lava && y <= volcano::LAKE {
                chunk.set(lx, y as usize, lz, block::LAVA);
            }
            continue;
        }
        let id = if y == h {
            top
        } else if y > h - depth {
            under
        } else if c.region == Region::Desert && y > h - depth - 7 {
            block::SANDSTONE
        } else {
            ore(seed, x, y, z)
        };
        chunk.set(lx, y as usize, lz, id);
    }
    for y in h + 1..=SEA_LEVEL {
        chunk.set(lx, y as usize, lz, block::WATER);
    }
}

/// Whether there is a cave, in the way of each land.
fn hollow(o: Origin, x: i32, y: i32, z: i32) -> bool {
    if o.land >= karst::SINCE { karst::hollow(o.seed, x, y, z) } else { first_hollow(o.seed, x, y, z) }
}

/// Long tunnels where two fields are near zero, and halls deep down.
fn first_hollow(seed: u32, x: i32, y: i32, z: i32) -> bool {
    let shift = (seed & 0xFFF) as f32 * 0.37;
    let (x, y, z) = (x as f32 + shift, y as f32, z as f32 - shift);
    let a = noise3d(x * 0.021, y * 0.034, z * 0.021);
    if a.abs() < 0.075 && noise3d(x * 0.023 + 90.0, y * 0.036, z * 0.023 - 50.0).abs() < 0.095 {
        return true;
    }
    // Only where the first field is high, that keeps halls rare.
    y < 48.0 && a > 0.52 && noise3d(x * 0.05, y * 0.08 + 30.0, z * 0.05) > -0.25
}

/// Stone or what is in it, in small veins.
fn ore(seed: u32, x: i32, y: i32, z: i32) -> block::Id {
    let vein = dice(seed ^ (y >> 1) as u32, x >> 1, z >> 1, 2) % 2000;
    let id = match vein {
        0..=4 if y < 18 => block::DIAMOND_ORE,
        5..=13 if y < 36 => block::GOLD_ORE,
        14..=35 if y < 76 => block::IRON_ORE,
        36..=66 if y < 120 => block::COAL_ORE,
        67..=80 => block::GRAVEL,
        _ => return block::STONE,
    };
    if dice(seed ^ y as u32, x, z, 3) % 4 == 0 { block::STONE } else { id }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Growth {
    Oak,
    Pine,
    Cactus,
}

/// A tree of the untouched land.
#[derive(Clone, Copy, Debug)]
pub struct Tree {
    pub kind: Growth,
    /// The lowest block of the trunk.
    pub root: [i32; 3],
    /// Blocks of the trunk.
    pub tall: i32,
}

/// Blocks along the side of a square with one tree at most.
pub const PLOT: i32 = 4;

/// The spot in a square where a tree could be, and what decides about it.
fn spot(seed: u32, qx: i32, qz: i32) -> (i32, i32, u32) {
    let n = dice(seed, qx, qz, 4);
    (qx * PLOT + (n & 3) as i32, qz * PLOT + (n >> 2 & 3) as i32, n)
}

/// The tree of a square. `at` gives the columns of the land.
fn tree(o: Origin, (x, z, n): (i32, i32, u32), at: &dyn Fn(i32, i32) -> Column, site: Option<&Site>) -> Option<Tree> {
    let c = at(x, z);
    if unit(mix(n)) * 100.0 >= c.trees || c.height <= SEA_LEVEL + 1 || site.is_some_and(|s| s.reach(x, z) > 0.6) {
        return None;
    }
    // Neither over a hole nor on a cliff.
    if hollow(o, x, c.height, z) || hollow(o, x, c.height - 1, z) {
        return None;
    }
    if [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().any(|(dx, dz)| (at(x + dx, z + dz).height - c.height).abs() >= 3) {
        return None;
    }
    let size = (mix(n ^ 77) % 100) as i32;
    let (kind, tall) = match c.region {
        Region::Desert => (Growth::Cactus, 2 + size % 3),
        Region::North => (Growth::Pine, 6 + size % 4),
        Region::Mountains if size < 75 => (Growth::Pine, 5 + size % 4),
        Region::Forest if size < 18 => (Growth::Pine, 6 + size % 4),
        _ => (Growth::Oak, 4 + size % 3),
    };
    Some(Tree { kind, root: [x, c.height + 1, z], tall })
}

fn plant(o: Origin, x0: i32, z0: i32, at: &dyn Fn(i32, i32) -> Column, site: Option<&Site>, chunk: &mut Chunk) {
    let near = |v: i32| (-MARGIN..16 + MARGIN).contains(&v);
    let known = |x: i32, z: i32| at((x - x0).clamp(-MARGIN, 15 + MARGIN), (z - z0).clamp(-MARGIN, 15 + MARGIN));
    for qz in (z0 - MARGIN) >> 2..=(z0 + 15 + MARGIN) >> 2 {
        for qx in (x0 - MARGIN) >> 2..=(x0 + 15 + MARGIN) >> 2 {
            let spot = spot(o.seed, qx, qz);
            if !near(spot.0 - x0) || !near(spot.1 - z0) {
                continue;
            }
            let Some(tree) = tree(o, spot, &known, site) else { continue };
            let [x, y, z] = tree.root;
            let base = [x - x0, y, z - z0];
            match tree.kind {
                Growth::Cactus => cactus(chunk, base, tree.tall),
                Growth::Pine => pine(chunk, base, tree.tall),
                Growth::Oak => oak(chunk, base, tree.tall),
            }
        }
    }
}

/// Flowers on open ground, and a nest at one of the oaks.
fn bloom(seed: u32, [cx, cz]: [i32; 2], at: &dyn Fn(i32, i32) -> Column, chunk: &mut Chunk) {
    let mut nest = None;
    for (lx, lz) in (0..16).flat_map(|lx| (0..16).map(move |lz| (lx, lz))) {
        let (x, z, c) = (cx * 16 + lx, cz * 16 + lz, at(lx, lz));
        let get = |[x, y, z]: [i32; 3]| if (0..16).contains(&x) && (0..16).contains(&z) { chunk.get(x as usize, y as usize, z as usize) } else { block::STONE };
        let above = get([lx, c.height + 1, lz]);
        if above == block::WOOD_LOG && nest.is_none() && flora::homely(seed, cx, cz) {
            nest = flora::perch(&get, [lx, c.height + 1, lz], dice(seed, x, z, 66));
        }
        if above == block::AIR && matches!(get([lx, c.height, lz]), block::GRASS | block::SNOW) && flora::grows(seed, x, z, c.region) {
            chunk.set(lx as usize, c.height as usize + 1, lz as usize, flora::kind(seed, x, z, c.region, c.height));
        }
    }
    if let Some([x, y, z]) = nest {
        chunk.set(x as usize, y as usize, z as usize, block::NEST + block::COMBS as block::Id);
        chunk.nest = Some([cx * 16 + x, y, cz * 16 + z]);
    }
}

/// The land seen from afar. Remembers the places people built, which are
/// the slowest to find.
pub struct Map {
    lines: Lines,
    sites: core::cell::RefCell<alloc::collections::BTreeMap<(i32, i32), Option<Site>>>,
}

impl Map {
    /// The land with the still lake where a world has it.
    pub fn new(o: Origin, lake: Option<[i32; 3]>) -> Self {
        Self { lines: Lines::with_lake(o, lake), sites: Default::default() }
    }

    pub fn near(&self, x: i32, z: i32) -> Option<Site> {
        *self.sites.borrow_mut().entry(places::square(x, z)).or_insert_with(|| near(self.lines.of, x, z))
    }

    fn column(&self, x: i32, z: i32) -> Column {
        self.lines.column(x, z, self.near(x, z).as_ref())
    }

    pub fn outlook(&self, x: i32, z: i32) -> Outlook {
        if self.lines.of.land == 0 {
            return first_outlook(self.lines.of.seed, x, z, self.lines.first_ground(x, z));
        }
        if let Some(volcano) = self.lines.volcano(x, z).filter(|v| v.far(x, z) < volcano::RIM as f32) {
            return Outlook { height: volcano.rests() as f32 + 1.0, ground: GLOW, kind: 0.0 };
        }
        outlook(self.lines.of.seed, x, z, &|x, z| self.column(x, z))
    }
}

/// Set a block of a plant if it is in the chunk and the place is free.
fn grow(chunk: &mut Chunk, [x, y, z]: [i32; 3], id: block::Id) {
    if (0..16).contains(&x) && (0..16).contains(&z) && (1..250).contains(&y) {
        let old = chunk.get(x as usize, y as usize, z as usize);
        if old == block::AIR || id == block::WOOD_LOG && block::is_leaves(old) {
            chunk.set(x as usize, y as usize, z as usize, id);
        }
    }
}

fn oak(chunk: &mut Chunk, [x, y, z]: [i32; 3], tall: i32) {
    for i in 0..tall {
        grow(chunk, [x, y + i, z], block::WOOD_LOG);
    }
    let top = y + tall - 1;
    for (dy, r) in [(-1, 2), (0, 2), (1, 2), (2, 1)] {
        for dz in -r..=r {
            for dx in -r..=r {
                // Round below and above.
                if r == 2 && dy != 0 && dx * dx == 4 && dz * dz == 4 {
                    continue;
                }
                grow(chunk, [x + dx, top + dy, z + dz], block::LEAVES);
            }
        }
    }
}

fn pine(chunk: &mut Chunk, [x, y, z]: [i32; 3], tall: i32) {
    for i in 0..tall {
        grow(chunk, [x, y + i, z], block::WOOD_LOG);
    }
    let top = y + tall;
    grow(chunk, [x, top, z], block::NEEDLES);
    grow(chunk, [x, top + 1, z], block::NEEDLES);
    // Skirts that get wider downwards, two blocks of trunk stay free.
    for i in 0..tall - 2 {
        let r: i32 = match i {
            0 => 1,
            _ if i % 2 == 0 => 1,
            _ if i < 3 => 2,
            _ => 3,
        };
        for dz in -r..=r {
            for dx in -r..=r {
                if dx.abs() + dz.abs() <= r + (r > 1) as i32 {
                    grow(chunk, [x + dx, top - 1 - i, z + dz], block::NEEDLES);
                }
            }
        }
    }
}

fn cactus(chunk: &mut Chunk, [x, y, z]: [i32; 3], tall: i32) {
    for i in 0..tall {
        grow(chunk, [x, y + i, z], block::CACTUS);
    }
}

const WATER: [f32; 3] = [0.02, 0.11, 0.14];
const GLOW: [f32; 3] = [0.95, 0.24, 0.04];
/// Height of a closed wood over the ground, in the outlook.
pub const CROWNS: f32 = 5.5;

/// A place seen from far away.
pub struct Outlook {
    pub height: f32,
    /// Colour of the ground in linear light, also under trees.
    pub ground: [f32; 3],
    /// 0 for ground, a half for leaves, 1 for water.
    pub kind: f32,
}

fn outlook(seed: u32, x: i32, z: i32, column: &dyn Fn(i32, i32) -> Column) -> Outlook {
    let c = column(x, z);
    if c.height < SEA_LEVEL {
        return Outlook { height: SEA_LEVEL as f32 + 0.9, ground: WATER, kind: 1.0 };
    }
    let h = c.height as f32;
    let slope = (column(x + 2, z).height - c.height).abs().max((column(x, z + 2).height - c.height).abs());
    let n = dice(seed, x, z, 20);
    let stone = [0.125, 0.132, 0.148];
    let (ground, wooded) = match c.region {
        _ if c.fire + unit(mix(n)) * 0.2 > 0.35 => ([0.035, 0.033, 0.036], false),
        _ if h <= SEA_LEVEL as f32 + 1.0 && c.rock < 0.8 => ([0.50, 0.37, 0.19], false),
        _ if c.rock > 0.3 && h > 118.0 && slope < 6 => ([0.58, 0.62, 0.69], false),
        _ if c.rock > 0.3 && (slope >= 5 || h > 100.0) => (stone, false),
        Region::Desert => ([0.50, 0.37, 0.19], false),
        Region::North => ([0.58, 0.62, 0.69], true),
        Region::Mountains => ([0.13, 0.27, 0.06], true),
        _ => ([0.13, 0.27, 0.06], true),
    };
    if wooded && unit(n) * 100.0 < c.trees * 1.3 {
        Outlook { height: h + 1.0 + CROWNS, ground, kind: 0.5 }
    } else {
        Outlook { height: h + 1.0, ground, kind: 0.0 }
    }
}

/// The same for the land of the first worlds.
fn first_outlook(seed: u32, x: i32, z: i32, h: i32) -> Outlook {
    match h - SEA_LEVEL {
        i32::MIN..=-1 => Outlook { height: SEA_LEVEL as f32 + 0.9, ground: [0.02, 0.11, 0.14], kind: 1.0 },
        0 => Outlook { height: h as f32 + 1.0, ground: [0.50, 0.37, 0.19], kind: 0.0 },
        _ if dice(seed, x, z, 20) % 100 < 26 => Outlook { height: h as f32 + 1.0 + CROWNS, ground: [0.13, 0.27, 0.06], kind: 0.5 },
        _ => Outlook { height: h as f32 + 1.0, ground: [0.13, 0.27, 0.06], kind: 0.0 },
    }
}
