//! Exception handling is not implemented yet. A backtrace is empty and a
//! thrown exception ends the program with a message.
use std::ffi::{c_int, c_void};

pub extern "C" fn backtrace(_f: *const c_void, _context: *mut c_void) -> c_int {
    5 // _URC_END_OF_STACK
}
pub extern "C" fn raise(_exception: *mut c_void) -> c_int {
    eprintln!("mxe: this program raised an exception, which MXE cannot handle yet");
    unsafe { libc::abort() }
}
