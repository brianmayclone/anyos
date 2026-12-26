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
    // Pumps and a still over a ditch.
    for i in -4..=5 {
        set([i, 0, 7], WATER);
        set([i, 1, 7], if i == 5 { STILL } else if i == 4 { AIR } else { PUMP });
        set([i, -1, 7], CONCRETE);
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
