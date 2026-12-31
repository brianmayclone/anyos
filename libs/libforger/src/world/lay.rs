//! Something large is put into the land at once, as if it had always stood
//! there: nothing falls, and what players have changed stays.

use super::{chunk_coord, local_coord, World, CHUNK_Y};
use crate::block;

impl World {
    /// The same for something that takes what players have built, too.
    pub fn sweep(&mut self, cells: &[([i32; 3], block::Id)]) {
        for ([x, y, z], _) in cells {
            self.modifications.remove(&(*x, *y, *z));
        }
        self.lay(cells);
    }

    pub fn lay(&mut self, cells: &[([i32; 3], block::Id)]) {
        for &(at, id) in cells {
            let [x, y, z] = at;
            if !(0..CHUNK_Y as i32).contains(&y) || self.modifications.contains_key(&(x, y, z)) {
                continue;
            }
            let crown = block::is_leaves(id) || block::is_leaves(self.get_block(x, y, z));
            let high = self.top(x, z);
            if let Some(chunk) = self.chunks.get_mut(&(chunk_coord(x), chunk_coord(z))) {
                chunk.set(local_coord(x), y as usize, local_coord(z), id);
                chunk.heap(local_coord(x), local_coord(z));
                chunk.dirty = true;
            }
            self.modifications.insert((x, y, z), id);
            self.note((at, id));
            if self.hosting {
                self.journal.push((at, id));
            }
            self.mark_neighbor_chunks_dirty(x, z);
            if crown || self.top(x, z) != high {
                self.shade(x, z);
            }
        }
    }
}
