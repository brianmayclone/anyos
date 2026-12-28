//! Memory, strings, random numbers and process start data.
use super::errno;
use std::ffi::{c_char, c_int, c_void, CStr};

pub static mut STACK_GUARD: usize = 0;
#[repr(transparent)]
pub struct Stream(pub *mut super::stream::File);
pub static mut STDIN: Stream = Stream(std::ptr::null_mut());
pub static mut STDOUT: Stream = Stream(std::ptr::null_mut());
pub static mut STDERR: Stream = Stream(std::ptr::null_mut());

pub fn init() {
    extern "C" {
        static stdin: *mut libc::FILE;
        static stdout: *mut libc::FILE;
        static stderr: *mut libc::FILE;
    }
    unsafe {
        let [input, output, errors] = super::stream::standard([stdin, stdout, stderr]);
        STDIN = Stream(input);
        STDOUT = Stream(output);
        STDERR = Stream(errors);
        let mut guard = 0usize;
        libc::getrandom((&raw mut guard).cast(), 8, 0);
        // A zero byte stops string functions from copying the guard.
        STACK_GUARD = guard & !0xff;
    }
}

pub extern "C" fn stack_chk_fail() -> ! {
    unsafe { super::extra::tell_calls("stack") };
    crate::fail(format_args!("the program damaged its stack and was stopped"))
}
pub unsafe extern "C" fn assert_rtn(function: *const c_char, file: *const c_char, line: c_int, text: *const c_char) -> ! {
    let s = |p: *const c_char| if p.is_null() { "?".into() } else { CStr::from_ptr(p).to_string_lossy() };
    eprintln!("Assertion failed: ({}), function {}, file {}, line {line}.", s(text), s(function), s(file));
    libc::abort()
}

const ANON: c_int = 0x1000;
fn map_flags(mac: c_int) -> c_int {
    super::bits(mac as u32, &[
        (0x1, libc::MAP_SHARED as u32), (0x10, libc::MAP_FIXED as u32),
        // macOS promises memory that may never be used. Haskell takes a terabyte.
        (0x2, (libc::MAP_PRIVATE | libc::MAP_NORESERVE) as u32),
        (0x40, libc::MAP_NORESERVE as u32), (ANON as u32, libc::MAP_ANONYMOUS as u32),
    ]) as c_int
}
pub unsafe extern "C" fn mmap(at: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void {
    // The descriptor of an anonymous mapping carries a tag on macOS.
    let fd = if flags & ANON != 0 { -1 } else { fd };
    const FIXED: c_int = 0x10;
    let _leaving = (flags & FIXED != 0).then(|| super::port::memory_leaves(at as usize, len));
    let p = super::pages::map(at, len, protection(prot), map_flags(flags), fd, offset);
    if p != libc::MAP_FAILED && fd < 0 && prot & 7 == 3 {
        super::port::area_begins(p as usize, len);
    }
    if p == libc::MAP_FAILED {
        refused("mmap", at as usize, len, format_args!("rights {prot}, flags {flags:#x}, file {fd} at {offset:#x}"));
    }
    p
}
/// Tells of a call for memory that failed, if messages are wanted. Leaves the error as it is.
pub fn refused(what: &str, at: usize, len: usize, more: std::fmt::Arguments) {
    if crate::debug() {
        let error = std::io::Error::last_os_error();
        eprintln!("mxe: {what} of {len:#x} bytes at {at:#x} failed: {error}; {more}");
        unsafe { *libc::__errno_location() = error.raw_os_error().unwrap_or(0) };
    }
}
pub unsafe extern "C" fn munmap(at: *mut c_void, len: usize) -> c_int {
    let _leaving = super::port::memory_leaves(at as usize, len);
    let r = super::pages::unmap(at, len);
    if r != 0 {
        refused("munmap", at as usize, len, format_args!("both must be whole pages"));
    }
    r
}
/// Translated code is only read, never executed.
pub fn protection(prot: c_int) -> c_int {
    if crate::arm64::active() && prot & 4 != 0 { prot & 3 | 1 } else { prot & 7 }
}
pub unsafe extern "C" fn mprotect(at: *mut c_void, len: usize, prot: c_int) -> c_int {
    if prot & 7 != 3 && at as usize != 0 && (at as usize).checked_add(len).is_some() {
        super::port::area_ends(at as usize, len);
    }
    let r = crate::sys::areas::mprotect(at, len, protection(prot));
    if r != 0 {
        refused("mprotect", at as usize, len, format_args!("rights {prot}"));
    }
    r
}
pub extern "C" fn code_is_new(at: usize, len: usize) {
    #[cfg(target_arch = "aarch64")]
    if let Some(end) = at.checked_add(len).filter(|&end| end > at) {
        // The native processor must see the new instructions after writes.
        // The compiler runtime knows the required cache line sizes and barriers.
        extern "C" {
            fn __clear_cache(start: *mut u8, end: *mut u8);
        }
        unsafe { __clear_cache(at as *mut u8, end as *mut u8) }
    }
    #[cfg(target_arch = "x86_64")]
    if crate::arm64::active() {
        crate::arm64::discard(at, len);
    }
}
/// The argument list is a pointer here.
pub unsafe extern "C" fn vsprintf_chk(out: *mut c_char, _flag: c_int, room: usize, format: *const c_char, args: *mut c_void) -> c_int {
    let n = vsnprintf_chk(out, room.min(i32::MAX as usize), 0, usize::MAX, format, args);
    check(n.max(0) as usize + 1, room);
    n
}
/// macOS has kept only a small place for programs that still ask for memory
/// this way. They take it from elsewhere when it is used up.
pub unsafe extern "C" fn sbrk(more: c_int) -> *mut c_void {
    const ROOM: usize = 4 << 20;
    static PLACE: std::sync::Mutex<(usize, usize)> = std::sync::Mutex::new((0, 0));
    let mut place = PLACE.lock().unwrap_or_else(|e| e.into_inner());
    if place.0 == 0 {
        let at = mmap(std::ptr::null_mut(), ROOM, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | ANON, -1, 0);
        if at as isize == -1 {
            return at;
        }
        *place = (at as usize, 0);
    }
    let used = place.1 as i64 + more as i64;
    if !(0..=ROOM as i64).contains(&used) {
        errno::fail(libc::ENOMEM);
        return -1isize as *mut c_void;
    }
    let old = place.0 + place.1;
    place.1 = used as usize;
    old as *mut c_void
}
/// What `if (@available(macOS 11, *))` asks: pairs of a platform and a version
/// as 0xMMMMmmpp. All that name macOS have to be there.
pub unsafe extern "C" fn availability(count: u32, versions: *const [u32; 2]) -> bool {
    const MACOS: u32 = 1;
    let mut parts = super::sysctl::PRODUCT.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let own = next() << 16 | next() << 8 | next();
    (0..count as usize).map(|i| *versions.add(i)).all(|[platform, version]| platform != MACOS || version <= own)
}
/// For AppKit: an open file without a name that lies in memory, of a fixed
/// size. The desktop shows windows from such files.
pub unsafe extern "C" fn shared_memory(len: usize) -> c_int {
    let fd = libc::memfd_create(c"window".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING);
    if fd < 0 {
        return fd;
    }
    let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
    if libc::ftruncate(fd, len as i64) != 0 || libc::fcntl(fd, libc::F_ADD_SEALS, seals) != 0 {
        libc::close(fd);
        return -1;
    }
    fd
}
/// As `sys_icache_invalidate`, with the end instead of the size. Java reports
/// the code that it writes this way.
pub extern "C" fn clear_cache(start: usize, end: usize) {
    code_is_new(start, end.saturating_sub(start));
}
/// With MXE_DEBUG the error output stays, even if the program sends its own
/// messages elsewhere. Otherwise ours would be lost with them.
pub unsafe extern "C" fn dup2(from: c_int, to: c_int) -> c_int {
    if to == 2 && from > 2 && crate::DEBUG.load(std::sync::atomic::Ordering::Relaxed) {
        return to;
    }
    let r = libc::dup2(from, to);
    super::kqueue::copied(from, r);
    r
}
pub unsafe extern "C" fn dup(from: c_int) -> c_int {
    let r = libc::dup(from);
    super::kqueue::copied(from, r);
    r
}
pub unsafe extern "C" fn mincore(at: *mut c_void, len: usize, out: *mut u8) -> c_int {
    // One byte for each page of the program, which can be several of the kernel.
    let page = super::pages::size();
    let mut parts = [0u8; 16];
    let count = page / 4096;
    for i in 0..len.div_ceil(page) {
        if libc::mincore(at.cast::<u8>().add(i * page).cast(), page, parts.as_mut_ptr()) != 0 {
            return -1;
        }
        *out.add(i) = parts[..count].iter().fold(0, |all, part| all | part);
    }
    0
}
pub unsafe extern "C" fn madvise(at: *mut c_void, len: usize, advice: c_int) -> c_int {
    let advice = match advice {
        0..=3 => advice,
        // Contents may be dropped, but do not have to be.
        4 | 5 | 7 => libc::MADV_FREE,
        _ => return 0,
    };
    let start = at as usize & !4095;
    if advice == libc::MADV_FREE && super::port::metal_holds(start, at as usize + len - start) {
        return 0;
    }
    let r = crate::sys::areas::madvise(start as *mut c_void, at as usize + len - start, advice);
    if r != 0 {
        refused("madvise", at as usize, len, format_args!("advice {advice}"));
    }
    r
}
pub unsafe extern "C" fn msync(at: *mut c_void, len: usize, flags: c_int) -> c_int {
    let flags = super::bits(flags as u32, &[(1, libc::MS_ASYNC as u32), (2, libc::MS_INVALIDATE as u32), (0x10, libc::MS_SYNC as u32)]);
    libc::msync(at, len, flags as c_int)
}

macro_rules! pattern {
    ($name:ident, $size:expr) => {
        pub unsafe extern "C" fn $name(out: *mut u8, pattern: *const u8, len: usize) {
            let p = (pattern as *const [u8; $size]).read_unaligned();
            for chunk in std::slice::from_raw_parts_mut(out, len).chunks_mut($size) {
                chunk.copy_from_slice(&p[..chunk.len()]);
            }
        }
    };
}
pattern!(memset_pattern4, 4);
pattern!(memset_pattern8, 8);
pattern!(memset_pattern16, 16);

/// Checked variants know the size of the destination.
fn check(len: usize, room: usize) {
    if len > room {
        crate::fail(format_args!("the program tried to write past the end of a buffer and was stopped"));
    }
}
pub unsafe extern "C" fn memcpy_chk(to: *mut c_void, from: *const c_void, len: usize, room: usize) -> *mut c_void {
    check(len, room);
    libc::memcpy(to, from, len)
}
pub unsafe extern "C" fn memmove_chk(to: *mut c_void, from: *const c_void, len: usize, room: usize) -> *mut c_void {
    check(len, room);
    libc::memmove(to, from, len)
}
pub unsafe extern "C" fn memset_chk(to: *mut c_void, value: c_int, len: usize, room: usize) -> *mut c_void {
    check(len, room);
    libc::memset(to, value, len)
}
pub unsafe extern "C" fn strcpy_chk(to: *mut c_char, from: *const c_char, room: usize) -> *mut c_char {
    check(libc::strlen(from) + 1, room);
    libc::strcpy(to, from)
}
pub unsafe extern "C" fn strcat_chk(to: *mut c_char, from: *const c_char, room: usize) -> *mut c_char {
    check(libc::strlen(to) + libc::strlen(from) + 1, room);
    libc::strcat(to, from)
}
pub unsafe extern "C" fn stpcpy_chk(to: *mut c_char, from: *const c_char, room: usize) -> *mut c_char {
    check(libc::strlen(from) + 1, room);
    libc::stpcpy(to, from)
}
pub unsafe extern "C" fn strncat_chk(to: *mut c_char, from: *const c_char, len: usize, room: usize) -> *mut c_char {
    check(libc::strlen(to) + libc::strnlen(from, len) + 1, room);
    libc::strncat(to, from, len)
}
/// Clears memory in a way that the compiler keeps.
pub unsafe extern "C" fn memset_s(to: *mut libc::c_void, room: usize, value: c_int, len: usize) -> c_int {
    if to.is_null() {
        return 22;
    }
    libc::memset(to, value, len.min(room));
    std::hint::black_box(to);
    if len > room { 84 } else { 0 }
}
/// Files have no access lists here, which is a normal answer.
pub unsafe extern "C" fn acl_get_file(_path: *const c_char, _kind: c_int) -> *mut libc::c_void {
    super::errno::fail(libc::ENOENT);
    std::ptr::null_mut()
}
pub unsafe extern "C" fn acl_set_file(_path: *const c_char, _kind: c_int, _acl: *mut libc::c_void) -> c_int {
    super::errno::fail(libc::EOPNOTSUPP)
}
pub extern "C" fn acl_free(_acl: *mut libc::c_void) -> c_int {
    0
}
pub unsafe extern "C" fn strncpy_chk(to: *mut c_char, from: *const c_char, len: usize, room: usize) -> *mut c_char {
    check(len, room);
    libc::strncpy(to, from, len)
}
pub unsafe extern "C" fn strlcpy_chk(to: *mut c_char, from: *const c_char, len: usize, room: usize) -> usize {
    check(len, room);
    super::strlcpy(to, from, len)
}
pub unsafe extern "C" fn strlcat_chk(to: *mut c_char, from: *const c_char, len: usize, room: usize) -> usize {
    check(len, room);
    super::strlcat(to, from, len)
}
extern "C" {
    fn vsnprintf(out: *mut c_char, len: usize, format: *const c_char, args: std::ffi::VaList) -> c_int;
}
pub unsafe extern "C" fn snprintf_chk(out: *mut c_char, len: usize, _flag: c_int, room: usize, format: *const c_char, args: ...) -> c_int {
    check(len, room);
    vsnprintf(out, len, format, args)
}
pub unsafe extern "C" fn sprintf_chk(out: *mut c_char, _flag: c_int, room: usize, format: *const c_char, args: ...) -> c_int {
    let n = vsnprintf(out, room.min(i32::MAX as usize), format, args);
    check(n.max(0) as usize + 1, room);
    n
}
/// The argument list is a pointer here.
pub unsafe extern "C" fn vsnprintf_chk(out: *mut c_char, len: usize, _flag: c_int, room: usize, format: *const c_char, args: *mut c_void) -> c_int {
    extern "C" {
        #[link_name = "vsnprintf"]
        fn raw(out: *mut c_char, len: usize, format: *const c_char, args: *mut c_void) -> c_int;
    }
    check(len, room);
    raw(out, len, format, args)
}

pub unsafe extern "C" fn strnstr(text: *const c_char, find: *const c_char, len: usize) -> *const c_char {
    let needle = CStr::from_ptr(find).to_bytes();
    let hay = std::slice::from_raw_parts(text as *const u8, libc::strnlen(text, len));
    if needle.is_empty() {
        return text;
    }
    hay.windows(needle.len()).position(|w| w == needle).map_or(std::ptr::null(), |i| text.add(i))
}

pub unsafe extern "C" fn arc4random_buf(out: *mut c_void, len: usize) {
    let mut done = 0;
    while done < len {
        let n = libc::getrandom((out as *mut u8).add(done).cast(), len - done, 0);
        if n > 0 {
            done += n as usize;
        } else if *libc::__errno_location() != libc::EINTR {
            crate::fail(format_args!("no random numbers available"));
        }
    }
}
pub extern "C" fn arc4random() -> u32 {
    let mut n = 0u32;
    unsafe { arc4random_buf((&raw mut n).cast(), 4) };
    n
}
pub extern "C" fn arc4random_uniform(bound: u32) -> u32 {
    if bound < 2 {
        return 0;
    }
    let reject = bound.wrapping_neg() % bound;
    loop {
        let n = arc4random();
        if n >= reject {
            return n % bound;
        }
    }
}
pub unsafe extern "C" fn cc_random(out: *mut c_void, len: usize) -> c_int {
    arc4random_buf(out, len);
    0
}

pub extern "C" fn get_argc() -> *mut c_int {
    unsafe { &raw mut (*crate::entry::vectors()).argc }
}
pub extern "C" fn get_argv() -> *mut *const *const c_char {
    unsafe { &raw mut (*crate::entry::vectors()).argv }
}
pub extern "C" fn get_environ() -> *mut c_void {
    extern "C" {
        static mut environ: *mut c_void;
    }
    (&raw mut environ).cast()
}
/// For programs that read the name themselves; filled in before they run.
pub static mut PROGNAME: *const c_char = c"".as_ptr();
pub unsafe extern "C" fn getprogname() -> *const c_char {
    let argv = (*crate::entry::vectors()).argv;
    if argv.is_null() || (*argv).is_null() {
        return c"".as_ptr();
    }
    let slash = libc::strrchr(*argv, b'/' as c_int);
    if slash.is_null() { *argv } else { slash.add(1) }
}

/// Runs the thread-local destructors of the main thread first.
pub unsafe extern "C" fn exit(code: c_int) -> ! {
    if crate::debug() {
        eprintln!("mxe: the program ends itself with {code}");
        crate::arm64::report();
    }
    super::pthread::finish_thread();
    libc::exit(code)
}
pub unsafe extern "C" fn unsupported() -> c_int {
    errno::fail(libc::ENOSYS)
}
pub extern "C" fn zero() -> c_int {
    0
}
pub unsafe extern "C" fn bzero(p: *mut c_void, len: usize) {
    libc::memset(p, 0, len);
}
pub extern "C" fn good_size(size: usize) -> usize {
    size.next_multiple_of(16)
}
pub unsafe extern "C" fn bcmp(a: *const c_void, b: *const c_void, len: usize) -> c_int {
    libc::memcmp(a, b, len)
}
pub extern "C" fn none() -> *const c_void {
    std::ptr::null()
}

pub extern "C" fn fd_set_fits(fd: c_int, _set: *const c_void, unlimited: c_int) -> c_int {
    (fd >= 0 && (fd < 1024 || unlimited != 0)) as c_int
}

/// How urgent reading and writing are. All of it is equal here, which is what
/// a program is told: `IOPOL_DEFAULT`.
pub extern "C" fn getiopolicy_np(_kind: c_int, _scope: c_int) -> c_int {
    0
}
pub extern "C" fn setiopolicy_np(_kind: c_int, _scope: c_int, _policy: c_int) -> c_int {
    0
}
