//! Ice, drawn over the finished water. It has the depth of the water at every
//! corner and so grows out from the shore without a new mesh. Holes and cracks
//! around the eye come in a small map.

use alloc::vec::Vec;

use super::gpu_shaders::{FS_ICE, VS_ICE};
use crate::math::{floor, sqrt};
use crate::world::ice::{Hole, Ice, BEHIND};
use libgl_client as gl;

/// Side of the map in points, a power of two, and points per block.
const MAP: i32 = 128;
const FINE: f32 = 2.0;
/// Centimetres of new ice the map can tell.
const FULL: f32 = 20.0;

pub struct Sheet {
    program: u32,
    map: u32,
    /// What the map shows: its middle, the changes of the ice and the time.
    seen: Option<([i32; 2], u32, u32)>,
}

pub struct Scene<'a> {
    pub mvp: &'a [f32; 16],
    pub eye: [f32; 3],
    pub light: [f32; 3],
    pub sky: [f32; 3],
    pub sun: [f32; 3],
    pub fog: [f32; 2],
    pub clouds: u32,
    pub rise: f32,
    pub swell: ([f32; 4], f32),
    /// Centimetres in the shallows, and snow lying around.
    pub grown: f32,
    pub snow: f32,
    pub plain: bool,
}

/// The holes and cracks around a place, one point for each half block.
pub fn holes(ice: &Ice, middle: [i32; 2]) -> Vec<u8> {
    let mut map: Vec<u8> = (0..MAP * MAP).flat_map(|_| [255, 0, 0, 255]).collect();
    let mut dot = |at: [f32; 2], wide: f32, paint: &mut dyn FnMut(&mut [u8], f32)| {
        let reach = floor(wide * FINE) + 1;
        let [cx, cz] = at.map(|v| floor(v * FINE));
        for (x, z) in (-reach..=reach).flat_map(|z| (-reach..=reach).map(move |x| (cx + x, cz + z))) {
            // Half of the map to every side, the rest belongs elsewhere.
            if (x - middle[0]).abs() >= MAP / 2 || (z - middle[1]).abs() >= MAP / 2 {
                continue;
            }
            let (dx, dz) = ((x as f32 + 0.5) / FINE - at[0], (z as f32 + 0.5) / FINE - at[1]);
            let i = (z.rem_euclid(MAP) * MAP + x.rem_euclid(MAP)) as usize * 4;
            paint(&mut map[i..i + 4], sqrt(dx * dx + dz * dz));
        }
    };
    for &Hole { at, wide, cm } in &ice.holes {
        dot(at, wide + 0.5, &mut |p, far| {
            // Full of ice half a point outside of the edge.
            let edge = ((far - wide) * 2.0 + 0.5).clamp(0.0, 1.0);
            let thick = (cm / FULL).clamp(0.0, 0.9);
            p[0] = p[0].min(((thick + (1.0 - thick) * edge) * 255.0) as u8);
        });
        dot(at, wide + 1.8, &mut |p, far| p[1] = p[1].max(((1.0 - (far - wide) / 1.8).clamp(0.0, 1.0) * 190.0) as u8));
    }
    for s in &ice.strains {
        let wide = 0.6 + s.by * 2.2;
        dot(s.at, wide, &mut |p, far| p[1] = p[1].max(((1.0 - far / wide).clamp(0.0, 1.0) * (0.35 + s.by * 0.65) * 255.0) as u8));
    }
    map
}

impl Sheet {
    pub fn new() -> Self {
        let empty = holes(&Ice::default(), [0; 2]);
        Self { program: super::compile_program(VS_ICE, FS_ICE), map: super::texture(MAP as u32, MAP as u32, &empty, gl::GL_LINEAR), seen: None }
    }

    /// Keep the map up to date. New ice in a hole shows a few times a second.
    pub fn look(&mut self, ice: &Ice, eye: [f32; 3], now: u32) {
        let middle = [eye[0], eye[2]].map(|v| (floor(v * FINE) + 4) & !7);
        let beat = if ice.holes.is_empty() { 0 } else { now / 400 };
        let next = Some((middle, ice.changes, beat));
        if self.seen == next {
            return;
        }
        self.seen = next;
        gl::bind_texture(gl::GL_TEXTURE_2D, self.map);
        gl::tex_image_2d(gl::GL_TEXTURE_2D, 0, gl::GL_RGBA as i32, MAP, MAP, 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, &holes(ice, middle));
    }

    /// Prepare everything, the caller draws the water once more.
    pub fn begin(&self, scene: &Scene) {
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        let three = |name, v: [f32; 3]| gl::uniform3f(at(name), v[0], v[1], v[2]);
        gl::uniform_matrix4fv(at("uMVP"), false, scene.mvp);
        three("uEye", scene.eye);
        three("uLight", scene.light);
        three("uSky", scene.sky);
        three("uSun", scene.sun);
        gl::uniform2f(at("uFog"), scene.fog[0], scene.fog[1]);
        gl::uniform1f(at("uRise"), scene.rise);
        let ([a, b, c, force], end) = scene.swell;
        gl::uniform4f(at("uSwell"), a, b, c, force);
        gl::uniform1f(at("uSwellEnd"), end);
        three("uGround", [scene.grown, scene.snow, BEHIND]);
        gl::uniform4f(at("uMap"), FINE / MAP as f32, MAP as f32 / FINE * 0.5 - 4.0, FULL, if scene.plain { 1.0 } else { 0.0 });
        gl::active_texture(gl::GL_TEXTURE0 + 1);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.map);
        gl::uniform1i(at("uHoles"), 1);
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, scene.clouds);
        gl::uniform1i(at("uVariation"), 0);
    }
}
