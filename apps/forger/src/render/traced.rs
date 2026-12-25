//! Light that follows rays: soft shadows of the sun, shadows of the flames and
//! light that comes back from walls. It takes the place of the shadow map and
//! of the estimated light of the sky in the shader of the land.
//!
//! So far only the versions for other systems can do it. What is here for
//! anyOS says that it cannot, another way may take that place later.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;

use super::lamps::COUNT;
use crate::mesh::{Kind, Ranges, FLOATS_PER_VERTEX};
use libgl_client as gl;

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
}

#[cfg(feature = "native")]
mod card {
    use libgl_client as gl;

    pub use gl::{rays_available as available, rays_colours as colours, rays_mesh as mesh, rays_mesh_from_buffer as mesh_from_buffer, rays_mesh_gone as gone};

    pub fn picture(v: &super::View, width: u32, height: u32) -> Option<([u32; 2], f32)> {
        let [meadow, foliage] = v.tones;
        let super::View { eye, right, up, ahead, tan, aspect, sun, sunlight, sky, bounce, ground, lamps, .. } = *v;
        gl::rays_picture(&gl::RayView { eye, right, up, ahead, tan, aspect, sun, sunlight, sky, bounce, meadow, foliage, ground, lamps }, width, height)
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

/// In the dark the picture gets that much brighter.
const WIDEST: f32 = 3.2;

/// Units of the two textures, beyond those of the land.
const UNITS: [u32; 2] = [8, 9];

/// What changes in the shader of the land, each exactly once.
const CHANGES: [(&str, &str); 4] = [
    ("uniform vec3 uFloodFrom;\n", "uniform vec3 uFloodFrom;\nuniform sampler2D uTraced;\nuniform sampler2D uTracedLamps;\nuniform vec3 uTracing;\n"),
    (
        "    vec3 beam;\n    float far;\n    float warm = 0.0;\n",
        "    vec4 traced = texture2D(uTraced, gl_FragCoord.xy * uTracing.xy);
    float reach = texture2D(uTracedLamps, gl_FragCoord.xy * uTracing.xy).r;
    lit = mix(lit, traced.a, uTracing.z);
    vec3 beam;\n    float far;\n    float warm = 0.0;\n",
    ),
    ("    vec3 spot = vWorld + n * 0.5;\n", "    float free = warm * reach;\n    vec3 spot = vWorld + n * 0.5;\n"),
    (
        "    vec3 light = sky + sun * lit",
        "    warm = mix(warm, free, uTracing.z);
    // The bumps of the surface still turn towards the sky or away from it.
    vec3 bent = mix(uBounce, uSkyLight, bumped.y * 0.5 + 0.5) / max(mix(uBounce, uSkyLight, n.y * 0.5 + 0.5), vec3(0.001));
    sky = mix(sky, traced.rgb * bent + sky * 0.08, uTracing.z);
    vec3 light = sky + sun * lit",
    ),
];

/// The shader of the land with traced light, `None` if it has changed so
/// that this does not fit any more.
pub fn shader(land: &str) -> Option<String> {
    CHANGES.iter().try_fold(String::from(land), |text, (from, to)| {
        (text.matches(from).count() == 1).then(|| text.replace(from, to))
    })
}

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
    colours: bool,
    /// How wide the eyes are open, 1 out in the open.
    eyes: Cell<f32>,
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

    /// Follow the rays and give what they brought to the shader in use.
    /// If the picture has traced light, the answer is how wide the eyes are
    /// open: they get used to dark rooms, but not to the night outside.
    pub fn light(&self, program: u32, view: Option<&View>, width: u32, height: u32) -> Option<f32> {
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
        gl::uniform3f(at("uTracing"), 1.0 / width as f32, 1.0 / height as f32, if found.is_some() { 1.0 } else { 0.0 });
        let (view, bright) = (view?, found?.1);
        let grey = |c: [f32; 3]| c[0] * 0.3 + c[1] * 0.6 + c[2] * 0.1;
        let outside = grey(view.sky) + grey(view.sunlight) * 0.15;
        let goal = gl::sqrt(outside * 0.75 / bright.max(0.001)).clamp(1.0, WIDEST);
        let eyes = self.eyes.get() + (goal - self.eyes.get()) * 0.04;
        self.eyes.set(eyes);
        Some(eyes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::gpu_shaders;

    #[test]
    fn every_change_fits() {
        assert!(super::shader(gpu_shaders::FS_TERRAIN).is_some());
        assert!(super::shader(&gpu_shaders::layered()[1]).is_some());
    }
}
