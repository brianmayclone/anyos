//! Changes in folders for CoreServices, whose streams are in
//! `small/CoreServices/events.m`. The numbers of the events are those of the kernel.
use super::names;
use std::ffi::{c_char, c_int};

pub unsafe extern "C" fn mxe_watch_open() -> c_int {
    libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC)
}
/// Returns the number of the folder, or -1.
pub unsafe extern "C" fn mxe_watch_add(fd: c_int, folder: *const c_char) -> c_int {
    const ENTRIES: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO;
    let mask = libc::IN_MODIFY | libc::IN_ATTRIB | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_ONLYDIR | ENTRIES;
    names::with(folder, |folder| libc::inotify_add_watch(fd, folder, mask))
}
pub unsafe extern "C" fn mxe_watch_remove(fd: c_int, number: c_int) -> c_int {
    libc::inotify_rm_watch(fd, number)
}
