//! Results of the calls for ports.
use std::ffi::{c_char, c_int};

pub const SUCCESS: c_int = 0;
pub const NO_SPACE: c_int = 3;
pub const INVALID_ARGUMENT: c_int = 4;
pub const INVALID_NAME: c_int = 15;
pub const INVALID_RIGHT: c_int = 17;
pub const TERMINATED: c_int = 37;
pub const TIMED_OUT: c_int = 49;

pub const SEND_INVALID_DATA: c_int = 0x1000_0002;
pub const SEND_INVALID_DEST: c_int = 0x1000_0003;
pub const SEND_INVALID_RIGHT: c_int = 0x1000_0007;
pub const SEND_TIMED_OUT: c_int = 0x1000_0004;
pub const RECEIVE_INVALID_NAME: c_int = 0x1000_4002;
pub const RECEIVE_TIMED_OUT: c_int = 0x1000_4003;
pub const RECEIVE_TOO_LARGE: c_int = 0x1000_4004;
pub const RECEIVE_PORT_DIED: c_int = 0x1000_4009;

pub extern "C" fn mach_error_string(code: c_int) -> *const c_char {
    match code {
        0 => c"(os/kern) successful",
        NO_SPACE => c"(os/kern) no space available",
        INVALID_ARGUMENT => c"(os/kern) invalid argument",
        5 => c"(os/kern) failure",
        INVALID_NAME => c"(os/kern) invalid name",
        INVALID_RIGHT => c"(os/kern) invalid right",
        46 => c"(os/kern) not supported",
        TIMED_OUT => c"(os/kern) operation timed out",
        SEND_INVALID_DEST => c"(ipc/send) invalid destination port",
        SEND_TIMED_OUT => c"(ipc/send) timed out",
        RECEIVE_TIMED_OUT => c"(ipc/rcv) timed out",
        RECEIVE_INVALID_NAME => c"(ipc/rcv) invalid name",
        RECEIVE_PORT_DIED => c"(ipc/rcv) port died",
        _ => c"unknown error code",
    }
    .as_ptr()
}
