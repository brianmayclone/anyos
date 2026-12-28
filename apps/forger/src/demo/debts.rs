//! Salt by night: into the light of a guard once, then behind their backs.

use super::errands::look;
use super::{Demo, Scene};
use crate::block::*;
use crate::life::errand::Errand;
use crate::math::*;
use crate::state::GameState;
use crate::story::choices::DEBT;

pub fn debts(s: &mut GameState) -> Demo {
    let mut demo = super::errands::errands(s);
    demo.scene = Scene::each(work);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        told[106 / 8] |= 1 << (106 % 8);
        told.extend([255, DEBT, 1, 0]);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    // What walks at night is not what this is about.
    s.vitals.survival = false;
    (0..80).for_each(|_| _ = s.inventory.add_block(SALT));
    demo
}

pub fn work(s: &mut GameState, second: u32, new: bool) {
    let guards: alloc::vec::Vec<_> = s.sim.life.creatures.iter().filter(|c| matches!(c.mind.errand, Some(Errand::Paces(..) | Errand::Halts))).map(|c| (c.pos, c.ahead)).collect();
    let door = s.campaign.as_ref().and_then(|c| c.debts.door).map(crate::sim::middle);
    if new && second == 3 {
        let Some(well) = s.sim.world.lines.village(crate::campaign::debts::STOP) else { return };
        s.sim.world.ensure_chunks_around(well[0], well[2], 5);
        let at = crate::sim::middle(well);
        look(s, add(at, [2.0, 1.0, 2.0]), at);
    }
    let Some(door) = door else { return };
    if new {
        match second {
            6 | 26 => {
                edge(s, door);
            }
            // Right into the light.
            20 => {
                if let Some((pos, ahead)) = guards.first() {
                    let to = add(*pos, scale(ahead_flat(*ahead), 5.0));
                    look(s, [to[0], pos[1] + 0.1, to[2]], *pos);
                }
            }
            _ => {}
        }
        let salt = s.inventory.count(SALT);
        let runs = s.campaign.as_ref().map(|c| c.story.counted(crate::story::tasks::Need::Smuggle(4)));
        anyos_std::println!("forger: debts {}s guards {:?} salt {} runs {:?}", second, guards.iter().map(|g| length(sub(g.0, door)) as i32).collect::<alloc::vec::Vec<_>>(), salt, runs);
    }
    // To the door as soon as both have just gone past it, and away again.
    if !(35..150).contains(&second) || guards.len() < 2 {
        return;
    }
    let past = guards.iter().all(|(pos, ahead)| dot(ahead_flat(*ahead), normalize(sub(door, *pos))) < -0.2 && (3.0..7.0).contains(&length(sub(*pos, door))));
    let there = length(sub(crate::session::place(s), door)) < 3.0;
    let shut = s.campaign.as_ref().is_some_and(|c| c.debts.shut());
    if past && !there && !shut {
        anyos_std::println!("forger: debts goes, guards {:?}", guards.iter().map(|g| sub(g.0, door).map(|v| (v * 10.0) as i32)).collect::<alloc::vec::Vec<_>>());
        look(s, door, add(door, [6.0, 0.0, 0.0]));
    } else if there && shut {
        edge(s, door);
    }
}

fn ahead_flat(a: V3) -> V3 {
    normalize([a[0], 0.0, a[2]])
}

/// Stand at the edge of the village, further than a guard sees.
fn edge(s: &mut GameState, door: V3) {
    let Some(well) = s.sim.world.lines.village(crate::campaign::debts::STOP) else { return };
    let to = add(door, scale(ahead_flat(sub(door, crate::sim::middle(well))), 25.0));
    let y = crate::life::ground(&s.sim.world, floor(to[0]), floor(to[2])).unwrap_or(floor(door[1]) + 2);
    look(s, [to[0], y as f32, to[2]], door);
}
