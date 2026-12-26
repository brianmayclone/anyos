//! What the campaign begins with: rails that end behind the platform, a
//! broken viaduct and a buried tunnel.

use super::{Demo, Scene, Stop};
use crate::state::GameState;

pub fn last_rail(s: &mut GameState) -> Demo {
    let lines = &s.sim.world.lines;
    let mut stops = alloc::vec::Vec::new();
    let mut see = |[x, y, z]: [i32; 3], from: [f32; 3], to: [f32; 3]| {
        let at = |p: [f32; 3]| [x as f32 + p[0], y as f32 + p[1], z as f32 + p[2]];
        stops.push(Stop { from: at(from), to: at(to) });
    };
    if let Some(home) = lines.home() {
        see(home, [6.0, 4.0, 7.0], [30.0, 0.0, 0.0]);
        see(home, [34.0, 2.0, 1.5], [4.0, 1.0, 0.0]);
    }
    if let Some((gap, [before, fall])) = lines.wounds() {
        see(gap, [-14.0, 9.0, 24.0], [2.0, -5.0, 0.0]);
        see(gap, [-20.0, 1.2, 0.0], [10.0, -1.0, 0.0]);
        let to = [0, 1, 2].map(|i| (fall[i] - before[i]) as f32);
        see(before, [0.5, 0.4, 0.5], [to[0] + 0.5, to[1] + 1.0, to[2] + 0.5]);
    }
    s.player.set_flying(true);
    Demo::of(Scene::Tour(stops))
}

/// The first chapter: the letter, everybody of the story is spoken to, gets
/// what they wait for, and the first question is answered.
pub fn first_chapter(s: &mut GameState) -> Demo {
    if let Some(world) = crate::campaign::create(42) {
        crate::menu::open_world(s, &world.id);
    }
    Demo::of(Scene::Chapter)
}

/// One step every few seconds. Goods come from nowhere here, the people do not.
pub(super) fn tell(s: &mut GameState, second: u32) {
    use crate::story::tasks::Need;
    use crate::story::Who;
    let Some(c) = &s.campaign else { return };
    if second < 8 {
        return;
    }
    if crate::campaign::asks(s).is_some() {
        if second % 8 == 7 {
            crate::campaign::choose(s, 0);
        }
        return;
    }
    let Some(task) = c.story.open().next() else { return };
    let (number, needs, name) = (task.number, task.needs, task.name);
    let who = Who::ALL.into_iter().find(|w| c.story.business(*w).is_some_and(|t| t.number == number));
    for (row, n) in needs.iter().enumerate() {
        match *n {
            Need::Bring(_, id, n) | Need::Carry(id, n) => while s.inventory.count(id) < n { s.inventory.add_block(id); },
            Need::Stand(id, n) => {
                let (x, y, z) = s.player.position();
                for i in 0..n as i32 {
                    s.sim.world.set_block(x as i32 + i - 1, y as i32, z as i32 - 3 - row as i32, id);
                }
            }
            Need::Depth(n) => {
                // A shaft, as deep as asked.
                let (x, _, z) = s.player.position();
                let (x, z) = (x as i32 + 6, z as i32);
                let top = s.sim.world.height(x, z);
                (top - n as i32 - 3..=top + 1).for_each(|y| s.sim.world.set_block(x, y, z, crate::block::AIR));
                s.player.move_to(x as f32 + 0.5, (top - n as i32 - 2) as f32, z as f32 + 0.5);
            }
            _ => {}
        }
    }
    let Some(who) = who else { return };
    let at = s.sim.world.lines.home().unwrap_or_default();
    let found = s.sim.life.creatures.iter().find(|c| c.species == crate::life::Species::Villager && crate::life::village::NAMES.get(c.master as u8 as usize) == Some(&who.name())).map(|c| c.pos);
    let Some(p) = found else {
        // They come out once somebody is in the village.
        s.player.move_to(at[0] as f32, at[1] as f32 + 1.0, at[2] as f32 - 28.0);
        anyos_std::println!("forger: {} is not here yet", who.name());
        return;
    };
    s.player.move_to(p[0], p[1] + 0.1, p[2] + 2.4);
    s.player.yaw = 0.0;
    s.player.pitch = 0.0;
    if second % 3 == 0 && crate::session::speak(s) {
        anyos_std::println!("forger: spoke to {} about {}", who.name(), name);
    }
}
