//! A reactor and a Tokamak grow at real shores, block by block and as players
//! would have to build them, only faster. Then both run.

use alloc::vec::Vec;

use super::builder::{Builder, Plan, Stage};
use super::{plant_yard, ring_yard, Demo, Scene};
use crate::block::{self, *};
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::tokamak::Wish;

/// Blocks laid in every step.
const HASTE: usize = 3;
/// Steps of the world for every step of the game while concrete sets.
const RUSH: usize = 12;

#[derive(PartialEq, Clone, Copy)]
enum Part {
    Plant,
    Ring,
}

pub struct Way {
    sites: Vec<(Part, Builder, Cell)>,
    now: usize,
    /// Seconds since the last block was laid.
    runs: f32,
    said: u32,
}

impl PartialEq for Way {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

pub fn way(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let home = [x as i32, z as i32];
    let w = &s.sim.world;
    let plant = Plan::shore(w, home, SEA - 2, plant_yard::LAKE, plant_yard::plan);
    // Not where the first one stands.
    let ring = Plan::shore(w, [home[0] + 90, home[1] + 90], SEA, ring_yard::LAKE, ring_yard::plan);
    let middle = |p: &Plan| p.want.iter().find(|w| matches!(*w.1, CORE | HEART)).map(|w| *w.0).unwrap_or([0; 3]);
    let sites = [(Part::Plant, plant), (Part::Ring, ring)].into_iter().filter_map(|(part, plan)| plan.map(|p| (part, middle(&p), p))).map(|(part, at, plan)| (part, Builder::new(plan), at)).collect();
    s.player.set_flying(true);
    s.sim.science.research.known = crate::research::ALL;
    let mut way = Way { sites, now: 0, runs: 0.0, said: 0 };
    way.arrive(s);
    Demo::of(Scene::Way(way))
}

const SEA: i32 = crate::world::SEA_LEVEL;

fn look(s: &mut GameState, at: Cell, from: V3, to: V3) {
    let place = |p: V3| [at[0] as f32 + 0.5 + p[0], at[1] as f32 + p[1], at[2] as f32 + 0.5 + p[2]];
    let (from, to) = (place(from), place(to));
    s.player.move_to(from[0], from[1], from[2]);
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = atan2(-way[1], length([way[0], 0.0, way[2]]));
}

impl Way {
    fn arrive(&mut self, s: &mut GameState) {
        self.runs = 0.0;
        if let Some((part, _, at)) = self.sites.get(self.now) {
            let from = if *part == Part::Plant { [-13.0, 9.0, 13.0] } else { [3.0, 12.0, 18.0] };
            look(s, *at, from, [0.0, 1.0, 0.0]);
        }
    }

    /// Once for every step of the game.
    pub fn step(&mut self, s: &mut GameState) {
        let Some((part, b, at)) = self.sites.get_mut(self.now) else { return };
        let (part, at, dt) = (*part, *at, crate::survival::STEP);
        if !s.sim.world.is_loaded(at[0] + 14, at[2] + 14) || !s.sim.world.is_loaded(at[0] - 14, at[2] - 14) {
            return;
        }
        let by = crate::session::place(s);
        if b.stage != Stage::Done {
            let before = b.stage;
            let wait = matches!(before, Stage::Set | Stage::Flood | Stage::Check);
            b.work(&mut s.sim, by, HASTE, &mut |_| true, dt);
            // The hands wait, so the time may run.
            for _ in 0..RUSH {
                if !wait || b.stage != before {
                    break;
                }
                s.sim.step(&[], false, dt);
                b.work(&mut s.sim, by, HASTE, &mut |_| true, dt);
            }
            if b.stage != before {
                let wrong = b.wrong(&s.sim.world);
                anyos_std::println!("forger: site {} {:?}, {} not right", self.now, b.stage, wrong.len());
                for (c, id, is) in wrong.iter().take(3).filter(|_| matches!(b.stage, Stage::Check | Stage::Done)) {
                    let [x, y, z] = [0, 1, 2].map(|i| c[i] - at[i]);
                    let up: Vec<_> = (-2..=10).map(|h| s.sim.world.get_block(c[0], c[1] + h, c[2])).collect();
                    anyos_std::println!("forger: at {} {} {}: {} instead of {}, column {:?}", x, y, z, block::name(*is), block::name(*id), up);
                }
            }
            if b.stage == Stage::Done {
                b.stoke(&mut s.sim, &mut |_| true);
                // Whoever builds picks up what lies around.
                let lying: Vec<V3> = s.sim.bodies.lying().map(|l| l.1).collect();
                for [x, y, z] in lying {
                    s.sim.bodies.collect([x, y - 0.7, z], dt, |_| true);
                }
                (0..4).for_each(|_| {
                    s.sim.reactors.load(&s.sim.world, at);
                });
                let id = if part == Part::Plant { PANEL } else { CONSOLE };
                s.inventory.gain(id, 1);
            }
            return;
        }
        let was = self.runs;
        self.runs += dt;
        let at_second = |n: f32| was < n && self.runs >= n;
        match part {
            Part::Plant => {
                if at_second(3.0) {
                    s.sim.reactors.rods(at, 0.0);
                }
                if at_second(10.0) {
                    look(s, at, [-2.6, 2.9, 2.4], [0.4, 0.6, -0.4]);
                }
                let power = s.sim.reactors.units.get(&at).map_or(0.0, |u| u.out.power);
                if self.runs > 14.0 && power < 600.0 {
                    // It takes a minute or two until there is steam.
                    (0..RUSH).for_each(|_| {
                        s.sim.step(&[], false, dt);
                    });
                    self.runs = self.runs.min(20.0);
                } else if self.runs > 28.0 {
                    let u = s.sim.reactors.units.get(&at);
                    anyos_std::println!("forger: reactor {:?}", u.map(|u| (u.out.power, u.pumps, u.turbines, u.plant.hull)));
                    self.now += 1;
                    self.arrive(s);
                }
            }
            Part::Ring => {
                // The still needs minutes for a flask, that is shown elsewhere.
                if at_second(1.0) {
                    (0..8).for_each(|_| {
                        s.sim.rings.load(&s.sim.world, at, block::DROPS);
                    });
                }
                let Some(u) = s.sim.rings.units.get(&at) else { return };
                let (cold, lit) = (u.ring.cold, u.ring.lit());
                let wish = match (cold < 20.0, lit) {
                    (false, _) => Wish { field: 0.0, gas: 0.0, heating: 0.0 },
                    (true, false) if u.ring.field < 0.98 => Wish { field: 1.0, gas: 0.0, heating: 0.0 },
                    (true, false) => Wish { field: 1.0, gas: 0.8, heating: 0.75 },
                    (true, true) => Wish { field: 1.0, gas: 0.8, heating: 0.0 },
                };
                let power = u.out.power;
                s.sim.rings.ask(at, wish);
                if !lit {
                    (0..RUSH / 2).for_each(|_| {
                        s.sim.step(&[], false, dt);
                    });
                } else if self.said < 1 {
                    self.said = 1;
                    look(s, at, [3.0, 4.5, 9.0], [0.0, 0.0, 0.0]);
                    anyos_std::println!("forger: ring burns, {} kW", power);
                }
            }
        }
    }
}
