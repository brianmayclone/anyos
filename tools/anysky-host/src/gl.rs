//! OpenGL ES 2.0 without a window. The picture is read back, so playing and
//! taking pictures go through the same code.

use std::collections::HashMap;
use std::ffi::c_void;

use glow::HasContext;
use khronos_egl as egl;
use libanysky::view::gl::{Blend, Gl, SAMPLERS};

pub struct Host {
    gl: glow::Context,
    inputs: Vec<(glow::Program, &'static [(&'static str, i32)])>,
    meshes: Vec<glow::Buffer>,
    textures: Vec<glow::Texture>,
    places: HashMap<(u32, &'static str), Option<glow::UniformLocation>>,
    target: Option<(glow::Framebuffer, glow::Renderbuffer, glow::Renderbuffer)>,
    /// The smooth picture, to be read.
    plain: Option<(glow::Framebuffer, glow::Renderbuffer)>,
    size: [i32; 2],
    pub draws: usize,
    pub triangles: usize,
}

const NO_PLATFORM: egl::Enum = 0x31DD; // EGL_PLATFORM_SURFACELESS_MESA

impl Host {
    pub fn new() -> Host {
        let lib = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }.expect("libEGL 1.5 is needed");
        let display = unsafe { lib.get_platform_display(NO_PLATFORM, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE]) }
            .or_else(|_| unsafe { lib.get_display(egl::DEFAULT_DISPLAY) }.ok_or(egl::Error::BadDisplay)).expect("no EGL display");
        lib.initialize(display).expect("EGL does not start");
        lib.bind_api(egl::OPENGL_ES_API).unwrap();
        let config = lib.choose_first_config(display, &[egl::RENDERABLE_TYPE, egl::OPENGL_ES2_BIT, egl::SURFACE_TYPE, 0, egl::NONE]).unwrap().expect("no EGL config");
        let context = lib.create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE]).expect("no context");
        lib.make_current(display, None, None, Some(context)).expect("no surfaceless context");
        let gl = unsafe { glow::Context::from_loader_function(|name| lib.get_proc_address(name).map_or(std::ptr::null(), |p| p as *const c_void)) };
        // The library stays loaded as long as the program runs.
        std::mem::forget(lib);
        Host { gl, inputs: Vec::new(), meshes: Vec::new(), textures: Vec::new(), places: HashMap::new(), target: None, plain: None, size: [0; 2], draws: 0, triangles: 0 }
    }
    pub fn about(&self) -> String {
        unsafe { self.gl.get_parameter_string(glow::RENDERER) }
    }
    /// The finished picture from top to bottom, red, green, blue, alpha.
    pub fn picture(&self) -> Vec<u8> {
        let (raw, wide) = (self.read(), self.size[0] as usize * 4);
        let mut out = Vec::with_capacity(raw.len());
        raw.chunks_exact(wide).rev().for_each(|row| out.extend_from_slice(row));
        // Smoke leaves its own alpha behind, a picture has none.
        out.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        out
    }
    /// The same as a window takes it, one number a pixel, into `out`.
    pub fn show(&self, out: &mut Vec<u32>) {
        let (raw, wide) = (self.read(), self.size[0] as usize * 4);
        out.clear();
        for row in raw.chunks_exact(wide).rev() {
            out.extend(row.chunks_exact(4).map(|p| u32::from_be_bytes([p[0], p[1], p[2], p[3]]) >> 8));
        }
    }
    /// From bottom to top, as OpenGL has it.
    fn read(&self) -> Vec<u8> {
        let [w, h] = self.size;
        let mut raw = vec![0u8; (w * h * 4) as usize];
        unsafe {
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.target.map(|t| t.0));
            self.gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.plain.map(|t| t.0));
            self.gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.plain.map(|t| t.0));
            self.gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(&mut raw));
            assert_eq!(self.gl.get_error(), glow::NO_ERROR, "OpenGL complains");
        }
        raw
    }
}

impl Gl for Host {
    fn begin(&mut self, width: i32, height: i32) {
        let gl = &self.gl;
        (self.draws, self.triangles) = (0, 0);
        unsafe {
            if self.size != [width, height] {
                if let Some((f, a, b)) = self.target.take() {
                    gl.delete_framebuffer(f);
                    gl.delete_renderbuffer(a);
                    gl.delete_renderbuffer(b);
                }
                let (f, color, depth) = (gl.create_framebuffer().unwrap(), gl.create_renderbuffer().unwrap(), gl.create_renderbuffer().unwrap());
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
                for (buffer, format, place) in [(color, glow::RGBA8, glow::COLOR_ATTACHMENT0), (depth, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, 4, format, width, height);
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, place, glow::RENDERBUFFER, Some(buffer));
                }
                assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
                (self.target, self.size) = (Some((f, color, depth)), [width, height]);
                if let Some((f, a)) = self.plain.take() {
                    gl.delete_framebuffer(f);
                    gl.delete_renderbuffer(a);
                }
                let (f, color) = (gl.create_framebuffer().unwrap(), gl.create_renderbuffer().unwrap());
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
                gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, width, height);
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(color));
                self.plain = Some((f, color));
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, self.target.map(|t| t.0));
            gl.viewport(0, 0, width, height);
            gl.depth_mask(true);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.depth_func(glow::LEQUAL);
        }
    }
    fn program(&mut self, vertex: &str, fragment: &str, inputs: &'static [(&'static str, i32)]) -> u32 {
        let gl = &self.gl;
        unsafe {
            let p = gl.create_program().unwrap();
            for (kind, text) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
                let s = gl.create_shader(kind).unwrap();
                gl.shader_source(s, &format!("#version 100\nprecision highp float;\n{text}"));
                gl.compile_shader(s);
                assert!(gl.get_shader_compile_status(s), "{}\n{text}", gl.get_shader_info_log(s));
                gl.attach_shader(p, s);
            }
            for (i, (name, _)) in inputs.iter().enumerate() {
                gl.bind_attrib_location(p, i as u32, name);
            }
            gl.link_program(p);
            assert!(gl.get_program_link_status(p), "{}", gl.get_program_info_log(p));
            self.inputs.push((p, inputs));
        }
        self.inputs.len() as u32
    }
    fn mesh(&mut self, old: Option<u32>, data: &[f32], often: bool) -> u32 {
        let id = old.unwrap_or_else(|| {
            self.meshes.push(unsafe { self.gl.create_buffer() }.unwrap());
            self.meshes.len() as u32
        });
        // SAFETY: any float is four bytes that may be read as such.
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), size_of_val(data)) };
        unsafe {
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.meshes[id as usize - 1]));
            self.gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, if often { glow::STREAM_DRAW } else { glow::STATIC_DRAW });
        }
        id
    }
    fn texture(&mut self, old: Option<u32>, size: [i32; 2], pixels: &[u8], repeat: bool) -> u32 {
        let id = old.unwrap_or_else(|| {
            self.textures.push(unsafe { self.gl.create_texture() }.unwrap());
            self.textures.len() as u32
        });
        let gl = &self.gl;
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.textures[id as usize - 1]));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA as i32, size[0], size[1], 0, glow::RGBA, glow::UNSIGNED_BYTE, Some(pixels));
            let edge = if repeat { glow::REPEAT } else { glow::CLAMP_TO_EDGE };
            for (name, value) in [(glow::TEXTURE_WRAP_S, edge), (glow::TEXTURE_WRAP_T, edge), (glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
        }
        id
    }
    fn patch(&mut self, texture: u32, [x, y]: [i32; 2], [w, h]: [i32; 2], pixels: &[u8]) {
        self.bind(0, texture);
        unsafe { self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x, y, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(pixels)) };
    }
    fn bind(&mut self, unit: u32, texture: u32) {
        unsafe {
            self.gl.active_texture(glow::TEXTURE0 + unit);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(self.textures[texture as usize - 1]));
        }
    }
    fn set(&mut self, program: u32, name: &'static str, value: &[f32]) {
        let gl = &self.gl;
        let p = self.inputs[program as usize - 1].0;
        unsafe {
            gl.use_program(Some(p));
            let place = self.places.entry((program, name)).or_insert_with(|| gl.get_uniform_location(p, name)).as_ref();
            match value {
                [a] if SAMPLERS.contains(&name) => gl.uniform_1_i32(place, *a as i32),
                [a] => gl.uniform_1_f32(place, *a),
                [a, b] => gl.uniform_2_f32(place, *a, *b),
                [a, b, c] => gl.uniform_3_f32(place, *a, *b, *c),
                [a, b, c, d] => gl.uniform_4_f32(place, *a, *b, *c, *d),
                m => gl.uniform_matrix_4_f32_slice(place, false, m),
            }
        }
    }
    fn state(&mut self, blend: Blend, depth_test: bool, depth_write: bool, cull: bool) {
        let gl = &self.gl;
        let switch = |on: bool, what| unsafe { if on { gl.enable(what) } else { gl.disable(what) } };
        switch(blend != Blend::Off, glow::BLEND);
        switch(depth_test, glow::DEPTH_TEST);
        switch(cull, glow::CULL_FACE);
        unsafe {
            gl.depth_mask(depth_write);
            gl.blend_func(glow::SRC_ALPHA, if blend == Blend::Glow { glow::ONE } else { glow::ONE_MINUS_SRC_ALPHA });
        }
    }
    fn draw(&mut self, program: u32, mesh: u32, first: i32, count: i32) {
        if count <= 0 {
            return;
        }
        self.draws += 1;
        self.triangles += count as usize / 3;
        let (p, inputs) = self.inputs[program as usize - 1];
        let step = inputs.iter().map(|i| i.1).sum::<i32>() * 4;
        let gl = &self.gl;
        unsafe {
            gl.use_program(Some(p));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.meshes[mesh as usize - 1]));
            let mut at = 0;
            for i in 0..4 {
                match inputs.get(i as usize) {
                    Some((_, n)) => {
                        gl.enable_vertex_attrib_array(i);
                        gl.vertex_attrib_pointer_f32(i, *n, glow::FLOAT, false, step, at);
                        at += n * 4;
                    }
                    None => gl.disable_vertex_attrib_array(i),
                }
            }
            gl.draw_arrays(glow::TRIANGLES, first, count);
        }
    }
}
