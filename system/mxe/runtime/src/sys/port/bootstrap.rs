//! Ports that programs publish by name.
use super::{codes::*, new_port, space};
use std::ffi::{c_char, c_int, CStr};

const UNKNOWN_SERVICE: c_int = 1102;
pub static mut BOOTSTRAP: u32 = 0x303;
pub unsafe extern "C" fn bootstrap_check_in(_port: u32, name: *const c_char, out: *mut u32) -> c_int {
    let mut s = space();
    let port = s.add(new_port(5));
    s.services.insert(CStr::from_ptr(name).to_bytes().to_vec(), port);
    *out = port;
    SUCCESS
}
pub unsafe extern "C" fn bootstrap_register(_port: u32, name: *const c_char, service: u32) -> c_int {
    space().services.insert(CStr::from_ptr(name).to_bytes().to_vec(), service);
    SUCCESS
}
/// Services of other processes cannot be reached.
pub unsafe extern "C" fn bootstrap_look_up(_port: u32, name: *const c_char, out: *mut u32) -> c_int {
    let s = space();
    match s.services.get(CStr::from_ptr(name).to_bytes()).filter(|p| s.ports.contains_key(p)) {
        Some(p) => {
            *out = *p;
            SUCCESS
        }
        None => UNKNOWN_SERVICE,
    }
}
pub extern "C" fn bootstrap_strerror(code: c_int) -> *const c_char {
    match code {
        0 => c"success",
        UNKNOWN_SERVICE => c"unknown service name",
        _ => c"unknown error",
    }
    .as_ptr()
}
