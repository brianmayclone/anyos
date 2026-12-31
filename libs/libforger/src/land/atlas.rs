//! Colours for a map of a wide piece of land. A place on it stands for more
//! than one hill, so only what is left after smoothing is drawn: water,
//! plains, forests, snow and how high the mountains are.

use alloc::vec::Vec;

use super::cove::Cove;
use super::{wild, Lines, Region};
use crate::world::SEA_LEVEL;

/// Places around one that are taken together, twice.
const SOFT: i32 = 1;
const LOOKS: [(i32, i32); 4] = [(-16, -12), (12, -16), (16, 12), (-12, 16)];

/// Height, and how much of a place is water, snow, sand and wood.
type Place = [f32; 5];

pub struct Atlas {
    seed: u32,
    lake: Option<Cove>,
    /// Its north-western corner, blocks between two places, places on a side.
    corner: [i32; 2],
    scale: i32,
    side: i32,
    places: Vec<Place>,
}

fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

impl Atlas {
    pub fn new(lines: &Lines, middle: [i32; 2], scale: i32, side: i32) -> Self {
        Self { seed: lines.of.seed, lake: lines.cove(), corner: middle.map(|m| m - side / 2 * scale), scale, side, places: Vec::new() }
    }

    /// Look at the next row. False once all are known.
    pub fn row(&mut self) -> bool {
        let row = self.places.len() as i32 / self.side;
        if row >= self.side {
            return false;
        }
        let k = self.scale as f32 / 64.0;
        for col in 0..self.side {
            let (x, z) = (self.corner[0] + col * self.scale, self.corner[1] + row * self.scale);
            let mut sum = [0.0; 5];
            for (dx, dz) in LOOKS {
                let c = wild(self.seed, x + (dx as f32 * k) as i32, z + (dz as f32 * k) as i32);
                let is = |yes: bool| yes as u8 as f32;
                let look = [c.height as f32, is(c.height < SEA_LEVEL), is(c.region == Region::North), is(c.region == Region::Desert), c.trees / 60.0];
                (0..5).for_each(|i| sum[i] += look[i] / LOOKS.len() as f32);
            }
            self.places.push(sum);
        }
        true
    }

    fn smooth(&mut self) {
        let side = self.side;
        for along in [1, side] {
            let old = self.places.clone();
            for (n, place) in self.places.iter_mut().enumerate() {
                let n = n as i32;
                let at = if along == 1 { n % side } else { n / side };
                let near = (-SOFT..=SOFT).filter(|d| (0..side).contains(&(at + d)));
                let count = near.clone().count() as f32;
                *place = near.fold([0.0; 5], |sum, d| {
                    let o = old[(n + d * along) as usize];
                    [0, 1, 2, 3, 4].map(|i| sum[i] + o[i] / count)
                });
            }
        }
    }

    /// How much of a place is the still lake. It is part of no wild land.
    fn lake(&self, x: i32, y: i32) -> f32 {
        const PARTS: i32 = 6;
        let Some(lake) = &self.lake else { return 0.0 };
        let at = |v: i32, part: i32, k: usize| self.corner[k] + v * self.scale + (2 * part + 1 - PARTS) * self.scale / (2 * PARTS);
        let parts = (0..PARTS * PARTS).filter(|i| lake.wet(at(x, i % PARTS, 0), at(y, i / PARTS, 1)));
        parts.count() as f32 / (PARTS * PARTS) as f32
    }

    /// The colours of all places, row by row.
    pub fn colors(mut self) -> Vec<u32> {
        self.smooth();
        self.smooth();
        let side = self.side;
        let at = |x: i32, y: i32| self.places[(y.clamp(0, side - 1) * side + x.clamp(0, side - 1)) as usize];
        let color = |x: i32, y: i32| {
            let [height, wet, snow, sand, wood] = at(x, y);
            let up = height - SEA_LEVEL as f32;
            // Brown begins where rails need a tunnel.
            let mut c = [205.0, 199.0, 145.0];
            c = blend(c, [138.0, 152.0, 96.0], wood * 0.8);
            c = blend(c, [226.0, 194.0, 128.0], sand * 0.9);
            c = blend(c, [240.0, 238.0, 230.0], snow * 0.85);
            c = blend(c, [158.0, 124.0, 86.0], (up - 18.0) / 9.0 * 0.9);
            c = blend(c, [104.0, 94.0, 88.0], (up - 28.0) / 18.0 * 0.9);
            // Light from the north west.
            let slope = (height - at(x - 1, y)[0]) + (height - at(x, y - 1)[0]);
            c = blend(c, if slope > 0.0 { [255.0, 246.0, 220.0] } else { [58.0, 42.0, 28.0] }, slope.abs().min(8.0) * 0.026);
            c = blend(c, [84.0, 134.0, 156.0], (wet.max(self.lake(x, y)) - 0.12) * 3.2);
            c.iter().fold(0xFF, |out, v| out << 8 | *v as u32)
        };
        (0..side * side).map(|n| color(n % side, n / side)).collect()
    }
}
