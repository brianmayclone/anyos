//! Process management — exit, spawn, wait, sleep, etc.

use crate::raw::*;
use core::arch::asm;

#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".global anyos_thread_entry_trampoline",
    "anyos_thread_entry_trampoline:",
    "ldr x19, [sp]",
    "ldr x20, [sp, #8]",
    "add sp, sp, #16",
    "blr x19",
    "br x20",
);

#[cfg(target_arch = "aarch64")]
unsafe extern "C" {
    fn anyos_thread_entry_trampoline();
}

pub fn exit(code: u32) -> ! {
    let mut code = code;
    if crate::fs::OUTPUT_LOST.swap(false, core::sync::atomic::Ordering::Relaxed) {
        crate::eprintln!("cannot write the output: {}", crate::error::Error::NoSpace);
        code = code.max(1);
    }
    unsafe {
        #[cfg(target_arch = "x86_64")]
        asm!(
            "push rbx",
            "mov rbx, {code}",
            "syscall",
            code = in(reg) code as u64,
            in("rax") SYS_EXIT as u64,
            options(noreturn)
        );
        #[cfg(target_arch = "aarch64")]
        asm!(
            "svc #0",
            in("x0") code as u64,
            in("x8") SYS_EXIT as u64,
            options(noreturn, nostack)
        );
    }
}

pub fn getpid() -> u32 {
    syscall0(SYS_GETPID)
}

/// Stub placed as return address for spawned threads.
/// When a thread's entry function returns, execution lands here,
/// which cleanly kills the thread via SIGKILL to itself.
fn thread_exit_stub() {
    kill(getpid());
    // An app without the capability `process` may not kill, but it may end.
    exit(0);
}

/// Return the address of the thread exit stub, for use as a return address
/// when spawning threads with `thread_create_with_priority` + manual stacks.
pub fn thread_exit_stub_addr() -> usize {
    thread_exit_stub as usize
}

pub fn yield_cpu() {
    syscall0(SYS_YIELD);
}

pub fn sleep(ms: u32) {
    syscall1(SYS_SLEEP, ms as u64);
}

/// Sleep for `us` microseconds.
///
/// For durations >= 1 ms, the thread is blocked by the scheduler.
/// For sub-ms durations, uses TSC-based busy-wait in the kernel.
pub fn sleep_us(us: u32) {
    syscall1(SYS_SLEEP_US, us as u64);
}

pub fn sbrk(increment: i32) -> usize {
    let ret = syscall1_u64(SYS_SBRK, increment as i64 as u64);
    if ret == u64::MAX {
        usize::MAX
    } else {
        ret as usize
    }
}

/// Map anonymous pages into the process address space.
/// Returns a pointer to the mapped region, or null on failure.
/// The memory is zeroed and page-aligned.
/// Use `munmap` to free it when no longer needed.
///
/// The kernel returns a full 64-bit virtual address (above 4 GiB on
/// 64-bit user space) and signals failure as u64::MAX.
pub fn mmap(size: usize) -> *mut u8 {
    let result = syscall1_u64(SYS_MMAP, size as u64);
    if result == u64::MAX {
        core::ptr::null_mut()
    } else {
        result as *mut u8
    }
}

/// Map anonymous pages in the native 64-bit high address range.
///
/// Use this only for buffers that are never passed to legacy syscalls taking
/// `u32` user pointers. It exists for large VM guest RAM allocations.
#[cfg(target_pointer_width = "64")]
pub fn mmap_large(size: usize) -> *mut u8 {
    let result = syscall1_u64(SYS_MMAP64, size as u64);
    if result == u64::MAX {
        core::ptr::null_mut()
    } else {
        result as *mut u8
    }
}

/// Unmap pages previously mapped with `mmap`, freeing the physical memory.
/// `addr` must be the value returned by `mmap` (page-aligned).
/// `size` is the original size passed to `mmap`.
/// Returns true on success.
pub fn munmap(addr: *mut u8, size: usize) -> bool {
    syscall2_u64(SYS_MUNMAP, addr as u64, size as u64) == 0
}

/// Switch pages from [`mmap`] between writable and executable. They are never
/// both. Returns false if the range is not valid or the kernel is older.
#[cfg(target_arch = "x86_64")]
pub fn protect_code(addr: *mut u8, size: usize, execute: bool) -> bool {
    syscall3(SYS_PROTECT_CODE, addr as u64, size as u64, u64::from(execute)) == 0
}

/// Reserve private, demand-zero memory that can be swapped under pressure.
/// Returns null on failure. Use for application data, never for DMA, pinned
/// buffers or shared device memory. Release with [`munmap_large`].
#[cfg(target_arch = "x86_64")]
pub fn mmap_pageable(size: usize) -> *mut u8 {
    match syscall1_u64(SYS_MMAP_PAGEABLE, size as u64) {
        u64::MAX => core::ptr::null_mut(),
        addr => addr as *mut u8,
    }
}

/// Unmap pages returned by [`mmap_large`] or `mmap_pageable`.
#[cfg(target_pointer_width = "64")]
pub fn munmap_large(addr: *mut u8, size: usize) -> bool {
    syscall2_u64(SYS_MUNMAP64, addr as u64, size as u64) == 0
}

pub fn waitpid(tid: u32) -> u32 {
    // Must use syscall3 to explicitly pass child_tid_ptr=0, options=0.
    // syscall1 leaves RDX (options) unset — if bit 0 is set by leftover
    // register content, the kernel treats it as WNOHANG (non-blocking),
    // causing waitpid to return STILL_RUNNING instead of blocking.
    syscall3(SYS_WAITPID, tid as u64, 0, 0)
}

/// Non-blocking check if process exited.
/// Returns exit code if terminated, u32::MAX if not found, STILL_RUNNING if alive.
pub const STILL_RUNNING: u32 = u32::MAX - 1;
pub fn try_waitpid(tid: u32) -> u32 {
    syscall1(SYS_TRY_WAITPID, tid as u64)
}

/// Kill a thread by TID (sends SIGKILL). Returns 0 on success, u32::MAX on failure.
pub fn kill(tid: u32) -> u32 {
    syscall2(SYS_KILL, tid as u64, 9) // 9 = SIGKILL
}

/// Whether the system asked this program to end by itself. anyOS has no such
/// request yet, so this is always false; layers for other systems tell it.
pub fn stop_requested() -> bool {
    false
}

/// Send a specific signal to a thread. Returns 0 on success, u32::MAX on failure.
pub fn send_signal(tid: u32, sig: u32) -> u32 {
    syscall2(SYS_KILL, tid as u64, sig as u64)
}

/// Process is stopped by signal (SIGTSTP/SIGSTOP).
pub const STOPPED: u32 = u32::MAX - 2;

/// Signal numbers for job control.
pub const SIGTSTP: u32 = 20;
pub const SIGCONT: u32 = 18;

/// Power off the system. Requires `CAP_SYSTEM`.
///
/// This function does not return.
pub fn shutdown() -> ! {
    syscall1(SYS_SHUTDOWN, 0);
    loop {}
}

/// Reboot the system. Requires `CAP_SYSTEM`.
///
/// This function does not return.
pub fn reboot() -> ! {
    syscall1(SYS_SHUTDOWN, 1);
    loop {}
}

/// Like `shutdown` and `reboot`, for the program that has already drawn the
/// last picture: the kernel leaves it on the screen.
pub fn power_off(restart: bool) -> ! {
    syscall1(SYS_SHUTDOWN, 2 | restart as u64);
    loop {}
}

/// Fork the current process. Returns:
/// - In the parent: the child's TID (> 0)
/// - In the child: 0
/// - On error: u32::MAX
pub fn fork() -> u32 {
    syscall0(SYS_FORK)
}

/// Buffer size that holds every command line, including its closing zero.
/// A longer line is refused when a program is started, never cut.
pub const ARGS_MAX: usize = 4096;

fn c_string(text: &str) -> Option<alloc::vec::Vec<u8>> {
    if text.len() >= ARGS_MAX {
        return None;
    }
    let mut bytes = alloc::vec::Vec::with_capacity(text.len() + 1);
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
    Some(bytes)
}

/// Replace the current process with a new program.
/// `path` — filesystem path to the binary.
/// `args` — command-line arguments string (space-separated).
/// On success, never returns. On failure, returns u32::MAX.
pub fn exec(path: &str, args: &str) -> u32 {
    let (Some(path_buf), Some(args_buf)) = (c_string(path), c_string(args)) else { return u32::MAX };

    syscall2(SYS_EXEC, path_buf.as_ptr() as u64, args_buf.as_ptr() as u64)
}

/// Spawn a new process. Returns TID or u32::MAX on error.
///
/// This is the raw spawn — no permission dialog handling.
/// For `.app` bundles that need permission approval, use [`launch_app`]
/// which routes through the Sessionhost.
pub fn spawn(path: &str, args: &str) -> u32 {
    spawn_piped(path, args, 0)
}

/// Like `spawn`, but the child uses the terminal or pipes of this program.
pub fn spawn_here(path: &str, args: &str) -> u32 {
    spawn_piped(path, args, u32::MAX)
}

/// Spawn a Linux x86_64 ELF through lxe.
pub fn lxe_spawn(path: &str, args: &str) -> u32 {
    spawn_elf(SYS_LXE_SPAWN, path, args, 0, 0)
}

/// Start an AXE system executable. The kernel supplies argv[0].
pub fn axe_spawn(path: &str, args: &str) -> u32 {
    axe_spawn_piped(path, args, 0, 0)
}

/// Supply separate byte streams for the AXE activity host.
pub fn axe_spawn_piped(path: &str, args: &str, stdin_pipe: u32, stdout_pipe: u32) -> u32 {
    if path.contains('\0') || args.contains('\0') {
        return u32::MAX;
    }
    spawn_elf(SYS_AXE_SPAWN, path, args, stdin_pipe, stdout_pipe)
}

/// Anonymous streams for a staged Android framework window. The caller
/// keeps the event writer and frame reader. Diagnostic output stays separate.
pub struct AxeWindow {
    pub tid: u32,
    pub events: u32,
    pub frames: u32,
    pub notifications: u32,
}

impl Drop for AxeWindow {
    fn drop(&mut self) {
        crate::fs::close(self.events);
        crate::fs::close(self.frames);
        crate::fs::close(self.notifications);
    }
}

pub fn axe_window(package: &str) -> Option<AxeWindow> {
    axe_window_inner(package, 0)
}

/// Connected anonymous profile streams. Only the authenticated system runtime
/// inherits the opposite ends. They never share the video, log or event pipes.
pub struct AxeProfile {
    pub restore: u32,
    pub save: u32,
}
impl Drop for AxeProfile {
    fn drop(&mut self) {
        crate::fs::close(self.restore);
        crate::fs::close(self.save);
    }
}

pub fn axe_window_with_profile(package: &str) -> Option<(AxeWindow, AxeProfile)> {
    let mut restore = [0; 2];
    let mut save = [0; 2];
    if syscall2(SYS_PIPE2, restore.as_mut_ptr() as u64, 0x10) != 0 { return None; }
    if syscall2(SYS_PIPE2, save.as_mut_ptr() as u64, 0x10) != 0 {
        for fd in restore { crate::fs::close(fd); }
        return None;
    }
    let host = AxeProfile { restore: restore[1], save: save[0] };
    let child = AxeProfile { restore: restore[0], save: save[1] };
    if child.restore >= u16::MAX as u32 || child.save >= u16::MAX as u32 { return None; }
    let channels = ((child.restore as u64 + 1) << 32) | ((child.save as u64 + 1) << 48);
    Some((axe_window_inner(package, channels)?, host))
}

fn axe_window_inner(package: &str, channels: u64) -> Option<AxeWindow> {
    if package.is_empty() || package.len() > 120 || package.contains('\0') {
        return None;
    }
    let mut name = [0u8; 121];
    name[..package.len()].copy_from_slice(package.as_bytes());
    let mut events = [0u32; 2];
    let mut frames = [0u32; 2];
    if syscall2(SYS_PIPE2, events.as_mut_ptr() as u64, 0x10) != 0 {
        return None;
    }
    if syscall2(SYS_PIPE2, frames.as_mut_ptr() as u64, 0x10) != 0 {
        crate::fs::close(events[0]);
        crate::fs::close(events[1]);
        return None;
    }
    let mut notices = [0u32; 2];
    if syscall2(SYS_PIPE2, notices.as_mut_ptr() as u64, 0x10) != 0 {
        for fd in [events[0], events[1], frames[0], frames[1]] {
            crate::fs::close(fd);
        }
        return None;
    }
    let tid = syscall4(SYS_AXE_WINDOW, events[0] as u64, frames[1] as u64,
                       name.as_ptr() as u64, notices[1] as u64 | channels);
    crate::fs::close(notices[1]);
    crate::fs::close(events[0]);
    crate::fs::close(frames[1]);
    let streams = AxeWindow { tid, events: events[1], frames: frames[0], notifications: notices[0] };
    if tid == 0 || tid == u32::MAX { None } else { Some(streams) }
}

/// Launch an activity host with the native library from a system APK.
pub fn axe_spawn_activity(
    path: &str, package: &str, offset: u32, length: u32, stdin_pipe: u32, stdout_pipe: u32,
) -> u32 {
    if path != "/System/axe/system/bin/activity" || package.len() > 120 || package.contains('\0') {
        return u32::MAX;
    }
    let mut name = [0; 121];
    name[..package.len()].copy_from_slice(package.as_bytes());
    syscall5(
        SYS_AXE_ACTIVITY,
        name.as_ptr() as u64,
        offset as u64,
        length as u64,
        stdin_pipe as u64,
        stdout_pipe as u64,
    )
}

fn spawn_elf(call: u32, path: &str, args: &str, input: u32, output: u32) -> u32 {
    let (Some(path_buf), Some(args_buf)) = (c_string(path), c_string(args)) else { return u32::MAX };

    syscall4(
        call,
        path_buf.as_ptr() as u64,
        args_buf.as_ptr() as u64,
        input as u64,
        output as u64,
    )
}

/// Start a macOS program in the MXE host with the working directory and the
/// terminal or pipes of this program. `args` holds the program path, then its
/// arguments. `env` holds NAME=VALUE entries. Returns the TID or u32::MAX.
pub fn mxe_spawn(args: &[&str], env: &[&str]) -> u32 {
    let block = |list: &[&str]| {
        let mut bytes = alloc::vec::Vec::new();
        for text in list {
            if text.contains('\0') {
                return None;
            }
            bytes.extend_from_slice(text.as_bytes());
            bytes.push(0);
        }
        Some(bytes)
    };
    let (Some(args), Some(env)) = (block(args), block(env)) else { return u32::MAX };
    syscall4(
        SYS_MXE_SPAWN,
        args.as_ptr() as u64,
        args.len() as u64,
        env.as_ptr() as u64,
        env.len() as u64,
    )
}

/// Spawn a Windows x86_64 PE through wxe.
pub fn wxe_spawn(path: &str, args: &str) -> u32 {
    wxe_spawn_as(path, args, false)
}

/// The same for a service or a task of the machine. It runs as the account of
/// approved Windows installations. Only root may do this.
pub fn wxe_spawn_service(path: &str, args: &str) -> u32 {
    wxe_spawn_as(path, args, true)
}

/// Give closed files of older Windows installations to the account of approved
/// ones, so that a service can update them. Only root may do this. Returns how
/// many files changed, how many stay because they have several names, and how
/// many folders could not be read.
pub fn wxe_adopt() -> Option<[u32; 3]> {
    let mut counts = [0u32; 3];
    (syscall1(SYS_WXE_ADOPT, counts.as_mut_ptr() as u64) == 0).then_some(counts)
}

/// A request to the registry of Windows programs, see the kernel module
/// `syscall/windows/hives` for the operations and their answers.
#[repr(C)]
pub struct WxeRegistryCall<'a> {
    op: u32,
    flags: u32,
    length: u32,
    skip: u32,
    path: u64,
    data: [u64; 2],
    out: u64,
    room: u32,
    reserved: u32,
    size: [u32; 2],
    memory: core::marker::PhantomData<(&'a [u8], &'a mut [u8])>,
}
impl<'a> WxeRegistryCall<'a> {
    pub fn new(op: u32, path: &'a str, data: &'a [u8], skip: usize, out: &'a mut [u8]) -> Self {
        Self {
            op,
            flags: 0,
            length: path.len() as u32,
            skip: skip as u32,
            path: path.as_ptr() as u64,
            data: [data.as_ptr() as u64, 0],
            out: out.as_mut_ptr() as u64,
            room: out.len() as u32,
            reserved: 0,
            size: [data.len() as u32, 0],
            memory: core::marker::PhantomData,
        }
    }
}
/// Answers with a number, or with an error of Windows.
pub fn wxe_registry(call: &WxeRegistryCall) -> Result<u32, u32> {
    let answer = syscall1(SYS_WXE_REGISTRY, call as *const _ as u64);
    if answer >> 31 == 0 { Ok(answer) } else { Err(answer & !(1 << 31)) }
}

/// How far the start of the system is with the libraries of Windows programs,
/// `wxe_adopt` and the automatic Windows services: 0 not begun, 1 busy, 2 finished.
pub fn wxe_prepared() -> u32 {
    syscall1(SYS_WXE_ADOPT, 0)
}

/// Whether Windows code takes this process for an administrator: root and the
/// account of approved installations.
pub fn wxe_administrator() -> bool {
    syscall1(SYS_WXE_ADOPT, 2) == 1
}

/// Say that this thread begins with it. Programs wait until it is finished or
/// this thread has ended. Only root may do this.
pub fn wxe_begin_preparing() {
    syscall1(SYS_WXE_ADOPT, 3);
}

/// Say that it is finished. Only root may do this.
pub fn wxe_finish_preparing() {
    syscall1(SYS_WXE_ADOPT, 1);
}

fn wxe_spawn_as(path: &str, args: &str, service: bool) -> u32 {
    let (Some(path_buf), Some(args_buf)) = (c_string(path), c_string(args)) else { return u32::MAX };

    syscall3(
        SYS_WXE_SPAWN,
        path_buf.as_ptr() as u64,
        args_buf.as_ptr() as u64,
        u64::from(service),
    )
}

/// Detach a child process so it survives parent exit.
///
/// After detach, the child is no longer cascade-killed when the calling
/// process terminates. Only the direct parent may detach a child.
/// Returns true on success, false if the TID is invalid or not a child.
pub fn detach(child_tid: u32) -> bool {
    child_tid != 0 && syscall1(SYS_DETACH, child_tid as u64) == 0
}

/// Keep the Linux services that programs from [`lxe_spawn`] leave behind. Call
/// it before the start and again after the end of the program: those that have
/// a session of their own go on without the caller. Returns the number of the
/// others. A new one may need a moment more. They end with the caller.
pub fn release_services() -> u32 {
    syscall1(SYS_DETACH, 0)
}

/// Launch a `.app` bundle via the Sessionhost process.
///
/// The Sessionhost handles permission checks and shows the PermissionDialog
/// if needed. Returns the spawned TID, or u32::MAX on failure/denial. While
/// the user is being asked the result is [`LAUNCH_ASKING`]: the caller must
/// not stand still for that, and it is no failure.
///
/// For non-app binaries, use [`spawn`] directly.
pub fn launch_app(path: &str, args: &str) -> u32 {
    launch_app_impl(path, args, false)
}

/// Keep stdout exclusively for structured transports such as MCP.
pub fn launch_app_quiet_args(path: &str, args: &str) -> u32 {
    launch_app_impl(path, args, true)
}

pub fn launch_app_quiet(path: &str) -> u32 {
    launch_app_impl(path, "", true)
}

/// The permission dialog is open. The program starts when the user allows it.
pub const LAUNCH_ASKING: u32 = u32::MAX - 3;

fn launch_app_impl(path: &str, args: &str, wait: bool) -> u32 {
    let Some(launch) = begin_launch(path, args) else {
        return u32::MAX;
    };
    // Wait for response (with timeout)
    for _ in 0..600 {
        // 600 * 50ms = 30s timeout
        match launch.next() {
            // This caller needs the TID itself.
            Some(LAUNCH_ASKING) if wait => {}
            Some(tid) => {
                return tid;
            }
            None => {}
        }
        sleep(50);
    }
    u32::MAX
}

/// A requested program start. The answer can take as long as the user needs
/// for the permission dialog, so event loops poll it from a timer.
pub struct PendingLaunch {
    chan: u32,
    sub: u32,
}

impl PendingLaunch {
    /// The thread ID once the program runs, `u32::MAX` if it was not started.
    pub fn poll(&self) -> Option<u32> {
        loop {
            match self.next()? {
                LAUNCH_ASKING => {}
                tid => return Some(tid),
            }
        }
    }

    fn next(&self) -> Option<u32> {
        const EVT_LAUNCH_RESULT: u32 = 0x5002;
        let mut evt = [0u32; 5];
        while crate::ipc::evt_chan_poll(self.chan, self.sub, &mut evt) {
            if evt[0] == EVT_LAUNCH_RESULT {
                return Some(evt[1]);
            }
        }
        None
    }
}

impl Drop for PendingLaunch {
    fn drop(&mut self) {
        crate::ipc::evt_chan_unsubscribe(self.chan, self.sub);
    }
}

/// Like [`launch_app`], but returns at once.
pub fn launch_app_async(path: &str, args: &str) -> Option<PendingLaunch> {
    begin_launch(path, args)
}

fn begin_launch(path: &str, args: &str) -> Option<PendingLaunch> {
    use crate::ipc;
    if path.len() >= ARGS_MAX || args.len() >= ARGS_MAX {
        return None;
    }
    const CMD_LAUNCH_APP: u32 = 0x5001;
    const EVT_LAUNCH_RESULT: u32 = 0x5002;

    // Open the sessionhost channel
    let chan = ipc::evt_chan_create("sessionhost");
    let sub = ipc::evt_chan_subscribe(chan, EVT_LAUNCH_RESULT);

    // Write "path\x1Fargs" into shared memory
    let total_len = path.len() + 1 + args.len() + 1; // +1 separator, +1 null
    let shm_size = if total_len < 512 {
        512
    } else {
        total_len as u32
    };
    let shm_id = ipc::shm_create(shm_size);
    if shm_id == 0 {
        ipc::evt_chan_unsubscribe(chan, sub);
        return None;
    }
    let addr = ipc::shm_map(shm_id);
    if addr == 0 {
        ipc::shm_destroy(shm_id);
        ipc::evt_chan_unsubscribe(chan, sub);
        return None;
    }

    let dst = addr as *mut u8;
    let mut pos = 0usize;
    for &b in path.as_bytes() {
        unsafe {
            dst.add(pos).write_volatile(b);
        }
        pos += 1;
    }
    if !args.is_empty() {
        unsafe {
            dst.add(pos).write_volatile(0x1F);
        }
        pos += 1;
        for &b in args.as_bytes() {
            unsafe {
                dst.add(pos).write_volatile(b);
            }
            pos += 1;
        }
    }
    unsafe {
        dst.add(pos).write_volatile(0);
    }

    ipc::shm_unmap(shm_id);

    // Send CMD_LAUNCH_APP: [cmd, our_sub_id, shm_id, 0, 0]
    let request = [CMD_LAUNCH_APP, sub, shm_id, 0, 0];
    ipc::evt_chan_emit(chan, &request);

    Some(PendingLaunch { chan, sub })
}

/// Spawn a new process with stdout redirected to a pipe.
/// pipe_id=0 means no pipe (stdout goes to serial only).
/// Returns TID or u32::MAX on error.
pub fn spawn_piped(path: &str, args: &str, pipe_id: u32) -> u32 {
    let (Some(path_buf), Some(args_buf)) = (c_string(path), c_string(args)) else { return u32::MAX };

    let args_ptr = if args.is_empty() {
        0u64
    } else {
        args_buf.as_ptr() as u64
    };
    syscall4(
        SYS_SPAWN,
        path_buf.as_ptr() as u64,
        pipe_id as u64,
        args_ptr,
        0,
    )
}

/// Spawn a new process with both stdout and stdin redirected to pipes.
/// stdout_pipe=0 means no stdout pipe, stdin_pipe=0 means no stdin pipe.
/// Returns TID or u32::MAX on error.
pub fn spawn_piped_full(path: &str, args: &str, stdout_pipe: u32, stdin_pipe: u32) -> u32 {
    spawn_with_stdio(SYS_SPAWN, path, args, stdout_pipe, stdin_pipe, 0)
}

/// Like spawn_piped_full, but output `fd` (1, 2 or 3 for both) goes to `pipe`
/// unchanged.
/// Everything else stays with the terminal. args includes argv[0].
pub fn spawn_redirected(path: &str, args: &str, terminal: u32, stdin_pipe: u32, fd: u32, pipe: u32) -> u32 {
    let redirect = (fd as u64) << 32 | pipe as u64;
    spawn_with_stdio(SYS_SPAWN_REDIRECTED, path, args, terminal, stdin_pipe, redirect)
}

/// Like spawn_piped_full, or like spawn_streams with `streams`, but output or
/// errors go to files that this program has open for writing. The child writes
/// into them itself and gets no other descriptor. With u32::MAX as output pipe
/// and 0 as input, the rest is as with spawn_here.
pub fn spawn_files(
    path: &str, args: &str, stdout_pipe: u32, stdin_pipe: u32,
    output: Option<u32>, errors: Option<u32>, streams: bool,
) -> u32 {
    spawn_files_shown(path, args, stdout_pipe, stdin_pipe, output, errors, streams, 0)
}

/// Like spawn_files with `streams`, but errors without a file go to the pipe
/// `shown`, see spawn_stage. 0 is none.
pub(crate) fn spawn_files_shown(
    path: &str, args: &str, stdout_pipe: u32, stdin_pipe: u32,
    output: Option<u32>, errors: Option<u32>, streams: bool, shown: u32,
) -> u32 {
    let slot = |fd: Option<u32>| fd.map_or(Some(0), |fd| (fd < 0xFFFF).then_some(fd as u64 + 1));
    let (Some(output), Some(errors)) = (slot(output), slot(errors)) else { return u32::MAX };
    let files = output | errors << 16 | (streams as u64) << 32 | (shown as u64) << 33;
    spawn_with_stdio(SYS_SPAWN_FILES, path, args, stdout_pipe, stdin_pipe, files)
}

/// Like spawn_piped_full, but with separate byte streams and no terminal
/// line discipline. As for spawn(), args includes argv[0].
pub fn spawn_streams(path: &str, args: &str, stdout_pipe: u32, stdin_pipe: u32) -> u32 {
    spawn_with_stdio(SYS_SPAWN_STREAMS, path, args, stdout_pipe, stdin_pipe, 0)
}

/// Like spawn_streams for a program whose output is the input of another one.
/// Its errors go to `errors`, the pipe that the user sees.
pub fn spawn_stage(path: &str, args: &str, stdout_pipe: u32, stdin_pipe: u32, errors: u32) -> u32 {
    spawn_files_shown(path, args, stdout_pipe, stdin_pipe, None, None, true, errors)
}

fn spawn_with_stdio(call: u32, path: &str, args: &str, stdout_pipe: u32, stdin_pipe: u32, redirect: u64) -> u32 {
    let (Some(path_buf), Some(args_buf)) = (c_string(path), c_string(args)) else { return u32::MAX };

    let args_ptr = if args.is_empty() {
        0u64
    } else {
        args_buf.as_ptr() as u64
    };
    syscall5(
        call,
        path_buf.as_ptr() as u64,
        stdout_pipe as u64,
        args_ptr,
        stdin_pipe as u64,
        redirect,
    )
}

/// Create a new thread in the current process, sharing the same address space.
///
/// `entry` is a function pointer for the new thread's entry point.
/// `stack_top` is the initial user stack pointer.
/// On x86_64 it must be 8-byte aligned and conventionally points at a
/// synthetic return address slot (`top - 8`).
/// On AArch64 it must remain 16-byte aligned. The stdlib places a small
/// start context at `stack_top - 16` and uses a trampoline so returning from
/// the thread entry always branches into the exit stub explicitly.
/// `name` is a human-readable thread name (max 31 chars, shown in task manager/logs).
///
/// Returns the TID of the new thread, or 0 on error.
/// The new thread inherits the parent's priority.
pub fn thread_create(entry: fn(), stack_top: usize, name: &str) -> u32 {
    thread_create_with_priority(entry, stack_top, name, 0)
}

/// Create a new thread with an explicit priority (1-255, higher = more CPU time).
/// Priority 0 inherits from the parent thread.
pub fn thread_create_with_priority(entry: fn(), stack_top: usize, name: &str, priority: u8) -> u32 {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let trampoline_sp = stack_top.saturating_sub(16) & !0xF;
        let kernel_lr_slot = trampoline_sp.saturating_sub(8);
        (kernel_lr_slot as *mut usize).write(thread_exit_stub_addr());
        (trampoline_sp as *mut usize).write(entry as usize);
        (trampoline_sp as *mut usize)
            .add(1)
            .write(thread_exit_stub_addr());
        return syscall5(
            SYS_THREAD_CREATE,
            anyos_thread_entry_trampoline as usize as u64,
            trampoline_sp as u64,
            name.as_ptr() as u64,
            name.len() as u64,
            priority as u64,
        );
    }

    syscall5(
        SYS_THREAD_CREATE,
        entry as u64,
        stack_top as u64,
        name.as_ptr() as u64,
        name.len() as u64,
        priority as u64,
    )
}

/// Allowed logical CPUs of this process (bit zero is CPU 0).
pub fn cpu_affinity() -> Option<u64> {
    let mut mask = 0u64;
    (syscall2(SYS_CPU_AFFINITY, 0, &mut mask as *mut u64 as u64) == 0).then_some(mask)
}

/// Bind this process and its workers to a nonempty subset of online CPUs.
pub fn set_cpu_affinity(mask: u64) -> bool {
    syscall3(SYS_CPU_AFFINITY, 1, mask as u32 as u64, mask >> 32) == 0
}

/// Set the priority of a thread (1-255, higher = more CPU time).
/// `tid` = 0 means the calling thread itself.
/// Returns 0 on success.
pub fn set_priority(tid: u32, priority: u8) -> u32 {
    syscall2(SYS_SET_PRIORITY, tid as u64, priority as u64)
}

/// Return the calling thread's capability bitmask.
pub fn get_capabilities() -> u32 {
    syscall0(SYS_GET_CAPABILITIES)
}

/// From now on this process and those that it starts take only connections of
/// the same user on this computer when they listen. There is no way back.
pub fn listen_only_locally() -> bool {
    syscall1(SYS_LOCAL_ONLY, 1) == 1
}

/// Return the calling thread's user ID.
pub fn getuid() -> u16 {
    syscall0(SYS_GETUID) as u16
}

/// Active compositor session (generation and UID), or None at the login screen.
pub fn desktop_session() -> Option<u32> {
    let id = syscall1(SYS_DESKTOP_SESSION, 0) as u32;
    (id != u32::MAX && id >> 16 != 0).then_some(id)
}

/// The running desktop, or 0 between two of them. It changes when a standard
/// user signs out and after a crash. The windows of the old one are gone then.
pub fn desktop() -> u32 {
    syscall1(SYS_DESKTOP_SESSION, 8) as u32
}

/// Elapsed input idle time for the system scheduler. Other callers receive zero.
pub fn desktop_idle_ms() -> u32 {
    syscall1(SYS_DESKTOP_SESSION, 5) as u32
}

/// Publish or revoke the foreground identity. Only the compositor may do this.
pub fn publish_desktop_session(active: bool) {
    syscall1(SYS_DESKTOP_SESSION, if active { 1 } else { 2 });
}

/// Notify native listeners after a clipboard write succeeds. Only the
/// compositor can advance the active desktop's sequence.
pub fn publish_clipboard_change() {
    syscall1(SYS_DESKTOP_SESSION, 6);
}

/// Place of a window inside a window of another process.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EmbeddedPlacement {
    /// Host process of the containing window. Zero hides the embedded one.
    pub parent_host: u32,
    /// Containing area relative to that window's client area: x, y, width, height.
    pub area: [i32; 4],
    /// Percentage at which `area` is measured.
    pub area_scale: u32,
    /// Position inside the containing area, measured at `scale` percent.
    pub at: [i32; 2],
    pub scale: u32,
    /// Zero if the mouse reaches the window below.
    pub input: u32,
}

/// Where the window of a host process belongs, if it is inside a window of
/// another process. Only the compositor gets an answer.
pub fn embedded_placement(host: u32) -> Option<EmbeddedPlacement> {
    let mut out = EmbeddedPlacement::default();
    (syscall3(SYS_DESKTOP_SESSION, 7, host as u64, &mut out as *mut _ as u64) == 1).then_some(out)
}

/// Generation of the most recently composited frame. Wraps naturally.
pub fn desktop_frame() -> u32 {
    syscall1(SYS_DESKTOP_SESSION, 3)
}

/// Mark the submitted frame visible to screen capture clients.
pub fn publish_desktop_frame() {
    syscall1(SYS_DESKTOP_SESSION, 4);
}

/// Return the calling thread's group ID.
pub fn getgid() -> u16 {
    syscall0(SYS_GETGID) as u16
}

/// Authenticate with username and password. On success, sets the process
/// identity (uid/gid) and returns true. On failure returns false.
pub fn authenticate(username: &str, password: &str) -> bool {
    let mut ubuf = [0u8; 33];
    let ulen = username.len().min(32);
    ubuf[..ulen].copy_from_slice(&username.as_bytes()[..ulen]);
    ubuf[ulen] = 0;

    let mut pbuf = [0u8; 65];
    let plen = password.len().min(64);
    pbuf[..plen].copy_from_slice(&password.as_bytes()[..plen]);
    pbuf[plen] = 0;

    let ok = syscall2(SYS_AUTHENTICATE, ubuf.as_ptr() as u64, pbuf.as_ptr() as u64) == 0;
    for byte in &mut pbuf {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    ok
}

/// Get username for a given uid. Returns the number of bytes written, or u32::MAX.
pub fn getusername(uid: u16, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_GETUSERNAME,
        uid as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Get the absolute home directory configured for a user. Returns its byte
/// length without a terminator or u32::MAX if unavailable or too long.
pub fn gethomedir(uid: u16, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_GETHOMEDIR,
        uid as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Root-only: Set the calling process's identity to the given uid.
/// The kernel looks up the gid from the user database.
/// Returns 0 on success, u32::MAX on failure.
pub fn set_identity(uid: u16) -> u32 {
    syscall1(SYS_SET_IDENTITY, uid as u64)
}

/// Get command-line arguments (raw). Returns the args length.
/// The raw args string includes argv[0] (the program name).
pub fn getargs(buf: &mut [u8]) -> usize {
    syscall2(SYS_GETARGS, buf.as_mut_ptr() as u64, buf.len() as u64) as usize
}

/// Get command-line arguments, skipping argv[0] (the program name).
/// Returns the argument portion of the args string (after the first space).
///
/// Handles quoted argv[0] for paths with spaces (e.g. `"/Applications/My App.app" file.md`).
pub fn args(buf: &mut [u8]) -> &str {
    let len = getargs(buf);
    let all = match core::str::from_utf8(&buf[..len]) {
        Ok(all) => all,
        // A small buffer can end within a character.
        Err(e) => core::str::from_utf8(&buf[..e.valid_up_to()]).unwrap_or(""),
    };
    if all.starts_with('"') {
        // Quoted argv[0]: skip to closing quote
        match all[1..].find('"') {
            Some(close) => all[close + 2..].trim_start(),
            None => "",
        }
    } else {
        match all.find(' ') {
            Some(idx) => all[idx + 1..].trim_start(),
            None => "",
        }
    }
}

// =========================================================================
// High-level types — Thread, Child
// =========================================================================

use crate::error;

/// Default stack size for threads (64 KiB).
const DEFAULT_STACK_SIZE: usize = 64 * 1024;

/// A handle to a spawned thread. Provides RAII stack management.
pub struct Thread {
    tid: u32,
    stack_ptr: *mut u8,
    stack_size: usize,
}

impl Thread {
    /// Spawn a new thread with the default stack size (64 KiB).
    pub fn spawn(entry: fn(), name: &str) -> error::Result<Thread> {
        Self::spawn_with_stack(entry, DEFAULT_STACK_SIZE, name)
    }

    /// Spawn a new thread with a custom stack size.
    pub fn spawn_with_stack(entry: fn(), stack_size: usize, name: &str) -> error::Result<Thread> {
        let stack_ptr = mmap(stack_size);
        if stack_ptr.is_null() {
            return Err(error::Error::OutOfMemory);
        }
        let stack_end = (stack_ptr as usize) + stack_size;
        #[cfg(target_arch = "x86_64")]
        let user_sp = stack_end - 8;
        #[cfg(target_arch = "aarch64")]
        let user_sp = stack_end & !0xF;
        // Place a synthetic return address exactly at [RSP]. The kernel enters
        // the thread via iretq rather than a CALL, so returning from entry()
        // reads the word currently at RSP as the return PC.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            *(user_sp as *mut usize) = thread_exit_stub as usize;
        }
        let tid = thread_create(entry, user_sp, name);
        if tid == 0 {
            munmap(stack_ptr, stack_size);
            return Err(error::Error::Other(0));
        }
        Ok(Thread {
            tid,
            stack_ptr,
            stack_size,
        })
    }

    /// Get the thread ID.
    pub fn tid(&self) -> u32 {
        self.tid
    }

    /// Wait for the thread to finish. Returns its exit code.
    /// Consumes the handle and frees the thread's stack.
    pub fn join(self) -> u32 {
        let code = waitpid(self.tid);
        self.free(code);
        // Prevent Drop from freeing the stack again
        core::mem::forget(self);
        code
    }

    /// Let the thread run on its own. Dropping the handle would wait for it.
    /// The stack stays until the program ends.
    pub fn detach(self) {
        core::mem::forget(self);
    }

    /// An app without the capability `process` may not wait. Its thread can
    /// still run then, so the stack has to stay.
    fn free(&self, code: u32) {
        if code != u32::MAX {
            munmap(self.stack_ptr, self.stack_size);
        }
    }

    /// Non-blocking check for thread completion.
    /// Returns `Some(exit_code)` once the thread has exited and frees its stack.
    pub fn try_join(&mut self) -> Option<u32> {
        if self.tid == 0 {
            return Some(0);
        }
        let code = try_waitpid(self.tid);
        if code == STILL_RUNNING || code == u32::MAX - 2 {
            return None;
        }
        self.free(code);
        self.tid = 0;
        self.stack_ptr = core::ptr::null_mut();
        self.stack_size = 0;
        Some(code)
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        if self.tid == 0 {
            return;
        }
        // If the thread handle is dropped without join(), we still wait
        // and free the stack to avoid leaking memory.
        self.free(waitpid(self.tid));
    }
}

/// A handle to a spawned child process.
pub struct Child {
    tid: u32,
}

impl Child {
    /// Spawn a new child process.
    pub fn spawn(path: &str, args: &str) -> error::Result<Child> {
        let tid = super::process::spawn(path, args);
        if tid == u32::MAX {
            return Err(error::Error::NotFound);
        }
        Ok(Child { tid })
    }

    /// Get the child's thread ID.
    pub fn tid(&self) -> u32 {
        self.tid
    }

    /// Wait for the child to exit. Returns its exit code.
    /// Consumes the handle.
    pub fn wait(self) -> u32 {
        waitpid(self.tid)
    }

    /// Non-blocking check if the child has exited.
    /// Returns `Some(exit_code)` if terminated, `None` if still running.
    pub fn try_wait(&self) -> Option<u32> {
        let ret = try_waitpid(self.tid);
        if ret == STILL_RUNNING || ret == u32::MAX {
            None
        } else {
            Some(ret)
        }
    }

    /// Kill the child process.
    pub fn kill(&self) -> error::Result<()> {
        let ret = kill(self.tid);
        if ret == u32::MAX {
            Err(error::Error::NotFound)
        } else {
            Ok(())
        }
    }
}

/// Enter a new task group containing this thread and its future descendants.
/// The limit includes the calling thread. Parent limits remain in force.
/// A launcher should enter the group before creating workers or children.
pub fn restrict_tasks(limit: u32) -> bool {
    syscall2(SYS_TASK_LIMIT, 3, limit as u64) == 0
}

/// Task limit of the current native group, or u32::MAX if unrestricted.
pub fn task_limit() -> u32 {
    syscall2(SYS_TASK_LIMIT, 0, 0)
}

/// Live tasks in this native group and descendants, or zero if unrestricted.
pub fn task_count() -> u32 {
    syscall2(SYS_TASK_LIMIT, 1, 0)
}

/// Creation attempts refused by this group's limit.
pub fn task_denials() -> u32 {
    syscall2(SYS_TASK_LIMIT, 2, 0)
}

/// Give up the rights of an administrator for good, for this program and all
/// it starts. As root it then only reads files of root and those that
/// everybody may read. Returns false on kernels without this call.
pub fn give_up_administrator() -> bool {
    syscall2(SYS_TASK_LIMIT, 4, 0) == 0
}

/// Load an administrator-provisioned directory login profile. Root only.
pub fn directory_profile(uid: u16, buf: &mut [u8]) -> Option<&str> {
    let n = syscall3(SYS_DIRECTORY_PROFILE, uid as u64, buf.as_mut_ptr() as u64, buf.len() as u64);
    core::str::from_utf8(buf.get(..n as usize)?).ok()
}

/// Is this a provisioned directory account? Never infer this from an email address.
pub fn is_directory_user(uid: u16) -> bool {
    syscall3(SYS_DIRECTORY_PROFILE, uid as u64, 0, 0) == 1
}
