//! The story in the world: who is spoken to, what changes hands, what the
//! tasks look at, and how a new story begins. The rules stand in `story`.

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
use crate::session::{place, say, Session};
use crate::state::GameState;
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

fn tale(s: &mut GameState, who: Speaker, task: Option<&'static Task>) {
    let from = place(s);
    if let Some(c) = &mut s.campaign {
        c.tale = Some(Tale { who, task, since: anyos_std::sys::uptime_ms(), from });
    }
}

/// The letter a story begins with.
pub fn greet(s: &mut GameState) {
    if s.campaign.as_ref().is_some_and(|c| c.story == Story::default()) {
        tale(s, Speaker::Letter, None);
    }
}

/// Somebody still reads the letter; nothing hunts them until then.
pub fn reads(s: &GameState) -> bool {
    s.campaign.as_ref().and_then(|c| c.tale.as_ref()).is_some_and(|t| t.who == Speaker::Letter)
}

/// Somebody was spoken to. False if they have no part in what is open; then
/// they trade like everybody else.
pub fn speak(s: &mut GameState, id: u32) -> bool {
    if matches!(s.session, Session::Guest { .. }) {
        return false;
    }
    let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) else { return false };
    let name = crate::life::village::NAMES[c.master as u8 as usize % crate::life::village::NAMES.len()];
    let stop = c.mind.home.and_then(|h| s.sim.world.lines.at_stop(h.address.0));
    let who = match (Who::named(name), stop) {
        (Some(who), _) => Speaker::Cast(who),
        (None, Some(stop)) => Speaker::Local(name, stop),
        _ => return false,
    };
    let Some(taker) = who.taker() else { return false };
    let Some(campaign) = &mut s.campaign else { return false };
    let Some(task) = campaign.story.business(taker, |id| s.inventory.count(id)) else {
        return matches!(who, Speaker::Cast(who) if bonds::visit(s, who));
    };
    // Stay and listen.
    c.mind.listen(20.0);
    let again = campaign.tale.as_ref().is_some_and(|t| t.who == who && t.task.is_some_and(|t| t.number == task.number));
    let mut given = false;
    if again {
        let inventory = &mut s.inventory;
        while let Ok((id, n)) = campaign.story.hand(taker, |id| inventory.count(id)) {
            if !inventory.trade((id, n), (block::AIR, 0)) {
                break;
            }
            given = true;
        }
    }
    // Who has nothing with them can still trade.
    if again && !given && matches!(who, Speaker::Local(..)) {
        return false;
    }
    tale(s, who, Some(task));
    if let Some(sound) = &mut s.sound {
        sound.near(if given { crate::audio::sounds::PICK_UP } else { crate::audio::sounds::VILLAGER }, 0.9);
    }
    look(s);
    true
}

/// Whether numbers choose an answer now.
pub fn asks(s: &GameState) -> Option<u8> {
    let c = s.campaign.as_ref()?;
    let task = c.tale.as_ref()?.task?;
    let (choice, _) = c.story.question()?;
    task.needs.contains(&Need::Decide(choice)).then_some(choice)
}

/// Answer the question on the picture.
pub fn choose(s: &mut GameState, way: u8) -> bool {
    let Some(choice) = asks(s) else { return false };
    let Some(c) = &mut s.campaign else { return false };
    if !c.story.decide(choice, way) {
        return false;
    }
    c.tale = None;
    let chosen = &crate::story::choices::CHOICES[choice as usize].ways[way as usize];
    say(s, "", &tf("You have decided: {}", &[&t(chosen.name)]));
    look(s);
    true
}

/// Close the talk. False if there is none.
pub fn close(s: &mut GameState) -> bool {
    sun::skip(s) || s.campaign.as_mut().is_some_and(|c| c.tale.take().is_some())
}

/// The engine stands cold until its boiler is mended.
pub fn cold(s: &mut GameState, car: u32) -> bool {
    if second::cold(s, car) {
        say(s, "", t("The fire box is full of rust. Jorin knows what she needs."));
        return true;
    }
    let cold = s.campaign.as_ref().is_some_and(|c| !c.story.is_done(crate::story::tasks::BOILER));
    if cold {
        say(s, "", t("The boiler is torn. Jorin can mend it."));
    }
    cold
}

/// What can be made: topics that were found out, and the plan of the track
/// wagon, which Jorin has to draw first.
pub fn known(s: &GameState) -> u32 {
    let drawn = s.campaign.as_ref().is_none_or(|c| c.story.is_done(crate::story::tasks::WAGON));
    s.sim.science.research.known | if drawn { crate::inventory::PLAN } else { 0 }
}

/// Twice a second: a talk ends, rails are looked at, tasks may be over.
pub fn tick(s: &mut GameState) {
    let pos = place(s);
    let Some(c) = &mut s.campaign else { return };
    if c.tale.as_ref().is_some_and(|t| anyos_std::sys::uptime_ms().wrapping_sub(t.since) > LASTS || length(sub(t.from, pos)) > NEAR) {
        c.tale = None;
    }
    if c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Join(_)))) {
        if let Some(far) = c.inspector.go(&s.sim.world, 400) {
            c.joined = far;
        }
    }
    let now = anyos_std::sys::uptime_ms();
    let dt = now.wrapping_sub(core::mem::replace(&mut c.then, now)).min(2000) as f32 / 1000.0;
    storm(s, dt);
    homes(s);
    night::tick(s, dt);
    survey::tick(s);
    stations::tick(s);
    ruin::tick(s);
    stone::tick(s, dt);
    flood::tick(s, dt);
    town::tick(s);
    sun::tick(s);
    errands::tick(s);
    wildfire::tick(s, dt);
    rescue::tick(s, dt);
    debts::tick(s, dt);
    wolves::tick(s, dt);
    second::tick(s, dt);
    express::tick(s, dt);
    ambition::tick(s);
    branch::tick(s);
    bonds::tick(s, dt);
    post::tick(s, dt);
    coast::tick(s, dt);
    look(s);
}

/// An announced storm: it is told of, it comes, and it passes.
fn storm(s: &mut GameState, dt: f32) {
    let Some(c) = &mut s.campaign else { return };
    if c.storm.over || !c.story.open().any(|t| t.needs.contains(&Need::Storm)) {
        return;
    }
    let before = c.storm.since;
    let now = before + dt;
    c.storm.since = now;
    let passes = |at: f32| before <= at && now > at;
    if passes(0.0) {
        // Clouds first, and nothing else until then.
        s.sim.weather.brew(Kind::Cloudy, CALM + 60.0);
    }
    if passes(CALM - APPROACH) {
        // One sees it coming.
        s.sim.weather.brew(Kind::Storm, APPROACH + BLOWS + 30.0);
    }
    if passes(CALM) {
        return say(s, "", t("The storm is here."));
    }
    if passes(CALM + BLOWS) {
        c.storm.over = true;
        s.sim.weather.brew(Kind::Cloudy, 120.0);
        return say(s, "", t("The storm has passed."));
    }
    if passes(0.0) || WARNINGS.iter().any(|w| passes(CALM - w)) {
        let left = if passes(0.0) { CALM } else { CALM - now };
        let line = if left < 60.0 { String::from(t("The storm breaks any moment.")) } else { tf("The storm is {} minutes away.", &[&((left / 60.0 + 0.5) as u32)]) };
        say(s, "", &line);
    }
}

/// Count the new houses of the first village, and let people move in.
fn homes(s: &mut GameState) {
    use crate::life::homes::{around, Lack};
    let at = floor3(place(s));
    let Some(c) = &mut s.campaign else { return };
    let wanted = c.story.open().any(|t| t.number == crate::story::tasks::HOUSES);
    if !wanted && !c.story.is_done(crate::story::tasks::HOUSES) || s.sim.world.lines.at_stop(at) != Some(0) {
        return;
    }
    c.homes.wait = c.homes.wait.wrapping_add(1);
    if c.homes.wait % 6 != 0 {
        return;
    }
    let Some(site) = s.sim.world.village(at[0], at[2]).map(|v| v.pos) else { return };
    let (rooms, lacks) = around(&s.sim.world, site, VILLAGE, s.home);
    s.sim.life.settle(site, &rooms);
    let more = rooms.len() as u16 > c.homes.count && wanted;
    c.homes.count = rooms.len() as u16;
    // Tell once what a house beside the player still lacks.
    let near = |b: &[i32; 3]| (0..3).all(|i| (b[i] - at[i]).abs() < 7);
    let lack = lacks.into_iter().find(|(bed, _)| wanted && near(bed) && !c.homes.told.contains(bed));
    if let Some((bed, lack)) = lack {
        c.homes.told.push(bed);
        let line = match lack {
            Lack::Walls => "This house is still open. Close the walls and the roof.",
            Lack::Space => "This room is too small to live in.",
            Lack::Door => "This house needs a door with free ground in front of it.",
            Lack::Light => "This house needs light.",
        };
        return say(s, "", t(line));
    }
    if more {
        say(s, "", t("The house is ready. Somebody is moving in."));
    }
}

/// Name of the village of the line next to a place.
fn near_stop(s: &GameState, at: [i32; 3]) -> String {
    let lines = &s.sim.world.lines;
    let far = |v: &[i32; 3]| (v[0] - at[0]).abs();
    let next = (-1..=12).filter_map(|k| lines.village(k)).min_by_key(far);
    next.and_then(|[x, _, z]| lines.called([x, z])).unwrap_or_default()
}

/// Run `f` with what the tasks look at.
pub fn with_facts<R>(s: &GameState, f: impl FnOnce(&Facts) -> R) -> R {
    let seen = s.campaign.as_ref().map_or(Seen::default(), Campaign::seen);
    facts(s, seen, f)
}

/// `seen` comes along, as the campaign is taken out while it looks.
fn facts<R>(s: &GameState, seen: Seen, f: impl FnOnce(&Facts) -> R) -> R {
    let pos = place(s);
    let [x, y, z] = floor3(pos);
    let world = &s.sim.world;
    let stands = |id: block::Id| {
        let cells = (-ROUND..=ROUND).flat_map(|dx| (-ROUND..=ROUND).flat_map(move |dy| (-ROUND..=ROUND).map(move |dz| (dx, dy, dz))));
        cells.filter(|&(dx, dy, dz)| block::item(world.get_block(x + dx, y + dy, z + dz)) == id).count() as u16
    };
    f(&Facts {
        carries: &|id| s.inventory.count(id),
        stands: &stands,
        joined: seen.joined,
        stop: world.lines.at_stop([x, y, z]),
        depth: world.height(x, z) as f32 - pos[1],
        rides: crate::session::engine(s).is_some_and(|e| e.speed.abs() > 3.0),
        homes: seen.homes,
        water: s.sim.machines.pipes.flowing().filter(|c| (c[0] - x).abs() < 64 && (c[2] - z).abs() < 64).find_map(|c| world.lines.at_stop(c)),
        blown: seen.blown,
        works: &|id| signs::works(s, id, [x, y, z]),
        power: signs::power(s, [x, y, z]),
        lit: if seen.dark { 0 } else { night::lit(s) },
        caught: seen.caught,
        places: s.sim.charts.get(&crate::session::own(s)).map_or(0, |c| c.iter().filter(|c| c.seen).count()) as u16,
        staked: seen.staked,
        line: seen.line,
        built: seen.built,
        read: seen.read,
        known: s.sim.science.research.known,
        chain: seen.chain,
        sealed: seen.sealed,
        closed: seen.closed,
        dry: seen.dry,
        flooded: seen.flooded,
        lower: seen.lower,
        ring: seen.ring,
        burns: seen.burns,
        cities: seen.cities,
        pages: seen.pages,
        temples: seen.temples,
        sailed: seen.sailed,
        under: seen.under,
        above: pos[1].max(0.0) as u16,
        herd: seen.herd,
        kinds: seen.kinds,
        quenched: s.sim.quenched,
        fed: s.sim.boilers.fed,
        icefish: seen.icefish,
        frozen: seen.frozen,
        beacon: seen.beacon,
        voyage: seen.voyage,
        home: seen.home,
        rescued: seen.rescued,
        smuggled: seen.smuggled,
        trail: seen.trail,
        culled: seen.culled,
        raids: seen.raids,
        led: seen.led,
        shed: seen.shed,
        second: seen.second,
        record: seen.record,
        copied: seen.copied,
        street: seen.street,
        skill: seen.skill,
        branch: seen.branch,
        cargo: seen.cargo,
        posted: seen.posted,
        glass: seen.glass,
        swift: seen.swift,
        dash: seen.dash,
        spring: world.lines.north().and_then(|n| n.village).is_some_and(|v| s.sim.machines.pipes.flowing().any(|c| (c[0] - v.pos[0]).abs() < 64 && (c[2] - v.pos[2]).abs() < 64)),
    })
}

fn look(s: &mut GameState) {
    let Some(mut c) = s.campaign.take() else { return };
    let chapter = c.story.chapter();
    let over = facts(s, c.seen(), |f| c.story.check(f));
    c.errands.counted();
    c.coast.counted();
    c.coast.home = false;
    c.rescue.saved = 0;
    c.post.done = 0;
    c.debts.runs = 0;
    (c.ambition.copied, c.ambition.street) = (0, 0);
    (c.wolves.found, c.wolves.shot, c.wolves.kept, c.wolves.led) = (0, 0, 0, 0);
    (s.sim.quenched, s.sim.boilers.fed) = (0, 0);
    if !over.is_empty() {
        c.tale = c.tale.take().filter(|t| t.task.is_none_or(|t| !c.story.is_done(t.number)));
    }
    let now = c.story.chapter();
    s.campaign = Some(c);
    for task in &over {
        say(s, "", &tf("Task done: {}", &[&t(task.name)]));
        if let Some((id, n)) = task.gift {
            (0..n).for_each(|_| {
                s.inventory.add_block(id);
            });
            say(s, "", &tf("You get: {}", &[&t(block::name(id))]));
        }
        night::after(s, task.number);
        stone::after(s, task.number);
        sun::after(s, task.number);
    }
    if now > chapter {
        let name = crate::story::tasks::CHAPTERS[now as usize - 1];
        say(s, "", &tf("Chapter {}: {}", &[&now, &t(name)]));
    }
    if let Some(sound) = s.sound.as_mut().filter(|_| !over.is_empty()) {
        sound.near(crate::audio::sounds::PICK_UP, 1.0);
    }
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
