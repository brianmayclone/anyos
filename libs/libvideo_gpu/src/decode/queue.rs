// SPDX-License-Identifier: MIT
//! Serial submission for an isolated diagnostic with caller-owned resources.
use super::{
    serial::{HevcRecorder, HevcResources},
    submit_and_wait, Layout, Result,
};
use crate::sequence::HevcReferences;
use ash::vk;
use core::cell::Cell;

pub(super) unsafe fn submit_checked(
    device: &ash::Device,
    queue: vk::Queue,
    cmd: vk::CommandBuffer,
    query: vk::QueryPool,
    pending: &Cell<bool>,
    rejected: &'static str,
) -> Result<()> {
    let fence = device
        .create_fence(&vk::FenceCreateInfo::default(), None)
        .map_err(|_| "decode fence failed")?;
    if fence == vk::Fence::null() {
        return Err("missing decode fence");
    }
    let submit = vk::SubmitInfo::default().command_buffers(core::slice::from_ref(&cmd));
    submit_and_wait(
        pending,
        device.queue_submit(queue, &[submit], fence),
        |timeout| device.wait_for_fences(&[fence], true, timeout),
        || device.destroy_fence(fence, None),
    )?;
    let mut status = [vk::QueryResultStatusKHR::NOT_READY];
    device
        .get_query_pool_results(query, 0, &mut status, vk::QueryResultFlags::WITH_STATUS_KHR)
        .map_err(|_| "missing decode result")?;
    if status[0] != vk::QueryResultStatusKHR::COMPLETE {
        return Err(rejected);
    }
    Ok(())
}

/// One sequence on a fixed queue. No driver resource is owned by this object.
#[derive(Default)]
pub struct HevcQueue {
    recorder: HevcRecorder,
    bound: Option<(vk::Device, vk::Queue)>,
    pending: Cell<bool>,
    stopped: bool,
}

impl HevcQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// True if the caller must keep all resources alive until process exit.
    pub fn pending(&self) -> bool {
        self.pending.get()
    }

    /// Record, submit, check the result, then consume the staging copy.
    /// Any failure permanently stops this sequence. Only the fence wait
    /// has a two-second timeout. Driver entry points may block independently.
    ///
    /// # Safety
    /// Run in an isolated probe. Meet the resource requirements of
    /// [HevcRecorder::record] with an initial-state primary command buffer
    /// on the supplied externally synchronized queue. Flush input first.
    /// Invalidate noncoherent staging memory before reading it in consume.
    /// If pending() is true after an error, terminate without freeing any
    /// device resources, including the command pool, images or buffers.
    pub unsafe fn execute(
        &mut self,
        device: &ash::Device,
        instance: &ash::Instance,
        queue: vk::Queue,
        cmd: vk::CommandBuffer,
        resources: &HevcResources,
        plan: &HevcReferences,
        layout: &Layout,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if self.stopped {
            return Err("HEVC sequence stopped");
        }
        // Never allow another command to observe speculative recorder state
        // after a failed submit, missing result, or unsuccessful readback.
        self.stopped = true;
        let binding = (device.handle(), queue);
        if queue == vk::Queue::null()
            || cmd == vk::CommandBuffer::null()
            || self.bound.is_some_and(|prior| prior != binding)
        {
            return Err("invalid or changed HEVC queue or command buffer");
        }
        device
            .begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .map_err(|_| "begin decode failed")?;
        self.recorder
            .record(device, instance, cmd, resources, plan, layout)?;
        device
            .end_command_buffer(cmd)
            .map_err(|_| "end decode failed")?;
        submit_checked(
            device,
            queue,
            cmd,
            resources.query,
            &self.pending,
            "decoder rejected HEVC picture",
        )?;
        consume()?;
        self.bound = Some(binding);
        self.stopped = false;
        Ok(())
    }
}
