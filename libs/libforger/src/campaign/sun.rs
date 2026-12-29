//! The last chapter in the world: the parts of the ring, the gas that burns,
//! two towns that want a lot of power, and the feast at the end.

use super::stage::{line, tell, Cue, Stage};
use alloc::vec::Vec;

use super::{town, Campaign};
use crate::research::{Deed, Topic};
use crate::sim::ring::Unit;
use crate::story::choices::{End, CORE, LIGHT};
use crate::story::tasks::{Need, Part, FEAST, TOWN};
use crate::story::{curtain, epilogue, Story};

/// Kilowatts a town wants on top of its old houses.
const CITY: f32 = 1200.0;
/// Quiet minutes of the old plant, from its books.
const BOOKS: u32 = 40;
/// Hour of the feast.
const EVENING: f32 = 21.5;

#[derive(Default)]
pub struct Sun {
    pub parts: [u16; Part::COUNT],
    /// Kilowatts of electricity from the best ring.
    pub power: f32,
    pub cities: u16,
    pub finale: Option<Finale>,
}

/// The end while it is told.
pub struct Finale {
    pub end: End,
    pub lines: Vec<&'static str>,
    /// Milliseconds each of them stays. Whoever is read to needs more.
    pub times: Vec<u32>,
    pub since: u32,
}

impl Finale {
    pub fn new(story: &Story, end: End) -> Self {
        let lines = epilogue::lines(story, end);
        Self { end, times: lines.iter().map(|_| curtain::LINE).collect(), lines, since: crate::outside::uptime() }
    }

    pub fn part(&self) -> Option<(curtain::Part, f32)> {
        curtain::part(self.age(), &self.times)
    }

    pub fn age(&self) -> u32 {
        crate::outside::uptime().wrapping_sub(self.since)
    }

    /// Whether rockets rise, and nobody celebrates alone.
    pub fn feast(&self) -> bool {
        self.end != End::Tower && curtain::dark(self.age()) < 0.5 && self.age() > 3000
    }
}

fn parts(u: &Unit) -> [u16; Part::COUNT] {
    let p = &u.parts;
    [p.vessels as u16, p.coils as u16, p.coolers[0] as u16, p.heaters[0] as u16, p.pumps[0] as u16, p.turbines as u16, (u.ring.fuel * 100.0 + 0.5) as u16]
}

pub fn tick(s: &mut Stage) {
    let Some(c) = &mut s.campaign else { return };
    if c.sun.finale.as_ref().is_some_and(|f| f.part().is_none()) {
        c.sun.finale = None;
    }
    // Towns with so many new people want more than their lanterns.
    let world = &mut s.sim.world;
    if c.story.way(LIGHT).is_some() && world.cities.is_empty() {
        world.cities = town::STOPS.iter().filter_map(|k| world.lines.village(*k)).map(|site| (site, CITY)).collect();
    }
    if !c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Ring(..) | Need::Burns(_) | Need::Cities(_)))) {
        return;
    }
    let best = s.sim.rings.units.values().max_by_key(|u| parts(u).iter().map(|n| *n as u32).sum::<u32>());
    c.sun.parts = best.map_or([0; Part::COUNT], parts);
    c.sun.power = s.sim.rings.units.values().filter(|u| u.ring.lit()).map(|u| u.out.power).fold(0.0, f32::max);
    c.sun.cities = world.cities.keys().filter(|site| world.lit(**site)).count() as u16;
}

pub fn after(s: &mut Stage, task: u8) {
    let Some(c) = &mut s.campaign else { return };
    if task == TOWN && c.story.way(CORE).is_some_and(|w| w != 0) {
        // Who runs no reactor learns from the books of the old plant.
        let book = &mut s.sim.science.research;
        book.known |= 1 << Topic::Fuel as u32 | 1 << Topic::Fission as u32 | 1 << Topic::Safety as u32;
        book.reach(Deed::QuietMinutes, BOOKS);
        return tell(s, line("Runa has saved the books of the old plant. What it knew about the chain, you know now."));
    }
    if task != FEAST {
        return;
    }
    if let Some(end) = c.story.end() {
        c.sun.finale = Some(Finale::new(&c.story, end));
        c.tale = None;
        s.all(Cue::Hour(EVENING));
    }
}

/// Leave the end early. False if nothing is told.
pub fn skip(c: &mut Campaign) -> bool {
    c.sun.finale.take().is_some()
}
