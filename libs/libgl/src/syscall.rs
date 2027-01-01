//! Syscall wrappers for libgl — delegates to libsyscall.

pub use libsyscall::{
    dll_load, gpu_3d_has_hw, gpu_3d_hw_version, gpu_3d_submit, gpu_3d_surface_dma,
    gpu_3d_surface_dma_read, gpu_3d_sync, gpu_query_type, mmap, munmap, sbrk,
    syscall0, syscall1, syscall2, syscall3, syscall5,
};

#[cfg(feature = "axe")]
pub use crate::bionic::{exit, serial_print, uptime_ms, write_bytes};
#[cfg(not(feature = "axe"))]
pub use libsyscall::{exit, serial_print, uptime_ms, write_bytes};

use core::sync::atomic::AtomicU32;

const SYS_GETPID: u32 = 6;
const SYS_WAITPID: u32 = 12;
const SYS_KILL: u32 = 13;
const SYS_SYSINFO: u32 = 32;
const SYS_YIELD: u32 = 7;
const SYS_SLEEP: u32 = 8;
const SYS_SLEEP_US: u32 = 36;
const SYS_THREAD_CREATE: u32 = 170;
const SYS_WORD: u32 = 526;

/// Get the number of online CPUs.
pub fn cpu_count() -> u32 {
    // sysinfo(cmd=2) returns cpu count directly
    let ret = libsyscall::syscall3(SYS_SYSINFO, 2, 0, 0);
    if (ret as i64) < 0 || ret == u64::MAX || ret == u32::MAX as u64 {
        // Only programs with the capability `system` get an answer.
        threads_of_package()
    } else {
        ret as u32
    }
}

/// How many threads this processor runs at once, as it says itself. 0 if it
/// does not know. Needs no rights.
fn threads_of_package() -> u32 {
    #[cfg(target_arch = "x86_64")]
    {
        use core::arch::x86_64::{__cpuid, __cpuid_count};
        let mut count = 0;
        if unsafe { __cpuid(0) }.eax >= 0xB {
            for level in 0..4 {
                let leaf = unsafe { __cpuid_count(0xB, level) };
                if leaf.ecx >> 8 & 0xFF == 0 {
                    break;
                }
                count = count.max(leaf.ebx & 0xFFFF);
            }
        }
        if count == 0 && unsafe { __cpuid(0x8000_0000) }.eax >= 0x8000_0008 {
            // Older ones of AMD.
            count = (unsafe { __cpuid(0x8000_0008) }.ecx & 0xFF) + 1;
        }
        count
    }
    #[cfg(not(target_arch = "x86_64"))]
    0
}

/// Sleep for `us` microseconds (non-busy for >= 1ms).
pub fn sleep_us(us: u32) {
    syscall1(SYS_SLEEP_US, us as u64);
}

pub fn sleep_ms(ms: u32) {
    syscall1(SYS_SLEEP, ms as u64);
}

/// Sleeps while `word` contains `value`. May return early.
pub fn wait_word(word: &AtomicU32, value: u32) {
    const NO_LIMIT: u64 = u32::MAX as u64;
    if syscall5(SYS_WORD, word.as_ptr() as u64, 0, value as u64, NO_LIMIT, 0) as u32 == u32::MAX {
        // Not on this kernel, or not for 32-bit programs.
        sleep_ms(1);
    }
}

/// Wakes the thread that sleeps on `word`.
pub fn wake_word(word: &AtomicU32) {
    syscall5(SYS_WORD, word.as_ptr() as u64, 1, 1, 0, 0);
}

pub fn yield_cpu() {
    syscall0(SYS_YIELD);
}

pub fn getpid() -> u32 {
    syscall0(SYS_GETPID) as u32
}

pub fn kill(tid: u32, sig: u32) -> u32 {
    let ret = syscall2(SYS_KILL, tid as u64, sig as u64);
    if (ret as i64) < 0 || ret == u64::MAX || ret == u32::MAX as u64 {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Waits for the end of a thread. False if this program may not wait.
pub fn wait_thread(tid: u32) -> bool {
    syscall3(SYS_WAITPID, tid as u64, 0, 0) as u32 != u32::MAX
}

/// Create a new thread in the current process.
/// Returns TID (>0) on success, 0 on error.
pub fn thread_create(entry: fn(), stack_top: usize, name: &str) -> u32 {
    let ret = syscall5(
        SYS_THREAD_CREATE,
        entry as u64,
        stack_top as u64,
        name.as_ptr() as u64,
        name.len() as u64,
        0, // priority 0 = inherit
    );
    if (ret as i64) < 0 || ret == u64::MAX || ret == u32::MAX as u64 {
        0
    } else {
        ret as u32
    }
}

pub fn _serial_print(args: core::fmt::Arguments) {
    serial_print(args);
}

/// Print to serial output (same as anyos_std::println but for libgl .so).
#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {{
        $crate::syscall::_serial_print(format_args!($($arg)*));
        $crate::syscall::write_bytes(b"\n");
    }};
}

/// Seal a completed shader mapping read-only and executable.
pub fn protect_code(base: u64, len: u32) -> bool {
    const SYS_PROTECT_CODE: u32 = 636;
    syscall3(SYS_PROTECT_CODE, base, u64::from(len), 1) == 0
}
