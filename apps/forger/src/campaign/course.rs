//! How the story goes on: who is spoken to, what changes hands, and what the
//! tasks look at. It runs on a stage, with or without a window.

use alloc::string::String;
use alloc::vec::Vec;

use super::stage::{line, nearby, place, say, tell, Cue, Stage, Tone, View};
use super::*;
use crate::land::Lines;
use crate::life::village::NAMES;

pub fn tale(s: &mut Stage, who: Speaker, task: Option<&'static Task>) {
    let from = place(s);
    if let Some(c) = s.campaign {
        c.tale = Some(Tale { who, task, since: anyos_std::sys::uptime_ms(), from });
    }
}

/// Looks at the tasks until somebody else has the turn.
const TURN: u32 = 7;

/// Somebody was spoken to. False if they have no part in what is open; then
/// they trade like everybody else.
pub fn speak(s: &mut Stage, id: u32) -> bool {
    let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) else { return false };
    let name = NAMES[c.master as u8 as usize % NAMES.len()];
    let stop = c.mind.home.and_then(|h| s.sim.world.lines.at_stop(h.address.0));
    let who = match (Who::named(name), stop) {
        (Some(who), _) => Speaker::Cast(who),
        (None, Some(stop)) => Speaker::Local(name, stop),
        _ => return false,
    };
    let Some(taker) = who.taker() else { return false };
    let Some(campaign) = &mut *s.campaign else { return false };
    let Some(task) = campaign.story.business(taker, |id| s.inventory.count(id)) else {
        return matches!(who, Speaker::Cast(who) if bonds::visit(s, who));
    };
    // Stay and listen.
    c.mind.listen(20.0);
    let again = campaign.tale.as_ref().is_some_and(|t| t.who == who && t.task.is_some_and(|t| t.number == task.number));
    let mut given = false;
    if again {
        let inventory = &mut *s.inventory;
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
    s.near(if given { Tone::PickUp } else { Tone::Voice }, 0.9);
    look(s);
    true
}

/// The question that waits for an answer.
pub fn asks(c: &Campaign) -> Option<u8> {
    let task = c.tale.as_ref()?.task?;
    let (choice, _) = c.story.question()?;
    task.needs.contains(&Need::Decide(choice)).then_some(choice)
}

/// Answer the question on the picture.
pub fn choose(s: &mut Stage, way: u8) -> bool {
    let Some(choice) = s.campaign.as_ref().and_then(asks) else { return false };
    let Some(c) = &mut *s.campaign else { return false };
    if !c.story.decide(choice, way) {
        return false;
    }
    c.tale = None;
    let chosen = &crate::story::choices::CHOICES[choice as usize].ways[way as usize];
    tell(s, line("You have decided: {}").text(chosen.name));
    look(s);
    true
}

/// Engines nobody can use yet.
pub fn broken(s: &Stage) -> Vec<u32> {
    let boiler = s.campaign.as_ref().is_some_and(|c| !c.story.is_done(crate::story::tasks::BOILER));
    s.sim.rails.seen.iter().filter(|e| e.kind == block::LOCO && (boiler || second::cold(s, e.id))).map(|e| e.id).collect()
}

/// The engine stands cold until its boiler is mended.
pub fn cold(s: &mut Stage, car: u32) -> bool {
    if second::cold(s, car) {
        say(s, line("The fire box is full of rust. Jorin knows what she needs."));
        return true;
    }
    let cold = s.campaign.as_ref().is_some_and(|c| !c.story.is_done(crate::story::tasks::BOILER));
    if cold {
        say(s, line("The boiler is torn. Jorin can mend it."));
    }
    cold
}

/// Twice a second: a talk ends, rails are looked at, tasks may be over.
pub fn tick(s: &mut Stage) {
    let crew: Vec<u32> = s.crew().into_iter().map(|(who, _)| who).collect();
    let first = s.who;
    let Some(c) = &mut *s.campaign else { return };
    c.keep(&crew);
    if c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Join(_)))) {
        if let Some(far) = c.inspector.go(&s.sim.world, 400) {
            c.joined = far;
        }
    }
    let now = anyos_std::sys::uptime_ms();
    let dt = now.wrapping_sub(core::mem::replace(&mut c.then, now)).min(2000) as f32 / 1000.0;
    // What looks around a player looks around one after the other.
    c.round = c.round.wrapping_add(1);
    let turn = (c.round / TURN) as usize % crew.len().max(1);
    s.turn_to(crew[turn]);
    world(s, dt);
    for who in &crew {
        s.turn_to(*who);
        own(s, dt);
        look(s);
    }
    s.turn_to(first);
}

/// What happens in the world, once for all.
fn world(s: &mut Stage, dt: f32) {
    storm(s, dt);
    homes(s);
    night::tick(s, dt);
    stations::tick(s);
    ruin::tick(s);
    town::tick(s);
    sun::tick(s);
    wildfire::tick(s, dt);
    ambition::tick(s);
    bonds::tick(s, dt);
    // Those have their place, and look at whoever is closest to it.
    for (places, tick) in [(stone::places as Places, stone::tick as Tick), (flood::places, flood::tick), (rescue::places, rescue::tick), (debts::places, debts::tick), (wolves::places, wolves::tick), (second::places, |s, _| second::tick(s))] {
        let at = s.campaign.as_ref().map(|c| places(c, &s.sim.world.lines)).unwrap_or_default();
        s.closest(at);
        tick(s, dt);
    }
}

type Places = fn(&Campaign, &Lines) -> Vec<[i32; 2]>;
type Tick = fn(&mut Stage, f32);

/// What each player does for themselves.
fn own(s: &mut Stage, dt: f32) {
    let pos = place(s);
    let Some(c) = &mut *s.campaign else { return };
    if c.tale.as_ref().is_some_and(|t| anyos_std::sys::uptime_ms().wrapping_sub(t.since) > LASTS || length(sub(t.from, pos)) > NEAR) {
        c.tale = None;
    }
    survey::tick(s);
    errands::tick(s);
    second::race(s, dt);
    express::tick(s, dt);
    branch::tick(s);
    post::tick(s, dt);
    coast::tick(s, dt);
}

/// An announced storm: it is told of, it comes, and it passes.
fn storm(s: &mut Stage, dt: f32) {
    let Some(c) = &mut *s.campaign else { return };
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
        return tell(s, line("The storm is here."));
    }
    if passes(CALM + BLOWS) {
        c.storm.over = true;
        s.sim.weather.brew(Kind::Cloudy, 120.0);
        return tell(s, line("The storm has passed."));
    }
    if passes(0.0) || WARNINGS.iter().any(|w| passes(CALM - w)) {
        let left = if passes(0.0) { CALM } else { CALM - now };
        let news = if left < 60.0 { line("The storm breaks any moment.") } else { line("The storm is {} minutes away.").number((left / 60.0 + 0.5) as u32) };
        tell(s, news);
    }
}

/// Count the new houses of the first village, and let people move in.
fn homes(s: &mut Stage) {
    use crate::life::homes::{around, Lack};
    let at = floor3(place(s));
    let beds = s.beds();
    let Some(c) = &mut *s.campaign else { return };
    let wanted = c.story.open().any(|t| t.number == crate::story::tasks::HOUSES);
    if !wanted && !c.story.is_done(crate::story::tasks::HOUSES) || s.sim.world.lines.at_stop(at) != Some(0) {
        return;
    }
    c.homes.wait = c.homes.wait.wrapping_add(1);
    if c.homes.wait % 6 != 0 {
        return;
    }
    let Some(site) = s.sim.world.village(at[0], at[2]).map(|v| v.pos) else { return };
    let (rooms, lacks) = around(&s.sim.world, site, VILLAGE, &beds);
    s.sim.life.settle(site, &rooms);
    let more = rooms.len() as u16 > c.homes.count && wanted;
    c.homes.count = rooms.len() as u16;
    // Tell once what a house beside the player still lacks.
    let near = |b: &[i32; 3]| (0..3).all(|i| (b[i] - at[i]).abs() < 7);
    let lack = lacks.into_iter().find(|(bed, _)| wanted && near(bed) && !c.homes.told.contains(bed));
    if let Some((bed, lack)) = lack {
        c.homes.told.push(bed);
        let words = match lack {
            Lack::Walls => "This house is still open. Close the walls and the roof.",
            Lack::Space => "This room is too small to live in.",
            Lack::Door => "This house needs a door with free ground in front of it.",
            Lack::Light => "This house needs light.",
        };
        return nearby(s, line(words));
    }
    if more {
        tell(s, line("The house is ready. Somebody is moving in."));
    }
}

/// Name of the village of the line next to a place.
pub fn near_stop(s: &Stage, at: [i32; 3]) -> String {
    let lines = &s.sim.world.lines;
    let far = |v: &[i32; 3]| (v[0] - at[0]).abs();
    let next = (-1..=12).filter_map(|k| lines.village(k)).min_by_key(far);
    next.and_then(|[x, _, z]| lines.called([x, z])).unwrap_or_default()
}

/// `seen` comes along, as the campaign is taken out while it looks.
pub fn facts<R>(s: View, seen: Seen, f: impl FnOnce(&Facts) -> R) -> R {
    let pos = s.at;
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
        rides: s.cab.is_some_and(|e| e.speed.abs() > 3.0),
        homes: seen.homes,
        water: s.sim.machines.pipes.flowing().filter(|c| (c[0] - x).abs() < 64 && (c[2] - z).abs() < 64).find_map(|c| world.lines.at_stop(c)),
        blown: seen.blown,
        works: &|id| signs::works(s.sim, id, [x, y, z]),
        power: signs::power(s.sim, [x, y, z]),
        lit: if seen.dark { 0 } else { night::lit(world) },
        caught: seen.caught,
        places: s.sim.charts.get(&s.who).map_or(0, |c| c.iter().filter(|c| c.seen).count()) as u16,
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

/// What a finished task sets going in the world.
pub fn after(s: &mut Stage, task: u8) {
    night::after(s, task);
    stone::after(s, task);
    sun::after(s, task);
}

/// See which tasks are over, and hand out what they bring.
pub fn look(s: &mut Stage) {
    let Some(mut c) = s.campaign.take() else { return };
    let chapter = c.story.chapter();
    let over = facts(s.view(), c.seen(), |f| c.story.check(f));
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
    *s.campaign = Some(c);
    for task in &over {
        tell(s, line("Task done: {}").text(task.name));
        if let Some((id, n)) = task.gift {
            (0..n).for_each(|_| {
                s.inventory.add_block(id);
            });
            say(s, line("You get: {}").text(block::name(id)));
        }
        after(s, task.number);
    }
    if now > chapter {
        let name = crate::story::tasks::CHAPTERS[now as usize - 1];
        tell(s, line("Chapter {}: {}").number(now as u32).text(name));
    }
    if !over.is_empty() {
        s.all(Cue::Near(Tone::PickUp, 1.0));
    }
}
