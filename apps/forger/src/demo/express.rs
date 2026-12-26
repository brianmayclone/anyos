//! An electric train at the first station: seen from the platform, then a
//! ride along the old line with a wire over it.

use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::{overhead, rail};
use crate::state::GameState;
use crate::world::World;

/// The driver's car.
const LEAD: u32 = 900;
const HOST: u32 = crate::net::server::HOST;
/// Blocks between two masts, and generators beside the substation.
const APART: usize = 20;
const GENERATORS: i32 = 10;

/// Masts along the old line up to its next stop.
fn rig(w: &mut World) -> usize {
    let bed = super::lastrail::bed(w, 1);
    let mut count = 0;
    let mut since = APART - 8;
    for &[x, y, z] in &bed {
        since += 1;
        let Some(shape) = rail::shape(w, [x, y, z]).filter(|s| !(2..6).contains(s)) else { continue };
        if since < APART && !overhead::bends(w, [x, y, z]) {
            continue;
        }
        // North of the rails, or west of them.
        let (foot, side) = if rail::ends(shape)[0].0 % 2 == 1 { ([x, y, z - 1], 2) } else { ([x - 1, y, z], 1) };
        overhead::mast(foot, side).for_each(|([x, y, z], id)| w.set_block(x, y, z, id));
        since = 0;
        count += 1;
    }
    count
}

pub fn express(s: &mut GameState) -> Demo {
    s.sim.rails.trains.clear();
    let Some([x, y, z]) = s.sim.world.lines.home() else { return Demo::of(Scene::Express) };
    let w = &mut s.sim.world;
    let masts = rig(w);
    // Generators in a row, a cable along them and the substation.
    for i in 0..=GENERATORS + 1 {
        for k in -8..=-5 {
            w.set_block(x + 30 + i, y - 1, z + k, CONCRETE);
            (0..4).for_each(|h| w.set_block(x + 30 + i, y + h, z + k, AIR));
        }
        if i > 0 {
            w.set_block(x + 30 + i, y, z - 6, CABLE);
        }
        if i > 1 {
            w.set_block(x + 30 + i, y, z - 7, fueled(TANK));
        }
    }
    w.set_block(x + 30, y, z - 6, SUBSTATION);
    let kinds = [EXPRESS, SALOON, SALOON, SALOON, EXPRESS];
    for (i, kind) in kinds.into_iter().enumerate() {
        let look = [if i == 4 { -1.0 } else { 1.0 }, 0.0, 0.0];
        for back in 0..3 {
            let trains = s.sim.rails.trains.clone();
            let there = s.sim.rails.place(&s.sim.world, LEAD + i as u32, kind, [x + 22 - i as i32 * 4 + back, y, z], look);
            if there.is_ok() && s.sim.rails.trains.len() == 1 {
                break;
            }
            s.sim.rails.trains = trains;
        }
    }
    anyos_std::println!("forger: express {} masts, {} cars", masts, s.sim.rails.trains.iter().map(|t| t.cars.len()).sum::<usize>());
    view(s, [27.0, 1.2, 4.6], [19.0, 1.0, 0.0]);
    Demo::of(Scene::Express)
}

fn view(s: &mut GameState, from: V3, to: V3) {
    let Some(home) = s.sim.world.lines.home() else { return };
    let at = |p: V3| add(home.map(|v| v as f32 + 0.5), p);
    super::errands::look(s, at(from), at(to));
}

pub fn act(s: &mut GameState, second: u32) {
    match second {
        8 => view(s, [31.5, 0.6, 3.6], [22.0, 1.4, 0.0]),
        16 => view(s, [24.0, 2.0, -11.0], [31.0, 1.2, -4.0]),
        24 => {
            s.player.set_flying(false);
            s.sim.rails.handle(HOST, LEAD, AIR, 0);
            s.outside = true;
        }
        48 => s.outside = false,
        60 => s.outside = true,
        _ => {}
    }
    s.player.forward = second > 25;
    if let Some(e) = s.sim.rails.seen.iter().find(|e| e.id == LEAD) {
        let takes: f32 = s.sim.world.traction.values().sum();
        anyos_std::println!("forger: express {}s at {:?} speed={} power={} takes={} wire={}", second, e.pos.map(floor), e.speed, e.steam, takes, e.burns);
    }
}
