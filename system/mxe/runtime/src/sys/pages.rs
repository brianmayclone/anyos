//! The size of a page as programs know it. It is 4 KB for Intel programs, as
//! in the kernel, and 16 KB on Apple processors, where many programs have that
//! number built in: V8, for one, aligns to it and gives back what lies beyond.
//! So every mapping of such a program begins at a multiple of 16 KB and no
//! other one shares its last 16 KB.
use std::ffi::{c_int, c_void};
use std::ptr::null_mut;

/// The page of the kernel.
pub const SMALL: usize = 4096;
const APPLE: usize = 16384;

pub fn size() -> usize {
    if crate::arm64::active() { APPLE } else { SMALL }
}
/// `getpagesize`.
pub extern "C" fn for_programs() -> c_int {
    size() as c_int
}
/// For the variables that programs read.
pub fn tell() {
    unsafe {
        super::mach::PAGE_SIZE = size();
        super::mach::PAGE_MASK = size() - 1;
        super::mach::PAGE_SHIFT = size().trailing_zeros() as c_int;
    }
}
/// Whole pages, or the length itself if that is too large.
pub fn whole(len: usize) -> usize {
    len.checked_next_multiple_of(size()).unwrap_or(len)
}
/// Room of whole pages at a multiple of `align`, which is at least a page.
pub unsafe fn reserve(len: usize, align: usize, prot: c_int, flags: c_int) -> *mut c_void {
    let first = crate::sys::areas::mmap(null_mut(), len, prot, flags, -1, 0);
    if first == libc::MAP_FAILED || first as usize % align == 0 {
        return first;
    }
    crate::sys::areas::munmap(first, len);
    let Some(more) = len.checked_add(align - SMALL) else {
        *libc::__errno_location() = libc::ENOMEM;
        return libc::MAP_FAILED;
    };
    let all = crate::sys::areas::mmap(null_mut(), more, prot, flags, -1, 0);
    if all == libc::MAP_FAILED {
        return all;
    }
    let (start, end) = (all as usize, all as usize + more);
    let at = start.next_multiple_of(align);
    if at > start {
        crate::sys::areas::munmap(all, at - start);
    }
    if end > at + len {
        crate::sys::areas::munmap((at + len) as *mut c_void, end - at - len);
    }
    at as *mut c_void
}
/// `mmap` of Linux for memory that belongs to the program.
pub unsafe fn map(at: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void {
    let page = size();
    if page == SMALL || len == 0 {
        return crate::sys::areas::mmap(at, len, prot, flags, fd, offset);
    }
    let all = whole(len);
    let own = flags & libc::MAP_ANONYMOUS != 0;
    if flags & (libc::MAP_FIXED | libc::MAP_FIXED_NOREPLACE) != 0 {
        let len = if own && at as usize % page == 0 { all } else { len };
        return crate::sys::areas::mmap(at, len, prot, flags, fd, offset);
    }
    if !at.is_null() {
        // The wish of the program, if there is room.
        let at = (at as usize & !(page - 1)) as *mut c_void;
        let p = crate::sys::areas::mmap(at, if own { all } else { len }, prot, flags | libc::MAP_FIXED_NOREPLACE, fd, offset);
        if p == at && (own || len.next_multiple_of(SMALL) == all) {
            return p;
        }
        if p != libc::MAP_FAILED {
            crate::sys::areas::munmap(p, if own { all } else { len });
        }
    }
    if own {
        return reserve(all, page, prot, flags);
    }
    // Behind the end of a file the rest of the page is empty memory.
    let p = reserve(all, page, prot & 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE);
    if p == libc::MAP_FAILED {
        return p;
    }
    let file = crate::sys::areas::mmap(p, len, prot, flags | libc::MAP_FIXED, fd, offset);
    if file == libc::MAP_FAILED {
        let error = *libc::__errno_location();
        crate::sys::areas::munmap(p, all);
        *libc::__errno_location() = error;
    }
    file
}
/// Private memory that may be written.
pub unsafe fn fresh(len: usize) -> *mut c_void {
    map(null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0)
}
/// How much `unmap` gives back for this length.
pub fn leaving(at: usize, len: usize) -> usize {
    if at % size() == 0 { whole(len) } else { len.checked_next_multiple_of(SMALL).unwrap_or(len) }
}
/// `munmap` for memory that belongs to the program, up to the end of its last page.
pub unsafe fn unmap(at: *mut c_void, len: usize) -> c_int {
    crate::sys::areas::munmap(at, leaving(at as usize, len))
}
