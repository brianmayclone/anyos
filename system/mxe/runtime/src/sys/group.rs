//! Groups. A program that anyOS starts itself finds no `/etc/group`; then there
//! are the group of its user and the one of the system. `struct group` is the
//! same on Linux and macOS.
use super::errno;
use std::ffi::{c_char, c_int, CStr};

struct Own([libc::group; 2]);
unsafe impl Send for Own {}
unsafe impl Sync for Own {}

unsafe fn own(fits: impl Fn(&libc::group) -> bool) -> Option<&'static libc::group> {
    static OWN: std::sync::OnceLock<Own> = std::sync::OnceLock::new();
    static mut NOBODY: *mut c_char = std::ptr::null_mut();
    let group = |name: &'static CStr, gid| libc::group {
        gr_name: name.as_ptr().cast_mut(), gr_passwd: c"*".as_ptr().cast_mut(), gr_gid: gid, gr_mem: &raw mut NOBODY,
    };
    OWN.get_or_init(|| Own([group(c"wheel", 0), group(c"users", libc::getgid())])).0.iter().find(|g| fits(g))
}
unsafe fn is_named(g: &libc::group, name: *const c_char) -> bool {
    libc::strcmp(g.gr_name, name) == 0
}
fn pointer(g: Option<&'static libc::group>) -> *mut libc::group {
    g.map_or(std::ptr::null_mut(), |g| std::ptr::from_ref(g).cast_mut())
}

pub unsafe extern "C" fn getgrgid(gid: u32) -> *mut libc::group {
    let g = libc::getgrgid(gid);
    if g.is_null() { pointer(own(|g| g.gr_gid == gid)) } else { g }
}
pub unsafe extern "C" fn getgrnam(name: *const c_char) -> *mut libc::group {
    let g = libc::getgrnam(name);
    if g.is_null() { pointer(own(|g| is_named(g, name))) } else { g }
}
unsafe fn finish(r: c_int, fallback: Option<&'static libc::group>, out: *mut libc::group, result: *mut *mut libc::group) -> c_int {
    match fallback {
        Some(g) if (*result).is_null() => {
            out.write(*g);
            *result = out;
            0
        }
        _ => errno::returned(r),
    }
}
pub unsafe extern "C" fn getgrgid_r(gid: u32, out: *mut libc::group, buffer: *mut c_char, len: usize, result: *mut *mut libc::group) -> c_int {
    finish(libc::getgrgid_r(gid, out, buffer, len, result), own(|g| g.gr_gid == gid), out, result)
}
pub unsafe extern "C" fn getgrnam_r(name: *const c_char, out: *mut libc::group, buffer: *mut c_char, len: usize, result: *mut *mut libc::group) -> c_int {
    finish(libc::getgrnam_r(name, out, buffer, len, result), own(|g| is_named(g, name)), out, result)
}
