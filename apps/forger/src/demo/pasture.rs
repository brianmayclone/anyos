//! Pick a continuous grassy incline for the figure study. Sample the same
//! triangle splits as the mesh and keep the patch for the entire take.
use crate::block;
use crate::math::*;
use crate::relief::Slope;
use crate::world::World;

pub struct Meadow {
    x: i32,
    z: i32,
    tiles: [Slope; 49],
}

impl Meadow {
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let (i, j) = (floor(x), floor(z));
        let a = (i - self.x).clamp(0, 6);
        let b = (j - self.z).clamp(0, 6);
        self.tiles[(a + b * 7) as usize].at(x - i as f32, z - j as f32)
    }

    // A flat block beside a sloped one can still form a ledge. Check
    // both ends of each shared edge and both triangles under the walk.
    fn walkable(&self) -> bool {
        (0..25).all(|i| {
            let k = 8 + (i / 5) * 7 + i % 5;
            let tile = self.tiles[k];
            let [a, b, c, d] = tile.corners;
            let right = self.tiles[k + 1].corners;
            let back = self.tiles[k + 7].corners;
            let gradients = if tile.split() {
                [(b - a, d - b), (d - c, c - a)]
            } else {
                [(b - a, c - a), (d - c, d - b)]
            };
            gradients.into_iter().all(|(x, z)| x * x + z * z <= 1.0)
                && [right[0] - b, right[2] - d, back[0] - c, back[1] - d]
                    .iter()
                    .all(|h| h.abs() < 0.001)
        })
    }

    pub fn find(world: &World, x: i32, z: i32) -> Option<(Self, V3, Turn)> {
        let mut best = None;
        let mut error = f32::MAX;
        for i in 0..81 * 81 {
            let (x, z) = (x + i % 81 - 40, z + i / 81 - 40);
            let y = world.natural(x, z);
            if world.get_block(x, y, z) != block::GRASS {
                continue;
            }
            let Some(mid) = Slope::of(world, x, z) else {
                continue;
            };
            let [a, b, c, d] = mid.corners;
            let rise = [(b - a + d - c) * 0.5, 0.0, (c - a + d - b) * 0.5];
            let grade = length(rise);
            if !(0.24..0.72).contains(&grade) {
                continue;
            }
            let free = (0..49).all(|k| {
                let (u, v) = (x + k % 7 - 3, z + k / 7 - 3);
                let top = world.natural(u, v);
                top > crate::world::SEA_LEVEL
                    && (1..=3).all(|h| world.get_block(u, top + h, v) == block::AIR)
            });
            if !free {
                continue;
            }
            let mut field = Self {
                x: x - 3,
                z: z - 3,
                tiles: [mid; 49],
            };
            let mut score = (grade - 0.42).abs();
            let at = [x as f32 + 0.5, mid.at(0.5, 0.5), z as f32 + 0.5];
            for (k, tile) in field.tiles.iter_mut().enumerate() {
                let (u, v) = (k as i32 % 7 - 3, k as i32 / 7 - 3);
                let top = world.natural(x + u, z + v);
                *tile = Slope::of(world, x + u, z + v).unwrap_or(Slope {
                    cell: top,
                    corners: [top as f32 + 1.0; 4],
                    shared: [false; 4],
                });
                for (j, h) in tile.corners.iter().enumerate() {
                    let dx = u as f32 + (j % 2) as f32 - 0.5;
                    let dz = v as f32 + (j / 2) as f32 - 0.5;
                    let residual = h - at[1] - dx * rise[0] - dz * rise[2];
                    score += residual * residual / (1.0 + dx * dx + dz * dz);
                }
                if score >= error {
                    break;
                }
            }
            if score < error && field.walkable() {
                let forward = add(cross([0.0, 1.0, 0.0], rise), scale(rise, 0.40));
                best = Some((field, at, Turn::facing(forward)));
                error = score;
            }
        }
        best
    }
}
