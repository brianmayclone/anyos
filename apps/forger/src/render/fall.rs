//! Rain and snow around the camera. The drops never change in memory, the
//! vertex shader lets them fall and repeats their box in all directions.

use alloc::vec::Vec;
use libgl_client as gl;

use super::shaders::{FS_FALL, VS_FALL};
use super::compile_program;
use crate::math::{floor, Random, V3};
use crate::weather::Weather;
use crate::world::World;

/// Side of the map of roofs in cells, a power of two.
const MAP: i32 = 64;
const BOX: V3 = [26.0, 20.0, 26.0];

pub struct Fall {
    program: u32,
    vbo: u32,
    drops: i32,
    roofs: u32,
    seen: Option<(i32, i32, u32)>,
}

/// How the camera stands and what the drops are lit by.
pub struct Scene<'a> {
    pub mvp: &'a [f32; 16],
    pub eye: V3,
    pub right: V3,
    pub color: V3,
    pub now: u32,
}

impl Fall {
    pub fn new(rich: bool) -> Self {
        let drops = if rich { 2600 } else { 500 };
        let mut random = Random(7);
        let mut points: Vec<f32> = Vec::with_capacity(drops * 30);
        for _ in 0..drops {
            let at = [random.unit(), random.unit(), random.unit()];
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                points.extend([at[0], at[1], at[2], x, y]);
            }
        }
        let mut ids = [0u32; 1];
        gl::gen_buffers(1, &mut ids);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, ids[0]);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &points, gl::GL_STATIC_DRAW);
        let roofs = super::texture(MAP as u32, MAP as u32, &alloc::vec![0; (MAP * MAP * 4) as usize], gl::GL_NEAREST);
        Self { program: compile_program(VS_FALL, FS_FALL), vbo: ids[0], drops: drops as i32, roofs, seen: None }
    }

    /// Note how high the land and the roofs around the camera are.
    pub fn look(&mut self, world: &World, x: f32, z: f32, now: u32) {
        let (cx, cz) = (floor(x), floor(z));
        if self.seen.is_some_and(|(ox, oz, at)| (ox, oz) == (cx >> 2, cz >> 2) && now.wrapping_sub(at) < 500) {
            return;
        }
        self.seen = Some((cx >> 2, cz >> 2, now));
        let mut map = alloc::vec![0u8; (MAP * MAP * 4) as usize];
        for dz in -18..=18 {
            for dx in -18..=18 {
                let (x, z) = (cx + dx, cz + dz);
                let i = (z.rem_euclid(MAP) * MAP + x.rem_euclid(MAP)) as usize * 4;
                map[i] = (world.top(x, z) + 1).clamp(0, 255) as u8;
            }
        }
        gl::bind_texture(gl::GL_TEXTURE_2D, self.roofs);
        gl::tex_image_2d(gl::GL_TEXTURE_2D, 0, gl::GL_RGBA as i32, MAP, MAP, 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, &map);
    }

    pub fn draw(&self, weather: &Weather, scene: &Scene) {
        let rain = weather.fall * (1.0 - weather.flakes);
        let snow = weather.fall * weather.flakes;
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, scene.mvp);
        gl::uniform3f(at("uEye"), scene.eye[0], scene.eye[1], scene.eye[2]);
        gl::uniform3f(at("uCamRight"), scene.right[0], scene.right[1], scene.right[2]);
        gl::uniform3f(at("uBox"), BOX[0], BOX[1], BOX[2]);
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.roofs);
        gl::uniform1i(at("uRoof"), 0);
        let (point, corner) = (gl::get_attrib_location(self.program, "aPosition") as u32, gl::get_attrib_location(self.program, "aTexCoord") as u32);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, self.vbo);
        gl::enable_vertex_attrib_array(point);
        gl::enable_vertex_attrib_array(corner);
        gl::vertex_attrib_pointer(point, 3, gl::GL_FLOAT, false, 20, 0);
        gl::vertex_attrib_pointer(corner, 2, gl::GL_FLOAT, false, 20, 12);
        super::blend_moving(true);
        gl::disable(gl::GL_CULL_FACE);
        gl::depth_mask(false);
        let sway = (scene.now % 62832) as f32 * 0.001;
        // Falling and drifting, in whole boxes so nothing jumps.
        let way = |speed: f32, length: f32| {
            let period = (length * 1000.0 / speed) as u32;
            (scene.now % period) as f32 * speed * 0.001
        };
        let [r, g, b] = scene.color;
        for (part, width, long, swing, slant, speed, wind, round, alpha, k) in [
            (rain, 0.011, 0.34, 0.0, 0.10, 17.0, 1.7, 0.0, 0.34, 1.15),
            (snow * 1.6, 0.045, 0.045, 0.35, 0.0, 1.7, 0.6, 1.0, 0.9, 1.9),
        ] {
            let count = ((self.drops as f32 * part) as i32).min(self.drops);
            if count == 0 {
                continue;
            }
            gl::uniform4f(at("uDrop"), width, long, swing, slant);
            gl::uniform4f(at("uTime"), way(speed, BOX[1]), way(wind, BOX[0] * 5.0), sway, 0.0);
            gl::uniform4f(at("uColor"), r * k, g * k, b * k, alpha);
            gl::uniform1f(at("uRound"), round);
            gl::draw_arrays(gl::GL_TRIANGLES, 0, count * 6);
        }
        gl::depth_mask(true);
        gl::enable(gl::GL_CULL_FACE);
        super::blend_moving(false);
        gl::disable_vertex_attrib_array(point);
        gl::disable_vertex_attrib_array(corner);
    }
}
