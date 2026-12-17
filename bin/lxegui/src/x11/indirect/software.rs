// SPDX-License-Identifier: MIT
//! Use the native anyOS rasterizer on displays without isolated hardware.
//! The X11 event loop is single-threaded. libgl refuses a second context
//! while one display owns the process-local software renderer.
use super::indirect::{Device, Driver};
use alloc::boxed::Box;
use core::cell::Cell;
use libgl_client as gl;

const VS: &str = "attribute vec4 aPosition;
attribute vec4 aColor;
uniform mat4 uMatrix;
varying vec4 vColor;
void main() {
    gl_Position = uMatrix * aPosition;
    vColor = aColor;
}";
const FS: &str = "varying vec4 vColor;
void main() {
    gl_FragColor = vColor;
}";

struct Software {
    matrix: i32,
    pixels: Cell<usize>,
}

impl Drop for Software {
    fn drop(&mut self) {
        gl::gl_deinit();
    }
}

pub(super) fn open() -> Option<Driver> {
    if !gl::gl_init_software(4, 4) {
        return None;
    }
    let mut device = Software {
        matrix: -1,
        pixels: Cell::new(16),
    };
    let program = gl::create_program();
    for (stage, source) in [(gl::GL_VERTEX_SHADER, VS), (gl::GL_FRAGMENT_SHADER, FS)] {
        let shader = gl::create_shader(stage);
        gl::shader_source(shader, source);
        gl::compile_shader(shader);
        if !gl::get_shader_compile_status(shader) {
            return None;
        }
        gl::attach_shader(program, shader);
    }
    gl::link_program(program);
    if !gl::get_program_link_status(program) {
        return None;
    }
    gl::use_program(program);
    device.matrix = gl::get_uniform_location(program, "uMatrix");
    if device.matrix < 0 {
        return None;
    }
    let mut buffers = [0; 2];
    gl::gen_buffers(2, &mut buffers);
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, buffers[0]);
    gl::bind_buffer(gl::GL_ELEMENT_ARRAY_BUFFER, buffers[1]);
    for (name, offset) in [("aPosition", 0), ("aColor", 16)] {
        let index = u32::try_from(gl::get_attrib_location(program, name)).ok()?;
        gl::enable_vertex_attrib_array(index);
        gl::vertex_attrib_pointer(index, 4, gl::GL_FLOAT, false, 32, offset);
    }
    gl::depth_func(gl::GL_LESS);
    if gl::get_error() != gl::GL_NO_ERROR {
        return None;
    }
    Some((Box::new(device), "anyOS libgl software indirect GLX".into()))
}

impl Device for Software {
    fn resize(&self, width: u32, height: u32) -> bool {
        gl::gl_resize(width, height);
        if gl::get_error() != gl::GL_NO_ERROR {
            return false;
        }
        self.pixels.set((width * height) as usize);
        true
    }
    fn viewport(&self, x: u32, top: u32, w: u32, h: u32) {
        gl::viewport(x as i32, top as i32, w as i32, h as i32);
    }
    fn depth(&self, enabled: bool) {
        if enabled {
            gl::enable(gl::GL_DEPTH_TEST)
        } else {
            gl::disable(gl::GL_DEPTH_TEST)
        }
    }
    fn clear(&self, mask: u32, [r, g, b, a]: [f32; 4]) {
        gl::clear_color(r, g, b, a);
        gl::clear(mask);
    }
    fn sync(&self, finish: bool) {
        if finish {
            gl::finish()
        } else {
            gl::flush()
        }
    }
    fn readback(&self, pixels: &mut [u32]) -> bool {
        let src = gl::get_backbuffer();
        if src.is_null() || pixels.len() != self.pixels.get() {
            return false;
        }
        // get_backbuffer completes outstanding draws. This display owns the
        // context and the destination is a distinct X11 allocation.
        pixels.copy_from_slice(unsafe { core::slice::from_raw_parts(src, pixels.len()) });
        true
    }
    fn draw(
        &self,
        mode: u32,
        matrix: Option<[f32; 16]>,
        vertices: &[[f32; 8]],
        indices: Option<&[u16]>,
    ) -> Result<(), u32> {
        if let Some(matrix) = matrix {
            gl::uniform_matrix4fv(self.matrix, false, &matrix);
        }
        gl::buffer_data_f32(
            gl::GL_ARRAY_BUFFER,
            vertices.as_flattened(),
            gl::GL_STATIC_DRAW,
        );
        if let Some(indices) = indices {
            gl::buffer_data_u16(gl::GL_ELEMENT_ARRAY_BUFFER, indices, gl::GL_STATIC_DRAW);
            gl::draw_elements(
                gl::GL_TRIANGLES,
                indices.len() as i32,
                gl::GL_UNSIGNED_SHORT,
                0,
            );
        } else {
            gl::draw_arrays(mode, 0, vertices.len() as i32);
        }
        match gl::get_error() {
            gl::GL_NO_ERROR => Ok(()),
            e => Err(e),
        }
    }
}
