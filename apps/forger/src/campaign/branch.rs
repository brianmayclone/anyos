//! A railway of one's own: from any stop of the line to a village that no
//! train has ever come to. The ride itself proves the track.

use anyos_std::i18n::t;

use crate::block;
use crate::land::remote::Search;
use crate::math::*;
use crate::session::{engine, place, say};
use crate::state::GameState;
use crate::story::tasks::Need;

/// Close enough to its well.
const THERE: f32 = 60.0;

#[derive(Default)]
pub struct Branch {
    /// Villages to choose from, the nearest first.
    pub goals: Search,
    /// Which one it became.
    pub goal: Option<[i32; 2]>,
    pub done: bool,
    pub cargo: u16,
    /// Rolling since a stop of the line.
    rolls: bool,
}

fn flat(p: V3, [x, z]: [i32; 2]) -> f32 {
    length([p[0] - x as f32, 0.0, p[2] - z as f32])
}

pub fn tick(s: &mut GameState) {
    let cab = engine(s).map(|e| (e.pos, e.speed));
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let wants = |n: fn(&Need) -> bool| c.story.open().flat_map(|t| t.needs).any(n);
    let (rides, loads) = (wants(|n| *n == Need::Branch), wants(|n| matches!(n, Need::Cargo(_))));
    let b = &mut c.branch;
    if !rides && !loads {
        b.rolls = false;
        return;
    }
    let lines = &s.sim.world.lines;
    b.goals.go(lines, 4);
    let mut words = None;
    if rides {
        match cab {
            Some((pos, _)) if lines.at_stop(pos.map(floor)).is_some() => {
                if !core::mem::replace(&mut b.rolls, true) {
                    words = Some(t("Off you go. Stay in the cab until you are there."));
                }
            }
            Some((pos, _)) if b.rolls => {
                if let Some(goal) = b.goals.found().find(|g| flat(pos, *g) < THERE) {
                    (b.done, b.goal) = (true, Some(goal));
                    words = Some(t("People come out of their doors. Nobody here has ever seen a train."));
                }
            }
            Some(_) => {}
            None => b.rolls = false,
        }
    }
    if loads {
        // After loading a world the goal is the one with a waggon in it.
        let near = b.goals.found().filter(|g| flat(at, *g) < 200.0);
        let load = |g: [i32; 2]| s.sim.rails.seen.iter().filter(|w| w.kind == block::HOPPER && w.load.0 == block::COAL_ORE && flat(w.pos, g) < THERE).map(|w| w.load.1).sum::<u16>();
        b.cargo = near.map(load).max().unwrap_or(0);
    }
    if let Some(words) = words {
        say(s, "", words);
    }
}
