//! How somebody lies in a bed.

use core::f32::consts::{FRAC_PI_2, PI};

use super::whole;
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Height of the mattress.
const HIGH: f32 = 0.46;

#[derive(Clone, Copy)]
pub struct Berth {
    /// Where the soles are, and which way the head lies.
    pub feet: V3,
    pub up: V3,
}

/// One cell stands for both halves of a bed.
pub fn of(world: &World, at: Cell) -> Option<Cell> {
    let is = |c: &Cell| block::item(world.get_block(c[0], c[1], c[2])) == block::BED;
    is(&at).then(|| whole(world, at).into_iter().filter(is).min().unwrap_or(at))
}

pub fn berth(world: &World, at: Cell) -> Option<Berth> {
    let bed = of(world, at)?;
    let halves = whole(world, bed);
    let half = |head: bool| halves.iter().copied().find(|c| block::set(world.get_block(c[0], c[1], c[2])).is_some_and(|s| s.second == head));
    let (foot, head) = (half(false)?, half(true)?);
    let up = [(head[0] - foot[0]) as f32, 0.0, (head[2] - foot[2]) as f32];
    let middle = [head[0] as f32 + 0.5, head[1] as f32 + HIGH, head[2] as f32 + 0.5];
    Some(Berth { feet: add(middle, scale(up, 0.38 - 1.72)), up })
}

impl Berth {
    /// The eyes on the pillow, and the direction they look over the blanket.
    pub fn eye(&self) -> (V3, f32) {
        let ahead = scale(self.up, -1.0);
        // As `turned`: yaw 0 looks along -z.
        let yaw = if ahead[0] > 0.5 { FRAC_PI_2 } else if ahead[0] < -0.5 { -FRAC_PI_2 } else if ahead[2] > 0.5 { PI } else { 0.0 };
        (add(add(self.feet, scale(self.up, 1.5)), [0.0, 0.42, 0.0]), yaw)
    }
}
