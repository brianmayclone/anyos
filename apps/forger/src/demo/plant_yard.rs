//! A complete nuclear plant in a hall, for the scene and for the checks.

use crate::block::*;
use crate::physics::Cell;

/// Half the width of the hall, and its height.
const HALL: i32 = 4;
const HIGH: i32 = 8;

/// The core stands in a pool, a gangway leads around it. Turbines, generator
/// and battery stand outside in the open.
pub fn build(w: &mut crate::world::World, [x, y, z]: Cell) {
    let mut set = |c: Cell, id| w.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-9..=12).flat_map(|i| (-9..=12).map(move |k| (i, k))) {
        (1..=16).for_each(|h| set([i, h, k], AIR));
        set([i, 0, k], CONCRETE);
        let edge = i.abs().max(k.abs());
        for h in 1..=HIGH {
            let id = if edge == HALL || h == HIGH && edge < HALL || edge == HALL - 1 && h <= 2 { CONCRETE } else if edge < HALL - 1 && h <= 2 { WATER } else { continue };
            set([i, h, k], id);
        }
        if (5..=8).contains(&i) && k.abs() <= 4 {
            (1..=2).for_each(|h| set([i, h, k], CONCRETE));
        }
    }
    set([0, 1, 0], CORE);
    for (i, k) in [(3, 0), (-3, 0), (0, 3), (0, -3)] {
        set([i, 2, k], PUMP);
    }
    // A cable around the gangway, but not in the corner of the panel.
    for (i, k) in (-3i32..=3).flat_map(|i| (-3i32..=3).map(move |k| (i, k))) {
        if i.abs().max(k.abs()) == 3 && !(i < -1 && k < -1) {
            set([i, 3, k], CABLE);
        }
    }
    set([-3, 3, -3], PANEL);
    set([-2, 3, -2], AIR);
    set([-2, 3, -3], GUARD);
    for i in 4..=5 {
        set([i, 3, 0], CABLE);
    }
    (-3..=4).for_each(|k| set([6, 3, k], CABLE));
    for k in [-2, -1, 1, 2] {
        set([5, 3, k], TURBINE);
    }
    set([7, 3, 0], fueled(TANK));
    set([7, 3, 2], BATTERY);
    for k in [-3, 4] {
        set([7, 3, k], LAMP);
    }
    // Light in the hall.
    set([-1, 3, 2], AIR);
}

/// The hall with its pool below the surface of a lake beside it.
pub fn plan(at: Cell) -> super::builder::Plan {
    let ditch = [[-3, 2, 1], [-4, 2, 1]];
    let keep = |c: Cell| c[0].abs().max(c[2].abs()) <= HALL && c[1] <= HIGH || (5..=8).contains(&c[0]) && c[2].abs() <= 4 && c[1] <= 6;
    super::builder::Plan::read(at, ditch.into_iter(), keep, build)
}

/// Where the lake has to be, seen from the middle.
pub const LAKE: Cell = [-HALL - 1, 2, 1];
