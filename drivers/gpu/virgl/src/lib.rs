//! VirGL GPU driver (.drv) — translates generic drv_* calls into virgl
//! (Gallium3D) command buffers submitted via SYS_GPU_3D_SUBMIT.
//!
//! Loaded at runtime by libgl's drv_loader when the kernel reports
//! gpu_type = "virgl".
//!
//! Virgl command encoding follows the virglrenderer protocol:
//! each command is a u32 header word encoding (length << 16 | object << 8 | cmd),
//! followed by payload words.

#![no_std]

extern crate alloc;

#[path = "../../../../libs/libgpu/src/abi.rs"]
mod abi;
mod compose;
mod stored;
mod targets;
mod paths;
mod render_textures;
use targets::Target;

use alloc::vec::Vec;
use core::slice;

// ── Heap allocator ───────────────────────────────────────────────────────

libheap::dll_allocator!(libsyscall::sbrk, libsyscall::mmap, libsyscall::munmap);

// ── Virgl command IDs (VIRGL_CCMD_*) ────────────────────────────────────

const VIRGL_CCMD_NOP: u32                    = 0;
const VIRGL_CCMD_CREATE_OBJECT: u32          = 1;
const VIRGL_CCMD_BIND_OBJECT: u32            = 2;
const VIRGL_CCMD_DESTROY_OBJECT: u32         = 3;
const VIRGL_CCMD_SET_VIEWPORT_STATE: u32     = 4;
const VIRGL_CCMD_SET_FRAMEBUFFER_STATE: u32  = 5;
const VIRGL_CCMD_SET_VERTEX_BUFFERS: u32     = 6;
const VIRGL_CCMD_CLEAR: u32                  = 7;
const VIRGL_CCMD_DRAW_VBO: u32               = 8;
const VIRGL_CCMD_RESOURCE_INLINE_WRITE: u32  = 9;
const VIRGL_CCMD_SET_SAMPLER_VIEWS: u32      = 10;
const VIRGL_CCMD_SET_INDEX_BUFFER: u32       = 11;
const VIRGL_CCMD_SET_CONSTANT_BUFFER: u32    = 12;
const VIRGL_CCMD_SET_STENCIL_REF: u32        = 13;
const VIRGL_CCMD_SET_BLEND_COLOR: u32        = 14;
const VIRGL_CCMD_SET_SCISSOR_STATE: u32      = 15;
const VIRGL_CCMD_BLIT: u32                   = 16;
const VIRGL_CCMD_RESOURCE_COPY_REGION: u32   = 17;
const VIRGL_CCMD_BIND_SAMPLER_STATES: u32    = 18;
const VIRGL_CCMD_BEGIN_QUERY: u32            = 19;
const VIRGL_CCMD_END_QUERY: u32              = 20;
const VIRGL_CCMD_GET_QUERY_RESULT: u32       = 21;
const VIRGL_CCMD_SET_POLYGON_STIPPLE: u32    = 22;
const VIRGL_CCMD_SET_CLIP_STATE: u32         = 23;
const VIRGL_CCMD_SET_SAMPLE_MASK: u32        = 24;
const VIRGL_CCMD_SET_STREAMOUT_TARGETS: u32  = 25;
const VIRGL_CCMD_SET_RENDER_CONDITION: u32   = 26;
const VIRGL_CCMD_SET_UNIFORM_BUFFER: u32     = 27;
const VIRGL_CCMD_SET_SUB_CTX: u32            = 28;
const VIRGL_CCMD_CREATE_SUB_CTX: u32         = 29;
const VIRGL_CCMD_DESTROY_SUB_CTX: u32        = 30;
const VIRGL_CCMD_BIND_SHADER: u32            = 31;

// ── Virgl object types (VIRGL_OBJECT_*) ─────────────────────────────────

const VIRGL_OBJECT_BLEND: u32          = 1;
const VIRGL_OBJECT_RASTERIZER: u32     = 2;
const VIRGL_OBJECT_DSA: u32            = 3;
const VIRGL_OBJECT_SHADER: u32         = 4;
const VIRGL_OBJECT_VERTEX_ELEMENTS: u32 = 5;
const VIRGL_OBJECT_SAMPLER_VIEW: u32   = 6;
const VIRGL_OBJECT_SAMPLER_STATE: u32  = 7;
const VIRGL_OBJECT_SURFACE: u32        = 8;
const VIRGL_OBJECT_QUERY: u32          = 9;
const VIRGL_OBJECT_STREAMOUT_TARGET: u32 = 10;

// ── Gallium pipe constants ──────────────────────────────────────────────

const PIPE_SHADER_VERTEX: u32   = 0;
const PIPE_SHADER_FRAGMENT: u32 = 1;

const PIPE_PRIM_TRIANGLES: u32      = 4;
const PIPE_PRIM_TRIANGLE_STRIP: u32 = 5;
const PIPE_PRIM_TRIANGLE_FAN: u32   = 6;

// Gallium pipe/p_defines.h PIPE_CLEAR_* flags (bit positions):
//   bit 0 = PIPE_CLEAR_DEPTH    = 1
//   bit 1 = PIPE_CLEAR_STENCIL  = 2
//   bit 2 = PIPE_CLEAR_COLOR0   = 4  (used for single render target)
const PIPE_CLEAR_DEPTH: u32    = 1;
const PIPE_CLEAR_STENCIL: u32  = 2;
const PIPE_CLEAR_COLOR: u32    = 4;  // = PIPE_CLEAR_COLOR0

// Wire format IDs from virgl_hw.h (VIRGL_FORMAT_*). In particular
// FLOAT1..4 are consecutive, not the scaled integer formats 47..49.
const PIPE_FORMAT_B8G8R8A8_UNORM: u32 = 1;
const PIPE_FORMAT_S8_UINT_Z24_UNORM: u32 = 20;
const PIPE_FORMAT_R32G32B32A32_FLOAT: u32 = 31;
const PIPE_FORMAT_R32_FLOAT: u32       = 28;
const PIPE_FORMAT_R32G32_FLOAT: u32    = 29;
const PIPE_FORMAT_R32G32B32_FLOAT: u32 = 30;
const PIPE_FORMAT_Z32_FLOAT: u32      = 18;
const PIPE_FORMAT_R8_UNORM: u32 = 64;

// Pipe texture wrap modes
const PIPE_TEX_WRAP_CLAMP_TO_EDGE: u32 = 2;

// Virgl bind flags (VIRGL_BIND_*, NOT Gallium PIPE_BIND_*)
const VIRGL_BIND_DEPTH_STENCIL: u32   = 1 << 0;
const VIRGL_BIND_RENDER_TARGET: u32   = 1 << 1;
const VIRGL_BIND_SAMPLER_VIEW: u32    = 1 << 3;
const VIRGL_BIND_VERTEX_BUFFER: u32   = 1 << 4;
const VIRGL_BIND_INDEX_BUFFER: u32    = 1 << 5;
const VIRGL_BIND_CONSTANT_BUFFER: u32 = 1 << 6;

// Pipe texture target (enum pipe_texture_target)
const PIPE_BUFFER: u32       = 0;
const PIPE_TEXTURE_2D: u32   = 2;

// ── Attrib descriptor (matches drv_loader::DrvAttrib layout) ─────────────

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq)]
struct DrvAttrib {
    location: u32,
    components: u32,
    attr_type: u32,
    offset: u32,
    normalized: u32,
}

// ── Command buffer builder ───────────────────────────────────────────────

mod buffers;
mod commands;
mod samplers;
use commands::{CmdBuf, SUBMIT_WORDS, inline_write};

// ── Driver state ─────────────────────────────────────────────────────────

struct VirglState {
    cmd: CmdBuf,
    width: u32,
    height: u32,
    next_handle: u32,

    // Render target resources (created via virtio-gpu control plane)
    idle: targets::Pool,
    color_res_id: u32,
    color_format: u32,
    depth_res_id: u32,
    color_surface_handle: u32,
    depth_surface_handle: u32,

    // Blend/DSA/rasterizer objects
    blend_handle: u32,
    source_over: u32,
    premul_over: u32,
    paths: u32,
    image_fs: u32,
    radial_fs: u32,
    dsa_handle: u32,
    rast_handle: u32,
    /// The first word of that object.
    rast_flags: u32,

    // Vertex element object
    ve_handle: u32,
    ve_layout: Vec<DrvAttrib>,

    // Reusable vertex/index buffer resources
    vbo_res_id: u32,
    vbo_size: u32,
    ibo_res_id: u32,
    ibo_size: u32,
    /// Those of drv_upload_vbo and drv_upload_ibo.
    buffers: buffers::Buffers,

    // Current shader bindings
    programs: commands::Programs,
    current_vs: u32,
    current_fs: u32,

    // CPU-side constant buffer mirror: indexed by location*4 (vec4 slots).
    // Uploaded in one shot before each draw to avoid per-uniform overwrite.
    const_buf: Vec<f32>,
    const_buf_dirty: bool,

    // Texture resource cache: maps GL texture ID → virgl resource ID.
    tex_cache: Vec<samplers::Texture>,

    // Bit 0 selects linear minification, bit 1 linear magnification.
    sampler_states: [u32; 5],

    samplers: samplers::Bindings,
    /// Sampler states by their first word.
    wrapped_samplers: Vec<(u32, u32)>,
    /// Color and depth texture being drawn into, zeros for the main target.
    target: (u32, u32),

    // Shadow mapping state
    shadow_color_res_id: u32,
    shadow_color_surface_h: u32,
    shadow_depth_res_id: u32,
    shadow_depth_surface_h: u32,
    shadow_sampler_view_h: u32,
    shadow_sampler_state_h: u32,
    shadow_width: u32,
    shadow_height: u32,
    shadow_active: bool,
}

static mut STATE: Option<VirglState> = None;

fn state() -> &'static mut VirglState {
    unsafe { STATE.as_mut().unwrap() }
}

impl VirglState {
    fn alloc_handle(&mut self) -> u32 {
        let handle = self.next_handle;
        self.next_handle += 1;
        handle
    }
}

fn alloc_handle() -> u32 {
    state().alloc_handle()
}

// ── Exported drv_* API ───────────────────────────────────────────────────

#[unsafe(no_mangle)]
pub extern "C" fn drv_features_v1() -> u32 {
    abi::SOURCE_OVER | abi::TGSI_GRAPHICS | abi::TGSI_PROJECTION | abi::SHADER_PATHS_V1
}

// A loaded driver has one state object per process. Do not let a second
// owner replace live command buffers while another thread is painting.
static IN_USE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[unsafe(no_mangle)]
pub extern "C" fn drv_init(width: u32, height: u32) -> u32 {
    acquire_device(width, height, PIPE_FORMAT_B8G8R8A8_UNORM)
}

// libsyscall::serial_println! writes to the calling process's stdout.
// A compute client may own a framed stdio protocol, e.g. an MCP server.
// Report compute failures through the existing return values only.
macro_rules! graphics_log {
    ($format:expr, $($arg:tt)*) => {
        if $format != PIPE_FORMAT_R32_FLOAT {
            libsyscall::serial_println!($($arg)*);
        }
    };
}

/// Single-channel float render target. Use the kernel compute interface
/// for all packets, including implicit flushes at submission boundaries.
#[unsafe(no_mangle)]
pub extern "C" fn drv_init_compute(width: u32, height: u32) -> u32 {
    if libsyscall::gpu_compute_caps() & libsyscall::GPU_COMPUTE_FRAGMENT == 0 {
        return 0;
    }
    acquire_device(width, height, PIPE_FORMAT_R32_FLOAT)
}

fn acquire_device(width: u32, height: u32, color_format: u32) -> u32 {
    use core::sync::atomic::Ordering;
    if IN_USE.swap(true, Ordering::Acquire) {
        return 0;
    }
    let result = init_device(width, height, color_format);
    if result == 0 {
        IN_USE.store(false, Ordering::Release);
    }
    result
}

fn init_device(width: u32, height: u32, color_format: u32) -> u32 {
    let mut cmd = CmdBuf::new();
    if color_format == PIPE_FORMAT_R32_FLOAT {
        cmd.submitter = libsyscall::gpu_compute_submit;
    }
    let mut next_h = 1u32;
    let mut alloc_h = || { let h = next_h; next_h += 1; h };

    // ── Create render target resources via virtio-gpu control plane ──

    // Color buffer: PIPE_TEXTURE_2D, BGRA or R32F, RENDER_TARGET
    let color_res = libsyscall::gpu_3d_resource_create(
        PIPE_TEXTURE_2D, color_format,
        VIRGL_BIND_RENDER_TARGET | VIRGL_BIND_SAMPLER_VIEW,
        width, height,
    );
    graphics_log!(color_format, "[virgl] drv_init: color_res={}", color_res);
    if color_res == u32::MAX { return 0; }

    // Depth/stencil buffer: PIPE_TEXTURE_2D, Z24S8, DEPTH_STENCIL
    let depth_res = libsyscall::gpu_3d_resource_create(
        PIPE_TEXTURE_2D, PIPE_FORMAT_S8_UINT_Z24_UNORM,
        VIRGL_BIND_DEPTH_STENCIL,
        width, height,
    );
    graphics_log!(color_format, "[virgl] drv_init: depth_res={}", depth_res);
    if depth_res == u32::MAX {
        libsyscall::gpu_3d_resource_destroy(color_res);
        return 0;
    }

    // ── Sub-context (must be submitted before CREATE_OBJECT) ──
    cmd.push_cmd(VIRGL_CCMD_CREATE_SUB_CTX, 0, 1);
    cmd.push(1);
    cmd.push_cmd(VIRGL_CCMD_SET_SUB_CTX, 0, 1);
    cmd.push(1);
    if cmd.submit() != 0 {
        libsyscall::gpu_3d_resource_destroy(color_res);
        libsyscall::gpu_3d_resource_destroy(depth_res);
        return 0;
    }

    // ── Create surface objects (views on resources) ──
    let color_surf_h = alloc_h();
    cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
    cmd.push(color_surf_h);
    cmd.push(color_res);                // resource handle
    cmd.push(color_format);
    cmd.push(0);                        // level = 0
    cmd.push(0);                        // first_layer=0 | (last_layer=0 << 16)

    let depth_surf_h = alloc_h();
    cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
    cmd.push(depth_surf_h);
    cmd.push(depth_res);
    cmd.push(PIPE_FORMAT_S8_UINT_Z24_UNORM);
    cmd.push(0);
    cmd.push(0);

    // ── Set framebuffer state: 1 color buffer + depth ──
    cmd.push_cmd(VIRGL_CCMD_SET_FRAMEBUFFER_STATE, 0, 3);
    cmd.push(1);               // nr_cbufs = 1
    cmd.push(depth_surf_h);    // zsurf_handle
    cmd.push(color_surf_h);    // cbuf[0]

    // ── Create default blend (no blending, colormask=RGBA) ──
    let blend_handle = alloc_h();
    cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_BLEND, 11);
    cmd.push(blend_handle);
    cmd.push(0); // S0
    cmd.push(0); // S1
    cmd.push(0x0F << 27); // S2[0]: colormask RGBA
    for _ in 1..8 { cmd.push(0); }

    // ── Create default DSA (depth test disabled) ──
    let dsa_handle = alloc_h();
    cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_DSA, 5);
    cmd.push(dsa_handle);
    cmd.push(0); cmd.push(0); cmd.push(0); cmd.push(0);

    // ── Create default rasterizer ──
    let rast_handle = alloc_h();
    cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_RASTERIZER, 9);
    cmd.push(rast_handle);
    cmd.push(0x00000002); // depth_clip=1
    cmd.push(0);          // point_size
    cmd.push(0);          // sprite_coord_enable
    cmd.push(0);          // S3
    cmd.push(0x3F800000); // line_width = 1.0f
    cmd.push(0); cmd.push(0); cmd.push(0); // offset

    // Resources currently use a single mip level. Keep all four min/mag
    // filter combinations resident so an atlas can request NEAREST.
    let mut sampler_states = [0; 5];
    for (flags, handle) in sampler_states.iter_mut().enumerate() {
        *handle = alloc_h();
        // Dedicated linear clamp sampler for 2D images. Repeating the
        // opposite border would leak unrelated colours into the edges.
        let wrap = if flags == 4 { 2 | (2 << 3) } else { 0 };
        let flags = flags.min(3);
        let min = flags as u32 & 1;
        let mag = flags as u32 >> 1;
        cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SAMPLER_STATE, 9);
        cmd.push(*handle);
        cmd.push(wrap | (min << 9) | (2 << 11) | (mag << 13));
        cmd.push_f32(0.0);
        cmd.push_f32(-1000.0);
        cmd.push_f32(1000.0);
        for _ in 0..4 { cmd.push(0); }
    }

    // ── Bind state objects ──
    cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_BLEND, 1);
    cmd.push(blend_handle);
    cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_DSA, 1);
    cmd.push(dsa_handle);
    cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_RASTERIZER, 1);
    cmd.push(rast_handle);

    // ── Set viewport ──
    cmd.push_cmd(VIRGL_CCMD_SET_VIEWPORT_STATE, 0, 7);
    cmd.push(0);
    let half_w = width as f32 / 2.0;
    let half_h = height as f32 / 2.0;
    cmd.push_f32(half_w);
    cmd.push_f32(-half_h);
    cmd.push_f32(0.5);
    cmd.push_f32(half_w);
    cmd.push_f32(half_h);
    cmd.push_f32(0.5);

    let result = cmd.submit();
    if result != 0 {
        cmd.destroy_subcontext(1);
        libsyscall::gpu_3d_resource_destroy(color_res);
        libsyscall::gpu_3d_resource_destroy(depth_res);
        return 0;
    }

    unsafe {
        STATE = Some(VirglState {
            cmd,
            width,
            height,
            next_handle: next_h,
            idle: targets::Pool::default(),
            color_res_id: color_res,
            color_format,
            depth_res_id: depth_res,
            color_surface_handle: color_surf_h,
            depth_surface_handle: depth_surf_h,
            blend_handle,
            source_over: 0,
            premul_over: 0,
            paths: 0,
            image_fs: 0,
            radial_fs: 0,
            dsa_handle,
            rast_handle,
            rast_flags: 2,
            ve_handle: 0,
            ve_layout: Vec::new(),
            vbo_res_id: 0,
            vbo_size: 0,
            ibo_res_id: 0,
            ibo_size: 0,
            buffers: buffers::Buffers::default(),
            programs: commands::Programs::default(),
            current_vs: 0,
            current_fs: 0,
            const_buf: Vec::new(),
            const_buf_dirty: false,
            tex_cache: Vec::new(),
            sampler_states,
            samplers: samplers::Bindings::default(),
            wrapped_samplers: Vec::new(),
            target: (0, 0),
            shadow_color_res_id: 0,
            shadow_color_surface_h: 0,
            shadow_depth_res_id: 0,
            shadow_depth_surface_h: 0,
            shadow_sampler_view_h: 0,
            shadow_sampler_state_h: 0,
            shadow_width: 0,
            shadow_height: 0,
            shadow_active: false,
        });
    }

    1 // success
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_deinit() {
    unsafe {
        if let Some(ref mut s) = STATE {
            // Destroy objects
            s.samplers.detach(&mut s.cmd, s.shadow_sampler_view_h);
            for texture in &s.tex_cache {
                if texture.id != 0 {
                    texture.release(&mut s.cmd, &mut s.samplers);
                }
            }
            if s.source_over != 0 {
                s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_BLEND, 1);
                s.cmd.push(s.source_over);
            }
            if s.premul_over != 0 {
                s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_BLEND, 1);
                s.cmd.push(s.premul_over);
            }
            s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_RASTERIZER, 1);
            s.cmd.push(s.rast_handle);
            s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_DSA, 1);
            s.cmd.push(s.dsa_handle);
            s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_BLEND, 1);
            s.cmd.push(s.blend_handle);
            // A later owner in the same process can reuse subcontext 1
            // only after unbinding and releasing the previous objects.
            if !s.cmd.destroy_subcontext(1) {
                // A failed teardown leaves host ownership unknown. Keep
                // the module busy and let process exit free the context.
                graphics_log!(s.color_format, "[virgl] subcontext teardown failed");
                STATE = None;
                return;
            }
            for target in s.idle.entries() {
                libsyscall::gpu_3d_resource_destroy(target.color);
                libsyscall::gpu_3d_resource_destroy(target.depth);
            }
            for id in [s.vbo_res_id, s.ibo_res_id, s.color_res_id, s.depth_res_id,
                       s.shadow_color_res_id, s.shadow_depth_res_id] {
                if id != 0 && id != u32::MAX {
                    libsyscall::gpu_3d_resource_destroy(id);
                }
            }
            s.buffers.destroy_idle();
            for texture in &s.tex_cache {
                libsyscall::gpu_3d_resource_destroy(texture.resource);
            }
        }
        STATE = None;
    }
    IN_USE.store(false, core::sync::atomic::Ordering::Release);
}

/// Resize the virgl render target to new dimensions.
///
/// Keep the old attachments alive until the replacement framebuffer
/// has been bound. Do not lose the old target on allocation failure.
#[unsafe(no_mangle)]
pub extern "C" fn drv_resize(width: u32, height: u32) -> u32 {
    if width == 0 || height == 0 { return 0; }
    let s = state();
    if s.width == width && s.height == height { return 1; }

    if s.shadow_active || s.cmd.submit() != 0 {
        return 0;
    }
    // A failure below leaves the old main target bound, never a texture.
    if s.target != (0, 0) { render_textures::bind_main(s); }
    let previous = Target {
        width: s.width, height: s.height, color: s.color_res_id, depth: s.depth_res_id,
        color_view: s.color_surface_handle, depth_view: s.depth_surface_handle,
    };
    let cached = s.idle.take(width, height);
    let next = match cached {
        Some(target) => target,
        None => {
            let Some(target) = allocate_target(s, width, height) else { return 0 };
            target
        }
    };
    bind_target(&mut s.cmd, next);
    let retained = s.color_format == PIPE_FORMAT_R32_FLOAT && s.idle.retain(previous);
    if !retained {
        for handle in [previous.color_view, previous.depth_view] {
            s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SURFACE, 1);
            s.cmd.push(handle);
        }
    }
    // A cached switch can ride with the next draw. Neither resource changes
    // ownership on the control queue, and readback checks the batch result.
    if cached.is_none() || !retained {
        if s.cmd.submit() != 0 {
            // A partial submit may still reference either target. Retire
            // both at context teardown, never release an in-flight buffer.
            if retained { s.idle.take(previous.width, previous.height); }
            graphics_log!(s.color_format, "[virgl] drv_resize: submit failed");
            return 0;
        }
        if !retained {
            libsyscall::gpu_3d_resource_destroy(previous.color);
            libsyscall::gpu_3d_resource_destroy(previous.depth);
        }
    }
    s.color_res_id = next.color;
    s.depth_res_id = next.depth;
    s.color_surface_handle = next.color_view;
    s.depth_surface_handle = next.depth_view;
    s.width = width;
    s.height = height;
    1
}

fn allocate_target(s: &mut VirglState, width: u32, height: u32) -> Option<Target> {
    // Create new color buffer resource
    let color_res = libsyscall::gpu_3d_resource_create(
        PIPE_TEXTURE_2D, s.color_format,
        VIRGL_BIND_RENDER_TARGET | VIRGL_BIND_SAMPLER_VIEW,
        width, height,
    );
    if color_res == u32::MAX {
        graphics_log!(s.color_format, "[virgl] drv_resize: color_res failed");
        return None;
    }

    // Create new depth/stencil resource
    let depth_res = libsyscall::gpu_3d_resource_create(
        PIPE_TEXTURE_2D, PIPE_FORMAT_S8_UINT_Z24_UNORM,
        VIRGL_BIND_DEPTH_STENCIL,
        width, height,
    );
    if depth_res == u32::MAX {
        graphics_log!(s.color_format, "[virgl] drv_resize: depth_res failed");
        libsyscall::gpu_3d_resource_destroy(color_res);
        return None;
    }

    // Create new surface objects
    let color_surf_h = s.alloc_handle();
    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
    s.cmd.push(color_surf_h);
    s.cmd.push(color_res);
    s.cmd.push(s.color_format);
    s.cmd.push(0);
    s.cmd.push(0);

    let depth_surf_h = s.alloc_handle();
    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
    s.cmd.push(depth_surf_h);
    s.cmd.push(depth_res);
    s.cmd.push(PIPE_FORMAT_S8_UINT_Z24_UNORM);
    s.cmd.push(0);
    s.cmd.push(0);

    Some(Target {
        width, height, color: color_res, depth: depth_res,
        color_view: color_surf_h, depth_view: depth_surf_h,
    })
}

fn bind_target(cmd: &mut CmdBuf, target: Target) {
    let Target { width, height, depth_view: depth_surf_h, color_view: color_surf_h, .. } = target;
    // Rebind framebuffer
    cmd.push_cmd(VIRGL_CCMD_SET_FRAMEBUFFER_STATE, 0, 3);
    cmd.push(1);               // nr_cbufs = 1
    cmd.push(depth_surf_h);
    cmd.push(color_surf_h);

    // Update viewport to new dimensions
    let half_w = width as f32 / 2.0;
    let half_h = height as f32 / 2.0;
    cmd.push_cmd(VIRGL_CCMD_SET_VIEWPORT_STATE, 0, 7);
    cmd.push(0);
    cmd.push_f32(half_w);
    // Keep the same top-left origin as drv_init and drv_set_viewport.
    cmd.push_f32(-half_h);
    cmd.push_f32(0.5);
    cmd.push_f32(half_w);
    cmd.push_f32(half_h);
    cmd.push_f32(0.5);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_create_surface(format: u32, _flags: u32, _width: u32, _height: u32) -> u32 {
    let _ = format;
    alloc_handle()
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_destroy_surface(_sid: u32) {
    // virgl surfaces are managed by host
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_surface_upload(sid: u32, data: *const u8, len: u32, width: u32, height: u32) -> u32 {
    if data.is_null() { return u32::MAX; }
    let s = state();
    // Only a complete, aligned compute input is eligible. Keep the
    // existing driver ABI for arbitrary surfaces and partial updates.
    if s.color_format == PIPE_FORMAT_R32_FLOAT && len <= commands::INLINE_INPUT_BYTES
        && len % 4 == 0 && data.cast::<u32>().is_aligned()
        && s.tex_cache.iter().any(|t| t.resource == sid
            && t.format == PIPE_FORMAT_R32G32B32A32_FLOAT
            && t.width == width && t.height == height)
    {
        let words = unsafe { slice::from_raw_parts(data.cast::<u32>(), len as usize / 4) };
        return if commands::inline_input(&mut s.cmd, sid, words, width, height) { 0 } else { u32::MAX };
    }
    // Order bulk DMA after any queued inline updates to this surface.
    if s.cmd.submit() != 0 { return u32::MAX; }
    libsyscall::gpu_3d_surface_dma(sid, unsafe { slice::from_raw_parts(data, len as usize) }, width, height)
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_surface_download(sid: u32, data: *mut u8, len: u32, width: u32, height: u32) -> u32 {
    // Order bulk DMA after any queued inline updates to this surface.
    if data.is_null() || state().cmd.submit() != 0 {
        return u32::MAX;
    }
    libsyscall::gpu_3d_surface_dma_read(sid, unsafe { slice::from_raw_parts_mut(data, len as usize) }, width, height)
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_create_shader(shader_type: u32, _version: u32, text: *const u8, len: u32) -> u32 {
    if text.is_null() || len == 0 || len as usize >= (SUBMIT_WORDS - 6) * 4 {
        return 0;
    }
    let s = state();
    let handle = s.alloc_handle();

    let pipe_type = if shader_type == 0 { PIPE_SHADER_VERTEX } else { PIPE_SHADER_FRAGMENT };
    let text_bytes = unsafe { slice::from_raw_parts(text, len as usize) };

    // Virgl shader protocol (TGSI text, num_so=0):
    //   HDR_SIZE(0) = 5 (no SO strides when num_so=0)
    //   [0] handle
    //   [1] type (PIPE_SHADER_VERTEX/FRAGMENT)
    //   [2] offlen = byte length of TGSI text (bit 31=0 for first/only packet)
    //   [3] num_tokens = token array size for tgsi_text_translate
    //   [4] num_so_outputs = 0
    //   [5..] TGSI text packed into u32 words (null-terminated!)
    //
    // Constraints:
    //   - pkt_length (text dwords) = payload_len - HDR_SIZE = must == (offlen+3)/4
    //   - Last 4 bytes of text must contain a '\0' (vrend_shader_assign_tgsi check)
    //   - num_tokens > 0: size of token array for tgsi_text_translate output

    // Ensure null termination: add a NUL byte to text length
    let text_len_with_nul = len + 1;
    let text_words = ((text_len_with_nul as usize) + 3) / 4;
    // num_tokens: estimated token count for tgsi_text_translate output buffer
    // Conservative estimate: ~2 tokens per TGSI instruction line
    let num_tokens = (text_words as u32).max(256);
    let payload_len = 5 + text_words as u32;

    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SHADER, payload_len);
    s.cmd.push(handle);
    s.cmd.push(pipe_type);
    s.cmd.push(text_len_with_nul);  // offlen = byte length including NUL
    s.cmd.push(num_tokens);         // num_tokens = output token array size
    s.cmd.push(0);                  // num_so_outputs = 0

    // Pack text bytes into u32 words (little-endian, zero-padded → null terminated)
    for i in 0..text_words {
        let base = i * 4;
        let mut word = 0u32;
        for j in 0..4 {
            if base + j < text_bytes.len() {
                word |= (text_bytes[base + j] as u32) << (j * 8);
            }
        }
        s.cmd.push(word);
    }
    if s.cmd.submit() == 0 { handle } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_destroy_shader(shid: u32) {
    let s = state();
    s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SHADER, 1);
    s.cmd.push(shid);
    s.cmd.flush();
    s.programs.remove_shader(shid);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_link_program(vs_id: u32, ps_id: u32, _flags: u32) -> u32 {
    state().programs.link(vs_id, ps_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_use_program(program_id: u32) {
    let s = state();
    let Some((vs_id, ps_id)) = s.programs.shaders(program_id) else { return; };

    if vs_id != s.current_vs {
        s.cmd.push_cmd(VIRGL_CCMD_BIND_SHADER, 0, 2);
        s.cmd.push(vs_id);
        s.cmd.push(PIPE_SHADER_VERTEX);
        s.current_vs = vs_id;
    }
    if ps_id != s.current_fs {
        s.cmd.push_cmd(VIRGL_CCMD_BIND_SHADER, 0, 2);
        s.cmd.push(ps_id);
        s.cmd.push(PIPE_SHADER_FRAGMENT);
        s.current_fs = ps_id;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_viewport(x: u32, y: u32, w: u32, h: u32) {
    let s = state();
    let half_w = w as f32 / 2.0;
    let half_h = h as f32 / 2.0;

    s.cmd.push_cmd(VIRGL_CCMD_SET_VIEWPORT_STATE, 0, 7);
    s.cmd.push(0); // start_slot
    s.cmd.push_f32(half_w);
    s.cmd.push_f32(-half_h);
    s.cmd.push_f32(0.5);
    s.cmd.push_f32(x as f32 + half_w);
    s.cmd.push_f32(y as f32 + half_h);
    s.cmd.push_f32(0.5);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_blend(enable: u32, src_factor: u32, dst_factor: u32) {
    set_blend(enable, src_factor, dst_factor, src_factor, dst_factor);
}

/// The separate blend API takes GLES enums, unlike the legacy pipe entry.
#[unsafe(no_mangle)]
pub extern "C" fn drv_set_blend_separate(
    enable: u32, src: u32, dst: u32, src_alpha: u32, dst_alpha: u32,
) {
    fn pipe_factor(gl: u32) -> u32 {
        match gl {
            1 => 1,
            0x300 => 2,    // SRC_COLOR
            0x301 => 0x12,
            0x302 => 3,    // SRC_ALPHA
            0x303 => 0x13,
            0x304 => 5,    // DST_ALPHA
            0x305 => 0x15,
            0x306 => 4,    // DST_COLOR
            0x307 => 0x14,
            _ => 0x11,     // ZERO
        }
    }
    set_blend(enable, pipe_factor(src), pipe_factor(dst),
              pipe_factor(src_alpha), pipe_factor(dst_alpha));
}

fn set_blend(enable: u32, src_factor: u32, dst_factor: u32, src_alpha: u32, dst_alpha: u32) {
    let s = state();

    // Destroy old blend, create new
    s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_BLEND, 1);
    s.cmd.push(s.blend_handle);

    let new_handle = s.alloc_handle();
    // Blend: handle(1) + S0(1) + S1(1) + S2[0..7](8) = 11 words
    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_BLEND, 11);
    s.cmd.push(new_handle);
    s.cmd.push(0); // S0: independent_blend=0
    s.cmd.push(0); // S1: logicop_func=0
    // S2[0]: RT0 — colormask at bits 27:30, blend state at lower bits
    if enable != 0 {
        // S2 per-RT: blend_enable[0] | rgb_func[3:1] | rgb_src[8:4] | rgb_dst[13:9]
        //            | alpha_func[16:14] | alpha_src[21:17] | alpha_dst[26:22] | colormask[30:27]
        // Gallium PIPE_BLEND_ADD = 0 for both RGB and alpha.
        let rt0 = 1 // blend_enable
            | (src_factor << 4)
            | (dst_factor << 9)
            | (src_alpha << 17)
            | (dst_alpha << 22)
            | (0x0F << 27); // colormask RGBA
        s.cmd.push(rt0);
    } else {
        s.cmd.push(0x0F << 27); // just colormask RGBA, no blend
    }
    // S2[1..7]: disabled
    for _ in 1..8 {
        s.cmd.push(0);
    }

    s.cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_BLEND, 1);
    s.cmd.push(new_handle);

    s.blend_handle = new_handle;
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_depth_test(enable: u32, func: u32) {
    let s = state();

    s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_DSA, 1);
    s.cmd.push(s.dsa_handle);

    let new_handle = s.alloc_handle();
    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_DSA, 5);
    s.cmd.push(new_handle);
    if enable != 0 {
        // S0: depth_enabled=1, writemask unless the mode is 2, func
        let s0 = 1 | (((enable != 2) as u32) << 1) | (func << 2);
        s.cmd.push(s0);
    } else {
        s.cmd.push(0);
    }
    s.cmd.push(0); // stencil[0]
    s.cmd.push(0); // stencil[1]
    s.cmd.push(0); // alpha ref

    s.cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_DSA, 1);
    s.cmd.push(new_handle);

    s.dsa_handle = new_handle;
}

/// Leave out faces, given as GL_FRONT, GL_BACK, both or 0 for none.
#[unsafe(no_mangle)]
pub extern "C" fn drv_set_cull_v1(faces: u32, front: u32) {
    let s = state();
    let hidden = match faces {
        0x404 => 1u32,
        0x405 => 2,
        0x408 => 3,
        _ => 0,
    };
    // Bit 15 is "against the clock", as OpenGL means it: the renderer on the
    // host takes the turned viewport into account.
    let flags = 2 | hidden << 8 | ((front != 0x900 && hidden != 0) as u32) << 15;
    if flags == s.rast_flags {
        return;
    }
    let new_handle = s.alloc_handle();
    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_RASTERIZER, 9);
    s.cmd.push(new_handle);
    s.cmd.push(flags);
    for _ in 0..3 { s.cmd.push(0); }
    s.cmd.push_f32(1.0); // line width
    for _ in 0..3 { s.cmd.push(0); }
    s.cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_RASTERIZER, 1);
    s.cmd.push(new_handle);
    s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_RASTERIZER, 1);
    s.cmd.push(s.rast_handle);
    (s.rast_handle, s.rast_flags) = (new_handle, flags);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_clear(flags: u32, r: f32, g: f32, b: f32, a: f32, depth: f32) {
    let s = state();

    // `flags` is the raw GL clear bitfield:
    // GL_DEPTH_BUFFER_BIT   = 0x0100
    // GL_STENCIL_BUFFER_BIT = 0x0400
    // GL_COLOR_BUFFER_BIT   = 0x4000
    let mut pipe_flags = 0u32;
    if flags & 0x4000 != 0 { pipe_flags |= PIPE_CLEAR_COLOR; }
    if flags & 0x0100 != 0 { pipe_flags |= PIPE_CLEAR_DEPTH; }
    if flags & 0x0400 != 0 { pipe_flags |= PIPE_CLEAR_STENCIL; }

    // CLEAR: buffers, color[4], depth, stencil
    s.cmd.push_cmd(VIRGL_CCMD_CLEAR, 0, 8);
    s.cmd.push(pipe_flags);
    s.cmd.push_f32(r);
    s.cmd.push_f32(g);
    s.cmd.push_f32(b);
    s.cmd.push_f32(a);
    // Virgl CLEAR expects depth as f64 (two u32 words, little-endian)
    let depth_bits = (depth as f64).to_bits();
    s.cmd.push((depth_bits & 0xFFFF_FFFF) as u32);       // depth lo
    s.cmd.push(((depth_bits >> 32) & 0xFFFF_FFFF) as u32); // depth hi
    s.cmd.push(0);         // stencil
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_uniform_f32(location: i32, count: u32, values: *const f32) {
    let s = state();
    let vals = unsafe { slice::from_raw_parts(values, (count * 4) as usize) };

    // Write into the CPU-side mirror at the correct location offset.
    // The full buffer is uploaded once before the draw call.
    let start = (location as usize) * 4;
    let end = start + vals.len();
    if s.const_buf.len() < end {
        // Even a new all-zero range needs a matching GPU buffer allocation.
        s.const_buf.resize(end, 0.0);
    } else if s.const_buf[start..end].iter().zip(vals).all(|(a, b)| a.to_bits() == b.to_bits()) {
        return;
    }
    s.const_buf[start..end].copy_from_slice(vals);
    s.const_buf_dirty = true;
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_set_uniform_mat4(location: i32, values: *const f32) {
    // A mat4 = 4 vec4 registers = 16 floats
    drv_set_uniform_f32(location, 4, values);
}

/// Keep the previous buffer usable if the device cannot grow it.
/// Callers must have submitted any pending draw referencing the old ID.
fn ensure_buffer(id: &mut u32, capacity: &mut u32, bind: u32, size: u32) -> bool {
    if size == 0 { return false; }
    if *id != 0 && *capacity >= size { return true; }
    let fresh = libsyscall::gpu_3d_resource_create(
        PIPE_BUFFER, PIPE_FORMAT_R8_UNORM, bind, size, 1,
    );
    if fresh == u32::MAX || fresh == 0 { return false; }
    if *id != 0 {
        libsyscall::gpu_3d_resource_destroy(*id);
    }
    *id = fresh;
    *capacity = size;
    true
}

fn ensure_vbo(s: &mut VirglState, size: u32) -> bool {
    if s.vbo_res_id != 0 && size > s.vbo_size && !s.cmd.flush() { return false; }
    ensure_buffer(&mut s.vbo_res_id, &mut s.vbo_size, VIRGL_BIND_VERTEX_BUFFER, size)
}

fn ensure_ibo(s: &mut VirglState, size: u32) -> bool {
    if s.ibo_res_id != 0 && size > s.ibo_size && !s.cmd.flush() { return false; }
    ensure_buffer(&mut s.ibo_res_id, &mut s.ibo_size, VIRGL_BIND_INDEX_BUFFER, size)
}

/// Upload the CPU-side constant buffer mirror to both VS and FS if dirty.
fn flush_const_buf(s: &mut VirglState) {
    if !s.const_buf_dirty || s.const_buf.is_empty() {
        return;
    }
    let data_len = s.const_buf.len() as u32;
    for &shader_type in &[PIPE_SHADER_VERTEX, PIPE_SHADER_FRAGMENT] {
        s.cmd.push_cmd(VIRGL_CCMD_SET_CONSTANT_BUFFER, 0, 2 + data_len);
        s.cmd.push(shader_type);
        s.cmd.push(0); // ubuf index 0
        for &v in &s.const_buf {
            s.cmd.push_f32(v);
        }
    }
    s.const_buf_dirty = false;
}

/// Create/update vertex elements object from attrib descriptors.
fn setup_vertex_elements(s: &mut VirglState, attribs: &[DrvAttrib]) {
    let n = attribs.len() as u32;
    if s.ve_handle != 0 && s.ve_layout.as_slice() == attribs {
        return;
    }
    if s.ve_handle != 0 {
        s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_VERTEX_ELEMENTS, 1);
        s.cmd.push(s.ve_handle);
    }
    let handle = s.next_handle;
    s.next_handle += 1;
    // Payload: handle + 4 dwords per element
    s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_VERTEX_ELEMENTS, 1 + n * 4);
    s.cmd.push(handle);
    for attr in attribs {
        let fmt = match attr.components {
            1 => PIPE_FORMAT_R32_FLOAT,
            2 => PIPE_FORMAT_R32G32_FLOAT,
            3 => PIPE_FORMAT_R32G32B32_FLOAT,
            _ => PIPE_FORMAT_R32G32B32A32_FLOAT,
        };
        s.cmd.push(attr.offset);  // src_offset
        s.cmd.push(0);            // instance_divisor
        s.cmd.push(0);            // vertex_buffer_index
        s.cmd.push(fmt);          // src_format based on component count
    }
    s.ve_handle = handle;
    s.ve_layout.clear();
    s.ve_layout.extend_from_slice(attribs);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_arrays(
    mode: u32, first: u32, count: u32,
    vertex_data: *const u8, vertex_stride: u32,
    attribs: *const DrvAttrib, num_attribs: u32,
) {
    if vertex_data.is_null() || count == 0 || num_attribs == 0 {
        return;
    }
    let vdata_len = (count * vertex_stride) as usize;
    let vdata = unsafe { slice::from_raw_parts(vertex_data, vdata_len) };
    let attrs = unsafe { slice::from_raw_parts(attribs, num_attribs as usize) };
    let s = state();

    flush_const_buf(s);

    // 1. Create/reuse VBO resource and upload vertex data via chunked inline_write
    if !ensure_vbo(s, vdata_len as u32) { return; }
    if !inline_write(&mut s.cmd, s.vbo_res_id, vdata) { return; }

    // Bind state and draw after the inline upload in the same stream.
    setup_vertex_elements(s, attrs);

    s.cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_VERTEX_ELEMENTS, 1);
    s.cmd.push(s.ve_handle);

    s.cmd.push_cmd(VIRGL_CCMD_SET_VERTEX_BUFFERS, 0, 3);
    s.cmd.push(vertex_stride);
    s.cmd.push(0);
    s.cmd.push(s.vbo_res_id);

    s.cmd.push_cmd(VIRGL_CCMD_DRAW_VBO, 0, 12);
    s.cmd.push(0);
    s.cmd.push(count);
    s.cmd.push(mode);
    s.cmd.push(0);              // indexed = false
    s.cmd.push(1);              // instance_count
    s.cmd.push(0);              // index_bias
    s.cmd.push(0);              // start_instance
    s.cmd.push(0);              // primitive_restart
    s.cmd.push(0);              // restart_index
    s.cmd.push(0);              // min_index
    s.cmd.push(count - 1);     // max_index
    s.cmd.push(0);              // cso
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_elements(
    mode: u32, count: u32, index_type: u32,
    index_data: *const u8,
    vertex_data: *const u8, vertex_stride: u32,
    attribs: *const DrvAttrib, num_attribs: u32,
) {
    if vertex_data.is_null() || index_data.is_null() || count == 0 || num_attribs == 0 {
        return;
    }
    let attrs = unsafe { slice::from_raw_parts(attribs, num_attribs as usize) };
    let s = state();

    flush_const_buf(s);

    // Index element size from GL type
    let index_size = match index_type {
        0x1401 /* GL_UNSIGNED_BYTE */ => 1u32,
        0x1403 /* GL_UNSIGNED_SHORT */ => 2,
        0x1405 /* GL_UNSIGNED_INT */ => 4,
        _ => 2,
    };
    let index_data_len = count * index_size;
    let idata = unsafe { slice::from_raw_parts(index_data, index_data_len as usize) };

    // Find max index to determine vertex data extent
    let mut max_idx = 0u32;
    for i in 0..count as usize {
        let idx = match index_size {
            1 => idata[i] as u32,
            2 => u16::from_le_bytes([idata[i*2], idata[i*2+1]]) as u32,
            4 => u32::from_le_bytes([idata[i*4], idata[i*4+1], idata[i*4+2], idata[i*4+3]]),
            _ => 0,
        };
        if idx > max_idx { max_idx = idx; }
    }
    let vbo_bytes = (max_idx + 1) * vertex_stride;
    let vdata = unsafe { slice::from_raw_parts(vertex_data, vbo_bytes as usize) };

    // 1-2. Upload vertex + index data via chunked inline_write
    if !ensure_vbo(s, vbo_bytes) { return; }
    if !inline_write(&mut s.cmd, s.vbo_res_id, vdata) { return; }

    if !ensure_ibo(s, index_data_len) { return; }
    if !inline_write(&mut s.cmd, s.ibo_res_id, idata) { return; }

    draw_indexed(s, mode, count, max_idx, s.vbo_res_id, vertex_stride, s.ibo_res_id,
        index_size, 0, attrs);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_indexed_vbo(
    mode: u32, count: u32, max_idx: u32, vbo: u32, stride: u32, ibo: u32,
    index_size: u32, offset: u32, attribs: *const DrvAttrib, num_attribs: u32,
) {
    if count == 0 || vbo == 0 || ibo == 0 || attribs.is_null() || num_attribs == 0 {
        return;
    }
    let attrs = unsafe { slice::from_raw_parts(attribs, num_attribs as usize) };
    let s = state();
    flush_const_buf(s);
    draw_indexed(s, mode, count, max_idx, vbo, stride, ibo, index_size, offset, attrs);
}

fn draw_indexed(
    s: &mut VirglState, mode: u32, count: u32, max_idx: u32, vbo: u32, vertex_stride: u32,
    ibo: u32, index_size: u32, offset: u32, attrs: &[DrvAttrib],
) {
    // 3-6. Bind state + draw (single submit)
    setup_vertex_elements(s, attrs);
    s.cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_VERTEX_ELEMENTS, 1);
    s.cmd.push(s.ve_handle);

    s.cmd.push_cmd(VIRGL_CCMD_SET_VERTEX_BUFFERS, 0, 3);
    s.cmd.push(vertex_stride);
    s.cmd.push(0);
    s.cmd.push(vbo);

    s.cmd.push_cmd(VIRGL_CCMD_SET_INDEX_BUFFER, 0, 3);
    s.cmd.push(ibo);
    s.cmd.push(index_size);
    s.cmd.push(offset);

    s.cmd.push_cmd(VIRGL_CCMD_DRAW_VBO, 0, 12);
    s.cmd.push(0);
    s.cmd.push(count);
    s.cmd.push(mode);
    s.cmd.push(1);              // indexed = true
    s.cmd.push(1);              // instance_count
    s.cmd.push(0);              // index_bias
    s.cmd.push(0);              // start_instance
    s.cmd.push(0);              // primitive_restart
    s.cmd.push(0);              // restart_index
    s.cmd.push(0);              // min_index
    s.cmd.push(max_idx);        // max_index
    s.cmd.push(0);              // cso
}

// ── Persistent VBO (upload once, draw many) ─────────────────────────────

/// Upload vertex data to a persistent GPU resource.
/// Returns the virgl resource ID, or 0 on failure.
#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_vbo(data: *const u8, len: u32, _stride: u32) -> u32 {
    upload_static_buffer(data, len, VIRGL_BIND_VERTEX_BUFFER)
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_ibo(data: *const u8, len: u32, _stride: u32) -> u32 {
    upload_static_buffer(data, len, VIRGL_BIND_INDEX_BUFFER)
}

fn upload_static_buffer(data: *const u8, len: u32, bind: u32) -> u32 {
    if data.is_null() || len == 0 { return 0; }
    let bytes = unsafe { slice::from_raw_parts(data, len as usize) };
    let s = state();
    s.buffers.upload(&mut s.cmd, bytes, bind)
}

/// Draw using a persistent VBO (no re-upload).
#[unsafe(no_mangle)]
pub extern "C" fn drv_draw_vbo(
    mode: u32, first: u32, count: u32,
    gpu_res_id: u32, vertex_stride: u32,
    attribs: *const DrvAttrib, num_attribs: u32,
) {
    if count == 0 || num_attribs == 0 || gpu_res_id == 0 { return; }
    let attrs = unsafe { slice::from_raw_parts(attribs, num_attribs as usize) };
    let s = state();

    flush_const_buf(s);

    // Vertex elements
    setup_vertex_elements(s, attrs);
    s.cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_VERTEX_ELEMENTS, 1);
    s.cmd.push(s.ve_handle);

    // Bind the persistent VBO directly
    s.cmd.push_cmd(VIRGL_CCMD_SET_VERTEX_BUFFERS, 0, 3);
    s.cmd.push(vertex_stride);
    s.cmd.push(0);
    s.cmd.push(gpu_res_id);

    // Draw
    s.cmd.push_cmd(VIRGL_CCMD_DRAW_VBO, 0, 12);
    s.cmd.push(first);
    s.cmd.push(count);
    s.cmd.push(mode);
    s.cmd.push(0);              // indexed = false
    s.cmd.push(1);              // instance_count
    s.cmd.push(0);              // index_bias
    s.cmd.push(0);              // start_instance
    s.cmd.push(0);              // primitive_restart
    s.cmd.push(0);              // restart_index
    s.cmd.push(first);          // min_index
    s.cmd.push(first + count - 1); // max_index
    s.cmd.push(0);              // cso
}

/// Destroy a persistent VBO resource.
#[unsafe(no_mangle)]
pub extern "C" fn drv_destroy_vbo(gpu_res_id: u32) {
    if gpu_res_id == 0 { return; }
    let s = state();
    s.buffers.release(&mut s.cmd, gpu_res_id);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_flush() {
    // All submits already wait for the control queue response.
    state().cmd.flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_finish() {
    let s = state();
    s.cmd.flush();
    libsyscall::gpu_3d_sync();
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_present(_sid: u32) {
    // The following TRANSFER_FROM_HOST_3D synchronizes the color data.
    state().cmd.flush();
}

/// Read back the rendered color buffer into user-provided BGRA pixel buffer.
/// Called by gl_swap_buffers to get HW-rendered pixels into the software framebuffer.
#[unsafe(no_mangle)]
pub extern "C" fn drv_readback(buf: *mut u8, buf_len: u32) -> u32 {
    let s = state();
    if s.color_res_id == 0 || buf.is_null() || buf_len == 0 || s.cmd.submit() != 0 {
        return u32::MAX;
    }
    let out = unsafe { slice::from_raw_parts_mut(buf, buf_len as usize) };
    libsyscall::gpu_3d_surface_dma_read(s.color_res_id, out, s.width, s.height)
}

/// Upload a GL texture to a virgl resource and cache it.
/// Returns the virgl resource ID, or 0 on failure.
/// Subsequent calls with the same gl_tex_id return the cached resource ID.
#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_texture(
    gl_tex_id: u32,
    data: *const u8,
    len: u32,
    width: u32,
    height: u32,
) -> u32 {
    upload_texture(
        gl_tex_id,
        data,
        len,
        width,
        height,
        PIPE_FORMAT_B8G8R8A8_UNORM,
    )
}

/// Compute inputs are either scalar/packed floats or four packed Q8 bytes.
/// The tensor storage constants are independent of VirGL wire format IDs.
#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_tensor(
    id: u32,
    data: *const u8,
    len: u32,
    width: u32,
    height: u32,
    layout: u32,
) -> u32 {
    if state().color_format != PIPE_FORMAT_R32_FLOAT {
        return 0;
    }
    let (format, bytes) = match layout {
        abi::TENSOR_F32 => (PIPE_FORMAT_R32_FLOAT, 4),
        abi::TENSOR_F32X4 => (PIPE_FORMAT_R32G32B32A32_FLOAT, 16),
        abi::TENSOR_Q8X4 => (PIPE_FORMAT_B8G8R8A8_UNORM, 4),
        _ => return 0,
    };
    if width.checked_mul(height).and_then(|n| n.checked_mul(bytes)) != Some(len) {
        return 0;
    }
    upload_texture(id, data, len, width, height, format)
}

fn upload_texture(
    gl_tex_id: u32,
    data: *const u8,
    len: u32,
    width: u32,
    height: u32,
    format: u32,
) -> u32 {
    if gl_tex_id == 0 || data.is_null() || len == 0 || width == 0 || height == 0 {
        return 0;
    }
    let s = state();

    // Return cached resource if already uploaded
    if let Some(texture) = s.tex_cache.iter().find(|t| t.id == gl_tex_id) {
        return if (texture.width, texture.height, texture.format) == (width, height, format) {
            texture.resource
        } else {
            0
        };
    }

    // Create a PIPE_TEXTURE_2D resource for sampling
    let res = libsyscall::gpu_3d_resource_create(
        PIPE_TEXTURE_2D,
        format,
        VIRGL_BIND_SAMPLER_VIEW,
        width,
        height,
    );
    if res == u32::MAX {
        graphics_log!(s.color_format, "[virgl] drv_upload_texture: resource_create failed");
        return 0;
    }

    // The caller supplies packed texels in wire order.
    let src = unsafe { slice::from_raw_parts(data, len as usize) };
    let whole = libsyscall::SurfaceWrite {
        resource: res, w: width, h: height, stride: len / height, ..Default::default()
    };
    // An older kernel takes the whole surface in one call.
    let r = if libsyscall::gpu_3d_surface_write(&whole, src) { 0 } else {
        libsyscall::gpu_3d_surface_dma(res, src, width, height)
    };
    if r != 0 {
        graphics_log!(s.color_format, "[virgl] drv_upload_texture: DMA failed: {}", r);
        libsyscall::gpu_3d_resource_destroy(res);
        return 0;
    }

    let mut texture = samplers::Texture::new(gl_tex_id, res, width, height);
    texture.format = format;
    s.tex_cache.push(texture);
    res
}

/// Bind a virgl texture resource to a fragment shader sampler slot.
///
/// Retains one view per texture, independent of the slot or filter.
#[unsafe(no_mangle)]
pub extern "C" fn drv_bind_sampler_view(slot: u32, virgl_res_id: u32) {
    drv_bind_sampler_filtered(slot, virgl_res_id, 0x2601, 0x2601);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_release_texture(gl_tex_id: u32) {
    let s = state();
    if gl_tex_id == 0 { return; }
    let Some(index) = s.tex_cache.iter().position(|t| t.id == gl_tex_id) else { return; };
    if s.target.0 == gl_tex_id || s.target.1 == gl_tex_id {
        render_textures::bind_main(s);
    }
    let texture = &mut s.tex_cache[index];
    texture.release(&mut s.cmd, &mut s.samplers);
    if !s.cmd.flush() {
        // The host may still be sampling the resource. Retire the name
        // now and leave the backing attached until subcontext teardown.
        texture.id = 0;
        return;
    }
    let texture = s.tex_cache.swap_remove(index);
    libsyscall::gpu_3d_resource_destroy(texture.resource);
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_bind_sampler_filtered(slot: u32, virgl_res_id: u32, min: u32, mag: u32) {
    if slot as usize >= samplers::SLOTS { return; }
    let s = state();
    let Some(texture) = s.tex_cache.iter_mut()
        .find(|t| t.resource == virgl_res_id && t.id != 0) else { return; };
    let view = texture.view(&mut s.cmd, &mut s.next_handle);
    let linear_min = matches!(min, 0x2601 | 0x2701 | 0x2703) as usize;
    let linear_mag = (mag == 0x2601) as usize;
    let filter = s.sampler_states[linear_min | (linear_mag << 1)];
    s.samplers.bind(&mut s.cmd, slot, view, filter);
}

// ── Shadow mapping (GL_OES_depth_texture compatible) ─────────────────────

/// Begin shadow pass: create depth-only FBO, switch render target.
/// Returns 1 on success, 0 on failure.
#[unsafe(no_mangle)]
pub extern "C" fn drv_shadow_begin(width: u32, height: u32) -> u32 {
    if width == 0 || height == 0 { return 0; }
    let s = state();

    if s.shadow_active { return 0; }
    // A depth attachment cannot simultaneously be the texture input of
    // the same pass. Drop only the views we actually bound, preserving
    // any application texture that subsequently took over a slot.
    if s.samplers.detach(&mut s.cmd, s.shadow_sampler_view_h) && !s.cmd.flush() {
        return 0;
    }

    if s.shadow_depth_res_id == 0 || s.shadow_width != width || s.shadow_height != height {
        // Create a matching color attachment as well. Some virgl hosts do not
        // produce reliable depth output for a strictly depth-only framebuffer.
        let color_res = libsyscall::gpu_3d_resource_create(
            PIPE_TEXTURE_2D, PIPE_FORMAT_B8G8R8A8_UNORM,
            VIRGL_BIND_RENDER_TARGET,
            width, height,
        );
        if color_res == u32::MAX { return 0; }

        // Create depth texture resource: PIPE_TEXTURE_2D, Z32F, bindable as sampler
        let res = libsyscall::gpu_3d_resource_create(
            PIPE_TEXTURE_2D, PIPE_FORMAT_Z32_FLOAT,
            VIRGL_BIND_DEPTH_STENCIL | VIRGL_BIND_SAMPLER_VIEW,
            width, height,
        );
        if res == u32::MAX {
            libsyscall::gpu_3d_resource_destroy(color_res);
            return 0;
        }

        let color_surf_h = s.alloc_handle();
        s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
        s.cmd.push(color_surf_h);
        s.cmd.push(color_res);
        s.cmd.push(PIPE_FORMAT_B8G8R8A8_UNORM);
        s.cmd.push(0); // level
        s.cmd.push(0); // first_layer | last_layer

        // Create surface object for depth attachment
        let surf_h = s.alloc_handle();
        s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
        s.cmd.push(surf_h);
        s.cmd.push(res);
        s.cmd.push(PIPE_FORMAT_Z32_FLOAT);
        s.cmd.push(0); // level
        s.cmd.push(0); // first_layer | last_layer

        // Create NEAREST/CLAMP sampler state (one-time)
        let sampler = if s.shadow_sampler_state_h == 0 {
            let ssh = s.alloc_handle();
            // S0: wrap_s=CLAMP(2), wrap_t=CLAMP(2), wrap_r=CLAMP(2),
            //     min_filter=NEAREST(0), mip_filter=NONE(2), mag_filter=NEAREST(0)
            let s0 = (PIPE_TEX_WRAP_CLAMP_TO_EDGE)
                | (PIPE_TEX_WRAP_CLAMP_TO_EDGE << 3)
                | (PIPE_TEX_WRAP_CLAMP_TO_EDGE << 6)
                | (0u32 << 9)   // min_img_filter = NEAREST
                | (2u32 << 11)  // min_mip_filter = NONE
                | (0u32 << 13); // mag_img_filter = NEAREST
            s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SAMPLER_STATE, 9);
            s.cmd.push(ssh);
            s.cmd.push(s0);
            s.cmd.push_f32(0.0);     // lod_bias
            s.cmd.push_f32(-1000.0); // min_lod
            s.cmd.push_f32(1000.0);  // max_lod
            s.cmd.push_f32(0.0);     // border[0]
            s.cmd.push_f32(0.0);     // border[1]
            s.cmd.push_f32(0.0);     // border[2]
            s.cmd.push_f32(0.0);     // border[3]
            ssh
        } else {
            s.shadow_sampler_state_h
        };

        // Don't retire the old map or publish a sampler until creation
        // succeeded. Neither new surface has been attached to an FBO yet.
        if !s.cmd.flush() {
            libsyscall::gpu_3d_resource_destroy(color_res);
            libsyscall::gpu_3d_resource_destroy(res);
            return 0;
        }
        s.shadow_sampler_state_h = sampler;
        for handle in [s.shadow_color_surface_h, s.shadow_depth_surface_h] {
            if handle != 0 {
                s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SURFACE, 1);
                s.cmd.push(handle);
            }
        }
        if s.shadow_sampler_view_h != 0 {
            s.cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 1);
            s.cmd.push(s.shadow_sampler_view_h);
        }
        if !s.cmd.flush() {
            libsyscall::gpu_3d_resource_destroy(color_res);
            libsyscall::gpu_3d_resource_destroy(res);
            return 0;
        }
        for old in [s.shadow_color_res_id, s.shadow_depth_res_id] {
            if old != 0 {
                libsyscall::gpu_3d_resource_destroy(old);
            }
        }
        s.shadow_sampler_view_h = 0;
        s.shadow_color_res_id = color_res;
        s.shadow_color_surface_h = color_surf_h;
        s.shadow_depth_res_id = res;
        s.shadow_depth_surface_h = surf_h;
        s.shadow_width = width;
        s.shadow_height = height;
    }

    // Switch framebuffer to shadow RT + depth. Keeping a color attachment
    // avoids depth-only FBO issues on some virgl hosts. No other texture is
    // the target now, so releasing one cannot switch to the window.
    s.target = (0, 0);
    s.cmd.push_cmd(VIRGL_CCMD_SET_FRAMEBUFFER_STATE, 0, 3);
    s.cmd.push(1); // nr_cbufs = 1
    s.cmd.push(s.shadow_depth_surface_h); // zsurf
    s.cmd.push(s.shadow_color_surface_h); // cbuf[0]

    // Set viewport to shadow map dimensions
    let half_w = width as f32 / 2.0;
    let half_h = height as f32 / 2.0;
    s.cmd.push_cmd(VIRGL_CCMD_SET_VIEWPORT_STATE, 0, 7);
    s.cmd.push(0);
    s.cmd.push_f32(half_w);
    s.cmd.push_f32(-half_h);
    s.cmd.push_f32(0.5);
    s.cmd.push_f32(half_w);
    s.cmd.push_f32(half_h);
    s.cmd.push_f32(0.5);

    // Clear depth to 1.0
    s.cmd.push_cmd(VIRGL_CCMD_CLEAR, 0, 8);
    s.cmd.push(PIPE_CLEAR_COLOR | PIPE_CLEAR_DEPTH);
    s.cmd.push_f32(0.0); // color r (unused)
    s.cmd.push_f32(0.0); // color g
    s.cmd.push_f32(0.0); // color b
    s.cmd.push_f32(0.0); // color a
    let depth_bits = (1.0f64).to_bits();
    s.cmd.push((depth_bits & 0xFFFF_FFFF) as u32);
    s.cmd.push(((depth_bits >> 32) & 0xFFFF_FFFF) as u32);
    s.cmd.push(0); // stencil

    if !s.cmd.flush() { return 0; }
    s.shadow_active = true;

    static mut SHADOW_DBG: bool = true;
    unsafe {
        if SHADOW_DBG {
            SHADOW_DBG = false;
            libsyscall::serial_println!("[virgl] shadow_begin: res={} surf={} size={}x{}",
                s.shadow_depth_res_id, s.shadow_depth_surface_h, width, height);
        }
    }
    1
}

/// End shadow pass: restore main color+depth framebuffer and viewport.
#[unsafe(no_mangle)]
pub extern "C" fn drv_shadow_end() {
    let s = state();
    if !s.shadow_active { return; }

    s.target = (0, 0);
    // Restore main framebuffer: 1 color buffer + depth
    s.cmd.push_cmd(VIRGL_CCMD_SET_FRAMEBUFFER_STATE, 0, 3);
    s.cmd.push(1); // nr_cbufs = 1
    s.cmd.push(s.depth_surface_handle); // zsurf
    s.cmd.push(s.color_surface_handle); // cbuf[0]

    // Restore main viewport
    let half_w = s.width as f32 / 2.0;
    let half_h = s.height as f32 / 2.0;
    s.cmd.push_cmd(VIRGL_CCMD_SET_VIEWPORT_STATE, 0, 7);
    s.cmd.push(0);
    s.cmd.push_f32(half_w);
    s.cmd.push_f32(-half_h);
    s.cmd.push_f32(0.5);
    s.cmd.push_f32(half_w);
    s.cmd.push_f32(half_h);
    s.cmd.push_f32(0.5);

    s.cmd.flush();
    s.shadow_active = false;
}

/// Bind the shadow depth map as a sampler view for fragment shader sampling.
/// `slot`: FS sampler slot (0-7) to bind to.
#[unsafe(no_mangle)]
pub extern "C" fn drv_shadow_bind(slot: u32) {
    if slot as usize >= samplers::SLOTS { return; }
    let s = state();
    if s.shadow_active || s.shadow_depth_res_id == 0 { return; }

    // Create sampler view for the shadow depth texture (if not cached)
    if s.shadow_sampler_view_h == 0 {
        let sv = s.alloc_handle();
        s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 6);
        s.cmd.push(sv);
        s.cmd.push(s.shadow_depth_res_id);
        s.cmd.push(PIPE_FORMAT_Z32_FLOAT); // view format — Z32F reads directly as float .r
        s.cmd.push(0); // val0: first_level=0 | first_layer=0
        s.cmd.push(0); // val1: last_level=0 | last_layer=0
        // swizzle: R=0,G=0,B=0,A=5(ONE) + target=PIPE_TEXTURE_2D
        let swizzle = 0u32 | (0 << 3) | (0 << 6) | (5 << 9);
        s.cmd.push(swizzle | (PIPE_TEXTURE_2D << 24));
        s.shadow_sampler_view_h = sv;
    }

    s.samplers.bind(&mut s.cmd, slot, s.shadow_sampler_view_h, s.shadow_sampler_state_h);
}

// ── Panic handler ────────────────────────────────────────────────────────

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
