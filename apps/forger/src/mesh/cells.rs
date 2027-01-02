//! The cells of a chunk and those around it, laid out flat. Most of a chunk is
//! air or solid rock, and this tells quickly where no face can be seen.

use alloc::vec::Vec;

use super::{CHUNK_X, CHUNK_Z, FACE_DIRS};
use crate::block;
use crate::world::World;

const WIDE: usize = CHUNK_X + 2;

pub struct Cells {
    from: [i32; 2],
    ids: Vec<block::Id>,
    pub windows: bool,
    /// What `may_show` asks about each of them.
    traits: Vec<u8>,
}

/// Drawn whatever lies beside it, and lets one see what lies beside it.
const SHAPED: u8 = 1;
const CLEAR: u8 = 2;
/// Lies on ground that may sink beside it.
const LEAFY: u8 = 4;
/// Another module draws it.
const HIDDEN: u8 = 8;

fn traits(id: block::Id) -> u8 {
    let shaped = block::is_shaped(id) || id == block::WOOD_LOG;
    shaped as u8 * SHAPED | block::is_transparent(id) as u8 * CLEAR | block::is_leaves(id) as u8 * LEAFY
}

impl Cells {
    /// All cells below `high`, with a margin of one.
    pub fn new(world: &World, cx: i32, cz: i32, high: usize) -> Self {
        let from = [cx * CHUNK_X as i32 - 1, cz * CHUNK_Z as i32 - 1];
        let mut ids = alloc::vec![block::AIR; WIDE * WIDE * (high + 2)];
        for (i, column) in (0..WIDE * WIDE).map(|i| (i, [from[0] + (i % WIDE) as i32, from[1] + (i / WIDE) as i32])) {
            let chunk = world.chunks.get(&(column[0] >> 4, column[1] >> 4));
            let Some(chunk) = chunk else { continue };
            let (x, z) = ((column[0] & 15) as usize, (column[1] & 15) as usize);
            // The lowest layer is what lies below the world, nothing.
            for y in 0..=high.min(chunk.max_y) {
                ids[(y + 1) * WIDE * WIDE + i] = chunk.get(x, y, z);
            }
        }
        for (&[x, y, z], &id) in &world.moored {
            let (x, z) = (x - from[0], z - from[1]);
            if (0..WIDE as i32).contains(&x) && (0..WIDE as i32).contains(&z) && (0..=high as i32).contains(&y) {
                ids[((y as usize + 1) * WIDE + z as usize) * WIDE + x as usize] = id;
            }
        }
        // Neighbours are mostly of one kind, so one answer lasts for many.
        let mut windows = false;
        let mut last = (block::AIR, traits(block::AIR));
        let traits = ids
            .iter()
            .map(|&id| {
                if id != last.0 {
                    windows |= block::is_glass(id);
                    last = (id, traits(id));
                }
                last.1
            })
            .collect();
        Self { from, ids, traits, windows }
    }

    fn at(&self, x: i32, y: i32, z: i32) -> usize {
        ((y + 1) as usize * WIDE + (z - self.from[1]) as usize) * WIDE + (x - self.from[0]) as usize
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> block::Id {
        self.ids[self.at(x, y, z)]
    }

    /// Leave a cell to another module. Its neighbours stay as they are.
    pub fn hide(&mut self, x: i32, y: i32, z: i32) {
        let own = self.at(x, y, z);
        self.traits[own] |= HIDDEN;
    }

    /// False if a face is surely hidden, by the rules of `visible_face_cell`.
    pub fn may_show(&self, x: i32, y: i32, z: i32, face: usize) -> bool {
        let own = self.at(x, y, z);
        let id = self.ids[own];
        if id == block::AIR || self.traits[own] & HIDDEN != 0 {
            return false;
        }
        let (dx, dy, dz) = FACE_DIRS[face];
        let beside = self.at(x + dx, y + dy, z + dz);
        self.traits[own] & SHAPED != 0 || self.ids[beside] != id && (self.traits[beside] & CLEAR != 0 || self.traits[own] & LEAFY != 0)
    }
}
