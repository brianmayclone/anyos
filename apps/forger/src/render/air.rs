//! What hangs in the air: mist over low ground in the morning, light that
//! falls through water, and heat over flames that bends the view.

use crate::math::{add, dot, scale, sub, V3};
use super::smoothstep;
use crate::weather::Weather;
use crate::world::World;

/// Points around the camera whose height tells where mist gathers.
const SIDE: i32 = 7;
const STEP: i32 = 14;
pub const HEATS: usize = 4;

pub struct Air {
    grounds: [f32; (SIDE * SIDE) as usize],
    next: usize,
    /// Height of the low ground here, follows slowly.
    low: Option<f32>,
    /// How much of the land here is desert, follows slowly.
    sand: f32,
}

/// How thick mist is at an hour of the day, 0 to 1.
pub fn mist(day_progress: f32, w: &Weather) -> f32 {
    let hour = (day_progress * 24.0 + 6.0) % 24.0;
    let morning = smoothstep(4.0, 5.6, hour) * (1.0 - smoothstep(7.4, 9.6, hour));
    // Cold nights over warm water: most of it in autumn.
    let season = 1.0 - ((w.season - 2.4).abs() * 0.3).min(0.45);
    morning * (season + w.wet * 0.4).min(1.0) * (1.0 - w.fall * 0.8)
}

impl Default for Air {
    fn default() -> Self {
        Self { grounds: [0.0; (SIDE * SIDE) as usize], next: 0, low: None, sand: 0.0 }
    }
}

impl Air {
    /// Look at one more point, a few pictures give the whole surroundings.
    pub fn feel(&mut self, world: &World, x: f32, z: f32) {
        use crate::land::{region, Region};
        // Nothing trembles between houses.
        let town = world.lines.cities.iter().any(|c| c.lived(x as i32, z as i32)) || world.lines.ford.as_ref().is_some_and(|f| f.lives(x as i32, z as i32));
        let here = (!town && region(world.seed, x as i32, z as i32) == Region::Desert) as u8 as f32;
        self.sand += (here - self.sand) * if self.low.is_none() { 1.0 } else { 0.03 };
        let rounds = if self.low.is_none() { self.grounds.len() } else { 1 };
        for _ in 0..rounds {
            let i = self.next as i32;
            let place = |at: f32, k: i32| at as i32 + (k - SIDE / 2) * STEP;
            self.grounds[self.next] = world.height(place(x, i % SIDE), place(z, i / SIDE)).max(crate::world::SEA_LEVEL) as f32;
            self.next = (self.next + 1) % self.grounds.len();
        }
        let mut sorted = self.grounds;
        sorted.sort_unstable_by(f32::total_cmp);
        let low = sorted[..16].iter().sum::<f32>() / 16.0;
        let now = self.low.unwrap_or(low);
        self.low = Some(now + (low - now) * 0.01);
    }

    /// 1 in the middle of a desert.
    pub fn sand(&self) -> f32 {
        self.sand
    }

    pub fn low(&self) -> f32 {
        self.low.unwrap_or(crate::world::SEA_LEVEL as f32)
    }
}

/// The nearest flames as the picture sees them: place, size and depth.
pub fn heats(fires: &[V3], eye: V3, lens: &super::post::Lens) -> [[f32; 4]; HEATS] {
    use super::post::{FAR, NEAR};
    let mut out = [[0.0, 0.0, 0.0, 2.0]; HEATS];
    let mut seen: [f32; HEATS] = [28.0; HEATS];
    for &fire in fires {
        let way = sub(add(fire, [0.0, 0.7, 0.0]), eye);
        let z = dot(way, lens.forward);
        if z < 0.8 {
            continue;
        }
        let Some(slot) = seen.iter().position(|d| z < *d) else { continue };
        seen[slot..].rotate_right(1);
        out[slot..].rotate_right(1);
        seen[slot] = z;
        let k = 1.0 / (FAR - NEAR);
        out[slot] = [
            0.5 + dot(way, lens.right) / (z * 2.0 * lens.tan * lens.aspect),
            0.5 - dot(way, lens.up) / (z * 2.0 * lens.tan),
            0.85 / (z * 2.0 * lens.tan),
            FAR * k - FAR * NEAR * k / z,
        ];
    }
    out
}

/// The position for a repeating pattern, exact also far from the middle.
pub fn near_origin(eye: V3) -> V3 {
    let wrap = |v: f32| v - crate::math::floor(v / 1024.0) as f32 * 1024.0;
    [wrap(eye[0]), eye[1], wrap(eye[2])]
}

pub fn square(c: V3, k: f32) -> V3 {
    scale([c[0] * c[0], c[1] * c[1], c[2] * c[2]], k)
}
