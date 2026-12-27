//! What the story needs of a game: the world, who is there, and a way to tell
//! them something. One of them has the turn, the others wait beside the stage.
//! It knows no window, so a server can play it too.

use alloc::borrow::Cow;
use alloc::vec::Vec;

use super::Campaign;
use crate::beacon::Beacons;
use crate::inventory::Inventory;
use crate::math::*;
use crate::net::server::Member;
pub use crate::net::telling::{line, Cue, Line, Part, Tone};
use crate::physics::train::Seen;
use crate::physics::Cell;
use crate::sim::Sim;

/// Players this close to each other share what happens around them.
const EARSHOT: f32 = 90.0;

pub struct Stage<'a> {
    pub sim: &'a mut Sim,
    pub campaign: &'a mut Option<Campaign>,
    pub beacons: &'a Beacons,
    /// The player who has the turn: number, place, things and bed.
    pub who: u32,
    pub at: V3,
    pub inventory: &'a mut Inventory,
    pub home: Option<Cell>,
    pub others: Vec<Member<'a>>,
    /// What is told, and to whom; to everybody without a number.
    pub cues: Vec<(Option<u32>, Cue)>,
}

/// The same, only to look at.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub sim: &'a Sim,
    pub who: u32,
    pub at: V3,
    pub inventory: &'a Inventory,
    /// The engine this player drives.
    pub cab: Option<&'a Seen>,
}

impl<'a> Stage<'a> {
    /// A stage for these players. None if nobody is there.
    pub fn new(sim: &'a mut Sim, campaign: &'a mut Option<Campaign>, beacons: &'a Beacons, mut crew: Vec<Member<'a>>) -> Option<Self> {
        if crew.is_empty() {
            return None;
        }
        let first = crew.remove(0);
        if let Some(c) = campaign {
            c.turn_to(first.who);
        }
        Some(Self { sim, campaign, beacons, who: first.who, at: first.at, inventory: first.inventory, home: first.home, others: crew, cues: Vec::new() })
    }

    /// Everybody who is there.
    pub fn crew(&self) -> Vec<(u32, V3)> {
        core::iter::once((self.who, self.at)).chain(self.others.iter().map(|m| (m.who, m.at))).collect()
    }

    /// Give the turn to somebody. Their part of the story comes with them.
    pub fn turn_to(&mut self, who: u32) {
        let Some(m) = self.others.iter_mut().find(|m| m.who == who) else { return };
        core::mem::swap(&mut self.who, &mut m.who);
        core::mem::swap(&mut self.at, &mut m.at);
        core::mem::swap(&mut self.inventory, &mut m.inventory);
        core::mem::swap(&mut self.home, &mut m.home);
        if let Some(c) = &mut *self.campaign {
            c.turn_to(who);
        }
    }

    /// Give the turn to whoever is closest to one of these places.
    pub fn closest(&mut self, places: impl IntoIterator<Item = [i32; 2]>) {
        if self.others.is_empty() {
            return;
        }
        let places: Vec<[i32; 2]> = places.into_iter().collect();
        let far = |at: V3| places.iter().map(|p| (p[0] as f32 - at[0]).abs().max((p[1] as f32 - at[2]).abs())).fold(f32::MAX, f32::min);
        if let Some((who, _)) = self.crew().into_iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1))) {
            self.turn_to(who);
        }
    }

    /// The beds of the players, where nobody else moves in.
    pub fn beds(&self) -> Vec<Cell> {
        self.home.into_iter().chain(self.others.iter().filter_map(|m| m.home)).collect()
    }

    pub fn view(&self) -> View<'_> {
        View { sim: self.sim, who: self.who, at: self.at, inventory: self.inventory, cab: engine(self) }
    }

    pub fn near(&mut self, tone: Tone, volume: f32) {
        self.cues.push((Some(self.who), Cue::Near(tone, volume)));
    }

    /// Everybody sees or hears it.
    pub fn all(&mut self, cue: Cue) {
        self.cues.push((None, cue));
    }
}

pub fn place(s: &Stage) -> V3 {
    s.at
}

pub fn own(s: &Stage) -> u32 {
    s.who
}

/// The engine the player drives.
pub fn engine<'a>(s: &'a Stage) -> Option<&'a Seen> {
    let (id, _) = s.sim.riding(s.who)?;
    s.sim.rails.seen.iter().find(|c| c.id == id && crate::block::is_engine(c.kind))
}

/// Told to whoever has the turn.
pub fn say(s: &mut Stage, line: Line) {
    s.cues.push((Some(s.who), Cue::Say(Cow::Borrowed(""), line)));
}

/// Told to whoever has the turn and those close to them.
pub fn nearby(s: &mut Stage, line: Line) {
    let at = s.at;
    let close = s.crew().into_iter().filter(|(_, p)| length(sub(*p, at)) < EARSHOT);
    s.cues.extend(close.map(|(who, _)| (Some(who), Cue::Say(Cow::Borrowed(""), line.clone()))));
}

/// Told to everybody.
pub fn tell(s: &mut Stage, line: Line) {
    s.all(Cue::Say(Cow::Borrowed(""), line));
}
