//! How well a molten core is shut in: concrete on every way out of it, up and
//! to the sides. Rules only.

use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Blocks of concrete a way has to cross.
const THICK: f32 = 3.0;
/// Looks around, how far they go and their steps.
const LOOKS: usize = 160;
const FAR: f32 = 16.0;
const STEP: f32 = 0.25;

/// Share of the ways that are closed, 0 to 1.
pub fn closed(world: &World, core: Cell) -> f32 {
    let from = core.map(|v| v as f32 + 0.5);
    let shut = |i: usize| {
        // Even over the upper half, along a spiral. The ground does the rest.
        let up = (i as f32 + 0.5) / LOOKS as f32;
        let (s, c) = sin_cos(i as f32 * 2.399_963);
        let round = sqrt(1.0 - up * up);
        let way = [c * round, up, s * round];
        let mut wall = 0.0;
        let mut far = 1.0;
        while far < FAR && wall < THICK - STEP {
            let [x, y, z] = add(from, scale(way, far)).map(floor);
            if world.get_block(x, y, z) == block::CONCRETE {
                wall += STEP;
            }
            far += STEP;
        }
        wall >= THICK - STEP
    };
    (0..LOOKS).filter(|i| shut(*i)).count() as f32 / LOOKS as f32
}
