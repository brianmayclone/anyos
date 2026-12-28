//! Down into the buried mine, through its rubble, and out with the people.

use super::errands::look;
use super::{Demo, Scene};
use crate::block::*;
use crate::life::errand::Errand;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;

pub fn mine(s: &mut GameState) -> Demo {
    let mut demo = super::errands::errands(s);
    demo.scene = Scene::each(work);
    demo
}

fn middle(c: Cell) -> V3 {
    c.map(|v| v as f32 + 0.5)
}

/// Dig at one of the falls, with whatever slides after.
fn dig(s: &mut GameState, cells: &[Cell], from: usize, to: usize) {
    for c in cells.iter().filter(|c| s.sim.world.get_block(c[0], c[1], c[2]) == GRAVEL).skip(from).take(to - from).copied().collect::<alloc::vec::Vec<_>>() {
        s.sim.world.set_block(c[0], c[1], c[2], AIR);
        s.sim.changed(c, add(middle(c), [0.3, 0.0, 0.2]));
    }
}

pub fn work(s: &mut GameState, second: u32, new: bool) {
    if !new {
        return;
    }
    let Some(mine) = s.campaign.as_ref().and_then(|c| c.rescue.mine).flatten() else { return };
    let mouth = middle(mine.mouth());
    let end = middle(mine.waits()[0]);
    let way = normalize([end[0] - mouth[0], 0.0, end[2] - mouth[2]]);
    // Along the way, `a` blocks behind the ground in front of the steps.
    let at = |a: f32| {
        let p = add(mouth, scale(way, a + 3.0));
        [p[0], mouth[1] - a.clamp(0.0, 16.0) + 0.1, p[2]]
    };
    // Everything inside, as rubble slides along the gallery.
    let rubble: alloc::vec::Vec<Cell> = mine.cells().iter().filter(|(c, _)| c[1] < mine.mouth()[1] - 1).map(|c| c.0).collect();
    match second {
        3 => {
            let (x, z) = (mine.mouth()[0], mine.mouth()[2]);
            s.sim.world.ensure_chunks_around(x, z, 5);
            look(s, add(at(-9.0), [2.0, 3.0, 2.0]), at(2.0));
        }
        8 => look(s, at(2.0), at(12.0)),
        12 => look(s, at(18.5), at(25.0)),
        15..=17 => dig(s, &rubble, 0, 8),
        20 => {
            for _ in 0..12 {
                dig(s, &rubble, 0, 400);
            }
            look(s, at(32.0), at(40.0));
        }
        24 => look(s, at(54.0), at(62.0)),
        27..=31 => {
            dig(s, &rubble, 0, 400);
            look(s, at(57.5), at(62.0));
        }
        32 | 33 => dig(s, &rubble, 0, 400),
        34 => {
            dig(s, &rubble, 0, 400);
            look(s, at(31.0), at(38.0));
        }
        44 => look(s, add(at(-7.0), [2.0, 1.6, 2.0]), at(0.0)),
        _ => {}
    }
    let people: alloc::vec::Vec<_> = s.sim.life.creatures.iter().filter(|c| matches!(c.mind.errand, Some(Errand::Waits(_) | Errand::Climbs(_) | Errand::Caught))).map(|c| (length(sub(c.pos, mouth)) as i32, matches!(c.mind.errand, Some(Errand::Climbs(_))), c.hurt)).collect();
    let left = rubble.iter().filter(|c| s.sim.world.get_block(c[0], c[1], c[2]) == GRAVEL).count();
    let saved = s.campaign.as_ref().map(|c| (c.story.counted(crate::story::tasks::Need::Rescue(3)), c.story.is_done(105)));
    anyos_std::println!("forger: mine {}s rubble {} people {:?} saved {:?}", second, left, people, saved);
}
