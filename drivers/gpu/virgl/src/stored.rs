// SPDX-License-Identifier: MIT
//! Textures that only the graphics card holds: compressed ones and arrays.
//! Programs bring every level along, libgl keeps no copy.

use super::*;
use libsyscall::texture::{stored_block, BC1, BC1_RGB, BC3, BC5, BC7, RGBA8};

const PIPE_TEXTURE_2D_ARRAY: u32 = 7;
/// Kinds and their formats on the wire.
const FORMATS: [(u32, u32); 6] = [(BC1_RGB, 105), (BC1, 106), (BC3, 108), (BC5, 115), (BC7, 255), (RGBA8, 67)];

/// Largest number of layers, from the capabilities of the card.
fn most_layers() -> u32 {
    libsyscall::gpu_3d_virgl_caps().map_or(0, |caps| caps[67].min(2048))
}

/// The set of kinds this graphics card can sample.
#[unsafe(no_mangle)]
pub extern "C" fn drv_stored_formats_v1() -> u32 {
    // The first word is a version, then one bit per format follows.
    let Some(caps) = libsyscall::gpu_3d_virgl_caps() else { return 0 };
    let arrays = most_layers() >= 256;
    FORMATS.iter()
        .filter(|(kind, format)| caps[1 + *format as usize / 32] >> (format % 32) & 1 != 0 && (*kind != RGBA8 || arrays))
        .fold(0, |set, (kind, _)| set | kind)
}

/// Write whole blocks into one level. `size` is width, height and layers of
/// level zero, no layers for a plain texture. `area` is x, y, first layer,
/// width, height and layers. The first call for `id` creates the texture,
/// with room for all its levels. Shaders see the levels from zero on that are
/// complete. Without `data` a complete level counts as such, its content is
/// undefined. Returns the resource or 0.
///
/// # Safety
/// `size` holds three and `area` six values. `data` is null or holds `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_write_stored_v1(
    id: u32, kind: u32, size: *const [u32; 3], level: u32, area: *const [u32; 6], data: *const u8, len: u32,
) -> u32 {
    let format = FORMATS.iter().find(|(k, _)| *k == kind).map(|(_, f)| *f);
    let (Some(format), Some(block)) = (format, stored_block(kind)) else { return 0 };
    if id == 0 || size.is_null() || area.is_null() {
        return 0;
    }
    let ([width, height, layers], [x, y, z, w, h, d]) = unsafe { (*size, *area) };
    let count = layers.max(1);
    if width == 0 || height == 0 || w == 0 || h == 0 || d == 0
        || level > width.max(height).ilog2() || z >= count || d > count - z
    {
        return 0;
    }
    let bytes = block.layer_bytes(w, h);
    if !data.is_null() && bytes * d as u64 != len as u64 {
        return 0;
    }
    let s = state();
    let index = match s.tex_cache.iter().position(|t| t.id == id) {
        Some(i) => {
            let t = &s.tex_cache[i];
            if (t.width, t.height, t.layers, t.format) != (width, height, layers, format) {
                return 0;
            }
            i
        }
        None => {
            if layers > most_layers() {
                return 0;
            }
            let target = if layers == 0 { PIPE_TEXTURE_2D } else { PIPE_TEXTURE_2D_ARRAY };
            let resource = libsyscall::gpu_3d_resource_create_ext(&[
                target, format, VIRGL_BIND_SAMPLER_VIEW, width, height, 1, count,
                width.max(height).ilog2(), 0,
            ]);
            if resource == u32::MAX {
                return 0;
            }
            let mut t = samplers::Texture::new(id, resource, width, height);
            t.format = format;
            t.layers = layers;
            s.tex_cache.push(t);
            s.tex_cache.len() - 1
        }
    };
    let resource = s.tex_cache[index].resource;
    // Earlier draws still use the previous content.
    if s.tex_cache[index].filled != 0 && s.cmd.submit() != 0 {
        return 0;
    }
    if !data.is_null() {
        let data = unsafe { slice::from_raw_parts(data, len as usize) };
        for (layer, data) in data.chunks_exact(bytes as usize).enumerate() {
            let write = libsyscall::SurfaceWrite {
                resource, level, x, y, z: z + layer as u32, w, h, stride: w.div_ceil(block.side) * block.bytes,
            };
            if !libsyscall::gpu_3d_surface_write(&write, data) {
                return 0;
            }
        }
    }
    let full = [0, 0, 0, (width >> level).max(1), (height >> level).max(1), count];
    let t = &mut s.tex_cache[index];
    if [x, y, z, w, h, d] == full {
        t.filled |= 1 << level;
        t.set_levels(t.filled.trailing_ones().max(1), &mut s.cmd, &mut s.samplers);
    }
    resource
}
