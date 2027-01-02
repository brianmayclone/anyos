//! Central syscall library for anyOS DLLs and shared libraries.
//!
//! Provides raw SYSCALL/SVC wrappers for both x86_64 and AArch64,
//! syscall number constants, and common high-level wrappers.
//!
//! All DLLs/shared libraries should depend on this crate instead of
//! implementing their own inline assembly syscall wrappers.
//!
//! ## Calling Conventions
//!
//! **x86_64:** `SYSCALL` — RAX=num, RBX=arg1, R10=arg2, RDX=arg3, RSI=arg4, RDI=arg5
//! **AArch64:** `SVC #0` — X8=num, X0=arg1, X1=arg2, X2=arg3, X3=arg4, X4=arg5

#![no_std]

#[cfg(not(target_family = "wasm"))]
use core::arch::asm;

// =========================================================================
// Syscall numbers (must match kernel/src/syscall/mod.rs)
// =========================================================================

// Process management
pub const SYS_EXIT: u32 = 1;
pub const SYS_WRITE: u32 = 2;
pub const SYS_READ: u32 = 3;
pub const SYS_OPEN: u32 = 4;
pub const SYS_CLOSE: u32 = 5;
pub const SYS_GETPID: u32 = 6;
pub const SYS_YIELD: u32 = 7;
pub const SYS_SLEEP: u32 = 8;
pub const SYS_SBRK: u32 = 9;
pub const SYS_MMAP: u32 = 14;
pub const SYS_MUNMAP: u32 = 15;

// Time
pub const SYS_TIME: u32 = 30;

// Filesystem
pub const SYS_READDIR: u32 = 23;
pub const SYS_STAT: u32 = 24;
pub const SYS_READDIR_LONG: u32 = 89;
pub const SYS_GETCWD: u32 = 25;
pub const SYS_MKDIR: u32 = 90;
pub const SYS_LSEEK: u32 = 105;
pub const SYS_FSTAT: u32 = 106;
pub const SYS_FSYNC: u32 = 285;

// DLL
pub const SYS_DLL_LOAD: u32 = 80;
pub const SYS_GETENV: u32 = 183;

// Networking
pub const SYS_NET_DNS: u32 = 43;
pub const SYS_NET_CONFIG: u32 = 40;
pub const SYS_NET_PING6: u32 = 159;
pub const SYS_NET_DNS6: u32 = 160;
pub const SYS_TCP_CONNECT: u32 = 100;
pub const SYS_TCP_CONNECT_V6: u32 = 163;
pub const SYS_TCP_ACCEPT_V6: u32 = 165;
pub const SYS_TCP_SEND: u32 = 101;
pub const SYS_TCP_RECV: u32 = 102;
pub const SYS_TCP_CLOSE: u32 = 103;
pub const SYS_TCP_STATUS: u32 = 104;
pub const SYS_TCP_RECV_AVAILABLE: u32 = 130;
pub const SYS_UDP_SENDTO_V6: u32 = 162;
pub const SYS_UDP_RECVFROM_V6: u32 = 164;
pub const SYS_PIPE_CREATE: u32 = 45;
pub const SYS_PIPE_READ: u32 = 46;
pub const SYS_PIPE_WAIT_READABLE: u32 = 332;
pub const SYS_PIPE_CLOSE: u32 = 47;
pub const SYS_PIPE_WRITE: u32 = 48;
pub const SYS_PIPE_OPEN: u32 = 49;

// Display / GPU
pub const SYS_SCREEN_SIZE: u32 = 72;
pub const SYS_GPU_HAS_ACCEL: u32 = 135;
pub const SYS_GPU_HAS_HW_CURSOR: u32 = 138;
pub const SYS_GPU_3D_QUERY: u32 = 513;
pub const SYS_GPU_3D_SUBMIT: u32 = 512;
pub const SYS_GPU_3D_SYNC: u32 = 514;
pub const SYS_GPU_3D_SURFACE_DMA: u32 = 515;
pub const SYS_GPU_3D_SURFACE_DMA_READ: u32 = 516;
pub const SYS_GPU_QUERY_TYPE: u32 = 517;
pub const SYS_GPU_3D_RESOURCE_CREATE: u32 = 518;
pub const SYS_GPU_3D_RESOURCE_DESTROY: u32 = 519;
pub use libgpu_abi::*;
pub mod encoder;

// AVM (anyOS Virtual Machine), KVM-style ioctl ABI.
pub const SYS_AVM_LAN: u32 = 622;
pub const SYS_AVM_GAMEPAD: u32 = 623;
pub const SYS_AVM_USB: u32 = 624;
pub const SYS_AVM_IOCTL: u32 = 630;

// Shared memory
pub const SYS_SHM_CREATE: u32 = 140;
pub const SYS_SHM_MAP: u32 = 141;
pub const SYS_SHM_UNMAP: u32 = 142;
pub const SYS_SHM_DESTROY: u32 = 143;
pub const SYS_SHM_SIZE: u32 = 237;

// Event channels
pub const SYS_EVT_CHAN_CREATE: u32 = 63;
pub const SYS_EVT_CHAN_SUBSCRIBE: u32 = 64;
pub const SYS_EVT_CHAN_EMIT: u32 = 65;
pub const SYS_EVT_CHAN_POLL: u32 = 66;
pub const SYS_EVT_CHAN_EMIT_TO: u32 = 69;
pub const SYS_EVT_CHAN_WAIT: u32 = 70;

// System info
pub const SYS_UPTIME_MS: u32 = 35;

// Random
pub const SYS_RANDOM: u32 = 210;

// Fullscreen framebuffer access (compositor-only)
pub const SYS_GRANT_FRAMEBUFFER: u32 = 259;
pub const SYS_REVOKE_FRAMEBUFFER: u32 = 261;

// Monitor detection
pub const SYS_MONITOR_COUNT: u32 = 327;
pub const SYS_MONITOR_INFO: u32 = 328;
pub const SYS_MONITOR_EDID: u32 = 329;
pub const SYS_MONITOR_MODES: u32 = 330;

// =========================================================================
// Raw syscall wrappers — x86_64
// =========================================================================

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn syscall0(num: u32) -> u64 {
    let ret: u64;
    unsafe {
        asm!("syscall",
            inlateout("rax") num as u64 => ret,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn syscall1(num: u32, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn syscall2(num: u32, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn syscall3(num: u32, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2,
            in("rdx") a3,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn syscall4(num: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2,
            in("rdx") a3,
            in("rsi") a4,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn syscall5(num: u32, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2,
            in("rdx") a3,
            in("rsi") a4,
            in("rdi") a5,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

// =========================================================================
// Raw syscall wrappers — AArch64
// =========================================================================

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub fn syscall0(num: u32) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") 0u64 => ret,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub fn syscall1(num: u32, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub fn syscall2(num: u32, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub fn syscall3(num: u32, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x2") a3,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub fn syscall4(num: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x2") a3,
            in("x3") a4,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub fn syscall5(num: u32, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x2") a3,
            in("x3") a4,
            in("x4") a5,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

// =========================================================================
// Raw syscall wrappers — WebAssembly
// =========================================================================

// A browser has no kernel of anyOS below it. Libraries that are also used
// there, such as libfont, only have to build: every call fails.
#[cfg(target_family = "wasm")]
pub fn syscall0(_num: u32) -> u64 {
    u64::MAX
}

#[cfg(target_family = "wasm")]
pub fn syscall1(_num: u32, _a1: u64) -> u64 {
    u64::MAX
}

#[cfg(target_family = "wasm")]
pub fn syscall2(_num: u32, _a1: u64, _a2: u64) -> u64 {
    u64::MAX
}

#[cfg(target_family = "wasm")]
pub fn syscall3(_num: u32, _a1: u64, _a2: u64, _a3: u64) -> u64 {
    u64::MAX
}

#[cfg(target_family = "wasm")]
pub fn syscall4(_num: u32, _a1: u64, _a2: u64, _a3: u64, _a4: u64) -> u64 {
    u64::MAX
}

#[cfg(target_family = "wasm")]
pub fn syscall5(_num: u32, _a1: u64, _a2: u64, _a3: u64, _a4: u64, _a5: u64) -> u64 {
    u64::MAX
}

// =========================================================================
// Common high-level wrappers
// =========================================================================

/// Exit the current process.
pub fn exit(code: u32) -> ! {
    syscall1(SYS_EXIT, code as u64);
    loop {}
}

/// Extend the process heap by `increment` bytes.
/// Returns previous break address, or `u64::MAX` on failure.
///
/// SYS_SBRK now uses the u64 ABI on the SYSCALL fast path: brk addresses
/// can live anywhere in the canonical-low half.
pub fn sbrk(increment: u32) -> u64 {
    let ret = syscall1(SYS_SBRK, increment as u64);
    if ret == u64::MAX {
        u64::MAX
    } else {
        ret
    }
}

/// Map anonymous pages. Returns address or `u64::MAX` on failure.
///
/// SYS_MMAP now uses the u64 ABI on the SYSCALL fast path: the kernel
/// returns the full virtual address (in the upper canonical-low half,
/// well above 4 GiB) or u64::MAX on error.
pub fn mmap(size: u32) -> u64 {
    let ret = syscall1(SYS_MMAP, size as u64);
    if ret == u64::MAX {
        u64::MAX
    } else {
        ret
    }
}

/// Unmap pages previously mapped with `mmap`. Returns 0 on success.
pub fn munmap(addr: u64, size: u32) -> u64 {
    syscall2(SYS_MUNMAP, addr, size as u64)
}

/// True if a raw syscall return value is an error. The kernel reports errors as
/// negative errno; depending on the entry path the value arrives either
/// sign-extended (negative as i64) or zero-extended 32-bit (0xFFFFF001..=0xFFFFFFFF).
#[inline]
fn is_err_ret(ret: u64) -> bool {
    (ret as i64) < 0 || (ret >> 32 == 0 && (ret as u32) >= 0xFFFF_F000)
}

/// Write bytes to a file descriptor. Returns bytes written, or `u32::MAX` on error.
pub fn write(fd: u32, buf: &[u8]) -> u32 {
    let ret = syscall3(SYS_WRITE, fd as u64, buf.as_ptr() as u64, buf.len() as u64);
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Read from fd into buffer. Returns bytes read, or `u32::MAX` on error.
pub fn read(fd: u32, buf: &mut [u8]) -> u32 {
    let ret = syscall3(
        SYS_READ,
        fd as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// The path with a null byte after it. A shortened path would name another
/// file, so there is none for one that is too long.
fn whole_path(path: &[u8]) -> Option<[u8; 1024]> {
    let mut buf = [0u8; 1024];
    buf[..1023].get_mut(..path.len())?.copy_from_slice(path);
    Some(buf)
}

/// Open a file by path. Returns fd on success, `u32::MAX` on error.
pub fn open(path: &str, flags: u32) -> u32 {
    let Some(buf) = whole_path(path.as_bytes()) else { return u32::MAX };
    let ret = syscall3(SYS_OPEN, buf.as_ptr() as u64, flags as u64, 0);
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Open a file from a byte slice path. Returns fd on success, `u32::MAX` on error.
pub fn open_bytes(path: &[u8]) -> u32 {
    let Some(buf) = whole_path(path) else { return u32::MAX };
    let ret = syscall3(SYS_OPEN, buf.as_ptr() as u64, 0, 0);
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Close a file descriptor.
pub fn close(fd: u32) {
    if (fd as i32) < 0 || fd == u32::MAX {
        return;
    }
    syscall1(SYS_CLOSE, fd as u64);
}

/// Seek within an open file. Returns new position or `u32::MAX` on error.
pub fn lseek(fd: u32, offset: i32, whence: u32) -> u32 {
    let ret = syscall3(SYS_LSEEK, fd as u64, offset as i64 as u64, whence as u64);
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Get file size via fstat. Returns file size or 0 on error.
pub fn file_size(fd: u32) -> u32 {
    let mut stat_buf = [0u32; 4];
    let ret = syscall2(SYS_FSTAT, fd as u64, stat_buf.as_mut_ptr() as u64);
    if is_err_ret(ret) {
        0
    } else {
        stat_buf[1]
    }
}

/// Get file stats. Returns 0 on success.
pub fn fstat(fd: u32, stat_buf: &mut [u32; 4]) -> u32 {
    let ret = syscall2(SYS_FSTAT, fd as u64, stat_buf.as_mut_ptr() as u64);
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Flush deferred metadata for a specific open file to disk.
pub fn fsync(fd: u32) -> u32 {
    let ret = syscall1(SYS_FSYNC, fd as u64);
    if is_err_ret(ret) {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Sleep for `ms` milliseconds.
pub fn sleep(ms: u32) {
    syscall1(SYS_SLEEP, ms as u64);
}

/// Yield the CPU to another thread.
pub fn yield_cpu() {
    syscall0(SYS_YIELD);
}

/// Get the current thread ID.
pub fn get_tid() -> u32 {
    syscall0(SYS_GETPID) as u32
}

/// Get uptime in milliseconds.
pub fn uptime_ms() -> u32 {
    syscall0(SYS_UPTIME_MS) as u32
}

/// The current year.
pub fn year() -> u32 {
    let mut time = [0u8; 8];
    syscall1(SYS_TIME, time.as_mut_ptr() as u64);
    u32::from(u16::from_le_bytes([time[0], time[1]]))
}

/// Write to stdout (fd=1) for debug logging.
pub fn log(msg: &[u8]) {
    write(1, msg);
}

/// Copy an environment variable into `value`. Returns its length, or
/// `u32::MAX` if it does not exist.
pub fn getenv(name: &[u8], value: &mut [u8]) -> u32 {
    let mut key = [0u8; 65];
    let len = name.len().min(64);
    key[..len].copy_from_slice(&name[..len]);
    syscall3(SYS_GETENV, key.as_ptr() as u64, value.as_mut_ptr() as u64, value.len() as u64) as u32
}

/// Load/map a shared library by path. Returns base address, or 0 on failure.
pub fn dll_load(path: &[u8]) -> u64 {
    let Some(buf) = whole_path(path) else { return 0 };
    syscall2(SYS_DLL_LOAD, buf.as_ptr() as u64, path.len() as u64)
}

/// Read directory entries.
/// Returns number of entries, or `u32::MAX` on error.
pub fn readdir(path: &[u8], buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_READDIR,
        path.as_ptr() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ) as u32
}

/// Read directory entries with full names.
///
/// Entry format: [type:u8, flags:u8, name_len:u16, size:u32, name:256bytes].
pub fn readdir_long(path: &[u8], buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_READDIR_LONG,
        path.as_ptr() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ) as u32
}

/// Create a directory (str path). Returns 0 on success.
pub fn mkdir(path: &str) -> u32 {
    mkdir_bytes(path.as_bytes())
}

/// Create a directory (byte slice path, must be null-terminated or will be). Returns 0 on success.
pub fn mkdir_bytes(path: &[u8]) -> u32 {
    let Some(buf) = whole_path(path) else { return u32::MAX };
    let ret = syscall1(SYS_MKDIR, buf.as_ptr() as u64);
    if (ret as i64) < 0 {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Get current working directory. Returns length or `u32::MAX` on error.
pub fn getcwd(buf: &mut [u8]) -> u32 {
    syscall2(SYS_GETCWD, buf.as_mut_ptr() as u64, buf.len() as u64) as u32
}

/// Stat a file by path. Returns 0 on success.
pub fn stat(path: &str, stat_buf: &mut [u32; 7]) -> u32 {
    let Some(buf) = whole_path(path.as_bytes()) else { return u32::MAX };
    let ret = syscall2(SYS_STAT, buf.as_ptr() as u64, stat_buf.as_mut_ptr() as u64);
    if (ret as i64) < 0 {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Fill buffer with random bytes. Returns bytes written.
pub fn random(buf: &mut [u8]) -> u32 {
    let len = buf.len().min(256);
    let ret = syscall2(SYS_RANDOM, buf.as_mut_ptr() as u64, len as u64);
    ret as u32
}

/// Query screen size.
pub fn screen_size(out_w: *mut u32, out_h: *mut u32) {
    let mut buf = [0u32; 2];
    syscall1(SYS_SCREEN_SIZE, buf.as_mut_ptr() as u64);
    unsafe {
        *out_w = buf[0];
        *out_h = buf[1];
    }
}

// ── Open flags ───────────────────────────────────────────────────────

pub const O_WRITE: u32 = 1;
pub const O_APPEND: u32 = 2;
pub const O_CREATE: u32 = 4;
pub const O_TRUNC: u32 = 8;
pub const O_SYNC: u32 = 0x20;
pub const SEEK_SET: u32 = 0;

// ── Shared Memory ────────────────────────────────────────────────────

pub fn shm_create(size: u32) -> u32 {
    syscall1(SYS_SHM_CREATE, size as u64) as u32
}

pub fn shm_map(shm_id: u32) -> u64 {
    syscall1(SYS_SHM_MAP, shm_id as u64)
}

pub fn shm_unmap(shm_id: u32) -> u32 {
    syscall1(SYS_SHM_UNMAP, shm_id as u64) as u32
}

pub fn shm_size(shm_id: u32) -> u32 {
    match syscall1(SYS_SHM_SIZE, shm_id as u64) as u32 {
        u32::MAX => 0,
        size => size,
    }
}

pub fn shm_destroy(shm_id: u32) -> u32 {
    syscall1(SYS_SHM_DESTROY, shm_id as u64) as u32
}

// ── Event Channels ───────────────────────────────────────────────────

pub fn evt_chan_create(name_ptr: *const u8, name_len: u32) -> u32 {
    syscall2(SYS_EVT_CHAN_CREATE, name_ptr as u64, name_len as u64) as u32
}

pub fn evt_chan_subscribe(channel_id: u32, filter: u32) -> u32 {
    syscall2(SYS_EVT_CHAN_SUBSCRIBE, channel_id as u64, filter as u64) as u32
}

pub fn evt_chan_emit(channel_id: u32, event: *const [u32; 5]) {
    syscall2(SYS_EVT_CHAN_EMIT, channel_id as u64, event as u64);
}

pub fn evt_chan_poll(channel_id: u32, sub_id: u32, buf: *mut [u32; 5]) -> bool {
    syscall3(
        SYS_EVT_CHAN_POLL,
        channel_id as u64,
        sub_id as u64,
        buf as u64,
    ) != 0
}

pub fn evt_chan_emit_to(channel_id: u32, sub_id: u32, event: *const [u32; 5]) {
    syscall3(
        SYS_EVT_CHAN_EMIT_TO,
        channel_id as u64,
        sub_id as u64,
        event as u64,
    );
}

pub fn evt_chan_wait(channel_id: u32, sub_id: u32, timeout_ms: u32) -> u32 {
    syscall3(
        SYS_EVT_CHAN_WAIT,
        channel_id as u64,
        sub_id as u64,
        timeout_ms as u64,
    ) as u32
}

// ── Fullscreen Framebuffer Access (Compositor-only) ─────────────────

/// Grant direct framebuffer access to a target app.
/// out_info_ptr receives [fb_va: u32, width: u32, height: u32, pitch: u32].
/// Returns 0 on success, u32::MAX on failure.
pub fn grant_framebuffer(target_tid: u32, out_info_ptr: *mut u32) -> u32 {
    syscall2(
        SYS_GRANT_FRAMEBUFFER,
        target_tid as u64,
        out_info_ptr as u64,
    ) as u32
}

/// Revoke direct framebuffer access from a target app.
/// Returns 0 on success, u32::MAX on failure.
pub fn revoke_framebuffer(target_tid: u32) -> u32 {
    syscall1(SYS_REVOKE_FRAMEBUFFER, target_tid as u64) as u32
}

// ── Networking ───────────────────────────────────────────────────────

/// Resolve a hostname to an IPv4 address. Returns 0 on success.
pub fn dns_resolve(hostname: &str, result: &mut [u8; 4]) -> u32 {
    let mut host_buf = [0u8; 257];
    let len = hostname.len().min(256);
    host_buf[..len].copy_from_slice(&hostname.as_bytes()[..len]);
    host_buf[len] = 0;
    let ret = syscall2(
        SYS_NET_DNS,
        host_buf.as_ptr() as u64,
        result.as_mut_ptr() as u64,
    );
    ret as u32
}

/// Resolve a hostname to an IPv6 address. Returns 0 on success.
pub fn dns_resolve_v6(hostname: &str, result: &mut [u8; 16]) -> u32 {
    let mut host_buf = [0u8; 257];
    let len = hostname.len().min(256);
    host_buf[..len].copy_from_slice(&hostname.as_bytes()[..len]);
    host_buf[len] = 0;
    syscall2(
        SYS_NET_DNS6,
        host_buf.as_ptr() as u64,
        result.as_mut_ptr() as u64,
    ) as u32
}

/// Connect to a TCP server. Returns socket id, or `u32::MAX` on error.
pub fn tcp_connect(ip: &[u8; 4], port: u16, timeout_ms: u32) -> u32 {
    #[repr(C, packed)]
    struct TcpConnectParams {
        ip: [u8; 4],
        port: u16,
        _pad: u16,
        timeout: u32,
    }
    let params = TcpConnectParams {
        ip: *ip,
        port,
        _pad: 0,
        timeout: timeout_ms,
    };
    let ret = syscall1(SYS_TCP_CONNECT, &params as *const _ as u64);
    if (ret as i64) < 0 || ret == u64::MAX {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Connect to an IPv6 TCP server. Returns socket id, or `u32::MAX` on error.
pub fn tcp_connect_v6(ip: &[u8; 16], port: u16, timeout_ms: u32) -> u32 {
    #[repr(C, packed)]
    struct TcpConnectV6Params {
        ip: [u8; 16],
        port: u16,
        _pad: u16,
        timeout: u32,
    }
    let params = TcpConnectV6Params {
        ip: *ip,
        port,
        _pad: 0,
        timeout: timeout_ms,
    };
    let ret = syscall1(SYS_TCP_CONNECT_V6, &params as *const _ as u64);
    if (ret as i64) < 0 || ret == u64::MAX {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Send data over a TCP socket. Returns bytes sent, or `u32::MAX` on error.
pub fn tcp_send(sock: u32, data: &[u8]) -> u32 {
    let ret = syscall3(
        SYS_TCP_SEND,
        sock as u64,
        data.as_ptr() as u64,
        data.len() as u64,
    );
    if (ret as i64) < 0 {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Receive data from a TCP socket. Returns bytes received, or `u32::MAX` on error.
pub fn tcp_recv(sock: u32, buf: &mut [u8]) -> u32 {
    let ret = syscall3(
        SYS_TCP_RECV,
        sock as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if (ret as i64) < 0 {
        u32::MAX
    } else {
        ret as u32
    }
}

/// Close a TCP socket.
pub fn tcp_close(sock: u32) {
    syscall1(SYS_TCP_CLOSE, sock as u64);
}

/// Check bytes available to read on a TCP socket.
pub fn tcp_recv_available(sock: u32) -> u32 {
    syscall1(SYS_TCP_RECV_AVAILABLE, sock as u64) as u32
}

/// Get TCP connection state.
pub fn tcp_status(sock: u32) -> u32 {
    syscall1(SYS_TCP_STATUS, sock as u64) as u32
}

// ── GPU 3D ───────────────────────────────────────────────────────────

/// Query whether 3D hardware acceleration is available.
pub fn gpu_3d_has_hw() -> bool {
    syscall1(SYS_GPU_3D_QUERY, 0) != 0
}

/// Whether graphics contexts and their resources are process-local.
pub fn gpu_3d_isolated() -> bool {
    syscall1(SYS_GPU_3D_QUERY, 2) == 1
}

/// Query the 3D hardware version.
pub fn gpu_3d_hw_version() -> u32 {
    syscall1(SYS_GPU_3D_QUERY, 1) as u32
}

/// Read the fixed-size VIRGL capset 1 from an active virtio GPU.
pub fn gpu_3d_virgl_caps() -> Option<[u32; 77]> {
    let mut caps = [0u32; 77];
    let size = core::mem::size_of_val(&caps) as u64;
    (syscall3(SYS_GPU_3D_QUERY, 3, caps.as_mut_ptr() as u64, size) == size).then_some(caps)
}

/// Return the number of initialized VIRGL2 words. Older kernels return zero.
pub fn gpu_3d_virgl_caps2(caps: &mut [u32; 512]) -> usize {
    let size = core::mem::size_of_val(caps) as u64;
    let n = syscall3(SYS_GPU_3D_QUERY, 4, caps.as_mut_ptr() as u64, size);
    if n > size || n % 4 != 0 { 0 } else { (n / 4) as usize }
}

/// Venus protocol words reported by virtio-gpu. This metadata alone does
/// not imply that a usable Vulkan device or ICD is present.
pub fn gpu_3d_venus_caps(caps: &mut [u32; 64]) -> usize {
    let size = core::mem::size_of_val(caps) as u64;
    let n = syscall3(SYS_GPU_3D_QUERY, 6, caps.as_mut_ptr() as u64, size);
    if n > size || n % 4 != 0 { 0 } else { (n / 4) as usize }
}

/// Vulkan API version, vendor, device and VkPhysicalDeviceType per adapter.
/// Software devices retain VK_PHYSICAL_DEVICE_TYPE_CPU. Returns record count.
pub fn gpu_venus_devices(devices: &mut [[u32; 4]; 16]) -> usize {
    let size = core::mem::size_of_val(devices) as u64;
    let n = syscall3(SYS_GPU_3D_QUERY, 7, devices.as_mut_ptr() as u64, size);
    if n > size || n % 16 != 0 { 0 } else { (n / 16) as usize }
}

/// One fixed timestamp command buffer test per adapter per boot.
pub fn gpu_venus_test_queue(index: u32) -> bool {
    syscall2(SYS_GPU_VENUS, 2, index as u64) == 1
}

/// The shared Vulkan calls, see `libgpu_abi::vulkan` and docs/graphics-api.md.
/// Zero means unavailable or rejected.
pub fn gpu_vulkan(operation: u64, instance: u32, a: u64, b: u64, c: u64) -> u64 {
    syscall5(vulkan::SYS_GPU_VULKAN, a, b, c, instance as u64, operation)
}

/// Open one process-local Venus context. Released on address space teardown.
pub fn gpu_venus_open() -> bool {
    syscall1(SYS_GPU_VENUS, 0) == 1
}

/// Vulkan instance version queried through Venus. Zero means unavailable.
pub fn gpu_venus_instance_version() -> u32 {
    syscall1(SYS_GPU_VENUS, 1) as u32
}

/// Maximum VirGL payload in words, or zero on older kernels.
pub fn gpu_3d_virgl_submit_words() -> u32 {
    syscall1(SYS_GPU_3D_QUERY, 5) as u32
}

/// Submit raw 3D command words to the GPU. Returns 0 on success.
pub fn gpu_3d_submit(words: &[u32]) -> u32 {
    if words.is_empty() {
        return 0;
    }
    syscall2(SYS_GPU_3D_SUBMIT, words.as_ptr() as u64, words.len() as u64) as u32
}

/// Wait for all pending 3D commands to complete.
pub fn gpu_3d_sync() {
    syscall1(SYS_GPU_3D_SYNC, 0);
}

/// Upload data to a GPU surface via kernel-mediated DMA. Returns 0 on success.
pub fn gpu_3d_surface_dma(sid: u32, data: &[u8], width: u32, height: u32) -> u32 {
    if data.is_empty() {
        return 0;
    }
    syscall5(
        SYS_GPU_3D_SURFACE_DMA,
        sid as u64,
        data.as_ptr() as u64,
        data.len() as u64,
        width as u64,
        height as u64,
    ) as u32
}

/// Read back data from a GPU surface via kernel-mediated DMA. Returns 0 on success.
pub fn gpu_3d_surface_dma_read(sid: u32, buf: &mut [u8], width: u32, height: u32) -> u32 {
    if buf.is_empty() {
        return 0;
    }
    syscall5(
        SYS_GPU_3D_SURFACE_DMA_READ,
        sid as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
        width as u64,
        height as u64,
    ) as u32
}

/// Write a rectangle of one texture level. The kernel passes it on in pieces,
/// so the desktop keeps moving. False if the driver only knows whole surfaces.
pub fn gpu_3d_surface_write(write: &SurfaceWrite, data: &[u8]) -> bool {
    let words = write.words();
    syscall4(
        SYS_GPU_3D_SURFACE_WRITE,
        words.as_ptr() as u64,
        32,
        data.as_ptr() as u64,
        data.len() as u64,
    ) as u32 == 0
}

/// Create a virgl 3D resource via the control plane.
/// Returns the allocated resource ID, or u32::MAX on failure.
pub fn gpu_3d_resource_create(target: u32, format: u32, bind: u32, width: u32, height: u32) -> u32 {
    syscall5(
        SYS_GPU_3D_RESOURCE_CREATE,
        target as u64,
        format as u64,
        bind as u64,
        width as u64,
        height as u64,
    ) as u32
}

/// Create a VirGL resource including layers, mip levels and samples.
pub fn gpu_3d_resource_create_ext(desc: &[u32; 9]) -> u32 {
    syscall2(SYS_GPU_3D_RESOURCE_CREATE_EXT, desc.as_ptr() as u64, 36) as u32
}

/// Destroy a virgl 3D resource. Returns 0 on success, u32::MAX on failure.
pub fn gpu_3d_resource_destroy(resource_id: u32) -> u32 {
    syscall1(SYS_GPU_3D_RESOURCE_DESTROY, resource_id as u64) as u32
}

/// Query the GPU driver type name (e.g. "svga3d", "virgl", "none").
/// Writes the name into `buf` and returns the length.
pub fn gpu_query_type(buf: &mut [u8]) -> u32 {
    if buf.is_empty() {
        return 0;
    }
    syscall2(
        SYS_GPU_QUERY_TYPE,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ) as u32
}

// ── Monitor detection ─────────────────────────────────────────────────

/// Returns the number of detected monitors.
pub fn monitor_count() -> u32 {
    syscall0(SYS_MONITOR_COUNT) as u32
}

/// Get monitor info for monitor `id`. Writes packed MonitorInfoFlat to `buf`.
/// `buf` must be at least 128 bytes. Returns `true` on success.
pub fn monitor_info(id: u32, buf: &mut [u8]) -> bool {
    syscall2(SYS_MONITOR_INFO, id as u64, buf.as_mut_ptr() as u64) == 0
}

/// Get raw EDID bytes for monitor `id`. Returns number of bytes written.
pub fn monitor_edid(id: u32, buf: &mut [u8]) -> usize {
    syscall3(
        SYS_MONITOR_EDID,
        id as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ) as usize
}

/// Get supported modes for monitor `id`. Each mode is 16 bytes (4×u32).
/// Returns number of modes written.
pub fn monitor_modes(id: u32, buf: &mut [u8]) -> usize {
    syscall3(
        SYS_MONITOR_MODES,
        id as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ) as usize
}

// ── Serial print (for DLLs without anyos_std) ────────────────────────

/// Write bytes to stdout (fd=1).
pub fn write_bytes(buf: &[u8]) {
    syscall3(SYS_WRITE, 1, buf.as_ptr() as u64, buf.len() as u64);
}

/// Print formatted output to serial.
pub fn serial_print(args: core::fmt::Arguments) {
    use core::fmt::Write;
    struct SerialWriter;
    impl Write for SerialWriter {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            write_bytes(s.as_bytes());
            Ok(())
        }
    }
    let _ = SerialWriter.write_fmt(args);
}

/// Print to serial output (for DLLs without anyos_std).
#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {{
        $crate::serial_print(format_args!($($arg)*));
        $crate::write_bytes(b"\n");
    }};
}

/// Capabilities of the active compute driver, independent of display acceleration.
pub fn gpu_compute_caps() -> u32 {
    let caps = syscall1(SYS_GPU_COMPUTE, GPU_COMPUTE_QUERY as u64) as u32;
    if caps == u32::MAX { 0 } else { caps }
}

/// Run a checked, element-wise integer program on the active compute device.
pub fn gpu_compute_grid(code: &[u32], groups: u32, data: &mut [u32]) -> bool {
    let size = core::mem::size_of_val(data);
    if size > u32::MAX as usize || Grid::parse(code, groups, size).is_none() {
        return false;
    }
    syscall5(SYS_GPU_COMPUTE, GPU_COMPUTE_GRID as u64, code.as_ptr() as u64,
        code.len() as u64, data.as_mut_ptr() as u64, (groups as u64) << 32 | size as u64) == 0
}

/// Render the device's compiled Glassy program, using the current scene
/// and its blurred counterpart. Only a completed readback replaces frost.
pub fn gpu_compute_glass(adapter: &ComputeInfo, params: &[f32; 12], scene: &[u32], frost: &mut [u32]) -> bool {
    if adapter.caps & GPU_COMPUTE_GLASS == 0 || adapter.flags & INFO_PCI == 0
        || adapter.flags & INFO_VIRTUAL != 0 || scene.len() != frost.len() {
        return false;
    }
    let mut words = [0u32; glass::WORDS];
    words[..4].copy_from_slice(&[glass::VERSION, adapter.pci_id, adapter.location, 0]);
    words[4..].copy_from_slice(&params.map(f32::to_bits));
    if glass::Job::parse(&words, scene.len()).is_none() { return false; }
    syscall5(SYS_GPU_COMPUTE, GPU_COMPUTE_GLASS as u64, words.as_ptr() as u64,
        scene.as_ptr() as u64, frost.as_mut_ptr() as u64, scene.len() as u64) == 0
}

/// Submit a fragment-compute pass to the current process's isolated context.
pub fn gpu_compute_submit(words: &[u32]) -> u32 {
    if !(1..=16_384).contains(&words.len()) { return u32::MAX; }
    syscall3(SYS_GPU_COMPUTE, GPU_COMPUTE_FRAGMENT as u64,
             words.as_ptr() as u64, words.len() as u64) as u32
}

/// Dispatch an operation on a resident resource. Failure leaves dst untouched.
pub fn gpu_compute_gemv(op: u32, weights: u32, x: &[f32], dst: &mut [f32]) -> u32 {
    let Some(job) = Gemv::new(op, weights, x.len(), dst.len()) else { return u32::MAX };
    syscall5(SYS_GPU_COMPUTE, op as u64, weights as u64, x.as_ptr() as u64,
             dst.as_mut_ptr() as u64, job.shape()) as u32
}

/// Versioned compute adapter discovery. Never expose a partial descriptor.
pub fn gpu_compute_info() -> Option<ComputeInfo> {
    let mut bytes = [0u8; COMPUTE_INFO_SIZE];
    let len = syscall5(
        SYS_GPU_COMPUTE,
        GPU_COMPUTE_INFO as u64,
        bytes.as_mut_ptr() as u64,
        bytes.len() as u64,
        COMPUTE_INFO_VERSION as u64,
        0,
    );
    if len != bytes.len() as u64 { return None; }
    ComputeInfo::decode(&bytes)
}
