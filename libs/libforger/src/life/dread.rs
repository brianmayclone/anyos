//! What night walkers shy away from: light, and the inside of houses. In the
//! light they fall to dust. The first nights of a world are quiet ones.

use alloc::vec::Vec;

use super::mind::go;
use super::{sight, Creature, Person, Wish, WALKERS};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// So far reaches the light of a torch, to the side, down and up.
const GLOW: i32 = 7;
const BELOW: i32 = 4;
const ABOVE: i32 = 3;
/// A torch in a hand keeps them so far away, and hurts from closer.
const HELD: f32 = 7.0;
const SEARS: f32 = 5.0;
/// Seconds one lasts in the light.
const LASTS: f32 = 6.0;
/// Whom they see, and whom they notice through walls.
const SEES: f32 = 22.0;
const HEARS: f32 = 13.0;
/// Seconds until they forget somebody they do not see any more.
const REMEMBERS: f32 = 7.0;
/// Seconds they wait before a place they cannot enter, and stay away then.
const WAITS: f32 = 9.0;
const BORED: f32 = 40.0;
/// Farther than this it does not have to go.
const AWAY: f32 = 26.0;
/// Highest roof above a floor.
const ROOF: i32 = 9;

/// What one of them knows about the place around it.
#[derive(Clone, Default)]
pub struct Dread {
    lights: Vec<Cell>,
    look: f32,
    /// Seconds until the light hurts visibly again.
    sting: f32,
    /// Seconds it still knows about its prey, has waited, and stays bored.
    knows: f32,
    waited: f32,
    bored: f32,
}

/// How many come in a night, and how hard they strike.
pub fn crowd(nights: u16) -> usize {
    (nights as usize + 1).min(WALKERS)
}

pub fn blow(nights: u16) -> f32 {
    (5.0 + nights as f32).min(11.0)
}

/// Whether a cell is a doorway, or under a roof that somebody has built.
pub fn indoors(world: &World, [x, y, z]: Cell) -> bool {
    if (0..2).any(|h| block::item(world.get_block(x, y + h, z)) == block::DOOR) {
        return true;
    }
    // Below the ground there are caves, not houses.
    y > world.natural(x, z) && (2..=ROOF).any(|h| {
        let id = world.get_block(x, y + h, z);
        block::is_solid(id) && !matches!(id, block::LEAVES | block::NEEDLES | block::WOOD_LOG)
    })
}

impl Dread {
    /// Lose interest at once.
    pub(super) fn tire(&mut self) {
        (self.bored, self.knows, self.waited) = (BORED, 0.0, 0.0);
    }

    fn look(&mut self, world: &World, [x, y, z]: Cell, dt: f32) {
        self.look -= dt;
        if self.look > 0.0 {
            return;
        }
        self.look = 0.7;
        self.lights.clear();
        // A bit farther than the light, to stop before it.
        let far = GLOW + 5;
        for dy in -ABOVE - 2..=BELOW + 2 {
            for (dx, dz) in (-far..=far).flat_map(|a| (-far..=far).map(move |b| (a, b))) {
                let at = [x + dx, y + dy, z + dz];
                if block::is_light_source(world.get_block(at[0], at[1], at[2])) {
                    self.lights.push(at);
                }
            }
        }
    }

    fn light(&self, [x, y, z]: Cell) -> Option<Cell> {
        let reaches = |l: &&Cell| (l[0] - x).abs() <= GLOW && (l[2] - z).abs() <= GLOW && (-ABOVE..=BELOW).contains(&(l[1] - y));
        self.lights.iter().filter(reaches).min_by_key(|l| (l[0] - x).abs() + (l[2] - z).abs()).copied()
    }

    /// Whether it does not go to a cell.
    pub fn shuns(&self, world: &World, at: Cell) -> bool {
        self.light(at).is_some() || indoors(world, at)
    }
}

fn here(pos: V3) -> Cell {
    cell(add(pos, [0.0, 0.2, 0.0]))
}

/// Look around, and suffer in the light. The way out of it, if it is in one.
pub(super) fn flee(c: &mut Creature, world: &World, people: &[Person], dt: f32) -> Option<Wish> {
    let at = here(c.pos);
    c.mind.dread.look(world, at, dt);
    let held = people.iter().filter(|p| p.hand == block::TORCH).map(|p| (p.pos, length(sub(p.pos, c.pos)))).filter(|h| h.1 < HELD).min_by(|a, b| a.1.total_cmp(&b.1));
    let lamp = c.mind.dread.light(at);
    let d = &mut c.mind.dread;
    d.sting -= dt;
    if lamp.is_some() || held.is_some_and(|h| h.1 < SEARS) || indoors(world, at) {
        c.health -= c.species.health() / LASTS * dt;
        if d.sting <= 0.0 {
            (d.sting, c.hurt) = (1.0, 0.0);
        }
    }
    let from = held.map(|h| h.0).or(lamp.map(crate::physics::centre))?;
    Some(retreat(c, world, from, 1.2, dt))
}

/// The light a creature turns away from without harm: a torch in a hand that
/// is closer than `held`, or a lamp.
pub(super) fn glare(c: &mut Creature, world: &World, people: &[Person], held: f32, dt: f32) -> Option<V3> {
    let at = here(c.pos);
    c.mind.dread.look(world, at, dt);
    let torch = people.iter().filter(|p| p.hand == block::TORCH && length(sub(p.pos, c.pos)) < held).map(|p| p.pos).next();
    torch.or(c.mind.dread.light(at).map(crate::physics::centre))
}

fn retreat(c: &mut Creature, world: &World, from: V3, pace: f32, dt: f32) -> Wish {
    let away = normalize([c.pos[0] - from[0], 0.0, c.pos[2] - from[2] + 0.001]);
    let to = add(c.pos, scale(away, 8.0));
    let (x, z) = (floor(to[0]), floor(to[2]));
    let y = super::ground(world, x, z).unwrap_or(floor(c.pos[1]));
    go(c, world, [x, y, z], 1, pace, dt)
}

/// It goes off when it has lost interest.
pub(super) fn leave(c: &mut Creature, world: &World, people: &[Person], dt: f32) -> Option<Wish> {
    let (who, far) = super::mind::nearest(people, c.pos, |_| true)?;
    if far > AWAY || c.mind.dread.bored <= 0.0 || c.hurt < 0.1 {
        return None;
    }
    c.mind.dread.bored -= dt;
    Some(retreat(c, world, who.pos, 0.7, dt))
}

/// Whether it knows about somebody and has not lost interest.
pub(super) fn notices(c: &mut Creature, world: &World, who: &Person, far: f32, dt: f32) -> bool {
    let sees = far < HEARS || far < SEES && reaches(c, world, who);
    let d = &mut c.mind.dread;
    d.bored -= dt;
    d.knows = if sees { REMEMBERS } else { d.knows - dt };
    // Who strikes one has its attention again.
    if c.hurt < 0.1 {
        (d.bored, d.waited) = (0.0, 0.0);
    }
    d.knows > 0.0 && d.bored <= 0.0
}

/// Whether nothing stands between it and somebody.
pub(super) fn reaches(c: &Creature, world: &World, who: &Person) -> bool {
    sight::clear(world, add(c.pos, [0.0, 1.5, 0.0]), add(who.pos, [0.0, 1.3, 0.0]))
}

/// In front of somebody it cannot get to, it stands for a while and goes.
pub(super) fn lurk(c: &mut Creature, world: &World, who: &Person, far: f32, dt: f32) -> Option<Wish> {
    let at = here(who.pos);
    // Its own list of lights ends close to it.
    if !(indoors(world, at) || super::lit(world, at) || who.hand == block::TORCH && far < HELD + 2.5) {
        c.mind.dread.waited = 0.0;
        return None;
    }
    if far > HELD + 5.0 {
        return None;
    }
    c.mind.way.clear();
    let d = &mut c.mind.dread;
    d.waited += dt;
    if d.waited > WAITS {
        d.tire();
    }
    Some(Wish { look: Some(sub(who.pos, c.pos)), ..Wish::default() })
}

/// Never a step into the light or through a door, whatever it wants.
pub(super) fn hold(c: &mut Creature, world: &World, wish: Wish) -> Wish {
    let far = length(wish.go);
    if far < 0.01 || c.mind.dread.shuns(world, here(c.pos)) {
        return wish;
    }
    if !c.mind.dread.shuns(world, here(add(c.pos, scale(wish.go, 0.8 / far)))) {
        return wish;
    }
    c.mind.way.clear();
    Wish { look: Some(wish.look.unwrap_or(wish.go)), ..Wish::default() }
}
