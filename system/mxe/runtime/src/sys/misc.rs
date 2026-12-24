//! Memory, strings, random numbers and process start data.
use super::errno;
use std::ffi::{c_char, c_int, c_void, CStr};

pub static mut STACK_GUARD: usize = 0;
#[repr(transparent)]
pub struct Stream(pub *mut libc::FILE);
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
        super::stream::standard(stdin, stdout, stderr);
        STDIN = Stream(stdin);
        STDOUT = Stream(stdout);
        STDERR = Stream(stderr);
        let mut guard = 0usize;
        libc::getrandom((&raw mut guard).cast(), 8, 0);
        // A zero byte stops string functions from copying the guard.
        STACK_GUARD = guard & !0xff;
    }
}

pub extern "C" fn stack_chk_fail() -> ! {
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
        (0x1, libc::MAP_SHARED as u32), (0x2, libc::MAP_PRIVATE as u32), (0x10, libc::MAP_FIXED as u32),
        (0x40, libc::MAP_NORESERVE as u32), (ANON as u32, libc::MAP_ANONYMOUS as u32),
    ]) as c_int
}
pub unsafe extern "C" fn mmap(at: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void {
    // The descriptor of an anonymous mapping carries a tag on macOS.
    let fd = if flags & ANON != 0 { -1 } else { fd };
    libc::mmap(at, len, protection(prot), map_flags(flags), fd, offset)
}
/// Translated code is only read, never executed.
pub fn protection(prot: c_int) -> c_int {
    if crate::arm64::active() && prot & 4 != 0 { prot & 3 | 1 } else { prot & 7 }
}
pub unsafe extern "C" fn mprotect(at: *mut c_void, len: usize, prot: c_int) -> c_int {
    libc::mprotect(at, len, protection(prot))
}
pub extern "C" fn code_is_new(at: usize, len: usize) {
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
    libc::dup2(from, to)
}
pub unsafe extern "C" fn mincore(at: *mut c_void, len: usize, out: *mut u8) -> c_int {
    libc::mincore(at, len, out)
}
pub unsafe extern "C" fn madvise(at: *mut c_void, len: usize, advice: c_int) -> c_int {
    let advice = match advice {
        0..=3 => advice,
        // Contents may be dropped, but do not have to be.
        4 | 5 | 7 => libc::MADV_FREE,
        _ => return 0,
    };
    let start = at as usize & !4095;
    libc::madvise(start as *mut c_void, at as usize + len - start, advice)
}
pub unsafe extern "C" fn msync(at: *mut c_void, len: usize, flags: c_int) -> c_int {
    let flags = super::bits(flags as u32, &[(1, libc::MS_ASYNC as u32), (2, libc::MS_INVALIDATE as u32), (0x10, libc::MS_SYNC as u32)]);
    libc::msync(at, len, flags as c_int)
}

pub unsafe extern "C" fn malloc_size(p: *mut c_void) -> usize {
    if p.is_null() { 0 } else { libc::malloc_usable_size(p) }
}
/// Programs call these functions through the zone, too (SQLite does).
#[repr(C)]
struct Zone {
    reserved: [usize; 2],
    size: unsafe extern "C" fn(usize, *mut c_void) -> usize,
    malloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    calloc: unsafe extern "C" fn(usize, usize, usize) -> *mut c_void,
    valloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    free: unsafe extern "C" fn(usize, *mut c_void),
    realloc: unsafe extern "C" fn(usize, *mut c_void, usize) -> *mut c_void,
    destroy: unsafe extern "C" fn(usize),
    name: &'static std::ffi::CStr,
    batch: [usize; 2],
    introspect: &'static [usize; 24],
    version: usize,
    memalign: unsafe extern "C" fn(usize, usize, usize) -> *mut c_void,
    free_sized: unsafe extern "C" fn(usize, *mut c_void, usize),
    rest: [usize; 8],
}
unsafe extern "C" fn zone_size(_zone: usize, p: *mut c_void) -> usize {
    malloc_size(p)
}
unsafe extern "C" fn zone_valloc(zone: usize, size: usize) -> *mut c_void {
    zone_memalign(zone, 4096, size)
}
unsafe extern "C" fn zone_destroy(_zone: usize) {}
unsafe extern "C" fn zone_free_sized(_zone: usize, p: *mut c_void, _size: usize) {
    libc::free(p)
}
static ZONE: Zone = Zone {
    reserved: [0; 2], size: zone_size, malloc: zone_malloc, calloc: zone_calloc, valloc: zone_valloc, free: zone_free, realloc: zone_realloc,
    destroy: zone_destroy, name: c"DefaultMallocZone", batch: [0; 2], introspect: &[0; 24], version: 6, memalign: zone_memalign,
    free_sized: zone_free_sized, rest: [0; 8],
};
/// All zones are the one of the C library.
pub extern "C" fn malloc_default_zone() -> usize {
    &ZONE as *const Zone as usize
}
pub unsafe extern "C" fn zone_malloc(_zone: usize, size: usize) -> *mut c_void {
    libc::malloc(size)
}
pub unsafe extern "C" fn zone_calloc(_zone: usize, count: usize, size: usize) -> *mut c_void {
    libc::calloc(count, size)
}
pub unsafe extern "C" fn zone_realloc(_zone: usize, p: *mut c_void, size: usize) -> *mut c_void {
    libc::realloc(p, size)
}
pub unsafe extern "C" fn zone_free(_zone: usize, p: *mut c_void) {
    libc::free(p)
}
pub unsafe extern "C" fn zone_memalign(_zone: usize, align: usize, size: usize) -> *mut c_void {
    let mut p = std::ptr::null_mut();
    libc::posix_memalign(&mut p, align.max(8), size);
    p
}
pub unsafe extern "C" fn reallocf(p: *mut c_void, size: usize) -> *mut c_void {
    let new = libc::realloc(p, size);
    if new.is_null() && size != 0 {
        libc::free(p);
    }
    new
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

/// macOS passes the context first, both here and to the comparison.
pub unsafe extern "C" fn qsort_r(base: *mut u8, count: usize, width: usize, context: *mut c_void, compare: extern "C" fn(*mut c_void, *const c_void, *const c_void) -> c_int) {
    if width == 0 || count < 2 {
        return;
    }
    let bytes = std::slice::from_raw_parts_mut(base, count * width);
    let copy = bytes.to_vec();
    let mut order: Vec<&[u8]> = copy.chunks_exact(width).collect();
    // Merge sort by hand: a program may supply an inconsistent comparison.
    let mut run = 1;
    while run < count {
        let mut next = Vec::with_capacity(count);
        for pair in order.chunks(run * 2) {
            let (a, b) = pair.split_at(run.min(pair.len()));
            let (mut i, mut j) = (0, 0);
            while i < a.len() && j < b.len() {
                if compare(context, a[i].as_ptr().cast(), b[j].as_ptr().cast()) <= 0 {
                    next.push(a[i]);
                    i += 1;
                } else {
                    next.push(b[j]);
                    j += 1;
                }
            }
            next.extend(&a[i..]);
            next.extend(&b[j..]);
        }
        order = next;
        run *= 2;
    }
    for (to, from) in bytes.chunks_exact_mut(width).zip(order) {
        to.copy_from_slice(from);
    }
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
