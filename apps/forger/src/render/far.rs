//! The land beyond the chunks: a coarse surface up to the horizon. It only
//! follows from the seed, so nothing of it has to be loaded or kept.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::gpu_shaders::{FS_FAR, VS_FAR};
use crate::math::{floor, normalize};
use crate::weather::Weather;
use crate::world::World;
use libgl_client as gl;

/// Blocks between two points and the side of a tile.
const STEP: i32 = 8;
const TILE: i32 = 128;
const N: i32 = TILE / STEP;
/// Tiles around the player in every direction.
const AROUND: i32 = 5;
/// The land has vanished in the haze here.
pub const HORIZON: f32 = 620.0;
const FLOATS: usize = 10;
const COUNT: i32 = N * N * 6;

pub struct Far {
    program: u32,
    tiles: BTreeMap<(i32, i32), u32>,
    /// World the tiles belong to.
    of: (u32, u8),
}

/// Light and air of the scene, as for the blocks.
pub struct Scene<'a> {
    pub mvp: &'a [f32; 16],
    pub eye: [f32; 3],
    pub ahead: [f32; 3],
    pub sun: [f32; 3],
    /// Sunlight, light of the sky, light from below, colour of the haze, glow.
    pub light: [[f32; 3]; 5],
    pub fog: [f32; 2],
    pub hole: f32,
    pub clouds: u32,
}

impl Far {
    pub fn new() -> Self {
        Self { program: super::compile_program(VS_FAR, FS_FAR), tiles: BTreeMap::new(), of: (0, 0) }
    }

    /// Whether there is land up to the horizon in all directions.
    pub fn ready(&self) -> bool {
        self.program != 0 && self.tiles.len() >= ((2 * AROUND + 1) * (2 * AROUND + 1)) as usize
    }

    /// One new tile per picture, the nearest first.
    pub fn follow(&mut self, world: &World, x: f32, z: f32) {
        if self.program == 0 {
            return;
        }
        if self.of != (world.seed, world.land) {
            self.of = (world.seed, world.land);
            self.forget(|_| false);
        }
        let (cx, cz) = (floor(x).div_euclid(TILE), floor(z).div_euclid(TILE));
        let far = |&(tx, tz): &(i32, i32)| (tx - cx).abs().max((tz - cz).abs());
        if self.tiles.len() > ((2 * AROUND + 3) * (2 * AROUND + 3)) as usize {
            self.forget(|key| far(key) <= AROUND);
        }
        let next = (-AROUND..=AROUND)
            .flat_map(|dz| (-AROUND..=AROUND).map(move |dx| (cx + dx, cz + dz)))
            .filter(|key| !self.tiles.contains_key(key))
            .min_by_key(far);
        if let Some(key) = next {
            let vertices = tile(world, key.0 * TILE, key.1 * TILE);
            let mut vbo = [0u32; 1];
            gl::gen_buffers(1, &mut vbo);
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo[0]);
            gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &vertices, gl::GL_STATIC_DRAW);
            self.tiles.insert(key, vbo[0]);
        }
    }

    fn forget(&mut self, keep: impl Fn(&(i32, i32)) -> bool) {
        self.tiles.retain(|key, vbo| {
            keep(key) || {
                gl::delete_buffers(&[*vbo]);
                false
            }
        });
    }

    pub fn draw(&self, weather: &Weather, scene: &Scene) {
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, scene.mvp);
        let three = |name, v: [f32; 3]| gl::uniform3f(at(name), v[0], v[1], v[2]);
        three("uEye", scene.eye);
        three("uSunDir", scene.sun);
        for (name, v) in ["uSunLight", "uSkyLight", "uBounce", "uFogColor", "uGlow"].into_iter().zip(scene.light) {
            three(name, v);
        }
        gl::uniform1f(at("uHole"), scene.hole);
        gl::uniform2f(at("uFog"), scene.fog[0], scene.fog[1]);
        for (name, t) in ["uMeadow", "uFoliage"].into_iter().zip(weather.tones()) {
            gl::uniform4f(at(name), t[0], t[1], t[2], t[3]);
        }
        gl::uniform2f(at("uGround"), weather.snow, weather.wet);
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, scene.clouds);
        gl::uniform1i(at("uVariation"), 0);
        let slots = [("aPosition", 3, 0), ("aNormal", 3, 12), ("aTint", 4, 24)].map(|(name, n, from)| (gl::get_attrib_location(self.program, name) as u32, n, from));
        slots.iter().for_each(|s| gl::enable_vertex_attrib_array(s.0));
        for (&(tx, tz), &vbo) in &self.tiles {
            let half = TILE as f32 * 0.5;
            let way = [(tx * TILE) as f32 + half - scene.eye[0], (tz * TILE) as f32 + half - scene.eye[2]];
            // Behind the viewer, or below the blocks altogether.
            let level = crate::math::length([scene.ahead[0], 0.0, scene.ahead[2]]);
            let front = way[0] * scene.ahead[0] + way[1] * scene.ahead[2];
            let far = crate::math::length([way[0], 0.0, way[1]]);
            if level > 0.5 && front < -half * 1.5 || far + half * 1.42 < scene.hole - 12.0 {
                continue;
            }
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
            for &(slot, n, from) in &slots {
                gl::vertex_attrib_pointer(slot, n, gl::GL_FLOAT, false, (FLOATS * 4) as i32, from);
            }
            gl::draw_arrays(gl::GL_TRIANGLES, 0, COUNT);
        }
        slots.iter().for_each(|s| gl::disable_vertex_attrib_array(s.0));
    }
}

fn tile(world: &World, x0: i32, z0: i32) -> Vec<f32> {
    // One point more on every side for the slopes.
    const W: i32 = N + 3;
    let points: Vec<_> = (0..W * W).map(|i| world.outlook(x0 + (i % W - 1) * STEP, z0 + (i / W - 1) * STEP)).collect();
    let at = |i: i32, j: i32| &points[((j + 1) * W + i + 1) as usize];
    let mut out = Vec::with_capacity(COUNT as usize * FLOATS);
    for j in 0..N {
        for i in 0..N {
            for (a, b) in [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)] {
                let (i, j) = (i + a, j + b);
                let p = at(i, j);
                let slope = [at(i - 1, j).height - at(i + 1, j).height, 2.0 * STEP as f32, at(i, j - 1).height - at(i, j + 1).height];
                let n = normalize(slope);
                // A little lower than the blocks, which lie on top.
                out.extend([(x0 + i * STEP) as f32, p.height - 0.6, (z0 + j * STEP) as f32]);
                out.extend(n);
                out.extend(p.tint);
                out.push(p.kind);
            }
        }
    }
    out
}
