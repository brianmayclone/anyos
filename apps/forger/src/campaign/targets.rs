//! Places the open tasks lead to, for the map and the pointer.

use alloc::vec::Vec;

use super::stations;
use crate::state::GameState;
use crate::story::tasks::Need;
use crate::story::PARTS;

pub struct Target {
    pub at: [i32; 2],
    pub name: &'static str,
}

pub fn targets(s: &GameState) -> Vec<Target> {
    let Some(c) = &s.campaign else { return Vec::new() };
    let mut all = Vec::new();
    for n in c.story.open().flat_map(|t| t.needs) {
        match *n {
            Need::Station(which) if c.story.counted(*n).count_ones() < PARTS => {
                all.extend(stations::middle(s, which).map(|at| Target { at, name: stations::name(which) }));
            }
            Need::Read => all.extend(c.site.ruin.map(|r| Target { at: [r.middle[0], r.middle[2]], name: "The plant" })),
            _ => {}
        }
    }
    all
}
