//! Both stations of the line to the north: where they belong, and what of
//! them stands.


use super::stage::{line, place, tell, Stage};
use super::{floor3, survey, Campaign};
use crate::land::Lines;
use crate::life::depot;
use crate::story::choices::NORTH;
use crate::story::tasks::Need;

pub const IN_THE_NORTH: u8 = 0;
/// The mark halfway along the line.
const HALFWAY: usize = 2;
/// How far from its middle a station reaches.
const REACH: i32 = 52;
/// Looks at the tasks between two looks at the buildings.
const REST: u8 = 6;

#[derive(Default)]
pub struct Stations {
    pub built: [u16; 2],
    wait: u8,
}

pub fn name(which: u8) -> &'static str {
    if which == IN_THE_NORTH { "Station in the north" } else { "Station halfway" }
}

pub fn middle(c: &Campaign, lines: &Lines, which: u8) -> Option<[i32; 2]> {
    if which == IN_THE_NORTH {
        return lines.north().map(|n| [n.pos[0], n.pos[2]]);
    }
    c.survey.routes.get(c.story.way(NORTH)? as usize)?.marks.get(HALFWAY).copied()
}

pub fn tick(s: &mut Stage) {
    let Some(c) = &mut s.campaign else { return };
    if !c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Station(_)))) {
        return;
    }
    if c.survey.routes.is_empty() {
        c.survey.routes = survey::routes(&s.sim.world.lines);
    }
    c.stations.wait = c.stations.wait.wrapping_add(1);
    if c.stations.wait % REST != 0 {
        return;
    }
    let [x, _, z] = floor3(place(s));
    for which in 0..2u8 {
        let Some(at) = s.campaign.as_ref().and_then(|c| middle(c, &s.sim.world.lines, which)).filter(|m| (m[0] - x).abs() <= REACH && (m[1] - z).abs() <= REACH) else { continue };
        let stands = depot::parts(&s.sim.world, at, REACH);
        let Some(c) = &mut s.campaign else { return };
        let new = stands & !c.story.counted(Need::Station(which));
        c.stations.built[which as usize] = stands;
        for (bit, part) in [(depot::HALL, "The waiting room is ready."), (depot::STORE, "The store is ready."), (depot::SHED, "The engine shed is ready.")] {
            if new & bit != 0 {
                tell(s, line("{}: {}").text(name(which)).text(part));
            }
        }
    }
}
