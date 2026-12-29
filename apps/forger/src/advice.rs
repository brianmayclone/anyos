//! Lets somebody of the story help who gets stuck in the first chapters. The
//! words and their order are in `story::advice`, here is when nobody is
//! disturbed, and where the closest ore lies.

use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use crate::block;
use crate::math::{sub, V3};
use crate::state::{AppMode, GameState};
use crate::story::advice::{direction, Search, Watch, HINTS};
use crate::story::tasks::Need;

/// Milliseconds between two looks at the tasks.
const LOOK: u32 = 500;
/// Seconds of calm after a talk, a page or a wound.
const CALM: f32 = 8.0;
/// Whoever walks so far is on the way, not stuck.
const WALK: f32 = 90.0;

#[derive(Default)]
pub struct Advice {
    watch: Watch,
    seen: u32,
    health: f32,
    from: V3,
    /// For what the next words may lead to, one after the other.
    searches: Vec<Search>,
    searching: bool,
}

/// Once for every picture.
pub fn tick(s: &mut GameState) {
    let now = anyos_std::sys::uptime_ms();
    let playing = s.settings.hints && s.in_world && s.app_mode == AppMode::InGame && s.campaign.is_some() && s.demo.is_none() && s.intro.is_none();
    if !playing {
        s.advice.seen = now;
        return;
    }
    if s.advice.searching {
        return search(s);
    }
    let gone = now.wrapping_sub(s.advice.seen);
    if gone < LOOK {
        return;
    }
    let mut advice = core::mem::take(&mut s.advice);
    advice.seen = now;
    let pos = crate::session::place(s);
    let hurt = s.vitals.health < advice.health || s.vitals.dead.is_some();
    advice.health = s.vitals.health;
    if s.campaign.as_ref().is_some_and(|c| c.tale.is_some()) {
        // Whoever has a task explained begins anew.
        advice.watch.rest();
    } else if hurt || s.chat.is_some() || s.diary.is_some() || s.sheet.is_some() || s.backpack || s.orders || s.called.is_some() || crate::voices::heard(s) {
        advice.watch.later(CALM);
    } else {
        let way = sub(pos, advice.from);
        if way[0] * way[0] + way[2] * way[2] > WALK * WALK {
            advice.from = pos;
            if s.campaign.as_ref().is_some_and(|c| c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Reach(_))))) {
                advice.watch.rest();
            }
        }
        let watch = &mut advice.watch;
        let story = s.campaign.as_ref().map(|c| &c.story);
        let due = story.is_some_and(|story| crate::theatre::with_facts(s, |f| watch.wait(story, f, gone.min(2 * LOOK) as f32 / 1000.0)));
        if due {
            let at = pos.map(|v| crate::player::floor(v));
            let open = |task: u8| story.is_some_and(|st| st.open().any(|t| t.number == task));
            advice.searches = [block::COAL_ORE, block::IRON_ORE, block::GOLD_ORE]
                .into_iter()
                .filter(|id| HINTS.iter().any(|h| h.seek == *id && open(h.task)))
                .map(|id| Search::new(id, at))
                .collect();
            advice.searching = true;
        }
    }
    s.advice = advice;
}

/// A little for every picture, then somebody speaks.
fn search(s: &mut GameState) {
    let world = &s.sim.world;
    if s.advice.searches.iter_mut().any(|search| !search.step(|x, y, z| world.get_block(x, y, z))) {
        return;
    }
    let mut advice = core::mem::take(&mut s.advice);
    advice.searching = false;
    let found = |id: block::Id| advice.searches.iter().find(|a| a.id == id).and_then(Search::found);
    let watch = &mut advice.watch;
    let hint = s.campaign.as_ref().and_then(|c| crate::theatre::with_facts(s, |f| watch.next(&c.story, f, |id| found(id).is_some())));
    if let Some(hint) = hint {
        let place = found(hint.seek).map(|at| way(block::name(hint.seek), at, crate::session::place(s)));
        crate::voices::tell(s, hint.who.name(), hint.words, place.unwrap_or_default());
    }
    s.advice = advice;
}

/// How far something is, and where.
fn way(name: &str, at: [i32; 3], from: V3) -> alloc::string::String {
    let [x, y, z] = from.map(|v| crate::player::floor(v));
    let (dx, dy, dz) = (at[0] - x, at[1] - y, at[2] - z);
    let far = crate::math::sqrt((dx * dx + dz * dz) as f32) as i32;
    let (name, side) = (t(name), t(direction(dx, dz)));
    match dy {
        3.. => tf("{}: {} m {}, {} m higher", &[&name, &far, &side, &dy]),
        ..=-3 => tf("{}: {} m {}, {} m deeper", &[&name, &far, &side, &-dy]),
        _ => tf("{}: {} m {}", &[&name, &far, &side]),
    }
}
