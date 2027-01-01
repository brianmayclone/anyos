//! How much of a day's sun a point of the land gets. Snow melts first where the
//! sun comes, and stays below trees, behind houses and in hollows.

use super::{block, Vec, World};
use crate::math::sin_cos;

/// Points of a chunk to each side.
const POINTS: usize = 17;
/// Blocks that something reaches with its shade.
const REACH: i32 = 9;
/// Places of the sun between the horizon and noon, on both sides.
const RAYS: usize = 4;

/// What stands in a column: the top of the land, then the low and the high end
/// of a crown or a house above it.
type Tower = [f32; 3];

fn tower(world: &World, x: i32, z: i32) -> Tower {
    let land = world.natural(x, z);
    let top = world.top(x, z);
    let floor = (land.min(top) + 1) as f32;
    if top <= land {
        return [floor; 3];
    }
    // Below a crown there is only a thin trunk.
    let crown = |y: i32| block::is_leaves(world.get_block(x, y, z));
    let low = if crown(top) { (land + 1..=top).find(|&y| crown(y)).unwrap_or(top) as f32 } else { floor };
    [floor, low, (top + 1) as f32]
}

/// Share of the sun that is lost at every point of a chunk, 17 in a row. The
/// sun rises in the north, stands overhead at noon and sets in the south.
pub fn shade(world: &World, cx: i32, cz: i32) -> Vec<f32> {
    let deep = POINTS + 1 + 2 * REACH as usize;
    let wide = POINTS + 1;
    let from = [cx * 16 - 1, cz * 16 - 1 - REACH];
    let towers: Vec<Tower> = (0..wide * deep).map(|i| tower(world, from[0] + (i % wide) as i32, from[1] + (i / wide) as i32)).collect();
    let rays: [[f32; 2]; RAYS] = core::array::from_fn(|i| {
        let (s, c) = sin_cos((i as f32 + 0.5) / RAYS as f32 * core::f32::consts::FRAC_PI_2);
        [s, s / c]
    });
    let whole: f32 = 4.0 * rays.iter().map(|r| r[0]).sum::<f32>();
    (0..POINTS * POINTS)
        .map(|i| {
            let (x, z) = (i % POINTS, i / POINTS + REACH as usize);
            // Where somebody filled up the land its old height lies below the
            // new one, which would look like a wall from there.
            let four = [0, 1, wide, wide + 1].map(|d| towers[z * wide + x + d]);
            let bare = |t: &&Tower| t[2] <= t[0];
            let many = four.iter().filter(bare).count();
            let eye = 0.3 + if many > 0 { four.iter().filter(bare).map(|t| t[0]).sum::<f32>() / many as f32 } else { four.iter().map(|t| t[0]).sum::<f32>() * 0.25 };
            // Both columns beside the point make the rim of a shadow soft.
            let lost: f32 = (0..2)
                .flat_map(|side| (0..2).map(move |back| (side, back)))
                .map(|(side, back)| {
                    let hidden = |rise: f32| {
                        (0..REACH as usize).any(|k| {
                            let at = if back == 0 { z + 1 + k } else { z - k };
                            let [land, low, high] = towers[at * wide + x + side];
                            let (near, far) = (eye + rise * k as f32, eye + rise * (k + 1) as f32);
                            (near + far) * 0.5 < land || far > low && near < high && high > land
                        })
                    };
                    rays.iter().filter(|r| hidden(r[1])).map(|r| r[0]).sum::<f32>()
                })
                .sum();
            lost / whole
        })
        .collect()
}
