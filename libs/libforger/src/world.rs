//! The cells of the world: chunks that are made from the seed or changed by
//! players, the lists of lamps, machines and others that rules look for, and the
//! state of snow, ice, waves and floods. Knows nothing about creatures, physics,
//! picture or network.

use crate::block;
use crate::noise::{fbm2d, noise2d, noise3d};
use crate::land;
use alloc::collections::BTreeMap;

#[path = "world/chunks.rs"]
pub mod chunks;
#[path = "world/cities.rs"]
pub mod cities;
#[path = "world/cover.rs"]
pub mod cover;
#[path = "world/dam.rs"]
pub mod dam;
#[path = "world/flood.rs"]
pub mod flood;
#[path = "world/ice.rs"]
pub mod ice;
#[path = "world/lay.rs"]
mod lay;
#[path = "world/load.rs"]
mod load;
#[path = "world/rain.rs"]
pub mod rain;
#[path = "world/sea.rs"]
pub mod sea;
#[path = "world/skyline.rs"]
pub mod skyline;

/// Blocks around a change below ground where the light of day changes too.
const GLOOM: i32 = 7;
/// Blocks to the north and south within which something shades the land from
/// the sun, one more than in `mesh/sunny.rs`.
const SHADE: i32 = 10;
const CHUNK_X: usize = 16;
pub const CHUNK_Y: usize = 256;
const CHUNK_Z: usize = 16;
const CHUNK_SIZE: usize = CHUNK_X * CHUNK_Y * CHUNK_Z;
pub const SEA_LEVEL: i32 = 64;
/// A chunk grows by this many layers.
const LAYERS: usize = 16;
/// Everything beside a column or a chunk.
const AROUND: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

pub fn terrain_height(wx: i32, wz: i32, seed: u32) -> i32 {
    let seed_fx = seed_offset(seed ^ 0xA511_E9B3, 4096.0);
    let seed_fz = seed_offset(seed ^ 0x63D8_35D7, 4096.0);
    let world_x = wx as f32;
    let world_z = wz as f32;

    let base_x = world_x * 0.0045 + seed_fx * 0.013;
    let base_z = world_z * 0.0045 - seed_fz * 0.011;
    let detail_x = world_x * 0.011 + seed_fx * 0.031;
    let detail_z = world_z * 0.011 - seed_fz * 0.027;
    let ridge_x = world_x * 0.007 + seed_fx * 0.019;
    let ridge_z = world_z * 0.007 + seed_fz * 0.017;
    let mask_x = world_x * 0.0026 - seed_fx * 0.007;
    let mask_z = world_z * 0.0026 + seed_fz * 0.009;

    let base = 60.0 + fbm2d(base_x, base_z, 5, 0.52) * 10.0;
    let rolling = fbm2d(detail_x, detail_z, 4, 0.55).max(-0.15) * 16.0;
    let ridge_base = (1.0 - noise2d(ridge_x, ridge_z).abs()).max(0.0);
    let ridge = ridge_base * ridge_base * ridge_base * 42.0;
    let mask_base = ((fbm2d(mask_x, mask_z, 3, 0.58) + 1.0) * 0.5).max(0.0);
    let mountain_mask = mask_base * mask_base;
    let plateau_base = noise2d(
        world_x * 0.0018 + seed_fx * 0.021,
        world_z * 0.0018 - seed_fz * 0.025,
    )
    .max(0.0);
    let plateau = plateau_base * plateau_base * 18.0;

    let mut height = base + rolling + ridge * mountain_mask + plateau;
    if height < 34.0 {
        height = 34.0;
    }
    if height > 148.0 {
        height = 148.0;
    }
    (height + 0.5) as i32
}

fn seed_offset(seed: u32, range: f32) -> f32 {
    let mixed = hash(seed);
    let unit = (mixed as f32) / (u32::MAX as f32);
    unit * range - range * 0.5
}

fn hash(mut x: u32) -> u32 {
    x = x.wrapping_mul(0x45d9f3b).wrapping_add(0x12345);
    x = ((x >> 16) ^ x).wrapping_mul(0x45d9f3b);
    x = ((x >> 16) ^ x).wrapping_mul(0x45d9f3b);
    (x >> 16) ^ x
}

#[inline]
fn chunk_coord(v: i32) -> i32 {
    if v < 0 {
        (v + 1) / 16 - 1
    } else {
        v / 16
    }
}

#[inline]
fn local_coord(v: i32) -> usize {
    (((v % 16) + 16) % 16) as usize
}

#[inline]
fn index(x: usize, y: usize, z: usize) -> usize {
    (y * CHUNK_Z + z) * CHUNK_X + x
}

/// Blocks below the land from where on limestone and moss belong to a cave.
const DEEP: i16 = 2;

pub struct Chunk {
    /// Layer by layer from below, only as high as there is something.
    blocks: alloc::vec::Vec<block::Id>,
    pub dirty: bool,
    pub max_y: usize,
    /// Highest cell of grown ground per column, as the land was made.
    natural: [u8; 256],
    /// Highest cell of sand that somebody or gravity moved, zero for none.
    poured: [u8; 256],
    /// Gravel below the rails of a bridge, zero for none. The land goes on
    /// below it.
    deck: [u8; 256],
    /// Holes that belong to the land and lead into no cave, a bit for each
    /// column.
    soft: [u16; 16],
    /// Height of the land per column as it was reckoned, before trees, houses
    /// and rails. Reckoning it again is slow.
    pub ground: Option<[i16; 256]>,
    /// Wild bees the land was made with.
    pub nest: Option<[i32; 3]>,
    /// Sunflowers stand here, or have.
    pub sunflowers: bool,
}

impl Chunk {
    pub fn new() -> Self {
        Chunk {
            blocks: alloc::vec::Vec::new(),
            dirty: true,
            max_y: 0,
            natural: [0; 256],
            poured: [0; 256],
            deck: [0; 256],
            soft: [0; 16],
            ground: None,
            nest: None,
            sunflowers: false,
        }
    }

    /// Remember the ground before anybody changes it.
    pub fn survey(&mut self) {
        for i in 0..256 {
            self.natural[i] = match self.natural[i] {
                BUILT => 0,
                SPANNED => self.ground.map_or(0, |land| self.surface_below(i, land[i].max(0) as usize)),
                _ => self.surface(i),
            };
        }
    }

    /// Walls of stone are no hills: whatever rose since the last survey was
    /// built, also for the surveys to come.
    pub fn keep_walls(&mut self) {
        for i in 0..256 {
            if self.surface(i) > self.natural[i] {
                self.natural[i] = BUILT;
            }
        }
    }

    /// The same for a column that is known to be built, even where the land was
    /// higher before.
    pub fn wall(&mut self, x: usize, z: usize) {
        self.natural[z * 16 + x] = BUILT;
    }

    /// The land goes on below a bridge above this column.
    pub fn span(&mut self, x: usize, z: usize) {
        self.natural[z * 16 + x] = SPANNED;
    }

    /// The land runs down into the hole of this column.
    pub fn soften(&mut self, x: usize, z: usize) {
        self.soft[z] |= 1 << x;
    }

    /// Rails run over a bridge above this column, on gravel in cell `y`.
    pub fn bear(&mut self, x: usize, y: i32, z: usize) {
        self.deck[z * 16 + x] = y as u8;
    }

    /// Look for loose sand on top of a column that has changed.
    #[inline]
    fn heap(&mut self, x: usize, z: usize) {
        let i = z * 16 + x;
        let natural = self.natural[i] as usize;
        let intact = (1..CHUNK_Y).contains(&natural) && block::is_solid(self.get(x, natural, z));
        let deck = self.deck[i] as usize;
        let lowest = if deck > 0 && self.get(x, deck, z) == block::GRAVEL {
            deck + 1
        } else if intact {
            natural + 1
        } else {
            1
        };
        let open = |id| matches!(id, block::AIR | block::WATER | block::LAVA) || block::is_slim(id);
        // Stop at the first floor, even after digging through the original
        // surface. Air above sand in a cave does not make it a heap up here.
        self.poured[i] = (lowest..=self.max_y)
            .rev()
            .find(|&y| {
                let id = self.get(x, y, z);
                !open(id) && id != block::WOOD_LOG && !block::is_leaves(id)
            })
            .filter(|&y| y < CHUNK_Y - 1 && crate::relief::pours(self.get(x, y, z)) && open(self.get(x, y + 1, z)))
            .map_or(0, |y| y as u8);
    }

    #[inline]
    fn surface(&self, i: usize) -> u8 {
        self.surface_below(i, self.max_y)
    }

    fn surface_below(&self, i: usize, top: usize) -> u8 {
        let y = crate::relief::surface((1..=top.min(self.max_y)).rev().map(|y| (y, self.get(i % 16, y, i / 16))));
        // The floor of a cave that is open to the sky is no part of the hill
        // around it, whose slopes would close the way in.
        let cave = matches!(self.get(i % 16, y as usize, i / 16), block::LIMESTONE | block::MOSS);
        let below = self.ground.as_ref().is_some_and(|land| (y as i16) + DEEP < land[i]);
        if cave && below && self.soft[i / 16] >> (i % 16) & 1 == 0 { 0 } else { y }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> block::Id {
        self.blocks.get(index(x, y, z)).copied().unwrap_or(block::AIR)
    }

    /// Sixteen cells along x, empty above everything.
    #[inline]
    pub fn row(&self, y: usize, z: usize) -> &[block::Id] {
        let at = index(0, y, z);
        self.blocks.get(at..at + CHUNK_X).unwrap_or(&[])
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, id: block::Id) {
        let at = index(x, y, z);
        if at >= self.blocks.len() {
            if id == block::AIR {
                return;
            }
            let size = ((y / LAYERS + 1) * LAYERS * CHUNK_X * CHUNK_Z).min(CHUNK_SIZE);
            self.blocks.reserve_exact(size - self.blocks.len());
            self.blocks.resize(size, block::AIR);
        }
        self.blocks[at] = id;
        self.sunflowers |= matches!(id, block::SUNFLOWER | block::SPROUT);
        if id != block::AIR && y > self.max_y {
            self.max_y = y;
        }
    }
}

/// Mark of a column with a building, higher than any land.
const BUILT: u8 = 255;
/// The same for one below a bridge.
const SPANNED: u8 = 254;

/// What the untouched land of a world is made from. Land of the same makes
/// is the same wherever it is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Made {
    pub seed: u32,
    pub land: u8,
    pub lake: Option<[i32; 3]>,
    /// Stands for the chunks without new flowers.
    pub trodden: u32,
}

impl Made {
    /// A world that is made so, still without any chunk. It has to be told
    /// which chunks go without new flowers before it makes them.
    pub fn again(&self) -> World {
        let mut world = World::with_land(self.seed, self.land);
        world.settle(self.lake, Default::default(), Default::default());
        world
    }
}

pub struct World {
    pub chunks: chunks::Chunks,
    pub seed: u32,
    /// How its land is made, see `land`.
    pub land: u8,
    /// Its railways.
    pub lines: land::Lines,
    /// Everything at the still lake is in flower.
    pub blooming: bool,
    /// Players begin near this place.
    pub start: (i32, i32),
    resident: alloc::vec::Vec<(i32, i32, i32)>,
    pub modifications: BTreeMap<(i32, i32, i32), block::Id>,
    /// Only freshly excavated cells. Water here belongs to the rain cycle
    /// until another edit takes the cell over, even with the same block.
    pub rain: rain::Rain,
    /// Changes not told to guests yet. Whoever hosts takes them out.
    pub journal: alloc::vec::Vec<([i32; 3], block::Id)>,
    pub hosting: bool,
    /// Places where the power has to look again.
    pub sparks: alloc::vec::Vec<[i32; 3]>,
    /// Doors on their way: cell, new state and seconds since.
    pub swinging: alloc::vec::Vec<([i32; 3], block::Id, f32)>,
    /// Cells below grown rock that no longer carry it.
    pub undermined: alloc::vec::Vec<[i32; 3]>,
    /// Cells beside furniture that no longer hold anything.
    pub loosened: alloc::vec::Vec<[i32; 3]>,
    /// Changes in lava or beside it, see `physics/lava.rs`.
    pub stirred: alloc::vec::Vec<[i32; 3]>,
    /// Heads of masts, and generators.
    pub poles: alloc::collections::BTreeSet<[i32; 3]>,
    /// Campfires in flames.
    pub hearths: alloc::collections::BTreeSet<[i32; 3]>,
    pub engines: alloc::collections::BTreeSet<[i32; 3]>,
    /// Wheels, belts and lifts, and the speed of those that run.
    pub machines: alloc::collections::BTreeSet<[i32; 3]>,
    pub running: BTreeMap<[i32; 3], f32>,
    /// Boilers of coal power stations.
    pub boilers: alloc::collections::BTreeSet<[i32; 3]>,
    /// Heads of overhead masts and the side of their arms, whether one was
    /// set or fell, substations, and the kilowatts trains take from each.
    pub gantries: BTreeMap<[i32; 3], u8>,
    pub rigged: bool,
    pub feeders: alloc::collections::BTreeSet<[i32; 3]>,
    pub traction: BTreeMap<[i32; 3], f32>,
    /// Cores of reactors, and lamps under power.
    pub cores: alloc::collections::BTreeSet<[i32; 3]>,
    pub lamps: alloc::collections::BTreeSet<[i32; 3]>,
    /// Middles of Tokamaks, stills, and the kilowatts their heaters want.
    pub rings: alloc::collections::BTreeSet<[i32; 3]>,
    pub stills: alloc::collections::BTreeSet<[i32; 3]>,
    pub draws: BTreeMap<[i32; 3], f32>,
    /// Kilowatts every turbine gives now.
    pub power: BTreeMap<[i32; 3], f32>,
    /// Villages with electricity, by their middle: the share they get.
    pub towns: BTreeMap<[i32; 3], f32>,
    /// Villages that have become towns, and the kilowatts they want on top.
    pub cities: BTreeMap<[i32; 3], f32>,
    /// Where cities are being built.
    pub sites: cities::Sites,
    /// Fields, wheat and saplings.
    pub plants: alloc::collections::BTreeSet<[i32; 3]>,
    /// Concrete that has not set yet.
    pub casts: alloc::collections::BTreeSet<[i32; 3]>,
    /// Hives and nests of bees.
    pub hives: alloc::collections::BTreeSet<[i32; 3]>,
    /// How far rivers and lakes stand above their usual level.
    pub rise: f32,
    /// Waves on them.
    pub sea: sea::Sea,
    /// Ice on them.
    pub ice: ice::Ice,
    skyline: skyline::Skyline,
    /// Helms of ships, and whether something has changed since they were looked at.
    pub helms: alloc::collections::BTreeSet<[i32; 3]>,
    pub hulls: bool,
    /// What is seen in the cells of ships at anchor, which ride the waves.
    pub moored: BTreeMap<[i32; 3], block::Id>,
    /// Torches that went out.
    pub snuffed: alloc::collections::BTreeSet<[i32; 3]>,
    /// Only what can be seen from afar: no caves, and nothing deep down. Places
    /// somebody has changed are always complete.
    pub shallow: bool,
    /// Snow on the roofs.
    pub cover: cover::Cover,
}

/// Most changes beside lava that wait for somebody to look at them.
const STIRRED: usize = 8192;

/// From this share on a village has light.
pub const ENOUGH: f32 = 0.6;

impl World {
    /// Whether the village at a place has electric light.
    pub fn lit(&self, site: [i32; 3]) -> bool {
        self.towns.get(&site).is_some_and(|share| *share >= ENOUGH)
    }

    /// A world with the land of the first versions.
    pub fn new(seed: u32) -> Self {
        Self::with_land(seed, 0)
    }

    pub fn with_land(seed: u32, land: u8) -> Self {
        let lines = land::Lines::new(land::Origin { seed, land });
        World {
            rise: 0.0,
            sea: Default::default(),
            ice: Default::default(),
            skyline: Default::default(),
            helms: Default::default(),
            hulls: false,
            moored: Default::default(),
            snuffed: Default::default(),
            shallow: false,
            cover: Default::default(),
            land,
            start: if land == 0 { (0, 0) } else { land::start(&lines) },
            lines,
            chunks: chunks::Chunks::new(),
            seed,
            resident: alloc::vec::Vec::new(),
            modifications: BTreeMap::new(),
            rain: Default::default(),
            journal: alloc::vec::Vec::new(),
            hosting: false,
            sparks: alloc::vec::Vec::new(),
            swinging: alloc::vec::Vec::new(),
            undermined: alloc::vec::Vec::new(),
            loosened: alloc::vec::Vec::new(),
            stirred: alloc::vec::Vec::new(),
            poles: Default::default(),
            engines: Default::default(),
            machines: Default::default(),
            running: Default::default(),
            boilers: Default::default(),
            gantries: Default::default(),
            rigged: false,
            feeders: Default::default(),
            traction: Default::default(),
            cores: Default::default(),
            lamps: Default::default(),
            rings: Default::default(),
            stills: Default::default(),
            draws: Default::default(),
            power: Default::default(),
            towns: Default::default(),
            cities: Default::default(),
            sites: Default::default(),
            hearths: Default::default(),
            plants: Default::default(),
            casts: Default::default(),
            hives: Default::default(),
            blooming: false,
        }
    }

    /// Put the still lake where this world has it, before any land is made.
    /// Chunks in `kept` stay as an older game made them, no new flowers come
    /// up in those that are `trodden`.
    pub fn settle(&mut self, lake: Option<[i32; 3]>, kept: land::kept::Kept, trodden: land::kept::Kept) {
        debug_assert!(self.chunks.is_empty());
        self.lines = land::Lines::with_lake(self.lines.of, lake);
        self.lines.kept = kept;
        self.lines.trodden = trodden;
    }

    /// What the untouched land is made from.
    pub fn made(&self) -> Made {
        Made { seed: self.seed, land: self.land, lake: self.lake(), trodden: self.lines.trodden.mark() }
    }

    /// Where the still lake is, for whoever makes the same world again.
    pub fn lake(&self) -> Option<[i32; 3]> {
        self.lines.cove().map(|c| c.pos)
    }

    #[inline]
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> block::Id {
        if y < 0 || y >= CHUNK_Y as i32 {
            return block::AIR;
        }
        let cx = chunk_coord(x);
        let cz = chunk_coord(z);
        match self.chunks.get(&(cx, cz)) {
            Some(chunk) => chunk.get(local_coord(x), y as usize, local_coord(z)),
            None => block::AIR,
        }
    }

    /// Highest cell of soft ground in a column: a heap of sand, or the ground as
    /// the land was made. Zero below buildings and outside of the chunks.
    #[inline]
    pub fn natural(&self, x: i32, z: i32) -> i32 {
        let i = local_coord(z) * 16 + local_coord(x);
        self.chunks.get(&(chunk_coord(x), chunk_coord(z))).map_or(0, |c| if c.poured[i] > 0 { c.poured[i] } else { c.natural[i] } as i32)
    }

    /// The gravel below the rails of a bridge, if a place is on it.
    #[inline]
    pub fn deck(&self, [x, y, z]: [i32; 3]) -> Option<i32> {
        let deck = self.chunks.get(&(chunk_coord(x), chunk_coord(z)))?.deck[local_coord(z) * 16 + local_coord(x)] as i32;
        (deck > 0 && y + 2 > deck && self.get_block(x, deck, z) == block::GRAVEL).then_some(deck)
    }

    /// Whether the top of a column is a heap of sand or the like.
    #[inline]
    pub fn is_poured(&self, x: i32, z: i32) -> bool {
        self.chunks.get(&(chunk_coord(x), chunk_coord(z))).is_some_and(|c| c.poured[local_coord(z) * 16 + local_coord(x)] > 0)
    }

    /// Highest cell of a column that is not empty, zero outside the chunks.
    /// Flowers do not count.
    #[inline]
    pub fn top(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.chunks.get(&(chunk_coord(x), chunk_coord(z))) else {
            return 0;
        };
        (0..=chunk.max_y)
            .rev()
            .find(|&y| {
                let id = chunk.get(local_coord(x), y, local_coord(z));
                id != block::AIR && !block::is_flower(id)
            })
            .unwrap_or(0) as i32
    }

    /// Pick the closest surface with headroom, preferring dry ground.
    /// Search only the preloaded spawn area. A submerged start needs a
    /// free surface so the player can swim towards land.
    pub fn spawn(&self) -> (f32, f32, f32) {
        let mut fallback = None;
        for r in 0i32..=24 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    let (x, z) = (self.start.0 + dx, self.start.1 + dz);
                    let Some(chunk) = self.chunks.get(&(chunk_coord(x), chunk_coord(z))) else {
                        continue;
                    };
                    for y in (0..=chunk.max_y).rev() {
                        let id = chunk.get(local_coord(x), y, local_coord(z));
                        if id == block::AIR || block::is_slim(id) {
                            continue;
                        }
                        let point = (x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5);
                        if !matches!(id, block::WATER | block::LAVA | block::WOOD_LOG | block::CACTUS) && !block::is_leaves(id) {
                            return point;
                        }
                        fallback.get_or_insert(point);
                        break;
                    }
                }
            }
        }
        fallback.unwrap_or((0.5, 80.0, 0.5))
    }

    /// Whether the land at a place is loaded.
    #[inline]
    pub fn known(&self, x: i32, z: i32) -> bool {
        self.chunks.contains_key(&(chunk_coord(x), chunk_coord(z)))
    }

    pub fn can_place(&self, x: i32, y: i32, z: i32) -> bool {
        (0..CHUNK_Y as i32).contains(&y)
            && self.known(x, z)
            && !self.keeps([x, y, z])
            && matches!(self.get_block(x, y, z), block::AIR | block::WATER | block::FLOWERS..=block::TANSY | block::LAVA)
    }

    /// Let everything at the still lake flower, or end it. Only the look of it.
    pub fn bloom_at_the_lake(&mut self, on: bool) {
        if core::mem::replace(&mut self.blooming, on) == on {
            return;
        }
        let Some([x, _, z]) = self.lines.cove().map(|c| c.pos) else { return };
        for key in (-4..=4).flat_map(|a| (-4..=4).map(move |b| (chunk_coord(x) + a, chunk_coord(z) + b))) {
            if let Some(chunk) = self.chunks.get_mut(&key) {
                chunk.dirty = true;
            }
        }
    }

    /// Whether a flower stands here on such a day.
    pub fn in_flower(&self, x: i32, z: i32) -> bool {
        self.blooming && self.lines.cove().is_some_and(|c| c.meadow(x, z))
    }

    /// A flower of the field that is picked or has grown again.
    fn regrows(&self, [x, y, z]: [i32; 3], id: block::Id) -> bool {
        let grows = |id| matches!(id, block::SUNFLOWER | block::SPROUT);
        grows(id) && grows(self.get_block(x, y, z))
    }

    /// Whether a place stays as the land made it, whoever comes.
    pub fn keeps(&self, at: [i32; 3]) -> bool {
        self.lines.cove().is_some_and(|c| c.keeps(at))
    }

    fn near_lava(&self, [x, y, z]: [i32; 3]) -> bool {
        let hot = [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
        hot.iter().any(|s| self.get_block(x + s[0], y + s[1], z + s[2]) == block::LAVA)
    }

    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: block::Id) {
        if y < 0 || y >= CHUNK_Y as i32 || self.keeps([x, y, z]) && !self.regrows([x, y, z], id) {
            return;
        }
        if block::is_electric(id) || block::is_electric(self.get_block(x, y, z)) || block::is_electric(*self.modifications.get(&(x, y, z)).unwrap_or(&block::AIR)) {
            self.sparks.push([x, y, z]);
        }
        let open = |id| block::set(id).filter(|s| matches!(s.item, block::DOOR | block::PADDOCK | block::CHEST)).map(|s| s.open);
        if let (Some(was), Some(is)) = (open(self.get_block(x, y, z)), open(id)) {
            if was != is && self.swinging.len() < 64 {
                self.swinging.retain(|s| s.0 != [x, y, z]);
                self.swinging.push(([x, y, z], id, 0.0));
            }
        }
        let ring = |id| matches!(id, block::HEART | block::HEART_ON | block::VESSEL | block::COIL);
        if ring(id) || ring(self.get_block(x, y, z)) {
            // The whole ring is one shape, also across the borders of chunks.
            self.reach(x, z, 4);
        }
        // Canopies and stair flights straddle the centre of a city plot.
        // Rebuild both halves after an edit, even across a chunk boundary.
        if let Some(city) = self.lines.cities.iter().find(|city| city.holds(x, z)) {
            // Each roof slope spans the two chunks on the same side of
            // the ridge. An edit above either eave invalidates both.
            let field = crate::land::city::FIELD;
            let (i,k) = ((x-city.corner[0]).div_euclid(field), (z-city.corner[1]).div_euclid(field));
            if let Some(h) = city.house(i,k).filter(|h| h.storeys <= 2) {
                if y >= city.lot(i,k) + h.top() {
                    if let Some(other) = self.chunks.get_mut(&(chunk_coord(x), chunk_coord(z) ^ 1)) {
                        other.dirty = true;
                    }
                }
            }
            self.reach(x, z, 3);
        } else if self.lines.ford.as_ref().is_some_and(|f| f.lives(x, z)) {
            self.reach(x, z, 3);
        }
        let tree = |id| block::is_leaves(id) || id == block::WOOD_LOG;
        if tree(id) || tree(self.get_block(x, y, z)) {
            // The boughs belong to the chunk with the trunk.
            self.reach(x, z, 4);
        }
        let held = block::is_solid(self.get_block(x, y, z)) || block::is_furniture(self.get_block(x, y, z));
        if held && !block::is_solid(id) {
            if block::is_solid(self.get_block(x, y + 1, z)) && !self.modifications.contains_key(&(x, y + 1, z)) {
                self.undermined.push([x, y, z]);
            }
            let sides = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
            if sides.iter().any(|s| block::is_furniture(self.get_block(x + s[0], y + s[1], z + s[2]))) || block::hangs(self.get_block(x, y - 1, z)) || block::is_flower(self.get_block(x, y + 1, z)) {
                self.loosened.push([x, y, z]);
            }
        }
        if self.stirred.len() < STIRRED && (id == block::LAVA || self.near_lava([x, y, z])) {
            self.stirred.push([x, y, z]);
        }
        let crown = block::is_leaves(id) || block::is_leaves(self.get_block(x, y, z));
        let lit = block::is_light_source(id) || block::is_light_source(self.get_block(x, y, z));
        let high = self.top(x, z);
        let cx = chunk_coord(x);
        let cz = chunk_coord(z);
        if let Some(chunk) = self.chunks.get_mut(&(cx, cz)) {
            chunk.set(local_coord(x), y as usize, local_coord(z), id);
            chunk.heap(local_coord(x), local_coord(z));
            chunk.dirty = true;
        }
        self.rain.forget([x, y, z], self.hosting);
        self.modifications.insert((x, y, z), id);
        self.note(([x, y, z], id));
        if self.hosting {
            self.journal.push(([x, y, z], id));
        }
        self.mark_neighbor_chunks_dirty(x, z);
        if crown || self.top(x, z) != high {
            self.shade(x, z);
        }
        // Light goes far through tunnels, and a new roof keeps it out.
        if y < self.top(x, z) || !self.is_solid(x, y - 1, z) {
            self.reach(x, z, GLOOM);
        }
        if lit {
            self.reach(x, z, block::FIRELIGHT);
        }
        if (SEA_LEVEL..=SEA_LEVEL + 1).contains(&y) {
            self.reroute(x, z);
        }
    }

    /// Move the doors on. A door that has arrived goes back into its chunk.
    pub fn swing(&mut self, dt: f32) {
        let mut arrived = alloc::vec::Vec::new();
        for (cell, _, since) in &mut self.swinging {
            let before = *since;
            *since += dt;
            if before < Self::SWING && *since >= Self::SWING {
                arrived.push(*cell);
            }
        }
        // The new mesh takes a moment.
        self.swinging.retain(|s| s.2 < Self::SWING + 0.12);
        for [x, _, z] in arrived {
            if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x), chunk_coord(z))) {
                chunk.dirty = true;
            }
        }
    }

    /// Seconds a door takes to open.
    pub const SWING: f32 = 0.42;

    /// Heads of masts in reach of a cell.
    pub fn masts_near(&self, cell: [i32; 3]) -> alloc::vec::Vec<[i32; 3]> {
        /// Blocks between two masts of a line.
        const SPAN: i32 = 24;
        let gap = |c: &[i32; 3]| (0..3).map(|i| (c[i] - cell[i]).pow(2)).sum::<i32>();
        let near = self.poles.range([cell[0] - SPAN, i32::MIN, i32::MIN]..=[cell[0] + SPAN, i32::MAX, i32::MAX]);
        near.filter(|c| **c != cell && gap(c) <= SPAN * SPAN).copied().collect()
    }

    /// Remember where masts and generators are.
    pub fn note(&mut self, (cell, id): ([i32; 3], block::Id)) {
        let pole = block::is_pole(id);
        if pole != self.poles.contains(&cell) {
            // The lines around it change as well.
            for [x, y, z] in self.masts_near(cell) {
                self.sparks.push([x, y, z]);
                if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x), chunk_coord(z))) {
                    chunk.dirty = true;
                }
            }
            if pole { self.poles.insert(cell) } else { self.poles.remove(&cell) };
        }
        if block::gantry(id) != self.gantries.get(&cell).copied() {
            self.rigged = true;
            // The wires around it change as well.
            let far = block::WIRE_SPAN;
            for [x, _, z] in self.gantries.range([cell[0] - far, i32::MIN, i32::MIN]..=[cell[0] + far, i32::MAX, i32::MAX]).map(|(c, _)| *c) {
                if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x), chunk_coord(z))) {
                    chunk.dirty |= (z - cell[2]).abs() <= far;
                }
            }
            match block::gantry(id) {
                Some(d) => self.gantries.insert(cell, d),
                None => self.gantries.remove(&cell),
            };
        }
        if block::item(id) == block::SUBSTATION {
            self.rigged |= self.feeders.insert(cell);
        } else {
            self.rigged |= self.feeders.remove(&cell);
        }
        if block::item(id) == block::GENERATOR { self.engines.insert(cell) } else { self.engines.remove(&cell) };
        if block::item(id) == block::BOILER { self.boilers.insert(cell) } else { self.boilers.remove(&cell) };
        if block::is_core(id) { self.cores.insert(cell) } else { self.cores.remove(&cell) };
        if block::item(id) == block::HEART { self.rings.insert(cell) } else { self.rings.remove(&cell) };
        self.hulls |= !self.helms.is_empty() || id == block::HELM;
        if id == block::HELM { self.helms.insert(cell) } else { self.helms.remove(&cell) };
        if id == block::TORCH_OUT { self.snuffed.insert(cell) } else { self.snuffed.remove(&cell) };
        if id == block::STILL { self.stills.insert(cell) } else { self.stills.remove(&cell) };
        if id == block::LAMP_ON { self.lamps.insert(cell) } else { self.lamps.remove(&cell) };
        if block::is_machine(id) { self.machines.insert(cell) } else { self.machines.remove(&cell) };
        if block::is_plant(id) || block::is_field(id) { self.plants.insert(cell) } else { self.plants.remove(&cell) };
        if block::item(id) == block::HIVE || block::combs(id).is_some() { self.hives.insert(cell) } else { self.hives.remove(&cell) };
        if id == block::CONCRETE_WET { self.casts.insert(cell) } else { self.casts.remove(&cell) };
        if matches!(block::logs(id), Some(block::Logs::Burning(_))) { self.hearths.insert(cell) } else { self.hearths.remove(&cell) };
    }

    /// Draw the chunks again that begin so many blocks around a column.
    fn reach(&mut self, x: i32, z: i32, far: i32) {
        for (dx, dz) in AROUND {
            if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x + dx * far), chunk_coord(z + dz * far))) {
                chunk.dirty = true;
            }
        }
    }

    /// Snow lasts where the sun does not come, see `mesh/sunny.rs`.
    fn shade(&mut self, x: i32, z: i32) {
        for (dx, dz) in [-1, 0, 1].into_iter().flat_map(|dx| [-SHADE, SHADE].map(|dz| (dx, dz))) {
            if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x + dx), chunk_coord(z + dz))) {
                chunk.dirty = true;
            }
        }
    }

    fn mark_neighbor_chunks_dirty(&mut self, x: i32, z: i32) {
        // Corners of the ground reach across the corners of chunks too.
        let own = (chunk_coord(x), chunk_coord(z));
        for (dx, dz) in AROUND {
            let key = (chunk_coord(x + dx), chunk_coord(z + dz));
            if key != own {
                if let Some(chunk) = self.chunks.get_mut(&key) {
                    chunk.dirty = true;
                }
            }
        }
    }

    #[inline]
    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        block::is_solid(self.get_block(x, y, z))
    }

    /// How the water of a river moves here. Old worlds have none.
    pub fn current(&self, x: i32, z: i32) -> crate::math::V3 {
        if self.land == 0 {
            return [0.0; 3];
        }
        // More water runs faster.
        crate::math::scale(land::river::current(self.seed, x, z), 1.0 + self.rise * 0.7)
    }

    /// Whether the ground around a column is there yet.
    #[inline]
    pub fn is_loaded(&self, x: i32, z: i32) -> bool {
        self.chunks.contains_key(&(chunk_coord(x), chunk_coord(z)))
    }

    /// An empty chunk for the column, to fill by hand.
    pub fn bare_chunk(&mut self, x: i32, z: i32) {
        let key = (chunk_coord(x), chunk_coord(z));
        if !self.chunks.contains_key(&key) {
            self.chunks.insert(key, Chunk::new());
        }
    }

    /// Highest block of the ground as it was made.
    pub fn height(&self, x: i32, z: i32) -> i32 {
        let known = self.chunks.get(&(chunk_coord(x), chunk_coord(z))).and_then(|c| c.ground.as_ref());
        match known {
            Some(ground) => ground[local_coord(z) * 16 + local_coord(x)] as i32,
            None if self.land == 0 => self.lines.first_ground(x, z),
            None => self.lines.height(x, z),
        }
    }

    /// The flower that would grow at a place.
    pub fn flower(&self, x: i32, z: i32) -> block::Id {
        let region = if self.land == 0 { land::Region::Meadow } else { land::region(self.seed, x, z) };
        land::flora::kind(self.seed, x, z, region, self.height(x, z))
    }

    /// The village around a place, if there is one in its part of the map.
    pub fn village(&self, x: i32, z: i32) -> Option<land::Site> {
        if self.land == 0 { None } else { self.site(x, z).filter(|s| s.kind == land::Kind::Village) }
    }

    /// Whatever people built in this part of the map.
    pub fn site(&self, x: i32, z: i32) -> Option<land::Site> {
        if self.land == 0 { None } else { self.lines.near(x, z) }
    }

    /// A chunk of the new land as nobody has touched it.
    pub fn untouched(&self, cx: i32, cz: i32) -> Chunk {
        let mut chunk = Chunk::new();
        land::fill(&self.lines, cx, cz, false, &mut chunk);
        chunk
    }

    pub fn generate_chunk(&mut self, cx: i32, cz: i32) {
        if self.chunks.contains_key(&(cx, cz)) {
            return;
        }
        let mut chunk = Chunk::new();
        if self.land > 0 {
            let shallow = self.shallow && !self.changed([cx * 16, cz * 16], 16);
            land::fill(&self.lines, cx, cz, shallow, &mut chunk);
            self.chunks.insert((cx, cz), chunk);
            self.resident.clear();
            self.dirty_borders(cx, cz);
        } else {
            self.first_land(cx, cz, chunk);
        }
        if let Some(chunk) = self.chunks.get_mut(&(cx, cz)) {
            chunk.survey();
        }
        self.apply_changes(cx, cz);
        self.know_lifts(cx, cz);
        if let Some(at) = self.chunks.get(&(cx, cz)).and_then(|c| c.nest) {
            if block::combs(self.get_block(at[0], at[1], at[2])).is_some() {
                self.hives.insert(at);
            }
        }
    }

    /// The land of the first versions. Worlds from then keep it, so this
    /// must never change but where they have their lake.
    fn first_land(&mut self, cx: i32, cz: i32, mut chunk: Chunk) {
        let cove = self.lines.cove();
        let firm = |x: i32, z: i32| cove.is_some_and(|c| c.firm(x, z));

        for lz in 0..CHUNK_Z {
            for lx in 0..CHUNK_X {
                let wx = cx * 16 + lx as i32;
                let wz = cz * 16 + lz as i32;

                let height = self.lines.first_ground(wx, wz);
                let roof = if firm(wx, wz) { height - 12 } else { height };

                // Bedrock
                chunk.set(lx, 0, lz, block::BEDROCK);

                // Stone fill
                for y in 1..height {
                    if y >= CHUNK_Y as i32 {
                        break;
                    }
                    chunk.set(lx, y as usize, lz, block::STONE);
                }

                // Top layers
                if height > SEA_LEVEL {
                    // Above sea level: dirt + grass
                    for dy in 1..=3 {
                        let y = height - dy;
                        if y >= 1 {
                            chunk.set(lx, y as usize, lz, block::DIRT);
                        }
                    }
                    if height < CHUNK_Y as i32 {
                        chunk.set(lx, height as usize, lz, block::GRASS);
                    }
                } else {
                    // At/below sea level: sand
                    for dy in 0..3 {
                        let y = height - dy;
                        if y >= 1 && (y as usize) < CHUNK_Y {
                            chunk.set(lx, y as usize, lz, block::SAND);
                        }
                    }
                }

                // Water fill
                for y in 1..=SEA_LEVEL {
                    if y as usize >= CHUNK_Y {
                        break;
                    }
                    if chunk.get(lx, y as usize, lz) == block::AIR {
                        chunk.set(lx, y as usize, lz, block::WATER);
                    }
                }

                // Caves
                for y in 5..roof {
                    if y as usize >= CHUNK_Y {
                        break;
                    }
                    let cave_val = noise3d(wx as f32 * 0.05, y as f32 * 0.05, wz as f32 * 0.05);
                    if cave_val > 0.55 {
                        chunk.set(lx, y as usize, lz, block::AIR);
                    }
                }

                // Ores
                for y in 1..height {
                    if y as usize >= CHUNK_Y {
                        break;
                    }
                    if chunk.get(lx, y as usize, lz) != block::STONE {
                        continue;
                    }
                    let h = hash(
                        (wx as u32).wrapping_mul(73856093)
                            ^ (y as u32).wrapping_mul(19349663)
                            ^ (wz as u32).wrapping_mul(83492791)
                            ^ self.seed,
                    ) % 1000;

                    if h < 3 && y < 16 {
                        chunk.set(lx, y as usize, lz, block::DIAMOND_ORE);
                    } else if h < 6 && y < 32 {
                        chunk.set(lx, y as usize, lz, block::GOLD_ORE);
                    } else if h < 15 && y < 64 {
                        chunk.set(lx, y as usize, lz, block::IRON_ORE);
                    } else if h < 25 && y < 80 {
                        chunk.set(lx, y as usize, lz, block::COAL_ORE);
                    }
                }
            }
        }

        self.chunks.insert((cx, cz), chunk);
        self.resident.clear();
        self.dirty_borders(cx, cz);

        // Tree pass (after chunk is inserted so we can read block data)
        let mut trees: alloc::vec::Vec<(usize, usize, i32, i32)> = alloc::vec::Vec::new();

        if let Some(chunk) = self.chunks.get(&(cx, cz)) {
            for lz in 2..14usize {
                for lx in 2..14usize {
                    let wx = cx * 16 + lx as i32;
                    let wz = cz * 16 + lz as i32;
                    let h = hash(
                        (wx as u32).wrapping_mul(48611)
                            ^ (wz as u32).wrapping_mul(95467)
                            ^ self.seed.wrapping_mul(31337),
                    );
                    if h % 100 >= 2 || firm(wx, wz) {
                        continue;
                    }

                    // Find grass block above sea level + 2
                    for y in ((SEA_LEVEL + 2) as usize..CHUNK_Y).rev() {
                        if chunk.get(lx, y, lz) == block::GRASS {
                            let trunk_h = 4 + (hash(h ^ y as u32) % 3) as i32;
                            trees.push((lx, lz, y as i32, trunk_h));
                            break;
                        }
                    }
                }
            }
        }

        for (lx, lz, ground_y, trunk_h) in trees {
            if let Some(chunk) = self.chunks.get_mut(&(cx, cz)) {
                // Trunk
                for y in (ground_y + 1)..=(ground_y + trunk_h) {
                    if (y as usize) < CHUNK_Y {
                        chunk.set(lx, y as usize, lz, block::WOOD_LOG);
                    }
                }

                let top = ground_y + trunk_h;

                // 5x5x3 leaf crown
                for dy in -1..=1i32 {
                    let ly = top + dy;
                    if ly < 0 || ly as usize >= CHUNK_Y {
                        continue;
                    }
                    for dz in -2..=2i32 {
                        for dx in -2..=2i32 {
                            let bx = lx as i32 + dx;
                            let bz = lz as i32 + dz;
                            if bx < 0 || bx >= 16 || bz < 0 || bz >= 16 {
                                continue;
                            }
                            if chunk.get(bx as usize, ly as usize, bz as usize) == block::AIR {
                                chunk.set(bx as usize, ly as usize, bz as usize, block::LEAVES);
                            }
                        }
                    }
                }

                // 3x3x1 cap
                let cap_y = top + 2;
                if cap_y >= 0 && (cap_y as usize) < CHUNK_Y {
                    for dz in -1..=1i32 {
                        for dx in -1..=1i32 {
                            let bx = lx as i32 + dx;
                            let bz = lz as i32 + dz;
                            if bx < 0 || bx >= 16 || bz < 0 || bz >= 16 {
                                continue;
                            }
                            if chunk.get(bx as usize, cap_y as usize, bz as usize) == block::AIR {
                                chunk.set(bx as usize, cap_y as usize, bz as usize, block::LEAVES);
                            }
                        }
                    }
                }
            }
        }
        if let Some(chunk) = self.chunks.get_mut(&(cx, cz)) {
            self.lines.first_lake(cx * 16, cz * 16, chunk);
        }
    }

    /// Put what players changed into a chunk made anew.
    /// Changes in a square of the land.
    pub fn changes(&self, [x0, z0]: [i32; 2], side: i32) -> impl Iterator<Item = ([i32; 3], block::Id)> + '_ {
        let all = self.modifications.range((x0, 0, i32::MIN)..=(x0 + side - 1, CHUNK_Y as i32, i32::MAX));
        all.filter(move |((_, _, z), _)| (z0..z0 + side).contains(z)).map(|(&(x, y, z), &id)| ([x, y, z], id))
    }

    fn changed(&self, from: [i32; 2], side: i32) -> bool {
        self.changes(from, side).next().is_some()
    }

    fn apply_changes(&mut self, cx: i32, cz: i32) {
        if let Some(chunk) = self.chunks.get_mut(&(cx, cz)) {
            let x0 = cx * 16;
            let z0 = cz * 16;
            let x1 = x0 + 15;
            let z1 = z0 + 15;
            let region = (x0, 0, i32::MIN)..=(x1, CHUNK_Y as i32, i32::MAX);
            let mut touched = [false; 256];
            for (&(mx, my, mz), &block_id) in self.modifications.range(region) {
                if mz < z0 || mz > z1 {
                    continue;
                }
                if my < 0 || my >= CHUNK_Y as i32 {
                    continue;
                }
                self.rain.wake([mx, my, mz]);
                chunk.set(local_coord(mx), my as usize, local_coord(mz), block_id);
                touched[local_coord(mz) * 16 + local_coord(mx)] = true;
            }
            (0..256).filter(|&i| touched[i]).for_each(|i| chunk.heap(i % 16, i / 16));
        }
        // A saved opening may expose lava in the next chunk. Look at the
        // edits on both sides after the blocks are in place, in either load order.
        let edits = self.changes([cx * 16 - 1, cz * 16 - 1], 18);
        let openings = edits.filter(|&([x, y, z], id)| id == block::AIR && (0..CHUNK_Y as i32).contains(&y) && self.is_loaded(x, z))
            .map(|(cell, _)| cell).filter(|&cell| self.near_lava(cell));
        let wake: alloc::vec::Vec<_> = openings.take(STIRRED.saturating_sub(self.stirred.len())).collect();
        self.stirred.extend(wake);
    }

    fn dirty_borders(&mut self, cx: i32, cz: i32) {
        for key in AROUND.map(|(x, z)| (cx + x, cz + z)) {
            if let Some(chunk) = self.chunks.get_mut(&key) {
                chunk.dirty = true;
            }
        }
    }

    /// Keep the land around some places: x, z and a radius in chunks. What
    /// lies more than a chunk further out is forgotten, edits live outside of
    /// the cache. The ground below a place comes at once, everything else
    /// `budget` chunks at a time, nearest first, so that walking never stops
    /// the picture.
    pub fn stream_around(&mut self, places: &[(i32, i32, i32)], budget: usize, evict: impl FnMut(i32, i32)) {
        let mut left = budget;
        self.stream_while(places, evict, || {
            left = left.wrapping_sub(1);
            left != usize::MAX
        });
    }

    /// Load the land around some places, the nearest first, as long as there
    /// is `time` for one more chunk.
    pub fn stream_while(&mut self, places: &[(i32, i32, i32)], mut evict: impl FnMut(i32, i32), mut time: impl FnMut() -> bool) {
        let centers: alloc::vec::Vec<_> = places.iter().map(|&(x, z, r)| (chunk_coord(x), chunk_coord(z), r)).collect();
        if self.resident == centers {
            return;
        }
        let far = |(x, z): (i32, i32), c: &(i32, i32, i32)| (x - c.0).abs().max((z - c.1).abs());
        let mut expired = alloc::vec::Vec::new();
        self.chunks.retain(|&key, _| {
            let keep = centers.iter().any(|c| far(key, c) <= c.2 + 1);
            if !keep {
                expired.push(key);
            }
            keep
        });
        for (x, z) in expired {
            self.rain.unload((x, z));
            self.forget_lifts(x, z);
            evict(x, z);
            self.dirty_borders(x, z);
        }
        let mut missing = alloc::vec::Vec::new();
        for c in &centers {
            for z in -c.2..=c.2 {
                for x in -c.2..=c.2 {
                    let key = (c.0 + x, c.1 + z);
                    if !self.chunks.contains_key(&key) {
                        missing.push((x * x + z * z, key));
                    }
                }
            }
        }
        missing.sort_unstable();
        missing.dedup();
        let mut done = true;
        for (distance, (x, z)) in missing {
            if distance > 2 {
                if !time() {
                    done = false;
                    break;
                }
            }
            self.generate_chunk(x, z);
        }
        if done {
            self.resident = centers;
        }
    }

    /// All neighbours are there, so the borders of a mesh are final.
    pub fn enclosed(&self, cx: i32, cz: i32) -> bool {
        AROUND.iter().all(|(x, z)| self.chunks.contains_key(&(cx + x, cz + z)))
    }

    /// Load the land where players begin.
    pub fn load_start(&mut self) {
        self.ensure_chunks_around(self.start.0, self.start.1, 2);
    }

    pub fn ensure_chunks_around(&mut self, px: i32, pz: i32, radius: i32) {
        let cx = chunk_coord(px);
        let cz = chunk_coord(pz);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                self.generate_chunk(cx + dx, cz + dz);
            }
        }
    }
}
