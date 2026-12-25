//! Textures that only the graphics card holds: compressed ones (BC1, BC3, BC5
//! and BC7) and texture arrays. libgl keeps no copy of them, and the software
//! renderer does not offer them.

use libsyscall::texture::{stored_block, BC1, BC1_RGB, BC3, BC5, BC7, RGBA8};

use crate::types::*;
use crate::{ctx, drv_loader, flush_pending_sw_draws, state, targets};

/// Extension strings for every combination of the four features.
static EXTENSIONS: [&str; 16] = [
    "\0",
    "GL_EXT_texture_compression_s3tc\0",
    "GL_EXT_texture_compression_rgtc\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_rgtc\0",
    "GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_compression_rgtc GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_rgtc GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_rgtc GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_rgtc GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_bptc GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_bptc GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_rgtc GL_EXT_texture_compression_bptc GL_EXT_texture_array\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_rgtc GL_EXT_texture_compression_bptc GL_EXT_texture_array\0",
];

/// x, y, first layer, width, height, layers
type Area = [GLint; 6];

fn formats() -> u32 {
    if !unsafe { crate::USE_HW_BACKEND } {
        return 0;
    }
    drv_loader::drv()
        .filter(|d| d.drv_write_stored.is_some() && d.drv_bind_sampler_v2.is_some())
        .and_then(|d| d.drv_stored_formats)
        .map_or(0, |f| f())
}

pub fn extensions() -> *const u8 {
    let set = formats();
    let all = |kinds: u32| (set & kinds == kinds) as usize;
    EXTENSIONS[all(BC1_RGB | BC1 | BC3) | all(BC5) << 1 | all(BC7) << 2 | all(RGBA8) << 3].as_ptr()
}

/// The kind of a format, if the card can sample it from this target.
fn kind(target: GLenum, format: GLenum) -> Result<u32, GLenum> {
    let kind = match format {
        0x83F0 => BC1_RGB,
        0x83F1 => BC1,
        0x83F3 => BC3,
        0x8DBD => BC5,
        0x8E8C => BC7,
        GL_RGBA if target == GL_TEXTURE_2D_ARRAY => RGBA8,
        _ => return Err(GL_INVALID_ENUM),
    };
    let needed = kind | match target {
        GL_TEXTURE_2D => 0,
        GL_TEXTURE_2D_ARRAY => RGBA8,
        _ => return Err(GL_INVALID_ENUM),
    };
    if formats() & needed == needed { Ok(kind) } else { Err(GL_INVALID_ENUM) }
}

/// Texture bound to this target at the active unit.
fn bound(target: GLenum) -> Result<u32, GLenum> {
    let c = ctx();
    let table = if target == GL_TEXTURE_2D_ARRAY { &c.bound_arrays } else { &c.bound_textures };
    table.get(c.active_texture_unit as usize).copied().filter(|&id| id != 0).ok_or(GL_INVALID_OPERATION)
}

fn bytes_of(kind: u32, [_, _, _, w, h, d]: [u32; 6]) -> Option<u32> {
    let bytes = stored_block(kind)?.layer_bytes(w, h).checked_mul(d as u64)?;
    u32::try_from(bytes).ok()
}

/// Define a level of the bound texture. Level zero comes first and sets the
/// size, the others follow with half the width and height each. An array
/// keeps its number of layers. Without `data` the content is undefined.
fn define(
    target: GLenum, level: GLint, format: GLenum, [width, height, layers]: [GLsizei; 3], border: GLint,
    size: Option<GLsizei>, data: *const GLvoid,
) -> Result<(), GLenum> {
    flush_pending_sw_draws();
    let kind = kind(target, format)?;
    if level < 0 || width <= 0 || height <= 0 || layers <= 0 || border != 0 {
        return Err(GL_INVALID_VALUE);
    }
    let (w, h, d) = (width as u32, height as u32, layers as u32);
    let area = [0, 0, 0, w, h, d];
    let bytes = bytes_of(kind, area).ok_or(GL_INVALID_VALUE)?;
    if size.is_some_and(|size| size as u32 != bytes) {
        return Err(GL_INVALID_VALUE);
    }
    let layers = if target == GL_TEXTURE_2D_ARRAY { d } else { 0 };
    let id = bound(target)?;
    let c = ctx();
    let drv = drv_loader::drv().ok_or(GL_INVALID_OPERATION)?;
    let write = drv.drv_write_stored.ok_or(GL_INVALID_OPERATION)?;
    let t = c.textures.get_mut(id).ok_or(GL_INVALID_OPERATION)?;
    if level == 0 {
        if let Some(release) = drv.drv_release_texture { release(id); }
        let modes = (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.max_level);
        *t = crate::texture::GlTexture::new();
        (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.max_level) = modes;
        (t.width, t.height, t.layers, t.internal_format) = (w, h, layers, format);
    } else if t.stored == 0 || t.internal_format != format || t.layers != layers
        || level as u32 > t.width.max(t.height).ilog2()
        || (w, h) != ((t.width >> level).max(1), (t.height >> level).max(1))
    {
        return Err(GL_INVALID_OPERATION);
    }
    // SAFETY: the caller provides as many bytes as the size asks for.
    let resource = unsafe {
        write(id, kind, &[t.width, t.height, t.layers], level as u32, &area, data.cast(), bytes)
    };
    if level == 0 {
        t.stored = resource;
        if layers == 0 { targets::resized(c, id, w, h); }
    }
    if resource == 0 { Err(GL_OUT_OF_MEMORY) } else { Ok(()) }
}

/// Replace a part of a level. Parts of compressed textures start on a block
/// and cover whole ones, only the last ones of a level may be cut.
fn replace(
    target: GLenum, level: GLint, area: Area, format: GLenum, size: Option<GLsizei>, data: *const GLvoid,
) -> Result<(), GLenum> {
    flush_pending_sw_draws();
    let kind = kind(target, format)?;
    if level < 0 || data.is_null() || area.iter().any(|&v| v < 0) {
        return Err(GL_INVALID_VALUE);
    }
    let area = area.map(|v| v as u32);
    if area[3..].contains(&0) {
        return Ok(());
    }
    let bytes = bytes_of(kind, area).ok_or(GL_INVALID_VALUE)?;
    if size.is_some_and(|size| size as u32 != bytes) {
        return Err(GL_INVALID_VALUE);
    }
    let id = bound(target)?;
    let array = target == GL_TEXTURE_2D_ARRAY;
    let t = ctx().textures.get(id)
        .filter(|t| t.stored != 0 && t.internal_format == format && array == (t.layers != 0))
        .ok_or(GL_INVALID_OPERATION)?;
    let write = drv_loader::drv().and_then(|d| d.drv_write_stored).ok_or(GL_INVALID_OPERATION)?;
    // SAFETY: as above. The driver and the kernel check the position.
    let resource = unsafe {
        write(id, kind, &[t.width, t.height, t.layers], level as u32, &area, data.cast(), bytes)
    };
    if resource == 0 { Err(GL_INVALID_OPERATION) } else { Ok(()) }
}

fn report(result: Result<(), GLenum>) {
    if let Err(error) = result { ctx().set_error(error); }
}

#[no_mangle]
pub extern "C" fn glCompressedTexImage2D(
    target: GLenum, level: GLint, format: GLenum, width: GLsizei, height: GLsizei, border: GLint,
    size: GLsizei, data: *const GLvoid,
) {
    report(if target != GL_TEXTURE_2D { Err(GL_INVALID_ENUM) } else {
        define(target, level, format, [width, height, 1], border, Some(size), data)
    });
}

#[no_mangle]
pub extern "C" fn glCompressedTexSubImage2D(
    target: GLenum, level: GLint, x: GLint, y: GLint, width: GLsizei, height: GLsizei,
    format: GLenum, size: GLsizei, data: *const GLvoid,
) {
    report(if target != GL_TEXTURE_2D { Err(GL_INVALID_ENUM) } else {
        replace(target, level, [x, y, 0, width, height, 1], format, Some(size), data)
    });
}

/// Define a level of a texture array from compressed blocks, layer by layer.
#[no_mangle]
pub extern "C" fn glCompressedTexImage3D(
    target: GLenum, level: GLint, format: GLenum, width: GLsizei, height: GLsizei, layers: GLsizei,
    border: GLint, size: GLsizei, data: *const GLvoid,
) {
    report(if target != GL_TEXTURE_2D_ARRAY || format == GL_RGBA { Err(GL_INVALID_ENUM) } else {
        define(target, level, format, [width, height, layers], border, Some(size), data)
    });
}

#[no_mangle]
pub extern "C" fn glCompressedTexSubImage3D(
    target: GLenum, level: GLint, x: GLint, y: GLint, layer: GLint, width: GLsizei, height: GLsizei,
    layers: GLsizei, format: GLenum, size: GLsizei, data: *const GLvoid,
) {
    report(if target != GL_TEXTURE_2D_ARRAY || format == GL_RGBA { Err(GL_INVALID_ENUM) } else {
        replace(target, level, [x, y, layer, width, height, layers], format, Some(size), data)
    });
}

/// Define a level of a texture array. Only RGBA with eight bits per channel.
#[no_mangle]
pub extern "C" fn glTexImage3D(
    target: GLenum, level: GLint, internal_format: GLint, width: GLsizei, height: GLsizei, layers: GLsizei,
    border: GLint, format: GLenum, typ: GLenum, data: *const GLvoid,
) {
    let plain = matches!(internal_format as GLenum, GL_RGBA | GL_RGBA8) && format == GL_RGBA && typ == GL_UNSIGNED_BYTE;
    report(if target != GL_TEXTURE_2D_ARRAY || !plain { Err(GL_INVALID_ENUM) } else {
        define(target, level, format, [width, height, layers], border, None, data)
    });
}

#[no_mangle]
pub extern "C" fn glTexSubImage3D(
    target: GLenum, level: GLint, x: GLint, y: GLint, layer: GLint, width: GLsizei, height: GLsizei,
    layers: GLsizei, format: GLenum, typ: GLenum, data: *const GLvoid,
) {
    let plain = format == GL_RGBA && typ == GL_UNSIGNED_BYTE;
    report(if target != GL_TEXTURE_2D_ARRAY || !plain { Err(GL_INVALID_ENUM) } else {
        replace(target, level, [x, y, layer, width, height, layers], format, None, data)
    });
}
