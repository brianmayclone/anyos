//! Debugging of other processes. Everything here needs `CAP_DEBUG`.
//!
//! A debugger controls a whole process, named by any of its threads. All
//! threads stop together. A thread in a system call finishes it first.

use crate::raw::*;

/// A breakpoint of the debugger. `rip` is its address.
pub const EVENT_BREAKPOINT: u32 = 1;
/// One instruction, or one system call, is done.
pub const EVENT_SINGLE_STEP: u32 = 2;
/// The process is gone. `code` is its exit status, `u64::MAX` if unknown.
pub const EVENT_EXIT: u32 = 3;
/// A new program is about to run its first instruction.
pub const EVENT_PROGRAM: u32 = 4;
/// The stop that `suspend` or `attach` asked for.
pub const EVENT_PAUSED: u32 = 5;
/// An exception. `code` is the x86 vector, `addr` what it is about.
pub const EVENT_FAULT: u32 = 6;
/// A breakpoint instruction in the program itself.
pub const EVENT_TRAP: u32 = 7;
/// Memory of `set_watch` was touched. `addr` is what was given there.
pub const EVENT_WATCH: u32 = 8;

/// Resume only the named thread.
pub const ONLY: u32 = 1;
/// Retry after a fault instead of handing it to the program.
pub const DISCARD_FAULT: u32 = 2;

/// Registers of a thread in user mode.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct DebugRegs {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rsp: u64,
    pub rip: u64,
    pub rflags: u64,
    pub cs: u64,
    pub ss: u64,
    pub fs_base: u64,
    pub gs_base: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DebugEvent {
    pub event_type: u32,
    pub tid: u32,
    pub addr: u64,
    pub code: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThreadState {
    Running,
    Stopped,
    /// In a system call. Its registers can be read, not changed.
    Waiting,
}

/// A contiguous region in the target's virtual address space.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MemoryRegion {
    /// Start address (inclusive).
    pub start: u64,
    /// End address (exclusive).
    pub end: u64,
    /// Page table flags (P, RW, US, NX etc.).
    pub flags: u64,
}

/// Extended thread information (128 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ThreadInfoEx {
    pub parent_tid: u32,
    pub state: u32,
    pub priority: u32,
    pub cpu_ticks: u32,
    pub last_cpu: u32,
    pub user_pages: u32,
    pub brk: u32,
    pub mmap_next: u32,
    pub rip: u64,
    pub rsp: u64,
    pub cr3: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub capabilities: u32,
    pub uid: u16,
    pub gid: u16,
    pub debug_attached_by: u32,
    pub name: [u8; 32],
    pub arch_mode: u32,
    pub _reserved: [u8; 8],
}

impl Default for ThreadInfoEx {
    fn default() -> Self {
        unsafe { core::mem::zeroed() }
    }
}

// ---- API ----

/// Take control of the process of `tid` and ask it to stop. The stop is
/// reported as `EVENT_PAUSED`. Returns the first thread of the process.
pub fn attach(tid: u32) -> Option<u32> {
    let leader = syscall1(SYS_DEBUG_ATTACH, tid as u64);
    (leader != u32::MAX).then_some(leader)
}

/// Take control of the next program that a child of this process starts, or
/// a child of that one. An empty `name` stands for any program. It stops
/// before its first instruction and reports `EVENT_PROGRAM`.
pub fn await_program(name: &str, linux: bool) -> bool {
    syscall4(SYS_DEBUG_AWAIT, 0, name.as_ptr() as u64, name.len() as u64, linux as u64) == 0
}

/// The program that `await_program` has caught.
pub fn awaited() -> Option<u32> {
    let tid = syscall4(SYS_DEBUG_AWAIT, 1, 0, 0, 0);
    (tid != 0 && tid != u32::MAX).then_some(tid)
}

/// Start a program and catch it before its first instruction. `linux` is the
/// name of the Linux program that `command` starts. Returns the caught program
/// and the one that was started, which may be the same.
pub fn launch(command: &str, linux: Option<&str>) -> Result<(u32, u32), &'static str> {
    use crate::process;
    let (path, args) = command.split_once(' ').unwrap_or((command, ""));
    if !await_program(linux.unwrap_or(""), linux.is_some()) {
        return Err("You may not debug programs.");
    }
    // Programs expect their own name first.
    let mut line = alloc::string::String::from(path);
    if !args.is_empty() {
        line.push(' ');
        line.push_str(args);
    }
    let child = process::spawn_here(path, &line);
    if child == u32::MAX {
        return Err("The program cannot be started.");
    }
    loop {
        if let Some(leader) = awaited() {
            return Ok((leader, child));
        }
        if process::try_waitpid(child) != process::STILL_RUNNING {
            return Err("The program ended before it could be stopped.");
        }
        process::sleep(5);
    }
}

/// Head of a sample, see `record_samples`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Sample {
    /// Since the start of the recording, in microseconds.
    pub time: u64,
    pub tid: u32,
    /// Milliseconds of processor time.
    pub ticks: u32,
    /// The system call that used it, `IN_PROGRAM` or `IN_SYSTEM`.
    pub call: u32,
    /// Number of 64-bit addresses that follow, the innermost first.
    pub depth: u32,
}

/// The program itself used the time.
pub const IN_PROGRAM: u32 = u32::MAX;
/// The system used it outside of a call, for example to bring in memory.
pub const IN_SYSTEM: u32 = u32::MAX - 1;

/// All uses of one system call, see `record_totals`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct CallTotal {
    pub call: u32,
    pub count: u32,
    /// Microseconds, with the time spent waiting.
    pub time: u64,
    pub longest: u64,
}

/// Different short calls, kept as one because there were too many.
pub const SEVERAL_CALLS: u32 = u32::MAX;

/// One system call, or several equal ones with hardly anything in between, see
/// `record_calls`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct CallSpan {
    /// Since the start of the recording, in microseconds.
    pub start: u64,
    pub end: u64,
    pub tid: u32,
    /// Or `SEVERAL_CALLS`.
    pub call: u32,
    pub count: u32,
    /// Not zero while the call has not returned.
    pub open: u32,
}

fn record(tid: u32, what: u64, buf: &mut [u8]) -> Option<usize> {
    let n = syscall4(SYS_DEBUG_RECORD, tid as u64, what, buf.as_mut_ptr() as u64, buf.len() as u64);
    (n != u32::MAX).then_some(n as usize)
}

/// Record what the debugged process spends its time on, or stop doing so.
pub fn set_recording(tid: u32, on: bool) -> bool {
    record(tid, on as u64, &mut []).is_some()
}

/// Takes whole samples out of the recording. Each is a `Sample` and its
/// addresses. The kernel keeps up to 1 MiB of them.
pub fn record_samples(tid: u32, buf: &mut [u8]) -> Option<usize> {
    record(tid, 2, buf)
}

/// First a 64-bit number, the milliseconds that were lost because nobody took
/// the samples out. Then every `CallTotal` so far.
pub fn record_totals(tid: u32, buf: &mut [u8]) -> Option<usize> {
    record(tid, 3, buf)
}

/// The mapped program files of a Linux process, or the shared libraries of
/// anyOS for other programs, one line each: first and last address and offset in
/// the file, all hexadecimal, and the name.
pub fn record_files(tid: u32, buf: &mut [u8]) -> Option<usize> {
    record(tid, 4, buf)
}

/// Takes whole `CallSpan`s out of the recording. The kernel keeps up to 1 MiB
/// of them. With `open`, those that have not returned yet. They stay.
pub fn record_calls(tid: u32, open: bool, buf: &mut [u8]) -> Option<usize> {
    record(tid, 6 + open as u64, buf)
}

/// Number and name of every system call so far, one line each. Only useful for
/// programs of anyOS itself.
pub fn record_names(tid: u32, buf: &mut [u8]) -> Option<usize> {
    record(tid, 5, buf)
}

/// Number and last name of the threads that have ended, one line each.
pub fn record_ended(tid: u32, buf: &mut [u8]) -> Option<usize> {
    record(tid, 8, buf)
}

/// Remove all breakpoints and let the process run on its own.
pub fn detach(tid: u32) -> bool {
    syscall1(SYS_DEBUG_DETACH, tid as u64) == 0
}

pub fn suspend(tid: u32) -> bool {
    syscall1(SYS_DEBUG_SUSPEND, tid as u64) == 0
}

/// Let the process run. `flags`: `ONLY`, `DISCARD_FAULT`.
pub fn resume(tid: u32, flags: u32) -> bool {
    syscall2(SYS_DEBUG_RESUME, tid as u64, flags as u64) == 0
}

/// Like `resume`, but thread `tid` stops after one instruction.
pub fn single_step(tid: u32, flags: u32) -> bool {
    syscall2(SYS_DEBUG_SINGLE_STEP, tid as u64, flags as u64) == 0
}

pub fn get_regs(tid: u32, regs: &mut DebugRegs) -> bool {
    syscall2(SYS_DEBUG_GET_REGS, tid as u64, regs as *mut DebugRegs as u64) != u32::MAX
}

/// Segments and system flags are left as they are.
pub fn set_regs(tid: u32, regs: &DebugRegs) -> bool {
    syscall2(SYS_DEBUG_SET_REGS, tid as u64, regs as *const DebugRegs as u64) == 0
}

/// x87 and SSE registers in the layout of FXSAVE.
pub fn get_fpu(tid: u32, state: &mut [u8; 512]) -> bool {
    syscall2(SYS_DEBUG_GET_FPU, tid as u64, state.as_mut_ptr() as u64) != u32::MAX
}

/// Only for a stopped thread.
pub fn set_fpu(tid: u32, state: &[u8; 512]) -> bool {
    syscall2(SYS_DEBUG_SET_FPU, tid as u64, state.as_ptr() as u64) == 0
}

/// Returns how many bytes could be read, at most 64 KiB in one call.
pub fn read_mem(tid: u32, addr: u64, buf: &mut [u8]) -> usize {
    match syscall4(SYS_DEBUG_READ_MEM, tid as u64, addr, buf.len() as u64, buf.as_mut_ptr() as u64) {
        u32::MAX => 0,
        n => n as usize,
    }
}

/// Also writes to program code. Returns how many bytes were written.
pub fn write_mem(tid: u32, addr: u64, data: &[u8]) -> usize {
    match syscall4(SYS_DEBUG_WRITE_MEM, tid as u64, addr, data.len() as u64, data.as_ptr() as u64) {
        u32::MAX => 0,
        n => n as usize,
    }
}

pub fn set_breakpoint(tid: u32, addr: u64) -> bool {
    syscall2(SYS_DEBUG_SET_BREAKPOINT, tid as u64, addr) == 0
}

pub fn clear_breakpoint(tid: u32, addr: u64) -> bool {
    syscall2(SYS_DEBUG_CLR_BREAKPOINT, tid as u64, addr) == 0
}

/// Stop when `len` bytes at `addr` are written, with `reads` also when they are
/// read. `len` is 1, 2, 4 or 8 and `addr` a multiple of it. There are four.
pub fn set_watch(tid: u32, addr: u64, len: u64, reads: bool, on: bool) -> bool {
    syscall4(SYS_DEBUG_WATCH, tid as u64, addr, len, on as u64 | (reads as u64) << 1) == 0
}

/// Wait up to `timeout` ms for something to happen. Returns the event type,
/// 0 if nothing did, `u32::MAX` if this process is not being debugged.
pub fn wait_event(tid: u32, event: &mut DebugEvent, timeout: u32) -> u32 {
    syscall3(SYS_DEBUG_WAIT_EVENT, tid as u64, event as *mut DebugEvent as u64, timeout as u64)
}

pub fn threads(tid: u32) -> alloc::vec::Vec<(u32, ThreadState)> {
    let mut buf = alloc::vec![[0u32; 2]; 256];
    let n = syscall3(SYS_DEBUG_THREADS, tid as u64, buf.as_mut_ptr() as u64, (buf.len() * 8) as u64);
    if n == u32::MAX {
        return alloc::vec::Vec::new();
    }
    let state = |s| match s {
        1 => ThreadState::Stopped,
        2 => ThreadState::Waiting,
        _ => ThreadState::Running,
    };
    buf[..(n as usize).min(256)].iter().map(|t| (t[0], state(t[1]))).collect()
}

/// Returns the number of regions written to the buffer.
pub fn get_memory_map(tid: u32, regions: &mut [MemoryRegion]) -> usize {
    let size = core::mem::size_of_val(regions) as u64;
    match syscall3(SYS_DEBUG_GET_MEM_MAP, tid as u64, regions.as_mut_ptr() as u64, size) {
        u32::MAX => 0,
        n => n as usize,
    }
}

/// Get extended information about a thread.
///
/// Returns `true` if the info was read successfully.
pub fn thread_info_ex(tid: u32, info: &mut ThreadInfoEx) -> bool {
    let buf = info as *mut ThreadInfoEx as u64;
    let size = core::mem::size_of::<ThreadInfoEx>() as u32;
    let ret = syscall3(SYS_THREAD_INFO_EX, tid as u64, buf, size as u64);
    ret != u32::MAX
}
