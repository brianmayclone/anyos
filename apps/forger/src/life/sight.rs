//! Whether something can be seen from a place.

use crate::block;
use crate::math::*;
use crate::world::World;

/// Whether nothing solid stands between two places.
pub fn clear(world: &World, from: V3, to: V3) -> bool {
    let way = sub(to, from);
    let steps = floor(length(way) * 2.0).max(1);
    (1..steps).all(|i| {
        let [x, y, z] = cell(add(from, scale(way, i as f32 / steps as f32)));
        !block::is_solid(world.get_block(x, y, z))
    })
}
