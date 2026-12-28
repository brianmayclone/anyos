//! Power for trains: substations take it from the lines of the land and give
//! it to the wire over the track. They only take what nobody else needs, so
//! a train gets slower before lamps and pumps go out.

use alloc::collections::BTreeMap;

use crate::circuit::Circuit;
use crate::physics::overhead::Overhead;
use crate::physics::Cell;
use crate::world::World;

/// Seconds between two looks, and looks until all masts are followed again.
const BEAT: f32 = 0.5;
const RENEW: u32 = 16;
/// Kilowatts one substation can pass on, and the steps it does that in.
const LARGEST: f32 = 800.0;
const STEP: f32 = 10.0;

#[derive(Default)]
pub struct Traction {
    wait: f32,
    beats: u32,
}

impl Traction {
    pub fn step(&mut self, world: &mut World, wire: &mut Overhead, circuit: &Circuit, dt: f32) {
        self.wait -= dt;
        if self.wait > 0.0 || world.gantries.is_empty() && wire.is_empty() {
            return;
        }
        self.wait = BEAT;
        self.beats += 1;
        if core::mem::take(&mut world.rigged) || self.beats % RENEW == 0 {
            let wish = core::mem::take(&mut wire.wish);
            wire.renew(world);
            if wish.len() == wire.wish.len() {
                wire.wish = wish;
            }
        }
        // What every line of the land has left, with what trains take now.
        let mut left: BTreeMap<Cell, f32> = BTreeMap::new();
        for post in &world.feeders {
            if let Some((spare, line)) = circuit.spare.get(post) {
                *left.entry(*line).or_insert(*spare) += world.traction.get(post).copied().unwrap_or(0.0);
            }
        }
        let mut draws: BTreeMap<Cell, f32> = BTreeMap::new();
        for (i, posts) in wire.posts.iter().enumerate() {
            let wish = ceil(wire.wish[i] / STEP) * STEP;
            let mut open = wish;
            let mut live = false;
            for post in posts {
                let Some(room) = circuit.spare.get(post).and_then(|s| left.get_mut(&s.1)) else { continue };
                live |= *room > 0.0;
                let own = draws.entry(*post).or_insert(0.0);
                let part = open.min(*room).min(LARGEST - *own).max(0.0);
                *own += part;
                *room -= part;
                open -= part;
            }
            wire.share[i] = if wish > 0.0 { (wish - open) / wish } else { live as u8 as f32 };
        }
        for post in draws.keys().chain(world.traction.keys()) {
            if draws.get(post).copied().unwrap_or(0.0) != world.traction.get(post).copied().unwrap_or(0.0) {
                world.sparks.push(*post);
            }
        }
        for post in world.feeders.clone() {
            let live = circuit.spare.get(&post).is_some_and(|s| left.get(&s.1).is_some_and(|l| *l > 0.0) || draws.get(&post).is_some_and(|d| *d > 0.0));
            let id = if live { crate::block::SUBSTATION_ON } else { crate::block::SUBSTATION };
            if crate::circuit::at(world, post) != id {
                world.set_block(post[0], post[1], post[2], id);
            }
        }
        world.traction = draws;
    }
}

fn ceil(v: f32) -> f32 {
    let n = crate::math::floor(v) as f32;
    if n < v { n + 1.0 } else { n }
}
