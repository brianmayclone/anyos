//! Vulkan for native programs: opens `/Libraries/libvulkan.so` and shows
//! pictures in windows, see docs/graphics-api.md#native-programs.
//!
//! This crate has no Vulkan types of its own. Give the function of [`open`] to
//! the bindings of your choice, such as `ash::Entry::from_static_fn`.
#![no_std]

use core::ffi::{c_char, c_void};
use core::sync::atomic::{AtomicPtr, Ordering};

pub type Function = unsafe extern "system" fn();
/// `vkGetInstanceProcAddr`. The first argument is the instance.
pub type GetInstanceProcAddr = unsafe extern "system" fn(*mut c_void, *const c_char) -> Option<Function>;

/// None if this system has no Vulkan library. It stays open until the program
/// ends. An instance may still have no device.
pub fn open() -> Option<GetInstanceProcAddr> {
    static FOUND: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
    let mut found = FOUND.load(Ordering::Acquire).cast_const();
    if found.is_null() {
        let library = dynlink::dl_open("/Libraries/libvulkan.so")?;
        found = dynlink::dl_sym(&library, "vkGetInstanceProcAddr")?;
        FOUND.store(found.cast_mut(), Ordering::Release);
    }
    // SAFETY: the library exports this name with this type.
    Some(unsafe { core::mem::transmute::<*const (), GetInstanceProcAddr>(found) })
}

/// A place that shows pictures, such as the canvas of a window.
pub trait Target {
    /// Width and height in pixels.
    fn size(&self) -> (u32, u32);
    /// Show `pixels`, 0xAARRGGBB, `stride` of them per line. False if they no
    /// longer fit. Then the program hears `VK_ERROR_OUT_OF_DATE_KHR` and creates
    /// a new swapchain. With `VK_PRESENT_MODE_FIFO_KHR` it should wait for the screen.
    fn show(&self, pixels: &[u32], stride: usize, width: u32, height: u32) -> bool;
}

/// Goes into `pNext` of `VkHeadlessSurfaceCreateInfoEXT`, see
/// libs/libvulkan/vulkan_anyos.h.
#[repr(C)]
pub struct Window {
    kind: u32,
    next: *const c_void,
    window: *const c_void,
    size: unsafe extern "C" fn(*const c_void, *mut u32, *mut u32),
    show: unsafe extern "C" fn(*const c_void, *const u32, u32, u32, u32) -> u32,
}

impl Window {
    /// The surface and its swapchains keep using `target`, so it has to live
    /// for the rest of the program. Vulkan calls it on the thread that asks for
    /// the size or presents.
    pub fn new<T: Target + Sync>(target: &'static T) -> Self {
        Self {
            kind: 0x5956_4e41,
            next: core::ptr::null(),
            window: core::ptr::from_ref(target).cast(),
            size: size::<T>,
            show: show::<T>,
        }
    }
}

unsafe extern "C" fn size<T: Target>(target: *const c_void, width: *mut u32, height: *mut u32) {
    // SAFETY: `Window::new` has stored a target of this type for ever, and the
    // library gives places for both results.
    unsafe { (*width, *height) = (*target.cast::<T>()).size() }
}

unsafe extern "C" fn show<T: Target>(target: *const c_void, pixels: *const u32, stride: u32, width: u32, height: u32) -> u32 {
    let stride = stride as usize / 4;
    // SAFETY: as above. The library hands over whole lines of a mapped picture,
    // the last one possibly without what follows its pixels.
    unsafe {
        let pixels = core::slice::from_raw_parts(pixels, stride * (height as usize - 1) + width as usize);
        (*target.cast::<T>()).show(pixels, stride, width, height) as u32
    }
}
