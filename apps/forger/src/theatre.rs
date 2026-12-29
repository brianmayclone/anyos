//! How the game at this machine takes part in the story: it shows and plays
//! what is told, and passes on what the player does. A guest asks the server.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use crate::campaign::stage::{Cue, Line, Part, Stage, Tone, View};
use crate::campaign::sun::Finale;
use crate::campaign::*;
use crate::block;
use crate::math::V3;
use crate::net::protocol::ToServer;
use crate::net::server::Member;
use crate::net::telling::Board;
use crate::session::{place, Session};
use crate::state::GameState;
use crate::story::tasks::{self, FEAST};
use crate::story::{Facts, Story, Who};

/// Play a scene of the story with everybody who is there. The player at this
/// machine has the turn. Guests play nothing, their server does.
fn play<R: Default>(s: &mut GameState, scene: impl FnOnce(&mut Stage) -> R) -> R {
    let mut session = core::mem::replace(&mut s.session, Session::Alone);
    let server = match &mut session {
        Session::Guest { .. } => {
            s.session = session;
            return R::default();
        }
        Session::Host { server, .. } => Some(server),
        Session::Alone => None,
    };
    let lead = Member { who: crate::net::server::HOST, at: place(s), inventory: &mut s.inventory, home: s.home };
    let (out, cues) = shared::act(&mut s.sim, &mut s.campaign, &s.beacons, Some(lead), server, scene);
    s.session = session;
    cues.into_iter().for_each(|cue| perform(s, cue));
    out
}

/// What guests of this game want from the story.
pub fn serve(s: &mut GameState, server: &mut crate::net::server::Server) {
    let lead = Member { who: crate::net::server::HOST, at: place(s), inventory: &mut s.inventory, home: s.home };
    let cues = shared::serve(&mut s.sim, &mut s.campaign, &s.beacons, Some(lead), server);
    cues.into_iter().for_each(|cue| perform(s, cue));
}

/// A line in the language of this player.
fn wording(line: &Line) -> String {
    let parts: Vec<String> = line.parts.iter().map(|p| match p {
        Part::Text(text) => String::from(t(text)),
        Part::Number(n) => alloc::format!("{}", n),
        Part::Name(name) => name.clone(),
    }).collect();
    let shown: Vec<&dyn core::fmt::Display> = parts.iter().map(|p| p as _).collect();
    tf(&line.text, &shown)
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
pub fn perform(s: &mut GameState, cue: Cue) {
    match cue {
        Cue::Say(who, line) => {
            match Who::named(&who) {
                Some(who) if line.parts.is_empty() => crate::voices::tell(s, who.name(), &line.text, String::new()),
                _ => crate::session::say(s, t(&who), &wording(&line)),
            }
        }
        // Whoever is heard with words does not mumble.
        Cue::Near(Tone::Voice, _) if crate::voices::reads(s) => {}
        Cue::Near(tone, volume) => _ = s.sound.as_mut().map(|a| a.near(sound(tone), volume)),
        Cue::At(tone, pos, volume, reach) => _ = s.sound.as_mut().map(|a| a.at(sound(tone), pos, volume, reach)),
        Cue::Hour(hour) => crate::clock::set_day(if s.session.guest().is_some() { s.day_seconds } else { s.settings.day_seconds() }, hour),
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
    play(s, |s| course::speak(s, id))
}

/// Whether numbers choose an answer now.
pub fn asks(s: &GameState) -> Option<u8> {
    // The map temporarily covers the conversation. Never accept an unseen choice.
    if s.sheet.is_some() {
        return None;
    }
    s.campaign.as_ref().and_then(course::asks)
}

/// Answer the question on the picture.
pub fn choose(s: &mut GameState, way: u8) -> bool {
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Choose(way));
        return true;
    }
    play(s, |s| course::choose(s, way))
}

/// Close the talk. False if there is none.
pub fn close(s: &mut GameState) -> bool {
    if s.campaign.as_mut().is_some_and(sun::skip) {
        return true;
    }
    let closed = s.campaign.as_mut().is_some_and(|c| c.tale.take().is_some());
    if let (true, Session::Guest { client, .. }) = (closed, &mut s.session) {
        client.send(ToServer::Hush);
    }
    closed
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
    if let (Session::Guest { .. }, Some(c)) = (&s.session, &mut s.campaign) {
        return board::pass(c, 0.5);
    }
    play(s, course::tick);
    if let Session::Host { server, .. } = &mut s.session {
        shared::show(&mut s.sim, &mut s.campaign, &s.beacons, server);
    }
}

/// Open the diary in a cell.
pub fn read(s: &mut GameState, at: crate::physics::Cell) {
    if let Session::Guest { client, .. } = &mut s.session {
        return client.send(ToServer::Read(at));
    }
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
    let Some(c) = &s.campaign else { return Vec::new() };
    match &c.board {
        Some(b) => b.marks.iter().map(|(at, name)| targets::Target { at: *at, name: name.clone() }).collect(),
        None => targets::of(c, &s.sim),
    }
}

/// Run `f` with what the tasks look at.
pub fn with_facts<R>(s: &GameState, f: impl FnOnce(&Facts) -> R) -> R {
    let seen = s.campaign.as_ref().map_or(Seen::default(), Campaign::seen);
    let view = View { sim: &s.sim, who: crate::session::own(s), at: place(s), inventory: &s.inventory, cab: crate::session::engine(s) };
    course::facts(view, seen, f)
}

/// A new world with a story in it. The train is there, but cold and empty.
pub fn create(name: &str, seed: u32) -> Option<crate::save::WorldSummary> {
    let of = crate::land::for_story(seed);
    crate::save::create(name, of, true, waiting_train(of), Some(Story::default()))
}

/// The same cold train waits in the campaign and in the replay.
pub fn waiting_train(of: crate::land::Origin) -> Vec<crate::physics::train::Train> {
    let mut trains = crate::physics::train::Rails::at_the_station(&crate::world::World::with_land(of.seed, of.land));
    for car in trains.iter_mut().flat_map(|t| &mut t.cars) {
        (car.coal, car.water, car.load) = (0, 0.0, (block::AIR, 0));
    }
    trains
}

/// A new board has come to this guest.
pub fn hang(s: &mut GameState, board: Board) {
    let Some(story) = Story::unpack(&board.story) else { return };
    let from = crate::session::place(s);
    let first = s.campaign.is_none();
    let c = s.campaign.get_or_insert_with(|| Campaign::new(Story::default()));
    let over = !first && !c.story.is_done(FEAST) && story.is_done(FEAST);
    c.story = story;
    let lines = &s.sim.world.lines;
    if c.survey.routes.is_empty() {
        c.survey.routes = survey::routes(lines);
    }
    if ruin::exists(&c.story) && c.site.ruin.is_none() {
        c.site.ruin = crate::land::ruin::Ruin::of(lines);
    }
    let old = c.board.take().and_then(|b| b.tale);
    if board.tale != old {
        c.tale = board.tale.and_then(|(who, task)| Some(Tale { who: board::speaker(who)?, task: task.and_then(tasks::by_number), since: anyos_std::sys::uptime_ms(), from }));
    }
    if let Some(end) = c.story.end().filter(|_| over) {
        c.sun.finale = Some(Finale::new(&c.story, end));
    }
    c.board = Some(board);
}

