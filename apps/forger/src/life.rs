//! Creatures with a will: animals, night walkers and helpers. Rules only,
//! the world and the players come in, wishes go out.

#[path = "life/path.rs"]
pub mod path;
#[path = "life/mind.rs"]
pub mod mind;
#[path = "life/village.rs"]
pub mod village;

use alloc::vec::Vec;

use crate::block;
use crate::math::*;
use crate::physics::Cell;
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
}

impl Species {
    pub fn from_u8(v: u8) -> Option<Self> {
        [Self::Woolly, Self::Hopper, Self::Husk, Self::Helper, Self::Villager].get(v as usize).copied()
    }
    /// Half of the width, and the height.
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Woolly => (0.45, 1.2),
            Self::Hopper => (0.22, 0.55),
            Self::Husk => (0.35, 1.85),
            Self::Helper => (0.3, 1.5),
            Self::Villager => (0.3, 1.75),
        }
    }
    pub fn health(self) -> f32 {
        match self {
            Self::Woolly => 24.0,
            Self::Hopper => 8.0,
            Self::Husk => 40.0,
            Self::Helper => 60.0,
            Self::Villager => 45.0,
        }
    }
    pub fn speed(self) -> f32 {
        match self {
            Self::Woolly => 2.2,
            Self::Hopper => 3.4,
            Self::Husk => 3.1,
            Self::Helper => 4.4,
            Self::Villager => 3.0,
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
}

impl Order {
    pub const ALL: [Order; 5] = [Self::Follow, Self::Gather, Self::Build, Self::Guard, Self::Stay];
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
    pub load: Option<(u8, u16)>,
    pub mind: mind::Mind,
}

/// A player as creatures see it.
#[derive(Clone, Copy)]
pub struct Person {
    pub id: u32,
    pub pos: V3,
    pub ahead: V3,
    /// Can be hunted.
    pub mortal: bool,
}

/// A change creatures want in the world outside of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Strike { person: u32, damage: f32, from: V3 },
    Break(Cell),
    Place(Cell, u8),
    /// Something falls to the ground.
    Drop(u8, V3),
    Give { person: u32, id: u8, count: u16 },
    Gone { species: Species, pos: V3 },
}

pub struct Life {
    pub creatures: Vec<Creature>,
    pub random: Random,
    pub village: village::Village,
    next: u32,
    until_spawn: f32,
}

/// In a crowd: not a creature but a player.
const PLAYER: u32 = u32::MAX;

impl Life {
    pub fn new(seed: u32) -> Self {
        Self { creatures: Vec::new(), random: Random(seed ^ 0x5EED), village: village::Village::default(), next: 1, until_spawn: 1.0 }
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
        self.until_spawn -= dt;
        if self.until_spawn <= 0.0 {
            self.until_spawn = 1.5;
            self.spawn(world, people, dark);
            self.tend_villages(world, people, 1.5);
        }
        let others: Vec<(u32, Species, V3)> = self.creatures.iter().map(|c| (c.id, c.species, c.pos)).collect();
        // Everybody but husks leaves room for players.
        let mut crowd = others.clone();
        crowd.extend(people.iter().map(|p| (PLAYER, Species::Villager, p.pos)));
        let mut fights = Vec::new();
        for c in &mut self.creatures {
            let wish = mind::think(c, world, people, &others, &mut self.village, dark, &mut self.random, &mut deeds, &mut fights, dt);
            c.walk(world, wish, if c.species == Species::Husk { &others } else { &crowd }, dt);
        }
        for (id, damage, from) in fights {
            self.hit(id, damage, from, &mut deeds);
        }
        self.creatures.retain(|c| {
            let near = people.iter().any(|p| length(sub(p.pos, c.pos)) < FAR);
            // Day turns the night walkers back to dust.
            let burnt = c.species == Species::Husk && !dark && c.mind.age > 8.0;
            if burnt {
                deeds.push(Deed::Gone { species: c.species, pos: c.pos });
            }
            c.pos[1] > -8.0 && !burnt && (near || c.species == Species::Helper)
        });
        deeds
    }

    /// Hurt a creature. It leaves something behind when it dies.
    pub fn hit(&mut self, id: u32, damage: f32, from: V3, deeds: &mut Vec<Deed>) {
        let Some(at) = self.creatures.iter().position(|c| c.id == id) else { return };
        let c = &mut self.creatures[at];
        c.health -= damage;
        c.hurt = 0.0;
        let push = normalize(sub(c.pos, from));
        c.vel = [push[0] * 5.0, 4.0, push[2] * 5.0];
        if c.health > 0.0 {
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
            deeds.push(Deed::Drop(block::COAL_ORE, middle));
        }
    }

    /// The first creature a look from `eye` meets within `reach`.
    pub fn looked_at(&self, eye: V3, ray: V3, reach: f32) -> Option<(u32, f32)> {
        self.creatures
            .iter()
            .filter_map(|c| {
                let (half, height) = c.species.size();
                let middle = add(c.pos, [0.0, height * 0.5, 0.0]);
                let far = dot(sub(middle, eye), ray).clamp(0.0, reach);
                let miss = sub(add(eye, scale(ray, far)), middle);
                let level = sqrt(miss[0] * miss[0] + miss[2] * miss[2]);
                (level < half + 0.15 && miss[1].abs() < height * 0.5 + 0.15 && far > 0.0).then_some((c.id, far))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn spawn(&mut self, world: &World, people: &[Person], dark: bool) {
        if people.is_empty() {
            return;
        }
        let who = people[self.random.next() as usize % people.len()];
        let animals = self.creatures.iter().filter(|c| matches!(c.species, Species::Woolly | Species::Hopper)).count();
        let walkers = self.creatures.iter().filter(|c| c.species == Species::Husk).count();
        let species = if dark && walkers < WALKERS && people.iter().any(|p| p.mortal) {
            Species::Husk
        } else if animals < ANIMALS {
            if self.random.next() % 3 == 0 { Species::Hopper } else { Species::Woolly }
        } else {
            return;
        };
        let side = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
        let far = 16.0 + self.random.unit() * 26.0;
        let place = add(who.pos, scale(side, far));
        let (x, z) = (floor(place[0]), floor(place[2]));
        let Some(y) = ground(world, x, z) else { return };
        if world.get_block(x, y - 1, z) != block::GRASS && world.get_block(x, y - 1, z) != block::SNOW && species != Species::Husk {
            return;
        }
        // Lights keep the night walkers away.
        if species == Species::Husk && lit(world, [x, y, z]) {
            return;
        }
        self.add(species, [x as f32 + 0.5, y as f32, z as f32 + 0.5]);
    }
}

/// Free cell above the surface of a column on dry land.
pub fn ground(world: &World, x: i32, z: i32) -> Option<i32> {
    let mut y = world.top(x, z);
    while y > SEA_LEVEL && matches!(world.get_block(x, y, z), block::AIR | block::LEAVES | block::NEEDLES | block::WOOD_LOG | block::TORCH) {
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
            mind: mind::Mind::default(),
        }
    }

    /// Give a helper something else to do.
    pub fn order(&mut self, order: Order) {
        self.order = order;
        self.mind = mind::Mind::default();
    }

    fn fits(&self, world: &World, pos: V3) -> bool {
        let (half, height) = self.species.size();
        let low = cell([pos[0] - half, pos[1] + 0.001, pos[2] - half]);
        let high = cell([pos[0] + half, pos[1] + height, pos[2] + half]);
        !(low[1]..=high[1]).any(|y| {
            (low[2]..=high[2]).any(|z| (low[0]..=high[0]).any(|x| world.is_solid(x, y, z)))
        })
    }

    fn walk(&mut self, world: &World, wish: Wish, others: &[(u32, Species, V3)], dt: f32) {
        self.hurt += dt;
        self.mind.age += dt;
        let [x, y, z] = cell(add(self.pos, [0.0, 0.3, 0.0]));
        let wet = world.get_block(x, y, z) == block::WATER;
        let speed = self.species.speed() * if wet { 0.6 } else { 1.0 };
        let mut target = scale(wish.go, speed);
        // Keep some distance to each other.
        for &(id, species, pos) in others {
            let apart = sub(self.pos, pos);
            // Nobody walks through the eyes of a player.
            let (room, push) = if id == PLAYER { (1.0, 4.0) } else { (self.species.size().0 + species.size().0, 1.2) };
            let far = sqrt(apart[0] * apart[0] + apart[2] * apart[2]);
            if id != self.id && far < room && apart[1].abs() < 1.5 {
                target[0] += apart[0] / far.max(0.05) * push;
                target[2] += apart[2] / far.max(0.05) * push;
            }
        }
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
        let before = self.pos;
        self.grounded = false;
        let mut bumped = false;
        for axis in [1, 0, 2] {
            let mut next = self.pos;
            next[axis] += self.vel[axis] * dt;
            if self.fits(world, next) || !self.fits(world, self.pos) {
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
        if bumped && dot(wish.go, wish.go) > 0.01 && (self.grounded || wet) {
            self.vel[1] = JUMP;
        }
        let way = sub(self.pos, before);
        self.stride += sqrt(way[0] * way[0] + way[2] * way[2]);
        let look = wish.look.unwrap_or(wish.go);
        if look[0] * look[0] + look[2] * look[2] > 0.001 {
            let to = normalize([look[0], 0.0, look[2]]);
            let near = add(self.ahead, scale(sub(to, self.ahead), (9.0 * dt).min(1.0)));
            // Turning right around needs a side to go over.
            let near = if dot(near, near) < 0.05 { [to[2], 0.0, -to[0]] } else { near };
            self.ahead = normalize([near[0], 0.0, near[2]]);
        }
    }
}
