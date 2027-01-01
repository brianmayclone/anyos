//! libgl — OpenGL ES 2.0 software implementation for anyOS.
//!
//! Built as a `.so` shared library loaded via `dl_open`/`dl_sym`.
//! Provides a software rasterizer with GLSL shader support.
//!
//! # Architecture
//! - State machine in [`state::GlContext`]
//! - GLSL compiler: [`compiler`] (lexer → parser → AST → IR)
//! - Software rasterizer: [`rasterizer`] (vertex → clip → raster → fragment)
//! - Framebuffer: [`framebuffer::SwFramebuffer`] (ARGB color + f32 depth)
//!
//! # Export Convention
//! All public functions are `extern "C"` with `#[no_mangle]` for use via `dl_sym()`.

#![no_std]
#![no_main]
#![allow(unused, dead_code, static_mut_refs)]

extern crate alloc;

pub mod types;
pub mod state;
pub mod buffer;
pub mod texture;
mod stored;
pub mod shader;
pub mod framebuffer;
pub mod draw;
pub mod compiler;
pub mod rasterizer;
mod geometry;
pub mod thread_pool;
mod worker;
pub mod simd;
pub mod fxaa;
pub mod svga3d;
pub mod drv_loader;
pub mod physics;
pub mod shadow;
pub mod shadow_size;
pub mod targets;
mod syscall;

use types::*;
use state::GlContext;

// ── Allocator ───────────────────────────────────────────────────────────────

#[cfg(feature = "axe")]
mod bionic;
#[cfg(not(feature = "axe"))]
libheap::dll_allocator!(crate::syscall::sbrk, crate::syscall::mmap, crate::syscall::munmap);

// ── Panic handler ───────────────────────────────────────────────────────────

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall::exit(1);
}

// ── Global GL context ───────────────────────────────────────────────────────

pub(crate) static mut CTX: Option<GlContext> = None;

/// Whether a hardware 3D backend is active (loaded via drv_loader).
pub(crate) static mut USE_HW_BACKEND: bool = false;

/// Suppress presentation after a failed resize until the caller requests
/// valid dimensions. A caller uses its requested size to copy the pixels.
static mut PRESENTABLE: bool = false;

/// Fullscreen direct framebuffer state.
static mut FULLSCREEN_FB_PTR: *mut u32 = core::ptr::null_mut();
static mut FULLSCREEN_WIDTH: u32 = 0;
static mut FULLSCREEN_HEIGHT: u32 = 0;
static mut FULLSCREEN_STRIDE: u32 = 0; // in pixels (pitch / 4)

/// Whether the cursor is currently captured (hidden + grabbed).
static mut CURSOR_CAPTURED: bool = false;

/// Frame counter for diagnostic output (first N frames only).
pub(crate) static mut DIAG_FRAME: u32 = 0;

/// Global engine-managed texture LOD bias used by the software rasterizer.
pub(crate) static mut GLOBAL_LOD_BIAS: f32 = 0.0;

/// CPU material ray/raycast polish is temporarily disabled globally.
pub(crate) static mut CPU_RAYTRACE_MODE: u32 = 0;

#[inline(always)]
pub(crate) fn cpu_raytrace_enabled() -> bool {
    false
}

/// Raw pointers to texture state — avoids `&CTX` / `&mut CTX` aliasing UB
/// during rasterization when `real_tex_sample` needs read access while
/// `rasterize_triangle` holds `&mut GlContext`.
pub(crate) static mut TEX_STORE_PTR: *const crate::texture::TextureStore = core::ptr::null();
pub(crate) static mut BOUND_TEXTURES_PTR: *const [u32; crate::state::MAX_TEXTURE_UNITS] = core::ptr::null();

fn ctx() -> &'static mut GlContext {
    unsafe {
        CTX.as_mut().expect("gl_init not called")
    }
}

fn flush_pending_sw_draws() {
    if unsafe { USE_HW_BACKEND } {
        return;
    }
    let c = ctx();
    thread_pool::flush_frame(c);
}

// ══════════════════════════════════════════════════════════════════════════════
//  anyOS Extensions
// ══════════════════════════════════════════════════════════════════════════════

/// Check that the CPU supports the SIMD instruction sets we compiled for.
///
/// Verifies SSE3, SSSE3, SSE4.1, SSE4.2 via CPUID leaf 1 ECX bits.
/// Prints a diagnostic to serial if any are missing.
/// Only relevant on x86_64 — ARM64 has mandatory NEON.
fn check_cpu_features() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use core::arch::x86_64::__cpuid;

        let leaf1 = unsafe { __cpuid(1) };
        let ecx = leaf1.ecx;

        let sse3   = ecx & (1 << 0) != 0;
        let ssse3  = ecx & (1 << 9) != 0;
        let sse41  = ecx & (1 << 19) != 0;
        let sse42  = ecx & (1 << 20) != 0;

        if !sse3 || !ssse3 || !sse41 || !sse42 {
            serial_println!("[libgl] CPU missing required SIMD features:");
            if !sse3  { serial_println!("[libgl]   - SSE3 not supported"); }
            if !ssse3 { serial_println!("[libgl]   - SSSE3 not supported"); }
            if !sse41 { serial_println!("[libgl]   - SSE4.1 not supported"); }
            if !sse42 { serial_println!("[libgl]   - SSE4.2 not supported"); }
            serial_println!("[libgl] Hint: use QEMU flag -cpu qemu64,+sse3,+ssse3,+sse4.1,+sse4.2");
            return false;
        }
    }
    true
}

/// Initialize the GL context with the given framebuffer dimensions.
///
/// Attempts to load a hardware 3D driver (.drv) based on the GPU type.
/// Falls back to the software rasterizer if no driver is available.
#[no_mangle]
pub extern "C" fn gl_init(width: u32, height: u32) {
    if !check_cpu_features() { syscall::exit(1); }
    if unsafe { CTX.is_some() } { gl_deinit(); }
    unsafe { PRESENTABLE = width > 0 && height > 0; }

    unsafe {
        CTX = Some(GlContext::new(width, height));
    }

    // Try to load a hardware 3D driver based on the GPU type
    let hw_loaded = drv_loader::init(width, height);
    unsafe { USE_HW_BACKEND = hw_loaded; }

    serial_println!("[libgl] gl_init done ({}x{}, hw={})", width, height, hw_loaded);
}

/// Open the process-local rasterizer without loading a graphics driver.
/// Refuse to replace another user's active context. A failed initialization
/// leaves no partially allocated framebuffer behind.
#[no_mangle]
pub extern "C" fn gl_init_software(width: u32, height: u32) -> u32 {
    if unsafe { CTX.is_some() } || !check_cpu_features() { return 0; }
    let mut fb = framebuffer::SwFramebuffer::new(0, 0);
    if !fb.resize(width, height) { return 0; }
    unsafe {
        CTX = Some(GlContext::with_framebuffer(fb));
        PRESENTABLE = true;
        USE_HW_BACKEND = false;
    }
    1
}

/// Shut down libgl — unloads hardware driver and frees resources.
#[no_mangle]
pub extern "C" fn gl_deinit() {
    if unsafe { CTX.is_none() } { return; }
    flush_pending_sw_draws();
    if !unsafe { FULLSCREEN_FB_PTR.is_null() } { gl_exit_fullscreen(); }
    unsafe { PRESENTABLE = false; }
    thread_pool::shutdown_pool();
    // Drop resident VBOs while their owning driver is still loaded.
    unsafe {
        CTX = None;
        DRIVER_PICTURE = core::ptr::null();
    }
    drv_loader::deinit();
    unsafe { USE_HW_BACKEND = false; }
    serial_println!("[libgl] gl_deinit done");
}

/// Resize the GL framebuffer without destroying shaders, buffers, or textures.
#[no_mangle]
pub extern "C" fn gl_resize(width: u32, height: u32) {
    flush_pending_sw_draws();
    let c = ctx();
    let changed = (width, height) != (c.default_fb.width, c.default_fb.height);
    if changed {
        unsafe { DRIVER_PICTURE = core::ptr::null(); }
    }
    let ok = c.default_fb.resize(width, height);
    unsafe { PRESENTABLE = ok; }
    if !ok {
        c.set_error(if width == 0 || height == 0 { GL_INVALID_VALUE } else { GL_OUT_OF_MEMORY });
        return;
    }
    if !changed || !unsafe { USE_HW_BACKEND } { return; }
    // A disabled GPU keeps its old target until reactivated.
    if !drv_loader::drv().and_then(|d| d.drv_resize).is_some_and(|resize| resize(width, height) != 0) {
        serial_println!("[libgl] GPU resize failed, using software");
        c.shadow_map_ready = false;
        unsafe { USE_HW_BACKEND = false; }
    }
}

/// The picture that the driver finished last and still holds, if libgl has no
/// copy of it. As large as the window.
static mut DRIVER_PICTURE: *const u32 = core::ptr::null();

/// Copy the picture of the driver into the memory of the software renderer.
fn keep_picture() {
    unsafe {
        let from = core::mem::replace(&mut *core::ptr::addr_of_mut!(DRIVER_PICTURE), core::ptr::null());
        if !from.is_null() {
            let to = &mut ctx().default_fb.color;
            core::ptr::copy_nonoverlapping(from, to.as_mut_ptr(), to.len());
        }
    }
}

/// Swap buffers — returns a pointer to the ARGB color buffer, valid until the
/// next call.
///
/// When using a hardware 3D driver, calls drv_flush + drv_present.
/// When using the software rasterizer, runs FXAA and returns the buffer pointer.
#[no_mangle]
pub extern "C" fn gl_swap_buffers() -> *const u32 {
    flush_pending_sw_draws();
    if !unsafe { PRESENTABLE } { return core::ptr::null(); }
    update_adaptive_lod();
    if unsafe { USE_HW_BACKEND } {
        if let Some(drv) = drv_loader::drv() {
            (drv.drv_flush)();
            (drv.drv_present)(0);

            // Take the picture where the driver has it.
            if let Some(picture) = drv.drv_picture_v1 {
                let bytes = ctx().default_fb.color.len() as u64 * 4;
                if bytes == 0 || bytes > u32::MAX as u64 {
                    return core::ptr::null();
                }
                let pixels = picture(bytes as u32) as *const u32;
                if pixels.is_null() {
                    // The picture before stays for the processor to go on with.
                    serial_println!("[libgl] GPU picture failed, using software");
                    keep_picture();
                    ctx().shadow_map_ready = false;
                    unsafe { USE_HW_BACKEND = false; }
                    return core::ptr::null();
                }
                unsafe { DRIVER_PICTURE = pixels; }
                return pixels;
            }

            // Read back HW-rendered pixels into the software color buffer
            if let Some(readback) = drv.drv_readback {
                let c = ctx();
                let buf = unsafe {
                    core::slice::from_raw_parts_mut(
                        c.default_fb.color.as_mut_ptr() as *mut u8,
                        c.default_fb.color.len() * 4,
                    )
                };
                if buf.is_empty() || buf.len() > u32::MAX as usize {
                    return core::ptr::null();
                }
                if readback(buf.as_mut_ptr(), buf.len() as u32) != 0 {
                    // Preserve the last presented frame. Subsequent frames
                    // can run on the CPU using the existing shader IR.
                    serial_println!("[libgl] GPU readback failed, using software");
                    c.shadow_map_ready = false;
                    unsafe { USE_HW_BACKEND = false; }
                    return core::ptr::null();
                }

                // Diagnostic: dump first non-zero pixel values (first 3 frames)
                let frame = unsafe { DIAG_FRAME };
                if frame < 3 {
                    // Find first pixel that differs from pixel[0] (likely clear vs object)
                    let p0 = c.default_fb.color[0];
                    let mut sample = p0;
                    let mid = c.default_fb.color.len() / 2;
                    for i in mid..c.default_fb.color.len().min(mid + 1000) {
                        if c.default_fb.color[i] != p0 {
                            sample = c.default_fb.color[i];
                            break;
                        }
                    }
                    serial_println!("[libgl] readback frame {}: pixel[0]={:#010x} sample={:#010x} w={} h={}",
                        frame, p0, sample, c.default_fb.width, c.default_fb.height);
                    unsafe { DIAG_FRAME += 1; }
                }

                // Force alpha to 0xFF (opaque)
                for pixel in c.default_fb.color.iter_mut() {
                    *pixel |= 0xFF000000;
                }

                return c.default_fb.color.as_ptr();
            }
        }
    }

    let c = ctx();
    if c.fxaa_enabled {
        let w = c.default_fb.width;
        let h = c.default_fb.height;
        fxaa::apply(&mut c.default_fb.color, w, h);
    }
    c.default_fb.color.as_ptr()
}

/// Get a pointer to the backbuffer (same as swap_buffers for single-buffered SW).
#[no_mangle]
pub extern "C" fn gl_get_backbuffer() -> *const u32 {
    flush_pending_sw_draws();
    if !unsafe { PRESENTABLE } { return core::ptr::null(); }
    keep_picture();
    let c = ctx();
    c.default_fb.color.as_ptr()
}

/// Initialize fullscreen direct framebuffer rendering.
///
/// `fb_ptr` is the mapped framebuffer address (from sys_grant_framebuffer).
/// `width`/`height` are the screen dimensions.
/// `stride` is the row stride in pixels (pitch / 4).
///
/// After calling this, use `gl_swap_buffers_fullscreen()` instead of `gl_swap_buffers()`.
/// The rasterizer still renders to its internal buffer, but swap copies directly
/// to the mapped framebuffer, bypassing the compositor.
#[no_mangle]
pub extern "C" fn gl_init_fullscreen(fb_ptr: *mut u32, width: u32, height: u32, stride: u32) {
    unsafe {
        FULLSCREEN_FB_PTR = fb_ptr;
        FULLSCREEN_WIDTH = width;
        FULLSCREEN_HEIGHT = height;
        FULLSCREEN_STRIDE = stride;
    }

    gl_resize(width, height);

    serial_println!("[libgl] Fullscreen mode: fb_ptr={:#x}, {}x{}, stride={}",
        fb_ptr as usize, width, height, stride);
}

/// Exit fullscreen mode — stop writing to the direct framebuffer.
#[no_mangle]
pub extern "C" fn gl_exit_fullscreen() {
    unsafe {
        FULLSCREEN_FB_PTR = core::ptr::null_mut();
        FULLSCREEN_WIDTH = 0;
        FULLSCREEN_HEIGHT = 0;
        FULLSCREEN_STRIDE = 0;
    }
    serial_println!("[libgl] Fullscreen mode exited");
}

/// Set cursor captured state. When captured, the cursor should be hidden
/// and mouse input delivers relative deltas (infinite movement).
/// Returns the previous captured state (0 or 1).
#[no_mangle]
pub extern "C" fn gl_set_cursor_captured(captured: u32) -> u32 {
    unsafe {
        let prev = if CURSOR_CAPTURED { 1u32 } else { 0 };
        CURSOR_CAPTURED = captured != 0;
        prev
    }
}

/// Query whether the cursor is currently captured.
#[no_mangle]
pub extern "C" fn gl_get_cursor_captured() -> u32 {
    unsafe { if CURSOR_CAPTURED { 1 } else { 0 } }
}

/// Swap buffers in fullscreen mode — copies the rendered frame directly to the
/// mapped framebuffer. Handles stride != width (pitch-aligned rows).
///
/// Returns true if the copy was performed, false if not in fullscreen mode.
#[no_mangle]
pub extern "C" fn gl_swap_buffers_fullscreen() -> u32 {
    let fb_ptr = unsafe { FULLSCREEN_FB_PTR };
    if fb_ptr.is_null() {
        return 0;
    }

    // Complete the same GPU readback or software postprocessing as a
    // windowed frame, then present the resulting image to the scanout.
    let src = gl_swap_buffers();
    if src.is_null() {
        return 0;
    }
    let c = ctx();
    let width = unsafe { FULLSCREEN_WIDTH } as usize;
    let height = unsafe { FULLSCREEN_HEIGHT } as usize;
    let stride = unsafe { FULLSCREEN_STRIDE } as usize;

    // Copy row-by-row if stride != width, or memcpy the whole thing if equal
    unsafe {
        if stride == width && c.default_fb.width as usize == width
            && c.default_fb.height as usize == height {
            core::ptr::copy_nonoverlapping(src, fb_ptr, width * height);
        } else {
            let copy_w = width.min(stride).min(c.default_fb.width as usize);
            let copy_h = height.min(c.default_fb.height as usize);
            for y in 0..copy_h {
                let src_row = src.add(y * c.default_fb.width as usize);
                let dst_row = fb_ptr.add(y * stride);
                core::ptr::copy_nonoverlapping(src_row, dst_row, copy_w);
            }
        }
    }

    1
}

fn update_adaptive_lod() {
    let now = syscall::uptime_ms();
    let c = ctx();
    if c.last_swap_ms == 0 {
        c.last_swap_ms = now;
        unsafe { GLOBAL_LOD_BIAS = c.lod_bias; }
        return;
    }

    let delta_ms = now.wrapping_sub(c.last_swap_ms).max(1);
    c.last_swap_ms = now;

    let dt_ms = delta_ms as f32;
    c.frame_time_ema_ms = c.frame_time_ema_ms * 0.88 + dt_ms * 0.12;

    let target_refresh = c.target_refresh_hz.clamp(30, 240);
    let target_frame_ms = 1000.0 / target_refresh as f32;
    let pressure = (c.frame_time_ema_ms / target_frame_ms).clamp(0.5, 2.6);
    let desired_bias = if pressure <= 1.0 {
        0.0
    } else {
        ((pressure - 1.0) * 2.2).min(2.5)
    };

    c.lod_bias = c.lod_bias * 0.82 + desired_bias * 0.18;
    unsafe {
        GLOBAL_LOD_BIAS = c.lod_bias;
    }
}

// ══════════════════════════════════════════════════════════════════════════════
//  State Management
// ══════════════════════════════════════════════════════════════════════════════

/// Get the current error code and clear it.
#[no_mangle]
pub extern "C" fn glGetError() -> GLenum {
    let c = ctx();
    let err = c.error;
    c.error = GL_NO_ERROR;
    err
}

/// Get a string describing the GL implementation.
#[no_mangle]
pub extern "C" fn glGetString(name: GLenum) -> *const u8 {
    match name {
        0x1f03 => stored::extensions(),
        GL_VENDOR => b"anyOS\0".as_ptr(),
        GL_RENDERER => {
            if unsafe { USE_HW_BACKEND } {
                b"anyOS GPU Accelerated\0".as_ptr()
            } else {
                b"anyOS Software Rasterizer\0".as_ptr()
            }
        }
        GL_VERSION => b"OpenGL ES 2.0 (anyOS libgl 2.0)\0".as_ptr(),
        GL_SHADING_LANGUAGE_VERSION => b"GLSL ES 1.00\0".as_ptr(),
        _ => core::ptr::null(),
    }
}

/// Convert GL depth/alpha func (0x0200..0x0207) to Gallium PIPE_FUNC (0..7).
#[inline]
fn gl_func_to_pipe(gl_func: GLenum) -> u32 {
    (gl_func as u32).wrapping_sub(0x0200) & 0x7
}

/// Keep the driver's RGB and alpha factors synchronized across state changes.
fn sync_gpu_blend(c: &GlContext) {
    if unsafe { USE_HW_BACKEND } {
        if let Some(set) = drv_loader::drv().and_then(|d| d.drv_set_blend_separate) {
            set(c.blend as u32, c.blend_src_rgb, c.blend_dst_rgb,
                c.blend_src_alpha, c.blend_dst_alpha);
        }
    }
}

/// Hidden faces cost a graphics card as much as visible ones.
fn sync_gpu_cull(c: &GlContext) {
    if unsafe { USE_HW_BACKEND } {
        if let Some(set) = drv_loader::drv().and_then(|d| d.drv_set_cull_v1) {
            set(if c.cull_face { c.cull_face_mode } else { 0 }, c.front_face);
        }
    }
}

/// Enable a capability.
#[no_mangle]
pub extern "C" fn glEnable(cap: GLenum) {
    let c = ctx();
    match cap {
        GL_DEPTH_TEST => {
            c.depth_test = true;
            sync_gpu_depth(c);
        }
        GL_BLEND => {
            if !c.blend {
                c.blend = true;
                sync_gpu_blend(c);
            }
        }
        GL_CULL_FACE_CAP => { c.cull_face = true; sync_gpu_cull(c); }
        GL_SCISSOR_TEST => c.scissor_test = true,
        _ => c.set_error(GL_INVALID_ENUM),
    }
}

/// Disable a capability.
#[no_mangle]
pub extern "C" fn glDisable(cap: GLenum) {
    let c = ctx();
    match cap {
        GL_DEPTH_TEST => {
            c.depth_test = false;
            sync_gpu_depth(c);
        }
        GL_BLEND => {
            if c.blend {
                c.blend = false;
                sync_gpu_blend(c);
            }
        }
        GL_CULL_FACE_CAP => { c.cull_face = false; sync_gpu_cull(c); }
        GL_SCISSOR_TEST => c.scissor_test = false,
        _ => c.set_error(GL_INVALID_ENUM),
    }
}

/// Set the blend function.
#[no_mangle]
pub extern "C" fn glBlendFunc(sfactor: GLenum, dfactor: GLenum) {
    glBlendFuncSeparate(sfactor, dfactor, sfactor, dfactor);
}

/// Set separate blend functions for RGB and alpha.
#[no_mangle]
pub extern "C" fn glBlendFuncSeparate(
    src_rgb: GLenum, dst_rgb: GLenum,
    src_alpha: GLenum, dst_alpha: GLenum,
) {
    let c = ctx();
    c.blend_src_rgb = src_rgb;
    c.blend_dst_rgb = dst_rgb;
    c.blend_src_alpha = src_alpha;
    c.blend_dst_alpha = dst_alpha;
    if c.blend {
        sync_gpu_blend(c);
    }
}

/// Set the depth comparison function.
#[no_mangle]
pub extern "C" fn glDepthFunc(func: GLenum) {
    let c = ctx();
    c.depth_func = func;
    if c.depth_test {
        sync_gpu_depth(c);
    }
}

/// Tell the driver how depth is tested. Mode 1 also writes it, mode 2 only
/// tests; drivers that know no mode 2 take it for 1.
fn sync_gpu_depth(c: &GlContext) {
    if !unsafe { USE_HW_BACKEND } {
        return;
    }
    if let Some(drv) = drv_loader::drv() {
        match (c.depth_test, c.depth_mask) {
            (false, _) => (drv.drv_set_depth_test)(0, 0),
            (true, writes) => (drv.drv_set_depth_test)(if writes { 1 } else { 2 }, gl_func_to_pipe(c.depth_func)),
        }
    }
}

/// Enable/disable writing to the depth buffer.
#[no_mangle]
pub extern "C" fn glDepthMask(flag: GLboolean) {
    let c = ctx();
    let changed = c.depth_mask != (flag != 0);
    c.depth_mask = flag != 0;
    if changed && c.depth_test {
        sync_gpu_depth(c);
    }
}

/// Set face culling mode.
#[no_mangle]
pub extern "C" fn glCullFace(mode: GLenum) {
    let c = ctx();
    c.cull_face_mode = mode;
    sync_gpu_cull(c);
}

/// Set front-face winding order.
#[no_mangle]
pub extern "C" fn glFrontFace(mode: GLenum) {
    let c = ctx();
    c.front_face = mode;
    sync_gpu_cull(c);
}

/// Set the viewport.
#[no_mangle]
pub extern "C" fn glViewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
    let c = ctx();
    c.viewport_x = x;
    c.viewport_y = y;
    c.viewport_w = width;
    c.viewport_h = height;

    // Update hardware viewport if HW backend is active
    if unsafe { USE_HW_BACKEND } {
        if let Some(drv) = drv_loader::drv() {
            (drv.drv_set_viewport)(x as u32, y as u32, width as u32, height as u32);
        }
    }
}

/// Set the clear color.
#[no_mangle]
pub extern "C" fn glClearColor(red: GLclampf, green: GLclampf, blue: GLclampf, alpha: GLclampf) {
    let c = ctx();
    c.clear_r = red;
    c.clear_g = green;
    c.clear_b = blue;
    c.clear_a = alpha;
}

/// Clear buffers.
#[no_mangle]
pub extern "C" fn glClear(mask: GLbitfield) {
    flush_pending_sw_draws();
    let c = ctx();

    // Hardware clear via loaded driver
    if !targets::sync(c) { c.set_error(0x0506); return; }
    if unsafe { USE_HW_BACKEND } {
        if let Some(drv) = drv_loader::drv() {
            // The picture in memory is replaced when the card's is read back.
            // Until then it stays the one before, also if the card fails.
            (drv.drv_clear)(mask, c.clear_r, c.clear_g, c.clear_b, c.clear_a, c.clear_depth);
            return;
        }
    }

    let clear_color = if mask & GL_COLOR_BUFFER_BIT != 0 {
        let r = (c.clear_r.clamp(0.0, 1.0) * 255.0) as u32;
        let g = (c.clear_g.clamp(0.0, 1.0) * 255.0) as u32;
        let b = (c.clear_b.clamp(0.0, 1.0) * 255.0) as u32;
        let a = (c.clear_a.clamp(0.0, 1.0) * 255.0) as u32;
        Some((a << 24) | (r << 16) | (g << 8) | b)
    } else {
        None
    };
    let clear_depth = if mask & GL_DEPTH_BUFFER_BIT != 0 {
        Some(c.clear_depth)
    } else {
        None
    };
    framebuffer::clear_current(c, clear_color, clear_depth);
}

/// Set scissor rectangle.
#[no_mangle]
pub extern "C" fn glScissor(x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
    let c = ctx();
    c.scissor_x = x;
    c.scissor_y = y;
    c.scissor_w = width;
    c.scissor_h = height;
}

/// Set line width (not fully implemented in SW rasterizer).
#[no_mangle]
pub extern "C" fn glLineWidth(width: GLfloat) {
    ctx().line_width = width;
}

/// Set pixel storage modes.
#[no_mangle]
pub extern "C" fn glPixelStorei(pname: GLenum, param: GLint) {
    let c = ctx();
    match pname {
        GL_UNPACK_ALIGNMENT => c.unpack_alignment = param,
        GL_PACK_ALIGNMENT => c.pack_alignment = param,
        _ => c.set_error(GL_INVALID_ENUM),
    }
}

/// Set color mask.
#[no_mangle]
pub extern "C" fn glColorMask(red: GLboolean, green: GLboolean, blue: GLboolean, alpha: GLboolean) {
    let c = ctx();
    c.color_mask = [red != 0, green != 0, blue != 0, alpha != 0];
}

// ══════════════════════════════════════════════════════════════════════════════
//  Buffer Objects
// ══════════════════════════════════════════════════════════════════════════════

mod buffer_api;
pub use buffer_api::*;

// ══════════════════════════════════════════════════════════════════════════════
//  Texture Objects
// ══════════════════════════════════════════════════════════════════════════════

/// Generate texture names.
#[no_mangle]
pub extern "C" fn glGenTextures(n: GLsizei, textures: *mut GLuint) {
    if n <= 0 || textures.is_null() { return; }
    let ids = unsafe { core::slice::from_raw_parts_mut(textures, n as usize) };
    ctx().textures.gen(n, ids);
}

/// Delete texture objects.
#[no_mangle]
pub extern "C" fn glDeleteTextures(n: GLsizei, textures: *const GLuint) {
    flush_pending_sw_draws();
    if n <= 0 || textures.is_null() { return; }
    let ids = unsafe { core::slice::from_raw_parts(textures, n as usize) };
    if let Some(release) = drv_loader::drv().and_then(|d| d.drv_release_texture) {
        for &id in ids { release(id); }
    }
    let c = ctx();
    for unit in c.bound_textures.iter_mut().chain(&mut c.bound_arrays) {
        if ids.contains(unit) { *unit = 0; }
    }
    for fbo in &mut c.fbos {
        if ids.contains(&fbo.color_tex) { fbo.color_tex = 0; }
        if ids.contains(&fbo.depth_tex) { fbo.depth_tex = 0; }
    }
    c.textures.delete(n, ids);
}

/// Bind a texture to the active texture unit.
#[no_mangle]
pub extern "C" fn glBindTexture(target: GLenum, texture: GLuint) {
    let c = ctx();
    let table = match target {
        GL_TEXTURE_2D => &mut c.bound_textures,
        GL_TEXTURE_2D_ARRAY => &mut c.bound_arrays,
        _ => { c.set_error(GL_INVALID_ENUM); return; }
    };
    if let Some(unit) = table.get_mut(c.active_texture_unit as usize) {
        *unit = texture;
    }
}

/// Upload texture image data.
#[no_mangle]
pub extern "C" fn glTexImage2D(
    target: GLenum, level: GLint, internal_format: GLint,
    width: GLsizei, height: GLsizei, _border: GLint,
    format: GLenum, typ: GLenum, data: *const GLvoid,
) {
    flush_pending_sw_draws();
    let c = ctx();
    if target != GL_TEXTURE_2D { c.set_error(GL_INVALID_ENUM); return; }
    // Half floats exist only as targets to draw into, not as an upload.
    let half_float = internal_format as GLenum == GL_RGBA16F
        || matches!(typ, GL_HALF_FLOAT | GL_HALF_FLOAT_OES);
    if half_float && !data.is_null() { c.set_error(GL_INVALID_OPERATION); return; }
    let unit = c.active_texture_unit as usize;
    if unit >= state::MAX_TEXTURE_UNITS { return; }
    let tex_id = c.bound_textures[unit];

    if width < 0 || height < 0 || (width as u64) * (height as u64) > u32::MAX as u64 / 4 {
        c.set_error(GL_INVALID_VALUE);
        return;
    }
    let pixel_size = match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        GL_LUMINANCE => 1,
        GL_ALPHA => 1,
        GL_LUMINANCE_ALPHA => 2,
        _ => 4,
    };
    let data_slice = if data.is_null() {
        None
    } else {
        let len = width as usize * height as usize * pixel_size;
        Some(unsafe { core::slice::from_raw_parts(data as *const u8, len) })
    };

    if !(0..texture::MAX_MIP_LEVELS as GLint).contains(&level) {
        c.set_error(GL_INVALID_VALUE);
        return;
    }
    if let Some(release) = drv_loader::drv().and_then(|d| d.drv_release_texture) {
        release(tex_id);
    }
    if level > 0 {
        if let Some(t) = c.textures.get_mut(tex_id) {
            t.define_level(level as usize, width as u32, height as u32, format, data_slice);
        }
        return;
    }
    c.textures.tex_image_2d(tex_id, width as u32, height as u32, format, data_slice);
    if let Some(t) = c.textures.get_mut(tex_id) { t.half_float = half_float; }
    targets::resized(c, tex_id, width as u32, height as u32);
}

/// Update a byte-format rectangle of the base texture, respecting row
/// alignment. Flush draws before replacing pixels referenced by a batch.
#[no_mangle]
pub extern "C" fn glTexSubImage2D(
    target: GLenum, level: GLint, xoffset: GLint, yoffset: GLint,
    width: GLsizei, height: GLsizei, format: GLenum, typ: GLenum, data: *const GLvoid,
) {
    flush_pending_sw_draws();
    let c = ctx();
    if target != GL_TEXTURE_2D || typ != GL_UNSIGNED_BYTE {
        c.set_error(GL_INVALID_ENUM);
        return;
    }
    let unit = c.active_texture_unit as usize;
    let Some(&id) = c.bound_textures.get(unit) else {
        c.set_error(GL_INVALID_OPERATION);
        return;
    };
    let Some(tex) = c.textures.get_mut(id) else {
        c.set_error(GL_INVALID_OPERATION);
        return;
    };
    match unsafe {
        tex.update_bytes(level, xoffset, yoffset, width, height, format, c.unpack_alignment, data)
    } {
        Ok(false) => return,
        Err(error) => { c.set_error(error); return; }
        Ok(true) => {}
    }
    let drv = drv_loader::drv();
    // Keep what the graphics card has drawn around the new part.
    if tex.rendered {
        let rect = [xoffset, yoffset, width, height].map(|v| v as u32);
        if drv.is_some_and(|d| targets::replace(d, id, tex, rect)) { return; }
    } else if drv.is_some_and(|d| {
        // A texture on the device only gets the new part.
        let rect = [xoffset, yoffset, width, height].map(|v| v as u32);
        targets::write_level(d, id, tex, level as usize, rect)
    }) {
        return;
    }
    if let Some(release) = drv.and_then(|d| d.drv_release_texture) {
        release(id);
    }
}

/// Set texture parameter.
#[no_mangle]
pub extern "C" fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint) {
    let c = ctx();
    let table = match target {
        GL_TEXTURE_2D => &c.bound_textures,
        GL_TEXTURE_2D_ARRAY => &c.bound_arrays,
        _ => { c.set_error(GL_INVALID_ENUM); return; }
    };
    let Some(&tex_id) = table.get(c.active_texture_unit as usize) else { return };
    if let Some(tex) = c.textures.get_mut(tex_id) {
        match pname {
            GL_TEXTURE_MIN_FILTER => tex.min_filter = param as u32,
            GL_TEXTURE_MAG_FILTER => tex.mag_filter = param as u32,
            GL_TEXTURE_WRAP_S => tex.wrap_s = param as u32,
            GL_TEXTURE_WRAP_T => tex.wrap_t = param as u32,
            GL_TEXTURE_MAX_LEVEL => tex.max_level = param.max(0) as usize,
            _ => {}
        }
    }
}

/// Set active texture unit.
#[no_mangle]
pub extern "C" fn glActiveTexture(texture: GLenum) {
    let unit = texture.wrapping_sub(GL_TEXTURE0);
    if (unit as usize) < state::MAX_TEXTURE_UNITS {
        ctx().active_texture_unit = unit;
    }
}

/// Generate mipmaps for the currently bound texture.
#[no_mangle]
pub extern "C" fn glGenerateMipmap(target: GLenum) {
    flush_pending_sw_draws();
    let c = ctx();
    if target != GL_TEXTURE_2D {
        c.set_error(GL_INVALID_ENUM);
        return;
    }
    let unit = c.active_texture_unit as usize;
    if unit >= state::MAX_TEXTURE_UNITS {
        return;
    }
    let tex_id = c.bound_textures[unit];
    if c.textures.get(tex_id).is_some_and(|t| t.stored != 0) {
        c.set_error(GL_INVALID_OPERATION);
        return;
    }
    if tex_id != 0 {
        c.textures.generate_mipmaps(tex_id);
        // Refresh the smaller levels on the device. If it has none yet, the
        // next draw uploads the texture again, with its levels.
        let texture = c.textures.get(tex_id).filter(|t| !t.rendered);
        let written = texture.zip(drv_loader::drv()).is_some_and(|(t, d)| {
            t.mip_count > 1 && t.mip_count <= t.max_level + 1 && (1..t.mip_count).all(|level| {
                t.level(level).is_some_and(|(_, w, h)| targets::write_level(d, tex_id, t, level, [0, 0, w, h]))
            })
        });
        if texture.is_some() && !written {
            if let Some(release) = drv_loader::drv().and_then(|d| d.drv_release_texture) {
                release(tex_id);
            }
        }
    }
}

// ══════════════════════════════════════════════════════════════════════════════
//  Shader Objects
// ══════════════════════════════════════════════════════════════════════════════

/// Create a shader object.
#[no_mangle]
pub extern "C" fn glCreateShader(shader_type: GLenum) -> GLuint {
    ctx().shaders.create_shader(shader_type)
}

/// Delete a shader object.
#[no_mangle]
pub extern "C" fn glDeleteShader(shader: GLuint) {
    ctx().shaders.delete_shader(shader);
}

/// Set shader source code.
#[no_mangle]
pub extern "C" fn glShaderSource(
    shader: GLuint, count: GLsizei,
    string: *const *const GLchar, length: *const GLint,
) {
    if string.is_null() || count <= 0 { return; }
    let c = ctx();

    let mut source = alloc::string::String::new();
    for i in 0..count as usize {
        let str_ptr = unsafe { *string.add(i) };
        if str_ptr.is_null() { continue; }

        let len = if length.is_null() {
            // Null-terminated
            let mut l = 0;
            unsafe { while *str_ptr.add(l) != 0 { l += 1; } }
            l
        } else {
            let l = unsafe { *length.add(i) };
            if l < 0 {
                let mut l = 0;
                unsafe { while *str_ptr.add(l) != 0 { l += 1; } }
                l
            } else {
                l as usize
            }
        };

        let slice = unsafe { core::slice::from_raw_parts(str_ptr, len) };
        if let Ok(s) = core::str::from_utf8(slice) {
            source.push_str(s);
        }
    }

    if let Some(s) = c.shaders.get_shader_mut(shader) {
        s.source = source;
    }
}

/// Compile a shader.
#[no_mangle]
pub extern "C" fn glCompileShader(shader: GLuint) {
    ctx().shaders.compile_shader(shader);
}

/// Query shader parameters.
#[no_mangle]
pub extern "C" fn glGetShaderiv(shader: GLuint, pname: GLenum, params: *mut GLint) {
    if params.is_null() { return; }
    let c = ctx();
    let val = match c.shaders.get_shader(shader) {
        Some(s) => match pname {
            GL_COMPILE_STATUS => if s.compiled { 1 } else { 0 },
            GL_SHADER_TYPE => s.shader_type as i32,
            GL_INFO_LOG_LENGTH => s.info_log.len() as i32 + 1,
            _ => 0,
        },
        None => 0,
    };
    unsafe { *params = val; }
}

/// Get shader info log.
#[no_mangle]
pub extern "C" fn glGetShaderInfoLog(
    shader: GLuint, max_length: GLsizei,
    length: *mut GLsizei, info_log: *mut GLchar,
) {
    let c = ctx();
    let log = match c.shaders.get_shader(shader) {
        Some(s) => &s.info_log,
        None => return,
    };
    let copy_len = log.len().min((max_length as usize).saturating_sub(1));
    if !info_log.is_null() && copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(log.as_ptr(), info_log, copy_len);
            *info_log.add(copy_len) = 0;
        }
    }
    if !length.is_null() {
        unsafe { *length = copy_len as i32; }
    }
}

// ══════════════════════════════════════════════════════════════════════════════
//  Program Objects
// ══════════════════════════════════════════════════════════════════════════════

/// Create a program object.
#[no_mangle]
pub extern "C" fn glCreateProgram() -> GLuint {
    flush_pending_sw_draws();
    ctx().shaders.create_program()
}

/// Delete a program object.
#[no_mangle]
pub extern "C" fn glDeleteProgram(program: GLuint) {
    flush_pending_sw_draws();
    ctx().shaders.delete_program(program);
}

/// Attach a shader to a program.
#[no_mangle]
pub extern "C" fn glAttachShader(program: GLuint, shader: GLuint) {
    let c = ctx();
    let shader_type = match c.shaders.get_shader(shader) {
        Some(s) => s.shader_type,
        None => return,
    };
    if let Some(prog) = c.shaders.get_program_mut(program) {
        match shader_type {
            GL_VERTEX_SHADER => prog.vertex_shader = shader,
            GL_FRAGMENT_SHADER => prog.fragment_shader = shader,
            _ => {}
        }
    }
}

/// Link a program.
#[no_mangle]
pub extern "C" fn glLinkProgram(program: GLuint) {
    flush_pending_sw_draws();
    ctx().shaders.link_program(program);
}

/// Use a program for rendering.
#[no_mangle]
pub extern "C" fn glUseProgram(program: GLuint) {
    let c = ctx();
    c.current_program = program;

    if unsafe { USE_HW_BACKEND } {
        if let Some(prog) = c.shaders.get_program(program) {
            if prog.hw_program_id != 0 {
                if let Some(drv) = drv_loader::drv() {
                    (drv.drv_use_program)(prog.hw_program_id);
                }
            }
        }
    }
}

/// Query program parameters.
#[no_mangle]
pub extern "C" fn glGetProgramiv(program: GLuint, pname: GLenum, params: *mut GLint) {
    if params.is_null() { return; }
    let c = ctx();
    let val = match c.shaders.get_program(program) {
        Some(p) => match pname {
            GL_LINK_STATUS => if p.linked { 1 } else { 0 },
            GL_INFO_LOG_LENGTH => p.info_log.len() as i32 + 1,
            _ => 0,
        },
        None => 0,
    };
    unsafe { *params = val; }
}

/// Get program info log.
#[no_mangle]
pub extern "C" fn glGetProgramInfoLog(
    program: GLuint, max_length: GLsizei,
    length: *mut GLsizei, info_log: *mut GLchar,
) {
    let c = ctx();
    let log = match c.shaders.get_program(program) {
        Some(p) => &p.info_log,
        None => return,
    };
    let copy_len = log.len().min((max_length as usize).saturating_sub(1));
    if !info_log.is_null() && copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(log.as_ptr(), info_log, copy_len);
            *info_log.add(copy_len) = 0;
        }
    }
    if !length.is_null() {
        unsafe { *length = copy_len as i32; }
    }
}

// ══════════════════════════════════════════════════════════════════════════════
//  Uniforms & Attributes
// ══════════════════════════════════════════════════════════════════════════════

/// Get the location of a uniform variable.
#[no_mangle]
pub extern "C" fn glGetUniformLocation(program: GLuint, name: *const GLchar) -> GLint {
    if name.is_null() { return -1; }
    let name_str = unsafe { cstr_to_str(name) };
    let c = ctx();
    match c.shaders.get_program(program) {
        Some(p) => {
            for u in &p.uniforms {
                if u.name == name_str { return u.location; }
            }
            -1
        }
        None => -1,
    }
}

/// Get the location of an attribute variable.
#[no_mangle]
pub extern "C" fn glGetAttribLocation(program: GLuint, name: *const GLchar) -> GLint {
    if name.is_null() { return -1; }
    let name_str = unsafe { cstr_to_str(name) };
    let c = ctx();
    match c.shaders.get_program(program) {
        Some(p) => {
            for a in &p.attributes {
                if a.name == name_str { return a.location; }
            }
            -1
        }
        None => -1,
    }
}

/// Bind an attribute to a specific location.
#[no_mangle]
pub extern "C" fn glBindAttribLocation(program: GLuint, index: GLuint, name: *const GLchar) {
    if index as usize >= state::MAX_VERTEX_ATTRIBS {
        ctx().set_error(GL_INVALID_VALUE);
        return;
    }
    if name.is_null() { return; }
    let name_str = unsafe { cstr_to_str(name) };
    let c = ctx();
    if let Some(p) = c.shaders.get_program_mut(program) {
        // Change only the requested binding. The linked locations stay valid until relink.
        if let Some((_, location)) = p.attrib_bindings.iter_mut().find(|(n, _)| n == name_str) {
            *location = index as i32;
        } else {
            p.attrib_bindings.push((alloc::string::String::from(name_str), index as i32));
        }
    }
}

/// Set a 1-int uniform (typically for sampler bindings).
#[no_mangle]
pub extern "C" fn glUniform1i(location: GLint, v0: GLint) {
    set_uniform_floats(location, &[v0 as f32, 0.0, 0.0, 0.0]);
    // Also set sampler unit
    let c = ctx();
    let prog_id = c.current_program;
    if let Some(p) = c.shaders.get_program_mut(prog_id) {
        if let Some(u) = p.uniforms.iter_mut().find(|u| u.location == location) {
            u.sampler_unit = v0;
        }
    }
}

/// Set a 1-float uniform.
#[no_mangle]
pub extern "C" fn glUniform1f(location: GLint, v0: GLfloat) {
    set_uniform_floats(location, &[v0, v0, v0, v0]);
}

/// Set a 2-float uniform.
#[no_mangle]
pub extern "C" fn glUniform2f(location: GLint, v0: GLfloat, v1: GLfloat) {
    set_uniform_floats(location, &[v0, v1, 0.0, 0.0]);
}

/// Set a 3-float uniform.
#[no_mangle]
pub extern "C" fn glUniform3f(location: GLint, v0: GLfloat, v1: GLfloat, v2: GLfloat) {
    set_uniform_floats(location, &[v0, v1, v2, 0.0]);
}

/// Set a 4-float uniform.
#[no_mangle]
pub extern "C" fn glUniform4f(location: GLint, v0: GLfloat, v1: GLfloat, v2: GLfloat, v3: GLfloat) {
    set_uniform_floats(location, &[v0, v1, v2, v3]);
}

/// Set a 4x4 matrix uniform.
#[no_mangle]
pub extern "C" fn glUniformMatrix4fv(
    location: GLint, _count: GLsizei, _transpose: GLboolean, value: *const GLfloat,
) {
    if value.is_null() { return; }
    let vals = unsafe { core::slice::from_raw_parts(value, 16) };
    let c = ctx();
    let prog_id = c.current_program;
    if let Some(p) = c.shaders.get_program_mut(prog_id) {
        if let Some(u) = p.uniforms.iter_mut().find(|u| u.location == location) {
            u.value[..16].copy_from_slice(vals);
        }
    }
}

/// Enable a vertex attribute array.
#[no_mangle]
pub extern "C" fn glEnableVertexAttribArray(index: GLuint) {
    let c = ctx();
    if (index as usize) < state::MAX_VERTEX_ATTRIBS {
        c.attribs[index as usize].enabled = true;
    }
}

/// Disable a vertex attribute array.
#[no_mangle]
pub extern "C" fn glDisableVertexAttribArray(index: GLuint) {
    let c = ctx();
    if (index as usize) < state::MAX_VERTEX_ATTRIBS {
        c.attribs[index as usize].enabled = false;
    }
}

/// Define a vertex attribute pointer.
#[no_mangle]
pub extern "C" fn glVertexAttribPointer(
    index: GLuint, size: GLint, type_: GLenum,
    normalized: GLboolean, stride: GLsizei, pointer: *const GLvoid,
) {
    let c = ctx();
    if (index as usize) >= state::MAX_VERTEX_ATTRIBS { return; }
    c.attribs[index as usize] = state::VertexAttrib {
        enabled: c.attribs[index as usize].enabled,
        size,
        typ: type_,
        normalized: normalized != 0,
        stride,
        offset: pointer as usize,
        buffer_id: c.bound_array_buffer,
    };
}

// ══════════════════════════════════════════════════════════════════════════════
//  Draw Calls
// ══════════════════════════════════════════════════════════════════════════════

/// Draw primitives from array data.
#[no_mangle]
pub extern "C" fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei) {
    draw::draw_arrays(ctx(), mode, first, count);
}

/// Draw indexed primitives.
#[no_mangle]
pub extern "C" fn glDrawElements(
    mode: GLenum, count: GLsizei, type_: GLenum, indices: *const GLvoid,
) {
    draw::draw_elements(ctx(), mode, count, type_, indices as usize);
}

// ══════════════════════════════════════════════════════════════════════════════
//  Framebuffer Objects
// ══════════════════════════════════════════════════════════════════════════════

/// Generate framebuffer names.
#[no_mangle]
pub extern "C" fn glGenFramebuffers(n: GLsizei, framebuffers: *mut GLuint) {
    if n <= 0 || framebuffers.is_null() { return; }
    let c = ctx();
    for i in 0..n as usize {
        let id = c.next_fbo_id;
        c.next_fbo_id += 1;
        c.fbos.push(state::FboState {
            id,
            color_tex: 0,
            depth_tex: 0,
            depth_renderbuffer: 0,
            width: 0,
            height: 0,
        });
        unsafe { *framebuffers.add(i) = id; }
    }
}

/// Delete framebuffer objects.
#[no_mangle]
pub extern "C" fn glDeleteFramebuffers(n: GLsizei, framebuffers: *const GLuint) {
    flush_pending_sw_draws();
    if n <= 0 || framebuffers.is_null() { return; }
    let c = ctx();
    for i in 0..n as usize {
        let id = unsafe { *framebuffers.add(i) };
        c.fbos.retain(|f| f.id != id);
        if c.bound_framebuffer == id {
            c.bound_framebuffer = 0;
        }
    }
}

/// Bind a framebuffer (0 = default framebuffer).
///
/// In HW mode, binding a non-zero FBO with a depth texture attachment
/// switches the virgl render target to the shadow depth FBO.
/// Binding 0 restores the main color+depth render target.
#[no_mangle]
pub extern "C" fn glBindFramebuffer(_target: GLenum, framebuffer: GLuint) {
    flush_pending_sw_draws();
    ctx().bound_framebuffer = framebuffer;
}

/// Attach a texture to a framebuffer.
#[no_mangle]
pub extern "C" fn glFramebufferTexture2D(
    _target: GLenum, attachment: GLenum,
    _textarget: GLenum, texture: GLuint, _level: GLint,
) {
    flush_pending_sw_draws();
    let c = ctx();
    let fbo_id = c.bound_framebuffer;
    if fbo_id == 0 { return; } // can't attach to default FBO

    // Get texture dimensions
    let (tw, th) = if texture != 0 {
        c.textures.get(texture).map_or((0, 0), |t| (t.width, t.height))
    } else {
        (0, 0)
    };

    // The driver allocates textures for drawing differently. Drop a copy it
    // may already have for sampling, the next use creates the right one.
    if let Some(t) = c.textures.get_mut(texture) {
        if !t.rendered {
            t.rendered = true;
            if let Some(release) = drv_loader::drv().and_then(|d| d.drv_release_texture) {
                release(texture);
            }
        }
    }

    if let Some(fbo) = c.fbos.iter_mut().find(|f| f.id == fbo_id) {
        match attachment {
            GL_COLOR_ATTACHMENT0 => {
                fbo.color_tex = texture;
                if tw > 0 { fbo.width = tw; fbo.height = th; }
            }
            GL_DEPTH_ATTACHMENT => {
                fbo.depth_tex = texture;
                if tw > 0 { fbo.width = tw; fbo.height = th; }
            }
            _ => {}
        }
    }
}

/// Check framebuffer completeness.
#[no_mangle]
pub extern "C" fn glCheckFramebufferStatus(_target: GLenum) -> GLenum {
    let c = ctx();
    if c.bound_framebuffer == 0 {
        return GL_FRAMEBUFFER_COMPLETE;
    }
    if !targets::available() {
        GL_FRAMEBUFFER_UNSUPPORTED
    } else if framebuffer::current_target(c).is_some() {
        if targets::sync(c) { GL_FRAMEBUFFER_COMPLETE } else { GL_FRAMEBUFFER_UNSUPPORTED }
    } else {
        GL_INVALID_FRAMEBUFFER_OPERATION
    }
}

/// Read pixels from the framebuffer.
#[no_mangle]
pub extern "C" fn glReadPixels(
    x: GLint, y: GLint, width: GLsizei, height: GLsizei,
    format: GLenum, _type: GLenum, pixels: *mut GLvoid,
) {
    if pixels.is_null() { return; }
    flush_pending_sw_draws();
    keep_picture();
    let c = ctx();
    let fb_w = c.default_fb.width as i32;
    let dst = pixels as *mut u8;

    let pixel_size: usize = match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        _ => 4,
    };

    for row in 0..height {
        for col in 0..width {
            let sx = x + col;
            let sy = y + row;
            if sx < 0 || sy < 0 || sx >= fb_w || sy >= c.default_fb.height as i32 {
                continue;
            }
            let argb = c.default_fb.color[(sy as u32 * c.default_fb.width + sx as u32) as usize];
            let offset = ((row * width + col) as usize) * pixel_size;
            let r = ((argb >> 16) & 0xFF) as u8;
            let g = ((argb >> 8) & 0xFF) as u8;
            let b = (argb & 0xFF) as u8;
            let a = ((argb >> 24) & 0xFF) as u8;
            unsafe {
                *dst.add(offset) = r;
                *dst.add(offset + 1) = g;
                *dst.add(offset + 2) = b;
                if pixel_size == 4 {
                    *dst.add(offset + 3) = a;
                }
            }
        }
    }
}

/// Flush pending operations (no-op for SW rasterizer).
#[no_mangle]
pub extern "C" fn glFlush() {
    flush_pending_sw_draws();
}

/// Finish all pending operations (no-op for SW rasterizer).
#[no_mangle]
pub extern "C" fn glFinish() {
    flush_pending_sw_draws();
}

// ══════════════════════════════════════════════════════════════════════════════
//  Anti-Aliasing
// ══════════════════════════════════════════════════════════════════════════════

/// Enable or disable FXAA post-process (0 = off, non-zero = on).
#[no_mangle]
pub extern "C" fn gl_set_fxaa(enabled: u32) {
    ctx().fxaa_enabled = enabled != 0;
}

/// Set the desired display refresh rate used for adaptive mip bias.
#[no_mangle]
pub extern "C" fn gl_set_target_refresh_hz(refresh_hz: u32) {
    ctx().target_refresh_hz = refresh_hz.clamp(30, 240);
}

/// Enable CPU-side material ray/raycast polish for specialized software paths.
///
/// Temporarily a no-op: the raytrace path is disabled globally until it is
/// stable enough to re-enable.
#[no_mangle]
pub extern "C" fn gl_set_cpu_raytrace_mode(_enabled: u32) {
    unsafe {
        CPU_RAYTRACE_MODE = 0;
    }
}

/// Fast software sky fill used by voxel scenes.
///
/// Parameter layout:
/// top rgb, horizon rgb, bottom rgb, sun dir rgb, sun color rgb,
/// sun size, sun opacity, camera fwd rgb, camera right rgb, camera up rgb,
/// tan half fov, aspect.
#[no_mangle]
pub extern "C" fn gl_forger_sky_fill(params: *const f32, len: u32) {
    if params.is_null() || len < 28 {
        return;
    }
    flush_pending_sw_draws();
    let p = unsafe { core::slice::from_raw_parts(params, len as usize) };
    let c = ctx();
    let Some(target) = framebuffer::current_target(c) else {
        return;
    };
    if !target.has_color || target.width == 0 || target.height == 0 {
        return;
    }

    let top = [p[0], p[1], p[2]];
    let horizon = [p[3], p[4], p[5]];
    let bottom = [p[6], p[7], p[8]];
    let sun_dir = [p[9], p[10], p[11]];
    let sun_color = [p[12], p[13], p[14]];
    let sun_size = p[15];
    let sun_opacity = p[16];
    let cam_fwd = [p[17], p[18], p[19]];
    let cam_right = [p[20], p[21], p[22]];
    let cam_up = [p[23], p[24], p[25]];
    let tan_half_fov = p[26];
    let aspect = p[27];

    let width = target.width as usize;
    let height = target.height as usize;
    let inv_w = 2.0 / target.width as f32;
    let inv_h = 2.0 / target.height as f32;
    let color = unsafe { core::slice::from_raw_parts_mut(target.color_ptr, width * height) };

    for y in 0..height {
        let vpos_y = 1.0 - (y as f32 + 0.5) * inv_h;
        let row = y * width;
        for x in 0..width {
            let vpos_x = (x as f32 + 0.5) * inv_w - 1.0;
            let mut rx = cam_fwd[0] + vpos_x * cam_right[0] * tan_half_fov * aspect
                + vpos_y * cam_up[0] * tan_half_fov;
            let mut ry = cam_fwd[1] + vpos_x * cam_right[1] * tan_half_fov * aspect
                + vpos_y * cam_up[1] * tan_half_fov;
            let mut rz = cam_fwd[2] + vpos_x * cam_right[2] * tan_half_fov * aspect
                + vpos_y * cam_up[2] * tan_half_fov;
            let len_sq = rx * rx + ry * ry + rz * rz;
            if len_sq > 1e-12 {
                let inv_len = 1.0 / rasterizer::math::sqrt(len_sq);
                rx *= inv_len;
                ry *= inv_len;
                rz *= inv_len;
            }

            let elevation = ry;
            let t_up = (elevation * 2.5).clamp(0.0, 1.0);
            let t_down = (-elevation * 4.0).clamp(0.0, 1.0);
            let mut r = horizon[0] + (top[0] - horizon[0]) * t_up;
            let mut g = horizon[1] + (top[1] - horizon[1]) * t_up;
            let mut b = horizon[2] + (top[2] - horizon[2]) * t_up;
            r = r + (bottom[0] - r) * t_down;
            g = g + (bottom[1] - g) * t_down;
            b = b + (bottom[2] - b) * t_down;

            let sun_dot = rx * sun_dir[0] + ry * sun_dir[1] + rz * sun_dir[2];
            let sun_t = ((sun_dot - sun_size) / (1.0 - sun_size + 0.001) * 3.0)
                .clamp(0.0, 1.0)
                * sun_opacity;
            r = r + (sun_color[0] - r) * sun_t;
            g = g + (sun_color[1] - g) * sun_t;
            b = b + (sun_color[2] - b) * sun_t;

            let glow_size = sun_size - 0.04;
            let glow_t = ((sun_dot - glow_size) / (1.0 - glow_size + 0.001))
                .clamp(0.0, 1.0)
                * sun_opacity;
            let glow = glow_t * glow_t * 0.4;
            r = r + (sun_color[0] - r) * glow;
            g = g + (sun_color[1] - g) * glow;
            b = b + (sun_color[2] - b) * glow;

            let ri = (r.clamp(0.0, 1.0) * 255.0) as u32;
            let gi = (g.clamp(0.0, 1.0) * 255.0) as u32;
            let bi = (b.clamp(0.0, 1.0) * 255.0) as u32;
            color[row + x] = 0xFF000000 | (ri << 16) | (gi << 8) | bi;
        }
    }
}

// ══════════════════════════════════════════════════════════════════════════════
//  Backend Selection
// ══════════════════════════════════════════════════════════════════════════════

/// Switch between hardware and software rasterizer at runtime.
/// 0 = software, non-zero = hardware (only if a .drv was loaded).
#[no_mangle]
pub extern "C" fn gl_set_hw_backend(enabled: u32) {
    flush_pending_sw_draws();
    let want_hw = enabled != 0;
    if want_hw == unsafe { USE_HW_BACKEND } { return; }
    let c = ctx();
    if c.shadow_pass_active { c.set_error(GL_INVALID_OPERATION); return; }
    let Some(driver) = drv_loader::drv() else { return };
    if want_hw {
        let fb = &c.default_fb;
        if !unsafe { PRESENTABLE } || !driver.drv_resize.is_some_and(|resize| resize(fb.width, fb.height) != 0) {
            return;
        }
        (driver.drv_set_viewport)(c.viewport_x as u32, c.viewport_y as u32, c.viewport_w as u32, c.viewport_h as u32);
    } else {
        (driver.drv_flush)();
        keep_picture();
    }
    c.shadow_map_ready = false;
    unsafe { USE_HW_BACKEND = want_hw; }
}

/// Query whether the hardware backend is currently active.
/// Returns 1 if HW, 0 if SW.
#[no_mangle]
pub extern "C" fn gl_get_hw_backend() -> u32 {
    if unsafe { USE_HW_BACKEND } { 1 } else { 0 }
}

/// Query whether a hardware 3D driver is available (regardless of current mode).
/// Returns 1 if available, 0 if not.
#[no_mangle]
pub extern "C" fn gl_has_hw_backend() -> u32 {
    if drv_loader::is_loaded() { 1 } else { 0 }
}

/// Begin shadow pass. Call this before drawing the scene.
/// The light looks from `(lx,ly,lz)` toward `(tx,ty,tz)`.
/// `radius` controls the shadow volume extent (how far the light "sees").
///
/// Returns 1 if shadow pass started.
#[no_mangle]
pub extern "C" fn gl_shadow_pass_begin(
    lx: f32, ly: f32, lz: f32,
    tx: f32, ty: f32, tz: f32,
    radius: f32,
) -> u32 {
    shadow::begin_pass(lx, ly, lz, tx, ty, tz, radius)
}

/// End shadow pass. Restores normal rendering.
/// After this, shadow map is automatically available for the main pass.
#[no_mangle]
pub extern "C" fn gl_shadow_pass_end() {
    shadow::end_pass();
}

/// Query the light MVP matrix (16 floats, column-major).
/// Apps can pass this to their shader as a uniform for shadow projection.
/// Returns null if no shadow map is active.
#[no_mangle]
pub extern "C" fn gl_shadow_get_light_mvp() -> *const f32 {
    let c = ctx();
    if c.shadow_map_ready || c.shadow_pass_active {
        c.shadow_light_mvp.as_ptr()
    } else {
        core::ptr::null()
    }
}

/// Query whether a shadow map is available for the current frame.
/// Returns 1 if shadow pass was completed, 0 otherwise.
#[no_mangle]
pub extern "C" fn gl_shadow_available() -> u32 {
    if ctx().shadow_map_ready { 1 } else { 0 }
}

/// Get the shadow map texture unit (always 7).
/// Apps use this with glUniform1i(shadowSamplerLoc, gl_shadow_get_unit()).
#[no_mangle]
pub extern "C" fn gl_shadow_get_unit() -> u32 {
    7
}

/// Get the GL texture id of the internally managed shadow depth map.
#[no_mangle]
pub extern "C" fn gl_shadow_get_texture() -> u32 {
    ctx().shadow_depth_tex_id
}

/// Get the configured shadow map size in pixels.
#[no_mangle]
pub extern "C" fn gl_shadow_get_map_size() -> u32 {
    ctx().shadow_map_size.now(unsafe { USE_HW_BACKEND })
}

/// Wish for a shadow map of 1024, 2048 or 4096 pixels from the next pass on.
/// The rasterizer stays at 1024, and so does a driver that cannot make a
/// larger one. Returns the size that is used now.
#[no_mangle]
pub extern "C" fn gl_shadow_set_map_size(size: u32) -> u32 {
    if !ctx().shadow_pass_active {
        ctx().shadow_map_size.wish(size);
    }
    gl_shadow_get_map_size()
}

// ══════════════════════════════════════════════════════════════════════════════
//  Math Functions (FPU/SSE accelerated, usable by any app)
// ══════════════════════════════════════════════════════════════════════════════

/// Sine via x87 `fsin` (IEEE 754 exact).
#[no_mangle]
pub extern "C" fn gl_math_sin(x: f32) -> f32 { rasterizer::math::sin(x) }

/// Cosine via x87 `fcos` (IEEE 754 exact).
#[no_mangle]
pub extern "C" fn gl_math_cos(x: f32) -> f32 { rasterizer::math::cos(x) }

/// Tangent via x87 `fptan`.
#[no_mangle]
pub extern "C" fn gl_math_tan(x: f32) -> f32 { rasterizer::math::tan(x) }

/// Square root via SSE2 `sqrtss` (IEEE 754 exact).
#[no_mangle]
pub extern "C" fn gl_math_sqrt(x: f32) -> f32 { rasterizer::math::sqrt(x) }

/// Absolute value via sign-bit clear.
#[no_mangle]
pub extern "C" fn gl_math_abs(x: f32) -> f32 { rasterizer::math::abs(x) }

/// Power function x^y via x87 FPU.
#[no_mangle]
pub extern "C" fn gl_math_pow(base: f32, exp: f32) -> f32 { rasterizer::math::pow(base, exp) }

/// Base-2 logarithm via x87 `fyl2x`.
#[no_mangle]
pub extern "C" fn gl_math_log2(x: f32) -> f32 { rasterizer::math::log2(x) }

/// Base-2 exponential via x87 `f2xm1` + `fscale`.
#[no_mangle]
pub extern "C" fn gl_math_exp2(x: f32) -> f32 { rasterizer::math::exp2(x) }

/// Floor via x87 rounding.
#[no_mangle]
pub extern "C" fn gl_math_floor(x: f32) -> f32 { rasterizer::math::floor(x) }

/// Ceiling via x87 rounding.
#[no_mangle]
pub extern "C" fn gl_math_ceil(x: f32) -> f32 { rasterizer::math::ceil(x) }

/// Clamp to [lo, hi].
#[no_mangle]
pub extern "C" fn gl_math_clamp(x: f32, lo: f32, hi: f32) -> f32 { rasterizer::math::clamp(x, lo, hi) }

/// Linear interpolation.
#[no_mangle]
pub extern "C" fn gl_math_lerp(a: f32, b: f32, t: f32) -> f32 { rasterizer::math::lerp(a, b, t) }

// ══════════════════════════════════════════════════════════════════════════════
//  Internal Helpers
// ══════════════════════════════════════════════════════════════════════════════

/// Set uniform float values.
fn set_uniform_floats(location: GLint, vals: &[f32]) {
    let c = ctx();
    let prog_id = c.current_program;
    if let Some(p) = c.shaders.get_program_mut(prog_id) {
        if let Some(u) = p.uniforms.iter_mut().find(|u| u.location == location) {
            for (i, &v) in vals.iter().enumerate() {
                if i < 16 { u.value[i] = v; }
            }
        }
    }
}

/// Convert a C string pointer to a &str.
unsafe fn cstr_to_str<'a>(ptr: *const u8) -> &'a str {
    let mut len = 0;
    while *ptr.add(len) != 0 { len += 1; }
    let slice = core::slice::from_raw_parts(ptr, len);
    core::str::from_utf8(slice).unwrap_or("")
}

// ══════════════════════════════════════════════════════════════════════════════
//  Physics Engine
// ══════════════════════════════════════════════════════════════════════════════

static mut PHYSICS_WORLD: Option<physics::PhysicsWorld> = None;

fn phys() -> &'static mut physics::PhysicsWorld {
    unsafe {
        if PHYSICS_WORLD.is_none() {
            PHYSICS_WORLD = Some(physics::PhysicsWorld::new());
        }
        PHYSICS_WORLD.as_mut().unwrap()
    }
}

/// Create/reset the physics world. Returns 1 on success.
#[no_mangle]
pub extern "C" fn gl_physics_create_world() -> u32 {
    unsafe { PHYSICS_WORLD = Some(physics::PhysicsWorld::new()); }
    1
}

/// Set the gravity vector (default: 0, -9.81, 0).
#[no_mangle]
pub extern "C" fn gl_physics_set_gravity(gx: f32, gy: f32, gz: f32) {
    phys().gravity = physics::Vec3::new(gx, gy, gz);
}

/// Step the simulation by `dt` seconds.
#[no_mangle]
pub extern "C" fn gl_physics_step(dt: f32) {
    phys().step(dt);
}

/// Add a sphere body. Returns body ID.
#[no_mangle]
pub extern "C" fn gl_physics_add_sphere(mass: f32, radius: f32, x: f32, y: f32, z: f32) -> u32 {
    phys().add_sphere(mass, radius, x, y, z)
}

/// Add an infinite plane (static). Returns body ID.
#[no_mangle]
pub extern "C" fn gl_physics_add_plane(nx: f32, ny: f32, nz: f32, d: f32) -> u32 {
    phys().add_plane(nx, ny, nz, d)
}

/// Add an axis-aligned box body. Returns body ID.
#[no_mangle]
pub extern "C" fn gl_physics_add_box(mass: f32, hx: f32, hy: f32, hz: f32, x: f32, y: f32, z: f32) -> u32 {
    phys().add_box(mass, hx, hy, hz, x, y, z)
}

/// Set body velocity.
#[no_mangle]
pub extern "C" fn gl_physics_set_velocity(id: u32, vx: f32, vy: f32, vz: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.velocity = physics::Vec3::new(vx, vy, vz);
        b.wake();
    }
}

/// Set body position.
#[no_mangle]
pub extern "C" fn gl_physics_set_position(id: u32, x: f32, y: f32, z: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.position = physics::Vec3::new(x, y, z);
        b.wake();
    }
}

/// Get body position. Writes to out_x/y/z pointers.
#[no_mangle]
pub extern "C" fn gl_physics_get_position(id: u32, out_x: *mut f32, out_y: *mut f32, out_z: *mut f32) {
    if let Some(b) = phys().bodies.get(id as usize) {
        if !out_x.is_null() { unsafe { *out_x = b.position.x; } }
        if !out_y.is_null() { unsafe { *out_y = b.position.y; } }
        if !out_z.is_null() { unsafe { *out_z = b.position.z; } }
    }
}

/// Get body velocity. Writes to out pointers.
#[no_mangle]
pub extern "C" fn gl_physics_get_velocity(id: u32, out_x: *mut f32, out_y: *mut f32, out_z: *mut f32) {
    if let Some(b) = phys().bodies.get(id as usize) {
        if !out_x.is_null() { unsafe { *out_x = b.velocity.x; } }
        if !out_y.is_null() { unsafe { *out_y = b.velocity.y; } }
        if !out_z.is_null() { unsafe { *out_z = b.velocity.z; } }
    }
}

/// Set coefficient of restitution (bounciness, 0.0..1.0).
#[no_mangle]
pub extern "C" fn gl_physics_set_restitution(id: u32, e: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.restitution = e;
        b.wake();
    }
}

/// Set body mass (0 = static/immovable).
#[no_mangle]
pub extern "C" fn gl_physics_set_mass(id: u32, mass: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.mass = mass;
        b.inv_mass = if mass <= 0.0 { 0.0 } else { 1.0 / mass };
        b.use_gravity = mass > 0.0;
        b.wake();
    }
}

/// Apply a force to a body (accumulated until next step).
#[no_mangle]
pub extern "C" fn gl_physics_apply_force(id: u32, fx: f32, fy: f32, fz: f32) {
    phys().apply_force(id, fx, fy, fz);
}

/// Apply an impulse (instant velocity change).
#[no_mangle]
pub extern "C" fn gl_physics_apply_impulse(id: u32, ix: f32, iy: f32, iz: f32) {
    phys().apply_impulse(id, ix, iy, iz);
}

/// Set angular velocity around Y axis (backward compat).
#[no_mangle]
pub extern "C" fn gl_physics_set_angular_vel_y(id: u32, omega: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.angular_vel.y = omega;
        b.wake();
    }
}

/// Get current Y rotation angle (extracted from quaternion).
#[no_mangle]
pub extern "C" fn gl_physics_get_rotation_y(id: u32) -> f32 {
    phys().bodies.get(id as usize).map_or(0.0, |b| b.orientation.rotation_y())
}

/// Set full 3D angular velocity (rad/s).
#[no_mangle]
pub extern "C" fn gl_physics_set_angular_velocity(id: u32, wx: f32, wy: f32, wz: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.angular_vel = physics::Vec3::new(wx, wy, wz);
        b.wake();
    }
}

/// Get orientation quaternion. Writes (w, x, y, z) to output pointers.
#[no_mangle]
pub extern "C" fn gl_physics_get_orientation(id: u32, out_w: *mut f32, out_x: *mut f32, out_y: *mut f32, out_z: *mut f32) {
    if let Some(b) = phys().bodies.get(id as usize) {
        if !out_w.is_null() { unsafe { *out_w = b.orientation.w; } }
        if !out_x.is_null() { unsafe { *out_x = b.orientation.x; } }
        if !out_y.is_null() { unsafe { *out_y = b.orientation.y; } }
        if !out_z.is_null() { unsafe { *out_z = b.orientation.z; } }
    }
}

/// Set angular damping factor (0.0 = no damping, ~2.0 = moderate, ~5.0 = heavy).
#[no_mangle]
pub extern "C" fn gl_physics_set_angular_damping(id: u32, damping: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.angular_damping = damping;
        b.wake();
    }
}

/// Set linear damping factor (air resistance).
#[no_mangle]
pub extern "C" fn gl_physics_set_linear_damping(id: u32, damping: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.linear_damping = damping;
        b.wake();
    }
}

/// Enable a soft-body response for a rigid collider.
///
/// `softness` controls how much contacts excite visible deformation.
/// `recovery` is the spring strength pulling the body back to rest.
/// `max_deformation` clamps the per-axis squash/stretch amount.
#[no_mangle]
pub extern "C" fn gl_physics_set_soft_body(id: u32, softness: f32, recovery: f32, max_deformation: f32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        let enabled = softness > 0.0 && max_deformation > 0.0;
        b.soft_body = enabled;
        b.softness = if softness > 0.0 { softness } else { 0.0 };
        b.deformation_recovery = if recovery > 0.0 { recovery } else { 0.0 };
        b.max_deformation = if max_deformation > 0.0 { max_deformation } else { 0.0 };
        if !enabled {
            b.deformation = physics::Vec3::ZERO;
            b.deformation_velocity = physics::Vec3::ZERO;
        }
        b.wake();
    }
}

/// Query the current per-axis deformation scale for rendering.
#[no_mangle]
pub extern "C" fn gl_physics_get_deformation_scale(
    id: u32,
    out_x: *mut f32,
    out_y: *mut f32,
    out_z: *mut f32,
) {
    if let Some(b) = phys().bodies.get(id as usize) {
        let sx = (1.0 + b.deformation.x).max(0.2);
        let sy = (1.0 + b.deformation.y).max(0.2);
        let sz = (1.0 + b.deformation.z).max(0.2);
        if !out_x.is_null() { unsafe { *out_x = sx; } }
        if !out_y.is_null() { unsafe { *out_y = sy; } }
        if !out_z.is_null() { unsafe { *out_z = sz; } }
    }
}

/// Set whether body is affected by gravity.
#[no_mangle]
pub extern "C" fn gl_physics_set_use_gravity(id: u32, use_grav: u32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.use_gravity = use_grav != 0;
        b.wake();
    }
}

/// Set body active/inactive.
#[no_mangle]
pub extern "C" fn gl_physics_set_active(id: u32, active: u32) {
    if let Some(b) = phys().bodies.get_mut(id as usize) {
        b.active = active != 0;
        if b.active {
            b.wake();
        }
    }
}

/// Update the distance parameter of a plane collider.
#[no_mangle]
pub extern "C" fn gl_physics_set_plane_d(id: u32, d: f32) {
    phys().set_plane_d(id, d);
}

/// Get number of bodies in the world.
#[no_mangle]
pub extern "C" fn gl_physics_body_count() -> u32 {
    phys().bodies.len() as u32
}
