//! A wheel in a river. The water pushes the paddles below it, and a cable
//! beside it gets power.

use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// From the axle to the tips of the paddles.
pub const RADIUS: f32 = 1.42;
/// Slower water does not move it.
const LEAST: f32 = 0.35;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    /// Radians a second, against the clock seen from the south or east.
    Turns(f32),
    /// No water, or too little, at the paddles.
    Dry,
    /// Water reaches the axle and brakes as much as it drives.
    Deep,
    /// Something is in the way of the paddles.
    Blocked,
    /// The water stands still.
    Still,
}

/// Whether the wheel stands along the x axis. It follows the river.
pub fn along_x(world: &World, [x, _, z]: Cell) -> bool {
    let [a, _, b] = world.current(x, z);
    a.abs() >= b.abs()
}

pub fn known(world: &World, [x, _, z]: Cell) -> bool {
    [(-2, 0), (2, 0), (0, -2), (0, 2)].iter().all(|(a, b)| world.is_loaded(x + a, z + b))
}

pub fn state(world: &World, at: Cell) -> State {
    let [x, y, z] = at;
    let flow = world.current(x, z);
    let along = along_x(world, at);
    let get = |side: i32, up: i32| if along { world.get_block(x + side, y + up, z) } else { world.get_block(x, y + up, z + side) };
    let around = (-1..=1).flat_map(|up| (-1..=1).map(move |side| (side, up))).filter(|&c| c != (0, 0));
    if around.clone().any(|(side, up)| block::is_solid(get(side, up))) {
        return State::Blocked;
    }
    if get(-1, 0) == block::WATER || get(1, 0) == block::WATER {
        return State::Deep;
    }
    if (-1..=1).filter(|&side| get(side, -1) == block::WATER).count() < 2 {
        return State::Dry;
    }
    let push = if along { flow[0] } else { flow[2] };
    if push.abs() < LEAST {
        return State::Still;
    }
    // Below the axle the paddles go with the water.
    State::Turns(push / RADIUS)
}

pub fn speed(world: &World, at: Cell) -> f32 {
    if let State::Turns(speed) = state(world, at) { speed } else { 0.0 }
}

/// Where its paddles leave the water, for the splashes.
pub fn splash(world: &World, at: Cell, speed: f32) -> V3 {
    let side = if speed > 0.0 { 0.9 } else { -0.9 };
    let out = if along_x(world, at) { [side, -0.95, 0.0] } else { [0.0, -0.95, side] };
    add([at[0] as f32 + 0.5, at[1] as f32 + 0.5, at[2] as f32 + 0.5], out)
}
