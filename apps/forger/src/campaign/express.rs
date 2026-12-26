//! The fast train in the story: how fast it goes under the wire, and the
//! ride against the clock.

use alloc::string::String;
use anyos_std::i18n::{t, tf};

use crate::block;
use crate::math::floor;
use crate::session::{engine, say};
use crate::state::GameState;
use crate::story::dash::{Dash, Moment, News};
use crate::story::tasks::Need;

/// Coaches of a train stand no further apart than this.
const BEHIND: f32 = 12.0;

#[derive(Default)]
pub struct Express {
    /// Kilometres per hour with power from the wire, just now.
    pub speed: f32,
    pub won: bool,
    pub ride: Dash,
}

pub fn tick(s: &mut GameState, dt: f32) {
    let Some(c) = &s.campaign else { return };
    let needs = || c.story.open().flat_map(|t| t.needs);
    let limit = needs().find_map(|n| if let Need::Dash(all) = n { Some(*all as u32) } else { None });
    if limit.is_none() && !needs().any(|n| matches!(n, Need::Swift(_))) {
        return;
    }
    let car = engine(s).filter(|e| e.kind == block::EXPRESS);
    let speed = car.map_or(0.0, |e| if e.steam > 0.1 { e.speed.abs() * 3.6 } else { 0.0 });
    let coach = car.is_some_and(|e| s.sim.rails.seen.iter().any(|o| o.kind == block::SALOON && crate::math::length(crate::math::sub(o.pos, e.pos)) < BEHIND));
    let moment = Moment { stop: car.and_then(|e| s.sim.world.lines.at_stop(e.pos.map(floor))), aboard: coach, speed };
    let Some(c) = &mut s.campaign else { return };
    c.express.speed = speed;
    let Some(limit) = limit else {
        c.express.ride = Dash::default();
        return;
    };
    let news = c.express.ride.step(&moment, limit, dt);
    c.express.won |= matches!(news, Some(News::Won(_)));
    let time = |line: &str, all: u32| tf(line, &[&(all / 60), &(all % 60)]);
    let words: String = match news {
        None => return,
        Some(News::Ready) => t("The clock starts as soon as your train leaves the station.").into(),
        Some(News::Off) => t("The clock runs. To the second stop!").into(),
        Some(News::Won(all)) => time("{} minutes and {} seconds. Nobody has ever been faster.", all),
        Some(News::Late(all)) => time("{} minutes and {} seconds. That was too slow.", all),
        Some(News::GivenUp) => t("The race is over, nobody is in the cab.").into(),
    };
    say(s, "", &words);
}
