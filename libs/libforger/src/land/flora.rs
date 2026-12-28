//! Which wild flowers grow where. Every kind has its own patches, dense in
//! some meadows and single stalks between them. Wild bees nest under the
//! crowns of oaks. Worlds from before get both by and by, see `plants.rs`.

use super::{dice, smooth, unit, Region};
use crate::block::{self, Id};
use crate::noise::noise2d;
use crate::world::SEA_LEVEL;

/// Lands with this number and later ones are made with flowers.
pub const SINCE: u8 = 6;
/// Blocks along a patch of one kind.
const PATCH: f32 = 15.0;
/// Chunks in a hundred with a nest, if an oak stands there.
const NESTS: u32 = 22;

/// The kind that grows at a place, where the ground lets one grow.
pub fn kind(seed: u32, x: i32, z: i32, region: Region, height: i32) -> Id {
    let kinds: &[Id] = match region {
        _ if height <= SEA_LEVEL + 3 && region != Region::North => &[block::IRIS, block::IRIS, block::DAISY],
        Region::Meadow | Region::Desert => &[block::POPPY, block::CORNFLOWER, block::DANDELION, block::DAISY, block::LAVENDER, block::SUNFLOWER, block::TULIP, block::TANSY, block::MARIGOLD],
        Region::Forest => &[block::FOXGLOVE, block::BELLFLOWER, block::DAISY, block::TANSY, block::DANDELION, block::TULIP],
        Region::Mountains if height > 84 => &[block::EDELWEISS, block::HEATHER, block::EDELWEISS, block::BELLFLOWER],
        Region::Mountains => &[block::HEATHER, block::BELLFLOWER, block::DAISY, block::MARIGOLD],
        Region::North => &[block::HEATHER, block::EDELWEISS],
    };
    // Patches run into each other.
    let fray = |v: i32, k: f32| (v as f32 + noise2d(x as f32 * 0.13 + k, z as f32 * 0.13 - k) * 5.0) / PATCH;
    let (px, pz) = (crate::math::floor(fray(x, 7.3)), crate::math::floor(fray(z, 31.9)));
    let guest = dice(seed, x, z, 62) % 5 == 0;
    kinds[dice(seed, px, pz, 63 + guest as u32) as usize % kinds.len()]
}

/// How close they stand, as a part of all places.
pub fn density(seed: u32, x: i32, z: i32) -> f32 {
    let shift = (seed & 0x3FF) as f32 * 0.61;
    let n = noise2d(x as f32 * 0.031 + shift, z as f32 * 0.031 - shift);
    0.008 + 0.17 * smooth(0.1, 0.75, n)
}

/// Whether the land was made with a flower here.
pub(super) fn grows(seed: u32, x: i32, z: i32, region: Region) -> bool {
    let less = if region == Region::North { 0.25 } else { 1.0 };
    unit(dice(seed, x, z, 61)) < density(seed, x, z) * less
}

/// Whether a chunk is one of those with a nest.
pub(super) fn homely(seed: u32, cx: i32, cz: i32) -> bool {
    dice(seed, cx, cz, 65) % 100 < NESTS
}

/// The free cell beside the trunk of an oak, right below its leaves. The
/// trunk begins at `foot`.
pub fn perch(get: &dyn Fn([i32; 3]) -> Id, [x, y, z]: [i32; 3], turn: u32) -> Option<[i32; 3]> {
    let tall = (0..12).take_while(|up| get([x, y + up, z]) == block::WOOD_LOG).count() as i32;
    if tall < 3 || get([x, y + tall, z]) != block::LEAVES {
        return None;
    }
    let sides = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    (0..4).map(|i| sides[(turn as usize + i) % 4]).find_map(|[dx, dz]| {
        let at = |up: i32| [x + dx, y + up, z + dz];
        (1..tall).find(|up| get(at(*up)) == block::AIR && get(at(up + 1)) == block::LEAVES).map(at)
    })
}
