//! The second engine: it stands in a shed that fell in, has to be dug out and
//! mended, comes home over its own rails, and then races against a record.


use alloc::vec::Vec;

use super::Campaign;
use super::stage::{engine, line, place, say, tell, Stage};
use crate::land::Lines;
use crate::block;
use crate::land::shed::{self, Shed};
use crate::math::*;
use crate::story::tasks::{Need, SECOND};

/// So much rubble may stay in the corners.
const REST: usize = 12;
/// The race goes from this stop to the first one.
pub const START: i32 = 3;
/// Whoever leaves the engine for longer has given up.
const OFF: f32 = 90.0;

#[derive(Default)]
pub struct Second {
    /// Looked for once, `Some(None)` if there is no place for it.
    pub shed: Option<Option<Shed>>,
    /// Since the story looked: dug out, at home, and the race was won.
    pub free: bool,
    pub home: bool,
    pub won: bool,
    pub race: Race,
    wait: u8,
}

/// The race of one driver.
#[derive(Default)]
pub struct Race {
    /// Seconds since the start, while it runs.
    pub time: Option<f32>,
    /// How long nobody is aboard.
    off: f32,
    /// At the start, and told so.
    ready: bool,
}

/// Whether an engine is the one in the shed that nobody has mended yet.
pub fn cold(s: &Stage, car: u32) -> bool {
    let Some(c) = &s.campaign else { return false };
    let Some(shed) = c.second.shed.flatten().filter(|_| !c.story.is_done(SECOND)) else { return false };
    s.sim.rails.seen.iter().any(|e| e.id == car && shed.holds(e.pos))
}

/// Where players are looked for.
pub fn places(c: &Campaign, _: &Lines) -> Vec<[i32; 2]> {
    c.second.shed.flatten().map(|d| d.yard()).map(|p| [p[0], p[2]]).into_iter().collect()
}

pub fn tick(s: &mut Stage) {
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let open = |n: fn(&Need) -> bool| c.story.open().flat_map(|t| t.needs).any(n);
    let (digs, homes) = (open(|n| *n == Need::Shed), open(|n| *n == Need::Second));
    // It stays where it is, but has to be known until it is mended.
    if !(digs || homes) && c.story.is_done(SECOND) {
        return;
    }
    if !digs && c.second.shed.is_none() && !c.story.open().any(|t| t.number == SECOND) {
        return;
    }
    let sim = &mut *s.sim;
    let (world, w) = (&mut sim.world, &mut c.second);
    let mut words = None;
    let shed = *w.shed.get_or_insert_with(|| {
        let found = shed::shed(&world.lines);
        if let Some(f) = &found {
            let (rail, look) = f.engine();
            // Only the first time, later it is as somebody has left it.
            if digs && !world.modifications.contains_key(&(rail[0], rail[1], rail[2])) {
                world.lay(&f.cells());
                let number = sim.bodies.number();
                let there = sim.rails.place(world, number, block::LOCO, rail, look);
                sim.rails.drain(number);
                crate::outside::note(format_args!("forger: shed at {:?}, engine {:?}", f.yard(), there));
            }
        }
        found
    });
    let Some(shed) = shed else { return };
    let yard = shed.yard();
    w.wait = w.wait.wrapping_add(1);
    if digs && w.wait % 4 == 0 && length(sub(crate::sim::middle(yard), at)) < 40.0 && world.is_loaded(yard[0], yard[2]) {
        let left = shed.inside().filter(|c| matches!(world.get_block(c[0], c[1], c[2]), block::GRAVEL | block::WOOD_PLANKS)).count();
        if left <= REST && !w.free {
            w.free = true;
            words = Some(line("The rubble is gone. There she stands, and her boiler is whole."));
        }
    }
    if homes {
        // Any engine but the one the world began with.
        w.home |= sim.rails.seen.iter().any(|e| e.kind == block::LOCO && e.id != 1 && !shed.holds(e.pos) && world.lines.at_platform(e.pos.map(floor)) == Some(0));
    }
    if let Some(words) = words {
        tell(s, words);
    }
}

/// How the race of one driver goes.
pub fn race(s: &mut Stage, dt: f32) {
    let aboard = engine(s).map(|e| (e.pos, e.speed));
    let Some(c) = &mut *s.campaign else { return };
    if !c.story.open().flat_map(|t| t.needs).any(|n| matches!(n, Need::Record(_))) {
        c.second.race = Race::default();
        return;
    }
    let world = &s.sim.world;
    let (won, w) = (&mut c.second.won, &mut c.second.race);
    let mut words = None;
    {
        let stop = |p: V3| world.lines.at_stop(p.map(floor));
        w.off = if aboard.is_some() { 0.0 } else { w.off + dt };
        match (&mut w.time, aboard) {
            (None, Some((pos, _))) if stop(pos) == Some(START) => {
                if !core::mem::replace(&mut w.ready, true) {
                    words = Some(line("The clock starts as soon as you leave the stop to the west."));
                }
            }
            (None, Some((pos, speed))) if w.ready && speed.abs() > 0.5 => {
                w.ready = false;
                // Only the way home counts.
                let west = world.lines.village(START).is_some_and(|v| pos[0] < v[0] as f32);
                if west {
                    w.time = Some(0.0);
                    words = Some(line("The clock runs. Eikdal in {} minutes!").number(limit(c.story.open().flat_map(|t| t.needs)) / 60));
                }
            }
            (Some(time), _) => {
                *time += dt;
                let (time, all) = (*time as u32, limit(c.story.open().flat_map(|t| t.needs)));
                let there = aboard.is_some_and(|(pos, _)| stop(pos) == Some(0));
                if there && time <= all {
                    *won = true;
                    w.time = None;
                    words = Some(line("{} minutes and {} seconds. The record is yours.").number(time / 60).number(time % 60));
                } else if there {
                    w.time = None;
                    words = Some(line("{} minutes and {} seconds. Henrik was faster.").number(time / 60).number(time % 60));
                } else if w.off > OFF {
                    w.time = None;
                    words = Some(line("The race is over, nobody is in the cab."));
                }
            }
            _ => {}
        }
    }
    if let Some(words) = words {
        say(s, words);
    }
}

fn limit(needs: impl Iterator<Item = &'static Need>) -> u32 {
    needs.into_iter().find_map(|n| if let Need::Record(all) = n { Some(*all as u32) } else { None }).unwrap_or(0)
}
