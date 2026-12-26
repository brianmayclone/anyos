//! The light on the cape, the voyage back to it, and winter on the ice.

use anyos_std::i18n::t;

use crate::angling::News as Bite;
use crate::math::*;
use crate::session::{own, place, say};
use crate::state::GameState;
use crate::story::tasks::Need;
use crate::story::voyage::{self, Moment, News, Trip};

/// Metres to a lighthouse that count as beside it, and as back at it.
const BESIDE: f32 = 40.0;
const HARBOUR: f32 = 70.0;
/// A hole in the ice somebody fishes through is this close.
const HOLE: f32 = 24.0;
/// Faster is no walking.
const LEAP: f32 = 6.0;

#[derive(Default)]
pub struct Coast {
    /// Beside a lighthouse that burns.
    pub light: bool,
    pub trip: Option<Trip>,
    pub home: bool,
    /// Since the last look of the story: fish from below the ice, and metres
    /// on foot over it.
    pub fish: u16,
    pub walked: f32,
    last: Option<V3>,
}

impl Coast {
    pub fn counted(&mut self) {
        self.walked -= self.walked as u16 as f32;
        self.fish = 0;
    }
}

pub fn tick(s: &mut GameState, dt: f32) {
    let at = place(s);
    let Some(c) = &s.campaign else { return };
    let need = c.story.open().flat_map(|t| t.needs).find_map(|n| if let Need::Voyage(n) = n { Some(*n as f32) } else { None });
    let walks = c.story.open().flat_map(|t| t.needs).any(|n| matches!(n, Need::Frozen(_)));
    let light = s.beacons.near(at, HARBOUR).map(|c| [c[0] as f32, c[2] as f32]);
    let ship = s.sim.bodies.riding(own(s)).is_some_and(|(b, _)| b.craft.as_ref().is_some_and(|c| c.is_ship()));
    let moment = Moment { at: [at[0], at[2]], ship, light, dark: crate::render::dark(crate::render::hour(anyos_std::sys::uptime_ms())) };
    let stands = walks && (at[1] - s.sim.world.level()).abs() < 0.2 && s.sim.world.frozen(at[0], at[2]) >= crate::world::ice::CARRIES;
    let beside = s.beacons.near(at, BESIDE).is_some();
    let Some(c) = &mut s.campaign else { return };
    let coast = &mut c.coast;
    coast.light = beside;
    let before = core::mem::replace(&mut coast.last, stands.then_some(at));
    if let Some(before) = before.filter(|_| stands) {
        let way = length([at[0] - before[0], 0.0, at[2] - before[2]]);
        coast.walked += if way < LEAP { way } else { 0.0 };
    }
    let Some(need) = need else {
        coast.trip = None;
        return;
    };
    let line = match voyage::step(&mut coast.trip, &moment, need, dt) {
        Some(News::Begun) => "The light is behind you. Sail out, and come back in the dark.",
        Some(News::Out) => "Far enough. Turn around and look for the light.",
        Some(News::Early) => "You are back, but it is still day. Wait aboard until it is dark.",
        Some(News::GivenUp) => "You have left the ship. Begin the voyage again at the lighthouse.",
        Some(News::Home) => {
            coast.home = true;
            "The light has led you home."
        }
        None => return,
    };
    say(s, "", t(line));
}

/// Somebody has a fish on the line.
pub fn angled(s: &mut GameState, news: &Bite) {
    let at = place(s);
    let near = |h: &crate::world::ice::Hole| length([h.at[0] - at[0], 0.0, h.at[1] - at[2]]) < HOLE;
    let through = matches!(news, Bite::Caught(..)) && s.sim.world.ice.grown >= crate::world::ice::CARRIES && s.sim.world.ice.holes.iter().any(near);
    if let Some(c) = s.campaign.as_mut().filter(|_| through) {
        c.coast.fish += 1;
    }
}
