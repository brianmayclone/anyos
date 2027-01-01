//! A local shadow for low bodies. The landscape map's depth offset alone
//! can be greater than their height. Reuse the animated triangles twice:
//! looking along the light for the cast shadow and up for contact.

use super::{post::Target, sun::SunState, chunks::STRIDE};
use crate::{math::*, relief::Slope, world::World};
use alloc::vec::Vec;
use libgl_client as gl;

const SIZE: i32 = 256;
const COUNT: usize = 2;
const CAST: &str = "attribute vec3 aPosition;
uniform vec3 uCentre;
uniform vec3 uRay;
varying float vHeight;
void main() {
    vec3 p = aPosition - uCentre;
    vHeight = p.y * 0.25 + 0.5;
    vec2 uv = (p.xz - p.y * uRay.xy) * 0.625;
    gl_Position = vec4(uv.x, -uv.y, p.y * uRay.z, 1.0);
}";
const HEIGHT: &str = "varying float vHeight;
void main() { gl_FragColor = vec4(vHeight, 0.0, 0.0, 1.0); }";
const RECEIVE: &str = "attribute vec3 aPosition;
uniform mat4 uMVP;
uniform vec3 uCentre;
varying vec3 vLocal;
void main() {
    vLocal = aPosition - uCentre;
    vec4 p = uMVP * vec4(aPosition, 1.0);
    gl_Position = vec4(p.xy, p.z - 0.000002 * p.w, p.w);
}";

const DARKEN: &str = "uniform sampler2D uHeights;
uniform vec3 uRay;
uniform vec3 uWeight;
varying vec3 vLocal;
float shade(vec2 uv, float slot, float contact) {
    if (max(abs(uv.x), abs(uv.y)) > 1.56) return 0.0;
    vec2 at = uv * 0.3125 + vec2(0.5);
    at.x = (slot + at.x) * 0.25;
    vec2 h = texture2D(uHeights, at).ra;
    float gap = (h.x / max(h.y, 0.001) - 0.5) * 4.0 - vLocal.y;
    float dark = mix(smoothstep(0.002, 0.025, gap),
        1.0 - smoothstep(0.008, 0.115, abs(gap)), contact);
    return h.y * dark;
}
void main() {
    vec2 p = vLocal.xz - vLocal.y * uRay.xy;
    float blocked = shade(p, uWeight.x, 0.0);
    vec2 q = vLocal.xz;
    float slot = uWeight.x + 1.0;
    float nearGround = shade(q, slot, 1.0) * 0.4;
    nearGround += 0.15 * (shade(q + vec2(0.014, 0.0), slot, 1.0)
        + shade(q - vec2(0.014, 0.0), slot, 1.0)
        + shade(q + vec2(0.0, 0.014), slot, 1.0)
        + shade(q - vec2(0.0, 0.014), slot, 1.0));
    float light = (1.0 - nearGround * 0.68) * (1.0 - blocked * uWeight.y);
    gl_FragColor = vec4(0.0, 0.0, 0.0, (1.0 - light) * uWeight.z);
}";

pub struct Pass {
    atlas: Target,
    cast: u32,
    receive: u32,
    buffer: u32,
    ground: Vec<f32>,
}

fn uniform(program: u32, name: &str, [x, y, z]: V3) {
    gl::uniform3f(gl::get_uniform_location(program, name), x, y, z);
}

fn positions(program: u32, buffer: u32, stride: i32) -> u32 {
    gl::use_program(program);
    let at = gl::get_attrib_location(program, "aPosition") as u32;
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, buffer);
    gl::enable_vertex_attrib_array(at);
    gl::vertex_attrib_pointer(at, 3, gl::GL_FLOAT, false, stride, 0);
    at
}

fn ray(sun: &SunState) -> V3 {
    let [x, y, z] = sun.dir;
    [x / y.max(0.2), z / y.max(0.2), -0.5]
}

impl Pass {
    pub fn new() -> Option<Self> {
        let atlas = Target::new(SIZE as u32 * 2 * COUNT as u32, SIZE as u32, false, true);
        let ready = atlas.complete();
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, 0);
        if !ready {
            atlas.release();
            return None;
        }
        let cast = super::compile_program(CAST, HEIGHT);
        let receive = super::compile_program(RECEIVE, DARKEN);
        let mut id = [0];
        gl::gen_buffers(1, &mut id);
        let pass = Self { atlas, cast, receive, buffer: id[0], ground: Vec::new() };
        (gl::get_program_link_status(cast) && gl::get_program_link_status(receive)).then_some(pass)
    }

    pub fn capture(&self, shapes: &[Shape], buffer: u32, sun: &SunState) {
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, self.atlas.framebuffer);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_BLEND);
        gl::disable(gl::GL_CULL_FACE);
        gl::clear_color(0., 0., 0., 0.);
        gl::clear(gl::GL_COLOR_BUFFER_BIT | gl::GL_DEPTH_BUFFER_BIT);
        let at = positions(self.cast, buffer, STRIDE);
        for (i, &(centre, first, count)) in shapes.iter().take(COUNT).enumerate() {
            uniform(self.cast, "uCentre", centre);
            for (j, dir) in [ray(sun), [0., 0., 0.5]].into_iter().enumerate() {
                gl::viewport((2 * i + j) as i32 * SIZE, 0, SIZE, SIZE);
                uniform(self.cast, "uRay", dir);
                gl::draw_arrays(gl::GL_TRIANGLES, first, count);
            }
        }
        gl::disable_vertex_attrib_array(at);
        gl::enable(gl::GL_CULL_FACE);
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, 0);
    }

    pub fn draw(&mut self, shapes: &[Shape], world: &World, mvp: &[f32; 16], sun: &SunState, eye: V3) {
        let at = positions(self.receive, self.buffer, 12);
        gl::uniform_matrix4fv(gl::get_uniform_location(self.receive, "uMVP"), false, mvp);
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, self.atlas.color);
        gl::uniform1i(gl::get_uniform_location(self.receive, "uHeights"), 0);
        uniform(self.receive, "uRay", ray(sun));
        gl::depth_mask(false);
        super::blend_moving(true);
        for (i, &(centre, _, _)) in shapes.iter().take(COUNT).enumerate() {
            self.ground.clear();
            patch(world, centre, &mut self.ground);
            if self.ground.is_empty() { continue; }
            let fade = ((12.0 - length(sub(eye, centre))) / 4.0).clamp(0., 1.);
            let [x, y, z] = cell(centre);
            let direct = if world.top(x, z) > y { 0. } else { sun.direct * sun.brightness * 0.56 };
            uniform(self.receive, "uCentre", centre);
            uniform(self.receive, "uWeight", [(2 * i) as f32, direct.min(0.62), fade]);
            gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &self.ground, gl::GL_STATIC_DRAW);
            gl::draw_arrays(gl::GL_TRIANGLES, 0, (self.ground.len() / 3) as i32);
        }
        super::blend_moving(false);
        gl::depth_mask(true);
        gl::disable_vertex_attrib_array(at);
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.atlas.release();
        gl::delete_buffers(&[self.buffer]);
        gl::delete_program(self.cast);
        gl::delete_program(self.receive);
    }
}

pub type Shape = (V3, i32, i32);

/// Match the triangle diagonal and heights of the actual ground. No
/// projection on walls or across the lip of an excavated block.
fn patch(world: &World, centre: V3, out: &mut Vec<f32>) {
    let [cx, _, cz] = cell(centre);
    for z in cz - 2..=cz + 2 {
        for x in cx - 2..=cx + 2 {
            let y = world.natural(x, z);
            if y == 0 || (y as f32 + 1.0 - centre[1]).abs() > 1.6 { continue; }
            let slope = Slope::of(world, x, z);
            let heights = slope.map_or([y as f32 + 1.; 4], |s| s.corners);
            let order = if slope.is_none_or(|s| s.split()) { [0, 3, 1, 0, 2, 3] } else { [0, 2, 1, 1, 2, 3] };
            for k in order {
                out.extend_from_slice(&[x as f32 + (k % 2) as f32, heights[k], z as f32 + (k / 2) as f32]);
            }
        }
    }
}
