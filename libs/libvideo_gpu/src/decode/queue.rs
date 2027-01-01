// SPDX-License-Identifier: MIT
//! Serial submission for an isolated diagnostic with caller-owned resources.
use super::{
    serial::{Plan, Recorder, VideoResources},
    submit_and_wait, Layout, Result,
};
use crate::sequence::{AvcFrame, HevcReferences};
use ash::vk;
use core::cell::Cell;

pub(super) unsafe fn submit_checked(
    device: &ash::Device,
    queue: vk::Queue,
    cmd: vk::CommandBuffer,
    query: vk::QueryPool,
    pending: &Cell<bool>,
    last_query: &mut Option<(i32, Option<i32>)>,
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
    let result =
        device.get_query_pool_results(query, 0, &mut status, vk::QueryResultFlags::WITH_STATUS_KHR);
    *last_query = Some(match result {
        Ok(()) => (vk::Result::SUCCESS.as_raw(), Some(status[0].as_raw())),
        Err(error) => (error.as_raw(), None),
    });
    result.map_err(|_| "missing decode result")?;
    if status[0] != vk::QueryResultStatusKHR::COMPLETE {
        return Err(rejected);
    }
    Ok(())
}

pub type AvcQueue = SerialQueue<AvcFrame>;
pub type HevcQueue = SerialQueue<HevcReferences>;

/// One sequence on a fixed queue. No driver resource is owned by this object.
pub struct SerialQueue<P: Plan> {
    recorder: Recorder<P>,
    bound: Option<(vk::Device, vk::Queue)>,
    pending: Cell<bool>,
    stopped: bool,
    pub(super) last_query: Option<(i32, Option<i32>)>,
}

impl<P: Plan> Default for SerialQueue<P> {
    fn default() -> Self {
        Self {
            recorder: Recorder::new(),
            bound: None,
            pending: Cell::new(false),
            stopped: false,
            last_query: None,
        }
    }
}

impl<P: Plan> SerialQueue<P> {
    pub fn new() -> Self {
        Self::default()
    }

    /// True if the caller must keep all resources alive until process exit.
    pub fn pending(&self) -> bool {
        self.pending.get()
    }

    /// Raw VkResult and, only on success, the signed decode status.
    /// No result exists if execution stopped before the query.
    pub fn last_query(&self) -> Option<(i32, Option<i32>)> {
        self.last_query
    }

    /// Record, submit, check the result, then consume the staging copy.
    /// Any failure permanently stops this sequence. Only the fence wait
    /// has a two-second timeout. Driver entry points may block independently.
    ///
    /// # Safety
    /// Run in an isolated probe. Meet the resource requirements of
    /// [Recorder::record] with an initial-state primary command buffer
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
        resources: &VideoResources,
        plan: &P,
        layout: &Layout,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.last_query = None;
        if self.stopped {
            return Err(P::STOPPED);
        }
        // Never allow another command to observe speculative recorder state
        // after a failed submit, missing result, or unsuccessful readback.
        self.stopped = true;
        let binding = (device.handle(), queue);
        if queue == vk::Queue::null()
            || cmd == vk::CommandBuffer::null()
            || self.bound.is_some_and(|prior| prior != binding)
        {
            return Err("invalid or changed video queue or command buffer");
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
            &mut self.last_query,
            P::REJECTED,
        )?;
        consume()?;
        self.bound = Some(binding);
        self.stopped = false;
        Ok(())
    }
}
