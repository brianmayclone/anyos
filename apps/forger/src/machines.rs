//! Machines: water wheels, belts, lifts and water pipes. What runs follows from the
//! blocks around, so host and guests find out alike and nothing of it is
//! saved but the height of the lifts. Rules only, `render/machines.rs`
//! draws them.

#[path = "machines/belt.rs"]
pub mod belt;
#[path = "machines/lift.rs"]
pub mod lift;
#[path = "machines/pipes.rs"]
pub mod pipes;
#[path = "machines/wheel.rs"]
pub mod wheel;

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Seconds between two looks at what drives the machines.
const BEAT: f32 = 0.2;

#[derive(Default)]
pub struct Machines {
    wait: f32,
    pub lifts: lift::Lifts,
    pub pipes: pipes::Pipes,
}

impl Machines {
    /// Find out what runs now. Returns whether it was time to look.
    pub fn look(&mut self, world: &mut World, dt: f32) -> bool {
        self.wait -= dt;
        if self.wait > 0.0 || world.machines.is_empty() && self.lifts.cabs.is_empty() && world.running.is_empty() {
            return false;
        }
        self.wait = BEAT;
        let of = |world: &World, id: block::Id| -> Vec<Cell> { world.machines.iter().copied().filter(|&[x, y, z]| block::item(crate::circuit::at(world, [x, y, z])) == id).collect() };
        let mut now: BTreeMap<Cell, f32> = BTreeMap::new();
        for cell in of(world, block::WATER_WHEEL) {
            // Far away it goes on as somebody left it.
            let speed = if wheel::known(world, cell) { wheel::speed(world, cell) } else { world.running.get(&cell).copied().unwrap_or(0.0) };
            if speed != 0.0 {
                now.insert(cell, speed);
            }
            if (speed != 0.0) != world.running.contains_key(&cell) {
                world.sparks.push(cell);
            }
        }
        world.running = now;
        let belts = belt::driven(world, of(world, block::BELT).into_iter().collect());
        world.running.extend(belts.into_iter().map(|c| (c, belt::SPEED)));
        self.lifts.look(world, of(world, block::LIFT));
        let (rams, taps) = (of(world, block::RAM), of(world, block::TAP));
        self.pipes.look(world, rams, taps, BEAT);
        world.running.extend(self.pipes.flowing().map(|c| (c, 1.0)));
        true
    }
}

/// How the ground or the water below somebody's feet carries them along.
pub fn carries(world: &World, feet: V3) -> V3 {
    let [x, y, z] = cell(add(feet, [0.0, 0.3, 0.0]));
    if world.get_block(x, y, z) == block::WATER {
        return world.current(x, z);
    }
    belt::push(world, feet).unwrap_or([0.0; 3])
}
