//! How far the light of the torches has come through the open cells around
//! the camera. The terrain shader dims its point lights with it, so a flame
//! lights the room it stands in and what lies behind the door, not the other
//! side of the wall.

use alloc::vec::Vec;

use crate::block;
use crate::math::floor;
use crate::world::World;

/// Cells of the volume. The slices lie side by side in one texture.
pub const SIZE: [i32; 3] = [64, 32, 64];
pub const SLICES_A_ROW: i32 = 8;
pub const WIDTH: i32 = SIZE[0] * SLICES_A_ROW;
pub const HEIGHT: i32 = SIZE[2] * SIZE[1] / SLICES_A_ROW;
/// The way of the light in fifths of a block, straight and across.
const STRAIGHT: u8 = 5;
const ACROSS: u8 = 7;
pub const LIMIT: u8 = 75;

const UNKNOWN: u8 = 0;
const OPEN: u8 = 1;
const SOLID: u8 = 2;

pub struct Flood {
    /// First cell of the volume.
    pub from: [i32; 3],
    state: Vec<u8>,
    way: Vec<u8>,
}

fn index(c: [i32; 3]) -> Option<usize> {
    (0..3)
        .all(|k| (0..SIZE[k]).contains(&c[k]))
        .then(|| ((c[1] * SIZE[2] + c[2]) * SIZE[0] + c[0]) as usize)
}

impl Flood {
    /// Where the volume starts when the camera is at `eye`. It moves in steps
    /// of eight blocks.
    pub fn start(eye: [f32; 3]) -> [i32; 3] {
        [0, 1, 2].map(|k| ((floor(eye[k]) + 4) & !7) - SIZE[k] / 2)
    }

    pub fn new(world: &World, from: [i32; 3], flames: &[[f32; 3]]) -> Self {
        let cells = (SIZE[0] * SIZE[1] * SIZE[2]) as usize;
        let mut flood = Self { from, state: alloc::vec![UNKNOWN; cells], way: alloc::vec![LIMIT; cells] };
        let mut queues: Vec<Vec<[i32; 3]>> = alloc::vec![Vec::new(); LIMIT as usize + 1];
        for flame in flames {
            let c = [0, 1, 2].map(|k| floor(flame[k]) - from[k]);
            if let Some(i) = index(c) {
                flood.way[i] = 0;
                queues[0].push(c);
            }
        }
        for way in 0..LIMIT {
            while let Some(c) = queues[way as usize].pop() {
                if index(c).is_none_or(|i| flood.way[i] != way) {
                    continue;
                }
                let step = |d: [i32; 3]| [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                for axis in 0..3 {
                    for sign in [-1, 1] {
                        let mut d = [0; 3];
                        d[axis] = sign;
                        let first = flood.open(world, step(d));
                        if first {
                            flood.reach(step(d), way + STRAIGHT, &mut queues);
                        }
                        // Across only between two open cells, not through an edge.
                        let other = (axis + 1) % 3;
                        for turn in [-1, 1] {
                            let mut e = [0; 3];
                            e[other] = turn;
                            let mut both = d;
                            both[other] = turn;
                            if flood.open(world, step(both)) && first && flood.open(world, step(e)) {
                                flood.reach(step(both), way + ACROSS, &mut queues);
                            }
                        }
                    }
                }
            }
        }
        flood
    }

    fn open(&mut self, world: &World, c: [i32; 3]) -> bool {
        let Some(i) = index(c) else { return false };
        if self.state[i] == UNKNOWN {
            let id = world.get_block(c[0] + self.from[0], c[1] + self.from[1], c[2] + self.from[2]);
            self.state[i] = if block::is_transparent(id) && (block::item(id) != block::DOOR || block::set(id).is_some_and(|s| s.open)) { OPEN } else { SOLID };
        }
        self.state[i] == OPEN
    }

    fn reach(&mut self, c: [i32; 3], way: u8, queues: &mut [Vec<[i32; 3]>]) {
        if let Some(i) = index(c).filter(|&i| way < self.way[i]) {
            self.way[i] = way;
            queues[way as usize].push(c);
        }
    }

    /// Length of the way from the nearest flame in blocks, `None` in the dark.
    #[allow(dead_code)]
    pub fn way(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        let i = index([x - self.from[0], y - self.from[1], z - self.from[2]])?;
        (self.way[i] < LIMIT).then(|| self.way[i] as f32 / STRAIGHT as f32)
    }

    /// Red is the nearness of a flame, alpha whether the cell counts. The
    /// shader divides by alpha, so walls neither darken nor pass on light.
    pub fn pixels(&self) -> Vec<u8> {
        let mut out = alloc::vec![0u8; (WIDTH * HEIGHT * 4) as usize];
        for y in 0..SIZE[1] {
            let (column, row) = (y % SLICES_A_ROW * SIZE[0], y / SLICES_A_ROW * SIZE[2]);
            for z in 0..SIZE[2] {
                for x in 0..SIZE[0] {
                    let i = ((y * SIZE[2] + z) * SIZE[0] + x) as usize;
                    if self.state[i] == SOLID {
                        continue;
                    }
                    let to = (((row + z) * WIDTH + column + x) * 4) as usize;
                    out[to] = ((LIMIT - self.way[i]) as u32 * 255 / LIMIT as u32) as u8;
                    out[to + 3] = 255;
                }
            }
        }
        out
    }
}
