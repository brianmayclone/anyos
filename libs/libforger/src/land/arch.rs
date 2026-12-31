//! Arches of a railway bridge as whoever draws them needs them. The blocks go
//! up in steps, the picture has a round arch cut out of them.

use super::{Lines, Way, SPAN};
use crate::block;
use crate::math::*;
use crate::world::World;

/// Half the way between two pillars, and how far the arch rises on it.
pub const HALF: f32 = 4.5;
pub const RISE: f32 = 4.0;
/// Blocks beside the rails a bridge reaches.
pub const WIDE: i32 = 2;

/// A column between two pillars.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Arch {
    /// Blocks from the middle of the arch along the line, and beside the rails.
    pub along: i32,
    pub beside: i32,
    /// Highest block below the rails here, and at the low end of the arch.
    pub y: i32,
    pub low: i32,
    /// Direction of the next step: north, east, south, west.
    pub ahead: usize,
}

impl Arch {
    /// Height of the arch at a distance from its middle.
    pub fn height(&self, along: f32) -> f32 {
        let t = (along / HALF).clamp(-1.0, 1.0);
        self.low as f32 - 1.0 - RISE * (1.0 - sqrt((1.0 - t * t).max(0.0)))
    }

    /// Cells below the deck that are in the way of the round shape, by the
    /// steps `Lines::build` makes.
    pub fn steps(&self) -> core::ops::Range<i32> {
        let down = match self.along.abs() {
            4 => 5,
            3 => 3,
            2 => 2,
            _ => 1,
        };
        self.y - down..self.y - 1
    }
}

impl Lines {
    /// The arch above a column. `None` where the line bends or the bridge ends
    /// before the next pillar.
    pub fn arch(&self, x: i32, z: i32) -> Option<Arch> {
        let leg = self.leg(x, z)?;
        let (s, beside) = leg.nearest(x, z)?;
        let along = (s - 1).rem_euclid(SPAN) - SPAN / 2;
        if beside.abs() > WIDE || along.abs() as f32 > HALF {
            return None;
        }
        let middle = s - along;
        let ahead = leg.ahead(middle);
        let mut low = i32::MAX;
        for s in middle - SPAN / 2..=middle + SPAN / 2 {
            let (y, way) = *leg.beds.get(usize::try_from(s).ok()?)?;
            // Near a bend some columns belong to two steps.
            let bent = [-WIDE - 1, 0, WIDE + 1].iter().any(|by| leg.ahead(s + by) != ahead);
            if way != Way::Bridge || leg.gone.contains(&s) || bent {
                return None;
            }
            low = low.min(y as i32);
        }
        Some(Arch { along, beside, y: leg.beds[s as usize].0 as i32, low, ahead })
    }
}

impl Lines {
    /// How much the bed of a bridge rises above its gravel, at the corners
    /// x + 2 z of a column. Slopes are as long as those of the rails.
    pub fn ramp(&self, x: i32, z: i32) -> Option<[f32; 4]> {
        let leg = self.leg(x, z)?;
        let (s, _) = leg.nearest(x, z)?;
        let ramp = leg.shape(s).checked_sub(block::RAMP)?;
        let (to, piece) = (ramp / block::PIECES, ramp % block::PIECES);
        let part = |n: u8| n as f32 / block::PIECES as f32;
        Some(core::array::from_fn(|i| {
            let (east, south) = (i % 2 == 1, i / 2 == 1);
            let upper = [!south, east, south, !east][to as usize];
            part(piece + upper as u8)
        }))
    }
}

/// Whether nobody has changed the arch above a column or built at it.
pub fn whole(world: &World, [x, z]: [i32; 2], arch: &Arch) -> bool {
    let [dx, dz] = [[0, -1], [1, 0], [0, 1], [-1, 0]][arch.ahead];
    let middle = [x - dx * arch.along, z - dz * arch.along];
    let (long, wide) = (SPAN / 2, WIDE + 1);
    let [rx, rz] = if dx != 0 { [long, wide] } else { [wide, long] };
    let (low, high) = (arch.low - 6, arch.low + 2);
    (middle[0] - rx..=middle[0] + rx).all(|x| {
        let edits = world.modifications.range((x, low, i32::MIN)..=(x, high, i32::MAX));
        !edits.into_iter().any(|(c, _)| (middle[1] - rz..=middle[1] + rz).contains(&c.2))
    }) && arch.steps().all(|y| y <= world.height(x, z) || world.get_block(x, y, z) == block::COBBLESTONE)
}
