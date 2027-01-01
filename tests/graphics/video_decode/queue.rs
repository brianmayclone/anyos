// SPDX-License-Identifier: MIT
//! Guest-only Vulkan dispatch model. Never resolve a real driver entry point.
use core::{
    ffi::{c_char, c_void, CStr},
    mem, ptr,
};
use libvideo_gpu::{
    readback::Layout,
    sequence::{AvcFrame, HevcReferences},
    vk::{self, Handle},
    AvcQueue, Device, HevcQueue, HevcResources, Instance, VideoResources,
};
use vk::{CommandBuffer as Cmd, Result as Status};
mod buffer;
pub use buffer::{compare_avc, compare_frame, comparison_device};

unsafe extern "system" fn proc_addr(_: vk::Device, name: *const c_char) -> vk::PFN_vkVoidFunction {
    let p = load(CStr::from_ptr(name));
    if p.is_null() {
        None
    } else {
        Some(mem::transmute::<*const c_void, unsafe extern "system" fn()>(p))
    }
}

unsafe extern "system" fn create(
    _: vk::Device,
    _: *const vk::FenceCreateInfo,
    _: *const vk::AllocationCallbacks,
    out: *mut vk::Fence,
) -> Status {
    out.write(vk::Fence::from_raw(1));
    Status::SUCCESS
}
unsafe extern "system" fn wait(
    device: vk::Device,
    _: u32,
    _: *const vk::Fence,
    _: u32,
    ns: u64,
) -> Status {
    if ns != 2_000_000_000 {
        return Status::ERROR_DEVICE_LOST;
    }
    if device.as_raw() == 2 {
        Status::TIMEOUT
    } else {
        Status::SUCCESS
    }
}
unsafe extern "system" fn result(
    _: vk::Device,
    _: vk::QueryPool,
    _: u32,
    count: u32,
    size: usize,
    data: *mut c_void,
    _: u64,
    flags: vk::QueryResultFlags,
) -> Status {
    if count != 1
        || size != mem::size_of::<vk::QueryResultStatusKHR>()
        || flags != vk::QueryResultFlags::WITH_STATUS_KHR
        || data.is_null()
    {
        return Status::NOT_READY;
    }
    data.cast::<vk::QueryResultStatusKHR>()
        .write(vk::QueryResultStatusKHR::COMPLETE);
    Status::SUCCESS
}

// Check each stub against ash's actual ABI before erasing the function type.
macro_rules! stub {
    ($abi:ident, ($($arg:ty),*) $(-> $ret:ty, $value:expr)?) => {{
        unsafe extern "system" fn f($(_: $arg),*) $(-> $ret)? { $($value)? }
        let typed: vk::$abi = f;
        typed as *const c_void
    }};
}
fn load(name: &CStr) -> *const c_void {
    match name.to_bytes() {
        b"vkGetDeviceProcAddr" => proc_addr as vk::PFN_vkGetDeviceProcAddr as *const c_void,
        b"vkCreateFence" => create as vk::PFN_vkCreateFence as *const c_void,
        b"vkWaitForFences" => wait as vk::PFN_vkWaitForFences as *const c_void,
        b"vkGetQueryPoolResults" => result as vk::PFN_vkGetQueryPoolResults as *const c_void,
        b"vkDestroyFence" => stub!(
            PFN_vkDestroyFence,
            (vk::Device, vk::Fence, *const vk::AllocationCallbacks)
        ),
        b"vkQueueSubmit" => {
            stub!(PFN_vkQueueSubmit,(vk::Queue,u32,*const vk::SubmitInfo,vk::Fence)->Status,Status::SUCCESS)
        }
        b"vkBeginCommandBuffer" => {
            stub!(PFN_vkBeginCommandBuffer,(Cmd,*const vk::CommandBufferBeginInfo)->Status,Status::SUCCESS)
        }
        b"vkEndCommandBuffer" => stub!(PFN_vkEndCommandBuffer,(Cmd)->Status,Status::SUCCESS),
        b"vkCmdPipelineBarrier2" => {
            stub!(PFN_vkCmdPipelineBarrier2, (Cmd, *const vk::DependencyInfo))
        }
        b"vkCmdResetQueryPool" => stub!(PFN_vkCmdResetQueryPool, (Cmd, vk::QueryPool, u32, u32)),
        b"vkCmdBeginQuery" => stub!(
            PFN_vkCmdBeginQuery,
            (Cmd, vk::QueryPool, u32, vk::QueryControlFlags)
        ),
        b"vkCmdEndQuery" => stub!(PFN_vkCmdEndQuery, (Cmd, vk::QueryPool, u32)),
        b"vkCmdBeginVideoCodingKHR" => stub!(
            PFN_vkCmdBeginVideoCodingKHR,
            (Cmd, *const vk::VideoBeginCodingInfoKHR)
        ),
        b"vkCmdControlVideoCodingKHR" => stub!(
            PFN_vkCmdControlVideoCodingKHR,
            (Cmd, *const vk::VideoCodingControlInfoKHR)
        ),
        b"vkCmdDecodeVideoKHR" => stub!(
            PFN_vkCmdDecodeVideoKHR,
            (Cmd, *const vk::VideoDecodeInfoKHR)
        ),
        b"vkCmdEndVideoCodingKHR" => stub!(
            PFN_vkCmdEndVideoCodingKHR,
            (Cmd, *const vk::VideoEndCodingInfoKHR)
        ),
        b"vkCmdCopyImageToBuffer" => stub!(
            PFN_vkCmdCopyImageToBuffer,
            (
                Cmd,
                vk::Image,
                vk::ImageLayout,
                vk::Buffer,
                u32,
                *const vk::BufferImageCopy
            )
        ),
        _ => ptr::null(),
    }
}

#[derive(Default)]
pub struct Model {
    good: HevcQueue,
    timeout: HevcQueue,
    pub consumed: u64,
}

impl Model {
    pub fn check(
        &mut self,
        r: &HevcResources,
        plan: &HevcReferences,
        layout: &Layout,
        consume: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        // SAFETY: all dispatch goes through typed local mocks. Handles are
        // scalar test tokens and never passed to a loader or dereferenced.
        unsafe {
            let instance = Instance::load_with(load, vk::Instance::from_raw(1));
            let queue = vk::Queue::from_raw(1);
            let cmd = Cmd::from_raw(self.consumed + 1);
            let device = Device::load_with(load, vk::Device::from_raw(1));
            self.good
                .execute(&device, &instance, queue, cmd, r, plan, layout, || {
                    consume()?;
                    self.consumed += 1;
                    Ok(())
                })?;
            let lost = Device::load_with(load, vk::Device::from_raw(2));
            let error = self
                .timeout
                .execute(&lost, &instance, queue, cmd, r, plan, layout, || Ok(()));
            let expected = if self.consumed == 1 {
                "decode completion unconfirmed, terminate probe"
            } else {
                "HEVC sequence stopped"
            };
            if error != Err(expected) || !self.timeout.pending() || self.good.pending() {
                return Err("unexpected HEVC mock queue state");
            }
        }
        Ok(())
    }
}

pub struct AvcModel {
    good: AvcQueue,
    timeout: AvcQueue,
    rejected: AvcQueue,
    consumed: u16,
}

impl AvcModel {
    pub fn new() -> Self {
        Self {
            good: AvcQueue::new(),
            timeout: AvcQueue::new(),
            rejected: AvcQueue::new(),
            consumed: 0,
        }
    }

    pub fn check(
        &mut self,
        r: &VideoResources,
        frame: &AvcFrame,
        layout: &Layout,
        index: u16,
    ) -> Result<(), &'static str> {
        // Only local stubs receive these handles. Device 2 times out on wait.
        unsafe {
            let instance = Instance::load_with(load, vk::Instance::from_raw(1));
            let device = Device::load_with(load, vk::Device::from_raw(1));
            let lost = Device::load_with(load, vk::Device::from_raw(2));
            let queue = vk::Queue::from_raw(1);
            let cmd = Cmd::from_raw(u64::from(index) + 1);
            self.good
                .execute(&device, &instance, queue, cmd, r, frame, layout, || {
                    self.consumed += 1;
                    Ok(())
                })?;
            if self.consumed != index + 1 || self.good.pending() {
                return Err("wrong AVC mock consumption");
            }

            let mut read_after_timeout = false;
            let timed_out =
                self.timeout
                    .execute(&lost, &instance, queue, cmd, r, frame, layout, || {
                        read_after_timeout = true;
                        Ok(())
                    });
            let expected = if index == 0 {
                "decode completion unconfirmed, terminate probe"
            } else {
                "AVC sequence stopped"
            };
            if timed_out != Err(expected) || !self.timeout.pending() || read_after_timeout {
                return Err("wrong AVC timeout state");
            }

            // Fail the first readback, then keep requesting subsequent frames.
            // Unlike a timed-out submission this has already passed its fence.
            let mut called = false;
            let rejected =
                self.rejected
                    .execute(&device, &instance, queue, cmd, r, frame, layout, || {
                        called = true;
                        Err("mock AVC readback rejected")
                    });
            let expected = if index == 0 {
                "mock AVC readback rejected"
            } else {
                "AVC sequence stopped"
            };
            if rejected != Err(expected) || self.rejected.pending() || called != (index == 0) {
                return Err("wrong AVC readback rejection state");
            }
        }
        Ok(())
    }
}
