//! Places the open tasks lead to, for the map and the pointer.

use alloc::borrow::Cow;
use alloc::vec::Vec;

use super::{stations, Campaign};
use crate::sim::Sim;
use crate::story::tasks::Need;
use crate::story::PARTS;

pub struct Target {
    pub at: [i32; 2],
    pub name: Cow<'static, str>,
}

/// The well of the last village in the north.
fn stop(sim: &Sim, k: i32) -> Option<[i32; 2]> {
    sim.world.lines.village(k).map(|[x, _, z]| [x, z])
}

fn village(sim: &Sim) -> Option<[i32; 2]> {
    sim.world.lines.north()?.village.map(|v| [v.pos[0], v.pos[2]])
}

pub fn of(c: &Campaign, sim: &Sim) -> Vec<Target> {
    let mut all = Vec::new();
    for (task, i, n) in c.story.open().flat_map(|t| t.needs.iter().enumerate().map(move |(i, n)| (t.number, i, n))) {
        match *n {
            Need::Station(which) if c.story.counted(*n).count_ones() < PARTS => {
                all.extend(stations::middle(c, &sim.world.lines, which).map(|at| Target { at, name: stations::name(which).into() }));
            }
            Need::Read => all.extend(c.site.ruin.map(|r| Target { at: [r.middle[0], r.middle[2]], name: "The plant".into() })),
            Need::Seal(_) => all.extend(c.site.ruin.map(|r| Target { at: [r.middle[0], r.middle[2]], name: "The plant".into() })),
            Need::Spring if c.story.handed(task, i) == 0 => all.extend(village(sim).map(|at| Target { at, name: "The last village".into() })),
            // Only the land they lie in, the counter has to find them.
            Need::Leaks => all.extend(c.site.ruin.zip(village(sim)).map(|(r, v)| Target { at: [(r.middle[0] + v[0]) / 2, (r.middle[2] + v[1]) / 2], name: "Slag in the ground".into() })),
            Need::Dams => {
                let done = c.story.handed(task, i);
                all.extend(c.flood.yards.iter().enumerate().filter(|(k, _)| done >> k & 1 == 0).map(|(_, y)| Target { at: [y.middle()[0], y.middle()[2]], name: "Lower houses".into() }));
                all.extend(c.flood.weak.map(|at| Target { at, name: "Water comes through here".into() }));
            }
            Need::Flood => {
                all.extend(c.flood.yards.iter().map(|y| Target { at: [y.middle()[0], y.middle()[2]], name: "Lower houses".into() }));
                all.extend(c.flood.weak.map(|at| Target { at, name: "Water comes through here".into() }));
            }
            Need::Smuggle(_) => all.extend(c.debts.door.or_else(|| sim.world.lines.village(super::debts::STOP)).map(|d| Target { at: [d[0], d[2]], name: "The back door".into() })),
            // The first place only, from there on the prints lead.
            Need::Street(_) => all.extend(stop(sim, super::ambition::STREET).map(|at| Target { at, name: "The new street".into() })),
            Need::Branch => all.extend(c.branch.goals.found().map(|at| Target { at, name: "A village without a train".into() })),
            Need::Cargo(_) => all.extend(c.branch.goal.into_iter().chain(c.branch.goals.found().filter(|_| c.branch.goal.is_none())).map(|at| Target { at, name: "Coal for the village".into() })),
            Need::Shed => all.extend(c.second.shed.flatten().map(|d| Target { at: [d.yard()[0], d.yard()[2]], name: "The old engine shed".into() })),
            Need::Post(_) => {
                use crate::story::post::ENDS;
                let next = c.post.round.map(|r| r.next());
                all.extend(next.map_or(&ENDS[..], |_| &[]).iter().copied().chain(next).filter_map(|k| stop(sim, k)).map(|at| Target { at, name: "Letters".into() }));
            }
            Need::Dash(_) => {
                let (k, name) = if c.express.ride.time.is_none() { (crate::story::dash::FROM, "Start of the race") } else { (crate::story::dash::TO, "End of the race") };
                all.extend(stop(sim, k).map(|at| Target { at, name: name.into() }));
            }
            Need::Record(_) if c.second.race.time.is_none() => all.extend(stop(sim, super::second::START).map(|at| Target { at, name: "Start of the race".into() })),
            Need::Record(_) | Need::Second => all.extend(stop(sim, 0).map(|at| Target { at, name: "Platform of Eikdal".into() })),
            Need::Trail(_) if c.story.counted(*n) == 0 => all.extend(village(sim).map(|at| Target { at, name: "The last village".into() })),
            Need::Cull(_) => all.extend(c.wolves.way.get(crate::life::trail::TRAIL - 1).map(|at| Target { at: *at, name: "The den".into() })),
            Need::Raids(_) => all.extend(c.wolves.pasture.map(|p| [p[0], p[2]]).or_else(|| village(sim)).map(|at| Target { at, name: "Sheep".into() })),
            Need::Lead(_) => {
                let stage = c.story.counted(*n) as usize;
                all.extend(c.wolves.way.get(crate::life::trail::TRAIL + stage).map(|at| Target { at: *at, name: "Meat for the wolves".into() }));
                all.extend(c.wolves.way.get(crate::life::trail::TRAIL - 1).filter(|_| stage == 0).map(|at| Target { at: *at, name: "The den".into() }));
            }
            Need::Rescue(_) => all.extend(c.rescue.mine.flatten().map(|m| Target { at: [m.mouth()[0], m.mouth()[2]], name: "The buried mine".into() })),
            Need::Quench(_) => all.extend(c.wildfire.at.map(|at| Target { at, name: "Forest fire".into() })),
            Need::Cities(_) => all.extend(sim.world.cities.keys().filter(|site| !sim.world.lit(**site)).map(|v| Target { at: [v[0], v[2]], name: "A town without power".into() })),
            Need::Lower(_) => all.extend(c.flood.yards.first().map(|y| Target { at: [y.middle()[0], y.middle()[2]], name: "Lower houses".into() })),
            _ => {}
        }
    }
    all
}
