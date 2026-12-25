//! Compressed textures (BC1, BC3, BC5 and BC7). Only the graphics card holds
//! them: libgl keeps no copy, and the software renderer does not offer them.

use alloc::vec;
use libsyscall::texture::{compressed_bytes, BC1, BC1_RGB, BC3, BC5, BC7};

use crate::types::*;
use crate::{ctx, drv_loader, flush_pending_sw_draws, state, targets};

/// Extension strings for every combination of the three families.
static EXTENSIONS: [&str; 8] = [
    "\0",
    "GL_EXT_texture_compression_s3tc\0",
    "GL_EXT_texture_compression_rgtc\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_rgtc\0",
    "GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_compression_rgtc GL_EXT_texture_compression_bptc\0",
    "GL_EXT_texture_compression_s3tc GL_EXT_texture_compression_rgtc GL_EXT_texture_compression_bptc\0",
];

fn formats() -> u32 {
    if !unsafe { crate::USE_HW_BACKEND } {
        return 0;
    }
    drv_loader::drv()
        .filter(|d| d.drv_write_blocks.is_some() && d.drv_bind_sampler_v2.is_some())
        .and_then(|d| d.drv_compressed_formats)
        .map_or(0, |f| f())
}

pub fn extensions() -> *const u8 {
    let set = formats();
    let all = |kinds: u32| (set & kinds == kinds) as usize;
    EXTENSIONS[all(BC1_RGB | BC1 | BC3) | all(BC5) << 1 | all(BC7) << 2].as_ptr()
}

fn kind(format: GLenum) -> Option<u32> {
    let kind = match format {
        0x83F0 => BC1_RGB,
        0x83F1 => BC1,
        0x83F3 => BC3,
        0x8DBD => BC5,
        0x8E8C => BC7,
        _ => return None,
    };
    (formats() & kind != 0).then_some(kind)
}

fn size_of(kind: u32, w: u32, h: u32) -> Option<usize> {
    Some(w.div_ceil(4) as usize * h.div_ceil(4) as usize * compressed_bytes(kind)? as usize)
}

/// Define a level of the bound texture. Level zero comes first and sets the
/// size, the others follow with half the size each.
#[no_mangle]
pub extern "C" fn glCompressedTexImage2D(
    target: GLenum, level: GLint, format: GLenum, width: GLsizei, height: GLsizei, border: GLint,
    size: GLsizei, data: *const GLvoid,
) {
    let result = define(target, level, format, [width, height], border, size, data);
    if let Err(error) = result { ctx().set_error(error); }
}

fn define(
    target: GLenum, level: GLint, format: GLenum, [width, height]: [GLsizei; 2], border: GLint,
    size: GLsizei, data: *const GLvoid,
) -> Result<(), GLenum> {
    flush_pending_sw_draws();
    let kind = kind(format).filter(|_| target == GL_TEXTURE_2D).ok_or(GL_INVALID_ENUM)?;
    if level < 0 || width <= 0 || height <= 0 || border != 0 {
        return Err(GL_INVALID_VALUE);
    }
    let (w, h) = (width as u32, height as u32);
    if size < 0 || size_of(kind, w, h) != Some(size as usize) {
        return Err(GL_INVALID_VALUE);
    }
    let c = ctx();
    let id = *c.bound_textures.get(c.active_texture_unit as usize).ok_or(GL_INVALID_OPERATION)?;
    let drv = drv_loader::drv().ok_or(GL_INVALID_OPERATION)?;
    let t = c.textures.get_mut(id).ok_or(GL_INVALID_OPERATION)?;
    if level == 0 {
        if let Some(release) = drv.drv_release_texture { release(id); }
        let modes = (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.max_level);
        *t = crate::texture::GlTexture::new();
        (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t, t.max_level) = modes;
        (t.width, t.height, t.internal_format) = (w, h, format);
    } else if t.compressed == 0 || t.internal_format != format
        || level as u32 > t.width.max(t.height).ilog2()
        || (w, h) != ((t.width >> level).max(1), (t.height >> level).max(1))
    {
        return Err(GL_INVALID_OPERATION);
    }
    let empty;
    let data = if data.is_null() {
        empty = vec![0u8; size as usize];
        empty.as_ptr()
    } else {
        data.cast()
    };
    let write = drv.drv_write_blocks.ok_or(GL_INVALID_OPERATION)?;
    // SAFETY: the caller provides `size` bytes.
    let resource = unsafe { write(id, kind, &[t.width, t.height], level as u32, &[0, 0, w, h], data, size as u32) };
    if level == 0 {
        t.compressed = resource;
        targets::resized(c, id, w, h);
    }
    if resource == 0 { Err(GL_OUT_OF_MEMORY) } else { Ok(()) }
}

/// Replace whole blocks of a level. Only the last ones of a level may be cut.
#[no_mangle]
pub extern "C" fn glCompressedTexSubImage2D(
    target: GLenum, level: GLint, x: GLint, y: GLint, width: GLsizei, height: GLsizei,
    format: GLenum, size: GLsizei, data: *const GLvoid,
) {
    let result = replace(target, level, [x, y, width, height], format, size, data);
    if let Err(error) = result { ctx().set_error(error); }
}

fn replace(
    target: GLenum, level: GLint, rect: [GLint; 4], format: GLenum, size: GLsizei, data: *const GLvoid,
) -> Result<(), GLenum> {
    flush_pending_sw_draws();
    let kind = kind(format).filter(|_| target == GL_TEXTURE_2D).ok_or(GL_INVALID_ENUM)?;
    if level < 0 || size < 0 || data.is_null() || rect.iter().any(|&v| v < 0) {
        return Err(GL_INVALID_VALUE);
    }
    let rect = rect.map(|v| v as u32);
    if rect[2] == 0 || rect[3] == 0 {
        return Ok(());
    }
    if size_of(kind, rect[2], rect[3]) != Some(size as usize) {
        return Err(GL_INVALID_VALUE);
    }
    let c = ctx();
    let unit = c.active_texture_unit as usize;
    let id = *c.bound_textures.get(unit).filter(|_| unit < state::MAX_TEXTURE_UNITS).ok_or(GL_INVALID_OPERATION)?;
    let t = c.textures.get(id).filter(|t| t.compressed != 0 && t.internal_format == format)
        .ok_or(GL_INVALID_OPERATION)?;
    let write = drv_loader::drv().and_then(|d| d.drv_write_blocks).ok_or(GL_INVALID_OPERATION)?;
    // SAFETY: the caller provides `size` bytes. The kernel checks the rectangle.
    let resource = unsafe {
        write(id, kind, &[t.width, t.height], level as u32, &rect, data.cast(), size as u32)
    };
    if resource == 0 { Err(GL_INVALID_OPERATION) } else { Ok(()) }
}
