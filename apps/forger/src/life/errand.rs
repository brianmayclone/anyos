//! Somebody who comes in the dark, fells a mast and runs from everybody who
//! sees them. Who is quick enough catches them.

use alloc::vec::Vec;

use super::mind::{go, nearest};
use super::{ground, Creature, Deed, Person, Wish};
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Errand {
    /// On the way to the foot of a mast, then so many seconds at work there.
    Fells(Cell, f32),
    Flees,
    Caught,
    /// Buried, until somebody comes through; then out to this place.
    Waits(Cell),
    Climbs(Cell),
    /// To and fro between two places, looking for people.
    Paces(Cell, Cell),
    /// Has seen somebody.
    Halts,
    /// A wolf of the story, and a sheep that stays around a place.
    Pack,
    Flock(Cell),
}

/// Seconds the saw needs.
pub const SAWS: f32 = 9.0;
/// Somebody looking this way is noticed from here on, everybody from closer.
const SEEN: f32 = 11.0;
const HEARD: f32 = 5.0;
const CATCH: f32 = 1.8;
/// A guard sees this far ahead, and hears who is this close.
const WATCHES: f32 = 13.0;
const STEPS: f32 = 2.0;
/// Who is so close has dug through to the buried ones.
const FREED: f32 = 5.0;
/// A bit slower than somebody who runs after them.
const PACE: f32 = 1.28;

/// The lantern in his left hand, as long as he does not wait to be spoken to.
pub fn lantern(c: &Creature) -> Option<V3> {
    c.mind.errand.filter(|e| !matches!(e, Errand::Caught | Errand::Waits(_) | Errand::Pack | Errand::Flock(_)))?;
    let side = [c.ahead[2], 0.0, -c.ahead[0]];
    Some(add(c.pos, add(scale(side, 0.34), add(scale(c.ahead, 0.16), [0.0, 0.62, 0.0]))))
}

/// Whether somebody has to stay in the land although nobody is close.
pub(super) fn stays(c: &Creature) -> bool {
    matches!(c.mind.errand, Some(Errand::Waits(_) | Errand::Climbs(_)))
}

fn notices(c: &Creature, who: &Person, far: f32) -> bool {
    let to = sub(c.pos, who.pos);
    far < HEARD || far < SEEN && dot(normalize([who.ahead[0], 0.0, who.ahead[2]]), normalize([to[0], 0.0, to[2]])) > 0.75
}

/// Whether a guard notices somebody: in front of them and with nothing in
/// between, or right beside them.
fn spots(c: &Creature, world: &World, who: &Person, far: f32) -> bool {
    let to = sub(who.pos, c.pos);
    if far < STEPS {
        return true;
    }
    if far > WATCHES || dot(normalize([c.ahead[0], 0.0, c.ahead[2]]), normalize([to[0], 0.0, to[2]])) < 0.7 {
        return false;
    }
    let steps = floor(far * 2.0).max(1);
    let eyes = add(c.pos, [0.0, 1.5, 0.0]);
    let way = add(to, [0.0, -0.2, 0.0]);
    (1..steps).all(|i| {
        let [x, y, z] = cell(add(eyes, scale(way, i as f32 / steps as f32)));
        !world.is_solid(x, y, z)
    })
}

pub(super) fn run(c: &mut Creature, errand: Errand, world: &World, people: &[Person], deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    let near = nearest(people, c.pos, |_| true);
    match errand {
        Errand::Caught => {
            c.mind.way.clear();
            Wish { look: near.map(|(p, _)| sub(p.pos, c.pos)), ..Wish::default() }
        }
        Errand::Waits(out) => {
            if near.is_some_and(|(_, far)| far < FREED) {
                c.mind.errand = Some(Errand::Climbs(out));
            }
            Wish { look: near.filter(|n| n.1 < SEEN).map(|(p, _)| sub(p.pos, c.pos)), ..Wish::default() }
        }
        Errand::Halts => Wish { look: near.map(|(p, _)| sub(p.pos, c.pos)), ..Wish::default() },
        Errand::Paces(to, from) => {
            if near.is_some_and(|(p, far)| spots(c, world, &p, far)) {
                c.mind.errand = Some(Errand::Halts);
                return Wish::default();
            }
            let left = [to[0] as f32 + 0.5 - c.pos[0], 0.0, to[2] as f32 + 0.5 - c.pos[2]];
            // Ways end one cell beside the goal, also across a corner.
            if left[0].abs().max(left[2].abs()) < 1.6 {
                c.mind.errand = Some(Errand::Paces(from, to));
            }
            go(c, world, to, 1, 0.45, dt)
        }
        Errand::Pack | Errand::Flock(_) => Wish::default(),
        Errand::Climbs(out) => go(c, world, out, 1, 0.9, dt),
        Errand::Fells(at, done) => {
            if near.is_some_and(|(p, far)| notices(c, &p, far)) || c.hurt < 4.0 {
                c.mind.way.clear();
                c.mind.errand = Some(Errand::Flees);
                return Wish::default();
            }
            let to = sub(crate::physics::centre(at), c.pos);
            if length([to[0], 0.0, to[2]]) > 1.7 {
                return go(c, world, at, 1, 0.8, dt);
            }
            c.mind.way.clear();
            let done = done + dt;
            c.mind.errand = Some(Errand::Fells(at, done));
            if done >= SAWS {
                deeds.push(Deed::Break(at));
                c.mind.errand = Some(Errand::Flees);
            }
            Wish { look: Some(to), ..Wish::default() }
        }
        Errand::Flees => {
            let Some((who, far)) = near else { return Wish::default() };
            if far < CATCH {
                c.mind.errand = Some(Errand::Caught);
                return Wish::default();
            }
            let away = normalize([c.pos[0] - who.pos[0], 0.0, c.pos[2] - who.pos[2]]);
            // Around water and walls, as straight as it goes.
            let side = [-away[2], 0.0, away[0]];
            let way = [0.0, 0.7, -0.7, 1.6, -1.6].into_iter().find_map(|turn| {
                let to = add(c.pos, scale(normalize(add(away, scale(side, turn))), 12.0));
                let (x, z) = (floor(to[0]), floor(to[2]));
                ground(world, x, z).filter(|y| (*y as f32 - c.pos[1]).abs() < 7.0).map(|y| [x, y, z])
            });
            way.map_or(Wish::default(), |to| go(c, world, to, 2, PACE, dt))
        }
    }
}
