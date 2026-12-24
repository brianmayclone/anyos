//! Host mode: load a library that was built for Linux from the directory in
//! `ANYOS_HOST_LIBRARIES`. Without that variable no library is available.

use std::ffi::{c_char, c_int, c_void, CString};

unsafe extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const RTLD_NOW: c_int = 2;

pub struct DlHandle(*mut c_void);

unsafe impl Send for DlHandle {}
unsafe impl Sync for DlHandle {}

/// Only the file name of the anyOS path counts.
pub fn dl_open(path: &str) -> Option<DlHandle> {
    let dir = std::env::var("ANYOS_HOST_LIBRARIES").ok()?;
    let file = CString::new(format!("{dir}/{}", path.rsplit('/').next()?)).ok()?;
    let handle = unsafe { dlopen(file.as_ptr(), RTLD_NOW) };
    (!handle.is_null()).then_some(DlHandle(handle))
}

pub fn dl_sym(handle: &DlHandle, name: &str) -> Option<*const ()> {
    let name = CString::new(name).ok()?;
    let symbol = unsafe { dlsym(handle.0, name.as_ptr()) };
    (!symbol.is_null()).then_some(symbol as *const ())
}
