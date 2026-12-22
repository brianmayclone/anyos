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
