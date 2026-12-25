// SPDX-License-Identifier: MIT
//! Textures that a program draws into and samples afterwards, textures with
//! smaller levels, and samplers with their own wrap mode.
//!
//! Row zero of a rendered texture is its top row, as in the main target and
//! the shadow map: `v = 0.5 - 0.5 * y` finds the point drawn at `y`.
//! All entries are optional for callers. Programs that never bind another
//! target see the same commands as before.

use super::*;

const PIPE_FORMAT_R16G16B16A16_FLOAT: u32 = 94;
const VIEW_RED: u32 = (5 << 9) | (PIPE_TEXTURE_2D << 24);

/// Kinds of `drv_target_create_v1`.
const RGBA8: u32 = 0;
const RGBA16F: u32 = 1;
const DEPTH: u32 = 2;

/// Create the texture `id` or return it if it exists with this shape.
/// The result is its resource, 0 on failure. `pixels` is null or holds the
/// first content of an RGBA8 texture, which is ignored if it exists already.
#[unsafe(no_mangle)]
pub extern "C" fn drv_target_create_v1(
    id: u32, width: u32, height: u32, kind: u32, pixels: *const u32,
) -> u32 {
    let (format, bind) = match kind {
        RGBA8 => (PIPE_FORMAT_B8G8R8A8_UNORM, VIRGL_BIND_RENDER_TARGET),
        RGBA16F => (PIPE_FORMAT_R16G16B16A16_FLOAT, VIRGL_BIND_RENDER_TARGET),
        DEPTH => (PIPE_FORMAT_Z32_FLOAT, VIRGL_BIND_DEPTH_STENCIL),
        _ => return 0,
    };
    if id == 0 || width == 0 || height == 0 {
        return 0;
    }
    let s = state();
    if let Some(t) = s.tex_cache.iter().find(|t| t.id == id) {
        let same = t.target && (t.width, t.height, t.format) == (width, height, format);
        return if same { t.resource } else { 0 };
    }
    let resource = libsyscall::gpu_3d_resource_create(
        PIPE_TEXTURE_2D, format, bind | VIRGL_BIND_SAMPLER_VIEW, width, height,
    );
    if resource == u32::MAX {
        return 0;
    }
    if kind == RGBA8 && !pixels.is_null() {
        let bytes = unsafe { slice::from_raw_parts(pixels.cast(), width as usize * height as usize * 4) };
        let pixels = unsafe { slice::from_raw_parts(pixels, bytes.len() / 4) };
        if !write_rect(resource, 0, pixels, &whole(width, height))
            && libsyscall::gpu_3d_surface_dma(resource, bytes, width, height) != 0
        {
            libsyscall::gpu_3d_resource_destroy(resource);
            return 0;
        }
    }
    let mut texture = samplers::Texture::new(id, resource, width, height);
    texture.format = format;
    texture.target = true;
    if kind == DEPTH {
        texture.swizzle = VIEW_RED;
    }
    s.tex_cache.push(texture);
    resource
}

/// Draw into the given textures from now on. Zero leaves an attachment out,
/// two zeros select the main target. The viewport stays as it is.
/// Returns 0 and keeps the previous target if a texture is unsuitable.
#[unsafe(no_mangle)]
pub extern "C" fn drv_target_bind_v1(color: u32, depth: u32) -> u32 {
    let s = state();
    if s.shadow_active {
        return 0;
    }
    if s.target == (color, depth) {
        return 1;
    }
    if (color, depth) == (0, 0) {
        bind_main(s);
        return 1;
    }
    let find = |id: u32, wanted_depth: bool| {
        s.tex_cache.iter().position(|t| {
            id != 0 && t.id == id && t.target && (t.format == PIPE_FORMAT_Z32_FLOAT) == wanted_depth
        })
    };
    let (c, z) = (find(color, false), find(depth, true));
    if (color != 0 && c.is_none()) || (depth != 0 && z.is_none()) {
        return 0;
    }
    let mut surfaces = [0; 2];
    for (surface, index) in surfaces.iter_mut().zip([c, z]) {
        let Some(index) = index else { continue };
        let texture = &mut s.tex_cache[index];
        // The same texture must not be an input of the pass that fills it.
        s.samplers.detach(&mut s.cmd, texture.current_view());
        if texture.surface == 0 {
            texture.surface = s.next_handle;
            s.next_handle += 1;
            s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SURFACE, 5);
            s.cmd.words.extend_from_slice(&[texture.surface, texture.resource, texture.format, 0, 0]);
        }
        *surface = texture.surface;
    }
    let colors = (surfaces[0] != 0) as u32;
    s.cmd.push_cmd(VIRGL_CCMD_SET_FRAMEBUFFER_STATE, 0, 2 + colors);
    s.cmd.push(colors);
    s.cmd.push(surfaces[1]);
    if colors != 0 {
        s.cmd.push(surfaces[0]);
    }
    s.target = (color, depth);
    1
}

/// Leave a texture before it is released or the window changes its size.
pub(super) fn bind_main(s: &mut VirglState) {
    s.cmd.push_cmd(VIRGL_CCMD_SET_FRAMEBUFFER_STATE, 0, 3);
    s.cmd.push(1);
    s.cmd.push(s.depth_surface_handle);
    s.cmd.push(s.color_surface_handle);
    s.target = (0, 0);
}

fn whole(width: u32, height: u32) -> abi::Update2d {
    abi::Update2d { width, height, x: 0, y: 0, w: width, h: height }
}

/// Write a rectangle of one level right away. `pixels` is the whole level.
fn write_rect(resource: u32, level: u32, pixels: &[u32], r: &abi::Update2d) -> bool {
    if !r.valid(pixels.len()) {
        return false;
    }
    let rows = &pixels[(r.y * r.width + r.x) as usize..];
    // SAFETY: the same memory as bytes.
    let bytes = unsafe { slice::from_raw_parts(rows.as_ptr().cast(), rows.len() * 4) };
    let write = libsyscall::SurfaceWrite {
        resource, level, x: r.x, y: r.y, z: 0, w: r.w, h: r.h, stride: r.width * 4,
    };
    libsyscall::gpu_3d_surface_write(&write, bytes)
}

/// Replace a rectangle of one level of a texture that is already on the
/// device. `pixels` is the whole level. 0 if the texture is not there or has
/// another shape, then the caller uploads it again.
///
/// # Safety
/// `pixels` holds `len` texels and `rect` is valid for reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_write_level_v1(
    id: u32, level: u32, pixels: *const u32, len: u32, rect: *const abi::Update2d,
) -> u32 {
    if id == 0 || pixels.is_null() || rect.is_null() {
        return 0;
    }
    let (r, pixels) = unsafe { (&*rect, slice::from_raw_parts(pixels, len as usize)) };
    let s = state();
    let Some(t) = s.tex_cache.iter().find(|t| t.id == id) else { return 0 };
    if t.target || t.format != PIPE_FORMAT_B8G8R8A8_UNORM || level >= t.levels || !r.valid(pixels.len())
        || (r.width, r.height) != ((t.width >> level).max(1), (t.height >> level).max(1))
    {
        return 0;
    }
    let resource = t.resource;
    // A small piece travels with the draws. A large one overtakes the
    // command buffer, so earlier draws have to be on their way first.
    if r.w * r.h <= SMALL_TEXELS {
        return commands::inline_rect(&mut s.cmd, resource, level, pixels, r) as u32;
    }
    (s.cmd.submit() == 0 && write_rect(resource, level, pixels, r)) as u32
}

const SMALL_TEXELS: u32 = 8 * 1024;

/// Upload a texture with all its levels. `levels` points to `count` packed
/// BGRA images, each half the size of the one before and at least one texel.
#[unsafe(no_mangle)]
pub extern "C" fn drv_upload_mips_v1(
    id: u32, levels: *const *const u32, count: u32, width: u32, height: u32,
) -> u32 {
    if id == 0 || levels.is_null() || count == 0 || width == 0 || height == 0
        || count > width.max(height).ilog2() + 1
    {
        return 0;
    }
    let s = state();
    if let Some(t) = s.tex_cache.iter().find(|t| t.id == id) {
        let same = !t.target && (t.width, t.height, t.levels) == (width, height, count);
        return if same { t.resource } else { 0 };
    }
    let resource = libsyscall::gpu_3d_resource_create_ext(&[
        PIPE_TEXTURE_2D, PIPE_FORMAT_B8G8R8A8_UNORM, VIRGL_BIND_SAMPLER_VIEW,
        width, height, 1, 1, count - 1, 0,
    ]);
    if resource == u32::MAX {
        return 0;
    }
    let levels = unsafe { slice::from_raw_parts(levels, count as usize) };
    let mut ok = true;
    for (level, &data) in levels.iter().enumerate() {
        let (w, h) = ((width >> level).max(1), (height >> level).max(1));
        let pixels = unsafe { slice::from_raw_parts(data, w as usize * h as usize) };
        ok = ok && if write_rect(resource, level as u32, pixels, &whole(w, h)) {
            true
        } else if level == 0 {
            let bytes = unsafe { slice::from_raw_parts(data.cast(), pixels.len() * 4) };
            libsyscall::gpu_3d_surface_dma(resource, bytes, w, h) == 0
        } else {
            // The older DMA call only reaches the first level.
            commands::inline_level(&mut s.cmd, resource, level as u32, pixels, w)
        };
    }
    // The commands above name the resource. Send them before it can go away.
    if s.cmd.submit() != 0 || !ok {
        libsyscall::gpu_3d_resource_destroy(resource);
        return 0;
    }
    let mut texture = samplers::Texture::new(id, resource, width, height);
    texture.levels = count;
    s.tex_cache.push(texture);
    resource
}

/// Bind a texture with GL filter and wrap modes, including blended levels.
#[unsafe(no_mangle)]
pub extern "C" fn drv_bind_sampler_v2(
    slot: u32, resource: u32, min: u32, mag: u32, wrap_s: u32, wrap_t: u32,
) -> u32 {
    if slot as usize >= samplers::SLOTS {
        return 0;
    }
    let s = state();
    let Some(texture) = s.tex_cache.iter_mut().find(|t| t.resource == resource && t.id != 0)
    else {
        return 0;
    };
    if s.target != (0, 0) && (texture.id == s.target.0 || texture.id == s.target.1) {
        return 0;
    }
    let view = texture.view(&mut s.cmd, &mut s.next_handle);
    let levels = if texture.levels > 1 { min } else { min & 1 };
    let key = samplers::sampler_word(min, levels, mag, wrap_s, wrap_t);
    let filter = match s.wrapped_samplers.iter().find(|(k, _)| *k == key) {
        Some(&(_, handle)) => handle,
        None => {
            let handle = s.next_handle;
            s.next_handle += 1;
            s.cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SAMPLER_STATE, 9);
            s.cmd.push(handle);
            s.cmd.push(key);
            s.cmd.push_f32(0.0);
            s.cmd.push_f32(0.0);
            s.cmd.push_f32(1000.0);
            s.cmd.words.extend_from_slice(&[0; 4]);
            s.wrapped_samplers.push((key, handle));
            handle
        }
    };
    s.samplers.bind(&mut s.cmd, slot, view, filter);
    1
}
