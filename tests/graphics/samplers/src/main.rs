//! Run as a freestanding anyOS guest program on VirGL. Compare whole
//! framebuffers as texture names, views and depth attachments change.
#![no_std]
#![no_main]

use anyos_std::println;
use gl::*;
use libgl_client as gl;

anyos_std::entry!(main);

const GL_FRONT: u32 = 0x404;
const GL_FRONT_AND_BACK: u32 = 0x408;

fn program() -> Option<u32> {
    let program = create_program();
    for (stage, source) in [
        (
            GL_VERTEX_SHADER,
            "attribute vec4 p; void main(){ gl_Position=p; }",
        ),
        (
            GL_FRAGMENT_SHADER,
            "uniform sampler2D a; uniform sampler2D b;
         void main(){
            vec4 x=texture2D(a,vec2(0.5,0.5));
            vec4 y=texture2D(b,vec2(0.5,0.5));
            gl_FragColor=vec4(x.r,y.g,x.b,y.a);
         }",
        ),
    ] {
        let shader = create_shader(stage);
        shader_source(shader, source);
        compile_shader(shader);
        if !get_shader_compile_status(shader) {
            return None;
        }
        attach_shader(program, shader);
    }
    link_program(program);
    get_program_link_status(program).then_some(program)
}

fn pixels(step: &str, expected: u32) -> bool {
    clear_color(0.25, 0.25, 0.25, 1.0);
    clear(GL_COLOR_BUFFER_BIT);
    draw_arrays(GL_TRIANGLES, 0, 3);
    let ptr = swap_buffers();
    let err = get_error();
    if ptr.is_null() || !get_hw_backend() || err != GL_NO_ERROR {
        println!("[samplers] {} invalid frame err={}", step, err);
        return false;
    }
    let frame = unsafe { core::slice::from_raw_parts(ptr, 32 * 32) };
    if let Some(pixel) = frame.iter().find(|p| **p != expected) {
        println!(
            "[samplers] {} got {:x} expected {:x}",
            step, pixel, expected
        );
        return false;
    }
    true
}

fn bind(unit: u32, texture: u32) {
    active_texture(GL_TEXTURE0 + unit);
    bind_texture(GL_TEXTURE_2D, texture);
}

fn upload(color: [u8; 4]) {
    tex_image_2d(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as i32,
        1,
        1,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        &color,
    );
}

/// The triangle goes around against the clock, so it is a front face.
fn faces() -> bool {
    let mut good = true;
    for (on, hidden, front, seen) in [
        (false, GL_FRONT, GL_CCW, true),
        (true, GL_BACK, GL_CCW, true),
        (true, GL_FRONT, GL_CCW, false),
        (true, GL_BACK, GL_CW, false),
        (true, GL_FRONT, GL_CW, true),
        (true, GL_FRONT_AND_BACK, GL_CCW, false),
    ] {
        if on { enable(GL_CULL_FACE) } else { disable(GL_CULL_FACE) }
        cull_face(hidden);
        front_face(front);
        clear_color(0.0, 0.0, 0.0, 1.0);
        clear(GL_COLOR_BUFFER_BIT);
        draw_arrays(GL_TRIANGLES, 0, 3);
        let ptr = swap_buffers();
        let right = !ptr.is_null() && unsafe { *ptr.add(16 * 32 + 16) != 0xff000000 } == seen;
        if !right {
            println!("[samplers] faces {} {:x} {:x} should be seen: {}", on, hidden, front, seen);
        }
        good &= right;
    }
    disable(GL_CULL_FACE);
    good
}

fn check() -> bool {
    gl_init(32, 32);
    if !get_hw_backend() {
        return false;
    }
    let Some(p) = program() else {
        return false;
    };
    use_program(p);
    let loc = get_attrib_location(p, "p") as u32;
    let mut buffer = [0];
    gen_buffers(1, &mut buffer);
    bind_buffer(GL_ARRAY_BUFFER, buffer[0]);
    buffer_data_f32(
        GL_ARRAY_BUFFER,
        &[-1., -1., 0., 1., 3., -1., 0., 1., -1., 3., 0., 1.],
        GL_STATIC_DRAW,
    );
    enable_vertex_attrib_array(loc);
    vertex_attrib_pointer(loc, 4, GL_FLOAT, false, 16, 0);
    uniform1i(get_uniform_location(p, "a"), 0);
    uniform1i(get_uniform_location(p, "b"), 7);
    let mut texture = [0; 2];
    gen_textures(2, &mut texture);
    bind(0, texture[0]);
    upload([0x13, 0x37, 0x42, 0xff]);
    bind(7, texture[1]);
    upload([0x60, 0x77, 0x22, 0xff]);
    if !pixels("two views", 0xff137742) {
        return false;
    }
    // Only the lower binding changes. The driver must retain the higher
    // sampler even if the previous texture still has a live name.
    bind(0, texture[1]);
    if !pixels("replace just the first view", 0xff607722) {
        return false;
    }
    bind(0, texture[0]);
    if !pixels("restore just the first view", 0xff137742) {
        return false;
    }
    bind(0, 0);
    if !pixels("unbound color", 0xff007700) {
        return false;
    }
    bind(0, texture[0]);
    bind(7, texture[0]);
    if !pixels("shared view", 0xff133742) {
        return false;
    }
    upload([0x40, 0x20, 0x10, 0xff]);
    if !pixels("replace both slots", 0xff402010) {
        return false;
    }
    delete_textures(&texture[..1]);
    if !pixels("delete both slots", 0xff000000) {
        return false;
    }
    for _ in 0..4 {
        if !shadow_pass_begin(1., 2., 3., 0., 0., 0., 6.) {
            return false;
        }
        shadow_pass_end();
        bind(0, texture[1]);
        bind(7, shadow_get_texture());
        if !pixels("cleared depth", 0xff60ff22) {
            return false;
        }
        bind(7, 0);
        if !pixels("disable depth", 0xff600022) {
            return false;
        }
        bind(7, shadow_get_texture());
        if !pixels("restore depth", 0xff60ff22) {
            return false;
        }
    }
    faces()
}

fn main() {
    println!("[samplers] start");
    // A second gl_init must retire the old context and its sampled depth
    // map before the new client can use the same subcontext and handles.
    println!("[samplers] passed={}", gl::init() && check() && check());
}
