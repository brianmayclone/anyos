//! Game: deer and boars hear steps, smell what the wind brings and see what
//! moves before them. Who wants to get close goes slowly and against the wind.

use alloc::vec::Vec;

use super::mind::{go, nearest};
use super::{Creature, Deed, Person, Species, Wish};
use crate::block;
use crate::math::*;
use crate::world::World;

/// Level speed at which somebody is as loud as can be, the usual walk.
const LOUD: f32 = 4.3;
const HEARD: f32 = 17.0;
const SMELT: f32 = 24.0;
const SEEN: f32 = 26.0;
/// Seconds of flight after a fright.
const FRIGHT: f32 = 7.0;

/// What the air carries to the animals.
#[derive(Clone, Copy, Default, Debug)]
pub struct Air {
    /// Level, a strong wind is 1 long.
    pub wind: [f32; 2],
    pub rain: f32,
}

/// Places of people a moment ago and how loud they are, 0 to 1.
#[derive(Default)]
pub struct Steps(Vec<(u32, V3, f32)>);

impl Steps {
    pub fn listen(&mut self, people: &[Person], dt: f32) {
        self.0.retain(|s| people.iter().any(|p| p.id == s.0));
        for p in people {
            match self.0.iter_mut().find(|s| s.0 == p.id) {
                Some((_, before, loud)) => {
                    let way = sub(p.pos, *before);
                    let speed = sqrt(way[0] * way[0] + way[2] * way[2]) / dt.max(0.001);
                    *before = p.pos;
                    // Places of guests come in steps, and a noise rings on.
                    let now = (speed / LOUD).min(1.3);
                    *loud += (now - *loud) * (dt * if now > *loud { 6.0 } else { 2.5 }).min(1.0);
                }
                None => self.0.push((p.id, p.pos, 0.0)),
            }
        }
    }

    pub fn loud(&self, id: u32) -> f32 {
        self.0.iter().find(|s| s.0 == id).map_or(0.0, |s| s.2)
    }
}

pub fn is_game(species: Species) -> bool {
    matches!(species, Species::Deer | Species::Boar)
}

/// Whether nothing solid is between two heads.
fn clear(world: &World, from: V3, to: V3) -> bool {
    let way = sub(to, from);
    let parts = (length(way) * 1.5) as i32 + 1;
    (1..parts).all(|i| {
        let [x, y, z] = cell(add(from, scale(way, i as f32 / parts as f32)));
        let id = world.get_block(x, y, z);
        !world.is_solid(x, y, z) || block::is_glass(id)
    })
}

/// How much an animal notices of somebody, 1 frightens it within a second.
pub fn notices(c: &Creature, world: &World, who: &Person, loud: f32, air: Air) -> f32 {
    let way = sub(who.pos, c.pos);
    let far = length(way).max(0.1);
    // Rain drowns steps and washes the scent away.
    let hears = (loud * HEARD * (1.0 - 0.45 * air.rain) - far).max(0.0) / 6.0;
    let strong = sqrt(air.wind[0] * air.wind[0] + air.wind[1] * air.wind[1]);
    let toward = -(way[0] * air.wind[0] + way[2] * air.wind[1]) / (far * strong.max(0.01));
    let reach = SMELT * (0.4 + strong.min(1.0) * 0.6) * (1.0 - 0.6 * air.rain) * ((toward - 0.35) / 0.65).clamp(0.0, 1.0);
    let smells = (reach - far).max(0.0) / 9.0;
    let before = dot(normalize([way[0], 0.0, way[2]]), c.ahead);
    // With the head in the grass it sees little.
    let open = if c.nod > 0.5 { 0.45 } else { 1.0 };
    let reach = SEEN * open * if before > 0.75 { 1.0 } else if before > -0.3 { 0.6 } else { 0.0 };
    let still = 0.3 + loud.min(1.0) * 0.7;
    let mut sees = (reach * still - far).max(0.0) / 7.0;
    if sees > 0.0 && !clear(world, add(c.pos, [0.0, c.size().1 * 0.9, 0.0]), add(who.pos, [0.0, 1.5, 0.0])) {
        sees = 0.0;
    }
    hears + smells + sees
}

#[derive(Clone, Copy, Default)]
pub struct Wary {
    /// 0 is calm, 1 runs away.
    pub alarm: f32,
    /// Seconds it still runs, and from where.
    pub flees: f32,
    pub(super) from: V3,
    /// A boar that has been hit goes for whoever did it.
    pub rage: f32,
}

/// Look, listen and smell. Returns what to do about it, `None` in peace.
#[allow(clippy::too_many_arguments)]
pub(super) fn beware(c: &mut Creature, world: &World, people: &[Person], steps: &Steps, air: Air, deeds: &mut Vec<Deed>, dt: f32) -> Option<Wish> {
    let most = people
        .iter()
        .map(|p| (notices(c, world, p, steps.loud(p.id), air), *p))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let mut w = c.wary;
    w.flees -= dt;
    w.rage -= dt;
    match most.filter(|m| m.0 > 0.02) {
        Some((much, who)) => {
            w.alarm = (w.alarm + much.min(3.0) * dt).min(1.0);
            w.from = who.pos;
        }
        None => w.alarm = (w.alarm - dt * 0.12).max(0.0),
    }
    let hit = c.hurt < dt * 1.5;
    if hit {
        if let Some((who, _)) = nearest(people, c.pos, |_| true) {
            w.from = who.pos;
        }
        w.rage = if c.species == Species::Boar { 12.0 } else { 0.0 };
    }
    if hit || w.alarm >= 1.0 {
        w.flees = FRIGHT;
        w.alarm = 0.6;
        c.mind.way.clear();
    }
    c.wary = w;
    if w.rage > 0.0 {
        if let Some((who, far)) = nearest(people, c.pos, |p| p.mortal).filter(|p| p.1 < 16.0) {
            if far < 1.4 {
                if c.mind.strike <= 0.0 {
                    c.mind.strike = 1.4;
                    deeds.push(Deed::Strike { person: who.id, damage: 16.0, from: c.pos, by: c.species });
                }
                return Some(Wish { look: Some(sub(who.pos, c.pos)), ..Wish::default() });
            }
            return Some(go(c, world, cell(add(who.pos, [0.0, 0.2, 0.0])), 1, 1.9, dt));
        }
    }
    if w.flees > 0.0 {
        return Some(away(c, world, dt));
    }
    if w.alarm > 0.35 {
        // It stands like a statue and looks there.
        c.mind.way.clear();
        c.farm.lying = false;
        return Some(Wish { look: Some(sub(w.from, c.pos)), ..Wish::default() });
    }
    None
}

/// Run from what has frightened it.
pub(super) fn away(c: &mut Creature, world: &World, dt: f32) -> Wish {
    // A new stretch as soon as the last one is run.
    if c.mind.way.is_empty() {
        let away = sub(c.pos, c.wary.from);
        let turn = ((c.id % 5) as f32 - 2.0) * 0.22;
        let (s, k) = sin_cos(turn);
        let away = normalize([away[0] * k - away[2] * s, 0.0, away[0] * s + away[2] * k + 0.001]);
        let goal = [12.0, 8.0, 5.0].into_iter().find_map(|far| {
            let to = add(c.pos, scale(away, far));
            let (x, z) = (floor(to[0]), floor(to[2]));
            super::ground(world, x, z).map(|y| [x, y, z])
        });
        c.mind.goal = goal.unwrap_or(cell(c.pos));
    }
    let goal = c.mind.goal;
    go(c, world, goal, 1, 2.0, dt)
}

/// What is left of an animal besides its wool: material and number.
pub fn spoils(species: Species) -> &'static [(block::Id, u16)] {
    match species {
        Species::Deer => &[(block::MEAT, 3), (block::HIDE, 1)],
        Species::Boar => &[(block::MEAT, 4), (block::HIDE, 1)],
        Species::Wolf => &[(block::HIDE, 2)],
        Species::Spider => &[(block::ROPE, 1)],
        Species::Blindfish => &[(block::FISH, 1)],
        Species::Shaggy => &[(block::MEAT, 4), (block::HIDE, 2)],
        Species::Woolly => &[(block::MEAT, 2)],
        Species::Hen => &[(block::MEAT, 1), (block::FEATHER, 3)],
        Species::Hopper => &[(block::MEAT, 1), (block::HIDE, 1)],
        _ => &[],
    }
}
