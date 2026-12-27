//! The story in the world: what it keeps while it is played, and how the game
//! at this machine takes part. The rules stand in `story`, `course` runs them.

pub mod course;
pub mod stage;
#[path = "campaign/debts.rs"]
pub mod debts;
#[path = "campaign/rescue.rs"]
pub mod rescue;
#[path = "campaign/wildfire.rs"]
pub mod wildfire;
pub mod coast;
pub mod wolves;
pub mod ambition;
pub mod bonds;
pub mod post;
pub mod branch;
pub mod express;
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

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use crate::block;
use crate::math::*;
use crate::physics::rail::Inspector;
use crate::session::{place, Session};
use crate::state::GameState;
use crate::story::tasks::{Need, Task};
use crate::story::{Facts, Story, Taker, Who};
use crate::weather::{Kind, APPROACH};

use stage::{Cue, Line, Part, Stage, Tone, View};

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
    /// The task somebody keeps on the picture.
    pub pinned: Option<u8>,
    /// When it was last looked at.
    then: u32,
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
struct Seen {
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
        Self { story, tale: None, joined: 0, inspector: Inspector::default(), homes: Homes::default(), storm: Storm::default(), night: Default::default(), survey: Default::default(), stations: Default::default(), site: Default::default(), stone: Default::default(), flood: Default::default(), town: Default::default(), sun: Default::default(), errands: Default::default(), wildfire: Default::default(), rescue: Default::default(), debts: Default::default(), wolves: Default::default(), second: Default::default(), express: Default::default(), ambition: Default::default(), branch: Default::default(), bonds: Default::default(), post: Default::default(), coast: Default::default(), pinned: None, then: anyos_std::sys::uptime_ms() }
    }

    fn seen(&self) -> Seen {
        Seen { joined: self.joined, homes: self.homes.count, blown: self.storm.over, caught: self.night.caught, dark: self.night.hold > 0.0, staked: self.survey.staked, line: self.survey.line, built: self.stations.built, read: self.site.read, chain: self.stone.chain, sealed: self.stone.sealed, closed: self.stone.closed, dry: self.flood.dry, flooded: self.flood.over, lower: self.flood.lower, ring: self.sun.parts, burns: self.sun.power, cities: self.sun.cities, pages: self.errands.pages, temples: self.errands.temples, sailed: self.errands.sailed as u16, under: self.errands.under, herd: self.errands.herd, kinds: self.errands.kinds, rescued: self.rescue.saved, smuggled: self.debts.runs, trail: self.wolves.found, culled: self.wolves.shot, raids: self.wolves.kept, led: self.wolves.led, shed: self.second.free, second: self.second.home, record: self.second.won, copied: self.ambition.copied, street: self.ambition.street, skill: self.ambition.skill, branch: self.branch.done, cargo: self.branch.cargo, posted: self.post.done, glass: self.errands.glass, swift: self.express.speed as u16, dash: self.express.won, icefish: self.coast.fish, frozen: self.coast.walked as u16, beacon: self.coast.light, voyage: self.coast.trip.map_or(0, |t| t.far as u16), home: self.coast.home }
    }
}

/// Play a scene of the story with the player at this machine.
fn play<R>(s: &mut GameState, scene: impl FnOnce(&mut Stage) -> R) -> R {
    let (at, who) = (place(s), crate::session::own(s));
    let mut stage = Stage { sim: &mut s.sim, campaign: &mut s.campaign, beacons: &s.beacons, who, at, inventory: &mut s.inventory, home: s.home, cues: Vec::new() };
    let out = scene(&mut stage);
    let cues = stage.cues;
    cues.into_iter().for_each(|cue| perform(s, cue));
    out
}

/// A line in the language of this player.
fn wording(line: &Line) -> String {
    let parts: Vec<String> = line.parts.iter().map(|p| match p {
        Part::Text(text) => String::from(t(text)),
        Part::Number(n) => alloc::format!("{}", n),
        Part::Name(name) => name.clone(),
    }).collect();
    let shown: Vec<&dyn core::fmt::Display> = parts.iter().map(|p| p as _).collect();
    tf(line.text, &shown)
}

fn sound(tone: Tone) -> &'static [libsynth::Layer] {
    use crate::audio::sounds;
    match tone {
        Tone::PickUp => sounds::PICK_UP,
        Tone::Voice => sounds::VILLAGER,
        Tone::Saw => sounds::SAW,
        Tone::Splash => sounds::SPLASH,
    }
}

/// Show or play what the story tells.
fn perform(s: &mut GameState, cue: Cue) {
    match cue {
        Cue::Say(who, line) => crate::session::say(s, t(who), &wording(&line)),
        Cue::Near(tone, volume) => _ = s.sound.as_mut().map(|a| a.near(sound(tone), volume)),
        Cue::At(tone, pos, volume, reach) => _ = s.sound.as_mut().map(|a| a.at(sound(tone), pos, volume, reach)),
        Cue::Hour(hour) => crate::render::set_day(s.settings.day_seconds(), hour),
    }
}

/// The letter a story begins with.
pub fn greet(s: &mut GameState) {
    if s.campaign.as_ref().is_some_and(|c| c.story == Story::default()) {
        play(s, |s| course::tale(s, Speaker::Letter, None));
    }
}

/// Somebody still reads the letter; nothing hunts them until then.
pub fn reads(s: &GameState) -> bool {
    s.campaign.as_ref().and_then(|c| c.tale.as_ref()).is_some_and(|t| t.who == Speaker::Letter)
}

/// Somebody was spoken to. False if they have no part in what is open; then
/// they trade like everybody else.
pub fn speak(s: &mut GameState, id: u32) -> bool {
    !matches!(s.session, Session::Guest { .. }) && play(s, |s| course::speak(s, id))
}

/// Whether numbers choose an answer now.
pub fn asks(s: &GameState) -> Option<u8> {
    s.campaign.as_ref().and_then(course::asks)
}

/// Answer the question on the picture.
pub fn choose(s: &mut GameState, way: u8) -> bool {
    play(s, |s| course::choose(s, way))
}

/// Close the talk. False if there is none.
pub fn close(s: &mut GameState) -> bool {
    s.campaign.as_mut().is_some_and(sun::skip) || s.campaign.as_mut().is_some_and(|c| c.tale.take().is_some())
}

/// The engine stands cold until its boiler is mended.
pub fn cold(s: &mut GameState, car: u32) -> bool {
    play(s, |s| course::cold(s, car))
}

/// What can be made: topics that were found out, and the plan of the track
/// wagon, which Jorin has to draw first.
pub fn known(s: &GameState) -> u32 {
    let drawn = s.campaign.as_ref().is_none_or(|c| c.story.is_done(crate::story::tasks::WAGON));
    s.sim.science.research.known | if drawn { crate::inventory::PLAN } else { 0 }
}

/// Twice a second.
pub fn tick(s: &mut GameState) {
    play(s, course::tick);
}

/// Open the diary in a cell.
pub fn read(s: &mut GameState, at: crate::physics::Cell) {
    play(s, |s| ruin::read(s, at));
}

/// Somebody has a fish on the line.
pub fn angled(s: &mut GameState, news: &crate::angling::News) {
    play(s, |s| coast::angled(s, news));
}

/// Somebody has come to an old place.
pub fn arrived(s: &mut GameState, kind: crate::land::Kind) {
    play(s, |s| errands::arrived(s, kind));
}

/// How thick the fog of the plant is at a place, 0 to 1.
pub fn mist(s: &GameState, at: V3) -> f32 {
    s.campaign.as_ref().map_or(0.0, |c| ruin::mist(c, at))
}

/// What a finished task sets going, for scenes that begin after it.
pub fn after(s: &mut GameState, task: u8) {
    play(s, |s| course::after(s, task));
}

/// The ways to the north that are on the map now, with marks left to do.
pub fn ways(s: &GameState) -> Vec<(&survey::Route, u16)> {
    s.campaign.as_ref().map_or_else(Vec::new, survey::shown)
}

/// Places the open tasks lead to.
pub fn targets(s: &GameState) -> Vec<targets::Target> {
    s.campaign.as_ref().map_or_else(Vec::new, |c| targets::of(c, &s.sim))
}

/// Run `f` with what the tasks look at.
pub fn with_facts<R>(s: &GameState, f: impl FnOnce(&Facts) -> R) -> R {
    let seen = s.campaign.as_ref().map_or(Seen::default(), Campaign::seen);
    let view = View { sim: &s.sim, who: crate::session::own(s), at: place(s), inventory: &s.inventory, cab: crate::session::engine(s) };
    course::facts(view, seen, f)
}

/// A new world with a story in it. The train is there, but cold and empty.
pub fn create(seed: u32) -> Option<crate::save::WorldSummary> {
    let of = crate::land::for_story(seed);
    let mut trains = crate::physics::train::Rails::at_the_station(&crate::world::World::with_land(of.seed, of.land));
    for car in trains.iter_mut().flat_map(|t| &mut t.cars) {
        (car.coal, car.water, car.load) = (0, 0.0, (block::AIR, 0));
    }
    let name = String::from(t("The last rail"));
    crate::save::create(&name, of, true, trains, Some(Story::default()))
}

fn floor3(p: V3) -> [i32; 3] {
    p.map(floor)
}
