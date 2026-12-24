//! Memory of the host and of the program. These functions take the place of
//! those of musl, so a block may come from either side and go back to the other.
//!
//! As on macOS since version 13, a freed block is filled with zeros and small
//! blocks stay mapped. Programs that look into a freed object find it empty.
use crate::sys::zones;
use std::ffi::{c_int, c_void};

extern "C" {
    fn mi_malloc(size: usize) -> *mut c_void;
    fn mi_calloc(count: usize, size: usize) -> *mut c_void;
    fn mi_realloc(p: *mut c_void, size: usize) -> *mut c_void;
    fn mi_free(p: *mut c_void);
    fn mi_usable_size(p: *const c_void) -> usize;
    fn mi_memalign(alignment: usize, size: usize) -> *mut c_void;
    fn mi_posix_memalign(out: *mut *mut c_void, alignment: usize, size: usize) -> c_int;
}
/// Larger blocks go back to the system, or are too expensive to clear.
const CLEARED: usize = 128 << 10;

#[no_mangle]
unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    mi_malloc(size)
}
#[no_mangle]
unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
    mi_calloc(count, size)
}
#[no_mangle]
unsafe extern "C" fn realloc(p: *mut c_void, size: usize) -> *mut c_void {
    if zones::is_foreign(p) {
        return zones::realloc_foreign(p, size);
    }
    mi_realloc(p, size)
}
#[no_mangle]
unsafe extern "C" fn free(p: *mut c_void) {
    if p.is_null() {
        return;
    }
    if zones::is_foreign(p) {
        return zones::free_foreign(p);
    }
    let size = mi_usable_size(p);
    if size <= CLEARED {
        std::ptr::write_bytes(p as *mut u8, 0, size);
    }
    mi_free(p)
}
#[no_mangle]
unsafe extern "C" fn memalign(alignment: usize, size: usize) -> *mut c_void {
    mi_memalign(alignment, size)
}
#[no_mangle]
unsafe extern "C" fn aligned_alloc(alignment: usize, size: usize) -> *mut c_void {
    mi_memalign(alignment, size)
}
#[no_mangle]
unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, alignment: usize, size: usize) -> c_int {
    mi_posix_memalign(out, alignment, size)
}
#[no_mangle]
unsafe extern "C" fn malloc_usable_size(p: *const c_void) -> usize {
    if zones::is_foreign(p) {
        return zones::size_of_foreign(p);
    }
    mi_usable_size(p)
}
