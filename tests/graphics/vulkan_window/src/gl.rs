//! The scene through libgl, today's way of native programs.
use crate::scene::{Matrix, DRAWN, VERTEX_FLOATS};
use anyos_std::println;
use libgl_client as gl;

const VERTEX: &str = "attribute vec3 place; attribute vec3 normal; uniform mat4 all; varying vec3 n; varying vec3 p;
    void main(){ gl_Position=all*vec4(place,1.0); n=normal; p=place; }";
const FRAGMENT: &str = "varying vec3 n; varying vec3 p; void main(){
    float light=0.35+0.65*max(dot(normalize(n),vec3(0.48,0.80,0.36)),0.0);
    gl_FragColor=vec4((0.5+0.5*sin(p*1.7))*light,1.0); }";

pub struct Gl {
    all: i32,
    count: i32,
    size: (u32, u32),
}

impl Gl {
    pub fn new(vertices: &[f32], size: (u32, u32)) -> Option<Self> {
        if !gl::init() {
            return None;
        }
        gl::gl_init(size.0, size.1);
        gl::viewport(0, 0, size.0 as i32, size.1 as i32);
        gl::set_fxaa(false);
        gl::enable(gl::GL_DEPTH_TEST);
        gl::enable(gl::GL_CULL_FACE);
        let program = gl::create_program();
        for (kind, source) in [(gl::GL_VERTEX_SHADER, VERTEX), (gl::GL_FRAGMENT_SHADER, FRAGMENT)] {
            let shader = gl::create_shader(kind);
            gl::shader_source(shader, source);
            gl::compile_shader(shader);
            if !gl::get_shader_compile_status(shader) {
                println!("WINDOW gl shader: {}", gl::get_shader_info_log(shader));
                return None;
            }
            gl::attach_shader(program, shader);
        }
        gl::link_program(program);
        gl::use_program(program);
        let mut buffer = [0];
        gl::gen_buffers(1, &mut buffer);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, buffer[0]);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, vertices, gl::GL_STATIC_DRAW);
        for (name, at) in [("place", 0), ("normal", 12)] {
            let slot = gl::get_attrib_location(program, name) as u32;
            gl::enable_vertex_attrib_array(slot);
            gl::vertex_attrib_pointer(slot, 3, gl::GL_FLOAT, false, 4 * VERTEX_FLOATS as i32, at);
        }
        println!("WINDOW gl uses the {}", if gl::get_hw_backend() { "card" } else { "processor" });
        Some(Self { all: gl::get_uniform_location(program, "all"), count: DRAWN as i32, size })
    }

    /// With `moved` the whole buffer gets new contents first.
    pub fn draw(&self, all: &Matrix, moved: Option<&[f32]>) -> bool {
        if let Some(vertices) = moved {
            gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, vertices, gl::GL_STATIC_DRAW);
        }
        gl::clear_color(0.1, 0.12, 0.15, 1.0);
        gl::clear(gl::GL_COLOR_BUFFER_BIT | gl::GL_DEPTH_BUFFER_BIT);
        gl::uniform_matrix4fv(self.all, false, all);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, self.count);
        let pixels = gl::swap_buffers();
        if pixels.is_null() {
            return false;
        }
        // SAFETY: libgl keeps the whole picture until the next call.
        let pixels = unsafe { core::slice::from_raw_parts(pixels, (self.size.0 * self.size.1) as usize) };
        crate::VIEW.copy(pixels);
        true
    }
}
