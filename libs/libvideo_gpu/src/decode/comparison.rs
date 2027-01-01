// SPDX-License-Identifier: MIT
//! Feed completed Vulkan copies to the ordered clip comparator.
use super::{
    queue::SerialQueue,
    serial::{Plan, VideoResources},
    Layout, Result, Staging,
};
use crate::{
    readback::FrameComparison,
    sequence::{AvcFrame, HevcReferences},
};
use ash::vk;

pub type AvcComparison<'d, 'a> = Comparison<'d, 'a, AvcFrame>;
pub type HevcComparison<'d, 'a> = Comparison<'d, 'a, HevcReferences>;

/// Own one private staging buffer for an isolated, bounded diagnostic.
/// Other device resources remain the responsibility of the caller.
pub struct Comparison<'d, 'a, P: Plan> {
    device: &'d ash::Device,
    layout: &'a Layout,
    comparison: FrameComparison<'a>,
    staging: Staging<'d>,
    queue: SerialQueue<P>,
    stopped: bool,
}

impl<'d, 'a, P: Plan> Comparison<'d, 'a, P> {
    /// # Safety
    /// Supply the live device's memory properties. Keep the device valid
    /// through drop, or until process termination on unconfirmed completion.
    pub unsafe fn new(
        device: &'d ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        layout: &'a Layout,
        order: &[u8],
        planar: &'a [u8],
    ) -> Result<Self> {
        let comparison = FrameComparison::new(layout, order, planar)?;
        Ok(Self {
            device,
            layout,
            comparison,
            staging: Staging::new(device, memory, layout)?,
            queue: SerialQueue::new(),
            stopped: false,
        })
    }

    pub(super) fn take_query(&mut self) -> Option<(i32, Option<i32>)> {
        self.queue.last_query.take()
    }

    pub fn pending(&self) -> bool {
        self.queue.pending()
    }

    /// # Safety
    /// Follow [SerialQueue::execute] for all resources except the staging
    /// buffer, which is supplied internally. On pending completion, exit the
    /// probe without destroying the device or any caller-owned resources.
    pub unsafe fn execute(
        &mut self,
        instance: &ash::Instance,
        queue: vk::Queue,
        cmd: vk::CommandBuffer,
        resources: &VideoResources,
        plan: &P,
    ) -> Result<()> {
        if self.stopped {
            return Err("video comparison stopped");
        }
        self.stopped = true;
        let staging = &self.staging;
        staging.clear(self.comparison.fill_byte()?)?;
        let resources = VideoResources {
            staging: staging.buffer,
            ..*resources
        };
        let result = self.queue.execute(
            self.device,
            instance,
            queue,
            cmd,
            &resources,
            plan,
            self.layout,
            || staging.read(|planes| self.comparison.compare(planes).map(|_| ())),
        );
        if self.pending() {
            self.staging.retain_until_exit();
        }
        result?;
        self.stopped = false;
        Ok(())
    }

    pub fn finish(self) -> Result<usize> {
        if self.stopped {
            return Err("video comparison stopped");
        }
        self.comparison.finish()
    }
}
