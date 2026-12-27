//! SYS_DRIVER_VISIT (736): the session in which drivers from outside are
//! tried. op, address, length. Versions without it always answer 0.
//!
//! | op | | who |
//! |---|---|---|
//! | 0 | 1 + restarts that are left, 0 without a visit | all |
//! | 1 | begin with this data, 1 if it is kept | the application, once approved |
//! | 2, 3 | read (length) and replace (1) the data | the program of the visit |
//! | 4 | end | the program of the visit and the desktop before a sign-in |
//! | 5 | restart the computer | the program of the visit |
//! | 6 | start the program, its TID | the desktop before a sign-in |
#[cfg(not(all(feature = "driver-visit", target_arch = "x86_64")))]
pub fn dispatch(_op: u32, _address: u64, _length: u32) -> u32 {
    0
}

#[cfg(all(feature = "driver-visit", target_arch = "x86_64"))]
pub fn dispatch(op: u32, address: u64, length: u32) -> u32 {
    use super::{authorization, helpers::{copy_to_user_bytes, copy_user_bytes}, is_compositor};
    use crate::{drivers::module::visit, task::{scheduler, users::driver_visit}};
    let data = || copy_user_bytes(address, length as usize, visit::MOST_DATA).map(|d| d[..].to_vec());
    let desktop = || is_compositor() && scheduler::current_thread_is_root();
    match op {
        0 => visit::state().map_or(0, |left| 1 + left as u32),
        1 if authorization::driver_visit() => {
            let done = data().is_some_and(visit::open);
            authorization::spend(authorization::DRIVER_VISIT);
            done as u32
        }
        2 => {
            let Some(data) = visit::data().filter(|d| d.len() <= length as usize) else { return 0 };
            if copy_to_user_bytes(address, &data, data.len()) { data.len() as u32 } else { 0 }
        }
        3 => data().is_some_and(visit::keep) as u32,
        4 if driver_visit::is_current() || desktop() => {
            visit::close();
            1
        }
        5 if visit::may_restart() => super::sys_shutdown(1),
        6 if desktop() => visit::program(),
        _ => 0,
    }
}
