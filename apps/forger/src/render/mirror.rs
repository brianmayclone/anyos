//! What lies around the water, drawn a second time upside down as the water
//! mirrors it. Small and simply lit, because waves break it up anyway.

use alloc::string::String;

pub use super::plane::below;
use super::post::Target;
use super::water::Water;
use super::shaders::{FS_MIRROR, FS_MIRRORED, VS_MIRROR, VS_WATER};
use libgl_client as gl;

/// Blocks up to which the land is mirrored.
pub const REACH: f32 = 112.0;

/// Where a shader for water finds the picture.
const PLACE: [(&str, &str); 2] = [
    ("varying float vBed;\n", "varying float vBed;\nvarying vec3 vPlace;\n"),
    ("    vSurface = place;\n", "    vSurface = place;\n    vPlace = (uMVP * vec4(place, 1.0)).xyw;\n"),
];

pub fn vertex() -> String {
    PLACE.iter().fold(String::from(VS_WATER), |text, (from, to)| text.replace(from, to))
}

pub struct Mirror {
    program: u32,
    places: [u32; 4],
    target: Option<(Target, [u32; 2])>,
}

/// Light of the scene as the water knows it.
pub struct Scene<'a> {
    /// The view of `below`.
    pub mvp: &'a [f32; 16],
    pub light_mvp: &'a [f32; 16],
    pub eye: [f32; 3],
    pub sun: [f32; 3],
    pub color: [f32; 3],
    pub bright: f32,
    pub snow: f32,
    /// Texture with the shadows, if there are any.
    pub shadow: Option<u32>,
    pub atlas: u32,
}

/// The mirror and the water that shows it.
pub fn with_water(traces: bool, mighty: bool) -> (Mirror, Water) {
    let fragment = if mighty { super::natural::clear_water(&fragment()) } else { fragment() };
    (Mirror::new(), Water::lit(&vertex(), &Water::linear(&fragment), traces))
}

impl Mirror {
    fn new() -> Self {
        let program = super::compile_program(VS_MIRROR, FS_MIRROR);
        let at = |name| gl::get_attrib_location(program, name).max(0) as u32;
        Self { program, places: ["aPosition", "aTexCoord", "aLight", "aNormal"].map(at), target: None }
    }

    /// Begin a picture of half the size of `size`. The caller draws.
    pub fn begin(&mut self, scene: &Scene, size: [u32; 2]) {
        let half = size.map(|n| (n / 2).max(1));
        if self.target.as_ref().is_none_or(|t| t.1 != half) {
            if let Some((old, _)) = self.target.take() {
                old.release();
            }
            self.target = Some((Target::new(half[0], half[1], false, true), half));
        }
        let Some((target, _)) = &self.target else { return };
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, target.framebuffer);
        gl::viewport(0, 0, half[0] as i32, half[1] as i32);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_BLEND);
        // Nothing there: the water mirrors the sky.
        gl::clear_color(0.0, 0.0, 0.0, 0.0);
        gl::clear(gl::GL_COLOR_BUFFER_BIT | gl::GL_DEPTH_BUFFER_BIT);
        gl::front_face(gl::GL_CW);
        gl::use_program(self.program);
        let at = |name| gl::get_uniform_location(self.program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, scene.mvp);
        gl::uniform_matrix4fv(at("uLightMVP"), false, scene.light_mvp);
        let three = |name, v: [f32; 3]| gl::uniform3f(at(name), v[0], v[1], v[2]);
        three("uEye", scene.eye);
        three("uSunDir", scene.sun);
        three("uSunColor", scene.color);
        gl::uniform3f(at("uState"), scene.bright, scene.snow, if scene.shadow.is_some() { 1.0 } else { 0.0 });
        for (unit, name, texture) in [(0, "uBlocks", scene.atlas), (1, "uShadowMap", scene.shadow.unwrap_or(scene.atlas))] {
            gl::active_texture(gl::GL_TEXTURE0 + unit);
            gl::bind_texture(gl::GL_TEXTURE_2D, texture);
            gl::uniform1i(at(name), unit as i32);
        }
        gl::active_texture(gl::GL_TEXTURE0);
        self.places.iter().for_each(|at| gl::enable_vertex_attrib_array(*at));
    }

    pub fn draw(&self, vbo: u32, first: i32, count: i32, stride: i32) {
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
        for (at, (size, from)) in self.places.iter().zip([(3, 0), (2, 12), (1, 20), (3, 24)]) {
            gl::vertex_attrib_pointer(*at, size, gl::GL_FLOAT, false, stride, from);
        }
        gl::draw_arrays(gl::GL_TRIANGLES, first, count);
    }

    pub fn end(&self) {
        self.places.iter().for_each(|at| gl::disable_vertex_attrib_array(*at));
        gl::front_face(gl::GL_CCW);
    }

    /// Give the picture to the shader of the water in use.
    pub fn show(&self, program: u32, level: f32, right: [f32; 3]) {
        let Some((target, _)) = &self.target else { return };
        let at = |name| gl::get_uniform_location(program, name);
        gl::active_texture(gl::GL_TEXTURE0 + 1);
        gl::bind_texture(gl::GL_TEXTURE_2D, target.color);
        gl::uniform1i(at("uMirror"), 1);
        gl::uniform3f(at("uAcross"), right[0], level, right[2]);
        gl::active_texture(gl::GL_TEXTURE0);
    }
}

/// The shader of the water with the inputs that only this one has.
pub fn fragment() -> String {
    FS_MIRRORED.replace("varying float vBed;\n", "varying float vBed;\nvarying vec3 vPlace;\nuniform sampler2D uMirror;\nuniform vec3 uAcross;\n")
}
