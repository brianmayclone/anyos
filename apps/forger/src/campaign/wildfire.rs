//! A forest beside water catches fire while the task for it is open. Whoever
//! is there with buckets can stop it, and cut trees out of its way.

use alloc::vec::Vec;
use anyos_std::i18n::t;

use super::floor3;
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::session::{place, say};
use crate::state::GameState;
use crate::story::tasks::Need;
use crate::world::{World, SEA_LEVEL};

/// Seconds between two looks for a forest, and after a fire.
const LOOKS: f32 = 6.0;
const RESTS: f32 = 60.0;
/// Blocks from the player to the first flames.
const FROM: i32 = 18;
const TO: i32 = 46;
/// So close there has to be water, and no village and nothing built.
const WATER: i32 = 32;
const VILLAGE: i32 = 70;
const BUILT: i32 = 24;
/// Crowns that catch fire at once.
const CROWNS: usize = 9;

#[derive(Default)]
pub struct Wildfire {
    wait: f32,
    /// Where it burns.
    pub at: Option<[i32; 2]>,
}

fn crown(world: &World, x: i32, z: i32) -> Option<Cell> {
    let top = world.top(x, z);
    (top - 2..=top + 1).rev().map(|y| [x, y, z]).find(|c| matches!(world.get_block(c[0], c[1], c[2]), block::LEAVES | block::NEEDLES))
}

fn beside_water(world: &World, x: i32, z: i32) -> bool {
    let steps = || (-WATER..=WATER).step_by(4);
    steps().any(|a| steps().any(|b| world.is_loaded(x + a, z + b) && world.get_block(x + a, SEA_LEVEL, z + b) == block::WATER))
}

fn lonely(world: &World, x: i32, z: i32) -> bool {
    let near = world.modifications.range((x - BUILT, i32::MIN, i32::MIN)..=(x + BUILT, i32::MAX, i32::MAX));
    let village = world.village(x, z).is_some_and(|v| (v.pos[0] - x).abs().max((v.pos[2] - z).abs()) < VILLAGE);
    !village && !near.into_iter().any(|(c, id)| (c.2 - z).abs() <= BUILT && *id != block::AIR)
}

/// Crowns of a forest around the player that may burn.
pub fn forest(world: &World, [x, _, z]: Cell) -> Option<Vec<Cell>> {
    let steps = || (-TO..=TO).step_by(6);
    let places = steps().flat_map(|a| steps().map(move |b| (a, b))).filter(|(a, b)| (FROM..=TO).contains(&a.abs().max(b.abs())));
    let mut tried = 0;
    for (a, b) in places {
        let (x, z) = (x + a, z + b);
        if !world.is_loaded(x - 12, z - 12) || !world.is_loaded(x + 12, z + 12) || crown(world, x, z).is_none() {
            continue;
        }
        let near = || (-8..=8).step_by(4);
        let crowns: Vec<Cell> = near().flat_map(|a| near().map(move |b| (a, b))).filter_map(|(a, b)| crown(world, x + a, z + b)).collect();
        if crowns.len() < CROWNS {
            continue;
        }
        tried += 1;
        if lonely(world, x, z) && beside_water(world, x, z) {
            return Some(crowns);
        }
        // The search goes on with the next look.
        if tried > 6 {
            break;
        }
    }
    None
}

pub fn tick(s: &mut GameState, dt: f32) {
    let at = floor3(place(s));
    let Some(c) = &mut s.campaign else { return };
    if !c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Quench(_)))) {
        c.wildfire.at = None;
        return;
    }
    if !s.sim.fire.flames.is_empty() {
        return;
    }
    if c.wildfire.at.take().is_some() {
        c.wildfire.wait = RESTS;
        say(s, "", t("The fire is out."));
        return;
    }
    c.wildfire.wait -= dt;
    let weather = &s.sim.weather;
    if c.wildfire.wait > 0.0 || weather.fall > 0.02 || weather.wet.max(weather.snow) > 0.35 {
        return;
    }
    c.wildfire.wait = LOOKS;
    let Some(crowns) = forest(&s.sim.world, at) else { return };
    let mut lit = 0;
    for cell in &crowns {
        lit += (lit < CROWNS && s.sim.fire.light(&s.sim.world, *cell)) as usize;
    }
    if lit > 0 {
        let [x, y, z] = crowns[0];
        c.wildfire.at = Some([x, z]);
        anyos_std::println!("forger: forest burns at {:?}", [x, y, z]);
        say(s, "", t("Smoke! The forest is burning. Fetch water."));
    }
}
