//! Leaves of the crowns around the eye. The closer a chunk is, the more of
//! its leaves are drawn, so that none ever appears all at once.

use alloc::collections::BTreeMap;

use crate::math::V3;
use crate::mesh::foliage::{leaves, CORNERS};
use crate::mesh::{in_view, FLOATS_PER_VERTEX};
use crate::world::World;
use libgl_client as gl;

/// Blocks within which all leaves are seen, and beyond which there are none.
const ALL: f32 = 4.0;
const NONE: f32 = 38.0;

struct Patch {
    vbo: u32,
    leaves: u32,
    high: f32,
    /// The chunk was built again since.
    stale: bool,
}

#[derive(Default)]
pub struct Foliage {
    patches: BTreeMap<(i32, i32), Patch>,
}

/// How far a chunk is from the eye.
fn far((cx, cz): (i32, i32), eye: V3) -> f32 {
    let off = |c: i32, v: f32| ((c * 16) as f32 - v).max(v - (c * 16 + 16) as f32).max(0.0);
    let (x, z) = (off(cx, eye[0]), off(cz, eye[2]));
    crate::math::sqrt(x * x + z * z)
}

/// The part of its leaves that is drawn.
pub fn share(far: f32) -> f32 {
    let k = ((NONE - far) / (NONE - ALL)).clamp(0.0, 1.0);
    k * k
}

impl Foliage {
    pub fn changed(&mut self, key: (i32, i32)) {
        if let Some(p) = self.patches.get_mut(&key) {
            p.stale = true;
        }
    }

    pub fn clear(&mut self) {
        self.patches.values().filter(|p| p.vbo != 0).for_each(|p| gl::delete_buffers(&[p.vbo]));
        self.patches.clear();
    }

    /// Make the leaves of the closest chunk without them, one for a picture.
    pub fn grow(&mut self, world: &World, eye: V3) {
        self.patches.retain(|key, p| {
            let keep = far(*key, eye) < NONE + 12.0;
            if !keep && p.vbo != 0 {
                gl::delete_buffers(&[p.vbo]);
            }
            keep
        });
        let [x, _, z] = crate::math::cell(eye).map(|v| v >> 4);
        let next = (-3..=3)
            .flat_map(|i| (-3..=3).map(move |k| (x + i, z + k)))
            .filter(|key| far(*key, eye) < NONE && world.chunks.contains_key(key) && self.patches.get(key).is_none_or(|p| p.stale))
            .min_by(|a, b| far(*a, eye).total_cmp(&far(*b, eye)));
        let Some(key) = next else { return };
        let mesh = leaves(world, key.0, key.1);
        let old = self.patches.remove(&key).map_or(0, |p| p.vbo);
        let mut ids = [old];
        if mesh.is_empty() {
            if old != 0 {
                gl::delete_buffers(&ids);
            }
            ids = [0];
        } else {
            if old == 0 {
                gl::gen_buffers(1, &mut ids);
            }
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, ids[0]);
            gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &mesh, gl::GL_STATIC_DRAW);
        }
        let high = mesh.chunks_exact(FLOATS_PER_VERTEX).map(|v| v[1]).fold(0.0, f32::max);
        self.patches.insert(key, Patch { vbo: ids[0], leaves: (mesh.len() / FLOATS_PER_VERTEX / CORNERS) as u32, high, stale: false });
    }

    /// Hand over the buffers in view, with the number of corners to draw.
    pub fn draw(&self, mvp: &[f32; 16], eye: V3, mut each: impl FnMut(u32, i32)) {
        for (key, p) in self.patches.iter().filter(|(_, p)| p.leaves > 0) {
            let low = [(key.0 * 16 - 1) as f32, 0.0, (key.1 * 16 - 1) as f32];
            let count = (p.leaves as f32 * share(far(*key, eye))) as i32;
            if count > 0 && in_view(mvp, low, [low[0] + 18.0, p.high, low[2] + 18.0]) {
                each(p.vbo, count * CORNERS as i32);
            }
        }
    }
}
