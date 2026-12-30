//! Sunflowers turn with the sun all day. So they are not part of the land they
//! stand on: each chunk has a buffer with nothing else in it, which is made
//! again every now and then, one after the other.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::foliage::far;
use super::ChunkBuffer;
use crate::math::V3;
use crate::mesh::sunflower::{self, Plant};
use crate::mesh::{Kind, Ranges};
use crate::world::World;
use libgl_client as gl;

type Key = (i32, i32);

/// Blocks up to which a chunk has every petal, and has petals at all.
const NEAR: f32 = 9.0;
const PETALS: f32 = 52.0;
/// Milliseconds between two chunks that only turn.
const PAUSE: u32 = 90;

struct Stand {
    plants: Vec<Plant>,
    step: u8,
    level: u8,
    blooming: bool,
    /// The chunk was built again since.
    stale: bool,
}

#[derive(Default)]
pub struct Field {
    stands: BTreeMap<Key, Stand>,
    pub buffers: BTreeMap<Key, ChunkBuffer>,
    last: u32,
}

impl Field {
    pub fn changed(&mut self, key: Key) {
        if let Some(stand) = self.stands.get_mut(&key) {
            stand.stale = true;
        }
    }

    pub fn clear(&mut self, traced: &super::traced::Traced) {
        let all: Vec<_> = self.stands.keys().copied().collect();
        all.into_iter().for_each(|key| self.remove(key, traced));
    }

    fn remove(&mut self, key: Key, traced: &super::traced::Traced) {
        self.stands.remove(&key);
        if let Some(old) = self.buffers.remove(&key) {
            traced.gone(old.vbo);
            gl::delete_buffers(&[old.vbo]);
        }
    }

    /// Bring one chunk of those that are drawn up to date.
    pub fn turn(&mut self, world: &World, drawn: &BTreeMap<Key, ChunkBuffer>, traced: &super::traced::Traced, eye: V3, hour: f32, now: u32) {
        if let Some(key) = self.stands.keys().find(|key| !drawn.contains_key(key)).copied() {
            return self.remove(key, traced);
        }
        let step = sunflower::step(hour);
        let level = |key: &Key, old: Option<u8>| {
            let far = far(*key, eye);
            // Whoever stands at the border does not make it change all the time.
            let more = |level: u8| if old.is_some_and(|old| old <= level) { 4.0 } else { 0.0 };
            if far < NEAR + more(0) { 0 } else if far < PETALS + more(1) { 1 } else { 2 }
        };
        // What is missing or wrong comes before what looks a little aside.
        let turns = now.wrapping_sub(self.last) >= PAUSE;
        let next = drawn.keys().filter(|key| world.chunks.get(key).is_some_and(|c| c.sunflowers)).filter_map(|key| {
            let wants = level(key, self.stands.get(key).map(|s| s.level));
            let first = match self.stands.get(key) {
                None => 0,
                Some(s) if s.stale || s.blooming != world.blooming => 0,
                Some(s) if s.level != wants => 1,
                // Nobody sees the small ones turn a little.
                Some(s) if turns && s.step.abs_diff(step) >= [1, 1, 5][s.level as usize] => 2,
                _ => return None,
            };
            Some((first, far(*key, eye), *key, wants))
        });
        let Some((first, _, key, level)) = next.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))) else { return };
        self.last = now;
        let plants = match self.stands.remove(&key) {
            Some(old) if first > 0 => old.plants,
            _ => sunflower::find(world, key.0, key.1),
        };
        let mut mesh = sunflower::draw(&plants, step, level);
        self.stands.insert(key, Stand { plants, step, level, blooming: world.blooming, stale: false });
        if mesh.is_empty() {
            if let Some(old) = self.buffers.remove(&key) {
                traced.gone(old.vbo);
                gl::delete_buffers(&[old.vbo]);
            }
            return;
        }
        let mut ids = [self.buffers.get(&key).map_or(0, |b| b.vbo)];
        if ids[0] == 0 {
            gl::gen_buffers(1, &mut ids);
        }
        let (mut ranges, mut vertices) = (Ranges::default(), Vec::new());
        ranges.append(&mut vertices, &mut mesh, Kind::Terrain);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, ids[0]);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &vertices, gl::GL_STATIC_DRAW);
        traced.chunk(ids[0], &vertices, &ranges);
        self.buffers.insert(key, ChunkBuffer { vbo: ids[0], ranges, torches: Vec::new(), bytes: vertices.len() * 4 });
    }
}
