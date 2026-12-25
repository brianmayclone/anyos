//! Run as an anyOS guest program on VirGL. Writes whole textures, rectangles
//! and single levels, and reads back what the graphics card samples.
#![no_std]
#![no_main]

use anyos_std::{println, vec, Vec};
use gl::*;
use libgl_client as gl;

anyos_std::entry!(main);

const SIZE: usize = 64;
const GL_NEAREST_MIPMAP_NEAREST: u32 = 0x2700;

fn program() -> Option<u32> {
    let program = create_program();
    for (stage, source) in [
        (GL_VERTEX_SHADER, "attribute vec4 p; varying vec2 t; uniform vec4 area;
          void main(){ gl_Position=vec4(p.xy,0.0,1.0); t=area.xy+area.zw*(p.xy*0.5+0.5); }"),
        (GL_FRAGMENT_SHADER, "varying vec2 t; uniform sampler2D a;
          void main(){ gl_FragColor=texture2D(a,t); }"),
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

/// Every pixel of the picture has to be `expected`.
fn shows(step: &str, area: i32, [x, y, w, h]: [f32; 4], expected: u32) -> bool {
    uniform4f(area, x, y, w, h);
    clear_color(0.25, 0.25, 0.25, 1.0);
    clear(GL_COLOR_BUFFER_BIT);
    draw_arrays(GL_TRIANGLES, 0, 3);
    let ptr = swap_buffers();
    let err = get_error();
    if ptr.is_null() || !get_hw_backend() || err != GL_NO_ERROR {
        println!("[texture] {} invalid frame err={}", step, err);
        return false;
    }
    let frame = unsafe { core::slice::from_raw_parts(ptr, SIZE * SIZE) };
    match frame.iter().find(|&&p| p != expected) {
        Some(pixel) => {
            println!("[texture] {} got {:x} expected {:x}", step, pixel, expected);
            false
        }
        None => true,
    }
}

fn solid(w: usize, h: usize, color: [u8; 4]) -> Vec<u8> {
    let mut data = vec![0u8; w * h * 4];
    data.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&color));
    data
}

fn image(level: i32, side: usize, color: [u8; 4]) {
    tex_image_2d(GL_TEXTURE_2D, level, GL_RGBA as i32, side as i32, side as i32, 0, GL_RGBA,
        GL_UNSIGNED_BYTE, &solid(side, side, color));
}

fn part(level: i32, at: [i32; 2], w: usize, h: usize, color: [u8; 4]) {
    tex_sub_image_2d(GL_TEXTURE_2D, level, at, [w as i32, h as i32], GL_RGBA, GL_UNSIGNED_BYTE,
        &solid(w, h, color));
}

/// Time until the device has finished everything so far.
fn timed(name: &str, work: impl FnOnce() -> bool) -> bool {
    let start = anyos_std::sys::uptime_ms();
    let ok = work();
    println!("[texture] {}: {} ms", name, anyos_std::sys::uptime_ms().wrapping_sub(start));
    ok
}

fn check() -> bool {
    gl_init(SIZE as u32, SIZE as u32);
    if !get_hw_backend() {
        println!("[texture] no driver");
        return false;
    }
    let Some(p) = program() else { return false };
    use_program(p);
    let mut buffer = [0];
    gen_buffers(1, &mut buffer);
    bind_buffer(GL_ARRAY_BUFFER, buffer[0]);
    buffer_data_f32(GL_ARRAY_BUFFER, &[-1., -1., 0., 1., 3., -1., 0., 1., -1., 3., 0., 1.], GL_STATIC_DRAW);
    let loc = get_attrib_location(p, "p") as u32;
    enable_vertex_attrib_array(loc);
    vertex_attrib_pointer(loc, 4, GL_FLOAT, false, 16, 0);
    uniform1i(get_uniform_location(p, "a"), 0);
    let area = get_uniform_location(p, "area");
    let mut texture = [0; 2];
    gen_textures(2, &mut texture);
    active_texture(GL_TEXTURE0);
    bind_texture(GL_TEXTURE_2D, texture[0]);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32);

    // 64 MB, almost twice of what one transfer used to carry.
    image(0, 4096, [0x13, 0x37, 0x42, 0xff]);
    let texel = 1.0 / 4096.0;
    let square = |x: i32, y: i32, side: i32| [x, y, side, side].map(|v| v as f32 * texel);
    let large = timed("first use of 4096 x 4096", || shows("large", area, square(0, 0, 4096), 0xff133742));
    let corner = shows("last corner", area, square(4032, 4032, 64), 0xff133742);
    // One large and one small rectangle, each checked with its surroundings.
    let parts = timed("part of 512 x 512", || {
        part(0, [1024, 2048], 512, 512, [0x60, 0x77, 0x22, 0xff]);
        shows("part", area, square(1024, 2048, 512), 0xff607722)
    }) && timed("part of 32 x 32", || {
        part(0, [1024, 2048], 32, 32, [1, 2, 3, 0xff]);
        shows("small part", area, square(1024, 2048, 32), 0xff010203)
    }) && shows("right of it", area, square(1536, 2048, 64), 0xff133742)
        && shows("left of it", area, square(960, 2048, 64), 0xff133742)
        && shows("below", area, square(1024, 2560, 64), 0xff133742)
        && shows("rest of the part", area, square(1056, 2048, 32), 0xff607722);

    // Own levels: a picture half as large as the texture samples level one.
    bind_texture(GL_TEXTURE_2D, texture[1]);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as i32);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32);
    let colors = [[9, 0, 0, 255], [0, 9, 0, 255], [0, 0, 9, 255], [9, 9, 0, 255], [0, 9, 9, 255],
        [9, 0, 9, 255], [9, 9, 9, 255], [5, 5, 5, 255], [6, 6, 6, 255]];
    for (level, color) in colors.into_iter().enumerate() {
        image(level as i32, 256 >> level, color);
    }
    let part_of = |level: i32| [0.0, 0.0, 0.25 * (1 << level) as f32, 0.25 * (1 << level) as f32];
    let levels = shows("own level 0", area, part_of(0), 0xff090000)
        && shows("own level 1", area, part_of(1), 0xff000900)
        && shows("own level 2", area, part_of(2), 0xff000009);
    part(1, [0, 0], 128, 128, [7, 8, 9, 255]);
    let level = shows("part of level 1", area, part_of(1), 0xff070809)
        && shows("level 0 stays", area, part_of(0), 0xff090000);
    part(0, [0, 0], 256, 256, [40, 50, 60, 255]);
    generate_mipmap(GL_TEXTURE_2D);
    let made = shows("made level 1", area, part_of(1), 0xff28323c)
        && shows("made level 2", area, part_of(2), 0xff28323c);
    delete_textures(&texture);
    large && corner && parts && levels && level && made
}

fn main() {
    println!("[texture] start");
    println!("[texture] passed={}", gl::init() && check() && check());
}
