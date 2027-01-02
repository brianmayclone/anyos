//! Attributes of files, call chains, numbers for names, and older functions
//! that larger programs still use.
use super::{errno, names, place, share::Pair32, signal};
use std::ffi::{c_char, c_int, c_long, c_ulong, c_void, CStr, CString};
use std::sync::atomic::{fence, AtomicU32, Ordering::SeqCst};

// ---- Attributes. Linux wants to know whose they are: those of users.
const OWNER: &[u8] = b"user.";
unsafe fn owned(name: *const c_char) -> CString {
    CString::new([OWNER, CStr::from_ptr(name).to_bytes()].concat()).unwrap_or_default()
}
/// The number of macOS for a file system without attributes. The table of
/// errors leaves it as it is.
const NOT_SUPPORTED: c_int = 45;
/// A missing attribute has a number of its own on macOS, which the table of
/// errors keeps under ENOKEY.
unsafe fn found<T: PartialEq + From<i8>>(r: T) -> T {
    if r == T::from(-1) {
        match *libc::__errno_location() {
            libc::ENODATA => _ = errno::fail(libc::ENOKEY),
            libc::EOPNOTSUPP | libc::ENOSYS => _ = errno::fail(NOT_SUPPORTED),
            _ => {}
        }
    }
    r
}
const NO_FOLLOW: c_int = 1;
fn write_flags(options: c_int) -> c_int {
    (options >> 1 & 1) * libc::XATTR_CREATE | (options >> 2 & 1) * libc::XATTR_REPLACE
}
pub unsafe extern "C" fn setxattr(path: *const c_char, name: *const c_char, value: *const c_void, size: usize, _position: u32, options: c_int) -> c_int {
    let (name, f) = (owned(name), write_flags(options));
    place::with(path, |path| {
        found(if options & NO_FOLLOW != 0 { libc::lsetxattr(path, name.as_ptr(), value, size, f) } else { libc::setxattr(path, name.as_ptr(), value, size, f) })
    })
}
pub unsafe extern "C" fn fsetxattr(fd: c_int, name: *const c_char, value: *const c_void, size: usize, _position: u32, options: c_int) -> c_int {
    found(libc::fsetxattr(fd, owned(name).as_ptr(), value, size, write_flags(options)))
}
pub unsafe extern "C" fn getxattr(path: *const c_char, name: *const c_char, value: *mut c_void, size: usize, _position: u32, options: c_int) -> isize {
    let name = owned(name);
    names::with(path, |path| found(if options & NO_FOLLOW != 0 { libc::lgetxattr(path, name.as_ptr(), value, size) } else { libc::getxattr(path, name.as_ptr(), value, size) }))
}
pub unsafe extern "C" fn fgetxattr(fd: c_int, name: *const c_char, value: *mut c_void, size: usize, _position: u32, _options: c_int) -> isize {
    found(libc::fgetxattr(fd, owned(name).as_ptr(), value, size))
}
pub unsafe extern "C" fn removexattr(path: *const c_char, name: *const c_char, options: c_int) -> c_int {
    let name = owned(name);
    names::with(path, |path| found(if options & NO_FOLLOW != 0 { libc::lremovexattr(path, name.as_ptr()) } else { libc::removexattr(path, name.as_ptr()) }))
}
pub unsafe extern "C" fn listxattr(path: *const c_char, out: *mut c_char, size: usize, options: c_int) -> isize {
    let real = names::find(CStr::from_ptr(path));
    let path = real.as_ptr();
    list(out, size, |b, n| if options & NO_FOLLOW != 0 { libc::llistxattr(path, b, n) } else { libc::listxattr(path, b, n) })
}
pub unsafe extern "C" fn flistxattr(fd: c_int, out: *mut c_char, size: usize, _options: c_int) -> isize {
    list(out, size, |b, n| libc::flistxattr(fd, b, n))
}
pub unsafe extern "C" fn fremovexattr(fd: c_int, name: *const c_char, _options: c_int) -> c_int {
    found(libc::fremovexattr(fd, owned(name).as_ptr()))
}
unsafe fn list(out: *mut c_char, size: usize, ask: impl Fn(*mut c_char, usize) -> isize) -> isize {
    let n = ask(std::ptr::null_mut(), 0);
    if n <= 0 {
        return n;
    }
    let mut all = vec![0u8; n as usize];
    let n = ask(all.as_mut_ptr() as *mut c_char, all.len());
    if n < 0 {
        return n;
    }
    let mut names = Vec::new();
    for name in all[..n as usize].split(|b| *b == 0).filter_map(|n| n.strip_prefix(OWNER)) {
        names.extend_from_slice(name);
        names.push(0);
    }
    if !out.is_null() {
        if names.len() > size {
            return errno::fail(libc::ERANGE) as isize;
        }
        std::ptr::copy_nonoverlapping(names.as_ptr(), out as *mut u8, names.len());
    }
    names.len() as isize
}

// ---- The chain of calls
pub unsafe extern "C" fn backtrace(out: *mut usize, most: c_int) -> c_int {
    if crate::arm64::active() {
        let calls = crate::arm64::calls(most.max(0) as usize);
        std::ptr::copy_nonoverlapping(calls.as_ptr(), out, calls.len());
        return calls.len() as c_int;
    }
    let frame: *const usize;
    std::arch::asm!("mov {}, rbp", out(reg) frame, options(nomem, nostack, preserves_flags));
    walk(frame, out, most)
}
/// The same from the start of a certain function.
unsafe fn walk(mut frame: *const usize, out: *mut usize, most: c_int) -> c_int {
    let (mut n, mut low) = (0, frame as usize);
    // A chain only leads up the stack.
    while n < most && !frame.is_null() && frame as usize & 7 == 0 && (frame as usize).wrapping_sub(low) < 8 << 20 {
        let (next, back) = (*frame, *frame.add(1));
        let interrupted = signal::interrupted(frame);
        if back == 0 && interrupted.is_none() {
            break;
        }
        *out.add(n as usize) = back;
        n += 1;
        match interrupted {
            // What a signal interrupted may have another stack.
            Some(sp) if next >= sp => low = sp,
            None if next > frame as usize => {}
            _ => break,
        }
        frame = next as *const usize;
    }
    n
}
/// One call of a chain: the address, the image and the function in it.
fn line(i: usize, address: usize) -> String {
    let place = crate::dyld::describe(address).unwrap_or_else(|| "???".into());
    format!("{i:<4}{address:#018x} {place}")
}
/// With MXE_DEBUG, the chain of calls up to here.
pub unsafe fn tell_calls(why: &str) {
    if crate::debug() {
        let mut chain = [0; 60];
        let count = backtrace(chain.as_mut_ptr(), chain.len() as c_int);
        tell(why, &chain[..count as usize]);
    }
}
/// The same for what a signal interrupted.
pub unsafe fn tell_calls_from(why: &str, frame: *const [usize; 2]) {
    let mut chain = [0; 60];
    let count = walk(frame as *const usize, chain.as_mut_ptr(), chain.len() as c_int);
    tell(why, &chain[..count as usize]);
}
fn tell(why: &str, chain: &[usize]) {
    for (i, &address) in chain.iter().enumerate() {
        eprintln!("mxe: {why}: {}", line(i, address));
    }
}
/// Tells who gives up. A program may catch the signal and end without a word.
pub unsafe extern "C" fn abort() -> ! {
    tell_calls("abort");
    let mut chain = [0; 60];
    let count = backtrace(chain.as_mut_ptr(), chain.len() as c_int);
    let lines: Vec<String> = chain[..count as usize].iter().enumerate().map(|(i, &a)| line(i, a) + "\n").collect();
    crate::report::note(&format!("mxe: the program ended itself\n{}", lines.concat()));
    libc::abort()
}
pub unsafe extern "C" fn backtrace_symbols(chain: *const usize, count: c_int) -> *mut *mut c_char {
    let lines: Vec<String> = (0..count.max(0) as usize).map(|i| line(i, *chain.add(i))).collect();
    let table = lines.len() * 8;
    let all = super::zones::malloc(table + lines.iter().map(|l| l.len() + 1).sum::<usize>() + 1) as *mut u8;
    if all.is_null() {
        return std::ptr::null_mut();
    }
    let mut at = all.add(table);
    for (i, line) in lines.iter().enumerate() {
        *(all as *mut *mut u8).add(i) = at;
        std::ptr::copy_nonoverlapping(line.as_ptr(), at, line.len());
        *at.add(line.len()) = 0;
        at = at.add(line.len() + 1);
    }
    all as *mut *mut c_char
}
/// Another program cannot take over the errors of this one.
pub extern "C" fn no_exception_ports() -> c_int {
    5 // KERN_FAILURE
}

// ---- Numbers for names
type Uuid = *mut u8;
pub unsafe extern "C" fn uuid_generate(out: Uuid) {
    libc::getrandom(out as *mut c_void, 16, 0);
    *out.add(6) = *out.add(6) & 15 | 0x40;
    *out.add(8) = *out.add(8) & 63 | 0x80;
}
unsafe fn unparse(id: *const u8, out: *mut c_char, upper: bool) {
    let mut text = String::new();
    for i in 0..16 {
        if matches!(i, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text += &format!("{:02x}", *id.add(i));
    }
    if upper {
        text.make_ascii_uppercase();
    }
    std::ptr::copy_nonoverlapping(text.as_ptr(), out as *mut u8, 36);
    *out.add(36) = 0;
}
pub unsafe extern "C" fn uuid_unparse(id: *const u8, out: *mut c_char) {
    unparse(id, out, true)
}
pub unsafe extern "C" fn uuid_unparse_lower(id: *const u8, out: *mut c_char) {
    unparse(id, out, false)
}
pub unsafe extern "C" fn uuid_parse(text: *const c_char, out: Uuid) -> c_int {
    let text = CStr::from_ptr(text).to_bytes();
    let digits: Vec<u8> = text.iter().filter_map(|c| (*c as char).to_digit(16)).map(|d| d as u8).collect();
    if text.len() != 36 || digits.len() != 32 || [8, 13, 18, 23].iter().any(|i| text[*i] != b'-') {
        return -1;
    }
    for i in 0..16 {
        *out.add(i) = digits[i * 2] << 4 | digits[i * 2 + 1];
    }
    0
}
pub unsafe extern "C" fn uuid_copy(to: Uuid, from: *const u8) {
    std::ptr::copy(from, to, 16)
}
pub unsafe extern "C" fn uuid_clear(id: Uuid) {
    std::ptr::write_bytes(id, 0, 16)
}
pub unsafe extern "C" fn uuid_compare(a: *const u8, b: *const u8) -> c_int {
    libc::memcmp(a as *const c_void, b as *const c_void, 16)
}
pub unsafe extern "C" fn uuid_is_null(id: *const u8) -> c_int {
    (0..16).all(|i| *id.add(i) == 0) as c_int
}

// ---- Older functions
pub unsafe extern "C" fn atomic_and(mask: u32, at: *const AtomicU32) -> u32 {
    (*at).fetch_and(mask, SeqCst) & mask
}
pub unsafe extern "C" fn atomic_or(mask: u32, at: *const AtomicU32) -> u32 {
    (*at).fetch_or(mask, SeqCst) | mask
}
pub extern "C" fn barrier() {
    fence(SeqCst)
}
pub unsafe extern "C" fn srandomdev() {
    let mut seed = 0u32;
    libc::getrandom(&raw mut seed as *mut c_void, 4, 0);
    srandom(seed)
}
extern "C" {
    fn srandom(seed: u32);
    fn wcstod(text: *const i32, end: *mut *mut i32) -> f64;
    fn wcstol(text: *const i32, end: *mut *mut i32, base: c_int) -> c_long;
    fn wcstoul(text: *const i32, end: *mut *mut i32, base: c_int) -> c_ulong;
}
pub unsafe extern "C" fn wcstod_l(text: *const i32, end: *mut *mut i32, _: usize) -> f64 {
    wcstod(text, end)
}
pub unsafe extern "C" fn wcstol_l(text: *const i32, end: *mut *mut i32, base: c_int, _: usize) -> c_long {
    wcstol(text, end, base)
}
pub unsafe extern "C" fn wcstoul_l(text: *const i32, end: *mut *mut i32, base: c_int, _: usize) -> c_ulong {
    wcstoul(text, end, base)
}
/// Product of two complex numbers.
pub extern "C" fn mulsc3(a: f32, b: f32, c: f32, d: f32) -> Pair32 {
    Pair32(a * c - b * d, a * d + b * c)
}
/// Numbers are little-endian, text is ASCII.
pub static NDR_RECORD: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];

/// Sound output, 48 kHz with two channels of 16 bits. 0: the rate, 1: takes frames
/// and returns how many, 2: frames still to be heard, 3: whether somebody can hear it.
/// Negative if the program must not use sound. Programs expect that a Mac has an output,
/// so without one the sound goes nowhere, at its real speed. Outside of anyOS the file
/// named by MXE_SOUND receives it.
pub unsafe extern "C" fn sound(what: c_int, frames: *const c_void, count: usize) -> c_int {
    use std::{fs::File, io::Write, sync::Mutex, time::Instant};
    const ANYOS_SOUND: c_long = 0x4159_5043;
    // The system does not know question 3: who has a rate has an output.
    let asked = if what == 3 { 0 } else { what };
    let n = libc::syscall(ANYOS_SOUND, asked as c_long, frames, count.min(4096));
    if n >= 0 && what == 3 {
        return 1;
    }
    if n >= 0 {
        if crate::profile::on() {
            match what {
                1 if n > 0 => {
                    let queued = libc::syscall(ANYOS_SOUND, 2 as c_long, frames, 0usize).max(n);
                    crate::profile::SOUND.wrote(n as u64, (queued - n) as u64);
                }
                2 => crate::profile::SOUND.asked(),
                _ => {}
            }
        }
        return n as c_int;
    }
    // A denied sound request is different from a machine without an output.
    // Keep this internal result in sync with sound.h.
    if matches!(*libc::__errno_location(), libc::EACCES | libc::EPERM) {
        return -2;
    }
    static FILE: Mutex<Option<(Option<File>, Instant, u64)>> = Mutex::new(None);
    let mut file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if file.is_none() {
        let new = std::env::var_os("MXE_SOUND").and_then(|p| File::create(p).ok());
        *file = Some((new, Instant::now(), 0));
    }
    let Some((out, start, end)) = file.as_mut() else { return -1 };
    let now = (start.elapsed().as_micros() * 48 / 1000) as u64;
    let queued = end.saturating_sub(now);
    match what {
        0 => 48000,
        1 => {
            let n = count.min(4096usize.saturating_sub(queued as usize));
            if let (Some(out), true) = (out, n > 0) {
                if out.write_all(std::slice::from_raw_parts(frames as *const u8, n * 4)).is_err() {
                    return -1;
                }
            }
            *end = now.max(*end) + n as u64;
            if crate::profile::on() && n > 0 {
                crate::profile::SOUND.wrote(n as u64, queued);
            }
            n as c_int
        }
        2 => {
            if crate::profile::on() {
                crate::profile::SOUND.asked();
            }
            queued as c_int
        }
        3 => out.is_some() as c_int,
        _ => -1,
    }
}
