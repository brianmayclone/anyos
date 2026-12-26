//! A helper that wants more: it builds what it was shown, gets better at it,
//! puts up a street, and may go its own way in the end.

use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use super::floor3;
use crate::land::cabin::Cabin;
use crate::land::town;
use crate::life::learn::skill::Skill;
use crate::net::server::HOST;
use crate::session::{place, say};
use crate::state::GameState;
use crate::story::choices::AMBITION;
use crate::story::tasks::Need;

/// Fewer blocks are a wall and no house.
pub const HOUSE: usize = 60;
/// The street stands in this village, and later its own workshop.
pub const STREET: i32 = 3;
pub const WORKSHOP: i32 = 4;
const HOUSES: usize = 5;
const REACH: i32 = 130;
const REST: u8 = 20;

#[derive(Default)]
pub struct Ambition {
    /// Since the story looked: houses it has built, and those in the street.
    pub copied: u16,
    pub street: u16,
    pub skill: u16,
    plots: Option<Vec<(Cabin, i32)>>,
    taught: bool,
    wait: u8,
}

pub fn tick(s: &mut GameState) {
    let at = floor3(place(s));
    let Some(c) = &mut s.campaign else { return };
    let a = &mut c.ambition;
    let known = s.sim.life.lore.of(HOST);
    a.skill = known.skills.level(Skill::Building) as u16;
    let wants = |n: fn(&Need) -> bool| c.story.open().flat_map(|t| t.needs).any(n);
    let (copies, street) = (wants(|n| matches!(n, Need::Copied(_))), wants(|n| matches!(n, Need::Street(_))));
    let built = core::mem::take(&mut known.built);
    let mut words = None;
    for (middle, parts) in built {
        if !copies && !street {
            break;
        }
        if parts < HOUSE {
            words = Some(t("That was a small thing. A whole house has more to it.").into());
        } else if copies {
            a.copied += 1;
            words = Some(t("It stands back and looks at the house. Its own house.").into());
        } else if s.sim.world.lines.at_stop(middle) == Some(STREET) || s.sim.world.lines.village(STREET).is_some_and(|v| (v[0] - middle[0]).abs().max((v[2] - middle[2]).abs()) < REACH) {
            a.street += 1;
            words = Some(t("One more house in the street.").into());
        } else {
            words = Some(t("A good house, but the street is somewhere else.").into());
        }
    }
    match c.story.way(AMBITION) {
        // Its own workshop: one house after the other, whenever somebody comes by.
        Some(0) => {
            a.wait = (a.wait + 1) % REST;
            let world = &mut s.sim.world;
            let near = world.lines.village(WORKSHOP).filter(|v| (v[0] - at[0]).abs().max((v[2] - at[2]).abs()) < REACH);
            if let Some(site) = near.filter(|_| a.wait == 0) {
                let plots = a.plots.get_or_insert_with(|| town::houses(&world.lines, WORKSHOP));
                let next = plots.iter().take(HOUSES).find(|(h, _)| !world.modifications.contains_key(&(h.middle[0], h.middle[1], h.middle[2])) && (h.middle[0] - at[0]).abs().max((h.middle[2] - at[2]).abs()) > 8);
                if let Some((house, deep)) = next {
                    world.lay(&house.clear());
                    world.lay(&house.cells(*deep));
                    let name = world.lines.called([site[0], site[2]]).unwrap_or_default();
                    words = Some(tf("Your helper of old has built a house in {}.", &[&name]));
                }
            }
        }
        Some(_) if !a.taught => {
            // It stays, and knows its trade.
            a.taught = true;
            let done = &mut known.skills.0[Skill::Building as usize];
            *done = done.max(320.0);
        }
        _ => {}
    }
    if let Some(words) = words {
        let words: alloc::string::String = words;
        say(s, "", &words);
    }
}
