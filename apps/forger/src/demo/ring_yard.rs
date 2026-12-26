//! A complete Tokamak with everything around it, for the scene and for the
//! checks. The heart stands two blocks above the middle of the floor.

use crate::block::*;
use crate::sim::ring::TUBE;
use crate::world::World;

/// Half the width of the floor.
pub const HALF: i32 = 12;
/// Distance of the line that leads once around.
const LOOP: i32 = 6;

pub fn build(w: &mut World, [x, y, z]: [i32; 3]) {
    let mut set = |c: [i32; 3], id| w.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-HALF..=HALF).flat_map(|i| (-HALF..=HALF).map(move |k| (i, k))) {
        set([i, 0, k], CONCRETE);
        if i.abs().max(k.abs()) == LOOP {
            set([i, 1, k], CABLE);
        }
    }
    set([0, 1, 0], CONCRETE);
    set([0, 2, 0], HEART);
    for (n, (i, k)) in TUBE.into_iter().enumerate() {
        set([i, 1, k], CONCRETE);
        set([i, 2, k], VESSEL);
        if n % 2 == 0 {
            set([i, 3, k], COIL);
        }
    }
    // Pumps and a still in the ground beside a ditch, their cable on top.
    for i in -4..=5 {
        set([i, 0, 7], if i == 5 { STILL } else if i == 4 { CONCRETE } else { PUMP });
        set([i, 1, 7], CABLE);
        set([i, 0, 8], WATER);
        (7..=8).for_each(|k| set([i, -1, k], CONCRETE));
    }
    for i in [-3, -1, 1, 3] {
        set([-7, 1, i], COOLER);
        set([i, 1, -7], HEATER);
    }
    for k in -6..=6 {
        set([7, 1, k], TURBINE);
    }
    set([-5, 1, 5], CONSOLE);
    // What starts it.
    for k in -9..=-7 {
        set([-LOOP, 1, k], CABLE);
    }
    for i in -10..=10 {
        set([i, 1, -9], CABLE);
        set([i, 1, -10], fueled(TANK));
        if i > 4 {
            set([i, 1, -8], fueled(TANK));
        }
    }
}

/// The yard with a ditch from a lake to the pumps.
pub fn plan(at: [i32; 3]) -> super::builder::Plan {
    let ditch = (9..=HALF + 1).map(|k| [0, 0, k]);
    let mut plan = super::builder::Plan::read(at, ditch, |c| (0..=8).contains(&c[1]) && !(c[0] == 0 && c[1] == 0 && c[2] > 8), build);
    // Nothing else stands in the yard.
    for (i, k) in (-HALF..=HALF).flat_map(|i| (-HALF..=HALF).map(move |k| (i, k))) {
        (1..=16).for_each(|h| {
            plan.want.entry([at[0] + i, at[1] + h, at[2] + k]).or_insert(AIR);
        });
    }
    plan
}

/// Where the lake has to be, seen from the middle.
pub const LAKE: [i32; 3] = [0, 0, HALF + 2];
