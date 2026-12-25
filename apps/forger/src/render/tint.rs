//! Sunlight that falls through coloured glass takes its colour along. The
//! panes are drawn as the sun sees them: the colour, and in the last channel
//! how far away the pane is. What lies behind it is lit in that colour.

use libgl_client as gl;

use super::gpu_shaders::{FS_TINT, VS_TINT};
use super::post::Target;

/// Points along an edge.
const SIZE: u32 = 1024;
/// The panes are drawn again to these sides, a little behind the first. The
/// soft edge of a shadow reaches as far, and it is lit in their colour too.
const SPREAD: f32 = 8.0 / SIZE as f32;
const SIDES: [[f32; 3]; 5] = [[0.0; 3], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]];
pub const UNIT: u32 = 6;

pub struct Tint {
    program: u32,
    matrix: i32,
    shift: i32,
    position: u32,
    normal: u32,
    target: Target,
    /// Whether the picture holds any glass.
    used: bool,
}

impl Tint {
    /// `None` if the driver cannot draw it. The light stays white then.
    pub fn new() -> Option<Self> {
        let program = super::compile_program(VS_TINT, FS_TINT);
        if program == 0 {
            return None;
        }
        let target = Target::new(SIZE, SIZE, true, true);
        let complete = target.complete();
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, 0);
        if !complete {
            target.release();
            return None;
        }
        Some(Self {
            program,
            matrix: gl::get_uniform_location(program, "uLightMVP"),
            shift: gl::get_uniform_location(program, "uShift"),
            position: gl::get_attrib_location(program, "aPosition") as u32,
            normal: gl::get_attrib_location(program, "aNormal") as u32,
            target,
            used: false,
        })
    }

    /// Draw the panes for the sun of `light`. Each one is a buffer with its
    /// first vertex and their number.
    pub fn draw(&mut self, light: &[f32; 16], panes: &[(u32, usize, usize)], stride: i32) {
        self.used = !panes.is_empty();
        if !self.used {
            return;
        }
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, self.target.framebuffer);
        gl::viewport(0, 0, SIZE as i32, SIZE as i32);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::depth_func(gl::GL_LESS);
        gl::disable(gl::GL_BLEND);
        // Further away than everything: no pane.
        gl::clear_color(1.0, 1.0, 1.0, 1.0);
        gl::clear(gl::GL_COLOR_BUFFER_BIT | gl::GL_DEPTH_BUFFER_BIT);
        gl::use_program(self.program);
        gl::uniform_matrix4fv(self.matrix, false, light);
        gl::enable_vertex_attrib_array(self.position);
        gl::enable_vertex_attrib_array(self.normal);
        for &(buffer, first, count) in panes {
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, buffer);
            gl::vertex_attrib_pointer(self.position, 3, gl::GL_FLOAT, false, stride, 0);
            gl::vertex_attrib_pointer(self.normal, 3, gl::GL_FLOAT, false, stride, 24);
            for [x, y, z] in SIDES {
                gl::uniform3f(self.shift, x * SPREAD, y * SPREAD, z * 0.02);
                gl::draw_arrays(gl::GL_TRIANGLES, first as i32, count as i32);
            }
        }
        gl::disable_vertex_attrib_array(self.position);
        gl::disable_vertex_attrib_array(self.normal);
        gl::bind_framebuffer(gl::GL_FRAMEBUFFER, 0);
    }

    /// The picture, if there is glass in it.
    pub fn texture(&self) -> Option<u32> {
        self.used.then_some(self.target.color)
    }
}
