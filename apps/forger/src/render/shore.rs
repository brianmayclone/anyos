//! Foam at the shore and torches mirrored in the water, drawn over the
//! finished water. The shader of the water itself is as large as one command
//! to the graphics card may be.

use super::gpu_shaders::{FS_SHORE, VS_SHORE};
use super::lamps::Lamps;
use libgl_client as gl;

pub struct Shore {
    program: u32,
}

/// Light and air of the scene, as for the blocks.
pub struct Scene<'a> {
    pub mvp: &'a [f32; 16],
    pub eye: [f32; 3],
    /// Light on a level surface.
    pub light: [f32; 3],
    pub fog: [f32; 2],
    pub now: u32,
    pub clouds: u32,
    /// Blocks the rivers stand above their usual level.
    pub rise: f32,
    /// Phases and strength of the waves, and where they end.
    pub swell: ([f32; 4], f32),
}

impl Shore {
    pub fn new() -> Self {
        Self { program: super::compile_program(VS_SHORE, FS_SHORE) }
    }

    /// Prepare everything, the caller draws the water once more.
    pub fn begin(&self, scene: &Scene, lamps: &Lamps) {
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, scene.mvp);
        gl::uniform3f(at("uEye"), scene.eye[0], scene.eye[1], scene.eye[2]);
        gl::uniform3f(at("uLight"), scene.light[0], scene.light[1], scene.light[2]);
        gl::uniform2f(at("uFog"), scene.fog[0], scene.fog[1]);
        gl::uniform1f(at("uTime"), (scene.now % 62832) as f32 * (2.0 * gl::PI / 62832.0));
        gl::uniform1f(at("uRise"), scene.rise);
        let ([a, b, c, force], end) = scene.swell;
        gl::uniform4f(at("uSwell"), a, b, c, force);
        gl::uniform1f(at("uSwellEnd"), end);
        lamps.set_for(self.program, 4);
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, scene.clouds);
        gl::uniform1i(at("uVariation"), 0);
    }
}
