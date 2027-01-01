//! Streams of stdio. A program gets a `FILE` with the layout of macOS, because
//! it looks into it itself: `getc` and `putc` count `_r` or `_w` down and call
//! `__srget` or `__swbuf` below zero, and libraries such as fmt ask `_flags`
//! whether they may write to the buffer. Here it says that there is none, so
//! that everybody calls the functions below. The stream of musl behind it does
//! the work and keeps the data.
use super::place;
use libc::{c_char, c_int, c_long, c_void, FILE};
use std::ffi::VaList;
use std::ptr::{addr_of, addr_of_mut, null_mut};

const ROOM: usize = 8 << 10;
const UNBUFFERED: i16 = 2;
const AT_END: i16 = 0x20;
const FAILED: i16 = 0x40;

#[repr(C)]
pub struct File {
    /// Not equal to `buffer`: libraries take that for a sign that they may
    /// move the place in the file without this stream.
    next: *mut u8,
    reads: c_int,
    writes: c_int,
    flags: i16,
    fd: i16,
    buffer: *mut u8,
    size: c_int,
    _pad: c_int,
    line: c_int,
    _rest: [usize; 13],
    // From here on nothing that macOS has.
    real: *mut FILE,
    memory: *mut c_char,
}
const _: () = assert!(std::mem::offset_of!(File, real) == 152 && std::mem::offset_of!(File, line) == 40);

const NONE: File = File { next: null_mut(), reads: 0, writes: 0, flags: UNBUFFERED, fd: -1, buffer: null_mut(), size: 0, _pad: 0, line: 0, _rest: [0; 13], real: null_mut(), memory: null_mut() };
static mut STANDARD: [File; 3] = [NONE; 3];

unsafe fn fill(file: *mut File, real: *mut FILE, kind: c_int) {
    let fd = libc::fileno(real);
    (*file).next = addr_of_mut!((*file)._rest).cast();
    (*file).fd = i16::try_from(fd).unwrap_or(-1);
    (*file).real = real;
    if kind == libc::_IONBF {
        libc::setvbuf(real, null_mut(), kind, 0);
        return;
    }
    (*file).memory = libc::malloc(ROOM).cast();
    if !(*file).memory.is_null() {
        libc::setvbuf(real, (*file).memory, kind, ROOM);
    }
}
fn kind_of(fd: c_int) -> c_int {
    if unsafe { libc::isatty(fd) } == 1 { libc::_IOLBF } else { libc::_IOFBF }
}
/// The three streams that every program starts with.
pub unsafe fn standard(real: [*mut FILE; 3]) -> [*mut File; 3] {
    let all = addr_of_mut!(STANDARD).cast::<File>();
    for (n, kind) in [libc::_IOFBF, kind_of(1), libc::_IONBF].into_iter().enumerate() {
        fill(all.add(n), real[n], kind);
    }
    [all, all.add(1), all.add(2)]
}
unsafe fn made(real: *mut FILE) -> *mut File {
    if real.is_null() {
        return null_mut();
    }
    let errno = *libc::__errno_location();
    let file = Box::into_raw(Box::new(NONE));
    fill(file, real, kind_of(libc::fileno(real)));
    *libc::__errno_location() = errno;
    file
}
unsafe fn real(file: *mut File) -> *mut FILE {
    if file.is_null() { null_mut() } else { (*file).real }
}
/// `feof` and `ferror` of old programs look at the flags themselves.
unsafe fn note(file: *mut File) {
    if !file.is_null() {
        // musl starts its stream with them: 16 for the end, 32 for a failure.
        let now = *(*file).real.cast::<u32>();
        (*file).flags = UNBUFFERED | if now & 16 != 0 { AT_END } else { 0 } | if now & 32 != 0 { FAILED } else { 0 };
    }
}

mod raw {
    use super::*;
    extern "C" {
        pub fn getw(f: *mut FILE) -> c_int;
        pub fn getc(f: *mut FILE) -> c_int;
        pub fn putc(c: c_int, f: *mut FILE) -> c_int;
        pub fn ungetwc(c: u32, f: *mut FILE) -> u32;
        pub fn fgetwc(f: *mut FILE) -> u32;
        pub fn fputwc(c: i32, f: *mut FILE) -> u32;
        pub fn fputws(s: *const i32, f: *mut FILE) -> c_int;
        pub fn fwide(f: *mut FILE, mode: c_int) -> c_int;
        pub fn flockfile(f: *mut FILE);
        pub fn ftrylockfile(f: *mut FILE) -> c_int;
        pub fn funlockfile(f: *mut FILE);
        pub fn getc_unlocked(f: *mut FILE) -> c_int;
        pub fn putc_unlocked(c: c_int, f: *mut FILE) -> c_int;
        pub fn open_memstream(data: *mut *mut c_char, size: *mut usize) -> *mut FILE;
        pub fn vfprintf(f: *mut FILE, format: *const c_char, args: *mut c_void) -> c_int;
        pub fn vfscanf(f: *mut FILE, format: *const c_char, args: *mut c_void) -> c_int;
        pub fn vfwprintf(f: *mut FILE, format: *const i32, args: *mut c_void) -> c_int;
        pub fn vfwscanf(f: *mut FILE, format: *const i32, args: *mut c_void) -> c_int;
    }
}
/// The same functions for the list of a variadic function in Rust.
mod list {
    use super::*;
    extern "C" {
        pub fn vfprintf(f: *mut FILE, format: *const c_char, args: VaList) -> c_int;
        pub fn vfscanf(f: *mut FILE, format: *const c_char, args: VaList) -> c_int;
        pub fn vfwprintf(f: *mut FILE, format: *const i32, args: VaList) -> c_int;
        pub fn vfwscanf(f: *mut FILE, format: *const i32, args: VaList) -> c_int;
    }
}

/// Functions that only need the stream behind the one of the program. It stands
/// where the semicolon is.
macro_rules! through {
    ($($from:ident::$name:ident($($before:ident: $kind:ty),*; $($after:ident: $more:ty),*) $(-> $back:ty)?;)*) => {
        $(pub unsafe extern "C" fn $name($($before: $kind,)* file: *mut File $(, $after: $more)*) $(-> $back)? {
            let back = $from::$name($($before,)* real(file) $(, $after)*);
            note(file);
            back
        })*
    };
}
pub unsafe extern "C" fn fwrite(from: *const c_void, size: usize, n: usize, file: *mut File) -> usize {
    // Use the same locked stream and error flags for single-byte writes.
    if size == 1 && n == 1 {
        return (fputc(*from.cast::<u8>() as c_int, file) != libc::EOF) as usize;
    }
    let written = libc::fwrite(from, size, n, real(file));
    note(file);
    written
}

through! {
    libc::fgetc(;) -> c_int; raw::getc(;) -> c_int; raw::getw(;) -> c_int; raw::getc_unlocked(;) -> c_int;
    libc::fputc(c: c_int;) -> c_int; raw::putc(c: c_int;) -> c_int; raw::putc_unlocked(c: c_int;) -> c_int;
    libc::ungetc(c: c_int;) -> c_int; libc::fgets(s: *mut c_char, n: c_int;) -> *mut c_char; libc::fputs(s: *const c_char;) -> c_int;
    libc::fread(to: *mut c_void, size: usize, n: usize;) -> usize;
    raw::fgetwc(;) -> u32; raw::fputwc(c: i32;) -> u32; raw::fputws(s: *const i32;) -> c_int; raw::ungetwc(c: u32;) -> u32; raw::fwide(; mode: c_int) -> c_int;
    libc::fseek(; by: c_long, from: c_int) -> c_int; libc::fseeko(; by: i64, from: c_int) -> c_int; libc::ftell(;) -> c_long; libc::ftello(;) -> i64; libc::rewind(;);
    libc::fgetpos(; place: *mut libc::fpos_t) -> c_int; libc::fsetpos(; place: *const libc::fpos_t) -> c_int;
    libc::fflush(;) -> c_int; libc::feof(;) -> c_int; libc::ferror(;) -> c_int; libc::clearerr(;); libc::fileno(;) -> c_int;
    raw::vfprintf(; format: *const c_char, args: *mut c_void) -> c_int; raw::vfscanf(; format: *const c_char, args: *mut c_void) -> c_int;
    raw::vfwprintf(; format: *const i32, args: *mut c_void) -> c_int; raw::vfwscanf(; format: *const i32, args: *mut c_void) -> c_int;
}
pub unsafe extern "C" fn flockfile(file: *mut File) {
    raw::flockfile(real(file))
}
pub unsafe extern "C" fn ftrylockfile(file: *mut File) -> c_int {
    raw::ftrylockfile(real(file))
}
pub unsafe extern "C" fn funlockfile(file: *mut File) {
    raw::funlockfile(real(file))
}
pub unsafe fn print(file: *mut File, format: *const c_char, args: VaList) -> c_int {
    let n = list::vfprintf(real(file), format, args);
    note(file);
    n
}
pub unsafe extern "C" fn fprintf(file: *mut File, format: *const c_char, args: ...) -> c_int {
    print(file, format, args)
}
pub unsafe extern "C" fn fscanf(file: *mut File, format: *const c_char, args: ...) -> c_int {
    let n = list::vfscanf(real(file), format, args);
    note(file);
    n
}
pub unsafe extern "C" fn fwprintf(file: *mut File, format: *const i32, args: ...) -> c_int {
    let n = list::vfwprintf(real(file), format, args);
    note(file);
    n
}
pub unsafe extern "C" fn fwscanf(file: *mut File, format: *const i32, args: ...) -> c_int {
    let n = list::vfwscanf(real(file), format, args);
    note(file);
    n
}
pub unsafe extern "C" fn getdelim(line: *mut *mut c_char, size: *mut usize, end: c_int, file: *mut File) -> isize {
    let n = super::given::getdelim(line, size, end, real(file));
    note(file);
    n
}
pub unsafe extern "C" fn getline(line: *mut *mut c_char, size: *mut usize, file: *mut File) -> isize {
    getdelim(line, size, b'\n' as c_int, file)
}

pub unsafe extern "C" fn fopen(path: *const c_char, mode: *const c_char) -> *mut File {
    made(place::with(path, |path| libc::fopen(path, mode)))
}
pub unsafe extern "C" fn fdopen(fd: c_int, mode: *const c_char) -> *mut File {
    made(libc::fdopen(fd, mode))
}
pub unsafe extern "C" fn popen(command: *const c_char, mode: *const c_char) -> *mut File {
    made(super::proc::popen(command, mode))
}
pub unsafe extern "C" fn fmemopen(data: *mut c_void, len: usize, mode: *const c_char) -> *mut File {
    made(libc::fmemopen(data, len, mode))
}
pub unsafe extern "C" fn open_memstream(data: *mut *mut c_char, size: *mut usize) -> *mut File {
    made(raw::open_memstream(data, size))
}
pub unsafe extern "C" fn tmpfile() -> *mut File {
    made(libc::tmpfile())
}
pub unsafe extern "C" fn freopen(path: *const c_char, mode: *const c_char, file: *mut File) -> *mut File {
    if crate::debug() && libc::fileno(real(file)) == 2 {
        return file; // the messages stay visible
    }
    // musl gives back the same stream, or none and has closed it.
    let new = if path.is_null() { libc::freopen(path, mode, real(file)) } else { place::with(path, |path| libc::freopen(path, mode, real(file))) };
    if new.is_null() {
        gone(file);
        return null_mut();
    }
    note(file);
    file
}
/// The stream behind it is closed.
unsafe fn gone(file: *mut File) {
    libc::free((*file).memory.cast());
    (*file).memory = null_mut();
    if !(addr_of!(STANDARD).cast::<File>()..addr_of!(STANDARD).cast::<File>().add(3)).contains(&file.cast_const()) {
        drop(Box::from_raw(file));
    }
}
pub unsafe extern "C" fn fclose(file: *mut File) -> c_int {
    let r = libc::fclose(real(file));
    let errno = *libc::__errno_location();
    gone(file);
    *libc::__errno_location() = errno;
    r
}
pub unsafe extern "C" fn pclose(file: *mut File) -> c_int {
    let r = super::proc::pclose(real(file));
    // Not one of `popen`: it stays open.
    if r != -1 || *libc::__errno_location() != libc::ECHILD {
        gone(file);
    }
    r
}
/// The memory of the program is not used: it may be gone before the stream.
pub unsafe extern "C" fn setvbuf(file: *mut File, _memory: *mut c_char, mode: c_int, _size: usize) -> c_int {
    if mode == libc::_IONBF {
        return libc::setvbuf(real(file), null_mut(), mode, 0);
    }
    if (*file).memory.is_null() {
        (*file).memory = libc::malloc(ROOM).cast();
    }
    libc::setvbuf(real(file), (*file).memory, mode, if (*file).memory.is_null() { 0 } else { ROOM })
}
pub unsafe extern "C" fn setbuf(file: *mut File, memory: *mut c_char) {
    setvbuf(file, memory, if memory.is_null() { libc::_IONBF } else { libc::_IOFBF }, 0);
}
pub unsafe extern "C" fn setbuffer(file: *mut File, memory: *mut c_char, _size: c_int) {
    setbuf(file, memory)
}
pub unsafe extern "C" fn setlinebuf(file: *mut File) -> c_int {
    setvbuf(file, null_mut(), libc::_IOLBF, 0)
}

/// The slow way of `getc`, which has counted `_r` down before.
pub unsafe extern "C" fn srget(file: *mut File) -> c_int {
    (*file).reads = 0;
    fgetc(file)
}
/// The slow way of `putc`, which has counted `_w` down before.
pub unsafe extern "C" fn swbuf(c: c_int, file: *mut File) -> c_int {
    (*file).writes = 0;
    fputc(c, file)
}
