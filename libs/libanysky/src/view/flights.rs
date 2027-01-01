//! What the player owns in the air: drones, airships on their lines, the
//! ferry and the rockets.

use alloc::vec::Vec;

use super::models::Looker;
use super::scene::{middle, Craft, Painter, REACH};
use super::shape::{Shape, FIRE};
use super::sprites::{Face, Sprites};
use super::{bodies, ship, vehicles};
use crate::math::*;
use crate::rules::carts::{Cart, Trip, LOADING};
use crate::rules::island::{Ground, SIDE};
use crate::rules::relay::ISLE;
use crate::rules::ships::{Class, Ship};
use crate::rules::sites::Site;
use crate::rules::space::Mission;
use crate::rules::{Kind, World};

/// Seconds from the quay until a ship is out of sight.
const GLIDE: f32 = 18.0;
/// Seconds until a rocket is.
const RISE: f32 = 14.0;

/// Where a ship is that lies here or is near, from 0 at the quay to 1 far
/// away, and whether it leaves.
fn near(world: &World, s: &Ship, glide: f32) -> Option<(f32, bool)> {
    if s.new {
        return None;
    }
    if s.stands {
        return (s.ends[usize::from(s.at)] == world.here).then_some((0.0, true));
    }
    let gone = world.now.saturating_sub(s.since) as f32 / 1000.0;
    let left = s.until.saturating_sub(world.now) as f32 / 1000.0;
    let to = s.ends[usize::from(s.at)] == world.here;
    let from = s.ends[usize::from(1 - s.at)] == world.here;
    if from && gone < glide { Some((gone / glide, true)) } else if to && left < glide { Some((left / glide, false)) } else { None }
}

impl Painter {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flights(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals]: [&mut Sprites; 2], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        self.drones(world, by, s, [&mut *smoke, &mut *signals], crafts, face, t, signs, light);
        let docks: Vec<_> = world.all().filter(|(_, b)| b.kind == Kind::Dock).map(|(_, b)| b).collect();
        let mut place = 0;
        for (n, ship) in world.ships.iter().enumerate().filter_map(|(n, s)| Some((n, s.as_ref()?))) {
            if ship.class == Class::Ferry || !ship.ends.contains(&world.here) {
                continue;
            }
            // Each one has a buoy of its own, behind the traders at the quay.
            let Some(dock) = docks.get(place % docks.len().max(1)) else { break };
            let row = place / docks.len();
            place += 1;
            let Some((k, leaves)) = near(world, ship, GLIDE) else { continue };
            let side = dock.around().find(|([x, y], _)| world.field(*x, *y).ground == Ground::Sky).map_or(0, |a| a.1);
            let [ox, oy] = World::neighbour(0, 0, side).map(|v| v as f32);
            let m = middle(world, dock);
            let away = 5.4 + 2.5 * (row / 3) as f32 + k * 10.0;
            let edge = [-oy, ox];
            // Leaves ahead, comes from behind.
            let far = (row % 3) as f32 * 4.6 - 1.0 + k * k * 80.0 * if leaves { 1.0 } else { -1.0 };
            let p = [m[0] + ox * away + edge[0] * far, m[1] + 0.35 + k * k * 16.0 + 0.07 * sin(t * 0.8 + n as f32), m[2] + oy * away + edge[1] * far];
            self.airship(by, s, smoke, crafts, face, t, signs, light, p, atan2(-edge[1], edge[0]), ship::look(ship));
            if ship.class == Class::Crane && by.dot(p, REACH).is_some() {
                let turn = atan2(-edge[1], edge[0]);
                if let Some(kit) = ship.kit {
                    crafts.push((Craft::Hung(kit.kind, kit.level), [p[0], p[1] + ship::HUNG, p[2]], turn));
                }
                s.within(mul(&moved(p), &turned(1, turn)), |s| ship::ropes(s, ship.kit.map(|k| k.kind.size(0))));
            }
        }
        if world.site == Site::Wreck {
            // The freighter that came down here, its ship deep in the rock.
            let mid = SIDE as f32 / 2.0;
            crafts.push((Craft::Ship(1), [mid - 3.5, -1.15, mid - 8.0], 0.35));
        }
        self.rockets(world, by, s, smoke, crafts, face, t, signs, light);
    }

    #[allow(clippy::too_many_arguments)]
    fn airship(&self, by: &Looker, s: &mut Shape, smoke: &mut Sprites, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3, p: V3, turn: f32, look: u32) {
        let Some(dot) = by.dot(p, REACH) else { return };
        s.dot = dot;
        let m = mul(&moved(p), &turned(1, turn));
        crafts.push((Craft::Ship(look), p, turn));
        s.within(m, |s| ship::propellers(s, look, t));
        if !signs && !self.simple {
            smoke.puffs(face, point(&m, ship::vent(look)), t + (look % 16) as f32, true, 0.45, light);
        }
    }

    /// A drone on its way to another isle or back from there.
    #[allow(clippy::too_many_arguments)]
    fn leaps(&self, world: &World, by: &Looker, s: &mut Shape, crafts: &mut Vec<(Craft, V3, f32)>, d: &Cart, rest: V3, t: f32) {
        let (from, to) = (world.site.place().at, world.site_of((d.other - ISLE) as u8).place().at);
        let way = normalize([(to[0] - from[0]) as f32, 0.0, (to[1] - from[1]) as f32]);
        let out = d.trip == Trip::Out;
        let gone = if out { world.now.saturating_sub(d.since + LOADING) } else { d.until.saturating_sub(world.now) } as f32 / 1000.0;
        let far = gone * 3.0;
        if far > 70.0 {
            return;
        }
        let p = [rest[0] + way[0] * far, rest[1] + 3.5 * smooth(0.0, 12.0, far) + 0.05 * sin(t * 3.0), rest[2] + way[2] * far];
        let Some(dot) = by.dot(p, 0.5) else { return };
        s.dot = dot;
        let turn = atan2(-way[2], way[0]) + if out { 0.0 } else { PI };
        crafts.push((Craft::Drone, p, turn));
        s.within(mul(&moved(p), &turned(1, turn)), |s| vehicles::drone(s, d.load.map(|l| l.0), t));
    }

    #[allow(clippy::too_many_arguments)]
    fn drones(&self, world: &World, by: &Looker, s: &mut Shape, [smoke, signals]: [&mut Sprites; 2], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        for (n, tower) in world.all().filter(|(_, b)| b.kind == Kind::Drones) {
            let home = middle(world, tower);
            for (c, d) in tower.carts.iter().enumerate() {
                let a = c as f32 * PI / 2.0 + PI / 4.0;
                let rest = [home[0] + cos(a) * 0.5, home[1] + 1.98, home[2] + sin(a) * 0.5];
                if d.other >= ISLE && d.trip != Trip::Idle {
                    self.leaps(world, by, s, crafts, d, rest, t + c as f32);
                    continue;
                }
                let goal = world.building(d.other).filter(|_| d.trip != Trip::Idle).map(|b| middle(world, b));
                let (p, turn) = match goal {
                    Some(goal) => {
                        let whole = (d.until - d.since).saturating_sub(LOADING).max(1) as f32;
                        let k = (((world.now - d.since) as f32 - LOADING as f32).max(0.0) / whole).min(1.0);
                        let out = d.trip == Trip::Out;
                        let k = smooth(0.0, 1.0, if out { k } else { 1.0 - k });
                        let mut p = mix3(rest, [goal[0], goal[1] + 1.5, goal[2]], k);
                        p[1] += (1.6 + 0.5 * (goal[1] - home[1]).abs()) * sin(k * PI) + 0.05 * sin(t * 3.0 + c as f32);
                        let d = scale(sub(goal, home), if out { 1.0 } else { -1.0 });
                        (p, atan2(-d[2], d[0]))
                    }
                    None => (rest, a),
                };
                let Some(dot) = by.dot(p, 0.5) else { continue };
                s.dot = dot;
                let load = d.load.map(|l| l.0);
                let spin = if goal.is_some() { t } else { 0.0 };
                crafts.push((Craft::Drone, p, turn));
                s.within(mul(&moved(p), &turned(1, turn)), |s| vehicles::drone(s, load, spin));
                if goal.is_some() && !signs && !self.simple {
                    smoke.puffs(face, point(&mul(&moved(p), &turned(1, turn)), bodies::PIPES[c % 2]), t * 1.4 + c as f32, false, 0.12, light);
                }
                if let Some(good) = load.filter(|_| signs && !self.hide_green) {
                    signals.sign(face, [p[0], p[1] + 0.4, p[2]], 0.3, good as u32 * 31 + u32::from(n), [0.45, 1.0, 0.6, 1.0]);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rockets(&self, world: &World, by: &Looker, s: &mut Shape, smoke: &mut Sprites, crafts: &mut Vec<(Craft, V3, f32)>, face: Face, t: f32, signs: bool, light: V3) {
        let ferry = world.ships.iter().flatten().filter(|s| s.class == Class::Ferry && s.ends.contains(&world.here)).find_map(|s| near(world, s, RISE));
        let started = |m: Mission| world.flights[m as usize].map(|f| world.now.saturating_sub(f.0) as f32 / 1000.0);
        let mut rocket = |craft: Craft, base: V3, k: f32| {
            let p = [base[0] + k * k * 6.0, base[1] + k * k * 150.0, base[2]];
            if k > 0.0 && !signs {
                let long = 0.9 + 0.25 * sin(t * 40.0);
                s.dot = 0.0;
                s.paint(FIRE).tube(p, [p[0], p[1] - long, p[2]], 0.17, 0.02, 8).paint([1.0, 0.95, 0.75, 1.95]).tube(p, [p[0], p[1] - long * 0.6, p[2]], 0.09, 0.01, 8);
                // The cloud it leaves behind.
                for i in 0..if self.simple { 0 } else { 26u32 } {
                    let a = i as f32 / 26.0;
                    let q = mix3([base[0], base[1] - 0.2, base[2]], p, a);
                    let size = 1.0 + (1.0 - a) * (1.0 + k * 5.0);
                    let c = scale(light, 0.95);
                    smoke.puff(face, [q[0] + sin(i as f32 * 2.4) * size * 0.3, q[1], q[2] + cos(i as f32 * 1.7) * size * 0.3], size, i, [c[0], c[1], c[2], 0.55 * (1.0 - k)]);
                }
            }
            if by.dot(p, REACH).is_some() {
                crafts.push((craft, p, 0.0));
            }
        };
        let mid = SIDE as f32 / 2.0;
        if world.site == Site::Orbit {
            let quay = [mid + 13.0, -1.2, mid];
            if let Some((k, _)) = ferry {
                rocket(Craft::Rocket, quay, k);
            }
            if world.ending == 0 {
                match started(Mission::Farship) {
                    Some(gone) if gone < RISE => rocket(Craft::Farship, [mid - 13.0, -1.5, mid], gone / RISE),
                    _ => {}
                }
            }
            return;
        }
        for (i, (_, pad)) in world.all().filter(|(_, b)| b.kind == Kind::Pad).enumerate() {
            let m = middle(world, pad);
            let base = [m[0], m[1] + 0.42, m[2]];
            // One mission after the other leaves from the first tower.
            let gone = [Mission::Satellite, Mission::Station, Mission::Asteroid].into_iter().filter_map(started).fold(f32::MAX, f32::min);
            if i == 0 && gone < RISE {
                rocket(Craft::Rocket, base, gone / RISE);
            } else if let Some((k, _)) = ferry {
                rocket(Craft::Rocket, base, k);
            } else if pad.runs() && gone > RISE + 20.0 {
                rocket(Craft::Rocket, base, 0.0);
            }
        }
    }
}
