//! The few calls a shared library needs to run on Linux. Everything else,
//! above all the graphics calls, answers "not available" so that the
//! libraries take their CPU paths.

use super::*;
use core::ffi::{c_int, c_long, c_void};
use core::sync::atomic::{AtomicU64, Ordering};

const SYS_YIELD: u32 = 7;
const SYS_SLEEP: u32 = 8;
const SYS_SYSINFO: u32 = 32;
const SYS_SLEEP_US: u32 = 36;
const SYS_THREAD_CREATE: u32 = 170;

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: c_long,
}

unsafe extern "C" {
    #[link_name = "mmap"]
    fn c_mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64)
        -> *mut c_void;
    #[link_name = "munmap"]
    fn c_munmap(addr: *mut c_void, len: usize) -> c_int;
    #[link_name = "write"]
    fn c_write(fd: c_int, data: *const c_void, len: usize) -> isize;
    fn _exit(code: c_int) -> !;
    fn clock_gettime(clock: c_int, out: *mut Timespec) -> c_int;
    fn nanosleep(time: *const Timespec, rest: *mut Timespec) -> c_int;
    fn sched_yield() -> c_int;
    fn sysconf(name: c_int) -> c_long;
    fn getenv(name: *const u8) -> *const u8;
    fn pthread_create(
        id: *mut u64,
        attr: *const c_void,
        entry: extern "C" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
    ) -> c_int;
}

/// The allocator of the libraries tells break memory from mappings by
/// address, so the break has to live below 4 GiB as it does on anyOS.
const BREAK_SIZE: u64 = 512 << 20;
static BREAK: AtomicU64 = AtomicU64::new(0);

fn map(len: usize, low: bool) -> u64 {
    // PROT_READ | WRITE | EXEC, MAP_PRIVATE | ANONYMOUS (| 32BIT | NORESERVE)
    let flags = if low { 0x4062 } else { 0x22 };
    // Linux places mappings above the region the allocator accepts. Ask for
    // addresses inside it, one after the other, and leave a gap in between.
    static NEXT: AtomicU64 = AtomicU64::new(0x1000_0000_0000);
    let hint = if low { 0 } else { NEXT.fetch_add((len as u64 + 0x1ffff) & !0xffff, Ordering::Relaxed) };
    let at = unsafe { c_mmap(hint as *mut c_void, len, 7, flags, -1, 0) } as u64;
    if (at as i64) < 0 { u64::MAX } else { at }
}

fn grow(bytes: u64) -> u64 {
    if BREAK.load(Ordering::Acquire) == 0 {
        let base = map(BREAK_SIZE as usize, true);
        if base == u64::MAX {
            return u64::MAX;
        }
        // Another thread may have been first. Keep its region then.
        if BREAK.compare_exchange(0, base, Ordering::AcqRel, Ordering::Acquire).is_err() {
            unsafe { c_munmap(base as *mut c_void, BREAK_SIZE as usize) };
        }
    }
    static USED: AtomicU64 = AtomicU64::new(0);
    let old = USED.fetch_add(bytes, Ordering::AcqRel);
    if old + bytes > BREAK_SIZE {
        USED.fetch_sub(bytes, Ordering::AcqRel);
        return u64::MAX;
    }
    // The base never moves once it is set.
    BREAK.load(Ordering::Acquire) + old
}

fn sleep(us: u64) {
    let time = Timespec { sec: (us / 1_000_000) as i64, nsec: (us % 1_000_000 * 1000) as c_long };
    unsafe { nanosleep(&time, core::ptr::null_mut()) };
}

extern "C" fn start(entry: *mut c_void) -> *mut c_void {
    let entry: fn() = unsafe { core::mem::transmute(entry) };
    entry();
    core::ptr::null_mut()
}

/// `ANYOS_HOST_CPUS` imitates a smaller machine.
fn cpus() -> u64 {
    let mut text = unsafe { getenv(c"ANYOS_HOST_CPUS".as_ptr().cast()) };
    if text.is_null() {
        return unsafe { sysconf(84) }.max(1) as u64;
    }
    let mut n = 0;
    while let digit @ b'0'..=b'9' = unsafe { *text } {
        n = n * 10 + (digit - b'0') as u64;
        text = unsafe { text.add(1) };
    }
    n.clamp(1, 1024)
}

pub fn syscall5(num: u32, a1: u64, a2: u64, a3: u64, _a4: u64, _a5: u64) -> u64 {
    match num {
        SYS_EXIT => unsafe { _exit(a1 as c_int) },
        SYS_WRITE => unsafe { c_write(2, a2 as *const c_void, a3 as usize) as u64 },
        SYS_SBRK => grow(a1),
        SYS_MMAP => map(a1 as usize, false),
        SYS_MUNMAP => unsafe { c_munmap(a1 as *mut c_void, a2 as usize) as u64 },
        SYS_YIELD => unsafe { sched_yield() as u64 },
        SYS_SLEEP => {
            sleep(a1 * 1000);
            0
        }
        SYS_SLEEP_US => {
            sleep(a1);
            0
        }
        SYS_UPTIME_MS => {
            let mut now = Timespec { sec: 0, nsec: 0 };
            unsafe { clock_gettime(1, &mut now) };
            (now.sec as u64 * 1000 + now.nsec as u64 / 1_000_000) as u32 as u64
        }
        SYS_SYSINFO if a1 == 2 => cpus(),
        // The stack of the caller is not used, pthread brings its own.
        SYS_THREAD_CREATE => {
            let mut id = 0;
            let failed =
                unsafe { pthread_create(&mut id, core::ptr::null(), start, a1 as *mut c_void) };
            if failed == 0 { 1 } else { u64::MAX }
        }
        SYS_GPU_3D_QUERY => 0,
        _ => u64::MAX,
    }
}

pub fn syscall0(num: u32) -> u64 {
    syscall5(num, 0, 0, 0, 0, 0)
}
pub fn syscall1(num: u32, a1: u64) -> u64 {
    syscall5(num, a1, 0, 0, 0, 0)
}
pub fn syscall2(num: u32, a1: u64, a2: u64) -> u64 {
    syscall5(num, a1, a2, 0, 0, 0)
}
pub fn syscall3(num: u32, a1: u64, a2: u64, a3: u64) -> u64 {
    syscall5(num, a1, a2, a3, 0, 0)
}
pub fn syscall4(num: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    syscall5(num, a1, a2, a3, a4, 0)
}
