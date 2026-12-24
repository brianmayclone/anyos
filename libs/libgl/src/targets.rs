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
    let found = create(id, t.width, t.height, kind(t));
    if found != 0 || kind(t) != RGBA16F {
        return found;
    }
    // Without a float format the picture is coarser but complete.
    create(id, t.width, t.height, RGBA8)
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
