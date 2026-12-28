//! The wolves of the north: a trail of prints from the last village to their
//! den. Then they are hunted, kept from the sheep, or led away with meat.

use super::Campaign;
use super::stage::{line, place, nearby, Stage};
use alloc::vec::Vec;

use crate::land::Lines;
use crate::life::errand::Errand;
use crate::life::trail::{heading, steps, way, TRAIL};
use crate::life::{ground, Species};
use crate::math::*;
use crate::physics::Cell;
use crate::clock;
use crate::sim::middle;
use crate::story::tasks::Need;
use crate::world::World;

/// Close enough to have found a place.
const FOUND: f32 = 6.0;
/// From here on wolves and sheep are in the land.
const AWAKE: f32 = 58.0;
const PACK: usize = 5;
/// The sheep of the village, how many have to live, and where they stand.
const SHEEP: usize = 6;
pub const LIVE: usize = 4;
const PASTURE: i32 = 24;
/// Seconds between two raids, how long wolves dare, and where they come from.
const REST: f32 = 25.0;
const DARES: f32 = 75.0;
const FROM: f32 = 44.0;
/// Meat has to lie this close to its place.
const BAIT: f32 = 14.0;

#[derive(Default)]
pub struct Wolves {
    /// Where the trail goes, from the village to the den and beyond.
    pub way: Vec<[i32; 2]>,
    pub pasture: Option<Cell>,
    /// Since the story looked: places, wolves, raids, and places again.
    pub found: u16,
    pub shot: u16,
    pub kept: u16,
    pub led: u16,
    rest: f32,
    /// Seconds a raid lasts, while there is one.
    raid: Option<f32>,
    told: bool,
}

/// Open ground at the edge of the village for the sheep.
fn pasture(world: &World, [wx, wy, wz]: Cell) -> Option<Cell> {
    let level = |x: i32, z: i32| ground(world, x, z).filter(|y| world.is_loaded(x, z) && (y - wy).abs() <= 7);
    [(PASTURE, 0), (-PASTURE, 0), (0, PASTURE), (0, -PASTURE), (PASTURE, 12), (-PASTURE, 12), (12, -PASTURE), (-12, PASTURE)].into_iter().find_map(|(a, b)| {
        let (x, z) = (wx + a, wz + b);
        let y = level(x, z)?;
        let around = [(-4, 0), (4, 0), (0, 4), (0, -4)];
        around.into_iter().all(|(i, k)| level(x + i, z + k).is_some_and(|h| (h - y).abs() <= 2)).then_some([x, y, z])
    })
}

fn flat(at: [i32; 2], p: V3) -> f32 {
    length([at[0] as f32 + 0.5 - p[0], 0.0, at[1] as f32 + 0.5 - p[2]])
}

/// Where players are looked for: at the next place of the task that is open.
pub fn places(c: &Campaign, lines: &Lines) -> Vec<[i32; 2]> {
    let need = c.story.open().flat_map(|t| t.needs).find(|n| matches!(n, Need::Trail(_) | Need::Cull(_) | Need::Raids(_) | Need::Lead(_)));
    let count = need.map_or(0, |n| c.story.counted(*n) as usize);
    let at = |i: usize| c.wolves.way.get(i).copied();
    let place = match need {
        Some(Need::Trail(_)) => at(count),
        Some(Need::Cull(_)) => at(TRAIL - 1),
        Some(Need::Lead(_)) => at(TRAIL + count),
        _ => c.wolves.pasture.map(|p| [p[0], p[2]]),
    };
    place.or_else(|| Some(lines.north()?.village?.pos).map(|p| [p[0], p[2]])).into_iter().collect()
}

pub fn tick(s: &mut Stage, dt: f32) {
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let need = c.story.open().flat_map(|t| t.needs).find(|n| matches!(n, Need::Trail(_) | Need::Cull(_) | Need::Raids(_) | Need::Lead(_))).copied();
    let sim = &mut *s.sim;
    let life = &mut sim.life;
    let world = &sim.world;
    let w = &mut c.wolves;
    life.trail.clear();
    let Some(need) = need else {
        if w.raid.take().is_some() || w.told {
            // It is over, they are animals like all others now.
            life.creatures.iter_mut().filter(|c| matches!(c.mind.errand, Some(Errand::Pack | Errand::Flock(_)))).for_each(|c| c.mind.errand = None);
            w.told = false;
        }
        return;
    };
    let Some(well) = world.lines.north().and_then(|n| n.village).map(|v| v.pos) else { return };
    if w.way.is_empty() {
        w.way = way(world, well);
        crate::outside::note(format_args!("forger: wolves go {:?}", w.way));
    }
    let count = c.story.counted(need) as usize;
    w.rest = (w.rest - dt).max(0.0);
    let is_pack = |m: &crate::life::Creature| m.mind.errand == Some(Errand::Pack);
    let there = life.creatures.iter().filter(|m| is_pack(m) && !m.is_down()).count();
    let mut words = None;
    // Hungry ones at a place, as soon as somebody comes close to it.
    let call = |life: &mut crate::life::Life, to: [i32; 2], n: usize| {
        let far = flat(to, at);
        if there == 0 && (12.0..AWAKE).contains(&far) && world.is_loaded(to[0], to[1]) {
            if let Some(y) = ground(world, to[0], to[1]) {
                life.pack(world, [to[0], y, to[1]], n, Some(Errand::Pack));
            }
        }
    };
    match need {
        Need::Trail(all) => {
            let all = (all as usize).min(w.way.len());
            let Some(next) = w.way.get(count).copied().filter(|_| count < all) else { return };
            let before = if count == 0 { [well[0], well[2]] } else { w.way[count - 1] };
            life.trail = steps(before, next, world, at);
            if flat(next, at) < FOUND {
                w.found += 1;
                words = Some(match w.way.get(count + 1).filter(|_| count + 1 < all) {
                    Some(to) => line("They have rested here. The prints go on {}.").text(heading(next, *to)),
                    None => line("Bones and a hollow in the ground: this is their den."),
                });
            }
        }
        Need::Cull(all) => {
            w.told = true;
            let Some(den) = w.way.get(TRAIL - 1).copied() else { return };
            // Who falls counts once.
            for m in life.creatures.iter_mut().filter(|m| is_pack(m) && m.is_down()) {
                m.mind.errand = None;
                w.shot += 1;
            }
            if w.shot > 0 {
                words = Some(line("One less."));
            }
            call(life, den, PACK.min((all as usize).saturating_sub(count + w.shot as usize)));
        }
        Need::Lead(all) => {
            w.told = true;
            let stage = count.min(all as usize);
            let (Some(from), Some(to)) = (w.way.get(TRAIL - 1 + stage).copied(), w.way.get(TRAIL + stage).copied()) else { return };
            call(life, from, PACK - 1);
            if sim.baited.iter().any(|p| flat(to, *p) < BAIT) {
                w.led += 1;
                words = Some(match w.way.get(TRAIL + stage + 1).filter(|_| stage + 1 < all as usize) {
                    Some(next) => line("They have eaten and follow you. Go on {}.").text(heading(to, *next)),
                    None => line("They sniff the wind and stay. This valley is theirs now."),
                });
            }
            sim.baited.clear();
        }
        Need::Raids(_) => {
            let first = !core::mem::replace(&mut w.told, true);
            if w.pasture.is_none() && length(sub(middle(well), at)) < AWAKE {
                w.pasture = pasture(world, well);
                crate::outside::note(format_args!("forger: sheep at {:?}", w.pasture));
            }
            let Some(yard) = w.pasture.filter(|y| length(sub(middle(*y), at)) < AWAKE && world.is_loaded(y[0], y[2])) else {
                w.raid = None;
                return;
            };
            let dark = crate::rest::dark(clock::hour(crate::outside::uptime()));
            let sheep = life.creatures.iter().filter(|m| matches!(m.mind.errand, Some(Errand::Flock(_))) && !m.is_down()).count();
            if w.raid.is_none() {
                for k in sheep..SHEEP {
                    let (x, z) = (yard[0] + k as i32 % 3 * 2 - 2, yard[2] + k as i32 / 3 * 3 - 1);
                    let Some(y) = ground(world, x, z).filter(|y| (y - yard[1]).abs() < 4) else { continue };
                    life.add(Species::Woolly, [x as f32 + 0.5, y as f32, z as f32 + 0.5]).mind.errand = Some(Errand::Flock(yard));
                }
                if first {
                    words = Some(line("The sheep of the village. Light, fences and a torch in your hand keep wolves away."));
                }
                if dark && w.rest <= 0.0 && sheep == SHEEP {
                    let begin = life.random.unit() * core::f32::consts::TAU;
                    let come = (0..12).find_map(|i| {
                        let (s, c) = sin_cos(begin + i as f32 * 0.55);
                        let (x, z) = (yard[0] + floor(s * FROM), yard[2] + floor(c * FROM));
                        let y = ground(world, x, z).filter(|_| world.is_loaded(x, z) && flat([x, z], at) > 14.0)?;
                        (life.pack(world, [x, y, z], PACK - 1, Some(Errand::Pack)) >= 3).then_some([x, z])
                    });
                    if let Some(come) = come {
                        w.raid = Some(0.0);
                        words = Some(line("A howl {}. They are coming.").text(heading([yard[0], yard[2]], come)));
                    }
                }
            } else if let Some(time) = &mut w.raid {
                *time += dt;
                let over = there == 0 || *time > DARES;
                // Who has been driven off does not come again tonight.
                life.creatures.retain(|m| !(is_pack(m) && (over && !m.is_down() || m.wary.flees > 0.0 && flat([yard[0], yard[2]], m.pos) > 30.0)));
                if sheep < LIVE {
                    (w.raid, w.rest) = (None, REST);
                    life.creatures.retain(|m| !is_pack(m));
                    words = Some(line("Too many sheep are dead. The village brings others, and the wolves will be back."));
                } else if over {
                    (w.raid, w.rest) = (None, REST);
                    w.kept += 1;
                    words = Some(line("The wolves are gone. {} sheep live.").number(sheep as u32));
                }
            }
        }
        _ => {}
    }
    if let Some(words) = words {
        nearby(s, words);
    }
}
