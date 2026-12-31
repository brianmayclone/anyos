//! What grows: wheat on a field, saplings, and grass and woods that spread by
//! themselves. Plants need warmth, light and water, as outside of a game.

use alloc::vec::Vec;

use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

#[path = "plants/glass.rs"]
pub mod glass;
#[path = "plants/bees.rs"]
pub mod bees;
#[path = "plants/swarm.rs"]
pub mod swarm;
#[path = "plants/trees.rs"]
pub mod trees;

use trees::Trees;

/// Seconds between two looks at all plants. Several change at once then,
/// which spares the picture.
const TICK: f32 = 3.0;
/// Seconds for one stage of wheat and of a sapling in the best conditions.
pub const WHEAT: f32 = 70.0;
pub const SAPLING: f32 = 200.0;
/// How far water goes through the ground of a field.
const REACH: i32 = 4;
/// More plants than this do not come by themselves.
const WILD: usize = 240;

/// How often a bare place in reach gets a flower by itself, and how many may
/// stand around it already.
const BLOOMS: f32 = 0.04;
const CLOSE: usize = 5;
/// So many insects a swarm gives in so many seconds.
const GIVES: u8 = 3;
const RECOVERS: f32 = 120.0;

/// What plants feel of the weather.
#[derive(Clone, Copy, Debug)]
pub struct Climate {
    /// 0 to 4, begins with spring.
    pub season: f32,
    /// 1 in deep winter.
    pub cold: f32,
    pub rain: f32,
}

impl Climate {
    /// 0 when nothing grows, 1 in the best time.
    pub fn warmth(&self) -> f32 {
        let of = [0.85, 1.0, 0.6, 0.15];
        let (i, part) = (self.season as usize % 4, self.season - self.season as usize as f32);
        // From the middle of one season to the middle of the next.
        let (a, b, k) = if part < 0.5 { (of[(i + 3) % 4], of[i], part + 0.5) } else { (of[i], of[(i + 1) % 4], part - 0.5) };
        ((a + (b - a) * k) * (1.0 - self.cold)).max(0.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// It has lost its ground.
    Withers(Cell),
}

pub struct Plants {
    pub trees: Trees,
    pub bees: bees::Bees,
    /// Swarms somebody has caught from: how many, and how long they are
    /// fewer yet.
    caught: Vec<(u32, u8, f32)>,
    wait: f32,
    random: Random,
}

impl Plants {
    pub fn new(seed: u32) -> Self {
        Self { trees: Trees::default(), bees: bees::Bees::new(seed), caught: Vec::new(), wait: TICK, random: Random(seed ^ 0x67A5_5EED) }
    }

    /// `near` are places of people, around them wild plants spread. `stands`
    /// tells whether somebody is in a cell.
    pub fn step(&mut self, world: &mut World, climate: Climate, near: &[V3], stands: impl Fn(Cell) -> bool, dt: f32) -> Vec<Sign> {
        self.trees.step(world, stands, dt);
        self.caught.iter_mut().for_each(|c| c.2 -= dt);
        self.caught.retain(|c| c.2 > 0.0);
        self.wait -= dt;
        if self.wait > 0.0 {
            return Vec::new();
        }
        self.wait += TICK;
        let mut signs = Vec::new();
        let all: Vec<Cell> = world.plants.iter().filter(|c| world.is_loaded(c[0], c[2])).copied().collect();
        let mut houses = glass::Houses::default();
        let outside = climate.warmth();
        for at in all {
            let [x, y, z] = at;
            let id = world.get_block(x, y, z);
            if block::is_field(id) {
                self.soak(world, climate, at, id);
                continue;
            }
            let ground = world.get_block(x, y - 1, z);
            if !holds(id, ground) {
                signs.push(Sign::Withers(at));
                continue;
            }
            let water = if ground == block::FIELD { 0.35 } else { 1.0 };
            let warmth = if outside < glass::WARMTH && houses.warm(world, at) { glass::WARMTH } else { outside };
            if block::is_flower(id) {
                continue;
            }
            let wheat = block::wheat(id).is_some();
            let time = if wheat || id == block::SPROUT { WHEAT } else { SAPLING };
            let time = if wheat && outside > 0.3 && bees::visited(world, at) { time / bees::HELPS } else { time };
            if self.random.unit() < TICK / time * warmth * water * light(world, at) {
                self.advance(world, at, false);
            }
        }
        for &pos in near {
            self.spread(world, climate, pos);
        }
        signs
    }

    /// Take one insect of a swarm. False when it has given enough for now.
    pub fn catches(&mut self, swarm: u32) -> bool {
        match self.caught.iter_mut().find(|c| c.0 == swarm) {
            Some(c) if c.1 >= GIVES => false,
            Some(c) => { c.1 += 1; true }
            None => { self.caught.push((swarm, 1, RECOVERS)); true }
        }
    }

    /// One stage further. False if it is ripe or has no room.
    fn advance(&mut self, world: &mut World, at: Cell, fast: bool) -> bool {
        let [x, y, z] = at;
        let id = world.get_block(x, y, z);
        if let Some(stage) = block::wheat(id) {
            if stage < block::RIPE {
                world.set_block(x, y, z, block::wheat_cell(stage + 1));
            }
            return stage < block::RIPE;
        }
        match id {
            block::SAPLING => world.set_block(x, y, z, block::YOUNG_OAK),
            block::SPROUT => world.set_block(x, y, z, block::SUNFLOWER),
            block::PINE_SAPLING => world.set_block(x, y, z, block::YOUNG_PINE),
            block::YOUNG_OAK | block::YOUNG_PINE => return self.trees.shoot(world, [x, y - 1, z], id == block::YOUNG_PINE, fast),
            _ => return false,
        }
        true
    }

    /// Water from below and from above.
    fn soak(&mut self, world: &mut World, climate: Climate, at: Cell, id: block::Id) {
        let [x, y, z] = at;
        let rain = climate.rain > 0.2 && climate.cold < 0.5 && open(world, [x, y + 1, z]) && !glass::covered(world, at);
        let wet = rain || (-REACH..=REACH).any(|dx| (-REACH..=REACH).any(|dz| (-1..=0).any(|dy| world.get_block(x + dx, y + dy, z + dz) == block::WATER)))
            || world.running.keys().any(|c| (c[0] - x).abs() <= REACH && (c[2] - z).abs() <= REACH && (0..=1).contains(&(c[1] - y)) && world.get_block(c[0], c[1], c[2]) == block::TAP);
        // The sun needs its time to dry it again.
        if wet && id == block::FIELD {
            world.set_block(x, y, z, block::WET_FIELD);
        } else if !wet && id == block::WET_FIELD && self.random.unit() < TICK / 90.0 {
            world.set_block(x, y, z, block::FIELD);
        }
    }

    /// Grass creeps over bare earth, and now and then a tree sows itself.
    fn spread(&mut self, world: &mut World, climate: Climate, pos: V3) {
        if self.random.unit() > climate.warmth() {
            return;
        }
        for _ in 0..3 {
            let [x, _, z] = cell(add(pos, [self.random.around(24.0), 0.0, self.random.around(24.0)]));
            if !world.is_loaded(x, z) {
                continue;
            }
            let y = world.top(x, z);
            let beside = |world: &World, id: &dyn Fn(block::Id) -> bool, r: i32, up: core::ops::RangeInclusive<i32>| {
                (-r..=r).any(|dx| (-r..=r).any(|dz| up.clone().any(|dy| id(world.get_block(x + dx, y + dy, z + dz)))))
            };
            match world.get_block(x, y, z) {
                block::DIRT if beside(world, &|id| id == block::GRASS, 1, -1..=1) => world.set_block(x, y, z, block::GRASS),
                block::GRASS if world.get_block(x, y + 1, z) != block::AIR => {}
                block::GRASS if self.random.unit() < BLOOMS && !beside(world, &block::is_plant, 1, 0..=2) && crowd(world, [x, y, z]) < CLOSE => {
                    let kind = world.flower(x, z);
                    world.set_block(x, y + 1, z, kind);
                }
                block::GRASS if self.random.unit() < 0.03 && world.plants.iter().filter(|c| !block::is_flower(world.get_block(c[0], c[1], c[2]))).count() < WILD => {
                    let (oak, pine) = (beside(world, &|id| id == block::LEAVES, 4, 3..=7), beside(world, &|id| id == block::NEEDLES, 4, 3..=7));
                    // Not in the shade of another one.
                    if (oak || pine) && !beside(world, &block::is_sapling, 3, 0..=2) {
                        world.set_block(x, y + 1, z, if oak { block::SAPLING } else { block::PINE_SAPLING });
                    }
                }
                _ => {}
            }
        }
    }

    /// Food for a plant. On bare ground a tree shoots up.
    pub fn fertilize(&mut self, world: &mut World, at: Cell) -> bool {
        let [x, y, z] = at;
        let above = [x, y + 1, z];
        if block::is_field(world.get_block(x, y, z)) {
            return self.fertilize(world, above);
        }
        if block::is_flower(world.get_block(x, y, z)) {
            return self.sow(world, at);
        }
        if block::is_plant(world.get_block(x, y, z)) {
            let fine = self.advance(world, at, true);
            return fine && { self.advance(world, at, true); true };
        }
        matches!(world.get_block(x, y, z), block::GRASS | block::DIRT) && self.trees.shoot(world, at, false, true)
    }

    /// A flower that is fed sows itself around. False without room.
    fn sow(&mut self, world: &mut World, [x, y, z]: Cell) -> bool {
        let id = world.get_block(x, y, z);
        let mut left = 3;
        for _ in 0..24 {
            let (x, z) = (x + self.random.around(3.0) as i32, z + self.random.around(3.0) as i32);
            let free = (y - 1..=y + 1).rev().find(|&y| world.get_block(x, y, z) == block::AIR && holds(id, world.get_block(x, y - 1, z)));
            if let Some(y) = free.filter(|_| left > 0) {
                world.set_block(x, y, z, id);
                left -= 1;
            }
        }
        left < 3
    }

    /// Turn soil over, or sow. `None` if that does nothing, else whether
    /// what is in the hand is used up.
    pub fn work(&mut self, world: &mut World, at: Cell, hand: block::Id) -> Option<bool> {
        let [x, y, z] = at;
        let (id, above) = (world.get_block(x, y, z), world.get_block(x, y + 1, z));
        if above != block::AIR {
            return None;
        }
        match hand {
            block::PICKAXE if matches!(id, block::GRASS | block::DIRT) => {
                world.set_block(x, y, z, block::FIELD);
                Some(false)
            }
            block::SEEDS if holds(block::SPROUT, id) => {
                world.set_block(x, y + 1, z, block::SPROUT);
                Some(true)
            }
            block::WHEAT if block::is_field(id) => {
                world.set_block(x, y + 1, z, block::wheat_cell(0));
                Some(true)
            }
            _ => None,
        }
    }
}

/// Whether a plant can live on this ground.
pub fn holds(id: block::Id, ground: block::Id) -> bool {
    if block::wheat(id).is_some() {
        return block::is_field(ground);
    }
    matches!(ground, block::GRASS | block::DIRT | block::SNOW) || block::is_field(ground)
}

/// Flowers that stand around a cell of the ground.
fn crowd(world: &World, [x, y, z]: Cell) -> usize {
    (-5..=5).flat_map(|dx| (-5..=5).map(move |dz| (dx, dz))).filter(|(dx, dz)| (0..=2).any(|up| block::is_flower(world.get_block(x + dx, y + up, z + dz)))).count()
}

/// Nothing but leaves and glass over a cell.
fn open(world: &World, [x, y, z]: Cell) -> bool {
    (y + 1..=world.top(x, z)).all(|y| {
        let id = world.get_block(x, y, z);
        block::is_glass(id) || block::is_leaves(id) || !block::is_solid(id)
    })
}

/// 1 under the sky, less beside a lamp or in the shade of a tree.
fn light(world: &World, at: Cell) -> f32 {
    let [x, y, z] = at;
    if open(world, at) {
        let shade = (y + 1..=world.top(x, z)).any(|y| block::is_leaves(world.get_block(x, y, z)));
        return if shade { 0.4 } else { 1.0 };
    }
    let lamp = (-4..=4).any(|dx| (-4..=4).any(|dz| (0..=4).any(|dy| block::is_light_source(world.get_block(x + dx, y + dy, z + dz)))));
    if lamp { 0.6 } else { 0.0 }
}
