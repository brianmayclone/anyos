//! Houses of glass: the sun gets in and its warmth stays, if every side is
//! closed.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use crate::block;
use crate::life::homes::explore;
use crate::physics::Cell;
use crate::world::World;

/// How warm it is in there in the coldest winter.
pub const WARMTH: f32 = 0.75;
/// Free cells of the largest one.
const ROOM: usize = 1600;
/// Plants so close to one that stands open are not looked at again.
const BESIDE: i32 = 10;

/// The rooms around the plants, each looked at once.
#[derive(Default)]
pub struct Houses {
    closed: Vec<(BTreeSet<Cell>, bool)>,
    open: Vec<Cell>,
}

impl Houses {
    /// Whether a plant stands in a house of glass that keeps the warmth.
    pub fn warm(&mut self, world: &World, at: Cell) -> bool {
        if !covered(world, at) {
            return false;
        }
        if let Some((_, warm)) = self.closed.iter().find(|(free, _)| free.contains(&at)) {
            return *warm;
        }
        if self.open.iter().any(|o| (0..3).all(|i| (o[i] - at[i]).abs() <= BESIDE)) {
            return false;
        }
        let Ok(room) = explore(world, at, ROOM) else {
            self.open.push(at);
            return false;
        };
        let (mut glass, mut all) = (0, 0);
        for &[x, y, z] in room.free.iter().filter(|[x, y, z]| room.rim.contains(&[*x, y + 1, *z])) {
            glass += block::is_glass(world.get_block(x, y + 1, z)) as u32;
            all += 1;
        }
        let warm = glass * 2 >= all;
        self.closed.push((room.free, warm));
        warm
    }
}

/// Glass is the first thing above a plant.
pub fn covered(world: &World, [x, y, z]: Cell) -> bool {
    (y + 1..=world.top(x, z)).map(|y| world.get_block(x, y, z)).find(|id| block::is_solid(*id)).is_some_and(block::is_glass)
}

/// Ripe wheat in warm houses around a place.
pub fn harvest(world: &World, at: Cell, reach: i32) -> u16 {
    let mut houses = Houses::default();
    let near = world.plants.iter().filter(|c| (0..3).all(|i| (c[i] - at[i]).abs() <= reach));
    near.filter(|c| block::wheat(world.get_block(c[0], c[1], c[2])) == Some(block::RIPE)).filter(|c| houses.warm(world, **c)).count() as u16
}
