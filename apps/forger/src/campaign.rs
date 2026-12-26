//! The story in the world: who is spoken to, what changes hands, what the
//! tasks look at, and how a new story begins. The rules stand in `story`.

use alloc::string::String;
use anyos_std::i18n::{t, tf};

use crate::block;
use crate::math::*;
use crate::physics::rail::Inspector;
use crate::session::{place, say, Session};
use crate::state::GameState;
use crate::story::tasks::{Need, Task};
use crate::story::{Facts, Story, Who};

/// Milliseconds a talk stays on the picture, and blocks somebody may go away.
const LASTS: u32 = 45_000;
const NEAR: f32 = 7.0;
/// Blocks around the player that count as built close by.
const ROUND: i32 = 6;

/// What is on the picture: somebody's words, or the letter at the start.
pub struct Tale {
    pub who: Option<Who>,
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
}

impl Campaign {
    pub fn new(story: Story) -> Self {
        Self { story, tale: None, joined: 0, inspector: Inspector::default() }
    }
}

fn tale(s: &mut GameState, who: Option<Who>, task: Option<&'static Task>) {
    let from = place(s);
    if let Some(c) = &mut s.campaign {
        c.tale = Some(Tale { who, task, since: anyos_std::sys::uptime_ms(), from });
    }
}

/// The letter a story begins with.
pub fn greet(s: &mut GameState) {
    if s.campaign.as_ref().is_some_and(|c| c.story == Story::default()) {
        tale(s, None, None);
    }
}

/// Somebody was spoken to. False if they have no part in what is open; then
/// they trade like everybody else.
pub fn speak(s: &mut GameState, id: u32) -> bool {
    if matches!(s.session, Session::Guest { .. }) {
        return false;
    }
    let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) else { return false };
    let Some(who) = Who::named(crate::life::village::NAMES[c.master as u8 as usize % crate::life::village::NAMES.len()]) else { return false };
    let Some(campaign) = &mut s.campaign else { return false };
    let Some(task) = campaign.story.business(who, |id| s.inventory.count(id)) else { return false };
    // Stay and listen.
    c.mind.listen(20.0);
    let again = campaign.tale.as_ref().is_some_and(|t| t.who == Some(who) && t.task.is_some_and(|t| t.number == task.number));
    let mut given = false;
    if again {
        let inventory = &mut s.inventory;
        while let Ok((id, n)) = campaign.story.hand(who, |id| inventory.count(id)) {
            if !inventory.trade((id, n), (block::AIR, 0)) {
                break;
            }
            given = true;
        }
    }
    tale(s, Some(who), Some(task));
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
    s.campaign.as_mut().is_some_and(|c| c.tale.take().is_some())
}

/// The engine stands cold until its boiler is mended.
pub fn cold(s: &mut GameState) -> bool {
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
    look(s);
}

/// Run `f` with what the tasks look at.
pub fn with_facts<R>(s: &GameState, f: impl FnOnce(&Facts) -> R) -> R {
    facts(s, s.campaign.as_ref().map_or(0, |c| c.joined), f)
}

fn facts<R>(s: &GameState, joined: i32, f: impl FnOnce(&Facts) -> R) -> R {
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
        joined,
        stop: world.lines.at_stop([x, y, z]),
        depth: world.height(x, z) as f32 - pos[1],
        rides: crate::session::engine(s).is_some_and(|e| e.speed.abs() > 3.0),
    })
}

fn look(s: &mut GameState) {
    let Some(mut c) = s.campaign.take() else { return };
    let chapter = c.story.chapter();
    let over = facts(s, c.joined, |f| c.story.check(f));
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
