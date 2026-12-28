//! The second engine: its shed full of rubble, dug out step by step, rails
//! to the main line, and the run against the clock.

use super::errands::look;
use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::net::server::HOST;
use crate::physics::rail::shape;
use crate::sim::middle;
use crate::state::GameState;
use crate::story::tasks::SECOND;

const CLEAR: u32 = 24;

pub fn second(s: &mut GameState) -> Demo {
    let mut demo = super::errands::errands(s);
    demo.scene = Scene::each(work);
    demo
}

fn is_done(s: &GameState, n: u8) -> bool {
    s.campaign.as_ref().is_some_and(|c| c.story.is_done(n))
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let Some(shed) = s.campaign.as_ref().and_then(|c| c.second.shed).flatten() else { return };
    let (engine, out) = shed.engine();
    let yard = middle(shed.yard());
    if !new {
        return;
    }
    let seen = s.sim.rails.seen.iter().filter(|e| e.kind == LOCO && e.id != 1).map(|e| (e.id, e.pos, e.speed)).last();
    let race = s.campaign.as_ref().and_then(|c| c.second.race.time);
    let done: alloc::vec::Vec<u8> = (114..=117).filter(|n| is_done(s, *n)).collect();
    anyos_std::println!("forger: second {}s engine {:?} race {:?} done {:?} seat {}", second, seen, race, done, s.player.seat.is_some());
    let side = |a: f32, b: f32, up: f32| add(yard, [out[0] * a, up, b]);
    match second {
        2 => look(s, side(3.0, 7.0, 1.0), middle(engine)),
        9 => look(s, side(-1.5, -1.7, 0.0), add(middle(engine), [0.0, 1.0, 0.0])),
        // Rubble goes from the door on, one block after the other.
        12..CLEAR => {
            let mut left: alloc::vec::Vec<_> = shed.inside().filter(|c| matches!(s.sim.world.get_block(c[0], c[1], c[2]), GRAVEL | WOOD_PLANKS)).collect();
            left.sort_by_key(|c| (c[0] - shed.yard()[0]).abs() - c[1]);
            let share = left.len() / (CLEAR - second) as usize + 1;
            for c in left.into_iter().take(share) {
                s.sim.world.set_block(c[0], c[1], c[2], AIR);
                s.sim.changed(c, add(middle(c), [0.3, 0.0, 0.2]));
            }
        }
        CLEAR => look(s, side(1.0, 3.5, 0.6), add(middle(engine), [0.0, 0.8, 0.0])),
        30 => {
            if let Some(c) = &mut s.campaign {
                let mut told = c.story.pack();
                told[SECOND as usize / 8] |= 1 << (SECOND % 8);
                c.story = crate::story::Story::unpack(&told).unwrap_or_default();
            }
        }
        // She stands on the main line close to the third stop, with steam.
        36 => {
            let way = super::lastrail::bed(&s.sim.world, crate::campaign::second::START);
            for c in &way {
                if shape(&s.sim.world, *c).is_none() {
                    let shape = s.sim.world.lines.planned(*c).unwrap_or(0);
                    s.sim.world.set_block(c[0], c[1], c[2], rail_cell(shape));
                }
            }
            let Some((id, ..)) = seen else { return };
            let Some(&at) = way.get(way.len().saturating_sub(12)) else { return };
            s.sim.rails.take(id);
            let to = add(middle(at), [0.0, 1.0, 2.0]);
            s.player.move_to(to[0], to[1], to[2]);
            if s.sim.put(at, LOCO, add(middle(at), [1.0, 0.0, 0.0])) {
                s.sim.rails.step(&mut s.sim.world, |_| true, 0.0);
            }
        }
        38 => {
            let Some((id, ..)) = seen else { return };
            s.sim.rails.handle(HOST, id, COAL_ORE, 32);
            s.sim.rails.handle(HOST, id, AIR, 0);
        }
        44 => s.player.forward = true,
        _ => {}
    }
}
