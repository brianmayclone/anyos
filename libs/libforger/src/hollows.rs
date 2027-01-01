//! Where rain stays on the ground: the lowest places of the neighbourhood,
//! found from the real heights around a player.

use alloc::collections::BinaryHeap;
use alloc::vec::Vec;
use core::cmp::Reverse;

use crate::block;
use crate::math::floor;
use crate::relief::Slope;
use crate::world::World;

/// Cells along a side, and how many of them a block has.
pub const SIDE: usize = 192;
pub const FINE: usize = 2;
/// Blocks along a side.
pub const WIDE: i32 = (SIDE / FINE) as i32;
/// A puddle gets no deeper than this, in metres.
pub const DEEPEST: f32 = 0.06;
/// Cells around a place among which it has to be the lowest.
const NEAR: usize = 5;
/// Depths of both signs that a picture can tell.
const RANGE: f32 = 0.16;

/// Ground is never quite level. Smooth and the same for everybody.
fn uneven(x: f32, z: f32) -> f32 {
    let wave = |size: f32, seed: i32| {
        let (x, z) = (x / size, z / size);
        let (a, b) = (floor(x), floor(z));
        let soft = |t: f32| t * t * (3.0 - 2.0 * t);
        let (u, v) = (soft(x - a as f32), soft(z - b as f32));
        let at = |i: i32, k: i32| {
            let n = ((a as i32 + i).wrapping_mul(0x2F0B_4C47) ^ (b as i32 + k).wrapping_mul(0x5D58_8B65) ^ seed).wrapping_mul(0x9E37_79B9u32 as i32);
            ((n ^ n >> 15) as u32).wrapping_mul(0x85EB_CA6B) as f32 / u32::MAX as f32
        };
        let (low, high) = (at(0, 0) + (at(1, 0) - at(0, 0)) * u, at(0, 1) + (at(1, 1) - at(0, 1)) * u);
        low + (high - low) * v
    };
    wave(3.7, 11) * 0.075 + wave(1.3, 29) * 0.022
}

/// Being looked at row by row, so that no picture has to wait.
pub struct Hollows {
    /// The first block.
    pub from: [i32; 2],
    rows: usize,
    heights: Vec<f32>,
    /// Blocks that lie below leaves.
    below: Vec<bool>,
}

impl Hollows {
    pub fn around(x: f32, z: f32) -> Self {
        let from = [x, z].map(|v| (floor(v) as i32 >> 3 << 3) - WIDE / 2);
        Self { from, rows: 0, heights: alloc::vec![0.0; SIDE * SIDE], below: alloc::vec![false; (WIDE * WIDE) as usize] }
    }

    /// Look at the next rows of blocks. True when all are known.
    pub fn look(&mut self, world: &World, rows: usize) -> bool {
        let last = (self.rows + rows).min(SIDE / FINE);
        // The old shore stays as it is.
        let old = world.lines.cove().map(|c| c.pos);
        for b in self.rows..last {
            let z = self.from[1] + b as i32;
            for a in 0..SIDE / FINE {
                let x = self.from[0] + a as i32;
                let mut y = world.top(x, z);
                let mut leaves = false;
                while y > 0 {
                    let id = world.get_block(x, y, z);
                    leaves |= block::is_leaves(id);
                    if block::is_solid(id) && !block::is_leaves(id) {
                        break;
                    }
                    y -= 1;
                }
                // A stem stands in the middle of what has fallen from it.
                let shore = old.is_some_and(|c| (x - c[0]).abs() < 48 && (z - c[2]).abs() < 48);
                self.below[b * WIDE as usize + a] = !shore && (leaves || world.get_block(x, y, z) == block::WOOD_LOG);
                let slope = Slope::of(world, x, z).filter(|s| s.cell == y);
                for (i, k) in (0..FINE).flat_map(|k| (0..FINE).map(move |i| (i, k))) {
                    let [u, v] = [i, k].map(|n| (n as f32 + 0.5) / FINE as f32);
                    let h = slope.map_or(y as f32 + 1.0, |s| s.at(u, v));
                    self.heights[(b * FINE + k) * SIDE + a * FINE + i] = h;
                }
            }
        }
        self.rows = last;
        last == SIDE / FINE
    }

    /// For each cell how deep water stands there at most, negative above it.
    pub fn depths(&self) -> Vec<f32> {
        let place = |i: usize| [self.from[0] as f32 + (i % SIDE) as f32 / FINE as f32, self.from[1] as f32 + (i / SIDE) as f32 / FINE as f32];
        let ground: Vec<f32> = self.heights.iter().enumerate().map(|(i, h)| {
            let [x, z] = place(i);
            h + uneven(x, z)
        }).collect();
        let full = brim(&ground);
        let low = lowest(&ground);
        (0..SIDE * SIDE).map(|i| full[i].min(low[i] + DEEPEST) - ground[i]).collect()
    }

    /// How much each block lies among others that have leaves above them.
    fn shade(&self) -> Vec<u8> {
        let wide = WIDE as usize;
        let along = |from: &[u32], step: usize, next: usize| {
            let mut out = alloc::vec![0; from.len()];
            for (line, i) in (0..wide).flat_map(|l| (0..wide).map(move |i| (l, i))) {
                out[line * next + i * step] = (-2..=2).map(|k| from[line * next + (i as i32 + k).clamp(0, WIDE - 1) as usize * step]).sum();
            }
            out
        };
        let below: Vec<u32> = self.below.iter().map(|b| *b as u32).collect();
        along(&along(&below, 1, wide), wide, 1).iter().map(|n| (n * 255 / 25) as u8).collect()
    }

    /// Four bytes for each cell: depth, leaves above, and the height in two
    /// parts. Nobody asks for the depths while it is dry.
    pub fn picture(&self, dry: bool) -> Vec<u8> {
        let depths = if dry { alloc::vec![-RANGE; SIDE * SIDE] } else { self.depths() };
        let shade = self.shade();
        depths.iter().zip(&self.heights).enumerate().flat_map(|(i, (d, h))| {
            let shade = shade[i / SIDE / FINE * WIDE as usize + i % SIDE / FINE];
            let high = (h.clamp(0.0, 255.9) * 256.0) as u32;
            [((d / RANGE + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8, shade, (high >> 8) as u8, high as u8]
        }).collect()
    }
}

/// How high water could rise everywhere before it runs off over the border.
fn brim(ground: &[f32]) -> Vec<f32> {
    // Whole numbers have an order. A sixteenth of a millimetre is enough.
    let step = |h: f32| (h * 16000.0) as i32;
    let mut full = alloc::vec![f32::MAX; SIDE * SIDE];
    let mut next = BinaryHeap::new();
    for i in 0..SIDE * SIDE {
        let (x, z) = (i % SIDE, i / SIDE);
        if x == 0 || z == 0 || x == SIDE - 1 || z == SIDE - 1 {
            full[i] = ground[i];
            next.push(Reverse((step(ground[i]), i as u32)));
        }
    }
    while let Some(Reverse((_, i))) = next.pop() {
        let i = i as usize;
        let (x, z) = (i % SIDE, i / SIDE);
        for (near, there) in [(i.wrapping_sub(1), x > 0), (i + 1, x + 1 < SIDE), (i.wrapping_sub(SIDE), z > 0), (i + SIDE, z + 1 < SIDE)] {
            if there && full[near] == f32::MAX {
                full[near] = ground[near].max(full[i]);
                next.push(Reverse((step(full[near]), near as u32)));
            }
        }
    }
    full
}

/// The lowest place around each cell.
fn lowest(ground: &[f32]) -> Vec<f32> {
    let along = |from: &[f32], step: usize, next: usize| {
        let mut out = alloc::vec![0.0; from.len()];
        for (line, i) in (0..SIDE).flat_map(|l| (0..SIDE).map(move |i| (l, i))) {
            let near = i.saturating_sub(NEAR)..=(i + NEAR).min(SIDE - 1);
            out[line * next + i * step] = near.map(|k| from[line * next + k * step]).fold(f32::MAX, f32::min);
        }
        out
    };
    along(&along(ground, 1, SIDE), SIDE, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn land(height: impl Fn(f32, f32) -> f32) -> Vec<f32> {
        let mut h = Hollows::around(48.0, 48.0);
        for i in 0..SIDE * SIDE {
            h.heights[i] = height((i % SIDE) as f32 / FINE as f32, (i / SIDE) as f32 / FINE as f32);
        }
        h.depths()
    }

    fn part(depths: &[f32]) -> f32 {
        depths.iter().filter(|d| **d > 0.005).count() as f32 / depths.len() as f32
    }

    #[test]
    fn no_water_stays_on_a_slope() {
        assert!(part(&land(|x, _| 70.0 + x * 0.25)) < 0.002);
        assert!(part(&land(|x, z| 70.0 + x * 0.1 + z * 0.1)) < 0.01);
    }

    #[test]
    fn level_ground_has_some_puddles() {
        let some = part(&land(|_, _| 70.0));
        assert!((0.08..0.5).contains(&some), "{some}");
    }

    #[test]
    fn a_hollow_fills_at_its_lowest_place() {
        let depths = land(|x, z| 70.0 + ((x - 40.0).powi(2) + (z - 50.0).powi(2)) * 0.02);
        let deepest = (0..depths.len()).max_by(|a, b| depths[*a].total_cmp(&depths[*b])).unwrap();
        let (x, z) = ((deepest % SIDE) as f32 / 2.0, (deepest / SIDE) as f32 / 2.0);
        assert!((x - 40.0).abs() < 2.5 && (z - 50.0).abs() < 2.5, "{x} {z}");
        assert!(part(&depths) < 0.01 && depths[deepest] <= DEEPEST + 0.001);
    }

    #[test]
    fn the_heights_come_back_from_the_picture() {
        let mut h = Hollows::around(0.0, 0.0);
        h.heights.fill(71.25);
        assert_eq!(h.picture(true)[2..4], [71, 64]);
    }

    #[test]
    fn leaves_shade_the_ground_around_them_softly() {
        let mut h = Hollows::around(0.0, 0.0);
        let wide = WIDE as usize;
        for i in 0..wide * wide {
            h.below[i] = (40..50).contains(&(i % wide)) && (40..50).contains(&(i / wide));
        }
        let shade = h.shade();
        assert_eq!([shade[45 * wide + 45], shade[45 * wide + 60]], [255, 0]);
        assert!((100..160).contains(&shade[45 * wide + 40]));
    }
}
