//! Framebuffer objects on a graphics driver: textures that are drawn into and
//! sampled later. Row zero of such a texture is the top of the picture, as in
//! the software renderer, so `v = 0.5 - 0.5 * y` finds the point drawn at `y`.

use crate::drv_loader::{self, GpuDrv};
use crate::state::GlContext;
use crate::texture::GlTexture;
use crate::types::*;

const RGBA8: u32 = 0;
const RGBA16F: u32 = 1;
const DEPTH: u32 = 2;

fn kind(t: &GlTexture) -> u32 {
    if t.internal_format == GL_DEPTH_COMPONENT {
        DEPTH
    } else if t.half_float {
        RGBA16F
    } else {
        RGBA8
    }
}

/// Resource of a texture that is attached to a framebuffer, 0 on failure.
pub fn resource(drv: &GpuDrv, id: u32, t: &GlTexture) -> u32 {
    let Some(create) = drv.drv_target_create else { return 0 };
    let complete = t.data.len() >= t.width as usize * t.height as usize;
    let pixels = if complete { t.data.as_ptr() } else { core::ptr::null() };
    let found = create(id, t.width, t.height, kind(t), pixels);
    if found != 0 || kind(t) != RGBA16F {
        return found;
    }
    // Without a float format the picture is coarser but complete.
    create(id, t.width, t.height, RGBA8, pixels)
}

/// Replace a rectangle `[x, y, w, h]` of an attached texture from its own
/// pixels. What the graphics card has drawn around it stays.
pub fn replace(drv: &GpuDrv, id: u32, t: &GlTexture, [x, y, w, h]: [u32; 4]) -> bool {
    let Some(update) = drv.drv_replace_rect.filter(|_| kind(t) == RGBA8) else { return false };
    let handle = resource(drv, id, t);
    let rect = libgpu::Update2d { width: t.width, height: t.height, x, y, w, h };
    // SAFETY: both borrows outlive the call, the driver checks the rectangle.
    handle != 0 && unsafe { update(handle, t.data.as_ptr(), t.data.len() as u32, &rect) != 0 }
}

/// Write a rectangle `[x, y, w, h]` of one level to a texture the device
/// already holds. `false` if it has to be uploaded as a whole.
pub fn write_level(drv: &GpuDrv, id: u32, t: &GlTexture, level: usize, [x, y, w, h]: [u32; 4]) -> bool {
    let Some(write) = drv.drv_write_level else { return false };
    let Some((texels, width, height)) = t.level(level) else { return false };
    let rect = libgpu::Update2d { width, height, x, y, w, h };
    // SAFETY: both borrows outlive the call, the driver checks the rectangle.
    unsafe { write(id, level as u32, texels.as_ptr(), texels.len() as u32, &rect) != 0 }
}

/// The size of a texture has changed. Framebuffers it belongs to follow, a
/// second attachment has to get the same size before the next use.
pub fn resized(ctx: &mut GlContext, id: u32, width: u32, height: u32) {
    for fbo in ctx.fbos.iter_mut().filter(|f| id != 0 && (f.color_tex == id || f.depth_tex == id)) {
        (fbo.width, fbo.height) = (width, height);
    }
}

/// Whether framebuffer objects work on the active backend.
pub fn available() -> bool {
    !unsafe { crate::USE_HW_BACKEND }
        || drv_loader::drv().is_some_and(|d| d.drv_target_create.is_some() && d.drv_target_bind.is_some())
}

/// Select the framebuffer of the context on the driver. `false` means that
/// the framebuffer is unusable, then nothing may be drawn or cleared.
pub fn sync(ctx: &mut GlContext) -> bool {
    // The shadow pass has its own calls and restores the main target.
    if !unsafe { crate::USE_HW_BACKEND } || ctx.shadow_pass_active {
        return true;
    }
    let Some(drv) = drv_loader::drv() else { return true };
    let bound = ctx.bound_framebuffer;
    let Some(bind) = drv.drv_target_bind else { return bound == 0 };
    if bound == 0 {
        return bind(0, 0) != 0;
    }
    let Some(fbo) = ctx.fbos.iter().find(|f| f.id == bound) else { return false };
    let ids = [fbo.color_tex, fbo.depth_tex];
    if ids == [0, 0] {
        return false;
    }
    for id in ids {
        let usable = id == 0 || ctx.textures.get(id).is_some_and(|t| {
            (t.width, t.height) == (fbo.width, fbo.height) && resource(drv, id, t) != 0
        });
        if !usable {
            return false;
        }
    }
    bind(ids[0], ids[1]) != 0
}
