//! Creatures with a will: animals, night walkers and helpers. Rules only,
//! the world and the players come in, wishes go out.

#[path = "life/errand.rs"]
pub mod errand;
#[path = "life/latch.rs"]
pub mod latch;
#[path = "life/path.rs"]
pub mod path;
#[path = "life/mind.rs"]
pub mod mind;
#[path = "life/family.rs"]
pub mod family;
#[path = "life/farm.rs"]
pub mod farm;
#[path = "life/crowd.rs"]
mod crowd;
#[path = "life/depot.rs"]
pub mod depot;
#[path = "life/homes.rs"]
pub mod homes;
#[path = "life/learn.rs"]
pub mod learn;
#[path = "life/copy.rs"]
mod copy;
#[path = "life/collect.rs"]
mod collect;
#[path = "life/prowl.rs"]
mod prowl;
#[path = "life/dread.rs"]
pub mod dread;
#[path = "life/mercy.rs"]
mod mercy;
#[path = "life/sight.rs"]
pub mod sight;
#[path = "life/market.rs"]
pub mod market;
#[path = "life/village.rs"]
pub mod village;
#[path = "life/trail.rs"]
pub mod trail;
#[path = "life/wolf.rs"]
pub mod wolf;
#[path = "life/wild.rs"]
pub mod wild;
#[path = "life/clearance.rs"]
mod clearance;
#[path = "life/cave.rs"]
pub mod cave;
#[path = "life/desert.rs"]
mod desert;
#[path = "life/spider.rs"]
pub mod spider;

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::relief::{self, Tread};
use crate::block;
use crate::math::*;
use crowd::Neighbour;
use crate::physics::{hull, train::Seen, Cell};
use crate::world::{World, SEA_LEVEL};

const GRAVITY: f32 = 24.0;
const JUMP: f32 = 8.2;
/// Creatures beyond this distance to every player are forgotten.
const FAR: f32 = 72.0;
const ANIMALS: usize = 14;
const WALKERS: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Species {
    /// Grazes in herds, runs when hit.
    Woolly = 0,
    /// Small, quick and shy.
    Hopper = 1,
    /// Comes at night, made of stone and embers.
    Husk = 2,
    /// Helps a player.
    Helper = 3,
    /// Lives in a village.
    Villager = 4,
    /// Scratches around and lays eggs.
    Hen = 5,
    /// Long hair and long horns, gives milk.
    Shaggy = 6,
    /// Listens, smells and runs.
    Deer = 7,
    /// The same, but it strikes back.
    Boar = 8,
    /// Hunts in a pack, keeps away from people and fire.
    Wolf = 9,
    /// Comes at night and lives in caves. Grows when it is struck.
    Spider = 10,
    Snake = 11,
    Scorpion = 12,
    /// Hangs in caves by day and flies at night.
    Bat = 20,
    /// Pale and blind, they live in the lakes of caves.
    Olm = 21,
    Blindfish = 22,
}

impl Species {
    pub fn from_u8(v: u8) -> Option<Self> {
        [Self::Woolly, Self::Hopper, Self::Husk, Self::Helper, Self::Villager, Self::Hen, Self::Shaggy, Self::Deer, Self::Boar, Self::Wolf, Self::Spider, Self::Snake, Self::Scorpion, Self::Bat, Self::Olm, Self::Blindfish].into_iter().find(|s| *s as u8 == v)
    }
    pub fn is_animal(self) -> bool {
        matches!(self, Self::Woolly | Self::Hopper | Self::Hen | Self::Shaggy | Self::Deer | Self::Boar | Self::Wolf | Self::Spider) || self.is_adrift() || self.is_desert()
    }
    pub fn is_desert(self) -> bool {
        matches!(self, Self::Snake | Self::Scorpion)
    }
    /// Half of the width, and the height.
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Woolly => (0.45, 1.2),
            Self::Hopper => (0.22, 0.55),
            Self::Husk => (0.35, 1.85),
            Self::Helper => (0.3, 1.5),
            Self::Villager => (0.3, 1.75),
            Self::Hen => (0.2, 0.62),
            Self::Shaggy => (0.48, 1.55),
            Self::Deer => (0.36, 1.5),
            Self::Boar => (0.38, 0.95),
            Self::Wolf => (0.32, 0.95),
            Self::Spider => (0.42, 0.45),
            Self::Snake => (0.29, 0.44),
            Self::Scorpion => (0.25, 0.33),
            Self::Bat => (0.16, 0.3),
            Self::Olm => (0.14, 0.14),
            Self::Blindfish => (0.12, 0.16),
        }
    }
    pub fn health(self) -> f32 {
        match self {
            Self::Woolly => 24.0,
            Self::Hopper => 8.0,
            Self::Husk => 40.0,
            Self::Helper => 60.0,
            Self::Villager => 45.0,
            Self::Hen => 8.0,
            Self::Shaggy => 45.0,
            Self::Deer => 26.0,
            Self::Boar => 42.0,
            Self::Wolf => 32.0,
            Self::Spider => 40.0,
            Self::Snake => 12.0,
            Self::Scorpion => 8.0,
            Self::Bat | Self::Olm | Self::Blindfish => 4.0,
        }
    }
    pub fn speed(self) -> f32 {
        match self {
            Self::Woolly => 2.2,
            Self::Hopper => 3.4,
            Self::Husk => 3.1,
            Self::Helper => 4.4,
            Self::Villager => 3.0,
            Self::Hen => 2.4,
            Self::Shaggy => 1.8,
            Self::Deer => 3.5,
            Self::Boar => 2.9,
            Self::Wolf => 3.4,
            Self::Spider => 3.0,
            Self::Snake => 1.65,
            Self::Scorpion => 1.1,
            Self::Bat => 5.2,
            Self::Olm => 0.5,
            Self::Blindfish => 1.1,
        }
    }
}

/// What a player told the helper to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Order {
    Follow = 0,
    Gather = 1,
    Build = 2,
    Guard = 3,
    Stay = 4,
    /// Build what the master has shown.
    Copy = 5,
}

impl Order {
    pub const ALL: [Order; 6] = [Self::Follow, Self::Gather, Self::Build, Self::Guard, Self::Stay, Self::Copy];
    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.get(v as usize).copied()
    }
}

#[derive(Clone)]
pub struct Creature {
    pub id: u32,
    pub species: Species,
    pub pos: V3,
    pub vel: V3,
    /// Direction the body looks to, level.
    pub ahead: V3,
    /// Way walked, drives the legs.
    pub stride: f32,
    pub health: f32,
    /// Seconds since the last hit, for the red flash and fear.
    pub hurt: f32,
    pub grounded: bool,
    /// Player a helper belongs to, or the number of a villager's name.
    pub master: u32,
    pub order: Order,
    /// Load of a helper: material and number.
    pub load: Option<(block::Id, u16)>,
    pub farm: farm::Farm,
    /// How far the head is down to the grass, and seconds without a step.
    pub nod: f32,
    pub still: f32,
    walked: f32,
    pub mind: mind::Mind,
    pub wary: wild::Wary,
    /// What only spiders have.
    pub nature: spider::Nature,
    /// Seconds since an animal fell.
    pub down: f32,
}

/// A player as creatures see it.
#[derive(Clone, Copy)]
pub struct Person {
    pub id: u32,
    pub pos: V3,
    pub ahead: V3,
    /// The material in the hand.
    pub hand: block::Id,
    /// Can be hunted.
    pub mortal: bool,
}

/// A change creatures want in the world outside of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Strike { person: u32, damage: f32, from: V3, by: Species },
    Break(Cell),
    Place(Cell, block::Id),
    /// A part of something a player has shown.
    Copy(learn::lesson::Part),
    /// A helper asks for material, or tells its master something.
    Ask { helper: u32, person: u32, id: block::Id, count: u16 },
    Say(u32, learn::Word),
    /// An animal eats from a bale.
    Nibble(Cell),
    /// A helper opens or shuts a door or a gate.
    Latch(Cell, bool),
    /// Something falls to the ground.
    Drop(block::Id, V3),
    Give { person: u32, id: block::Id, count: u16 },
    Gone { species: Species, pos: V3 },
    /// The empty skin of a spider lies there, by its size.
    Shed(Cell, u8),
    /// Such a skin falls to dust.
    Crumble(Cell),
}

pub struct Life {
    pub creatures: Vec<Creature>,
    pub random: Random,
    pub village: village::Village,
    pub lore: learn::Lore,
    /// Things that lie on the ground.
    pub litter: Vec<(block::Id, V3)>,
    pub air: wild::Air,
    /// Vehicles on the rails, which nobody walks through.
    pub cars: Vec<Seen>,
    /// The time when wild animals pair.
    pub spring: bool,
    /// Snow lies everywhere, and wolves come down from the hills.
    pub winter: bool,
    /// They have been here this night.
    howled: bool,
    night: bool,
    /// Prints that lead somewhere: place and direction.
    pub trail: Vec<(V3, V3)>,
    steps: wild::Steps,
    /// Who is left alone for a while.
    mercy: mercy::Mercy,
    /// Skins that were shed out there, and for how long they lie.
    pub sheds: Vec<(Cell, f32)>,
    /// Marks of the guests who are here, see `spider::mark`.
    pub marks: BTreeMap<u32, u32>,
    next: u32,
    until_spawn: f32,
}

/// Seconds a dead animal lies there.
const LIES: f32 = 3.5;
/// In a crowd: not a creature but a player.
const PLAYER: u32 = u32::MAX;

impl Life {
    pub fn new(seed: u32) -> Self {
        Self { creatures: Vec::new(), random: Random(seed ^ 0x5EED), village: village::Village::default(), lore: Default::default(), litter: Vec::new(), air: Default::default(), cars: Vec::new(), spring: false, winter: false, howled: false, night: false, trail: Vec::new(), steps: Default::default(), mercy: Default::default(), sheds: Vec::new(), marks: BTreeMap::new(), next: 1, until_spawn: 1.0 }
    }

    pub fn add(&mut self, species: Species, pos: V3) -> &mut Creature {
        let id = self.next;
        self.next += 1;
        let ahead = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
        self.creatures.push(Creature { ahead, ..Creature::shown(id, species, pos) });
        self.creatures.last_mut().unwrap()
    }

    /// One step of everybody. `dark` is true at night.
    pub fn step(&mut self, world: &World, people: &[Person], dark: bool, dt: f32) -> Vec<Deed> {
        let mut deeds = Vec::new();
        let people = &self.mercy.step(people, dt)[..];
        self.steps.listen(people, dt);
        // A night is over.
        let dawns = core::mem::replace(&mut self.night, dark) && !dark;
        self.lore.nights = self.lore.nights.saturating_add(dawns as u16);
        if dawns {
            self.creatures.iter_mut().filter(|c| c.is_tame()).for_each(|c| c.nature.nights = c.nature.nights.saturating_add(1));
        }
        self.wither(world, &mut deeds, dt);
        self.until_spawn -= dt;
        if self.until_spawn <= 0.0 {
            self.until_spawn = family::BEAT;
            self.spawn(world, people, dark);
            self.breed(world, people, dark);
            self.haunt(world, people, dark);
            self.tend_villages(world, people, 1.5);
            self.families();
        }
        let others: Vec<(u32, Species, V3)> = self.creatures.iter().map(|c| (c.id, c.species, c.pos)).collect();
        let kin: Vec<spider::Kin> = self.creatures.iter().filter(|c| c.species == Species::Spider && !c.is_down()).map(|c| spider::Kin { id: c.id, pos: c.pos, angry: c.nature.angry, tame: c.nature.tame }).collect();
        let around = spider::Around { world, people, others: &others, kin: &kin, sheds: &self.sheds, dark };
        // Everybody but husks leaves room for players.
        let mut crowd: Vec<Neighbour> = self.creatures.iter().map(|c| Neighbour { id: c.id, species: c.species, pos: c.pos, vel: c.vel }).collect();
        let creatures = crowd.len();
        crowd.extend(people.iter().map(|p| Neighbour { id: PLAYER, species: Species::Villager, pos: p.pos, vel: [0.0; 3] }));
        let mut fights = Vec::new();
        for c in &mut self.creatures {
            // Far away, the animals of a farm wait until somebody comes.
            let [x, _, z] = cell(c.pos);
            if c.farm.kept && (!people.iter().any(|p| length(sub(p.pos, c.pos)) < FAR) || !world.is_loaded(x, z)) {
                continue;
            }
            if c.is_down() {
                c.walk(world, Wish::default(), &[], dt);
                c.pose(dt);
                continue;
            }
            let (last, facing) = (c.pos, c.ahead);
            if c.species.is_adrift() {
                c.drift(world, people, dark, &mut self.random, dt);
                c.pose(dt);
                c.settle(world, last, facing);
                continue;
            }
            if c.is_animal() {
                c.age(dt, &mut deeds);
            }
            c.mind.taken = if c.mind.is_stuck() { crowd::standing(c.id, c.pos, &crowd) } else { Vec::new() };
            // Known until the vehicles have left.
            if c.mind.is_stuck() || !c.mind.barred.is_empty() {
                c.mind.barred = hull::cells(&self.cars, c.pos);
            }
            c.farm.alert = c.wary.alarm > 0.35 || c.wary.flees > 0.0 || c.wary.rage > 0.0;
            if c.species == Species::Helper {
                c.mind.threats = kin.iter().filter(|k| k.angry && !k.tame).map(|k| k.id).collect();
            }
            let wary = (wild::is_game(c.species) && !c.farm.kept).then(|| wild::beware(c, world, people, &self.steps, self.air, &mut deeds, dt)).flatten();
            let wish = match wary {
                Some(wish) => {
                    c.mind.tick(dt);
                    wish
                }
                None if c.species == Species::Spider => {
                    c.mind.tick(dt);
                    spider::prowl(c, &around, &mut self.random, &mut deeds, &mut fights, dt)
                }
                None => mind::think(c, world, people, &others, &mut self.village, &mut self.lore, &self.litter, dark, &mut self.random, &mut deeds, &mut fights, dt),
            };
            c.defy(&kin, &mut fights);
            latch::tend(c, world, people, &others, &mut deeds);
            c.walk(world, wish, if c.species == Species::Husk { &crowd[..creatures] } else { &crowd }, dt);
            c.give_way(world, &self.cars, dt);
            c.tug(world, people, &mut deeds, dt);
            c.pose(dt);
            if c.is_animal() {
                c.settle(world, last, facing);
            }
        }
        for (id, damage, from) in fights {
            self.hit(id, damage, from, &mut deeds);
        }
        self.creatures.retain(|c| {
            if c.down > LIES {
                c.remains(&mut deeds);
                return false;
            }
            let near = people.iter().any(|p| length(sub(p.pos, c.pos)) < FAR);
            let stays = |burnt: bool| c.pos[1] > -8.0 && !burnt && (near || c.farm.kept && !c.is_wild_spider() || c.species == Species::Helper || errand::stays(c));
            // Day and light turn the night walkers back to dust.
            let burnt = c.species == Species::Husk && (!dark && c.mind.age > 8.0 || c.health <= 0.0);
            if burnt {
                deeds.push(Deed::Gone { species: c.species, pos: c.pos });
            }
            let stays = stays(burnt) && !Self::is_dug_in(c, people);
            if !stays && c.mind.met {
                self.lore.tactics.learn(c.mind.tactic, c.mind.hits);
            }
            stays
        });
        deeds
    }

    /// Hurt a creature. It leaves something behind when it dies.
    pub fn hit(&mut self, id: u32, damage: f32, from: V3, deeds: &mut Vec<Deed>) {
        let Some(at) = self.creatures.iter().position(|c| c.id == id) else { return };
        let c = &mut self.creatures[at];
        if c.is_down() {
            return;
        }
        c.health -= damage * if c.nature.plates == 2 { 0.6 } else { 1.0 };
        c.hurt = 0.0;
        let push = normalize(sub(c.pos, from));
        c.vel = [push[0] * 5.0, 4.0, push[2] * 5.0];
        if c.species == Species::Helper {
            // Whoever fights is not afraid of the place.
            let (place, master) = (cell(c.pos), c.master);
            let fight = self.creatures.iter().any(|o| o.species == Species::Husk && length(sub(o.pos, from)) < 2.5);
            if !fight {
                self.lore.of(master).fears.hurt(place);
            }
        }
        let c = &mut self.creatures[at];
        if c.health > 0.0 {
            return;
        }
        if c.is_animal() {
            // It falls over and lies there for a while.
            c.vel = [push[0] * 2.0, 1.5, push[2] * 2.0];
            (c.health, c.farm.lying, c.farm.alert) = (0.0, false, false);
            if core::mem::take(&mut c.farm.tie) != farm::Tie::Free {
                deeds.push(Deed::Drop(block::ROPE, add(c.pos, [0.0, 0.5, 0.0])));
            }
            return;
        }
        let c = self.creatures.swap_remove(at);
        self.mourn(&c);
        let middle = add(c.pos, [0.0, 0.5, 0.0]);
        deeds.push(Deed::Gone { species: c.species, pos: middle });
        if let Some((id, count)) = c.load {
            for _ in 0..count.min(32) {
                deeds.push(Deed::Drop(id, middle));
            }
        }
        if c.species == Species::Husk {
            if c.mind.met {
                self.lore.tactics.learn(c.mind.tactic, c.mind.hits);
            }
            deeds.push(Deed::Drop(block::COAL_ORE, middle));
        }
    }

    /// The first creature a look from `eye` meets within `reach`.
    pub fn looked_at(&self, eye: V3, ray: V3, reach: f32) -> Option<(u32, f32)> {
        self.creatures
            .iter()
            .filter(|c| !c.is_down())
            .filter_map(|c| {
                let (half, height) = c.size();
                let middle = add(c.pos, [0.0, height * 0.5, 0.0]);
                let far = dot(sub(middle, eye), ray).clamp(0.0, reach);
                let miss = sub(add(eye, scale(ray, far)), middle);
                let level = sqrt(miss[0] * miss[0] + miss[2] * miss[2]);
                (level < half + 0.15 && miss[1].abs() < height * 0.5 + 0.15 && far > 0.0).then_some((c.id, far))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// A pack comes down to where it is cold.
    fn howl(&mut self, world: &World, who: Person) {
        let side = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
        let at = add(who.pos, scale(side, 44.0));
        let (x, z) = (floor(at[0]), floor(at[2]));
        let Some(y) = ground(world, x, z) else { return };
        if wolf::cold(world, [x, y, z], self.winter) && !lit(world, [x, y, z]) && !self.creatures.iter().any(|c| c.species == Species::Wolf) {
            self.howled = self.pack(world, [x, y, z], wolf::PACK, None) > 0;
        }
    }

    /// How many run about that belong to nobody.
    fn wild_animals(&self) -> usize {
        self.creatures.iter().filter(|c| c.is_animal() && c.species != Species::Spider && !c.species.is_adrift() && !c.farm.kept).count()
    }

    fn spawn(&mut self, world: &World, people: &[Person], dark: bool) {
        if people.is_empty() {
            return;
        }
        let who = people[self.random.next() as usize % people.len()];
        self.howled &= dark;
        if dark && !self.howled && wolf::cold(world, cell(add(who.pos, [0.0, 0.1, 0.0])), self.winter) && self.random.next() % 60 == 0 {
            self.howl(world, who);
        }
        let animals = self.wild_animals();
        let walkers = self.creatures.iter().filter(|c| c.species == Species::Husk).count();
        let species = if dark && walkers < dread::crowd(self.lore.nights) && people.iter().any(|p| p.mortal) {
            Species::Husk
        } else if animals < ANIMALS {
            match self.random.next() % 9 {
                6 | 7 => Species::Deer,
                8 => Species::Boar,
                0 => Species::Hopper,
                1 => Species::Hen,
                2 => Species::Shaggy,
                _ => Species::Woolly,
            }
        } else {
            return;
        };
        let side = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
        let near = if species == Species::Husk { 24.0 } else { 16.0 };
        let far = near + self.random.unit() * (42.0 - near);
        let place = add(who.pos, scale(side, far));
        let (x, z) = (floor(place[0]), floor(place[2]));
        let Some(y) = ground(world, x, z) else { return };
        if animals < ANIMALS && world.get_block(x, y - 1, z) == block::SAND {
            if let Some(kind) = desert::spawn(world, [x, y, z], dark, &self.creatures, &mut self.random) {
                self.add(kind, [x as f32 + 0.5, y as f32, z as f32 + 0.5]);
                return;
            }
        }
        if species == Species::Husk && world.lines.cove().is_some_and(|c| c.quiet(x, z)) {
            return;
        }
        if world.get_block(x, y - 1, z) != block::GRASS && world.get_block(x, y - 1, z) != block::SNOW && species != Species::Husk {
            return;
        }
        // Lights keep the night walkers away.
        if species == Species::Husk && (lit(world, [x, y, z]) || dread::indoors(world, [x, y, z])) {
            return;
        }
        let genes = family::Genes::random(&mut self.random);
        let tactic = self.lore.tactics.choose(&mut self.random);
        let new = self.add(species, [x as f32 + 0.5, y as f32, z as f32 + 0.5]);
        (new.farm.genes, new.mind.tactic) = (genes, tactic);
    }
}

/// Free cell above the surface of a column on dry land.
pub fn ground(world: &World, x: i32, z: i32) -> Option<i32> {
    let mut y = world.top(x, z);
    while y > SEA_LEVEL && matches!(world.get_block(x, y, z), block::AIR | block::LEAVES | block::NEEDLES | block::WOOD_LOG | block::TORCH | block::FLOWERS..=block::TANSY) {
        y -= 1;
    }
    let free = !world.is_solid(x, y + 1, z) && !world.is_solid(x, y + 2, z);
    (y >= SEA_LEVEL && world.is_solid(x, y, z) && free).then_some(y + 1)
}

/// Whether a torch burns close by.
fn lit(world: &World, [x, y, z]: Cell) -> bool {
    (-7..=7).any(|dx| (-7..=7).any(|dz| (-3..=4).any(|dy| block::is_light_source(world.get_block(x + dx, y + dy, z + dz)))))
}

/// Where a creature wants to go in this step.
#[derive(Clone, Copy, Default)]
pub struct Wish {
    /// Level direction, its length is a part of the full speed.
    pub go: V3,
    pub jump: bool,
    pub look: Option<V3>,
}

impl Creature {
    /// One that only follows what a server tells.
    pub fn shown(id: u32, species: Species, pos: V3) -> Self {
        Self {
            id,
            species,
            pos,
            vel: [0.0; 3],
            ahead: [0.0, 0.0, -1.0],
            stride: 0.0,
            health: species.health(),
            hurt: 9.0,
            grounded: false,
            master: 0,
            order: Order::Follow,
            load: None,
            farm: farm::Farm::default(),
            nod: 0.0,
            still: 0.0,
            walked: 0.0,
            mind: mind::Mind::default(),
            wary: wild::Wary::default(),
            nature: Default::default(),
            down: 0.0,
        }
    }

    /// Give a helper something else to do.
    pub fn order(&mut self, order: Order) {
        self.order = order;
        // What it has opened it still has to shut.
        let opened = self.mind.opened;
        self.mind = mind::Mind::default();
        self.mind.opened = opened;
    }

    pub fn is_down(&self) -> bool {
        self.health <= 0.0 && self.is_animal()
    }

    /// Where it stands and how it is turned, on its side after a fall.
    pub fn frame(&self) -> (V3, Turn) {
        let turn = Turn::facing(self.ahead);
        let t = (self.down / 0.55).min(1.0).max(self.nature.turned);
        if t <= 0.0 {
            return (self.pos, turn);
        }
        // A spider ends up on its back.
        let over = if self.species == Species::Spider { core::f32::consts::PI } else { core::f32::consts::FRAC_PI_2 };
        let (s, c) = sin_cos(t * t * over);
        let [x, y, z] = turn.0;
        let turn = Turn([add(scale(x, c), scale(y, -s)), add(scale(x, s), scale(y, c)), z]);
        let lift = if self.species == Species::Spider { self.size().1 * (0.5 - 0.5 * c + 0.4 * s) } else { self.size().0 * 0.55 * s };
        (add(self.pos, [0.0, lift, 0.0]), turn)
    }

    fn remains(&self, deeds: &mut Vec<Deed>) {
        let middle = add(self.frame().0, scale(self.frame().1.0[1], self.size().1 * 0.4));
        if self.species == Species::Woolly && self.ready() {
            deeds.push(Deed::Drop(block::WOOL, middle));
        }
        for &(id, count) in wild::spoils(self.species).iter().filter(|_| self.farm.young <= 0.0) {
            for _ in 0..count {
                deeds.push(Deed::Drop(id, middle));
            }
        }
    }

    /// Lower the head after a while, on the host and for guests alike.
    pub fn pose(&mut self, dt: f32) {
        let turned = (self.nature.molt > 0.0) as u8 as f32;
        self.nature.turned += (turned - self.nature.turned).clamp(-dt * 2.0, dt * 1.2);
        if self.is_down() {
            self.down += dt;
            self.nod = 0.0;
            return;
        }
        self.still = if (self.stride - self.walked).abs() > 0.002 { 0.0 } else { self.still + dt };
        self.walked = self.stride;
        // They look up now and then.
        let grazes = self.still > 0.9 && !self.farm.lying && !self.farm.alert && sin_cos(self.still * 0.8 + self.id as f32).0 > -0.55;
        self.nod += (grazes as u8 as f32 - self.nod) * (dt * 3.5).min(1.0);
    }

    fn fits(&self, world: &World, pos: V3) -> bool {
        let (half, height) = self.size();
        // Broad animals squeeze through a gate.
        let half = half.min(if self.nature.broad { 0.7 } else { 0.36 });
        let low = cell([pos[0] - half, pos[1] + 0.001, pos[2] - half]);
        let high = cell([pos[0] + half, pos[1] + height, pos[2] + half]);
        // A fence is higher than its cell for them.
        let below = pos[1] - low[1] as f32;
        let barrier = below < 0.45 && (low[2]..=high[2]).any(|z| (low[0]..=high[0]).any(|x| block::is_barrier(world.get_block(x, low[1] - 1, z))));
        !barrier && !(low[1]..=high[1]).any(|y| {
            (low[2]..=high[2]).any(|z| (low[0]..=high[0]).any(|x| relief::blocks(world, x, y, z)))
        })
    }

    /// Vehicles push whoever is in their way aside.
    fn give_way(&mut self, world: &World, cars: &[Seen], dt: f32) {
        let next = add(self.pos, scale(hull::meet(cars, self.pos, dt).shove, dt));
        if next != self.pos && self.fits(world, next) {
            self.pos = next;
        }
    }

    /// Whether a jump helps whoever ran into something: there is a step ahead
    /// with room on it. People jump where their way leads up, or when nothing
    /// else helps, not at every wall.
    fn climbs(&self, world: &World, go: V3) -> bool {
        if dot(go, go) < 0.01 || matches!(self.species, Species::Villager | Species::Helper) && self.mind.walks_level(self.pos[1]) {
            return false;
        }
        let ahead = scale(normalize([go[0], 0.0, go[2]]), 0.8);
        // Nobody hops along a fence.
        let [x, y, z] = cell(add(add(self.pos, [0.0, 0.2, 0.0]), ahead));
        let up = add(self.pos, [0.0, 1.05, 0.0]);
        // What only touches the side is not in the way.
        let blocked = !self.fits(world, add(self.pos, scale(ahead, 0.6)));
        blocked && !block::is_barrier(world.get_block(x, y, z)) && self.fits(world, up) && self.fits(world, add(up, scale(ahead, 0.6)))
    }

    fn walk(&mut self, world: &World, wish: Wish, crowd: &[Neighbour], dt: f32) {
        self.hurt += dt;
        self.mind.age += dt;
        // A large spider takes its room where there is any, and squeezes
        // through where there is none.
        self.nature.broad = self.species == Species::Spider && !self.mind.is_stuck();
        self.nature.broad = self.nature.broad && self.fits(world, self.pos);
        let [x, y, z] = cell(add(self.pos, [0.0, 0.3, 0.0]));
        let wet = world.water_top(x, y, z).is_some_and(|top| self.pos[1] + 0.3 < top);
        let speed = self.species.speed() * if wet { 0.6 } else { 1.0 };
        let target = scale(wish.go, speed);
        let target = crowd::steer(self.id, self.species, self.pos, target, crowd);
        // A push from a hit fades before the will counts again.
        let grip = if self.hurt < 0.35 { 2.0 } else if self.grounded || wet { 14.0 } else { 5.0 };
        for axis in [0, 2] {
            self.vel[axis] += (target[axis] - self.vel[axis]) * (grip * dt).min(1.0);
        }
        if wet {
            self.vel[1] += (1.6 - self.vel[1]) * (6.0 * dt).min(1.0);
        } else {
            self.vel[1] = (self.vel[1] - GRAVITY * dt).max(-40.0);
        }
        if wish.jump && (self.grounded || wet) {
            self.vel[1] = JUMP;
        }
        if let Some(place) = relief::way_out(world, self.pos, |feet| self.fits(world, feet)) {
            self.pos = place;
            self.vel = [0.0; 3];
            self.grounded = true;
        }
        let before = self.pos;
        let stood = core::mem::replace(&mut self.grounded, false);
        let mut bumped = false;
        for axis in [1, 0, 2] {
            let mut next = self.pos;
            next[axis] += self.vel[axis] * dt;
            if self.fits(world, next) || !self.fits(world, self.pos) {
                match relief::tread(world, self.pos, next) {
                    // Too steep, unless they sit in it already.
                    Tread::Wall if axis != 1 => {
                        self.vel[axis] = 0.0;
                        continue;
                    }
                    Tread::Ground(ground) if next[1] < ground || stood && self.vel[1] <= 0.0 && next[1] - ground < 0.3 => {
                        next[1] = ground;
                        self.vel[1] = self.vel[1].max(0.0);
                        self.grounded = true;
                    }
                    _ => {}
                }
                self.pos = next;
                continue;
            }
            if axis == 1 {
                if self.vel[1] < 0.0 {
                    self.grounded = true;
                    // Come to stand exactly on the block.
                    let floor_y = floor(self.pos[1] + 0.01) as f32;
                    if self.fits(world, [self.pos[0], floor_y, self.pos[2]]) {
                        self.pos[1] = floor_y;
                    }
                }
            } else {
                bumped = true;
            }
            self.vel[axis] = 0.0;
        }
        if !self.fits(world, self.pos) {
            self.pos[1] += 6.0 * dt;
        }
        if bumped && self.grounded | wet && self.climbs(world, wish.go) {
            self.vel[1] = JUMP;
        }
        let way = sub(self.pos, before);
        self.stride += sqrt(way[0] * way[0] + way[2] * way[2]);
        let look = wish.look.unwrap_or(wish.go);
        if look[0] * look[0] + look[2] * look[2] > 0.001 {
            let to = normalize([look[0], 0.0, look[2]]);
            // Turning right around needs a side to go over.
            let to = if dot(self.ahead, to) < -0.98 { [self.ahead[2], 0.0, -self.ahead[0]] } else { to };
            let near = add(self.ahead, scale(sub(to, self.ahead), (9.0 * dt).min(1.0)));
            self.ahead = normalize([near[0], 0.0, near[2]]);
        }
    }
}
