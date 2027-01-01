//! Small helpers around OpenGL: programs, textures and blending.

use libgl_client as gl;

pub(super) fn texture(width: u32, height: u32, pixels: &[u8], filter: u32) -> u32 {
    let mut ids = [0];
    gl::gen_textures(1, &mut ids);
    gl::bind_texture(gl::GL_TEXTURE_2D, ids[0]);
    for key in [gl::GL_TEXTURE_MIN_FILTER, gl::GL_TEXTURE_MAG_FILTER] {
        gl::tex_parameteri(gl::GL_TEXTURE_2D, key, filter as i32);
    }
    gl::tex_image_2d(
        gl::GL_TEXTURE_2D,
        0,
        gl::GL_RGBA as i32,
        width as i32,
        height as i32,
        0,
        gl::GL_RGBA,
        gl::GL_UNSIGNED_BYTE,
        pixels,
    );
    ids[0]
}

/// Materials for graphics cards. The smaller levels keep eight texels per
/// tile. Below that neighbouring materials would run together.
pub(super) fn tiles(w: usize, h: usize, pixels: &[u8], levels: i32) -> u32 {
    let id = texture(w as u32, h as u32, pixels, gl::GL_LINEAR);
    gl::tex_parameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR_MIPMAP_LINEAR as i32);
    gl::tex_parameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MAX_LEVEL, levels);
    gl::generate_mipmap(gl::GL_TEXTURE_2D);
    id
}

/// The same with pictures of its own for each smaller size.
pub(super) fn levels(w: usize, h: usize, pixels: &[u8], smaller: &[alloc::vec::Vec<u8>]) -> u32 {
    let id = texture(w as u32, h as u32, pixels, gl::GL_LINEAR);
    gl::tex_parameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR_MIPMAP_LINEAR as i32);
    gl::tex_parameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MAX_LEVEL, smaller.len() as i32);
    for (i, pixels) in smaller.iter().enumerate() {
        let size = |v: usize| (v >> (i + 1)) as i32;
        gl::tex_image_2d(gl::GL_TEXTURE_2D, i as i32 + 1, gl::GL_RGBA as i32, size(w), size(h), 0, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, pixels);
    }
    id
}

pub(super) fn compile_program(vs_src: &str, fs_src: &str) -> u32 {
    crate::splash::tick();
    let vs = gl::create_shader(gl::GL_VERTEX_SHADER);
    gl::shader_source(vs, vs_src);
    gl::compile_shader(vs);
    if !gl::get_shader_compile_status(vs) {
        let log = gl::get_shader_info_log(vs);
        anyos_std::println!("forger: VS compile FAILED: {}", log);
    }

    let fs = gl::create_shader(gl::GL_FRAGMENT_SHADER);
    gl::shader_source(fs, fs_src);
    gl::compile_shader(fs);
    if !gl::get_shader_compile_status(fs) {
        let log = gl::get_shader_info_log(fs);
        anyos_std::println!("forger: FS compile FAILED: {}", log);
    }

    let program = gl::create_program();
    gl::attach_shader(program, vs);
    gl::attach_shader(program, fs);
    gl::link_program(program);
    if !gl::get_program_link_status(program) {
        anyos_std::println!("forger: program link FAILED");
    }

    program
}

/// Lay something over the picture that moves by itself, such as rain. It takes
/// from the alpha what it covers, FS_GATHER asks for that.
pub(super) fn blend_moving(on: bool) {
    const ZERO: u32 = 0;
    let alpha = if on { ZERO } else { gl::GL_ONE };
    gl::blend_func_separate(gl::GL_SRC_ALPHA, gl::GL_ONE_MINUS_SRC_ALPHA, alpha, gl::GL_ONE_MINUS_SRC_ALPHA);
    if on {
        gl::enable(gl::GL_BLEND);
    } else {
        gl::disable(gl::GL_BLEND);
    }
}
