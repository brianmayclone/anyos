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
            source.push_str(&format!(" + input{}", i));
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
            for i in 0..count {
                let slot = gl::get_attrib_location(program, &format!("input{}", i));
                assert!((0..16).contains(&slot));
                used |= 1 << slot;
            }
            assert_eq!(used, 0xffff);
        }
        gl::delete_program(program);
        gl::delete_shader(vertex);
        assert_eq!(gl::get_error(), 0);
    }
    gl::delete_shader(fragment);
    assert_eq!(gl::get_error(), 0);
    anyos_std::println!("NATIVE_VERTEX_SLOTS_PASS");
}
