//! Where everything that moves was in the last picture. Mixing pictures only
//! smooths edges if each point is found again. Without this, things would
//! flicker by the part of a point that each picture is taken aside.

use super::matrix::Mat4;
pub use super::past::{Marks, Past, Whose, EACH};
use super::post::Lens;
use super::chunks::STRIDE;
use super::compile_program;
use crate::math::V3;
use libgl_client as gl;

const VS: &str = "attribute vec3 aPosition;
attribute vec4 aWas;
uniform mat4 uMVP;
uniform vec3 uEye;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uForward;
uniform vec3 uOldEye;
uniform vec3 uOldRight;
uniform vec3 uOldUp;
uniform vec3 uOldForward;
varying vec3 vNow;
varying vec4 vWas;
void main() {
    vec4 place = uMVP * vec4(aPosition, 1.0);
    // The same surface is in the picture already, so a little nearer.
    gl_Position = vec4(place.xy, place.z - place.w * 0.00002, place.w);
    vec3 now = aPosition - uEye;
    vNow = vec3(dot(now, uRight), dot(now, uUp), dot(now, uForward));
    vec3 was = aWas.xyz - uOldEye;
    vWas = vec4(dot(was, uOldRight), dot(was, uOldUp), dot(was, uOldForward), aWas.w);
}
";

const FS: &str = "varying vec3 vNow;
varying vec4 vWas;
uniform vec2 uSize;
void main() {
    vec2 way = vWas.xy / max(vWas.z, 0.01) - vNow.xy / max(vNow.z, 0.01);
    gl_FragColor = vec4(way.x * uSize.x, way.y * uSize.y * -1.0, 0.0, vWas.w);
}
";

/// What moves in this picture.
pub struct Movers {
    pub vbo: u32,
    pub was: u32,
    pub count: i32,
}

/// Writes the ways of all points that belong to something that moves.
pub struct Pass {
    program: u32,
    position: u32,
    was: u32,
}

impl Pass {
    pub fn new() -> Self {
        let program = compile_program(VS, FS);
        let at = |name| gl::get_attrib_location(program, name).max(0) as u32;
        Self { program, position: at("aPosition"), was: at("aWas") }
    }

    pub fn ready(&self) -> bool {
        gl::get_program_link_status(self.program)
    }

    /// Into the bound target, which has the depth of the finished scene.
    pub fn draw(&self, movers: &Movers, mvp: &Mat4, [now, old]: [(V3, &Lens); 2]) {
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, mvp);
        let (place, lens) = now;
        let (before, was) = old;
        for (name, v) in [("uEye", place), ("uRight", lens.right), ("uUp", lens.up), ("uForward", lens.forward), ("uOldEye", before), ("uOldRight", was.right), ("uOldUp", was.up), ("uOldForward", was.forward)] {
            gl::uniform3f(at(name), v[0], v[1], v[2]);
        }
        gl::uniform2f(at("uSize"), 0.5 / (lens.tan * lens.aspect), 0.5 / lens.tan);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LEQUAL);
        gl::depth_mask(false);
        gl::enable_vertex_attrib_array(self.position);
        gl::enable_vertex_attrib_array(self.was);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, movers.vbo);
        gl::vertex_attrib_pointer(self.position, 3, gl::GL_FLOAT, false, STRIDE, 0);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, movers.was);
        gl::vertex_attrib_pointer(self.was, 4, gl::GL_FLOAT, false, EACH as i32 * 4, 0);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, movers.count);
        gl::disable_vertex_attrib_array(self.position);
        gl::disable_vertex_attrib_array(self.was);
        gl::depth_mask(true);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_DEPTH_TEST);
    }
}
