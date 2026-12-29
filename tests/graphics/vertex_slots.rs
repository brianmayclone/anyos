//! Exercise the software linker's attribute limit with active vec4 inputs.
extern crate alloc;

use alloc::{format, string::String};
use libgl_client as gl;

fn compile(kind: u32, source: &str) -> u32 {
    let shader = gl::create_shader(kind);
    assert_ne!(shader, 0);
    gl::shader_source(shader, source);
    gl::compile_shader(shader);
    assert!(gl::get_shader_compile_status(shader), "{}", gl::get_shader_info_log(shader));
    shader
}

pub fn check() {
    let fragment = compile(gl::GL_FRAGMENT_SHADER,
        "precision mediump float; void main() { gl_FragColor = vec4(1.0); }");
    for count in [16, 17, 16] {
        let mut source = String::new();
        for i in 0..count {
            source.push_str(&format!("attribute vec4 input{};\n", i));
        }
        source.push_str("void main() { gl_Position = input0");
        for i in 1..count {
            source.push_str(&format!(" + input{} * {}.0", i, i + 1));
        }
        source.push_str("; }");
        let vertex = compile(gl::GL_VERTEX_SHADER, &source);
        let program = gl::create_program();
        assert_ne!(program, 0);
        gl::attach_shader(program, vertex);
        gl::attach_shader(program, fragment);
        gl::link_program(program);
        let linked = gl::get_program_link_status(program);
        anyos_std::println!("GL attributes {} linked {}", count, linked);
        assert_eq!(linked, count == 16);
        if linked {
            // Location assignment order may vary. Each slot must occur once.
            let mut used = 0u32;
            let mut weights = [0.0; 16];
            for i in 0..count {
                let slot = gl::get_attrib_location(program, &format!("input{}", i));
                assert!((0..16).contains(&slot));
                used |= 1 << slot;
                weights[slot as usize] = (i + 1) as f32;
            }
            assert_eq!(used, 0xffff);
            draw_strips(program, weights);
        }
        gl::delete_program(program);
        gl::delete_shader(vertex);
        assert_eq!(gl::get_error(), 0);
    }
    gl::delete_shader(fragment);
    assert_eq!(gl::get_error(), 0);
    anyos_std::println!("NATIVE_VERTEX_SLOTS_PASS");
}

pub const SIDE: u32 = 32;

fn draw_strips(program: u32, weights: [f32; 16]) {
    gl::use_program(program);
    let mut buffer = [0];
    gl::gen_buffers(1, &mut buffer);
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, buffer[0]);
    gl::clear_color(0.0, 0.0, 0.0, 1.0);
    for slot in 0..16 {
        gl::enable_vertex_attrib_array(slot);
        gl::vertex_attrib_pointer(slot, 4, gl::GL_FLOAT, false, 16 * 16, slot as usize * 16);
    }
    // Undo each input's shader weight in its own slot so swapped inputs change the image.
    for slot in 0..16 {
        let mut data = [0.0f32; 6 * 16 * 4];
        for (i, v) in data.chunks_exact_mut(4).enumerate() {
            v[3] = 1.0 / (16.0 * weights[i % 16]);
        }
        let left = slot as f32 / 8.0 - 1.0;
        let right = left + 0.125;
        let corners = [(left, -1.0), (right, -1.0), (left, 1.0),
                       (left, 1.0), (right, -1.0), (right, 1.0)];
        for (i, (x, y)) in corners.into_iter().enumerate() {
            let at = (i * 16 + slot) * 4;
            data[at] = x / weights[slot];
            data[at + 1] = y / weights[slot];
        }
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, &data, gl::GL_STATIC_DRAW);
        gl::clear(gl::GL_COLOR_BUFFER_BIT);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, 6);
        assert!(!gl::get_hw_backend());
        let ptr = gl::swap_buffers();
        assert!(!ptr.is_null());
        // SAFETY: the software context owns SIDE squared pixels until the next draw.
        let pixels = unsafe { core::slice::from_raw_parts(ptr, (SIDE * SIDE) as usize) };
        for (i, &pixel) in pixels.iter().enumerate() {
            let expected = if i % SIDE as usize / 2 == slot { 0xffffffff } else { 0xff000000 };
            assert_eq!(pixel, expected, "slot {} pixel {}", slot, i);
        }
        assert_eq!(gl::get_error(), 0);
    }
    for slot in 0..16 {
        gl::disable_vertex_attrib_array(slot);
    }
    gl::delete_buffers(&buffer);
    gl::use_program(0);
    anyos_std::println!("GL strips checked 16 x 32 x 32");
}
