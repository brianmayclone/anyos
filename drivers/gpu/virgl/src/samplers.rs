// SPDX-License-Identifier: MIT
//! Fragment samplers belong to one VirGL subcontext. Keep the view with
//! its texture and the bindings with the subcontext, including depth views.

use super::{
    CmdBuf, PIPE_FORMAT_B8G8R8A8_UNORM, PIPE_SHADER_FRAGMENT, PIPE_TEXTURE_2D,
    VIRGL_CCMD_BIND_SAMPLER_STATES, VIRGL_CCMD_CREATE_OBJECT, VIRGL_CCMD_DESTROY_OBJECT,
    VIRGL_CCMD_SET_SAMPLER_VIEWS, VIRGL_OBJECT_SAMPLER_VIEW,
};

pub(super) const SLOTS: usize = 8;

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
        }
    }

    pub(super) fn view(&mut self, cmd: &mut CmdBuf, next: &mut u32) -> u32 {
        if self.view == 0 {
            self.view = *next;
            *next += 1;
            let swizzle = (1 << 3) | (2 << 6) | (3 << 9) | (PIPE_TEXTURE_2D << 24);
            cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 6);
            cmd.words
                .extend_from_slice(&[self.view, self.resource, self.format, 0, 0, swizzle]);
        }
        self.view
    }

    pub(super) fn release(&self, cmd: &mut CmdBuf, bindings: &mut Bindings) {
        if self.view != 0 {
            bindings.detach(cmd, self.view);
            cmd.push_cmd(VIRGL_CCMD_DESTROY_OBJECT, VIRGL_OBJECT_SAMPLER_VIEW, 1);
            cmd.push(self.view);
        }
    }
}
