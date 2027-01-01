// SPDX-License-Identifier: MIT
//! Feed completed Vulkan copies to the ordered clip comparator.
use super::{serial::HevcResources, HevcQueue, Layout, Result, Staging};
use crate::{readback::FrameComparison, sequence::HevcReferences};
use ash::vk;

/// Own one private staging buffer for an isolated, bounded diagnostic.
/// Other device resources remain the responsibility of the caller.
pub struct HevcComparison<'d, 'a> {
    device: &'d ash::Device,
    layout: &'a Layout,
    comparison: FrameComparison<'a>,
    staging: Staging<'d>,
    queue: HevcQueue,
    stopped: bool,
}

impl<'d, 'a> HevcComparison<'d, 'a> {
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
            queue: HevcQueue::new(),
            stopped: false,
        })
    }

    pub fn pending(&self) -> bool {
        self.queue.pending()
    }

    /// # Safety
    /// Follow [HevcQueue::execute] for all resources except the staging
    /// buffer, which is supplied internally. On pending completion, exit the
    /// probe without destroying the device or any caller-owned resources.
    pub unsafe fn execute(
        &mut self,
        instance: &ash::Instance,
        queue: vk::Queue,
        cmd: vk::CommandBuffer,
        resources: &HevcResources,
        plan: &HevcReferences,
    ) -> Result<()> {
        if self.stopped {
            return Err("HEVC comparison stopped");
        }
        self.stopped = true;
        let staging = &self.staging;
        staging.clear(self.comparison.fill_byte()?)?;
        let resources = HevcResources {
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
            return Err("HEVC comparison stopped");
        }
        self.comparison.finish()
    }
}
