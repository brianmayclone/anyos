//! A lake freezes over from its shore. Somebody walks out, cuts a hole, and
//! later in the thaw breaks through.

use super::{fishing, Demo, Scene};
use crate::block;
use crate::math::*;
use crate::state::GameState;

pub fn ice(s: &mut GameState) -> Demo {
    match fishing::bank(s) {
        Some((pos, ahead)) => {
            s.player.move_to(pos[0], pos[1], pos[2]);
            s.player.yaw = atan2(ahead[0], -ahead[2]);
        }
        None => anyos_std::println!("forger: ice no lake"),
    }
    s.inventory.add_block(block::PICKAXE);
    s.inventory.bind(block::PICKAXE);
    Demo::of(Scene::each(work))
}

/// The date, and how much snow lies.
fn date(s: &mut GameState, season: f32, snow: f32) {
    s.sim.weather.set(season, crate::weather::Kind::Clear, 0.0, snow);
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let at = s.player.position();
    let (x, z) = (at.0, at.2);
    if new {
        let by = s.sim.world.ice.strains.first().map_or(0.0, |c| c.by);
        anyos_std::println!("forger: ice {}s season {:.2} shallows {:.1} cm here {:.1} cm strain {:.2} holes {} height {:.2} health {:.0}", second, s.sim.weather.season, s.sim.world.ice.grown, s.sim.world.frozen(x, z), by, s.sim.world.ice.holes.len(), at.1 - s.sim.world.level(), s.vitals.health);
    }
    s.player.forward = false;
    match second {
        0..=5 if new => {
            date(s, 3.03, 0.0);
            s.player.pitch = 0.22;
        }
        6..=10 if new => date(s, 3.24, 0.1),
        11..=14 if new => date(s, 3.5, 0.3),
        // Out on the thick ice.
        15..=19 => s.player.forward = true,
        20..=22 if new => s.player.pitch = 0.75,
        // A hole at the feet, a step away.
        23..=26 => s.mining_active = s.sim.world.ice.holes.is_empty(),
        27..=31 if new => {
            s.mining_active = false;
            s.player.pitch = 0.55;
        }
        // The thaw comes, the ice is thin out here.
        32 if new => {
            date(s, 0.17, 0.0);
            s.player.pitch = 0.4;
        }
        33..=45 => s.player.forward = s.sim.world.ice.holes.is_empty(),
        46..=60 => s.player.ascend = true,
        _ => {}
    }
}
