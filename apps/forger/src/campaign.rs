//! The story in the world: what it keeps while it is played, and how the game
//! at this machine takes part. The rules stand in `story`, `course` runs them.

#[path = "campaign/board.rs"]
pub mod board;
#[path = "campaign/shared.rs"]
pub mod shared;
#[cfg(not(test))]
#[path = "campaign/window.rs"]
mod window;
#[path = "campaign/course.rs"]
pub mod course;
#[path = "campaign/stage.rs"]
pub mod stage;
#[path = "campaign/debts.rs"]
pub mod debts;
#[path = "campaign/rescue.rs"]
pub mod rescue;
#[path = "campaign/wildfire.rs"]
pub mod wildfire;
#[path = "campaign/coast.rs"]
pub mod coast;
#[path = "campaign/wolves.rs"]
pub mod wolves;
#[path = "campaign/ambition.rs"]
pub mod ambition;
#[path = "campaign/bonds.rs"]
pub mod bonds;
#[path = "campaign/post.rs"]
pub mod post;
#[path = "campaign/branch.rs"]
pub mod branch;
#[path = "campaign/express.rs"]
pub mod express;
#[path = "campaign/second.rs"]
pub mod second;
#[path = "campaign/errands.rs"]
pub mod errands;
#[path = "campaign/flood.rs"]
pub mod flood;
#[path = "campaign/night.rs"]
pub mod night;
#[path = "campaign/ruin.rs"]
pub mod ruin;
#[path = "campaign/signs.rs"]
mod signs;
#[path = "campaign/stations.rs"]
pub mod stations;
#[path = "campaign/targets.rs"]
pub mod targets;
#[path = "campaign/stone.rs"]
pub mod stone;
#[path = "campaign/sun.rs"]
pub mod sun;
#[path = "campaign/survey.rs"]
pub mod survey;
#[path = "campaign/town.rs"]
pub mod town;

use alloc::vec::Vec;

use crate::block;
use crate::math::*;
use crate::physics::rail::Inspector;
use crate::story::tasks::{Need, Task};
use crate::story::{Facts, Story, Taker, Who};
use crate::weather::{Kind, APPROACH};


/// Milliseconds a talk stays on the picture, and blocks somebody may go away.
const LASTS: u32 = 45_000;
const NEAR: f32 = 7.0;
/// Blocks around the player that count as built close by.
const ROUND: i32 = 8;
/// How far from the well new houses still belong to the village.
const VILLAGE: i32 = 60;
/// Seconds until an announced storm, and how long it blows.
pub const CALM: f32 = 480.0;
pub const BLOWS: f32 = 170.0;
/// Seconds before it when somebody warns.
const WARNINGS: [f32; 3] = [300.0, 120.0, 30.0];

/// Whose words are on the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Speaker {
    /// The letter at the start.
    Letter,
    Cast(Who),
    /// Somebody at a stop who waits for the train.
    Local(&'static str, i32),
    /// A diary of the plant.
    Page(u8),
    /// A page somebody hid in an old place.
    Sheet(u8),
}

impl Speaker {
    pub fn taker(self) -> Option<Taker> {
        match self {
            Self::Letter | Self::Page(_) | Self::Sheet(_) => None,
            Self::Cast(who) => Some(Taker::Cast(who)),
            Self::Local(_, stop) => Some(Taker::Stop(stop)),
        }
    }
}

/// What is on the picture: somebody's words, or the letter at the start.
pub struct Tale {
    pub who: Speaker,
    pub task: Option<&'static Task>,
    pub since: u32,
    from: V3,
}

/// The story of a world, and what goes along with it while it is played.
pub struct Campaign {
    pub story: Story,
    pub tale: Option<Tale>,
    pub joined: i32,
    inspector: Inspector,
    pub homes: Homes,
    pub storm: Storm,
    pub night: night::Night,
    pub survey: survey::Survey,
    pub stations: stations::Stations,
    pub site: ruin::Site,
    pub stone: stone::Stone,
    pub flood: flood::Flood,
    pub town: town::Town,
    pub sun: sun::Sun,
    pub errands: errands::Errands,
    pub wildfire: wildfire::Wildfire,
    pub rescue: rescue::Rescue,
    pub debts: debts::Debts,
    pub wolves: wolves::Wolves,
    pub second: second::Second,
    pub express: express::Express,
    pub ambition: ambition::Ambition,
    pub branch: branch::Branch,
    pub bonds: bonds::Bonds,
    pub post: post::Post,
    pub coast: coast::Coast,
    /// Whose part of the story is in place, and those of all others.
    whose: u32,
    apart: Vec<(u32, Own)>,
    /// Looks at the tasks so far.
    round: u32,
    /// What a server has told, if this is only the picture a guest has.
    pub board: Option<crate::net::telling::Board>,
    /// The task somebody keeps on the picture.
    pub pinned: Option<u8>,
    /// When it was last looked at.
    then: u32,
}

/// What each player has of their own in the story: a talk, and ways and races
/// that are theirs alone.
#[derive(Default)]
struct Own {
    tale: Option<Tale>,
    errands: errands::Errands,
    express: express::Express,
    post: post::Post,
    coast: coast::Coast,
    race: second::Race,
    rolls: bool,
}

/// Houses that were built in the first village.
#[derive(Default)]
pub struct Homes {
    pub count: u16,
    /// Told the player once what a bed lacks.
    told: Vec<[i32; 3]>,
    wait: u8,
}

/// The storm of the third chapter.
#[derive(Default)]
pub struct Storm {
    /// Seconds since it was announced.
    pub since: f32,
    over: bool,
}

/// What the campaign has counted itself.
#[derive(Clone, Copy, Default)]
pub struct Seen {
    joined: i32,
    homes: u16,
    blown: bool,
    caught: bool,
    /// The line was cut, the villages do not know yet.
    dark: bool,
    staked: [u16; 2],
    line: u16,
    built: [u16; 2],
    read: u16,
    chain: f32,
    sealed: u16,
    closed: u16,
    dry: u16,
    flooded: bool,
    lower: u16,
    ring: [u16; crate::story::tasks::Part::COUNT],
    burns: f32,
    cities: u16,
    pages: u16,
    temples: u16,
    sailed: u16,
    under: u16,
    herd: u16,
    kinds: u16,
    rescued: u16,
    smuggled: u16,
    trail: u16,
    culled: u16,
    raids: u16,
    led: u16,
    shed: bool,
    second: bool,
    record: bool,
    copied: u16,
    street: u16,
    skill: u16,
    branch: bool,
    cargo: u16,
    posted: u16,
    glass: u16,
    swift: u16,
    dash: bool,
    icefish: u16,
    frozen: u16,
    beacon: bool,
    voyage: u16,
    home: bool,
}

impl Campaign {
    pub fn new(story: Story) -> Self {
        Self { story, tale: None, joined: 0, inspector: Inspector::default(), homes: Homes::default(), storm: Storm::default(), night: Default::default(), survey: Default::default(), stations: Default::default(), site: Default::default(), stone: Default::default(), flood: Default::default(), town: Default::default(), sun: Default::default(), errands: Default::default(), wildfire: Default::default(), rescue: Default::default(), debts: Default::default(), wolves: Default::default(), second: Default::default(), express: Default::default(), ambition: Default::default(), branch: Default::default(), bonds: Default::default(), post: Default::default(), coast: Default::default(), whose: 0, apart: Vec::new(), round: 0, board: None, pinned: None, then: anyos_std::sys::uptime_ms() }
    }

    /// Put the part of this player in place.
    fn turn_to(&mut self, who: u32) {
        if self.whose == who {
            return;
        }
        if self.whose != 0 {
            let at = self.apart.iter().position(|a| a.0 == who).unwrap_or_else(|| {
                self.apart.push((who, Own::default()));
                self.apart.len() - 1
            });
            let (id, own) = &mut self.apart[at];
            *id = self.whose;
            core::mem::swap(&mut own.tale, &mut self.tale);
            core::mem::swap(&mut own.errands, &mut self.errands);
            core::mem::swap(&mut own.express, &mut self.express);
            core::mem::swap(&mut own.post, &mut self.post);
            core::mem::swap(&mut own.coast, &mut self.coast);
            core::mem::swap(&mut own.race, &mut self.second.race);
            core::mem::swap(&mut own.rolls, &mut self.branch.rolls);
        }
        self.whose = who;
    }

    /// Forget the parts of everybody who has left.
    fn keep(&mut self, here: &[u32]) {
        self.apart.retain(|(who, _)| here.contains(who));
    }

    fn seen(&self) -> Seen {
        Seen { joined: self.joined, homes: self.homes.count, blown: self.storm.over, caught: self.night.caught, dark: self.night.hold > 0.0, staked: self.survey.staked, line: self.survey.line, built: self.stations.built, read: self.site.read, chain: self.stone.chain, sealed: self.stone.sealed, closed: self.stone.closed, dry: self.flood.dry, flooded: self.flood.over, lower: self.flood.lower, ring: self.sun.parts, burns: self.sun.power, cities: self.sun.cities, pages: self.errands.pages, temples: self.errands.temples, sailed: self.errands.sailed as u16, under: self.errands.under, herd: self.errands.herd, kinds: self.errands.kinds, rescued: self.rescue.saved, smuggled: self.debts.runs, trail: self.wolves.found, culled: self.wolves.shot, raids: self.wolves.kept, led: self.wolves.led, shed: self.second.free, second: self.second.home, record: self.second.won, copied: self.ambition.copied, street: self.ambition.street, skill: self.ambition.skill, branch: self.branch.done, cargo: self.branch.cargo, posted: self.post.done, glass: self.errands.glass, swift: self.express.speed as u16, dash: self.express.won, icefish: self.coast.fish, frozen: self.coast.walked as u16, beacon: self.coast.light, voyage: self.coast.trip.map_or(0, |t| t.far as u16), home: self.coast.home }
    }
}

#[cfg(not(test))]
pub use window::*;

fn floor3(p: V3) -> [i32; 3] {
    p.map(floor)
}
