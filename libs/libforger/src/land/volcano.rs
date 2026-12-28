//! Volcanoes: cones of basalt with a lake of lava in the crater, far from
//! railways and villages. At most one in every wide square of the map.

use super::{dice, line, mix, noise2d, river, smooth, unit, wild, Column, Origin, Region};
use crate::block;
use crate::math::{sin_cos, sqrt};
use crate::world::{Chunk, SEA_LEVEL};

/// The first way of making land that has lava.
pub const SINCE: u8 = 5;
/// Side of a square with one volcano at most, and how far from its rim they
/// stay, so that whatever is built nearby belongs to the same square.
pub const WIDE: i32 = 768;
const INSIDE: i32 = 150;
/// Blocks from the middle to the foot.
pub const FOOT: i32 = 96;
/// Blocks from the middle to the edge of the crater, and to its flat bottom.
pub const RIM: i32 = 10;
const BOWL: f32 = 6.0;
/// Blocks from the ground to the edge.
const TALL: i32 = 58;
/// How far the skirts reach below the ground in the middle.
const SKIRT: f32 = 14.0;
/// Blocks from the edge down to the bottom of the crater, to the lava while it
/// sleeps, and to the gap where it runs over.
const DEEP: i32 = 17;
const RESTS: i32 = 9;
const GAP: i32 = 3;
/// How far the gap reaches down the slope, and half its width.
pub const GULLY: i32 = 16;
pub const NARROW: f32 = 2.2;
/// The chamber deep below, and the vent up to the crater.
const CHAMBER: i32 = 13;
const VENT: f32 = 2.6;
/// Lava stands in caves up to this height.
pub const LAKE: i32 = 11;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Volcano {
    /// The ground here before there was a volcano.
    pub pos: [i32; 3],
    /// Direction of the gap in the edge.
    pub way: [f32; 2],
    pub seed: u32,
}

/// The volcano whose square this column is in.
pub fn near(o: Origin, x: i32, z: i32) -> Option<Volcano> {
    if o.land < SINCE {
        return None;
    }
    let (qx, qz) = square(x, z);
    let n = dice(o.seed, qx, qz, 90);
    let room = (WIDE - 2 * INSIDE) as u32;
    (0..90).find_map(|i| {
        let n = mix(n.wrapping_add(i * 7919));
        let (x, z) = (qx * WIDE + INSIDE + (n % room) as i32, qz * WIDE + INSIDE + (n / room % room) as i32);
        fits(o.seed, x, z).map(|y| {
            let (s, c) = sin_cos(unit(mix(n ^ 5)) * core::f32::consts::TAU);
            Volcano { pos: [x, y, z], way: [s, c], seed: mix(n) }
        })
    })
}

pub fn square(x: i32, z: i32) -> (i32, i32) {
    (x.div_euclid(WIDE), z.div_euclid(WIDE))
}

/// Height of dry and rather level ground without a railway.
fn fits(seed: u32, x: i32, z: i32) -> Option<i32> {
    if (-1..=1).any(|i| line::passes(z + i * (FOOT + 8))) {
        return None;
    }
    let y = wild(seed, x, z).height;
    if !(SEA_LEVEL + 5..=100).contains(&y) {
        return None;
    }
    let level = |far: i32| {
        (0..12).all(|i| {
            let (s, c) = sin_cos(i as f32 * 0.5236);
            let (x, z) = (x + (s * far as f32) as i32, z + (c * far as f32) as i32);
            let h = wild(seed, x, z).height;
            h > SEA_LEVEL + 1 && (y - 10..=y + 20).contains(&h) && river::stream(seed, x, z).abs() > 0.07
        })
    };
    (level(FOOT) && level(FOOT * 2 / 3) && level(FOOT / 3)).then_some(y)
}

impl Volcano {
    pub fn far(&self, x: i32, z: i32) -> f32 {
        let (dx, dz) = ((x - self.pos[0]) as f32, (z - self.pos[2]) as f32);
        sqrt(dx * dx + dz * dz)
    }

    /// Height of the edge of the crater.
    pub fn edge(&self) -> i32 {
        self.pos[1] + TALL
    }

    /// The highest lava while it sleeps, and when it runs over.
    pub fn rests(&self) -> i32 {
        self.edge() - RESTS
    }

    pub fn brim(&self) -> i32 {
        self.edge() - GAP + 1
    }

    /// Whether a cell can hold lava of the lake in the crater.
    pub fn holds(&self, [x, y, z]: [i32; 3]) -> bool {
        (self.edge() - DEEP..=self.brim()).contains(&y) && self.far(x, z) < RIM as f32 - 0.5
    }

    /// Blocks along the gap from the middle, if the column lies in it. Lava has
    /// free way there for `long` blocks.
    pub fn gully(&self, x: i32, z: i32, long: i32) -> Option<f32> {
        let (dx, dz) = ((x - self.pos[0]) as f32, (z - self.pos[2]) as f32);
        let along = dx * self.way[0] + dz * self.way[1];
        let across = dx * self.way[1] - dz * self.way[0];
        (across.abs() <= NARROW && along > BOWL && along <= long as f32).then_some(along)
    }

    /// Lift a column of the land.
    pub(super) fn shape(&self, x: i32, z: i32, c: &mut Column) {
        let far = self.far(x, z);
        if far >= FOOT as f32 {
            return;
        }
        let rim = RIM as f32;
        let steep = 1.0 - ((far - rim) / (FOOT as f32 - rim)).clamp(0.0, 1.0);
        // Steeper towards the top.
        let rise = steep * (0.45 + 0.55 * steep);
        let moved = (self.seed & 255) as f32;
        let rough = noise2d(x as f32 * 0.045 + moved, z as f32 * 0.045) * 5.0 * smooth(rim + 3.0, 40.0, far) * smooth(0.0, 0.3, steep);
        let mut height = self.pos[1] as f32 - SKIRT + (TALL as f32 + SKIRT) * rise + rough;
        if far < rim {
            height -= DEEP as f32 * (1.0 - smooth(BOWL, rim, far));
        }
        if let Some(along) = self.gully(x, z, GULLY) {
            height = height.min((self.edge() - GAP) as f32 - (along - rim - 1.0).max(0.0));
        }
        // Ash on the meadows around it.
        c.fire = smooth(0.0, 0.42, steep);
        let own = (height + 0.5) as i32;
        if own > c.height || far < GULLY as f32 {
            c.height = own;
            c.fire = c.fire.max(0.35);
            c.rock = 0.0;
            if c.region == Region::North || c.region == Region::Mountains {
                c.region = Region::Meadow;
            }
        }
        c.trees *= (1.0 - c.fire * 1.6).max(0.0);
    }

    /// The highest cell without caves here: crater, vent and chamber are tight.
    pub(super) fn tight(&self, x: i32, z: i32) -> bool {
        self.far(x, z) < RIM as f32 + 8.0
    }

    /// Put the lava into a column whose ground is there.
    pub(super) fn melt(&self, x: i32, z: i32, height: i32, shallow: bool, chunk: &mut Chunk, (lx, lz): (usize, usize)) {
        let far = self.far(x, z);
        if far >= RIM as f32 + 8.0 {
            return;
        }
        if far < RIM as f32 {
            (height + 1..=self.rests()).for_each(|y| chunk.set(lx, y as usize, lz, block::LAVA));
        }
        if shallow {
            return;
        }
        for y in 2..=height {
            let up = (y - CHAMBER) as f32 * 1.6;
            let hall = sqrt(far * far + up * up) - RIM as f32;
            let vent = if y > CHAMBER { far - VENT } else { 9.0 };
            let id = match hall.min(vent) {
                d if d < 0.0 => block::LAVA,
                // A crust, here and there of black glass.
                d if d < 2.5 => if dice(self.seed ^ y as u32, x, z, 91) % 9 == 0 { block::OBSIDIAN } else { block::BASALT },
                _ => continue,
            };
            chunk.set(lx, y as usize, lz, id);
        }
    }
}

/// What lies on a slope of ash and basalt, and below it. `None` where the usual
/// ground shows.
pub(super) fn slope(fire: f32, speck: f32, patch: f32) -> Option<(block::Id, block::Id, i32)> {
    if fire <= 0.0 || fire + patch * 0.25 < 0.12 + speck * 0.16 {
        return None;
    }
    Some((if patch > 0.45 || fire < 0.5 && speck > 0.55 { block::GRAVEL } else { block::BASALT }, block::BASALT, 7))
}
