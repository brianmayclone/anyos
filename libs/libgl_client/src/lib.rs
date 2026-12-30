//! libgl_client — Safe Rust wrapper for the libgl shared library.
//!
//! Loads `libgl.so` via `dl_open`/`dl_sym` and provides ergonomic Rust functions
//! for OpenGL ES 2.0 operations.
//!
//! # Usage
//! ```rust
//! libgl_client::init();
//! libgl_client::gl_init(800, 600);
//! libgl_client::clear_color(0.1, 0.1, 0.2, 1.0);
//! libgl_client::clear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
//! ```

#![no_std]
#![allow(unused, dead_code, static_mut_refs)]

extern crate alloc;

#[cfg(not(feature = "host"))]
use dynlink::{dl_open, dl_sym, DlHandle};
#[cfg(feature = "host")]
type DlHandle = ();

#[cfg(feature = "host")]
fn dl_open(_path: &str) -> Option<DlHandle> {
    None
}

#[cfg(feature = "host")]
fn dl_sym(_handle: &DlHandle, _name: &str) -> Option<*const ()> {
    None
}

// ── GL Type re-exports ──────────────────────────────────────────────────────

pub type GLenum = u32;
pub type GLboolean = u8;
pub type GLbitfield = u32;
pub type GLint = i32;
pub type GLuint = u32;
pub type GLsizei = i32;
pub type GLfloat = f32;
pub type GLchar = u8;
pub type GLsizeiptr = isize;
pub type GLintptr = isize;

// ── GL Constants ────────────────────────────────────────────────────────────

pub const GL_NO_ERROR: GLenum = 0;
pub const GL_FALSE: GLboolean = 0;
pub const GL_TRUE: GLboolean = 1;
pub const GL_DEPTH_TEST: GLenum = 0x0B71;
pub const GL_BLEND: GLenum = 0x0BE2;
pub const GL_CULL_FACE: GLenum = 0x0B44;
pub const GL_COLOR_BUFFER_BIT: GLbitfield = 0x00004000;
pub const GL_DEPTH_BUFFER_BIT: GLbitfield = 0x00000100;
pub const GL_TRIANGLES: GLenum = 0x0004;
pub const GL_TRIANGLE_STRIP: GLenum = 0x0005;
pub const GL_TRIANGLE_FAN: GLenum = 0x0006;
pub const GL_COPY_READ_BUFFER: GLenum = 0x8F36;
pub const GL_COPY_WRITE_BUFFER: GLenum = 0x8F37;
pub const GL_ARRAY_BUFFER: GLenum = 0x8892;
pub const GL_ELEMENT_ARRAY_BUFFER: GLenum = 0x8893;
pub const GL_STATIC_DRAW: GLenum = 0x88E4;
pub const GL_FLOAT: GLenum = 0x1406;
pub const GL_UNSIGNED_SHORT: GLenum = 0x1403;
pub const GL_UNSIGNED_INT: GLenum = 0x1405;
pub const GL_UNSIGNED_BYTE: GLenum = 0x1401;
pub const GL_TEXTURE_2D: GLenum = 0x0DE1;
/// `GL_EXT_texture_array`
pub const GL_TEXTURE_2D_ARRAY: GLenum = 0x8C1A;
pub const GL_TEXTURE0: GLenum = 0x84C0;
pub const GL_RGBA: GLenum = 0x1908;
pub const GL_RGB: GLenum = 0x1907;
pub const GL_NEAREST: GLenum = 0x2600;
pub const GL_LINEAR: GLenum = 0x2601;
pub const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
pub const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
pub const GL_VERTEX_SHADER: GLenum = 0x8B31;
pub const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
pub const GL_COMPILE_STATUS: GLenum = 0x8B81;
pub const GL_LINK_STATUS: GLenum = 0x8B82;
pub const GL_SRC_ALPHA: GLenum = 0x0302;
pub const GL_ONE: GLenum = 1;
pub const GL_ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
pub const GL_LESS: GLenum = 0x0201;
pub const GL_LEQUAL: GLenum = 0x0203;
pub const GL_BACK: GLenum = 0x0405;
pub const GL_CCW: GLenum = 0x0901;
pub const GL_CW: GLenum = 0x0900;
pub const GL_FRAMEBUFFER: GLenum = 0x8D40;
pub const GL_FRAMEBUFFER_COMPLETE: GLenum = 0x8CD5;
pub const GL_COLOR_ATTACHMENT0: GLenum = 0x8CE0;
pub const GL_DEPTH_ATTACHMENT: GLenum = 0x8D00;
pub const GL_DEPTH_COMPONENT: GLenum = 0x1902;
/// BC1, `GL_EXT_texture_compression_s3tc`
pub const GL_COMPRESSED_RGB_S3TC_DXT1_EXT: GLenum = 0x83F0;
pub const GL_COMPRESSED_RGBA_S3TC_DXT1_EXT: GLenum = 0x83F1;
/// BC3
pub const GL_COMPRESSED_RGBA_S3TC_DXT5_EXT: GLenum = 0x83F3;
/// BC5 with two channels, `GL_EXT_texture_compression_rgtc`
pub const GL_COMPRESSED_RED_GREEN_RGTC2_EXT: GLenum = 0x8DBD;
/// BC7, `GL_EXT_texture_compression_bptc`
pub const GL_COMPRESSED_RGBA_BPTC_UNORM_EXT: GLenum = 0x8E8C;
/// Only for textures to draw into. Without driver support it has 8 bits.
pub const GL_RGBA16F: GLenum = 0x881A;
pub const GL_LINEAR_MIPMAP_LINEAR: GLenum = 0x2703;
pub const GL_TEXTURE_MAX_LEVEL: GLenum = 0x813D;
pub const GL_TEXTURE_WRAP_S: GLenum = 0x2802;
pub const GL_TEXTURE_WRAP_T: GLenum = 0x2803;
pub const GL_REPEAT: GLenum = 0x2901;
pub const GL_CLAMP_TO_EDGE: GLenum = 0x812F;
pub const GL_SCISSOR_TEST: GLenum = 0x0C11;
pub const GL_VENDOR: GLenum = 0x1F00;
pub const GL_RENDERER: GLenum = 0x1F01;
pub const GL_VERSION: GLenum = 0x1F02;

// ── Function pointer cache ──────────────────────────────────────────────────

struct LibGl {
    _handle: DlHandle,
    // anyOS extensions
    init: extern "C" fn(u32, u32),
    init_software: Option<extern "C" fn(u32, u32) -> u32>,
    deinit: extern "C" fn(),
    resize: extern "C" fn(u32, u32),
    swap_buffers: extern "C" fn() -> *const u32,
    get_backbuffer: extern "C" fn() -> *const u32,
    // Fullscreen
    init_fullscreen: extern "C" fn(*mut u32, u32, u32, u32),
    exit_fullscreen: extern "C" fn(),
    swap_buffers_fullscreen: extern "C" fn() -> u32,
    // Cursor capture
    set_cursor_captured: extern "C" fn(u32) -> u32,
    get_cursor_captured: extern "C" fn() -> u32,
    // State
    get_error: extern "C" fn() -> GLenum,
    get_string: extern "C" fn(GLenum) -> *const u8,
    enable: extern "C" fn(GLenum),
    disable: extern "C" fn(GLenum),
    blend_func: extern "C" fn(GLenum, GLenum),
    blend_func_separate: extern "C" fn(GLenum, GLenum, GLenum, GLenum),
    depth_func: extern "C" fn(GLenum),
    depth_mask: extern "C" fn(GLboolean),
    cull_face: extern "C" fn(GLenum),
    front_face: extern "C" fn(GLenum),
    viewport: extern "C" fn(GLint, GLint, GLsizei, GLsizei),
    clear_color: extern "C" fn(GLfloat, GLfloat, GLfloat, GLfloat),
    clear: extern "C" fn(GLbitfield),
    scissor: extern "C" fn(GLint, GLint, GLsizei, GLsizei),
    line_width: extern "C" fn(GLfloat),
    pixel_storei: extern "C" fn(GLenum, GLint),
    color_mask: extern "C" fn(GLboolean, GLboolean, GLboolean, GLboolean),
    // Buffers
    gen_buffers: extern "C" fn(GLsizei, *mut GLuint),
    delete_buffers: extern "C" fn(GLsizei, *const GLuint),
    bind_buffer: extern "C" fn(GLenum, GLuint),
    buffer_data: extern "C" fn(GLenum, GLsizeiptr, *const u8, GLenum),
    buffer_sub_data: extern "C" fn(GLenum, GLintptr, GLsizeiptr, *const u8),
    // Textures
    gen_textures: extern "C" fn(GLsizei, *mut GLuint),
    delete_textures: extern "C" fn(GLsizei, *const GLuint),
    bind_texture: extern "C" fn(GLenum, GLuint),
    tex_image_2d:
        extern "C" fn(GLenum, GLint, GLint, GLsizei, GLsizei, GLint, GLenum, GLenum, *const u8),
    tex_sub_image_2d:
        extern "C" fn(GLenum, GLint, GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, *const u8),
    compressed_tex_image_2d:
        extern "C" fn(GLenum, GLint, GLenum, GLsizei, GLsizei, GLint, GLsizei, *const u8),
    compressed_tex_image_3d:
        extern "C" fn(GLenum, GLint, GLenum, GLsizei, GLsizei, GLsizei, GLint, GLsizei, *const u8),
    compressed_tex_sub_image_3d: extern "C" fn(
        GLenum, GLint, GLint, GLint, GLint, GLsizei, GLsizei, GLsizei, GLenum, GLsizei, *const u8),
    tex_image_3d:
        extern "C" fn(GLenum, GLint, GLint, GLsizei, GLsizei, GLsizei, GLint, GLenum, GLenum, *const u8),
    tex_sub_image_3d: extern "C" fn(
        GLenum, GLint, GLint, GLint, GLint, GLsizei, GLsizei, GLsizei, GLenum, GLenum, *const u8),
    compressed_tex_sub_image_2d:
        extern "C" fn(GLenum, GLint, GLint, GLint, GLsizei, GLsizei, GLenum, GLsizei, *const u8),
    tex_parameteri: extern "C" fn(GLenum, GLenum, GLint),
    active_texture: extern "C" fn(GLenum),
    generate_mipmap: extern "C" fn(GLenum),
    // Shaders
    create_shader: extern "C" fn(GLenum) -> GLuint,
    delete_shader: extern "C" fn(GLuint),
    shader_source: extern "C" fn(GLuint, GLsizei, *const *const GLchar, *const GLint),
    compile_shader: extern "C" fn(GLuint),
    get_shaderiv: extern "C" fn(GLuint, GLenum, *mut GLint),
    get_shader_info_log: extern "C" fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar),
    // Programs
    create_program: extern "C" fn() -> GLuint,
    delete_program: extern "C" fn(GLuint),
    attach_shader: extern "C" fn(GLuint, GLuint),
    link_program: extern "C" fn(GLuint),
    use_program: extern "C" fn(GLuint),
    get_programiv: extern "C" fn(GLuint, GLenum, *mut GLint),
    get_program_info_log: extern "C" fn(GLuint, GLsizei, *mut GLsizei, *mut GLchar),
    // Uniforms & Attributes
    get_uniform_location: extern "C" fn(GLuint, *const GLchar) -> GLint,
    get_attrib_location: extern "C" fn(GLuint, *const GLchar) -> GLint,
    bind_attrib_location: extern "C" fn(GLuint, GLuint, *const GLchar),
    uniform1i: extern "C" fn(GLint, GLint),
    uniform1f: extern "C" fn(GLint, GLfloat),
    uniform2f: extern "C" fn(GLint, GLfloat, GLfloat),
    uniform3f: extern "C" fn(GLint, GLfloat, GLfloat, GLfloat),
    uniform4f: extern "C" fn(GLint, GLfloat, GLfloat, GLfloat, GLfloat),
    uniform_matrix4fv: extern "C" fn(GLint, GLsizei, GLboolean, *const GLfloat),
    enable_vertex_attrib_array: extern "C" fn(GLuint),
    disable_vertex_attrib_array: extern "C" fn(GLuint),
    vertex_attrib_pointer: extern "C" fn(GLuint, GLint, GLenum, GLboolean, GLsizei, *const u8),
    // Draw
    draw_arrays: extern "C" fn(GLenum, GLint, GLsizei),
    draw_elements: extern "C" fn(GLenum, GLsizei, GLenum, *const u8),
    // Framebuffer
    gen_framebuffers: extern "C" fn(GLsizei, *mut GLuint),
    delete_framebuffers: extern "C" fn(GLsizei, *const GLuint),
    bind_framebuffer: extern "C" fn(GLenum, GLuint),
    framebuffer_texture_2d: extern "C" fn(GLenum, GLenum, GLenum, GLuint, GLint),
    check_framebuffer_status: extern "C" fn(GLenum) -> GLenum,
    read_pixels: extern "C" fn(GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, *mut u8),
    flush: extern "C" fn(),
    finish: extern "C" fn(),
    // Anti-Aliasing
    set_fxaa: extern "C" fn(u32),
    set_target_refresh_hz: extern "C" fn(u32),
    set_cpu_raytrace_mode: extern "C" fn(u32),
    forger_sky_fill: extern "C" fn(*const f32, u32),
    // Backend selection
    set_hw_backend: extern "C" fn(u32),
    get_hw_backend: extern "C" fn() -> u32,
    has_hw_backend: extern "C" fn() -> u32,
    // Shadow mapping
    shadow_pass_begin: extern "C" fn(f32, f32, f32, f32, f32, f32, f32) -> u32,
    shadow_pass_end: extern "C" fn(),
    shadow_get_light_mvp: extern "C" fn() -> *const f32,
    shadow_available: extern "C" fn() -> u32,
    shadow_get_unit: extern "C" fn() -> u32,
    shadow_get_texture: extern "C" fn() -> u32,
    shadow_get_map_size: extern "C" fn() -> u32,
    shadow_set_map_size: Option<extern "C" fn(u32) -> u32>,
    // Math
    math_sin: extern "C" fn(f32) -> f32,
    math_cos: extern "C" fn(f32) -> f32,
    math_tan: extern "C" fn(f32) -> f32,
    math_sqrt: extern "C" fn(f32) -> f32,
    math_abs: extern "C" fn(f32) -> f32,
    math_pow: extern "C" fn(f32, f32) -> f32,
    math_log2: extern "C" fn(f32) -> f32,
    math_exp2: extern "C" fn(f32) -> f32,
    math_floor: extern "C" fn(f32) -> f32,
    math_ceil: extern "C" fn(f32) -> f32,
    math_clamp: extern "C" fn(f32, f32, f32) -> f32,
    math_lerp: extern "C" fn(f32, f32, f32) -> f32,
    // Physics
    physics_create_world: extern "C" fn() -> u32,
    physics_set_gravity: extern "C" fn(f32, f32, f32),
    physics_step: extern "C" fn(f32),
    physics_add_sphere: extern "C" fn(f32, f32, f32, f32, f32) -> u32,
    physics_add_plane: extern "C" fn(f32, f32, f32, f32) -> u32,
    physics_add_box: extern "C" fn(f32, f32, f32, f32, f32, f32, f32) -> u32,
    physics_set_velocity: extern "C" fn(u32, f32, f32, f32),
    physics_set_position: extern "C" fn(u32, f32, f32, f32),
    physics_get_position: extern "C" fn(u32, *mut f32, *mut f32, *mut f32),
    physics_get_velocity: extern "C" fn(u32, *mut f32, *mut f32, *mut f32),
    physics_set_restitution: extern "C" fn(u32, f32),
    physics_set_mass: extern "C" fn(u32, f32),
    physics_apply_force: extern "C" fn(u32, f32, f32, f32),
    physics_apply_impulse: extern "C" fn(u32, f32, f32, f32),
    physics_set_angular_vel_y: extern "C" fn(u32, f32),
    physics_get_rotation_y: extern "C" fn(u32) -> f32,
    physics_set_angular_velocity: extern "C" fn(u32, f32, f32, f32),
    physics_get_orientation: extern "C" fn(u32, *mut f32, *mut f32, *mut f32, *mut f32),
    physics_set_angular_damping: extern "C" fn(u32, f32),
    physics_set_linear_damping: extern "C" fn(u32, f32),
    physics_set_soft_body: extern "C" fn(u32, f32, f32, f32),
    physics_get_deformation_scale: extern "C" fn(u32, *mut f32, *mut f32, *mut f32),
    physics_set_use_gravity: extern "C" fn(u32, u32),
    physics_set_active: extern "C" fn(u32, u32),
    physics_set_plane_d: extern "C" fn(u32, f32),
    physics_body_count: extern "C" fn() -> u32,
}

static mut LIB: Option<LibGl> = None;

fn lib() -> &'static LibGl {
    unsafe { LIB.as_ref().expect("libgl not loaded — call init() first") }
}

/// Resolve a function pointer from the loaded library.
unsafe fn resolve<T: Copy>(handle: &DlHandle, name: &str) -> T {
    let ptr = dl_sym(handle, name).unwrap_or_else(|| panic!("libgl: symbol not found: {}", name));
    unsafe { core::mem::transmute_copy::<*const (), T>(&ptr) }
}

// ── Initialization ──────────────────────────────────────────────────────────

/// Load libgl.so and cache all function pointers. Returns true on success.
pub fn init() -> bool {
    let handle = match dl_open("/Libraries/libgl.so") {
        Some(h) => h,
        None => return false,
    };

    unsafe {
        let lib = LibGl {
            init: resolve(&handle, "gl_init"),
            init_software: dl_sym(&handle, "gl_init_software").map(|p| core::mem::transmute(p)),
            deinit: resolve(&handle, "gl_deinit"),
            resize: resolve(&handle, "gl_resize"),
            swap_buffers: resolve(&handle, "gl_swap_buffers"),
            get_backbuffer: resolve(&handle, "gl_get_backbuffer"),
            init_fullscreen: resolve(&handle, "gl_init_fullscreen"),
            exit_fullscreen: resolve(&handle, "gl_exit_fullscreen"),
            swap_buffers_fullscreen: resolve(&handle, "gl_swap_buffers_fullscreen"),
            set_cursor_captured: resolve(&handle, "gl_set_cursor_captured"),
            get_cursor_captured: resolve(&handle, "gl_get_cursor_captured"),
            get_error: resolve(&handle, "glGetError"),
            get_string: resolve(&handle, "glGetString"),
            enable: resolve(&handle, "glEnable"),
            disable: resolve(&handle, "glDisable"),
            blend_func: resolve(&handle, "glBlendFunc"),
            blend_func_separate: resolve(&handle, "glBlendFuncSeparate"),
            depth_func: resolve(&handle, "glDepthFunc"),
            depth_mask: resolve(&handle, "glDepthMask"),
            cull_face: resolve(&handle, "glCullFace"),
            front_face: resolve(&handle, "glFrontFace"),
            viewport: resolve(&handle, "glViewport"),
            clear_color: resolve(&handle, "glClearColor"),
            clear: resolve(&handle, "glClear"),
            scissor: resolve(&handle, "glScissor"),
            line_width: resolve(&handle, "glLineWidth"),
            pixel_storei: resolve(&handle, "glPixelStorei"),
            color_mask: resolve(&handle, "glColorMask"),
            gen_buffers: resolve(&handle, "glGenBuffers"),
            delete_buffers: resolve(&handle, "glDeleteBuffers"),
            bind_buffer: resolve(&handle, "glBindBuffer"),
            buffer_data: resolve(&handle, "glBufferData"),
            buffer_sub_data: resolve(&handle, "glBufferSubData"),
            gen_textures: resolve(&handle, "glGenTextures"),
            delete_textures: resolve(&handle, "glDeleteTextures"),
            bind_texture: resolve(&handle, "glBindTexture"),
            tex_image_2d: resolve(&handle, "glTexImage2D"),
            tex_sub_image_2d: resolve(&handle, "glTexSubImage2D"),
            compressed_tex_image_2d: resolve(&handle, "glCompressedTexImage2D"),
            compressed_tex_image_3d: resolve(&handle, "glCompressedTexImage3D"),
            compressed_tex_sub_image_3d: resolve(&handle, "glCompressedTexSubImage3D"),
            tex_image_3d: resolve(&handle, "glTexImage3D"),
            tex_sub_image_3d: resolve(&handle, "glTexSubImage3D"),
            compressed_tex_sub_image_2d: resolve(&handle, "glCompressedTexSubImage2D"),
            tex_parameteri: resolve(&handle, "glTexParameteri"),
            active_texture: resolve(&handle, "glActiveTexture"),
            generate_mipmap: resolve(&handle, "glGenerateMipmap"),
            create_shader: resolve(&handle, "glCreateShader"),
            delete_shader: resolve(&handle, "glDeleteShader"),
            shader_source: resolve(&handle, "glShaderSource"),
            compile_shader: resolve(&handle, "glCompileShader"),
            get_shaderiv: resolve(&handle, "glGetShaderiv"),
            get_shader_info_log: resolve(&handle, "glGetShaderInfoLog"),
            create_program: resolve(&handle, "glCreateProgram"),
            delete_program: resolve(&handle, "glDeleteProgram"),
            attach_shader: resolve(&handle, "glAttachShader"),
            link_program: resolve(&handle, "glLinkProgram"),
            use_program: resolve(&handle, "glUseProgram"),
            get_programiv: resolve(&handle, "glGetProgramiv"),
            get_program_info_log: resolve(&handle, "glGetProgramInfoLog"),
            get_uniform_location: resolve(&handle, "glGetUniformLocation"),
            get_attrib_location: resolve(&handle, "glGetAttribLocation"),
            bind_attrib_location: resolve(&handle, "glBindAttribLocation"),
            uniform1i: resolve(&handle, "glUniform1i"),
            uniform1f: resolve(&handle, "glUniform1f"),
            uniform2f: resolve(&handle, "glUniform2f"),
            uniform3f: resolve(&handle, "glUniform3f"),
            uniform4f: resolve(&handle, "glUniform4f"),
            uniform_matrix4fv: resolve(&handle, "glUniformMatrix4fv"),
            enable_vertex_attrib_array: resolve(&handle, "glEnableVertexAttribArray"),
            disable_vertex_attrib_array: resolve(&handle, "glDisableVertexAttribArray"),
            vertex_attrib_pointer: resolve(&handle, "glVertexAttribPointer"),
            draw_arrays: resolve(&handle, "glDrawArrays"),
            draw_elements: resolve(&handle, "glDrawElements"),
            gen_framebuffers: resolve(&handle, "glGenFramebuffers"),
            delete_framebuffers: resolve(&handle, "glDeleteFramebuffers"),
            bind_framebuffer: resolve(&handle, "glBindFramebuffer"),
            framebuffer_texture_2d: resolve(&handle, "glFramebufferTexture2D"),
            check_framebuffer_status: resolve(&handle, "glCheckFramebufferStatus"),
            read_pixels: resolve(&handle, "glReadPixels"),
            flush: resolve(&handle, "glFlush"),
            finish: resolve(&handle, "glFinish"),
            set_fxaa: resolve(&handle, "gl_set_fxaa"),
            set_target_refresh_hz: resolve(&handle, "gl_set_target_refresh_hz"),
            set_cpu_raytrace_mode: resolve(&handle, "gl_set_cpu_raytrace_mode"),
            forger_sky_fill: resolve(&handle, "gl_forger_sky_fill"),
            set_hw_backend: resolve(&handle, "gl_set_hw_backend"),
            get_hw_backend: resolve(&handle, "gl_get_hw_backend"),
            has_hw_backend: resolve(&handle, "gl_has_hw_backend"),
            shadow_pass_begin: resolve(&handle, "gl_shadow_pass_begin"),
            shadow_pass_end: resolve(&handle, "gl_shadow_pass_end"),
            shadow_get_light_mvp: resolve(&handle, "gl_shadow_get_light_mvp"),
            shadow_available: resolve(&handle, "gl_shadow_available"),
            shadow_get_unit: resolve(&handle, "gl_shadow_get_unit"),
            shadow_get_texture: resolve(&handle, "gl_shadow_get_texture"),
            shadow_get_map_size: resolve(&handle, "gl_shadow_get_map_size"),
            shadow_set_map_size: dl_sym(&handle, "gl_shadow_set_map_size").map(|p| core::mem::transmute(p)),
            math_sin: resolve(&handle, "gl_math_sin"),
            math_cos: resolve(&handle, "gl_math_cos"),
            math_tan: resolve(&handle, "gl_math_tan"),
            math_sqrt: resolve(&handle, "gl_math_sqrt"),
            math_abs: resolve(&handle, "gl_math_abs"),
            math_pow: resolve(&handle, "gl_math_pow"),
            math_log2: resolve(&handle, "gl_math_log2"),
            math_exp2: resolve(&handle, "gl_math_exp2"),
            math_floor: resolve(&handle, "gl_math_floor"),
            math_ceil: resolve(&handle, "gl_math_ceil"),
            math_clamp: resolve(&handle, "gl_math_clamp"),
            math_lerp: resolve(&handle, "gl_math_lerp"),
            physics_create_world: resolve(&handle, "gl_physics_create_world"),
            physics_set_gravity: resolve(&handle, "gl_physics_set_gravity"),
            physics_step: resolve(&handle, "gl_physics_step"),
            physics_add_sphere: resolve(&handle, "gl_physics_add_sphere"),
            physics_add_plane: resolve(&handle, "gl_physics_add_plane"),
            physics_add_box: resolve(&handle, "gl_physics_add_box"),
            physics_set_velocity: resolve(&handle, "gl_physics_set_velocity"),
            physics_set_position: resolve(&handle, "gl_physics_set_position"),
            physics_get_position: resolve(&handle, "gl_physics_get_position"),
            physics_get_velocity: resolve(&handle, "gl_physics_get_velocity"),
            physics_set_restitution: resolve(&handle, "gl_physics_set_restitution"),
            physics_set_mass: resolve(&handle, "gl_physics_set_mass"),
            physics_apply_force: resolve(&handle, "gl_physics_apply_force"),
            physics_apply_impulse: resolve(&handle, "gl_physics_apply_impulse"),
            physics_set_angular_vel_y: resolve(&handle, "gl_physics_set_angular_vel_y"),
            physics_get_rotation_y: resolve(&handle, "gl_physics_get_rotation_y"),
            physics_set_angular_velocity: resolve(&handle, "gl_physics_set_angular_velocity"),
            physics_get_orientation: resolve(&handle, "gl_physics_get_orientation"),
            physics_set_angular_damping: resolve(&handle, "gl_physics_set_angular_damping"),
            physics_set_linear_damping: resolve(&handle, "gl_physics_set_linear_damping"),
            physics_set_soft_body: resolve(&handle, "gl_physics_set_soft_body"),
            physics_get_deformation_scale: resolve(&handle, "gl_physics_get_deformation_scale"),
            physics_set_use_gravity: resolve(&handle, "gl_physics_set_use_gravity"),
            physics_set_active: resolve(&handle, "gl_physics_set_active"),
            physics_set_plane_d: resolve(&handle, "gl_physics_set_plane_d"),
            physics_body_count: resolve(&handle, "gl_physics_body_count"),
            _handle: handle,
        };
        LIB = Some(lib);
    }
    true
}

// ══════════════════════════════════════════════════════════════════════════════
//  Public API — thin wrappers around function pointers
// ══════════════════════════════════════════════════════════════════════════════

/// Initialize the GL context with framebuffer dimensions.
pub fn gl_init(width: u32, height: u32) {
    (lib().init)(width, height);
}

/// Open the software rasterizer only if the process has no active context.
pub fn gl_init_software(width: u32, height: u32) -> bool {
    if unsafe { LIB.is_none() } && !init() {
        return false;
    }
    lib().init_software.is_some_and(|open| open(width, height) != 0)
}

/// Release the current context and its resources, retaining the library.
pub fn gl_deinit() {
    (lib().deinit)();
}

/// Resize the GL framebuffer (preserves shaders, buffers, textures).
pub fn gl_resize(width: u32, height: u32) {
    (lib().resize)(width, height);
}

/// Swap buffers. Returns pointer to ARGB color data.
pub fn swap_buffers() -> *const u32 {
    (lib().swap_buffers)()
}

/// Get a pointer to the backbuffer.
pub fn get_backbuffer() -> *const u32 {
    (lib().get_backbuffer)()
}

/// Initialize fullscreen direct framebuffer rendering.
/// `fb_ptr` is the mapped framebuffer address, `stride` is row stride in pixels.
pub fn gl_init_fullscreen(fb_ptr: *mut u32, width: u32, height: u32, stride: u32) {
    (lib().init_fullscreen)(fb_ptr, width, height, stride);
}

/// Exit fullscreen mode.
pub fn gl_exit_fullscreen() {
    (lib().exit_fullscreen)();
}

/// Swap buffers in fullscreen mode (copies directly to mapped framebuffer).
/// Returns true (1) if copy was performed, false (0) if not in fullscreen mode.
pub fn swap_buffers_fullscreen() -> bool {
    (lib().swap_buffers_fullscreen)() != 0
}

/// Set cursor captured state (for FPS-style mouse grab).
/// Returns the previous state.
pub fn set_cursor_captured(captured: bool) -> bool {
    (lib().set_cursor_captured)(if captured { 1 } else { 0 }) != 0
}

/// Query whether the cursor is currently captured.
pub fn get_cursor_captured() -> bool {
    (lib().get_cursor_captured)() != 0
}

/// Get the current error.
pub fn get_error() -> GLenum {
    (lib().get_error)()
}

/// Enable a capability.
pub fn enable(cap: GLenum) {
    (lib().enable)(cap);
}

/// Disable a capability.
pub fn disable(cap: GLenum) {
    (lib().disable)(cap);
}

/// Set the blend function.
pub fn blend_func(sfactor: GLenum, dfactor: GLenum) {
    (lib().blend_func)(sfactor, dfactor);
}

pub fn blend_func_separate(src: GLenum, dst: GLenum, src_alpha: GLenum, dst_alpha: GLenum) {
    (lib().blend_func_separate)(src, dst, src_alpha, dst_alpha);
}

/// Set the depth function.
pub fn depth_func(func: GLenum) {
    (lib().depth_func)(func);
}

/// Enable/disable depth writes.
pub fn depth_mask(flag: bool) {
    (lib().depth_mask)(if flag { 1 } else { 0 });
}

/// Set face culling mode.
pub fn cull_face(mode: GLenum) {
    (lib().cull_face)(mode);
}

/// Set front face winding.
pub fn front_face(mode: GLenum) {
    (lib().front_face)(mode);
}

/// Set the viewport.
pub fn viewport(x: i32, y: i32, w: i32, h: i32) {
    (lib().viewport)(x, y, w, h);
}

/// Set the clear color.
pub fn clear_color(r: f32, g: f32, b: f32, a: f32) {
    (lib().clear_color)(r, g, b, a);
}

/// Clear buffers.
pub fn clear(mask: GLbitfield) {
    (lib().clear)(mask);
}

/// Generate buffer objects.
pub fn gen_buffers(n: i32, ids: &mut [u32]) {
    (lib().gen_buffers)(n.min(ids.len().min(i32::MAX as usize) as i32), ids.as_mut_ptr());
}

/// Delete buffer objects.
pub fn delete_buffers(ids: &[u32]) {
    (lib().delete_buffers)(ids.len() as i32, ids.as_ptr());
}

/// Bind a buffer.
pub fn bind_buffer(target: GLenum, buffer: u32) {
    (lib().bind_buffer)(target, buffer);
}

/// Upload buffer data.
pub fn buffer_data(target: GLenum, data: &[u8], usage: GLenum) {
    (lib().buffer_data)(target, data.len() as isize, data.as_ptr(), usage);
}

/// Upload typed buffer data.
pub fn buffer_data_f32(target: GLenum, data: &[f32], usage: GLenum) {
    let bytes = unsafe { core::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4) };
    (lib().buffer_data)(target, bytes.len() as isize, bytes.as_ptr(), usage);
}

/// Upload u16 index data.
pub fn buffer_data_u16(target: GLenum, data: &[u16], usage: GLenum) {
    let bytes = unsafe { core::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
    (lib().buffer_data)(target, bytes.len() as isize, bytes.as_ptr(), usage);
}

/// Generate textures.
pub fn gen_textures(n: i32, ids: &mut [u32]) {
    (lib().gen_textures)(n, ids.as_mut_ptr());
}

/// Delete textures.
pub fn delete_textures(ids: &[u32]) {
    (lib().delete_textures)(ids.len() as i32, ids.as_ptr());
}

/// Bind a texture.
pub fn bind_texture(target: GLenum, texture: u32) {
    (lib().bind_texture)(target, texture);
}

/// Set texture parameter.
pub fn tex_parameteri(target: GLenum, pname: GLenum, param: i32) {
    (lib().tex_parameteri)(target, pname, param);
}

/// Replace a part of the bound texture.
pub fn tex_sub_image_2d(target: GLenum, level: i32, [x, y]: [i32; 2], [width, height]: [i32; 2], format: GLenum, type_: GLenum, data: &[u8]) {
    (lib().tex_sub_image_2d)(target, level, x, y, width, height, format, type_, data.as_ptr());
}

/// Whether the graphics card and its driver offer an extension.
pub fn has_extension(name: &str) -> bool {
    let list = (lib().get_string)(0x1F03);
    if list.is_null() {
        return false;
    }
    // SAFETY: libgl returns a constant string that ends with a zero.
    let list = unsafe { core::ffi::CStr::from_ptr(list.cast()) };
    list.to_str().is_ok_and(|list| list.split_ascii_whitespace().any(|n| n == name))
}

/// Define a level of the bound texture from blocks of 4 x 4 texels. Level
/// zero comes first. Check `has_extension` for the format before.
pub fn compressed_tex_image_2d(level: i32, format: GLenum, [width, height]: [i32; 2], blocks: &[u8]) {
    (lib().compressed_tex_image_2d)(
        GL_TEXTURE_2D, level, format, width, height, 0, blocks.len() as i32, blocks.as_ptr());
}

/// Replace whole blocks of a level of the bound texture.
pub fn compressed_tex_sub_image_2d(level: i32, [x, y]: [i32; 2], [width, height]: [i32; 2], format: GLenum, blocks: &[u8]) {
    (lib().compressed_tex_sub_image_2d)(
        GL_TEXTURE_2D, level, x, y, width, height, format, blocks.len() as i32, blocks.as_ptr());
}

/// Define a level of the bound texture array with `[width, height, layers]`,
/// for `GL_RGBA` or a compressed format. Level zero comes first. The data
/// holds one layer after the other. Without it the content is undefined.
/// Check `has_extension` for "GL_EXT_texture_array" and the format before.
pub fn tex_array_image(level: i32, format: GLenum, [width, height, layers]: [i32; 3], data: Option<&[u8]>) {
    let bytes = array_bytes(format, [width, height, layers]);
    let Some(bytes) = bytes.filter(|&n| data.is_none_or(|d| d.len() == n as usize)) else { return };
    let data = data.map_or(core::ptr::null(), |d| d.as_ptr());
    if format == GL_RGBA {
        (lib().tex_image_3d)(GL_TEXTURE_2D_ARRAY, level, GL_RGBA as i32, width, height, layers, 0,
            GL_RGBA, GL_UNSIGNED_BYTE, data);
    } else {
        (lib().compressed_tex_image_3d)(GL_TEXTURE_2D_ARRAY, level, format, width, height, layers, 0, bytes, data);
    }
}

/// Replace a part of a level, from `[x, y, layer]` on.
pub fn tex_array_sub_image(
    level: i32, [x, y, layer]: [i32; 3], [width, height, layers]: [i32; 3], format: GLenum, data: &[u8],
) {
    let bytes = array_bytes(format, [width, height, layers]);
    let Some(bytes) = bytes.filter(|&n| data.len() == n as usize) else { return };
    if format == GL_RGBA {
        (lib().tex_sub_image_3d)(GL_TEXTURE_2D_ARRAY, level, x, y, layer, width, height, layers,
            GL_RGBA, GL_UNSIGNED_BYTE, data.as_ptr());
    } else {
        (lib().compressed_tex_sub_image_3d)(GL_TEXTURE_2D_ARRAY, level, x, y, layer, width, height, layers,
            format, bytes, data.as_ptr());
    }
}

/// Bytes these functions expect.
fn array_bytes(format: GLenum, [width, height, layers]: [i32; 3]) -> Option<i32> {
    let (side, bytes) = match format {
        GL_RGBA => (1, 4),
        GL_COMPRESSED_RGB_S3TC_DXT1_EXT | GL_COMPRESSED_RGBA_S3TC_DXT1_EXT => (4, 8),
        _ => (4, 16),
    };
    if width <= 0 || height <= 0 || layers <= 0 { return None; }
    let blocks = |v: i32| (v as i64 + side - 1) / side;
    i32::try_from(blocks(width).checked_mul(blocks(height))?.checked_mul(layers as i64)?.checked_mul(bytes)?).ok()
}

/// Upload texture image data.
pub fn tex_image_2d(
    target: GLenum,
    level: i32,
    internal_format: i32,
    width: i32,
    height: i32,
    border: i32,
    format: GLenum,
    type_: GLenum,
    data: &[u8],
) {
    (lib().tex_image_2d)(
        target,
        level,
        internal_format,
        width,
        height,
        border,
        format,
        type_,
        data.as_ptr(),
    );
}

/// Give the bound texture a size and format without uploading pixels, for
/// example to draw into it.
pub fn tex_storage_2d(internal_format: GLenum, format: GLenum, width: i32, height: i32) {
    (lib().tex_image_2d)(
        GL_TEXTURE_2D, 0, internal_format as i32, width, height, 0, format,
        GL_UNSIGNED_BYTE, core::ptr::null(),
    );
}

/// Set active texture unit.
pub fn active_texture(texture: GLenum) {
    (lib().active_texture)(texture);
}

/// Generate mipmaps for the currently bound texture.
pub fn generate_mipmap(target: GLenum) {
    (lib().generate_mipmap)(target);
}

/// Create a shader.
pub fn create_shader(shader_type: GLenum) -> u32 {
    (lib().create_shader)(shader_type)
}

/// Delete a shader.
pub fn delete_shader(shader: u32) {
    (lib().delete_shader)(shader);
}

/// Set shader source from a string.
pub fn shader_source(shader: u32, source: &str) {
    let ptr = source.as_ptr();
    let len = source.len() as GLint;
    (lib().shader_source)(shader, 1, &ptr, &len);
}

/// Compile a shader.
pub fn compile_shader(shader: u32) {
    (lib().compile_shader)(shader);
}

/// Get shader compile status.
pub fn get_shader_compile_status(shader: u32) -> bool {
    let mut status: GLint = 0;
    (lib().get_shaderiv)(shader, GL_COMPILE_STATUS, &mut status);
    status != 0
}

/// Get shader info log.
pub fn get_shader_info_log(shader: u32) -> alloc::string::String {
    let mut len: GLsizei = 0;
    let mut buf = [0u8; 512];
    (lib().get_shader_info_log)(shader, 512, &mut len, buf.as_mut_ptr());
    let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
    alloc::string::String::from(s)
}

/// Create a program.
pub fn create_program() -> u32 {
    (lib().create_program)()
}

/// Delete a program.
pub fn delete_program(program: u32) {
    (lib().delete_program)(program);
}

/// Attach a shader to a program.
pub fn attach_shader(program: u32, shader: u32) {
    (lib().attach_shader)(program, shader);
}

/// Link a program.
pub fn link_program(program: u32) {
    (lib().link_program)(program);
}

/// Use a program.
pub fn use_program(program: u32) {
    (lib().use_program)(program);
}

/// Get program link status.
pub fn get_program_link_status(program: u32) -> bool {
    let mut status: GLint = 0;
    (lib().get_programiv)(program, GL_LINK_STATUS, &mut status);
    status != 0
}

/// Get uniform location.
pub fn get_uniform_location(program: u32, name: &str) -> i32 {
    let mut buf = [0u8; 64];
    let len = name.len().min(63);
    buf[..len].copy_from_slice(&name.as_bytes()[..len]);
    buf[len] = 0;
    (lib().get_uniform_location)(program, buf.as_ptr())
}

/// Get attribute location.
pub fn get_attrib_location(program: u32, name: &str) -> i32 {
    let mut buf = [0u8; 64];
    let len = name.len().min(63);
    buf[..len].copy_from_slice(&name.as_bytes()[..len]);
    buf[len] = 0;
    (lib().get_attrib_location)(program, buf.as_ptr())
}

/// Set 1-int uniform.
pub fn uniform1i(location: i32, v: i32) {
    (lib().uniform1i)(location, v);
}

/// Set 1-float uniform.
pub fn uniform1f(location: i32, v: f32) {
    (lib().uniform1f)(location, v);
}

/// Set 2-float uniform.
pub fn uniform2f(location: i32, x: f32, y: f32) {
    (lib().uniform2f)(location, x, y);
}

/// Set 3-float uniform.
pub fn uniform3f(location: i32, x: f32, y: f32, z: f32) {
    (lib().uniform3f)(location, x, y, z);
}

/// Set 4-float uniform.
pub fn uniform4f(location: i32, x: f32, y: f32, z: f32, w: f32) {
    (lib().uniform4f)(location, x, y, z, w);
}

/// Set 4x4 matrix uniform.
pub fn uniform_matrix4fv(location: i32, transpose: bool, value: &[f32; 16]) {
    (lib().uniform_matrix4fv)(location, 1, if transpose { 1 } else { 0 }, value.as_ptr());
}

/// Enable a vertex attribute array.
pub fn enable_vertex_attrib_array(index: u32) {
    (lib().enable_vertex_attrib_array)(index);
}

/// Disable a vertex attribute array.
pub fn disable_vertex_attrib_array(index: u32) {
    (lib().disable_vertex_attrib_array)(index);
}

/// Set vertex attribute pointer.
pub fn vertex_attrib_pointer(
    index: u32,
    size: i32,
    type_: GLenum,
    normalized: bool,
    stride: i32,
    offset: usize,
) {
    (lib().vertex_attrib_pointer)(
        index,
        size,
        type_,
        if normalized { 1 } else { 0 },
        stride,
        offset as *const u8,
    );
}

/// Draw arrays.
pub fn draw_arrays(mode: GLenum, first: i32, count: i32) {
    (lib().draw_arrays)(mode, first, count);
}

/// Draw elements.
pub fn draw_elements(mode: GLenum, count: i32, type_: GLenum, offset: usize) {
    (lib().draw_elements)(mode, count, type_, offset as *const u8);
}

/// Set color write mask (which RGBA channels are written).
pub fn color_mask(r: bool, g: bool, b: bool, a: bool) {
    (lib().color_mask)(r as u8, g as u8, b as u8, a as u8);
}

/// Flush.
pub fn flush() {
    (lib().flush)();
}

/// Finish.
pub fn finish() {
    (lib().finish)();
}

// ══════════════════════════════════════════════════════════════════════════════
//  Anti-Aliasing
// ══════════════════════════════════════════════════════════════════════════════

/// Enable or disable FXAA post-process anti-aliasing.
pub fn set_fxaa(enabled: bool) {
    (lib().set_fxaa)(if enabled { 1 } else { 0 });
}

/// Set target refresh/frame cadence for adaptive engine LOD.
pub fn set_target_refresh_hz(refresh_hz: u32) {
    (lib().set_target_refresh_hz)(refresh_hz);
}

/// Enable CPU-side material ray/raycast polish in specialized software paths.
///
/// Currently a compatibility no-op while the libgl raytrace path is disabled.
pub fn set_cpu_raytrace_mode(enabled: bool) {
    (lib().set_cpu_raytrace_mode)(if enabled { 1 } else { 0 });
}

/// Fill the active software render target with Forger's procedural sky.
pub fn forger_sky_fill(params: &[f32]) {
    (lib().forger_sky_fill)(params.as_ptr(), params.len() as u32);
}

// ══════════════════════════════════════════════════════════════════════════════
//  Backend Selection
// ══════════════════════════════════════════════════════════════════════════════

/// Switch between hardware (SVGA3D) and software rasterizer.
pub fn set_hw_backend(enabled: bool) {
    (lib().set_hw_backend)(if enabled { 1 } else { 0 });
}

/// Query whether the hardware backend is currently active.
pub fn get_hw_backend() -> bool {
    (lib().get_hw_backend)() != 0
}

/// Whether the picture is drawn in main memory, where a program may write to
/// it. Always false in the versions of this library outside anyOS.
pub fn draws_in_memory() -> bool {
    !get_hw_backend()
}

/// Whether the finished picture stays on the graphics card. The window then
/// shows it below the canvas, which has to be clear where nothing lies over
/// it. Never in anyOS so far, always in browsers. Ask for every picture: later
/// this may depend on the graphics card.
#[inline]
pub fn picture_stays() -> bool {
    false
}

/// Query whether SVGA3D hardware is available (even if not currently in use).
pub fn has_hw_backend() -> bool {
    (lib().has_hw_backend)() != 0
}

// ══════════════════════════════════════════════════════════════════════════════
//  Shadow Mapping
// ══════════════════════════════════════════════════════════════════════════════

/// Begin shadow pass. Light at `(lx,ly,lz)` looking at `(tx,ty,tz)`.
/// `radius` = shadow volume extent. Returns true if the pass was started.
pub fn shadow_pass_begin(
    lx: f32,
    ly: f32,
    lz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    radius: f32,
) -> bool {
    (lib().shadow_pass_begin)(lx, ly, lz, tx, ty, tz, radius) != 0
}

/// Whether the shadow map should be half as fine, for a card that cannot keep
/// up. Only the versions of a game for other systems have a finer one.
pub fn shadow_spare(_spare: bool) {}

/// All that stands still is drawn: keep it for `shadow_pass_again`. Only the
/// versions of a game for other systems do so.
pub fn shadow_pass_keep() {}

/// Begin another pass with the light of the last one and what was kept then.
/// False if nothing was, the whole map has to be drawn.
pub fn shadow_pass_again() -> bool {
    false
}

/// End shadow pass. Shadow map is now available for the main render.
pub fn shadow_pass_end() {
    (lib().shadow_pass_end)();
}

/// Get the light MVP matrix (16 floats). Returns null if no shadow.
pub fn shadow_get_light_mvp() -> *const f32 {
    (lib().shadow_get_light_mvp)()
}

/// Whether a shadow map is available this frame.
pub fn shadow_available() -> bool {
    (lib().shadow_available)() != 0
}

/// Texture unit where shadow map is bound (always 7).
pub fn shadow_get_unit() -> u32 {
    (lib().shadow_get_unit)()
}

/// Texture id of the internally managed shadow map depth texture.
pub fn shadow_get_texture() -> u32 {
    (lib().shadow_get_texture)()
}

/// Resolution of the internally managed shadow map.
pub fn shadow_get_map_size() -> u32 {
    (lib().shadow_get_map_size)()
}

/// Wish for a shadow map of 1024, 2048 or 4096 pixels. Returns the size that
/// is used, 1024 where the processor draws it.
pub fn shadow_set_map_size(size: u32) -> u32 {
    lib().shadow_set_map_size.map_or_else(shadow_get_map_size, |set| set(size))
}

// ══════════════════════════════════════════════════════════════════════════════
//  Framebuffer Objects (ES 2.0 FBO + GL_OES_depth_texture)
// ══════════════════════════════════════════════════════════════════════════════

pub fn gen_framebuffers(n: i32, fbs: &mut [u32]) {
    (lib().gen_framebuffers)(n, fbs.as_mut_ptr());
}
pub fn delete_framebuffers(n: i32, fbs: &[u32]) {
    (lib().delete_framebuffers)(n, fbs.as_ptr());
}
pub fn bind_framebuffer(target: u32, framebuffer: u32) {
    (lib().bind_framebuffer)(target, framebuffer);
}
pub fn framebuffer_texture_2d(
    target: u32,
    attachment: u32,
    textarget: u32,
    texture: u32,
    level: i32,
) {
    (lib().framebuffer_texture_2d)(target, attachment, textarget, texture, level);
}
pub fn check_framebuffer_status(target: u32) -> u32 {
    (lib().check_framebuffer_status)(target)
}

// ══════════════════════════════════════════════════════════════════════════════
//  Math Functions (FPU/SSE accelerated via libgl)
// ══════════════════════════════════════════════════════════════════════════════

/// Pi constant.
pub const PI: f32 = 3.14159265;

/// Sine via x87 `fsin` (IEEE 754 exact).
pub fn sin(x: f32) -> f32 {
    (lib().math_sin)(x)
}

/// Cosine via x87 `fcos` (IEEE 754 exact).
pub fn cos(x: f32) -> f32 {
    (lib().math_cos)(x)
}

/// Tangent via x87 `fptan`.
pub fn tan(x: f32) -> f32 {
    (lib().math_tan)(x)
}

/// Square root via SSE2 `sqrtss` (IEEE 754 exact).
pub fn sqrt(x: f32) -> f32 {
    (lib().math_sqrt)(x)
}

/// Absolute value.
pub fn abs(x: f32) -> f32 {
    (lib().math_abs)(x)
}

/// Power function x^y via x87 FPU.
pub fn pow(base: f32, exp: f32) -> f32 {
    (lib().math_pow)(base, exp)
}

/// Base-2 logarithm via x87 `fyl2x`.
pub fn log2(x: f32) -> f32 {
    (lib().math_log2)(x)
}

/// Base-2 exponential via x87 `f2xm1` + `fscale`.
pub fn exp2(x: f32) -> f32 {
    (lib().math_exp2)(x)
}

/// Floor via x87 rounding.
pub fn floor(x: f32) -> f32 {
    (lib().math_floor)(x)
}

/// Ceiling via x87 rounding.
pub fn ceil(x: f32) -> f32 {
    (lib().math_ceil)(x)
}

/// Clamp to [lo, hi].
pub fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    (lib().math_clamp)(x, lo, hi)
}

/// Linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    (lib().math_lerp)(a, b, t)
}

// ══════════════════════════════════════════════════════════════════════════════
//  Physics Engine
// ══════════════════════════════════════════════════════════════════════════════

/// Create/reset the physics world.
pub fn physics_create_world() {
    (lib().physics_create_world)();
}

/// Set the gravity vector (default: 0, -9.81, 0).
pub fn physics_set_gravity(gx: f32, gy: f32, gz: f32) {
    (lib().physics_set_gravity)(gx, gy, gz);
}

/// Step the physics simulation by `dt` seconds.
pub fn physics_step(dt: f32) {
    (lib().physics_step)(dt);
}

/// Add a sphere body with given mass, radius, and position. Returns body ID.
pub fn physics_add_sphere(mass: f32, radius: f32, x: f32, y: f32, z: f32) -> u32 {
    (lib().physics_add_sphere)(mass, radius, x, y, z)
}

/// Add an infinite plane (static). Returns body ID.
pub fn physics_add_plane(nx: f32, ny: f32, nz: f32, d: f32) -> u32 {
    (lib().physics_add_plane)(nx, ny, nz, d)
}

/// Add an axis-aligned box body. Returns body ID.
pub fn physics_add_box(mass: f32, hx: f32, hy: f32, hz: f32, x: f32, y: f32, z: f32) -> u32 {
    (lib().physics_add_box)(mass, hx, hy, hz, x, y, z)
}

/// Set body velocity.
pub fn physics_set_velocity(id: u32, vx: f32, vy: f32, vz: f32) {
    (lib().physics_set_velocity)(id, vx, vy, vz);
}

/// Set body position.
pub fn physics_set_position(id: u32, x: f32, y: f32, z: f32) {
    (lib().physics_set_position)(id, x, y, z);
}

/// Get body position. Returns (x, y, z).
pub fn physics_get_position(id: u32) -> (f32, f32, f32) {
    let (mut x, mut y, mut z) = (0.0f32, 0.0f32, 0.0f32);
    (lib().physics_get_position)(id, &mut x, &mut y, &mut z);
    (x, y, z)
}

/// Get body velocity. Returns (vx, vy, vz).
pub fn physics_get_velocity(id: u32) -> (f32, f32, f32) {
    let (mut vx, mut vy, mut vz) = (0.0f32, 0.0f32, 0.0f32);
    (lib().physics_get_velocity)(id, &mut vx, &mut vy, &mut vz);
    (vx, vy, vz)
}

/// Set coefficient of restitution (bounciness, 0.0 = no bounce, 1.0 = perfect bounce).
pub fn physics_set_restitution(id: u32, e: f32) {
    (lib().physics_set_restitution)(id, e);
}

/// Set body mass (0.0 = static/immovable).
pub fn physics_set_mass(id: u32, mass: f32) {
    (lib().physics_set_mass)(id, mass);
}

/// Apply a force to a body (accumulated until next step).
pub fn physics_apply_force(id: u32, fx: f32, fy: f32, fz: f32) {
    (lib().physics_apply_force)(id, fx, fy, fz);
}

/// Apply an impulse (instant velocity change).
pub fn physics_apply_impulse(id: u32, ix: f32, iy: f32, iz: f32) {
    (lib().physics_apply_impulse)(id, ix, iy, iz);
}

/// Set angular velocity around Y axis (rad/s).
pub fn physics_set_angular_vel_y(id: u32, omega: f32) {
    (lib().physics_set_angular_vel_y)(id, omega);
}

/// Get current Y rotation angle (rad).
pub fn physics_get_rotation_y(id: u32) -> f32 {
    (lib().physics_get_rotation_y)(id)
}

/// Set full 3D angular velocity (rad/s).
pub fn physics_set_angular_velocity(id: u32, wx: f32, wy: f32, wz: f32) {
    (lib().physics_set_angular_velocity)(id, wx, wy, wz);
}

/// Get orientation quaternion. Returns (w, x, y, z).
pub fn physics_get_orientation(id: u32) -> (f32, f32, f32, f32) {
    let (mut w, mut x, mut y, mut z) = (1.0f32, 0.0f32, 0.0f32, 0.0f32);
    (lib().physics_get_orientation)(id, &mut w, &mut x, &mut y, &mut z);
    (w, x, y, z)
}

/// Set angular damping factor (0.0 = no damping).
pub fn physics_set_angular_damping(id: u32, damping: f32) {
    (lib().physics_set_angular_damping)(id, damping);
}

/// Set linear damping factor (air resistance).
pub fn physics_set_linear_damping(id: u32, damping: f32) {
    (lib().physics_set_linear_damping)(id, damping);
}

/// Enable squash-and-stretch behavior while keeping the collider rigid.
pub fn physics_set_soft_body(id: u32, softness: f32, recovery: f32, max_deformation: f32) {
    (lib().physics_set_soft_body)(id, softness, recovery, max_deformation);
}

/// Get the current per-axis deformation scale for rendering.
pub fn physics_get_deformation_scale(id: u32) -> (f32, f32, f32) {
    let (mut x, mut y, mut z) = (1.0f32, 1.0f32, 1.0f32);
    (lib().physics_get_deformation_scale)(id, &mut x, &mut y, &mut z);
    (x, y, z)
}

/// Set whether body is affected by gravity.
pub fn physics_set_use_gravity(id: u32, use_grav: bool) {
    (lib().physics_set_use_gravity)(id, if use_grav { 1 } else { 0 });
}

/// Set body active/inactive.
pub fn physics_set_active(id: u32, active: bool) {
    (lib().physics_set_active)(id, if active { 1 } else { 0 });
}

/// Update the distance parameter of a plane collider.
pub fn physics_set_plane_d(id: u32, d: f32) {
    (lib().physics_set_plane_d)(id, d);
}

/// Get number of bodies in the world.
pub fn physics_body_count() -> u32 {
    (lib().physics_body_count)()
}

/// Optional desktop buffer entry points. Load after init() to support older
/// anyOS images that provide only the bound-buffer interface.
pub struct NamedBuffers {
    map: extern "C" fn(u32, isize, isize, GLbitfield) -> *mut u8,
    unmap: extern "C" fn(u32) -> u8,
    flush: extern "C" fn(u32, isize, isize),
    create: extern "C" fn(i32, *mut u32),
    is_buffer: extern "C" fn(u32) -> u8,
    data: extern "C" fn(u32, isize, *const u8, GLenum),
    storage: extern "C" fn(u32, isize, *const u8, GLbitfield),
    sub_data: extern "C" fn(u32, isize, isize, *const u8),
    read: extern "C" fn(u32, isize, isize, *mut u8),
    copy: extern "C" fn(u32, u32, isize, isize, isize),
    read_bound: extern "C" fn(GLenum, isize, isize, *mut u8),
    copy_bound: extern "C" fn(GLenum, GLenum, isize, isize, isize),
    map_all: extern "C" fn(u32, GLenum) -> *mut u8,
    param64: extern "C" fn(u32, GLenum, *mut i64),
    param: extern "C" fn(u32, GLenum, *mut i32),
}

pub const GL_MAP_READ_BIT: GLbitfield = 1;
pub const GL_MAP_WRITE_BIT: GLbitfield = 2;
pub const GL_MAP_FLUSH_EXPLICIT_BIT: GLbitfield = 0x10;
pub const GL_MAP_PERSISTENT_BIT: GLbitfield = 0x40;
pub const GL_MAP_COHERENT_BIT: GLbitfield = 0x80;
pub const GL_BUFFER_MAP_LENGTH: GLenum = 0x9120;
pub const GL_BUFFER_MAP_OFFSET: GLenum = 0x9121;
pub const GL_READ_ONLY: GLenum = 0x88B8;
pub const GL_WRITE_ONLY: GLenum = 0x88B9;
pub const GL_READ_WRITE: GLenum = 0x88BA;
pub const GL_BUFFER_ACCESS: GLenum = 0x88BB;
pub const GL_BUFFER_MAPPED: GLenum = 0x88BC;
pub const GL_DYNAMIC_STORAGE_BIT: GLbitfield = 0x0100;
pub const GL_BUFFER_IMMUTABLE_STORAGE: GLenum = 0x821f;
pub const GL_BUFFER_STORAGE_FLAGS: GLenum = 0x8220;
pub const GL_BUFFER_SIZE: GLenum = 0x8764;

impl NamedBuffers {
    pub fn load() -> Option<Self> {
        let handle = dl_open("/Libraries/libgl.so")?;
        unsafe {
            Some(Self {
                map: core::mem::transmute(dl_sym(&handle, "glMapNamedBufferRange")?),
                unmap: core::mem::transmute(dl_sym(&handle, "glUnmapNamedBuffer")?),
                flush: core::mem::transmute(dl_sym(&handle, "glFlushMappedNamedBufferRange")?),
                create: core::mem::transmute(dl_sym(&handle, "glCreateBuffers")?),
                is_buffer: core::mem::transmute(dl_sym(&handle, "glIsBuffer")?),
                data: core::mem::transmute(dl_sym(&handle, "glNamedBufferData")?),
                storage: core::mem::transmute(dl_sym(&handle, "glNamedBufferStorage")?),
                sub_data: core::mem::transmute(dl_sym(&handle, "glNamedBufferSubData")?),
                read: core::mem::transmute(dl_sym(&handle, "glGetNamedBufferSubData")?),
                copy: core::mem::transmute(dl_sym(&handle, "glCopyNamedBufferSubData")?),
                read_bound: core::mem::transmute(dl_sym(&handle, "glGetBufferSubData")?),
                copy_bound: core::mem::transmute(dl_sym(&handle, "glCopyBufferSubData")?),
                map_all: core::mem::transmute(dl_sym(&handle, "glMapNamedBuffer")?),
                param64: core::mem::transmute(dl_sym(&handle, "glGetNamedBufferParameteri64v")?),
                param: core::mem::transmute(dl_sym(&handle, "glGetNamedBufferParameteriv")?),
            })
        }
    }

    /// The pointer is null on error. Keep all access within the mapped range
    /// and flags. Unmapping, replacing storage or deleting the object ends its lifetime.
    pub fn map_range(&self, id: u32, offset: isize, length: isize, access: GLbitfield) -> *mut u8 {
        (self.map)(id, offset, length, access)
    }
    pub fn unmap(&self, id: u32) -> bool {
        (self.unmap)(id) != 0
    }
    pub fn flush(&self, id: u32, relative: isize, length: isize) {
        (self.flush)(id, relative, length);
    }
    pub fn create(&self, ids: &mut [u32]) {
        (self.create)(ids.len() as i32, ids.as_mut_ptr());
    }
    pub fn is_buffer(&self, id: u32) -> bool {
        (self.is_buffer)(id) != 0
    }
    pub fn data(&self, id: u32, data: &[u8], usage: GLenum) {
        (self.data)(id, data.len() as isize, data.as_ptr(), usage);
    }
    pub fn storage(&self, id: u32, data: &[u8], flags: GLbitfield) {
        (self.storage)(id, data.len() as isize, data.as_ptr(), flags);
    }
    pub fn update(&self, id: u32, offset: isize, data: &[u8]) {
        (self.sub_data)(id, offset, data.len() as isize, data.as_ptr());
    }
    pub fn read(&self, id: u32, offset: isize, dest: &mut [u8]) {
        (self.read)(id, offset, dest.len() as isize, dest.as_mut_ptr());
    }
    pub fn copy(&self, from: u32, to: u32, src: isize, dst: isize, size: isize) {
        (self.copy)(from, to, src, dst, size);
    }
    pub fn read_bound(&self, target: GLenum, offset: isize, dest: &mut [u8]) {
        (self.read_bound)(target, offset, dest.len() as isize, dest.as_mut_ptr());
    }
    pub fn copy_bound(&self, from: GLenum, to: GLenum, src: isize, dst: isize, size: isize) {
        (self.copy_bound)(from, to, src, dst, size);
    }
    /// Same lifetime as map_range. Access is GL_READ_ONLY, GL_WRITE_ONLY or GL_READ_WRITE.
    pub fn map_all(&self, id: u32, access: GLenum) -> *mut u8 {
        (self.map_all)(id, access)
    }
    pub fn parameter64(&self, id: u32, key: GLenum) -> i64 {
        let mut value = 0;
        (self.param64)(id, key, &mut value);
        value
    }
    pub fn parameter(&self, id: u32, key: GLenum) -> i32 {
        let mut value = 0;
        (self.param)(id, key, &mut value);
        value
    }
}
