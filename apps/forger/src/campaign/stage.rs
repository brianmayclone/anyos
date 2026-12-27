//! What the story needs of a game: the world, who is there, and a way to tell
//! them something. It knows no window, so a server can play it too.

use alloc::string::String;
use alloc::vec::Vec;

use super::Campaign;
use crate::beacon::Beacons;
use crate::inventory::Inventory;
use crate::math::V3;
use crate::physics::train::Seen;
use crate::physics::Cell;
use crate::sim::Sim;

/// A part of a line that is put in where it says `{}`.
#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    /// A text of the game, everybody reads it in their language.
    Text(&'static str),
    Number(u32),
    /// A name, the same in every language.
    Name(String),
}

/// Something that is told, not translated yet.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub text: &'static str,
    pub parts: Vec<Part>,
}

pub fn line(text: &'static str) -> Line {
    Line { text, parts: Vec::new() }
}

impl Line {
    fn with(mut self, part: Part) -> Self {
        self.parts.push(part);
        self
    }

    pub fn text(self, text: &'static str) -> Self {
        self.with(Part::Text(text))
    }

    pub fn number(self, n: u32) -> Self {
        self.with(Part::Number(n))
    }

    pub fn name(self, name: String) -> Self {
        self.with(Part::Name(name))
    }
}

/// Sounds the story makes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    PickUp,
    Voice,
    Saw,
    Splash,
}

/// What players see and hear of the story.
#[derive(Clone, PartialEq, Debug)]
pub enum Cue {
    /// Who says it, nobody if empty.
    Say(&'static str, Line),
    /// Beside the player, and how loud.
    Near(Tone, f32),
    /// In the world: how loud, and where it has half of that.
    At(Tone, V3, f32, f32),
    /// The sun goes to this hour.
    Hour(f32),
}

pub struct Stage<'a> {
    pub sim: &'a mut Sim,
    pub campaign: &'a mut Option<Campaign>,
    pub beacons: &'a Beacons,
    /// The player the story looks at: number, place, things and bed.
    pub who: u32,
    pub at: V3,
    pub inventory: &'a mut Inventory,
    pub home: Option<Cell>,
    pub cues: Vec<Cue>,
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

impl Stage<'_> {
    pub fn view(&self) -> View<'_> {
        View { sim: self.sim, who: self.who, at: self.at, inventory: self.inventory, cab: engine(self) }
    }

    pub fn near(&mut self, tone: Tone, volume: f32) {
        self.cues.push(Cue::Near(tone, volume));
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

pub fn say(s: &mut Stage, line: Line) {
    s.cues.push(Cue::Say("", line));
}
