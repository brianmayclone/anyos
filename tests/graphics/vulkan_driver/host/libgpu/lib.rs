//! What the driver takes from libgpu, with the Vulkan loader of the host.
use std::ffi::{c_char, c_int, c_void, CString};

#[path = "../../../../../libs/libgpu/src/abi.rs"]
mod abi;
pub use abi::*;

extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

pub struct Library(*mut c_void);

impl Library {
    pub fn open(_path: &str) -> Option<Self> {
        let found = unsafe { dlopen(c"libvulkan.so.1".as_ptr(), 2) };
        (!found.is_null()).then_some(Self(found))
    }

    /// # Safety
    /// `T` is the pointer type of the function with this name.
    pub unsafe fn symbol<T>(&self, name: &str) -> Option<T> {
        let name = CString::new(name).ok()?;
        let found = dlsym(self.0, name.as_ptr());
        (!found.is_null()).then(|| std::mem::transmute_copy(&found))
    }
}

#[repr(C)]
pub struct DrvAttrib {
    pub location: u32,
    pub components: u32,
    pub attr_type: u32,
    pub offset: u32,
    pub normalized: u32,
}
