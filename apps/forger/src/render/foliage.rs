//! Leaves of the crowns and blades of grass around the eye. The closer a chunk
//! is, the more of them are drawn, so that none ever appears all at once.

use alloc::collections::BTreeMap;

use crate::math::V3;
use crate::mesh::{foliage, in_view, turf, FLOATS_PER_VERTEX};
use crate::world::World;
use libgl_client as gl;

/// Blocks within which all of it is seen.
const ALL: f32 = 4.0;

/// What grows, and how far it is seen.
pub struct Kind {
    grow: fn(&World, i32, i32, usize) -> alloc::vec::Vec<f32>,
    corners: usize,
    /// How many there are at each face or block.
    each: usize,
    /// Blocks beyond which there are none, also for cards that draw the exact
    /// land up to 200 m.
    none: f32,
    wide: f32,
    /// A chunk farther than this has only so many at each place.
    close: f32,
    few: usize,
}

pub const LEAVES: Kind = Kind { grow: foliage::leaves, corners: foliage::CORNERS, each: foliage::EACH, none: 38.0, wide: 92.0, close: 36.0, few: 6 };
pub const TURF: Kind = Kind { grow: turf::blades, corners: turf::CORNERS, each: turf::EACH, none: 15.0, wide: 44.0, close: 16.0, few: 36 };

struct Patch {
    vbo: u32,
    leaves: u32,
    high: f32,
    /// The chunk was built again since.
    stale: bool,
    /// It has all leaves of each face.
    full: bool,
}

pub struct Foliage {
    kind: Kind,
    patches: BTreeMap<(i32, i32), Patch>,
    wide: bool,
}

/// How far a chunk is from the eye.
pub fn far((cx, cz): (i32, i32), eye: V3) -> f32 {
    let off = |c: i32, v: f32| ((c * 16) as f32 - v).max(v - (c * 16 + 16) as f32).max(0.0);
    let (x, z) = (off(cx, eye[0]), off(cz, eye[2]));
    crate::math::sqrt(x * x + z * z)
}

/// The part of its leaves that is drawn.
pub fn share(far: f32, none: f32) -> f32 {
    let k = ((none - far) / (none - ALL)).clamp(0.0, 1.0);
    k * k
}

impl Foliage {
    pub fn new(kind: Kind) -> Self {
        Self { kind, patches: BTreeMap::new(), wide: false }
    }

    pub fn changed(&mut self, key: (i32, i32)) {
        if let Some(p) = self.patches.get_mut(&key) {
            p.stale = true;
        }
    }

    pub fn clear(&mut self) {
        self.patches.values().filter(|p| p.vbo != 0).for_each(|p| gl::delete_buffers(&[p.vbo]));
        self.patches.clear();
    }

    fn none(&self) -> f32 {
        if self.wide { self.kind.wide } else { self.kind.none }
    }

    pub fn grows(&self) -> bool {
        !self.patches.is_empty()
    }

    /// For the shader, see `uTurf`: how far the first and the last one is seen.
    pub fn reach(&self) -> [f32; 2] {
        [self.none(), self.none() - ALL]
    }

    /// Make the leaves of the closest chunk without them, one for a picture.
    pub fn grow(&mut self, world: &World, eye: V3, wide: bool) {
        self.wide = wide;
        let none = self.none();
        self.patches.retain(|key, p| {
            let keep = far(*key, eye) < none + 12.0;
            if !keep && p.vbo != 0 {
                gl::delete_buffers(&[p.vbo]);
            }
            keep
        });
        let [x, _, z] = crate::math::cell(eye).map(|v| v >> 4);
        let reach = none as i32 / 16 + 1;
        let next = (-reach..=reach)
            .flat_map(|i| (-reach..=reach).map(move |k| (x + i, z + k)))
            .filter(|key| {
                let far = far(*key, eye);
                far < none && world.chunks.contains_key(key) && self.patches.get(key).is_none_or(|p| p.stale || !p.full && far < self.kind.close)
            })
            .min_by(|a, b| far(*a, eye).total_cmp(&far(*b, eye)));
        let Some(key) = next else { return };
        let full = !wide || far(key, eye) < self.kind.close + 4.0;
        let mesh = (self.kind.grow)(world, key.0, key.1, if full { self.kind.each } else { self.kind.few });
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
        self.patches.insert(key, Patch { vbo: ids[0], leaves: (mesh.len() / FLOATS_PER_VERTEX / self.kind.corners) as u32, high, stale: false, full });
    }

    /// Hand over the buffers in view, with the number of corners to draw.
    pub fn draw(&self, mvp: &[f32; 16], eye: V3, mut each: impl FnMut(u32, i32)) {
        for (key, p) in self.patches.iter().filter(|(_, p)| p.leaves > 0) {
            let low = [(key.0 * 16 - 1) as f32, 0.0, (key.1 * 16 - 1) as f32];
            let all = p.leaves as f32 * if p.full { 1.0 } else { self.kind.each as f32 / self.kind.few as f32 };
            let count = (all * share(far(*key, eye), self.none())).min(p.leaves as f32) as i32;
            if count > 0 && in_view(mvp, low, [low[0] + 18.0, p.high, low[2] + 18.0]) {
                each(p.vbo, count * self.kind.corners as i32);
            }
        }
    }
}
