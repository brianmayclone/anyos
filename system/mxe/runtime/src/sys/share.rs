//! Memory and semaphores that programs share by number or name, and other
//! parts of the system that portable toolkits ask for.
use super::{errno, fs, get, place, put, signal};
use std::ffi::{c_char, c_int, c_void};

pub unsafe extern "C" fn semctl(id: c_int, index: c_int, command: c_int, argument: *mut c_void) -> c_int {
    let native = match command {
        0 => 0,
        4 => 11,
        5 => 12,
        6 => 13,
        3 => 14,
        7 => 15,
        8 => 16,
        9 => 17,
        _ => return errno::fail(libc::EINVAL), // IPC_STAT has another layout
    };
    libc::semctl(id, index, native, argument)
}
pub unsafe extern "C" fn shmctl(id: c_int, command: c_int, data: *mut u8) -> c_int {
    match command {
        0 => libc::shmctl(id, 0, std::ptr::null_mut()),
        2 => {
            let mut s: libc::shmid_ds = std::mem::zeroed();
            if libc::shmctl(id, 2, &mut s) != 0 {
                return -1;
            }
            // struct ipc_perm takes 24 bytes there.
            std::ptr::write_bytes(data, 0, 72);
            put(data, 0, s.shm_perm.uid);
            put(data, 4, s.shm_perm.gid);
            put(data, 8, s.shm_perm.cuid);
            put(data, 12, s.shm_perm.cgid);
            put(data, 16, s.shm_perm.mode as u16);
            put(data, 24, s.shm_segsz as u64);
            put(data, 32, s.shm_lpid);
            put(data, 36, s.shm_cpid);
            put(data, 40, s.shm_nattch as u16);
            0
        }
        _ => errno::fail(libc::EINVAL),
    }
}
pub unsafe extern "C" fn shm_open(name: *const c_char, flags: c_int, mode: u32) -> c_int {
    libc::shm_open(name, fs::open_flags(flags), mode)
}
pub unsafe extern "C" fn ftok(path: *const c_char, id: c_int) -> c_int {
    place::with(path, |path| libc::ftok(path, id))
}

pub unsafe extern "C" fn waitid(kind: u32, id: u32, out: *mut u8, options: c_int) -> c_int {
    let native = super::bits(options as u32, &[
        (1, libc::WNOHANG as u32),
        (4, libc::WEXITED as u32),
        (8, libc::WSTOPPED as u32),
        (0x10, libc::WCONTINUED as u32),
        (0x20, libc::WNOWAIT as u32),
    ]);
    let mut info: libc::siginfo_t = std::mem::zeroed();
    let r = libc::waitid(kind, id, &mut info, native as c_int);
    if r == 0 && !out.is_null() {
        let from = &raw const info as *const u8;
        let code: c_int = get(from, 8);
        let status: c_int = get(from, 24);
        std::ptr::write_bytes(out, 0, 104);
        put(out, 0, signal::to_mac(info.si_signo));
        put(out, 8, code);
        put(out, 12, get::<c_int>(from, 16));
        put(out, 16, get::<u32>(from, 20));
        put(out, 20, if code == libc::CLD_EXITED { status } else { signal::to_mac(status) });
    }
    r
}

pub unsafe extern "C" fn proc_name(pid: c_int, out: *mut u8, size: u32) -> c_int {
    let Ok(name) = std::fs::read(format!("/proc/{pid}/comm")) else {
        errno::fail(libc::ESRCH);
        return 0;
    };
    let name = name.trim_ascii_end();
    let n = name.len().min((size as usize).saturating_sub(1));
    if size > 0 {
        std::ptr::copy_nonoverlapping(name.as_ptr(), out, n);
        *out.add(n) = 0;
    }
    n as c_int
}

// Every thread has the usual priority of a program.
pub unsafe extern "C" fn thread_scheduling(_: usize, policy: *mut c_int, parameter: *mut c_int) -> c_int {
    *policy = 1;
    *parameter = 31;
    0
}
pub unsafe extern "C" fn attribute_policy(_: *const c_void, policy: *mut c_int) -> c_int {
    *policy = 1;
    0
}
pub unsafe extern "C" fn attribute_priority(_: *const c_void, parameter: *mut c_int) -> c_int {
    *parameter = 31;
    0
}
/// Threads cannot be ended from outside: too much would stay locked.
pub unsafe extern "C" fn cancel(_: usize) -> c_int {
    45 // ENOTSUP
}
pub unsafe extern "C" fn cancel_state(_: c_int, old: *mut c_int) -> c_int {
    if !old.is_null() {
        *old = 1;
    }
    0
}
pub unsafe extern "C" fn nothing() {}

/// Contexts that a program switches by itself are not offered.
pub unsafe extern "C" fn no_context() -> c_int {
    errno::fail(libc::ENOSYS)
}
pub extern "C" fn no_task() -> c_int {
    5 // KERN_FAILURE
}
/// The same memory at a second place. Programs use it for pages with code, which
/// do not change, so a copy serves. Closures of libffi are made this way.
pub unsafe extern "C" fn vm_remap(_task: u32, at: *mut usize, size: usize, _mask: usize, flags: c_int, _from: u32, source: usize, _copy: c_int, now: *mut c_int, most: *mut c_int, _inherit: c_int) -> c_int {
    const ANYWHERE: c_int = 1;
    const OVERWRITE: c_int = 0x4000;
    let (hint, fixed) = match flags {
        f if f & ANYWHERE != 0 => (0, 0),
        f if f & OVERWRITE != 0 => (*at, libc::MAP_FIXED),
        _ => (*at, libc::MAP_FIXED_NOREPLACE),
    };
    let _leaving = (fixed == libc::MAP_FIXED).then(|| super::port::memory_leaves(hint, size));
    let p = super::pages::map(hint as *mut _, size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed, -1, 0);
    if p == libc::MAP_FAILED {
        return 3; // KERN_NO_SPACE
    }
    std::ptr::copy_nonoverlapping(source as *const u8, p.cast(), size);
    const READ_EXECUTE: c_int = 5;
    crate::sys::areas::mprotect(p, size, super::misc::protection(READ_EXECUTE));
    super::misc::code_is_new(p as usize, size);
    *at = p as usize;
    *now = READ_EXECUTE;
    *most = READ_EXECUTE;
    0
}
pub unsafe extern "C" fn no_resolver() -> c_int {
    -1
}
pub static RESOLVER: [u64; 80] = [0; 80];

#[repr(C)]
pub struct Pair32(pub f32, pub f32);
pub extern "C" fn sincosf_stret(x: f32) -> Pair32 {
    let (s, c) = x.sin_cos();
    Pair32(s, c)
}
