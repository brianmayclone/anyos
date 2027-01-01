// SPDX-License-Identifier: MIT
//! Where the drawing goes: passes, their targets and clearing them.

use alloc::vec::Vec;
use ash::vk;

use crate::device::Result;
use crate::images::{State, DEPTH};
use crate::Gl;

/// Images for color and depth.
pub type Target = (Option<usize>, Option<usize>);

/// What a pass does with the old content.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Keep,
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PassKey {
    pub color: Option<vk::Format>,
    pub depth: bool,
    pub start: [Start; 2],
}

impl Gl {
    pub fn main(&self) -> Target {
        (Some(self.main.0), Some(self.main.1))
    }

    /// Draw into other images from now on.
    pub fn aim(&mut self, target: Target) -> Result<()> {
        if self.target != target {
            self.leave_target()?;
            self.target = target;
        }
        Ok(())
    }

    /// Formats of the target, which decide on the pipelines that fit.
    pub fn formats(&self) -> (Option<vk::Format>, bool) {
        (self.target.0.and_then(|i| self.image(i)).map(|i| i.format), self.target.1.is_some())
    }

    /// The window has no alpha: nothing shines through it, whatever a program
    /// writes there, and reading alpha gives 1.
    pub fn opaque(&self) -> bool {
        self.target.0 == Some(self.main.0)
    }

    /// Passes with the same formats are compatible, whatever they start with.
    pub fn pass(&mut self, key: PassKey) -> Result<vk::RenderPass> {
        if let Some((_, pass)) = self.passes.iter().find(|(k, _)| *k == key) {
            return Ok(*pass);
        }
        use vk::ImageLayout as L;
        let mut parts = Vec::new();
        for (format, layout, start) in [
            (key.color, L::COLOR_ATTACHMENT_OPTIMAL, key.start[0]),
            (key.depth.then_some(DEPTH), L::DEPTH_STENCIL_ATTACHMENT_OPTIMAL, key.start[1]),
        ] {
            let Some(format) = format else { continue };
            let load = if start == Start::Clear { vk::AttachmentLoadOp::CLEAR } else { vk::AttachmentLoadOp::LOAD };
            parts.push(vk::AttachmentDescription::default().format(format).samples(vk::SampleCountFlags::TYPE_1)
                .load_op(load).store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE).stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(layout).final_layout(layout));
        }
        let color = [vk::AttachmentReference { attachment: 0, layout: L::COLOR_ATTACHMENT_OPTIMAL }];
        let depth = vk::AttachmentReference { attachment: key.color.is_some() as u32, layout: L::DEPTH_STENCIL_ATTACHMENT_OPTIMAL };
        let mut step = vk::SubpassDescription::default();
        if key.color.is_some() {
            step = step.color_attachments(&color);
        }
        if key.depth {
            step = step.depth_stencil_attachment(&depth);
        }
        // An earlier pass may have drawn into the same images.
        let stages = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
        let writes = vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
        let reads = vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ;
        let order = [vk::SubpassDependency::default().src_subpass(vk::SUBPASS_EXTERNAL).src_stage_mask(stages)
            .dst_stage_mask(stages).src_access_mask(writes).dst_access_mask(writes | reads)];
        let steps = [step];
        let info = vk::RenderPassCreateInfo::default().attachments(&parts).subpasses(&steps).dependencies(&order);
        let pass = unsafe { self.card.device.create_render_pass(&info, None).inspect_err(crate::device::failure("vkCreateRenderPass"))? };
        self.passes.push((key, pass));
        Ok(pass)
    }

    /// Begin to draw into the target unless that is already so.
    pub fn enter_target(&mut self) -> Result<()> {
        if self.inside {
            return Ok(());
        }
        let list = self.list()?;
        let parts = [self.target.0, self.target.1];
        let mut start = [Start::Keep; 2];
        for (i, part) in parts.iter().enumerate() {
            let Some(index) = *part else { continue };
            // New images hold anything until they are cleared.
            if self.clear_with(i) || self.image(index).is_some_and(|i| i.state == State::New) {
                start[i] = Start::Clear;
            }
            self.change_outside(index, State::Drawn)?;
        }
        let (color, depth) = self.formats();
        let pass = self.pass(PassKey { color, depth, start })?;
        let serial = |part: Option<usize>| part.and_then(|i| self.image(i)).map_or(0, |i| i.serial);
        let key = (serial(parts[0]), serial(parts[1]));
        let Some(size) = parts.iter().flatten().find_map(|i| self.image(*i)).map(|i| i.size) else {
            return Err(vk::Result::ERROR_UNKNOWN);
        };
        let draw = if self.opaque() { self.size } else { size };
        let extent = vk::Extent2D { width: draw.0, height: draw.1 };
        let frame = match self.frames.iter().find(|(k, _)| *k == key) {
            Some((_, frame)) => *frame,
            None => {
                let views: Vec<_> = parts.iter().flatten().filter_map(|i| self.image(*i)).map(|i| i.view).collect();
                let info = vk::FramebufferCreateInfo::default().render_pass(pass).attachments(&views)
                    .width(size.0).height(size.1).layers(1);
                let frame = unsafe { self.card.device.create_framebuffer(&info, None).inspect_err(crate::device::failure("vkCreateFramebuffer"))? };
                self.frames.push((key, frame));
                frame
            }
        };
        let mut float32 = self.clear.0.take().unwrap_or([0.0; 4]);
        if self.opaque() {
            float32[3] = 1.0;
        }
        let color_value = vk::ClearValue { color: vk::ClearColorValue { float32 } };
        let depth_value = vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: self.clear.1.take().unwrap_or(1.0), stencil: 0 } };
        let values: &[_] = &if color.is_some() { [color_value, depth_value] } else { [depth_value; 2] };
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
        // SAFETY: the list records and no other pass is open.
        unsafe {
            let info = vk::RenderPassBeginInfo::default().render_pass(pass).framebuffer(frame).render_area(area).clear_values(values);
            self.card.device.cmd_begin_render_pass(list, &info, vk::SubpassContents::INLINE);
            self.card.device.cmd_set_scissor(list, 0, &[area]);
        }
        self.inside = true;
        Ok(())
    }

    fn clear_with(&self, part: usize) -> bool {
        if part == 0 { self.clear.0.is_some() } else { self.clear.1.is_some() }
    }

    /// End the pass, so that its result can be used. A target that was only
    /// cleared gets its color here.
    pub fn leave_target(&mut self) -> Result<()> {
        if !self.inside && (self.clear.0.is_some() || self.clear.1.is_some()) {
            self.enter_target()?;
        }
        if core::mem::take(&mut self.inside) {
            let list = self.list()?;
            unsafe { self.card.device.cmd_end_render_pass(list) };
        }
        Ok(())
    }

    pub fn clear_target(&mut self, color: Option<[f32; 4]>, depth: Option<f32>) -> Result<()> {
        let color = color.filter(|_| self.target.0.is_some());
        let depth = depth.filter(|_| self.target.1.is_some()).map(|d| d.clamp(0.0, 1.0));
        if !self.inside {
            self.clear = (color.or(self.clear.0), depth.or(self.clear.1));
            return Ok(());
        }
        let size = [self.target.0, self.target.1].into_iter().flatten().find_map(|i| self.image(i)).map_or((0, 0), |i| i.size);
        let size = if self.opaque() { self.size } else { size };
        let mut parts = Vec::new();
        if let Some(mut float32) = color {
            if self.opaque() {
                float32[3] = 1.0;
            }
            parts.push(vk::ClearAttachment { aspect_mask: vk::ImageAspectFlags::COLOR, color_attachment: 0,
                clear_value: vk::ClearValue { color: vk::ClearColorValue { float32 } } });
        }
        if let Some(depth) = depth {
            parts.push(vk::ClearAttachment { aspect_mask: vk::ImageAspectFlags::DEPTH, color_attachment: 0,
                clear_value: vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth, stencil: 0 } } });
        }
        if parts.is_empty() {
            return Ok(());
        }
        let area = vk::ClearRect { rect: vk::Rect2D { offset: vk::Offset2D::default(),
            extent: vk::Extent2D { width: size.0, height: size.1 } }, base_array_layer: 0, layer_count: 1 };
        let list = self.list()?;
        unsafe { self.card.device.cmd_clear_attachments(list, &parts, &[area]) };
        Ok(())
    }
}
