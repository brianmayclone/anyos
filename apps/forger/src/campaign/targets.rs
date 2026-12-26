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

/// The well of the last village in the north.
fn stop(s: &GameState, k: i32) -> Option<[i32; 2]> {
    s.sim.world.lines.village(k).map(|[x, _, z]| [x, z])
}

fn village(s: &GameState) -> Option<[i32; 2]> {
    s.sim.world.lines.north()?.village.map(|v| [v.pos[0], v.pos[2]])
}

pub fn targets(s: &GameState) -> Vec<Target> {
    let Some(c) = &s.campaign else { return Vec::new() };
    let mut all = Vec::new();
    for (task, i, n) in c.story.open().flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n))) {
        match *n {
            Need::Station(which) if c.story.counted(*n).count_ones() < PARTS => {
                all.extend(stations::middle(s, which).map(|at| Target { at, name: stations::name(which) }));
            }
            Need::Read => all.extend(c.site.ruin.map(|r| Target { at: [r.middle[0], r.middle[2]], name: "The plant" })),
            Need::Seal(_) => all.extend(c.site.ruin.map(|r| Target { at: [r.middle[0], r.middle[2]], name: "The plant" })),
            Need::Spring if c.story.handed(task, i) == 0 => all.extend(village(s).map(|at| Target { at, name: "The last village" })),
            // Only the land they lie in, the counter has to find them.
            Need::Leaks => all.extend(c.site.ruin.zip(village(s)).map(|(r, v)| Target { at: [(r.middle[0] + v[0]) / 2, (r.middle[2] + v[1]) / 2], name: "Slag in the ground" })),
            Need::Dams => {
                let done = c.story.handed(task, i);
                all.extend(c.flood.yards.iter().enumerate().filter(|(k, _)| done >> k & 1 == 0).map(|(_, y)| Target { at: [y.middle()[0], y.middle()[2]], name: "Lower houses" }));
                all.extend(c.flood.weak.map(|at| Target { at, name: "Water comes through here" }));
            }
            Need::Flood => {
                all.extend(c.flood.yards.iter().map(|y| Target { at: [y.middle()[0], y.middle()[2]], name: "Lower houses" }));
                all.extend(c.flood.weak.map(|at| Target { at, name: "Water comes through here" }));
            }
            Need::Smuggle(_) => all.extend(c.debts.door.or_else(|| s.sim.world.lines.village(super::debts::STOP)).map(|d| Target { at: [d[0], d[2]], name: "The back door" })),
            // The first place only, from there on the prints lead.
            Need::Street(_) => all.extend(stop(s, super::ambition::STREET).map(|at| Target { at, name: "The new street" })),
            Need::Branch => all.extend(c.branch.goals.found().map(|at| Target { at, name: "A village without a train" })),
            Need::Cargo(_) => all.extend(c.branch.goal.into_iter().chain(c.branch.goals.found().filter(|_| c.branch.goal.is_none())).map(|at| Target { at, name: "Coal for the village" })),
            Need::Shed => all.extend(c.second.shed.flatten().map(|d| Target { at: [d.yard()[0], d.yard()[2]], name: "The old engine shed" })),
            Need::Post(_) => {
                use crate::story::post::ENDS;
                let next = c.post.round.map(|r| r.next());
                all.extend(next.map_or(&ENDS[..], |_| &[]).iter().copied().chain(next).filter_map(|k| stop(s, k)).map(|at| Target { at, name: "Letters" }));
            }
            Need::Dash(_) => {
                let (k, name) = if c.express.ride.time.is_none() { (crate::story::dash::FROM, "Start of the race") } else { (crate::story::dash::TO, "End of the race") };
                all.extend(stop(s, k).map(|at| Target { at, name }));
            }
            Need::Record(_) if c.second.race.is_none() => all.extend(stop(s, super::second::START).map(|at| Target { at, name: "Start of the race" })),
            Need::Record(_) | Need::Second => all.extend(stop(s, 0).map(|at| Target { at, name: "Platform of Eikdal" })),
            Need::Trail(_) if c.story.counted(*n) == 0 => all.extend(village(s).map(|at| Target { at, name: "The last village" })),
            Need::Cull(_) => all.extend(c.wolves.way.get(crate::life::trail::TRAIL - 1).map(|at| Target { at: *at, name: "The den" })),
            Need::Raids(_) => all.extend(c.wolves.pasture.map(|p| [p[0], p[2]]).or_else(|| village(s)).map(|at| Target { at, name: "Sheep" })),
            Need::Lead(_) => {
                let stage = c.story.counted(*n) as usize;
                all.extend(c.wolves.way.get(crate::life::trail::TRAIL + stage).map(|at| Target { at: *at, name: "Meat for the wolves" }));
                all.extend(c.wolves.way.get(crate::life::trail::TRAIL - 1).filter(|_| stage == 0).map(|at| Target { at: *at, name: "The den" }));
            }
            Need::Rescue(_) => all.extend(c.rescue.mine.flatten().map(|m| Target { at: [m.mouth()[0], m.mouth()[2]], name: "The buried mine" })),
            Need::Quench(_) => all.extend(c.wildfire.at.map(|at| Target { at, name: "Forest fire" })),
            Need::Cities(_) => all.extend(s.sim.world.cities.keys().filter(|site| !s.sim.world.lit(**site)).map(|v| Target { at: [v[0], v[2]], name: "A town without power" })),
            Need::Lower(_) => all.extend(c.flood.yards.first().map(|y| Target { at: [y.middle()[0], y.middle()[2]], name: "Lower houses" })),
            _ => {}
        }
    }
    all
}
