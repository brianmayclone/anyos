//! What the player notices: a bite, a chest that is found, a goal that is
//! reached.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use crate::block;
use crate::angling::{News as Bite, State as LineState};
use crate::land::hoard::Found;
use crate::math::*;
use crate::state::GameState;
use crate::survival::STEP;
use super::{bench, engine, own, place, say};

pub(super) fn angled(s: &mut GameState, news: Bite) {
    use crate::audio::sounds;
    crate::theatre::angled(s, &news);
    let (recipe, line) = match news {
        Bite::Splash => (sounds::PLOP, None),
        Bite::Bites => (sounds::BITE, Some(String::from(t("Something bites! Right-click to strike.")))),
        Bite::Hooked => (sounds::SPLASH, Some(String::from(t("Hold the right mouse button to reel in. Let go when the line gets tight.")))),
        Bite::Snapped => (sounds::SNAP, Some(String::from(t("The line has snapped.")))),
        Bite::Escaped => (sounds::PLOP, Some(String::from(t("The fish got away.")))),
        Bite::Grips => (sounds::SPIDER, Some(String::from(t("A spider hangs on the line! Reel it in, but let go when the line gets tight.")))),
        Bite::Tamed => (sounds::PICK_UP, Some(String::from(t("The spider is your friend now. Right-click: wait or come along. It likes meat.")))),
        Bite::Silk => (sounds::PICK_UP, Some(String::from(t("You have pulled silk off it. The spider has become smaller.")))),
        Bite::Enraged => (sounds::SNAP, Some(String::from(t("The line has snapped, and the spider is furious!")))),
        Bite::Off => (sounds::ROPE, Some(String::from(t("The spider got away.")))),
        Bite::Caught(kind, weight) => {
            let grams = (weight * 10.0 + 0.5) as u32;
            (sounds::SPLASH, Some(tf("Caught: {}, {} kg", &[&t(kind.name()), &alloc::format!("{}.{}", grams / 10, grams % 10)])))
        }
    };
    if let Some(sound) = &mut s.sound {
        sound.near(recipe, 0.9);
    }
    if let Some(line) = line.filter(|line| !s.talk.iter().any(|(old, _)| old == line)) {
        say(s, "", &line);
    }
}

/// The ratchet of the own reel, faster while a fish runs.
pub(super) fn rattle(s: &mut GameState) {
    let me = own(s);
    let Some(line) = s.sim.angling.line(me) else { return };
    let wait = match line.state {
        LineState::Fight | LineState::Beast if line.reels => 0.13,
        LineState::Fight | LineState::Beast => 0.07,
        LineState::Waiting if line.reels => 0.13,
        _ => return,
    };
    s.rattle -= STEP;
    if s.rattle <= 0.0 {
        s.rattle = wait;
        if let Some(sound) = &mut s.sound {
            sound.near(crate::audio::sounds::RATCHET, 0.5);
        }
    }
}

/// Say what was in a chest and what a chart shows.
pub(super) fn show_find(s: &mut GameState, found: &Found) {
    if !found.goods.is_empty() {
        let all: Vec<String> = found.goods.iter().map(|&(id, n)| alloc::format!("{} × {}", n, t(block::name(id)))).collect();
        say(s, t("In the chest"), &all.join(", "));
    }
    if let Some(chart) = found.chart {
        say(s, "", &tf("A map shows you a place: {}. Look at it with M.", &[&t(crate::land::hoard::name(chart.kind))]));
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::PICK_UP, 1.0);
    }
}

/// Twice a second: has a task been done?
pub fn look_at_goals(s: &mut GameState) {
    s.goals_in = s.goals_in.saturating_sub(1);
    if s.goals_in > 0 {
        return;
    }
    s.goals_in = 30;
    crate::theatre::tick(s);
    let (me, at) = (own(s), cell(place(s)));
    if let Some(chart) = s.sim.arrive(me, at) {
        s.goals.places = s.goals.places.saturating_add(1);
        say(s, "", &tf("You have found it: {}", &[&t(crate::land::hoard::name(chart.kind))]));
        crate::theatre::arrived(s, chart.kind);
    }
    if !s.vitals.survival {
        return;
    }
    // Award the first discovery after the letter closes, including its sound.
    if crate::theatre::reads(s) {
        return;
    }
    let pos = place(s);
    let [x, y, z] = cell(pos);
    let world = &s.sim.world;
    let site = world.site(x, z).filter(|p| p.reach(x, z) > 0.9);
    let lamp = (-5..=5).any(|dx| (-5..=5).any(|dz| (-3..=4).any(|dy| world.get_block(x + dx, y + dy, z + dz) == block::LAMP_ON)));
    let inventory = &s.inventory;
    let facts = crate::goals::Facts {
        count: &|id| inventory.count(id),
        bench: bench(s),
        place: site.map(|p| p.kind),
        height: pos[1],
        favours: s.goals.favours,
        places: s.goals.places,
        lamp,
        wheel: world.running.keys().any(|c| world.get_block(c[0], c[1], c[2]) == block::WATER_WHEEL && length(sub(crate::sim::middle(*c), pos)) < 8.0),
        rides: s.player.seat.is_some(),
        known: s.sim.science.research.known,
        town: world.village(x, z).is_some_and(|v| world.lit(v.pos)),
        reactor: s.sim.reactors.units.values().any(|u| u.out.power > 200.0),
        ring: s.sim.rings.units.values().map(|u| u.out.power).fold(0.0, f32::max),
        towns: world.towns.keys().filter(|site| world.lit(**site)).count(),
        steam: engine(s).is_some_and(|e| e.speed.abs() > 3.0),
    };
    let mut goals = s.goals;
    let done: Vec<&str> = goals.check(&facts).collect();
    s.goals = goals;
    if !s.settings.tasks {
        return;
    }
    for name in done {
        say(s, "", &tf("Task done: {}", &[&t(name)]));
        if let Some(sound) = &mut s.sound {
            sound.near(crate::audio::sounds::PICK_UP, 1.0);
        }
    }
}
