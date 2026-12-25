// SPDX-License-Identifier: MIT
//! Textures in blocks of 4 x 4 texels. The graphics card samples them as they
//! are, so they take a quarter or an eighth of the memory of plain ones.

use super::*;
use libsyscall::texture::{compressed_bytes, BC1, BC1_RGB, BC3, BC5, BC7};

/// Kinds and their formats on the wire.
const FORMATS: [(u32, u32); 5] = [(BC1_RGB, 105), (BC1, 106), (BC3, 108), (BC5, 115), (BC7, 255)];

/// The set of kinds this graphics card can sample.
#[unsafe(no_mangle)]
pub extern "C" fn drv_compressed_formats_v1() -> u32 {
    // The first word is a version, then one bit per format follows.
    let Some(caps) = libsyscall::gpu_3d_virgl_caps() else { return 0 };
    FORMATS.iter()
        .filter(|(_, format)| caps[1 + *format as usize / 32] >> (format % 32) & 1 != 0)
        .fold(0, |set, (kind, _)| set | kind)
}

/// Write packed blocks to `level` of the texture `id`. `size` is the size of
/// level zero, `rect` holds x, y, width and height in texels of this level.
/// The first call creates the texture with room for all levels. Sampling uses
/// the levels from zero on that have arrived. Returns the resource or 0.
///
/// # Safety
/// `data` holds `len` bytes, `size` two and `rect` four values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_write_blocks_v1(
    id: u32, kind: u32, size: *const [u32; 2], level: u32, rect: *const [u32; 4], data: *const u8, len: u32,
) -> u32 {
    let format = FORMATS.iter().find(|(k, _)| *k == kind).map(|(_, f)| *f);
    let (Some(format), Some(bytes)) = (format, compressed_bytes(kind)) else { return 0 };
    if id == 0 || size.is_null() || rect.is_null() || data.is_null() {
        return 0;
    }
    let ([width, height], [x, y, w, h]) = unsafe { (*size, *rect) };
    if width == 0 || height == 0 || level > width.max(height).ilog2() {
        return 0;
    }
    let full = ((width >> level).max(1), (height >> level).max(1));
    let s = state();
    let index = match s.tex_cache.iter().position(|t| t.id == id) {
        Some(i) => {
            let t = &s.tex_cache[i];
            if (t.width, t.height, t.format) != (width, height, format) {
                return 0;
            }
            i
        }
        None => {
            let resource = libsyscall::gpu_3d_resource_create_ext(&[
                PIPE_TEXTURE_2D, format, VIRGL_BIND_SAMPLER_VIEW, width, height, 1, 1,
                width.max(height).ilog2(), 0,
            ]);
            if resource == u32::MAX {
                return 0;
            }
            let mut t = samplers::Texture::new(id, resource, width, height);
            t.format = format;
            s.tex_cache.push(t);
            s.tex_cache.len() - 1
        }
    };
    let resource = s.tex_cache[index].resource;
    // Earlier draws still use the previous content.
    if s.tex_cache[index].filled != 0 && s.cmd.submit() != 0 {
        return 0;
    }
    let write = libsyscall::SurfaceWrite {
        resource, level, x, y, z: 0, w, h, stride: w.div_ceil(4) * bytes,
    };
    if !libsyscall::gpu_3d_surface_write(&write, unsafe { slice::from_raw_parts(data, len as usize) }) {
        return 0;
    }
    let t = &mut s.tex_cache[index];
    if (x, y, w, h) == (0, 0, full.0, full.1) {
        t.filled |= 1 << level;
        t.set_levels(t.filled.trailing_ones().max(1), &mut s.cmd, &mut s.samplers);
    }
    resource
}
