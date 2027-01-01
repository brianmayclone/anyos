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

pub const LEAVES: Kind = Kind { grow: foliage::leaves, corners: foliage::CORNERS, each: foliage::EACH, none: 38.0, wide: 92.0, close: 36.0, few: 2 };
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

/// The clock of the wind. Whole numbers of waves per minute, so nothing jumps
/// when it wraps.
pub(super) fn turn(now: u32) -> f32 {
    (now % 62832) as f32 * (2.0 * gl::PI / 62832.0)
}

pub(super) fn wind(location: i32, turn: f32, fall: f32) {
    let gust = 0.75 + 0.45 * gl::sin(turn * 3.0) * gl::sin(turn * 7.0);
    gl::uniform3f(location, turn * 14.0, turn * 31.0, gust * (1.0 + 0.9 * fall));
}

/// Where the grass lies down, see `tread.rs`.
const TREADS: [&str; super::tread::COUNT] = ["uTread0", "uTread1", "uTread2", "uTread3", "uTread4", "uTread5", "uTread6", "uTread7"];

pub(super) fn treads(program: u32, places: &[[f32; 4]; super::tread::COUNT]) {
    for (name, p) in TREADS.iter().zip(places) {
        gl::uniform4f(gl::get_uniform_location(program, name), p[0], p[1], p[2], p[3]);
    }
}

/// Snow and water on the land, the wind that moves the boughs, and how far the
/// thaw has come. The snow that melts makes the land wet.
pub(super) fn ground(ground: i32, gale: i32, w: &crate::weather::Weather) {
    let thaw = (1.0 - w.cold()) * (1.0 - w.fall * w.flakes);
    gl::uniform2f(ground, w.snow, w.damp().max(0.3 * thaw * (w.snow * 5.0).min(1.0)));
    // A storm tears at the boughs, a breeze only rocks them.
    let [x, z] = w.wind().map(|v| v * (0.8 + 0.8 * w.fall));
    gl::uniform3f(gale, x, z, thaw);
}

/// Only the rasterizer sees these two-sided cards. The folded shoots
/// in the opaque mesh supply cover for shadows, reflections and rays.
pub(super) struct Branches {
    program: u32,
    texture: u32,
    attributes: [u32; 5],
}

impl Branches {
    pub fn new(image: &[u8], mighty: bool) -> Option<Self> {
        use super::{gpu_shaders, program};
        let fs = if mighty {
            // Their smaller pictures keep the gaps, see `sprays::smaller`.
            let sprays = super::natural::crowns(&super::splendour::sheer(gpu_shaders::FS_SPRAYS)).replace(
                "float cut = mix(0.52, 0.21, smoothstep(5.0, 68.0, vSurface.z));",
                "float cut = vTexCoord.y > 0.5 ? 0.5 : mix(0.52, 0.21, smoothstep(5.0, 68.0, vSurface.z));",
            );
            super::splendour::below_clouds(&sprays)
        } else {
            gpu_shaders::FS_SPRAYS.into()
        };
        let program = program::compile_program(gpu_shaders::VS_TERRAIN, &fs);
        if !gl::get_program_link_status(program) {
            return None;
        }
        let attributes =
            ["aPosition", "aTexCoord", "aLight", "aNormal", "aTranslucency"].map(|name| gl::get_attrib_location(program, name) as u32);
        let (side, high) = (crate::textures::sprays::SIDE, crate::textures::sprays::HIGH);
        // The ordinary cards only use the original two rows.
        let texture = if mighty {
            program::levels(side, high, image, &crate::textures::sprays::smaller(image, 5))
        } else {
            program::tiles(side, side, &image[..side * side * 4], 5)
        };
        Some(Self { program, attributes, texture })
    }

    pub fn draw(
        &self,
        scene: &super::Renderer,
        mvp: &[f32; 16],
        shadow: &[f32; 16],
        shadows: bool,
        eye: V3,
        (dir, air, [sun, sky, bounce, fog, glow]): super::frame::RichLight,
        now: u32,
    ) {
        use crate::mesh::Kind;
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, mvp);
        gl::uniform_matrix4fv(at("uLightMVP"), false, shadow);
        gl::uniform1i(at("uShadowMap"), gl::shadow_get_unit() as i32);
        gl::uniform1f(at("uShadowStrength"), if shadows { scene.shadow_strength } else { 0. });
        gl::active_texture(gl::GL_TEXTURE0 + 3);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.texture);
        gl::uniform1i(at("uSprays"), 3);
        gl::active_texture(gl::GL_TEXTURE0);
        for (name, [a, b, c]) in ["uEye", "uSunDir", "uSunLight", "uSkyLight", "uBounce", "uFogColor", "uGlow"]
            .into_iter()
            .zip([eye, dir, sun, sky, bounce, fog, glow])
        {
            gl::uniform3f(at(name), a, b, c);
        }
        gl::uniform2f(at("uFog"), air[0], air[1]);
        ground(at("uGround"), at("uGale"), &scene.weather);
        let tones = scene.weather.tones();
        let [r, g, b, a] = tones[0];
        gl::uniform4f(at("uMeadow"), r, g, b, a);
        let [r, g, b, a] = tones[1];
        gl::uniform4f(at("uFoliage"), r, g, b, a);
        wind(at("uWind"), turn(now), scene.weather.fall);
        scene.lamps.set_for(self.program, 2);
        scene.drift(self.program);
        let sheer = scene.splendour.is_some_and(|own| own.has(super::splendour::SHEER));
        gl::uniform1f(gl::get_uniform_location(self.program, "uSheer"), sheer as u8 as f32);
        gl::uniform1f(gl::get_uniform_location(self.program, "uCrown"), scene.natural(super::splendour::DEEP, eye));
        gl::disable(gl::GL_CULL_FACE);
        for a in self.attributes {
            gl::enable_vertex_attrib_array(a);
        }
        let draw = |vbo, first, count| {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
            for (a, (size, offset)) in self.attributes.into_iter().zip([(3, 0), (2, 12), (1, 20), (3, 24), (1, 36)]) {
                gl::vertex_attrib_pointer(a, size, gl::GL_FLOAT, false, super::chunks::STRIDE, offset);
            }
            gl::draw_arrays(gl::GL_TRIANGLES, first as i32, count as i32);
        };
        let thinning = at("uThinning");
        let morph = at("uMorph");
        gl::uniform3f(morph, 0., 0., 0.);
        for (&(x, z), chunk) in &scene.chunk_vbos {
            let dx = (x * 16 + 8) as f32 - eye[0];
            let dz = (z * 16 + 8) as f32 - eye[2];
            let d = dx * dx + dz * dz;
            if d <= scene.fog_distance * scene.fog_distance {
                // Only split the batch inside the transition band. By 30
                // blocks none of the extra tips remain to pop out of view.
                let full = scene.leaves && d <= 18. * 18.;
                let (first, count) = chunk.ranges.draw(mvp, Kind::Sprays, full, scene.rise);
                if count > 0 {
                    draw(chunk.vbo, first, count);
                }
                if scene.leaves && !full && d < 30. * 30. {
                    let (first, count) = chunk.ranges.draw(mvp, Kind::Tips, false, scene.rise);
                    if count > 0 {
                        gl::uniform1f(thinning, (crate::math::sqrt(d) - 18.) / 12.);
                        draw(chunk.vbo, first, count);
                        gl::uniform1f(thinning, 0.);
                    }
                }
            }
        }
        for a in self.attributes {
            gl::disable_vertex_attrib_array(a);
        }
        gl::enable(gl::GL_CULL_FACE);
        gl::use_program(scene.block_program);
        for a in [scene.a_position, scene.a_texcoord, scene.a_light, scene.a_normal, scene.a_translucency] {
            gl::enable_vertex_attrib_array(a as u32);
        }
    }
}
