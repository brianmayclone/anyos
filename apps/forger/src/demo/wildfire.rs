//! A forest beside water burns: fill a bucket, throw it, again and again.

use super::errands::look;
use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::world::{World, SEA_LEVEL};

pub fn wildfire(s: &mut GameState) -> Demo {
    let mut demo = super::errands::errands(s);
    demo.scene = Scene::each(work);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        told[103 / 8] |= 1 << (103 % 8);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    demo
}

/// A place at the shore of a lake with a forest.
fn shore(world: &mut World) -> Option<Cell> {
    let [x, _, z] = world.lines.home()?;
    let mut spots: alloc::vec::Vec<[i32; 2]> = (0..60 * 60).map(|i| [x + (i % 60 - 30) * 40, z + (i / 60 - 30) * 40]).collect();
    spots.retain(|c| {
        let h = |a: i32, b: i32| world.lines.height(c[0] + a, c[1] + b);
        (SEA_LEVEL + 1..SEA_LEVEL + 9).contains(&h(0, 0)) && [(24, 0), (-24, 0), (0, 24), (0, -24)].iter().any(|(a, b)| h(*a, *b) < SEA_LEVEL)
    });
    spots.sort_by_key(|c| (c[0] - x).abs() + (c[1] - z).abs());
    anyos_std::println!("forger: wildfire {} shores", spots.len());
    spots.into_iter().take(24).find_map(|[x, z]| {
        world.ensure_chunks_around(x, z, 4);
        let at = [x, world.height(x, z) + 1, z];
        crate::campaign::wildfire::forest(world, at).map(|_| at)
    })
}

fn flame(s: &GameState) -> Option<V3> {
    let me = crate::session::place(s);
    let all = s.sim.fire.flames.keys().map(|c| c.map(|v| v as f32 + 0.5));
    all.min_by(|a, b| length(sub(*a, me)).total_cmp(&length(sub(*b, me))))
}

fn water(world: &World, [x, _, z]: Cell) -> Option<Cell> {
    let all = (0..65 * 65).map(|i| [x + i % 65 - 32, SEA_LEVEL, z + i / 65 - 32]);
    all.filter(|c| world.get_block(c[0], c[1], c[2]) == WATER && world.get_block(c[0], c[1] + 1, c[2]) == AIR).min_by_key(|c| (c[0] - x).abs() + (c[2] - z).abs())
}

pub fn work(s: &mut GameState, second: u32, new: bool) {
    if !new {
        return;
    }
    let me = crate::session::place(s).map(floor);
    match second {
        3 => match shore(&mut s.sim.world) {
            Some(at) => look(s, add(at.map(|v| v as f32 + 0.5), [0.0, 9.0, 0.0]), add(at.map(|v| v as f32 + 0.5), [20.0, 6.0, 0.0])),
            None => anyos_std::println!("forger: wildfire no forest"),
        },
        6..=19 => {
            if let Some(f) = flame(s) {
                look(s, add(f, [13.0, 5.0, 13.0]), f);
            }
        }
        20 => {
            s.inventory.gain(BUCKET, 1);
            s.inventory.bind(BUCKET);
            if let Some(w) = water(&s.sim.world, me) {
                let w = w.map(|v| v as f32 + 0.5);
                look(s, add(w, [0.4, 0.6, 0.4]), w);
            }
        }
        21 => {
            crate::session::pour(s);
            anyos_std::println!("forger: wildfire filled {}", s.inventory.count(BUCKET_FULL));
            s.inventory.gain(BUCKET_FULL, 200);
        }
        23..=60 => {
            for _ in 0..1 {
                let Some(f) = flame(s) else { break };
                look(s, add(f, [3.0, 0.4, 3.0]), add(f, [0.0, 0.8, 0.0]));
                s.inventory.bind(BUCKET_FULL);
                crate::session::pour(s);
            }
        }
        _ => {}
    }
    let done = s.campaign.as_ref().map_or(0, |c| c.story.counted(crate::story::tasks::Need::Quench(40)));
    anyos_std::println!("forger: wildfire {}s flames {} counted {} over {:?} wet {:.2}", second, s.sim.fire.flames.len(), done, s.campaign.as_ref().map(|c| c.story.is_done(104)), s.sim.weather.wet);
}
