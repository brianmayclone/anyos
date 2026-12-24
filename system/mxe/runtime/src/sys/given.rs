//! Blocks that functions of the C library hand over to the program, which frees
//! them. A program with an allocator of its own may do so without asking
//! `free` of the system, so then they come from there.
use super::{names, zones};
use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;

/// Moves a block of the host to the allocator of the program, if it has one.
pub unsafe fn moved<T>(block: *mut T, size: usize) -> *mut T {
    if block.is_null() || !zones::has_foreign() {
        return block;
    }
    let new = zones::malloc(size);
    if !new.is_null() {
        std::ptr::copy_nonoverlapping(block as *const u8, new as *mut u8, size);
    }
    libc::free(block as *mut c_void);
    new as *mut T
}
unsafe fn text(s: *mut c_char) -> *mut c_char {
    if s.is_null() { s } else { moved(s, libc::strlen(s) + 1) }
}

pub unsafe extern "C" fn strdup(s: *const c_char) -> *mut c_char {
    strndup(s, usize::MAX)
}
pub unsafe extern "C" fn strndup(s: *const c_char, most: usize) -> *mut c_char {
    let len = libc::strnlen(s, most);
    let new = zones::malloc(len + 1) as *mut c_char;
    if !new.is_null() {
        std::ptr::copy_nonoverlapping(s, new, len);
        *new.add(len) = 0;
    }
    new
}
pub unsafe extern "C" fn wcsdup(s: *const libc::wchar_t) -> *mut libc::wchar_t {
    let size = (libc::wcslen(s) + 1) * size_of::<libc::wchar_t>();
    let new = zones::malloc(size) as *mut libc::wchar_t;
    if !new.is_null() {
        std::ptr::copy_nonoverlapping(s as *const u8, new as *mut u8, size);
    }
    new
}
pub unsafe extern "C" fn getcwd(out: *mut c_char, size: usize) -> *mut c_char {
    let own = libc::getcwd(out, size);
    if out.is_null() { text(own) } else { own }
}
pub unsafe extern "C" fn tempnam(folder: *const c_char, prefix: *const c_char) -> *mut c_char {
    extern "C" {
        fn tempnam(folder: *const c_char, prefix: *const c_char) -> *mut c_char;
    }
    text(tempnam(folder, prefix))
}
/// The whole path in a new block.
pub unsafe fn realpath(path: *const c_char) -> *mut c_char {
    text(names::with(path, |path| libc::realpath(path, null_mut())))
}
/// `realloc` keeps a block where it is from, so only the first one matters.
pub unsafe extern "C" fn getdelim(line: *mut *mut c_char, size: *mut usize, end: c_int, file: *mut libc::FILE) -> isize {
    extern "C" {
        fn getdelim(line: *mut *mut c_char, size: *mut usize, end: c_int, file: *mut libc::FILE) -> isize;
    }
    if zones::has_foreign() && !line.is_null() && !size.is_null() && (*line).is_null() {
        const FIRST: usize = 128;
        *line = zones::malloc(FIRST) as *mut c_char;
        *size = if (*line).is_null() { 0 } else { FIRST };
    }
    getdelim(line, size, end, file)
}
pub unsafe extern "C" fn getline(line: *mut *mut c_char, size: *mut usize, file: *mut libc::FILE) -> isize {
    getdelim(line, size, b'\n' as c_int, file)
}
/// What a function of the `asprintf` family has made.
pub unsafe fn printed(out: *mut *mut c_char, length: c_int) -> c_int {
    if length >= 0 {
        *out = moved(*out, length as usize + 1);
        if (*out).is_null() {
            return -1;
        }
    }
    length
}
