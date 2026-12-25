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

const PLAIN: &str = "varying vec2 t; uniform sampler2D a;
          void main(){ gl_FragColor=texture2D(a,t); }";
/// Both kinds of sampler in one program. `pick` holds the layer and the
/// share of the plain texture.
const ARRAY: &str = "varying vec2 t; uniform sampler2DArray layers; uniform sampler2D a; uniform vec2 pick;
          void main(){ gl_FragColor=mix(texture2DArray(layers,vec3(t,pick.x)),texture2D(a,t),pick.y); }";

fn program(fragment: &str) -> Option<u32> {
    let program = create_program();
    for (stage, source) in [
        (GL_VERTEX_SHADER, "attribute vec4 p; varying vec2 t; uniform vec4 area;
          void main(){ gl_Position=vec4(p.xy,0.0,1.0); t=area.xy+area.zw*(p.xy*0.5+0.5); }"),
        (GL_FRAGMENT_SHADER, fragment),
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
    let Some(p) = program(PLAIN) else { return false };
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
    let mut blocks = true;
    for (name, extension, format) in [
        ("BC1", "GL_EXT_texture_compression_s3tc", GL_COMPRESSED_RGB_S3TC_DXT1_EXT),
        ("BC1 with alpha", "GL_EXT_texture_compression_s3tc", GL_COMPRESSED_RGBA_S3TC_DXT1_EXT),
        ("BC3", "GL_EXT_texture_compression_s3tc", GL_COMPRESSED_RGBA_S3TC_DXT5_EXT),
        ("BC5", "GL_EXT_texture_compression_rgtc", GL_COMPRESSED_RED_GREEN_RGTC2_EXT),
        ("BC7", "GL_EXT_texture_compression_bptc", GL_COMPRESSED_RGBA_BPTC_UNORM_EXT),
    ] {
        if has_extension(extension) {
            blocks &= compressed(name, format, area);
        } else {
            println!("[texture] {} is not offered by this card", name);
        }
    }
    let arrays = arrays();
    blocks && arrays && large && corner && parts && levels && level && made
}

/// One block of a single color, and what the card makes of it.
fn block(format: u32, shade: u8) -> (Vec<u8>, u32) {
    let c = shade as u16 & 31;
    let red = c << 11 | 0x001f;
    let wide = |v: u32| v << 3 | v >> 2;
    let color = 0xff0000ff | wide(c as u32) << 16;
    let bc1 = [red as u8, (red >> 8) as u8, red as u8, (red >> 8) as u8, 0, 0, 0, 0];
    let flat = |v: u8| [v, v, 0, 0, 0, 0, 0, 0];
    match format {
        GL_COMPRESSED_RGBA_S3TC_DXT5_EXT => ([flat(255), bc1].concat(), color),
        GL_COMPRESSED_RED_GREEN_RGTC2_EXT => {
            ([flat(shade), flat(200)].concat(), 0xff00c800 | (shade as u32) << 16)
        }
        GL_COMPRESSED_RGBA_BPTC_UNORM_EXT => {
            // Mode 6: seven bits per endpoint and channel, then a shared bit.
            let mut bits: u128 = 1 << 6;
            for (i, v) in [shade, 100, 50, 254].into_iter().enumerate() {
                let v = (v >> 1) as u128;
                bits |= (v | v << 7) << (7 + 14 * i);
            }
            (bits.to_le_bytes().to_vec(), 0xff006432 | ((shade & !1) as u32) << 16)
        }
        _ => (bc1.to_vec(), color),
    }
}

/// Levels, parts and errors of one compressed format.
fn compressed(name: &str, format: u32, area: i32) -> bool {
    let mut texture = [0];
    gen_textures(1, &mut texture);
    bind_texture(GL_TEXTURE_2D, texture[0]);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as i32);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32);
    let blocks = |w: usize, h: usize, shade: u8| block(format, shade).0.repeat(w.div_ceil(4) * h.div_ceil(4));
    let color = |shade: u8| block(format, shade).1;
    const SIDE: usize = 2048;
    let ok = timed(name, || {
        compressed_tex_image_2d(0, format, [SIDE as i32; 2], &blocks(SIDE, SIDE, 2));
        shows(name, area, [0.0, 0.0, 1.0 / 32.0, 1.0 / 32.0], color(2))
    });
    for level in 1..12 {
        let side = SIDE >> level;
        compressed_tex_image_2d(level, format, [side as i32; 2], &blocks(side, side, 2 + level as u8));
    }
    let level = |l: i32| { let s = (1 << l) as f32 / 32.0; [0.0, 0.0, s, s] };
    let levels = shows("compressed level 0", area, level(0), color(2))
        && shows("compressed level 1", area, level(1), color(3))
        && shows("compressed level 5", area, level(5), color(7));
    let [x, y] = [256, 512];
    compressed_tex_sub_image_2d(0, [x, y], [128, 64], format, &blocks(128, 64, 20));
    let at = |x: i32, y: i32| [x as f32 / SIDE as f32, y as f32 / SIDE as f32, 1.0 / 32.0, 1.0 / 32.0];
    let part = shows("compressed part", area, at(x + 64, y), color(20))
        && shows("compressed left", area, at(x - 64, y), color(2))
        && shows("compressed below", area, at(x, y + 64), color(2));
    // A cut block and a wrong length are refused and change nothing.
    compressed_tex_sub_image_2d(0, [2, 0], [4, 4], format, &blocks(4, 4, 9));
    let cut = get_error() != GL_NO_ERROR;
    compressed_tex_sub_image_2d(0, [0, 0], [8, 8], format, &blocks(4, 4, 9));
    let short = get_error() != GL_NO_ERROR;
    generate_mipmap(GL_TEXTURE_2D);
    let made = get_error() != GL_NO_ERROR;
    let same = shows("compressed after errors", area, level(0), color(2));
    // The same name can hold a plain texture again.
    image(0, 64, [1, 2, 3, 255]);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
    let plain = shows("plain again", area, [0.0, 0.0, 1.0, 1.0], 0xff010203);
    delete_textures(&texture);
    println!("[texture] {} {}", name, [ok, levels, part, cut, short, made, same, plain].map(|b| b as u8)
        .iter().fold(0u32, |n, b| n * 10 + *b as u32));
    ok && levels && part && cut && short && made && same && plain
}

/// Texture arrays next to a plain texture.
fn arrays() -> bool {
    if !has_extension("GL_EXT_texture_array") {
        println!("[texture] arrays are not offered by this card");
        return true;
    }
    let Some(p) = program(ARRAY) else {
        println!("[texture] array shader refused");
        return false;
    };
    use_program(p);
    let (area, pick) = (get_uniform_location(p, "area"), get_uniform_location(p, "pick"));
    // One unit has a place for each kind.
    uniform1i(get_uniform_location(p, "layers"), 0);
    uniform1i(get_uniform_location(p, "a"), 0);
    let mut names = [0; 3];
    gen_textures(3, &mut names);
    bind_texture(GL_TEXTURE_2D, names[0]);
    tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32);
    image(0, 64, [200, 100, 50, 255]);
    let mut all = true;
    for (name, format, texture, full, layers) in [
        ("array", GL_RGBA, names[1], 256usize, 40usize),
        // More texels than a plain picture of 4096 x 4096
        ("BC7 array", GL_COMPRESSED_RGBA_BPTC_UNORM_EXT, names[2], 512, 80),
    ] {
        if format != GL_RGBA && !has_extension("GL_EXT_texture_compression_bptc") { continue; }
        let content = |side: usize, shade: u8| if format == GL_RGBA {
            (solid(side, side, [shade, 100, 50, 255]), 0xff006432 | (shade as u32) << 16)
        } else {
            let (one, color) = block(format, shade);
            (one.repeat(side.div_ceil(4) * side.div_ceil(4)), color)
        };
        let quarter = 64.0 / full as f32;
        bind_texture(GL_TEXTURE_2D_ARRAY, texture);
        tex_parameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as i32);
        tex_parameteri(GL_TEXTURE_2D_ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32);
        // The first two levels at once, the others layer by layer.
        for level in 0..=full.ilog2() as usize {
            let side = full >> level;
            let shade = |layer: usize| (layer * 2 + 2 * (level & 1)) as u8;
            let size = [side as i32, side as i32, layers as i32];
            if level < 2 {
                let data: Vec<u8> = (0..layers).flat_map(|n| content(side, shade(n)).0).collect();
                tex_array_image(level as i32, format, size, Some(&data));
            } else {
                tex_array_image(level as i32, format, size, None);
                for n in 0..layers {
                    tex_array_sub_image(level as i32, [0, 0, n as i32], [side as i32, side as i32, 1], format,
                        &content(side, shade(n)).0);
                }
            }
        }
        let made = get_error() == GL_NO_ERROR;
        let at = |level: i32| { let s = quarter * (1 << level) as f32; [0.0, 0.0, s, s] };
        let mut shown = true;
        for layer in [0, 1, 17, layers - 1] {
            for level in [0, 1, 2, 3] {
                uniform2f(pick, layer as f32, 0.0);
                shown &= shows(name, area, at(level), content(4, (layer * 2 + 2 * (level as usize & 1)) as u8).1);
            }
        }
        uniform2f(pick, 5.0, 1.0);
        let plain = shows("plain next to the array", area, at(0), 0xffc86432);
        tex_array_sub_image(0, [64, 0, 6], [64, 64, 2], format, &[content(64, 200).0, content(64, 210).0].concat());
        let layer = |n: i32, x: f32, shade: u8| {
            uniform2f(pick, n as f32, 0.0);
            shows("part of a layer", area, [x, 0.0, quarter, quarter], content(4, shade).1)
        };
        let part = layer(6, quarter, 200) && layer(7, quarter, 210) && layer(6, 0.0, 12) && layer(8, quarter, 16) && layer(5, quarter, 10);
        tex_array_sub_image(0, [0, 0, layers as i32 - 1], [64, 64, 2], format, &[content(64, 1).0, content(64, 1).0].concat());
        let refused = get_error() != GL_NO_ERROR;
        println!("[texture] {} made={} shown={} plain={} part={} refused={}", name, made, shown, plain, part, refused);
        all &= made && shown && plain && part && refused;
    }
    delete_textures(&names);
    all
}

fn main() {
    println!("[texture] start");
    println!("[texture] passed={}", gl::init() && check() && check());
}
