//! A railway line of the land: its first station, a viaduct, a cutting and a
//! tunnel, then a ride with the train that waits there.

use super::{Demo, Scene, Stop};
use crate::math::*;
use crate::physics::rail::{self, Spot};
use crate::state::GameState;

/// Look at the line in several places.
pub fn line(s: &mut GameState) -> Demo {
    let mut stops = alloc::vec::Vec::new();
    s.sim.rails.trains = crate::physics::train::Rails::at_the_station(&s.sim.world);
    let w = &s.sim.world;
    let Some(home) = w.lines.home() else { return Demo::of(Scene::Tour(stops)) };
    let near = |[x, y, z]: [i32; 3], from: V3, to: V3| {
        let p = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
        Stop { from: add(p, from), to: add(p, to) }
    };
    // Look down the cleared platform towards the engine. Across the tracks
    // the water tank and nearby trees can hide the entire train.
    stops.push(near(home, [14.5, 2.8, -3.0], [5.0, 0.1, 0.0]));
    stops.push(near(home, [-15.5, 1.3, -1.6], [0.0, 1.6, -0.6]));
    stops.push(near(home, [24.0, 13.0, 20.0], [0.0, 1.0, -16.0]));
    // Walk along the rails and look for the ground beside them.
    let mut spot = Spot::middle(w, home, [1.0, 0.0, 0.0]);
    let (mut bridge, mut tunnel) = (0, 0);
    let mut before = 0;
    for _ in 0..3000 {
        spot = spot.and_then(|p| p.go(w, 1.0));
        let Some(Spot { cell: c, .. }) = spot else { break };
        let over = c[1] - w.lines.height(c[0], c[2] + 6);
        let ways = w.lines.way(c);
        if ways == 2 && over > 14 && bridge == 0 {
            bridge = 1;
            // From whichever side the land lies low enough to look from.
            let high = |side: f32| w.lines.height(c[0] - 14, c[2] + side as i32);
            let side = if high(24.0) <= high(-24.0) { 24.0 } else { -24.0 };
            let up = (high(side) - c[1]).max(0) as f32 + 15.0; // above the trees
            stops.push(near(c, [-14.0, up, side], [6.0, -4.0, 0.0]));
            stops.push(near(c, [-6.0, 3.0, 2.2], [20.0, 0.0, 0.0]));
        }
        if ways == 1 && before != 1 && tunnel == 0 {
            tunnel = 1;
            stops.push(near(c, [-13.0, 3.0, 0.4], [4.0, 1.5, 0.0]));
            stops.push(near(c, [5.0, 1.5, 0.0], [30.0, 1.0, 0.0]));
        }
        before = ways;
        if bridge + tunnel == 2 {
            break;
        }
    }
    anyos_std::println!("forger: line from {:?}, {} trains, {} views", home, s.sim.rails.trains.len(), stops.len());
    Demo::of(Scene::Tour(stops))
}

/// The mouths of the nearest tunnel from all sides, and its vault.
pub fn portal(s: &mut GameState) -> Demo {
    let mut stops = alloc::vec::Vec::new();
    let w = &s.sim.world;
    let mut spot = w.lines.home().and_then(|home| Spot::middle(w, home, [1.0, 0.0, 0.0]));
    let mut before = 0;
    for _ in 0..6000 {
        spot = spot.and_then(|p| p.go(w, 1.0));
        let Some(Spot { cell: [x, y, z], .. }) = spot else { break };
        let ways = w.lines.way([x, y, z]);
        let p = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
        // Seen along the rails: ahead, up and to the right.
        let mut look = |from: V3, to: V3| {
            let turn = |[a, up, side]: V3| add(p, [a, up, side]);
            stops.push(Stop { from: turn(from), to: turn(to) });
        };
        if ways == 1 && before != 1 {
            look([-15.0, 3.0, 0.0], [0.0, 3.6, 0.0]);
            look([-8.5, 3.4, 3.2], [0.0, 3.6, -0.6]);
            look([-3.2, 1.6, 0.9], [0.0, 3.4, -0.8]);
            look([-26.0, 11.0, 5.0], [0.0, 4.0, 0.0]);
            look([1.5, 1.6, 0.0], [12.0, 2.2, 0.3]);
            look([9.0, 1.6, -0.4], [0.0, 2.0, 0.0]);
        }
        if ways != 1 && before == 1 {
            look([9.0, 2.6, 4.0], [0.0, 3.4, 0.0]);
            look([22.0, 7.0, -2.0], [0.0, 3.0, 0.0]);
            anyos_std::println!("forger: a tunnel ends at {:?}", [x, y, z]);
            break;
        }
        before = ways;
    }
    Demo::of(Scene::Tour(stops))
}

/// Get on the waiting train and drive it east.
pub fn journey(s: &mut GameState) -> Demo {
    if s.sim.rails.trains.is_empty() {
        s.sim.rails.trains = crate::physics::train::Rails::at_the_station(&s.sim.world);
    }
    if let Some([x, y, z]) = s.sim.world.lines.home() {
        s.player.move_to(x as f32 + 8.0, y as f32 + 1.2, z as f32 - 2.0);
    }
    Demo::of(Scene::always(|demo, s, beat| demo.go_far(s, beat.second)))
}

impl Demo {
    pub(super) fn go_far(&mut self, s: &mut GameState, second: u32) {
        let new = second != self.stage;
        self.stage = second;
        let Some(engine) = s.sim.rails.seen.iter().find(|c| c.kind == crate::block::LOCO).cloned() else { return };
        if s.outside && !self.by_hand {
            s.player.yaw = engine.yaw() + 0.75 + sin_cos(second as f32 * 0.02).0 * 0.6;
            s.player.pitch = 0.16;
        }
        if self.by_hand || !new {
            return;
        }
        if second % 5 == 0 {
            let at = engine.pos.map(floor);
            let there = s.sim.world.is_loaded(at[0] + 40, at[2]);
            let ground = rail::shape(&s.sim.world, at).is_some();
            anyos_std::println!("forger: second {} engine at {:?} speed {} steam {} coal {} land ahead {} rails {} trains {}", second, at, (engine.speed * 10.0) as i32, (engine.steam * 100.0) as i32, engine.coal, there, ground, s.sim.rails.trains.len());
        }
        match second {
            2 => {
                s.sim.rails.handle(crate::net::server::HOST, engine.id, crate::block::AIR, 0);
                (s.player.yaw, s.player.pitch) = (core::f32::consts::FRAC_PI_2, 0.08);
            }
            4 => {
                crate::session::call(s, crate::physics::train::Call::Whistle);
                s.player.forward = true;
            }
            30 => s.outside = true,
            _ => {}
        }
    }
}
