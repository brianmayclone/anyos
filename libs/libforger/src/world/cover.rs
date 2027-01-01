//! Snow on roofs. It grows with every snowfall and melts slowly. When it gets
//! warm it slides off roofs with a slope, one part after the other.

use alloc::vec::Vec;

use super::{chunk_coord, World};
use crate::block;

/// Steps of its height, and how high it gets.
pub const STEPS: u8 = 12;
const HIGHEST: f32 = 0.42;
/// Snow of the weather that does not stay on a roof yet.
const DUST: f32 = 0.12;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Cover {
    pub level: u8,
    /// It is warm, the snow is wet and slides.
    pub thaw: bool,
}

impl Cover {
    pub fn of(snow: f32, thaw: bool) -> Self {
        Self { level: (((snow - DUST) / (1.0 - DUST)).clamp(0.0, 1.0) * STEPS as f32 + 0.5) as u8, thaw }
    }

    pub fn height(self) -> f32 {
        self.level as f32 / STEPS as f32 * HIGHEST
    }

    /// Whether a part of a sloping roof has lost its snow. Parts are a few
    /// blocks wide and let go at different times.
    pub fn gone(self, x: i32, z: i32) -> bool {
        let part = (x >> 2).wrapping_mul(0x2F0B_4C47) ^ (z >> 2).wrapping_mul(0x5D58_8B65);
        let holds = 2 + ((part as u32).wrapping_mul(0x9E37_79B9) >> 16) as u8 % (STEPS - 3);
        self.thaw && self.level <= holds
    }
}

impl World {
    /// The cell of a roof under the open sky, if the column has one. Low walls
    /// and floors belong to the ground.
    #[inline]
    pub fn roof(&self, x: i32, z: i32) -> Option<i32> {
        let top = self.chunks.get(&(chunk_coord(x), chunk_coord(z)))?.max_y as i32;
        let y = (0..=top).rev().find(|&y| !matches!(self.get_block(x, y, z), id if id == block::AIR || block::is_flower(id)))?;
        let id = self.seen(x, y, z);
        let full = block::is_solid(id) && !block::is_transparent(id);
        // Hills are not roofs, only what somebody built.
        let built = self.natural(x, z) == 0 || self.modifications.contains_key(&(x, y, z));
        // Nothing stays on what glows.
        let soil = matches!(id, block::SLAG | block::LAVA | block::DIRT | block::GRASS | block::SAND | block::GRAVEL | block::CLAY | block::SNOW);
        // Somebody may have dug the old ground away.
        let ground = Some(self.height(x, z)).filter(|&g| self.is_solid(x, g, z) && !self.modifications.contains_key(&(x, g, z))).unwrap_or(0);
        (full && built && !soil && y >= ground + 2).then_some(y)
    }

    /// Where a roof goes down from here: over the edge or to a lower part.
    pub fn eave(&self, x: i32, y: i32, z: i32) -> Option<[i32; 2]> {
        // Seen from the ridge a slope needs a higher neighbour or a lower one.
        let sides = [[1, 0], [-1, 0], [0, 1], [0, -1]];
        let top = |[a, b]: [i32; 2]| self.roof(x + a, z + b);
        let slopes = sides.iter().any(|&[a, b]| top([a, b]).is_some_and(|t| (t - y).abs() == 1));
        if !slopes {
            return None;
        }
        sides.into_iter().find(|&s| top(s).is_some_and(|t| t < y)).or_else(|| sides.into_iter().find(|&s| top(s).is_none() && !self.is_solid(x + s[0], y, z + s[1])))
    }

    /// Height of the snow on the roof of a column.
    #[inline]
    pub fn cap(&self, x: i32, y: i32, z: i32) -> f32 {
        let bare = self.cover.thaw && self.cover.gone(x, z) && self.eave(x, y, z).is_some();
        if bare { 0.0 } else { self.cover.height() }
    }

    /// Take over the snow of the weather. Returns the roofs in `near` columns
    /// around the places whose snow lets go now, and to which side.
    pub fn snow_on(&mut self, next: Cover, places: &[[i32; 2]], near: i32) -> Vec<([i32; 3], [i32; 2])> {
        let before = core::mem::replace(&mut self.cover, next);
        let mut slides = Vec::new();
        if before == next {
            return slides;
        }
        let looks_same = before.level == 0 && next.level == 0;
        if !looks_same {
            // Only chunks with buildings get a new picture.
            let mut built: Vec<(i32, i32)> = self.modifications.keys().map(|c| (chunk_coord(c.0), chunk_coord(c.2))).collect();
            built.dedup();
            built.extend(self.chunks.iter().filter(|(_, c)| c.natural.contains(&0)).map(|(key, _)| *key));
            for key in built {
                if let Some(chunk) = self.chunks.get_mut(&key) {
                    chunk.dirty = true;
                }
            }
        }
        for (i, &[px, pz]) in places.iter().enumerate() {
            for (x, z) in (-near..=near).flat_map(|dx| (-near..=near).map(move |dz| (px + dx, pz + dz))) {
                let falls = !before.gone(x, z) && next.gone(x, z) && before.level > 1;
                let known = places[..i].iter().any(|p| (p[0] - x).abs() <= near && (p[1] - z).abs() <= near);
                if !falls || known {
                    continue;
                }
                if let Some(y) = self.roof(x, z) {
                    slides.extend(self.eave(x, y, z).map(|side| ([x, y, z], side)));
                }
            }
        }
        slides
    }
}
