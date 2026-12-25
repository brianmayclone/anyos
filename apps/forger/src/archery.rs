//! Bow and arrow: the longer the string is drawn the faster it flies, in an
//! arc, slowed by air and water. It stays where it hits, and it can burn.

use alloc::vec::Vec;

use crate::block::{self, MaterialKind};
use crate::life::Life;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Seconds until the string is all the way back.
pub const DRAWN: f32 = 0.9;
const WEAK: f32 = 9.0;
const STRONG: f32 = 27.0;
const GRAVITY: f32 = 9.8;
/// Seconds an arrow stays where it is.
const STAYS: f32 = 90.0;
pub const MOST: usize = 64;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Held {
    Flies,
    /// In a block.
    Block(Cell),
    /// In an animal: its number and the place in its own view.
    Beast(u32, V3),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrow {
    pub id: u32,
    pub by: u32,
    pub pos: V3,
    /// Way per second, afterwards the direction it points to.
    pub vel: V3,
    pub held: Held,
    pub burns: bool,
    age: f32,
}

impl Arrow {
    /// One a server tells about.
    pub fn shown(id: u32, pos: V3, vel: V3, held: Held, burns: bool) -> Self {
        Self { id, by: 0, pos, vel, held, burns, age: 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    Hit { creature: u32, damage: f32, from: V3, pos: V3 },
    /// It is in a block now.
    Lands { cell: Cell, pos: V3, burns: bool },
    /// It broke on a stone.
    Breaks(V3),
    /// Somebody has it back.
    Found { person: u32 },
    /// Its animal is no more.
    Falls(V3),
}

#[derive(Default)]
pub struct Archery {
    pub arrows: Vec<Arrow>,
    /// People with a drawn bow and for how long.
    pub draws: Vec<(u32, f32)>,
    next: u32,
}

impl Archery {
    pub fn draw(&mut self, person: u32) {
        if !self.draws.iter().any(|d| d.0 == person) {
            self.draws.push((person, 0.0));
        }
    }

    /// How far a string is back, 0 to 1.
    pub fn pull(&self, person: u32) -> f32 {
        self.draws.iter().find(|d| d.0 == person).map_or(0.0, |d| {
            let t = (d.1 / DRAWN).min(1.0);
            t * (2.0 - t)
        })
    }

    pub fn relax(&mut self, person: u32) {
        self.draws.retain(|d| d.0 != person);
    }

    /// Let go. False if the string was hardly drawn.
    pub fn loose(&mut self, person: u32, eye: V3, look: V3) -> bool {
        let pull = self.pull(person);
        self.relax(person);
        if pull < 0.2 {
            return false;
        }
        if self.arrows.len() >= MOST {
            self.arrows.remove(0);
        }
        self.next += 1;
        let look = normalize(look);
        // From beside the cheek, not out of the eye.
        let right = normalize(cross(look, [0.0, 1.0, 0.0]));
        let pos = add(eye, add(scale(look, 0.5), add(scale(right, 0.08), [0.0, -0.07, 0.0])));
        self.arrows.push(Arrow { id: self.next, by: person, pos, vel: scale(look, WEAK + STRONG * pull), held: Held::Flies, burns: false, age: 0.0 });
        true
    }

    /// Between two messages of a server: strings go on, arrows fly on.
    pub fn follow(&mut self, dt: f32) {
        self.draws.iter_mut().for_each(|d| d.1 += dt);
        for a in self.arrows.iter_mut().filter(|a| a.held == Held::Flies) {
            a.vel[1] -= GRAVITY * dt;
            a.pos = add(a.pos, scale(a.vel, dt));
        }
    }

    /// `lights` tells whether an arrow catches fire at a place.
    pub fn step(&mut self, world: &World, life: &Life, people: &[(u32, V3)], random: &mut Random, lights: impl Fn(V3) -> bool, dt: f32) -> Vec<Sign> {
        const PARTS: usize = 5;
        let mut signs = Vec::new();
        self.draws.iter_mut().for_each(|d| d.1 += dt);
        self.draws.retain(|d| people.iter().any(|p| p.0 == d.0));
        self.arrows.retain_mut(|a| {
            a.age += dt;
            match a.held {
                Held::Flies => {
                    let dt = dt / PARTS as f32;
                    for _ in 0..PARTS {
                        let [x, y, z] = cell(a.pos);
                        let wet = world.get_block(x, y, z) == block::WATER;
                        a.burns = !wet && (a.burns || lights(a.pos));
                        let speed = length(a.vel);
                        let drag = if wet { 5.0 } else { 0.004 * speed };
                        a.vel = scale(a.vel, 1.0 - (drag * dt).min(0.9));
                        a.vel[1] -= GRAVITY * dt * if wet { 0.3 } else { 1.0 };
                        a.pos = add(a.pos, scale(a.vel, dt));
                        let ray = normalize(a.vel);
                        if let Some(c) = life.creatures.iter().find(|c| !c.is_down() && touches(c.pos, c.size(), a.pos)) {
                            let (_, height) = c.size();
                            // Head and heart count more.
                            let local = sub(a.pos, c.pos);
                            let head = local[1] > height * 0.72 && dot([local[0], 0.0, local[2]], c.ahead) > 0.0;
                            let damage = length(a.vel) * if head { 1.5 } else { 0.85 };
                            signs.push(Sign::Hit { creature: c.id, damage, from: sub(a.pos, ray), pos: a.pos });
                            let side = cross(c.ahead, [0.0, 1.0, 0.0]);
                            let own = |v: V3| [dot(v, side), v[1], dot(v, c.ahead)];
                            // A bit inside, seen from the animal.
                            a.held = Held::Beast(c.id, own(scale(local, 0.8)));
                            a.vel = own(ray);
                            a.age = 0.0;
                            return true;
                        }
                        let c = cell(a.pos);
                        let id = world.get_block(c[0], c[1], c[2]);
                        if block::is_solid(id) {
                            if matches!(block::material_kind(id), MaterialKind::Stone | MaterialKind::Metal) && random.unit() < 0.5 {
                                signs.push(Sign::Breaks(a.pos));
                                return false;
                            }
                            signs.push(Sign::Lands { cell: c, pos: a.pos, burns: a.burns });
                            (a.held, a.vel, a.age) = (Held::Block(c), ray, 0.0);
                            return true;
                        }
                    }
                    a.age < 20.0 && a.pos[1] > -10.0
                }
                Held::Block([x, y, z]) => {
                    if let Some(p) = people.iter().find(|p| a.age > 0.6 && length(sub(a.pos, add(p.1, [0.0, 0.8, 0.0]))) < 1.7) {
                        signs.push(Sign::Found { person: p.0 });
                        return false;
                    }
                    if !world.is_solid(x, y, z) {
                        (a.held, a.vel) = (Held::Flies, [0.0, -0.1, 0.0]);
                    }
                    a.burns &= a.age < 6.0;
                    a.age < STAYS
                }
                Held::Beast(id, _) => {
                    let there = life.creatures.iter().any(|c| c.id == id);
                    if !there {
                        signs.push(Sign::Falls(a.pos));
                    } else if let Some((pos, _)) = place(a, life) {
                        a.pos = pos;
                    }
                    there && a.age < STAYS
                }
            }
        });
        signs
    }
}

/// Seconds a string must be held to be that far back.
pub fn held_for(pull: f32) -> f32 {
    DRAWN * (1.0 - sqrt((1.0 - pull).max(0.0)))
}

fn touches(at: V3, (half, height): (f32, f32), p: V3) -> bool {
    let d = sub(p, at);
    d[0] * d[0] + d[2] * d[2] < (half + 0.12) * (half + 0.12) && d[1] > 0.0 && d[1] < height + 0.05
}

/// Where an arrow is and where it points to, also in a moving animal.
pub fn place(a: &Arrow, life: &Life) -> Option<(V3, V3)> {
    let Held::Beast(id, at) = a.held else { return Some((a.pos, normalize(a.vel))) };
    let c = life.creatures.iter().find(|c| c.id == id)?;
    let (pos, turn) = c.frame();
    let out = |v: V3| turn.apply([v[0], v[1], -v[2]]);
    Some((add(pos, out(at)), out(a.vel)))
}
