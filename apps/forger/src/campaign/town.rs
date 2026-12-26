//! Two villages grow: with every load of stone, wood and glass their people
//! put up new houses, and somebody moves in.

use anyos_std::i18n::{t, tf};

use super::floor3;
use crate::land::cabin::Cabin;
use crate::land::town;
use crate::life::homes;
use crate::session::{place, say};
use crate::state::GameState;
use crate::story::tasks::{Need, TOWN};

use alloc::vec::Vec;

pub const STOPS: [i32; 2] = [1, 2];
/// Looks at the tasks between two houses.
const REST: u8 = 8;
/// Blocks around the well that belong to the town.
const REACH: i32 = 140;

#[derive(Default)]
pub struct Town {
    plots: [Vec<(Cabin, i32)>; 2],
    wait: u8,
}

/// So many houses there is material for: the scarcest one counts.
fn paid(s: &GameState, stop: i32) -> usize {
    let Some(c) = &s.campaign else { return 0 };
    if c.story.is_done(TOWN) {
        return town::HOUSES;
    }
    let Some(task) = c.story.open().find(|t| t.number == TOWN) else { return 0 };
    let part = |(i, n): (usize, &Need)| match *n {
        Need::Supply(to, _, most) if to == stop => Some(c.story.handed(TOWN, i) as usize * town::HOUSES / most as usize),
        _ => None,
    };
    task.needs.iter().enumerate().filter_map(part).min().unwrap_or(0)
}

pub fn tick(s: &mut GameState) {
    let at = floor3(place(s));
    let Some(which) = STOPS.iter().position(|k| s.sim.world.lines.village(*k).is_some_and(|v| (v[0] - at[0]).abs().max((v[2] - at[2]).abs()) < REACH)) else { return };
    let ready = paid(s, STOPS[which]);
    let Some(c) = &mut s.campaign else { return };
    c.town.wait = c.town.wait.wrapping_add(1);
    if ready == 0 || c.town.wait % REST != 0 {
        return;
    }
    let world = &mut s.sim.world;
    if c.town.plots[which].is_empty() {
        c.town.plots[which] = town::houses(&world.lines, STOPS[which]);
    }
    let stands = |h: &Cabin| world.modifications.contains_key(&(h.middle[0], h.middle[1], h.middle[2]));
    // One house after the other, not on top of somebody.
    let next = c.town.plots[which].iter().take(ready).find(|(h, _)| !stands(h) && (h.middle[0] - at[0]).abs().max((h.middle[2] - at[2]).abs()) > 6);
    let Some(site) = world.lines.village(STOPS[which]) else { return };
    if let Some((house, deep)) = next {
        // Trees and slopes make room, what players have built stays.
        world.lay(&house.clear());
        world.lay(&house.cells(*deep));
        let name = world.lines.called([site[0], site[2]]).unwrap_or_default();
        say(s, "", &tf("A new house stands in {}.", &[&name]));
        return;
    }
    if c.town.wait % (REST * 4) == 0 && world.is_loaded(site[0], site[2]) {
        let rooms = homes::around(world, site, REACH, s.home).0;
        s.sim.life.settle(site, &rooms);
    }
}
