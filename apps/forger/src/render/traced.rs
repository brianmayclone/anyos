//! Light that follows rays: soft shadows of the sun, shadows of the flames and
//! light that comes back from walls. It takes the place of the shadow map and
//! of the estimated light of the sky in the shader of the land.
//!
//! So far only the versions for other systems can do it. What is here for
//! anyOS says that it cannot, another way may take that place later.

use alloc::vec::Vec;
use core::cell::Cell;

use super::lamps::COUNT;
use crate::mesh::{Kind, Ranges, FLOATS_PER_VERTEX};
use libgl_client as gl;

#[cfg_attr(not(feature = "native"), allow(dead_code))]
/// Everything about a picture. Directions have the length one.
pub struct View {
    pub eye: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub ahead: [f32; 3],
    pub tan: f32,
    pub aspect: f32,
    /// Towards the sun or the moon.
    pub sun: [f32; 3],
    pub sunlight: [f32; 3],
    pub sky: [f32; 3],
    pub bounce: [f32; 3],
    /// Tones of grass and leaves, snow and wetness.
    pub tones: [[f32; 4]; 2],
    pub ground: [f32; 2],
    pub lamps: [[f32; 4]; COUNT],
    pub glows: Glows,
}

/// Wide lights with a colour: place and radius, then what they give and the
/// size of a hoop of eight, 0 for a single one.
pub type Glows = [[[f32; 4]; 2]; 4];

#[cfg(feature = "native")]
mod card {
    use libgl_client as gl;

    pub use gl::{rays_available as available, rays_colours as colours, rays_mesh as mesh, rays_mesh_from_buffer as mesh_from_buffer, rays_mesh_gone as gone};

    pub fn picture(v: &super::View, width: u32, height: u32) -> Option<([u32; 2], f32)> {
        let [meadow, foliage] = v.tones;
        let super::View { eye, right, up, ahead, tan, aspect, sun, sunlight, sky, bounce, ground, lamps, glows, .. } = *v;
        gl::rays_picture(&gl::RayView { eye, right, up, ahead, tan, aspect, sun, sunlight, sky, bounce, meadow, foliage, ground, lamps, glows }, width, height)
    }
}

#[cfg(not(feature = "native"))]
mod card {
    pub fn available() -> bool {
        false
    }
    pub fn colours(_: &[[u8; 4]]) {}
    pub fn mesh(_: u32, _: &[f32], _: bool) {}
    pub fn mesh_from_buffer(_: u32, _: u32, _: u32, _: u32, _: bool) {}
    pub fn gone(_: u32) {}
    pub fn picture(_: &super::View, _: u32, _: u32) -> Option<([u32; 2], f32)> {
        None
    }
}

pub use card::available;

#[path = "traced_shader.rs"]
mod changes;
pub use changes::{shader, water};

/// In the dark the picture gets that much brighter.
const WIDEST: f32 = 3.2;

/// Units of the two textures, beyond those of the land.
const UNITS: [u32; 2] = [8, 9];

/// Mean colour of each tile of the painted table.
fn means(pixels: &[u8]) -> Vec<[u8; 4]> {
    use crate::textures::{ATLAS_COLS, ATLAS_H, ATLAS_W, TEX_SIZE};
    let rows = ATLAS_H / TEX_SIZE;
    (0..ATLAS_COLS * rows).map(|tile| {
        let (left, top) = (tile % ATLAS_COLS * TEX_SIZE, tile / ATLAS_COLS * TEX_SIZE);
        let (mut sum, mut many) = ([0u32; 3], 0);
        for y in (top..top + TEX_SIZE).step_by(2) {
            for x in (left..left + TEX_SIZE).step_by(2) {
                let p = &pixels[(y * ATLAS_W + x) * 4..][..4];
                if p[3] > 127 {
                    many += 1;
                    // Light adds up in squares of the painted colours.
                    (0..3).for_each(|k| sum[k] += p[k] as u32 * p[k] as u32);
                }
            }
        }
        let mean = sum.map(|s| gl::sqrt(s as f32 / many.max(1) as f32) as u8);
        [mean[0], mean[1], mean[2], 255]
    }).collect()
}

/// The meshes of a chunk: number, kind and whether light goes through.
fn parts(id: u32) -> [(u32, Kind, bool); 2] {
    [(id, Kind::Terrain, false), (id | 1 << 31, Kind::Glass, true)]
}

#[derive(Default)]
pub struct Traced {
    /// The player wants it and the card can.
    pub on: bool,
    /// The shader of the land knows it.
    pub ready: bool,
    /// Cores in water and burning rings, the nearest first.
    pub glows: Glows,
    colours: bool,
    /// How wide the eyes are open, 1 out in the open.
    eyes: Cell<f32>,
    /// The last picture has traced light.
    shown: Cell<bool>,
    /// Time of the last picture.
    then: Cell<u32>,
}

/// Blue light of a core in water at full power.
const BLUE: [f32; 3] = [0.3, 1.6, 4.4];
/// The water around it shines too, so the light comes from a wide ball.
const WIDE: f32 = 1.5;
/// What each of the eight windows of a burning ring gives, and where they are:
/// before the walls of the ring, or it would stand in its own light.
const VIOLET: [f32; 3] = [0.8, 0.2, 1.1];
const WINDOWS: [f32; 2] = [3.72, 0.62];
const SMALL: f32 = 0.3;
/// Beyond this distance to the player nothing of it matters.
const REACH: f32 = 48.0;

/// The nearest cores and rings as lights, from their places and strengths.
pub fn glows(cores: impl Iterator<Item = ([f32; 3], f32)>, rings: impl Iterator<Item = ([f32; 3], f32)>, eye: [f32; 3]) -> Glows {
    let far = |at: [f32; 3]| gl::sqrt((0..3).map(|k| (at[k] - eye[k]) * (at[k] - eye[k])).sum());
    let cores = cores.map(|(at, strength)| (at, strength, BLUE, WIDE, 0.0));
    let rings = rings.map(|([x, y, z], strength)| ([x, y + WINDOWS[1], z], strength, VIOLET, SMALL, WINDOWS[0]));
    let mut near: Vec<_> = cores.chain(rings).filter(|l| l.1 > 0.0).map(|l| (far(l.0), l)).filter(|l| l.0 < REACH).collect();
    near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut all = Glows::default();
    for (glow, (far, ([x, y, z], strength, colour, radius, hoop))) in all.iter_mut().zip(near) {
        // Fade in from afar instead of switching on.
        let [r, g, b] = colour.map(|c| c * strength * ((REACH - far) * 0.1).min(1.0));
        *glow = [[x, y, z, radius], [r, g, b, hoop]];
    }
    all
}

impl Traced {
    pub fn new(ready: bool) -> Self {
        Self { ready, eyes: Cell::new(1.0), ..Self::default() }
    }

    pub fn colours(&mut self, painted: &[u8]) {
        if !core::mem::replace(&mut self.colours, true) {
            card::colours(&means(painted));
        }
    }

    /// Everything that moves, new for each picture.
    pub fn movers(&self, id: u32, vertices: &[f32]) {
        if self.on {
            card::mesh(id, vertices, false);
        }
    }

    /// A chunk with its walls and its panes.
    pub fn chunk(&self, id: u32, vertices: &[f32], ranges: &Ranges) {
        if self.on {
            for (id, kind, glass) in parts(id) {
                let (first, count) = ranges.all(kind);
                card::mesh(id, &vertices[first as usize * FLOATS_PER_VERTEX..][..count as usize * FLOATS_PER_VERTEX], glass);
            }
        }
    }

    pub fn chunk_from_buffer(&self, buffer: u32, ranges: &Ranges) {
        for (id, kind, glass) in parts(buffer) {
            let (first, count) = ranges.all(kind);
            card::mesh_from_buffer(buffer, id, first, count, glass);
        }
    }

    pub fn gone(&self, id: u32) {
        parts(id).into_iter().for_each(|(id, ..)| card::gone(id));
    }

    /// Give the water in use the light of the last call of `light`.
    pub fn wet(&self, program: u32, view: Option<&View>, width: u32, height: u32) {
        let at = |name| gl::get_uniform_location(program, name);
        let on = view.is_some() && self.shown.get();
        gl::uniform1i(at("uTraced"), UNITS[0] as i32);
        gl::uniform3f(at("uTracing"), 1.0 / width as f32, 1.0 / height as f32, if on { 1.0 } else { 0.0 });
        let sky = view.map_or([1.0; 3], |v| v.sky.map(|c| c.max(0.01)));
        gl::uniform3f(at("uOutside"), sky[0], sky[1], sky[2]);
    }

    /// Follow the rays and give what they brought to the shader in use.
    /// If the picture has traced light, the answer is how wide the eyes are
    /// open: they get used to dark rooms, but not to the night outside.
    pub fn light(&self, program: u32, view: Option<&View>, width: u32, height: u32, now: u32) -> Option<f32> {
        if !self.ready {
            return None;
        }
        gl::active_texture(gl::GL_TEXTURE0);
        let found = view.filter(|_| self.on).and_then(|v| card::picture(v, width, height));
        let at = |name| gl::get_uniform_location(program, name);
        for ((unit, name), texture) in UNITS.into_iter().zip(["uTraced", "uTracedLamps"]).zip(found.map_or([0; 2], |f| f.0)) {
            gl::active_texture(gl::GL_TEXTURE0 + unit);
            gl::bind_texture(gl::GL_TEXTURE_2D, texture);
            gl::uniform1i(at(name), unit as i32);
        }
        gl::active_texture(gl::GL_TEXTURE0);
        self.shown.set(found.is_some());
        gl::uniform3f(at("uTracing"), 1.0 / width as f32, 1.0 / height as f32, if found.is_some() { 1.0 } else { 0.0 });
        let (view, bright) = (view?, found?.1);
        let grey = |c: [f32; 3]| c[0] * 0.3 + c[1] * 0.6 + c[2] * 0.1;
        let outside = grey(view.sky) + grey(view.sunlight) * 0.15;
        // Flames beside the player.
        let flames: f32 = view.lamps.iter().map(|l| {
            let way = [0, 1, 2].map(|k| l[k] - view.eye[k]);
            l[3] * 0.8 / (0.6 + (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]) * 0.32)
        }).sum();
        let bright = bright + flames;
        let goal = gl::sqrt(outside * 0.75 / bright.max(0.001)).clamp(1.0, WIDEST);
        let passed = now.wrapping_sub(self.then.replace(now)) as f32 * 0.001;
        let eyes = self.eyes.get() + (goal - self.eyes.get()) * (passed * 2.4).min(1.0);
        self.eyes.set(eyes);
        Some(eyes)
    }
}
