// SPDX-License-Identifier: MIT
//! Fragment samplers belong to one VirGL subcontext. Keep the view with
//! its texture and the bindings with the subcontext, including depth views.

use super::{
    CmdBuf, PIPE_FORMAT_B8G8R8A8_UNORM, PIPE_SHADER_FRAGMENT,
    VIRGL_CCMD_BIND_SAMPLER_STATES, VIRGL_CCMD_CREATE_OBJECT, VIRGL_CCMD_DESTROY_OBJECT,
    VIRGL_CCMD_SET_SAMPLER_VIEWS, VIRGL_OBJECT_SAMPLER_VIEW,
};

pub(super) const SLOTS: usize = 8;
/// Channels in their own order, of a two-dimensional texture.
pub(super) const VIEW_RGBA: u32 = (1 << 3) | (2 << 6) | (3 << 9) | (2 << 24);

#[derive(Default)]
pub(super) struct Bindings {
    views: [u32; SLOTS],
    filters: [u32; SLOTS],
}

impl Bindings {
    pub(super) fn bind(&mut self, cmd: &mut CmdBuf, slot: u32, view: u32, filter: u32) {
        let i = slot as usize;
        if self.views[i] != view {
            self.views[i] = view;
            // A shorter SET_SAMPLER_VIEWS invalidates subsequent inputs in
            // virglrenderer. Preserve the active suffix when changing a
            // lower binding (e.g. new weights, same activation texture).
            let last = self
                .views
                .iter()
                .rposition(|&id| id != 0)
                .unwrap_or(i)
                .max(i);
            cmd.push_cmd(VIRGL_CCMD_SET_SAMPLER_VIEWS, 0, (3 + last - i) as u32);
            cmd.words.extend_from_slice(&[PIPE_SHADER_FRAGMENT, slot]);
            cmd.words.extend_from_slice(&self.views[i..=last]);
        }
        if self.filters[i] != filter {
            cmd.push_cmd(VIRGL_CCMD_BIND_SAMPLER_STATES, 0, 3);
            cmd.words
                .extend_from_slice(&[PIPE_SHADER_FRAGMENT, slot, filter]);
            self.filters[i] = filter;
        }
    }

    /// The same texture may be visible through multiple shader inputs.
    /// The filter objects remain live for the lifetime of the subcontext.
    pub(super) fn detach(&mut self, cmd: &mut CmdBuf, view: u32) -> bool {
        if view == 0 {
            return false;
        }
        let mut changed = false;
        for i in 0..SLOTS {
            if self.views[i] == view {
                self.bind(cmd, i as u32, 0, self.filters[i]);
                changed = true;
            }
        }
        changed
    }
}

pub(super) struct Texture {
    pub(super) id: u32,
    pub(super) resource: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    view: u32,
    pub(super) format: u32,
    pub(super) levels: u32,
    pub(super) swizzle: u32,
    /// Created for drawing. The surface exists after the first bind.
    pub(super) target: bool,
    pub(super) surface: u32,
    /// Of a texture array, 0 for a plain texture.
    pub(super) layers: u32,
    /// Complete levels of a texture that programs bring in parts, as bits.
    pub(super) filled: u32,
}

impl Texture {
    pub(super) fn new(id: u32, resource: u32, width: u32, height: u32) -> Self {
        Self {
            id,
            resource,
            width,
            height,
            view: 0,
            format: PIPE_FORMAT_B8G8R8A8_UNORM,
            levels: 1,
            swizzle: VIEW_RGBA,
            target: false,
            surface: 0,
            layers: 0,
            filled: 0,
        }
    }

    pub(super) fn view(&mut self, cmd: &mut CmdBuf, next: &mut u32) -> u32 {
        if self.view == 0 {
            self.view = *next;
            *next += 1;
            cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 6);
            cmd.words
                .extend_from_slice(&[self.view, self.resource, self.format, self.layers.saturating_sub(1) << 16,
                    (self.levels - 1) << 8, self.swizzle]);
        }
        self.view
    }

    /// The number of usable levels has changed, so the view has to follow.
    pub(super) fn set_levels(&mut self, levels: u32, cmd: &mut CmdBuf, bindings: &mut Bindings) {
        if self.view != 0 && self.levels != levels {
            bindings.detach(cmd, self.view);
            cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 1);
            cmd.push(self.view);
            self.view = 0;
        }
        self.levels = levels;
    }

    pub(super) fn current_view(&self) -> u32 {
        self.view
    }

    pub(super) fn release(&self, cmd: &mut CmdBuf, bindings: &mut Bindings) {
        if self.view != 0 {
            bindings.detach(cmd, self.view);
            cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 1);
            cmd.push(self.view);
        }
        if self.surface != 0 {
            cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, super::VIRGL_OBJECT_SURFACE, 1);
            cmd.push(self.surface);
        }
    }
}

/// First word of a sampler state from GL modes. `levels` is the min filter
/// of a texture with smaller levels, otherwise a value without mipmapping.
pub(super) fn sampler_word(min: u32, levels: u32, mag: u32, wrap_s: u32, wrap_t: u32) -> u32 {
    let wrap = |mode| match mode {
        0x812F => 2, // CLAMP_TO_EDGE
        0x8370 => 4, // MIRRORED_REPEAT
        _ => 0,
    };
    let linear_min = matches!(min, 0x2601 | 0x2701 | 0x2703) as u32;
    let between = match levels {
        0x2700 | 0x2701 => 0, // nearest level
        0x2702 | 0x2703 => 1, // blend two levels
        _ => 2,
    };
    // Smooth levels are for surfaces seen at a flat angle. Keep them sharp.
    let anisotropy = if levels == 0x2703 { 8 << 20 } else { 0 };
    wrap(wrap_s) | wrap(wrap_t) << 3 | 2 << 6 | linear_min << 9 | between << 11
        | ((mag == 0x2601) as u32) << 13 | anisotropy
}
