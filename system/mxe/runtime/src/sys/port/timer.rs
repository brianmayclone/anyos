//! Timers that send a message to a port, for run loops.
use super::{codes::*, mach_port_destroy, new_port, space};
use std::ffi::c_int;

pub extern "C" fn mk_timer_create() -> u32 {
    space().add(new_port(1))
}
fn set_timer(name: u32, time: Option<u64>) -> Result<Option<u64>, c_int> {
    let mut s = space();
    let old = std::mem::replace(&mut s.ports.get_mut(&name).ok_or(INVALID_NAME)?.timer, time);
    s.wake(name);
    Ok(old)
}
pub extern "C" fn mk_timer_arm(name: u32, time: u64) -> c_int {
    set_timer(name, Some(time)).err().unwrap_or(SUCCESS)
}
pub unsafe extern "C" fn mk_timer_cancel(name: u32, out: *mut u64) -> c_int {
    match set_timer(name, None) {
        Ok(old) => {
            if !out.is_null() {
                *out = old.unwrap_or(0);
            }
            SUCCESS
        }
        Err(e) => e,
    }
}
pub extern "C" fn mk_timer_destroy(name: u32) -> c_int {
    mach_port_destroy(0, name)
}
