//! OpenGL of anyOS for the drawing of the game.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use libanysky::view::gl::{Blend, Gl, SAMPLERS};
use libgl_client as gl;

const STREAM_DRAW: u32 = 0x88E0;

pub struct Screen {
    programs: Vec<(u32, &'static [(&'static str, i32)])>,
    places: BTreeMap<(u32, &'static str), i32>,
    size: [i32; 2],
}

impl Screen {
    pub fn new(size: [u32; 2]) -> Screen {
        gl::gl_init(size[0], size[1]);
        Screen { programs: Vec::new(), places: BTreeMap::new(), size: size.map(|n| n as i32) }
    }
}

impl Gl for Screen {
    fn begin(&mut self, width: i32, height: i32) {
        if self.size != [width, height] {
            gl::gl_resize(width as u32, height as u32);
            self.size = [width, height];
        }
        gl::viewport(0, 0, width, height);
        gl::depth_mask(true);
        gl::clear_color(0.0, 0.0, 0.0, 1.0);
        gl::clear(gl::GL_COLOR_BUFFER_BIT | gl::GL_DEPTH_BUFFER_BIT);
        gl::depth_func(gl::GL_LEQUAL);
        gl::cull_face(gl::GL_BACK);
    }
    fn program(&mut self, vertex: &str, fragment: &str, inputs: &'static [(&'static str, i32)]) -> u32 {
        let program = gl::create_program();
        for (kind, text) in [(gl::GL_VERTEX_SHADER, vertex), (gl::GL_FRAGMENT_SHADER, fragment)] {
            let shader = gl::create_shader(kind);
            gl::shader_source(shader, text);
            gl::compile_shader(shader);
            if !gl::get_shader_compile_status(shader) {
                anyos_std::println!("anySky: {}", gl::get_shader_info_log(shader));
            }
            gl::attach_shader(program, shader);
        }
        gl::link_program(program);
        if !gl::get_program_link_status(program) {
            anyos_std::println!("anySky: a program does not link");
        }
        self.programs.push((program, inputs));
        self.programs.len() as u32
    }
    fn mesh(&mut self, old: Option<u32>, data: &[f32], often: bool) -> u32 {
        let id = old.unwrap_or_else(|| one(gl::gen_buffers));
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, id);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, data, if often { STREAM_DRAW } else { gl::GL_STATIC_DRAW });
        id
    }
    fn texture(&mut self, old: Option<u32>, size: [i32; 2], pixels: &[u8], repeat: bool) -> u32 {
        let id = old.unwrap_or_else(|| one(gl::gen_textures));
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, id);
        gl::tex_image_2d(gl::GL_TEXTURE_2D, 0, gl::GL_RGBA as i32, size[0], size[1], 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, pixels);
        let edge = if repeat { gl::GL_REPEAT } else { gl::GL_CLAMP_TO_EDGE };
        for (name, value) in [(gl::GL_TEXTURE_WRAP_S, edge), (gl::GL_TEXTURE_WRAP_T, edge), (gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR), (gl::GL_TEXTURE_MAG_FILTER, gl::GL_LINEAR)] {
            gl::tex_parameteri(gl::GL_TEXTURE_2D, name, value as i32);
        }
        id
    }
    fn patch(&mut self, texture: u32, at: [i32; 2], size: [i32; 2], pixels: &[u8]) {
        self.bind(0, texture);
        gl::tex_sub_image_2d(gl::GL_TEXTURE_2D, 0, at, size, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, pixels);
    }
    fn bind(&mut self, unit: u32, texture: u32) {
        gl::active_texture(gl::GL_TEXTURE0 + unit);
        gl::bind_texture(gl::GL_TEXTURE_2D, texture);
    }
    fn set(&mut self, program: u32, name: &'static str, value: &[f32]) {
        let p = self.programs[program as usize - 1].0;
        gl::use_program(p);
        let place = *self.places.entry((p, name)).or_insert_with(|| gl::get_uniform_location(p, name));
        match value {
            [a] if SAMPLERS.contains(&name) => gl::uniform1i(place, *a as i32),
            [a] => gl::uniform1f(place, *a),
            [a, b] => gl::uniform2f(place, *a, *b),
            [a, b, c] => gl::uniform3f(place, *a, *b, *c),
            [a, b, c, d] => gl::uniform4f(place, *a, *b, *c, *d),
            m => {
                if let Ok(m) = m.try_into() {
                    gl::uniform_matrix4fv(place, false, m);
                }
            }
        }
    }
    fn state(&mut self, blend: Blend, depth_test: bool, depth_write: bool, cull: bool) {
        let switch = |on: bool, what| if on { gl::enable(what) } else { gl::disable(what) };
        switch(blend != Blend::Off, gl::GL_BLEND);
        switch(depth_test, gl::GL_DEPTH_TEST);
        switch(cull, gl::GL_CULL_FACE);
        gl::depth_mask(depth_write);
        gl::blend_func(gl::GL_SRC_ALPHA, if blend == Blend::Glow { gl::GL_ONE } else { gl::GL_ONE_MINUS_SRC_ALPHA });
    }
    fn draw(&mut self, program: u32, mesh: u32, first: i32, count: i32) {
        if count <= 0 {
            return;
        }
        let (p, inputs) = self.programs[program as usize - 1];
        gl::use_program(p);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, mesh);
        let step = inputs.iter().map(|i| i.1).sum::<i32>() * 4;
        let (mut at, mut used) = (0, 0u32);
        for (name, n) in inputs {
            let place = *self.places.entry((p, *name)).or_insert_with(|| gl::get_attrib_location(p, name));
            if place >= 0 {
                gl::enable_vertex_attrib_array(place as u32);
                gl::vertex_attrib_pointer(place as u32, *n, gl::GL_FLOAT, false, step, at);
                used |= 1 << place;
            }
            at += *n as usize * 4;
        }
        for i in (0..4).filter(|i| used & (1 << i) == 0) {
            gl::disable_vertex_attrib_array(i);
        }
        gl::draw_arrays(gl::GL_TRIANGLES, first, count);
    }
}

fn one(make: fn(i32, &mut [u32])) -> u32 {
    let mut id = [0];
    make(1, &mut id);
    id[0]
}
