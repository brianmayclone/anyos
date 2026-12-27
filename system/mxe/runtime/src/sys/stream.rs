//! Streams of stdio. Programs contain `getc` and `putc` themselves: they count
//! `_r` or `_w` of their `FILE` down and call `__srget` or `__swbuf` below zero.
//! In a `FILE` of musl the halves of its pointers are there:
//!
//!     macOS   _r at 8    _w at 12    _lbfsize at 40
//!     musl    read position at 8     write position at 40
//!
//! `getc` always takes the call if the lower half of the read position is
//! negative as a number, `putc` if that of the write position is not. So the
//! place of its buffer decides about a stream, and it is chosen here.
use super::place;
use libc::{c_char, c_int, FILE};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::OnceLock;

const SIZE: usize = 8 << 10;
const COUNT: usize = 1024;
const HALF: usize = 1 << 31;
static OWNERS: [[AtomicUsize; COUNT]; 2] = [const { [const { AtomicUsize::new(0) }; COUNT] }; 2];

/// Buffers for writing start here, those for reading `HALF` further.
fn base() -> usize {
    static BASE: OnceLock<usize> = OnceLock::new();
    *BASE.get_or_init(|| unsafe {
        let none = std::ptr::null_mut();
        let map = |at, size, access, flags| crate::sys::areas::mmap(at, size, access, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | flags, -1, 0);
        let all = map(none, 4 * HALF, libc::PROT_NONE, 0);
        if all == libc::MAP_FAILED {
            return 0;
        }
        let base = (all as usize).next_multiple_of(2 * HALF);
        crate::sys::areas::munmap(all, 4 * HALF);
        let part = |at: usize| map(at as *mut _, SIZE * COUNT, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_FIXED_NOREPLACE) == at as *mut _;
        if part(base) && part(base + HALF) { base } else { 0 }
    })
}

fn buffer(reads: usize, n: usize) -> *mut c_char {
    (base() + reads * HALF + n * SIZE) as *mut c_char
}
unsafe fn place_buffer(stream: *mut FILE, reads: bool, mode: c_int) {
    if stream.is_null() || base() == 0 {
        return;
    }
    let owners = &OWNERS[reads as usize];
    let free = owners.iter().position(|o| o.compare_exchange(0, stream as usize, AcqRel, Relaxed).is_ok());
    if let Some(n) = free {
        libc::setvbuf(stream, buffer(reads as usize, n), libc::_IOFBF, SIZE);
        if mode != libc::_IOFBF {
            libc::setvbuf(stream, std::ptr::null_mut(), mode, 0);
        }
    }
}
fn release(stream: *mut FILE) {
    for owner in OWNERS.iter().flatten() {
        let _ = owner.compare_exchange(stream as usize, 0, AcqRel, Relaxed);
    }
}
unsafe fn made(stream: *mut FILE, mode: *const c_char) -> *mut FILE {
    if !stream.is_null() {
        let errno = *libc::__errno_location();
        let kind = if libc::isatty(libc::fileno(stream)) == 1 { libc::_IOLBF } else { libc::_IOFBF };
        place_buffer(stream, *mode as u8 == b'r', kind);
        *libc::__errno_location() = errno;
    }
    stream
}

pub unsafe fn standard(input: *mut FILE, output: *mut FILE, errors: *mut FILE) {
    let kind = if libc::isatty(1) == 1 { libc::_IOLBF } else { libc::_IOFBF };
    place_buffer(input, true, libc::_IOFBF);
    place_buffer(output, false, kind);
    place_buffer(errors, false, libc::_IONBF);
}
pub unsafe extern "C" fn fopen(path: *const c_char, mode: *const c_char) -> *mut FILE {
    let stream = place::with(path, |path| libc::fopen(path, mode));
    made(stream, mode)
}
pub unsafe extern "C" fn fdopen(fd: c_int, mode: *const c_char) -> *mut FILE {
    made(libc::fdopen(fd, mode), mode)
}
pub unsafe extern "C" fn popen(command: *const c_char, mode: *const c_char) -> *mut FILE {
    made(super::proc::popen(command, mode), mode)
}
pub unsafe extern "C" fn fmemopen(data: *mut std::ffi::c_void, len: usize, mode: *const c_char) -> *mut FILE {
    made(libc::fmemopen(data, len, mode), mode)
}
pub unsafe extern "C" fn tmpfile() -> *mut FILE {
    made(libc::tmpfile(), c"w".as_ptr())
}
pub unsafe extern "C" fn freopen(path: *const c_char, mode: *const c_char, stream: *mut FILE) -> *mut FILE {
    if crate::debug() && libc::fileno(stream) == 2 {
        return stream; // the messages stay visible
    }
    let new = if path.is_null() { libc::freopen(path, mode, stream) } else { place::with(path, |path| libc::freopen(path, mode, stream)) };
    if new.is_null() {
        release(stream);
    }
    new
}
unsafe fn close(stream: *mut FILE, how: unsafe extern "C" fn(*mut FILE) -> c_int) -> c_int {
    // Another stream may get the address of this one as soon as it is closed.
    let own = OWNERS.iter().flatten().find(|o| o.load(Acquire) == stream as usize);
    own.inspect(|o| o.store(1, Release));
    let r = how(stream);
    own.inspect(|o| o.store(0, Release));
    r
}
pub unsafe extern "C" fn fclose(stream: *mut FILE) -> c_int {
    close(stream, libc::fclose)
}
pub unsafe extern "C" fn pclose(stream: *mut FILE) -> c_int {
    close(stream, super::proc::pclose)
}
/// The memory of the program is not used, see above.
pub unsafe extern "C" fn setvbuf(stream: *mut FILE, _memory: *mut c_char, mode: c_int, _size: usize) -> c_int {
    let own = OWNERS.iter().flatten().position(|o| o.load(Acquire) == stream as usize);
    match own.filter(|_| mode != libc::_IONBF) {
        Some(n) => libc::setvbuf(stream, buffer(n / COUNT, n % COUNT), mode, SIZE),
        None => libc::setvbuf(stream, std::ptr::null_mut(), mode, 0),
    }
}
pub unsafe extern "C" fn setbuf(stream: *mut FILE, memory: *mut c_char) {
    setvbuf(stream, memory, if memory.is_null() { libc::_IONBF } else { libc::_IOFBF }, 0);
}
pub unsafe extern "C" fn setbuffer(stream: *mut FILE, memory: *mut c_char, _size: c_int) {
    setbuf(stream, memory)
}
pub unsafe extern "C" fn setlinebuf(stream: *mut FILE) -> c_int {
    setvbuf(stream, std::ptr::null_mut(), libc::_IOLBF, 0)
}

/// The slow way of `getc`, which has counted `_r` down before.
pub unsafe extern "C" fn srget(stream: *mut FILE) -> c_int {
    let count = (stream as *mut c_int).add(2);
    *count = (*count).wrapping_add(1);
    libc::fgetc(stream)
}
/// The slow way of `putc`, which has counted `_w` down before.
pub unsafe extern "C" fn swbuf(c: c_int, stream: *mut FILE) -> c_int {
    let room = (stream as *mut c_int).add(3);
    *room = (*room).wrapping_add(1);
    libc::fputc(c, stream)
}
