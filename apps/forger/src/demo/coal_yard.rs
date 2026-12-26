//! A small coal power station, for the scene and for the checks: two boilers
//! with chimneys of brick, three turbines, a pump in a basin, a belt that
//! brings the coal and a generator that starts the pump.

use crate::block::*;
use crate::physics::Cell;

/// Blocks of each chimney, and where the boilers stand.
pub const HIGH: i32 = 16;
pub const BOILERS: [Cell; 2] = [[0, 1, 0], [6, 1, 0]];
/// The belt runs along the doors, sunk into the floor, from here to the east.
pub const BELT_FROM: Cell = [-9, 0, 1];

pub fn build(w: &mut crate::world::World, [x, y, z]: Cell) {
    let mut set = |c: Cell, id| w.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-11..=14).flat_map(|i| (-9..=9).map(move |k| (i, k))) {
        (1..=HIGH + 6).for_each(|h| set([i, h, k], AIR));
        (-4..=-1).for_each(|h| set([i, h, k], STONE));
        set([i, 0, k], CONCRETE);
    }
    // The basin with the pump at its rim.
    for (i, k) in (1..=5).flat_map(|i| (-7..=-4).map(move |k| (i, k))) {
        let rim = i == 1 || i == 5 || k == -7 || k == -4;
        set([i, 0, k], if rim { CONCRETE } else { WATER });
        if rim {
            set([i, 1, k], if (i, k) == (3, -4) { PUMP } else { BRICK });
        } else {
            set([i, 1, k], WATER);
        }
    }
    for [i, _, _] in BOILERS {
        set([i, 1, 0], BOILER);
        for h in 1..=HIGH + 1 {
            for (a, b) in (-1i32..=1).flat_map(|a| (-1i32..=1).map(move |b| (a, b))) {
                // Open in front of the doors, a ring of stone on top.
                let middle = (a, b) == (0, 0);
                if !middle && !(h == 1 && b == 1) {
                    set([i + a, h, b], if h == HIGH || h == 2 { STONE } else { BRICK });
                }
            }
        }
    }
    // The belt passes both doors.
    for i in BELT_FROM[0]..=6 {
        set([i, BELT_FROM[1], 1], set_cell(Set { item: BELT, direction: 1, second: false, open: false }));
    }
    // One cable along the turbines, around to the pump and to the belt.
    (-10..=9).for_each(|i| set([i, 1, 4], CABLE));
    (2..=3).for_each(|k| set([-10, 1, k], CABLE));
    set([-10, 0, 1], CABLE);
    set([-10, 1, 1], AIR);
    (-3..=3).for_each(|k| set([9, 1, k], CABLE));
    (3..=8).for_each(|i| set([i, 1, -3], CABLE));
    for i in [1, 3, 5] {
        set([i, 1, 3], TURBINE);
    }
    set([10, 1, 4], fueled(TANK));
    for i in [-6, -2, 2, 6] {
        set([i, 1, 5], LAMP);
    }
}
