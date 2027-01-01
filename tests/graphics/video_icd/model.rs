// SPDX-License-Identifier: MIT
//! Local preflight dispatch for /video-check. Enumeration succeeds with no adapters.
use ash::vk::{self, Handle};
use core::{
    ffi::{c_char, CStr},
    mem,
};

unsafe extern "system" fn create(
    _: *const vk::InstanceCreateInfo<'_>,
    _: *const vk::AllocationCallbacks<'_>,
    instance: *mut vk::Instance,
) -> vk::Result {
    unsafe { instance.write(vk::Instance::from_raw(1)) };
    vk::Result::SUCCESS
}

unsafe extern "system" fn destroy(_: vk::Instance, _: *const vk::AllocationCallbacks<'_>) {}

unsafe extern "system" fn enumerate(
    _: vk::Instance,
    count: *mut u32,
    _: *mut vk::PhysicalDevice,
) -> vk::Result {
    unsafe { count.write(0) };
    vk::Result::SUCCESS
}

unsafe extern "system" fn lookup(
    instance: vk::Instance,
    name: *const c_char,
) -> vk::PFN_vkVoidFunction {
    // Check each signature against ash before erasing it for Vulkan dispatch.
    let address = match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"vkCreateInstance" => create as vk::PFN_vkCreateInstance as *const (),
        b"vkDestroyInstance" if instance.as_raw() == 1 => {
            destroy as vk::PFN_vkDestroyInstance as *const ()
        }
        b"vkEnumeratePhysicalDevices" if instance.as_raw() == 1 => {
            enumerate as vk::PFN_vkEnumeratePhysicalDevices as *const ()
        }
        _ => return None,
    };
    Some(unsafe { mem::transmute::<*const (), unsafe extern "system" fn()>(address) })
}

pub fn entry() -> ash::Entry {
    // All callbacks are local functions with static lifetime.
    unsafe {
        ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: lookup,
        })
    }
}
