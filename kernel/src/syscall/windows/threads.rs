//! Win32 and Win64 worker threads run in the calling process's page directory.
//! The generated CreateThread code invokes the callbacks in user mode.
use super::*;
use crate::syscall::handlers::{self, helpers};
use crate::task::scheduler;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub(super) const DISABLE_THREAD_CALLS: u32 = 0x028d;

// Suppress future attach/detach notifications for this DLL. Modules with
// static TLS still need their per-thread template and are ineligible.
pub(super) fn disable_thread_calls(base: u64) -> u64 {
    let Some(pd) = current_process_pd() else { return 0 };
    let mut processes = WXE_PROCESSES.lock();
    let Some(process) = processes.iter_mut().find(|p| p.pd == pd) else { return 0 };
    if base == process.main_image_base || !process.modules.iter().any(|m| m.base == base)
        || process.workers.modules.iter().any(|m| m.base == base && m.size != 0)
    {
        return 0;
    }
    process.workers.modules.retain(|m| m.base != base);
    1
}

pub(super) const CREATE: u32 = 0x027a;
pub(super) const RESUME: u32 = 0x027b;
pub(super) const EXIT_CODE: u32 = 0x027c;
pub(super) const GET_PRIORITY: u32 = 0x027d;
pub(super) const SET_PRIORITY: u32 = 0x027e;
pub(crate) const NORMAL_PRIORITY: u8 = 100;
const CREATE_SUSPENDED: u32 = 4;
const STILL_ACTIVE: u32 = 259;

#[derive(Default)]
pub(crate) struct ThreadModule {
    pub base: u64,
    pub slot: u32,
    pub size: u64,
    pub initial: Vec<u8>,
    pub calls: Vec<u64>,
}

impl ThreadModule {
    pub fn new(base: u64) -> Self {
        Self {
            base,
            ..Self::default()
        }
    }
}

pub(crate) fn register_module(pd: u64, module: ThreadModule) {
    if module.size == 0 && module.calls.is_empty() {
        return;
    }
    let mut processes = WXE_PROCESSES.lock();
    if let Some(p) = processes.iter_mut().find(|p| p.pd == pd) {
        p.workers.modules.push(Arc::new(module));
    }
}

#[derive(Default)]
pub(super) struct Workers {
    pub modules: Vec<Arc<ThreadModule>>,
    running: Vec<Arc<Worker>>,
}

pub(super) struct Worker {
    pub tid: u32,
    suspended: AtomicBool,
    status: AtomicU32,
    storage: Storage,
}

pub(super) fn current() -> Option<Arc<Worker>> {
    let pd = current_process_pd()?;
    let tid = scheduler::current_tid();
    let processes = WXE_PROCESSES.lock();
    let p = processes.iter().find(|p| p.pd == pd)?;
    p.workers.running.iter().find(|w| w.tid == tid).cloned()
}

// A single VMA holds a TEB, a vector of 512 TLS pointers, the original
// templates with zero fill, a callback list, a guard page and the user stack.
// Only release it on a normal worker exit or before the first instruction.
// Process teardown owns all VMAs still outstanding after forced termination.
struct Storage {
    start: u64,
    size: u64,
    compat: bool,
}

impl Storage {
    fn release(&self) {
        if self.compat {
            handlers::sys_munmap(self.start as u32, self.size as u32);
        } else {
            handlers::sys_munmap_u64(self.start, self.size);
        }
    }

    // Only the TEB, TLS vector, template copies and stack are per-thread.
    // The PE32 runtime reads module callbacks and process arguments via
    // the original process block. It executes callbacks entirely in ring 3.
    fn initialize32(
        &self,
        modules: &[Arc<ThreadModule>],
        stack: u64,
        entry: u64,
        arg: u64,
    ) -> Option<u64> {
        let teb = self.start;
        let top = teb.checked_add(self.size)?;
        let lower = top - stack;
        let peb = current_process_peb_base();
        let pid = read_user_u32(current_process_teb_base() + 0x20)?;
        let vector = teb + PAGE_SIZE;
        let mut next = vector + PAGE_SIZE;
        for m in modules {
            if m.size == 0 {
                continue;
            }
            if m.slot >= 1024 || next.checked_add(m.size)? > lower - PAGE_SIZE
                || !write_user_u32(vector + 4 * m.slot as u64, u32::try_from(next).ok()?)
                || (!m.initial.is_empty()
                    && !helpers::copy_to_user_bytes(next, &m.initial, m.initial.len()))
            {
                return None;
            }
            next += align_up(m.size, 16);
        }
        let created = (crate::time::wall_clock_unix_ms() + 11_644_473_600_000) * 10_000;
        for (off, value) in [
            (0, u32::MAX as u64),
            (4, top),
            (8, lower),
            (0x18, teb),
            (0x20, pid as u64),
            (0x2c, vector),
            (0x30, peb),
            (0x800, entry),
            (0x804, arg),
        ] {
            if !write_user_u32(teb + off, u32::try_from(value).ok()?) {
                return None;
            }
        }
        if !write_user_u64(teb + 0x808, created) {
            return None;
        }
        let removed = handlers::discard_process_pages(lower - PAGE_SIZE, lower);
        scheduler::adjust_current_user_pages(-removed);
        Some(top - 4)
    }

    fn initialize(
        &self,
        modules: &[Arc<ThreadModule>],
        stack: u64,
        entry: u64,
        arg: u64,
    ) -> Option<u64> {
        let teb = self.start;
        let top = teb + self.size;
        let lower = top - stack;
        let pid = read_user_u64(WXE_TEB_BASE + 0x40)?;
        let vector = teb + PAGE_SIZE;
        let mut next = vector + PAGE_SIZE;
        let mut words = Vec::new();
        for m in modules {
            if m.size != 0 {
                if !write_user_u64(vector + 8 * m.slot as u64, next)
                    || (!m.initial.is_empty()
                        && !helpers::copy_to_user_bytes(next, &m.initial, m.initial.len()))
                {
                    return None;
                }
                next += align_up(m.size, 16);
            }
            for &call in &m.calls {
                words.push(m.base);
                words.push(call);
            }
        }
        let count = words.len() as u64 / 2;
        let calls = next;
        for value in words {
            if !write_user_u64(next, value) {
                return None;
            }
            next += 8;
        }
        let rsp = top - 32;
        for (addr, value) in [
            (teb + 8, top),
            (teb + 16, lower),
            (teb + 0x30, teb),
            (teb + 0x40, pid),
            (teb + 0x58, vector),
            (teb + 0x60, WXE_PEB_BASE),
            (rsp, entry),
            (rsp + 8, arg),
            (rsp + 16, calls),
            (rsp + 24, count),
        ] {
            if !write_user_u64(addr, value) {
                return None;
            }
        }
        let removed = handlers::discard_process_pages(lower - PAGE_SIZE, lower);
        scheduler::adjust_current_user_pages(-removed);
        Some(rsp)
    }
}

pub(super) fn create(regs: &SyscallRegs) -> Option<u64> {
    let pd = current_process_pd()?;
    let flags = stack_arg(regs, 5)? as u32;
    let id_out = stack_arg(regs, 6)?;
    if flags & !CREATE_SUSPENDED != 0
        || regs.rdx > 32 * 1024 * 1024
        || !helpers::is_user_range_accessible(regs.r10, 1)
        || !helpers::is_user_range_accessible(regs.r8, 1)
        || (id_out != 0 && !helpers::is_user_range_writable(id_out, 4))
    {
        return None;
    }
    let modules = {
        let processes = WXE_PROCESSES.lock();
        processes
            .iter()
            .find(|p| p.pd == pd)?
            .workers
            .modules
            .clone()
    };
    let stack = align_up(regs.rdx.max(1024 * 1024), PAGE_SIZE);
    let mut data = 3 * PAGE_SIZE;
    for m in &modules {
        data += align_up(m.size, 16) + m.calls.len() as u64 * 16;
    }
    let size = align_up(data, PAGE_SIZE) + stack;
    let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    let start = handlers::map_thread_storage(size, !compat);
    if start == u64::MAX || start == 0 {
        return None;
    }
    let storage = Storage { start, size, compat };
    let rsp = if compat {
        storage.initialize32(&modules, stack, regs.r8, regs.r9)
    } else {
        storage.initialize(&modules, stack, regs.r8, regs.r9)
    };
    let Some(rsp) = rsp else {
        storage.release();
        return None;
    };
    let tid = scheduler::prepare_thread_in_current_process(
        regs.r10,
        rsp,
        0,
        "Win32 worker",
        NORMAL_PRIORITY,
    );
    if tid == 0 {
        storage.release();
        return None;
    }
    // Windows threads belong to the process. A worker can start another
    // worker and exit immediately, leaving it running until process exit.
    // Establish ownership while the new thread is still blocked.
    scheduler::set_thread_parent_tid(tid, scheduler::process_leader_tid());
    let wrote_tid = if compat {
        scheduler::set_thread_linux_fs_base(tid, start);
        write_user_u32(start + 0x24, tid)
    } else {
        scheduler::set_thread_windows_gs_base(tid, start);
        write_user_u64(start + 0x48, tid as u64)
    };
    let suspended = flags & CREATE_SUSPENDED != 0;
    let worker = Arc::new(Worker {
        tid,
        suspended: AtomicBool::new(suspended),
        status: AtomicU32::new(STILL_ACTIVE),
        storage,
    });
    let handle = handles::open(handles::Object::Worker(worker.clone()));
    if handle == 0
        || !wrote_tid
        || (id_out != 0 && !write_user_u32(id_out, tid))
    {
        handles::close(handle);
        scheduler::kill_thread(tid);
        worker.storage.release();
        return None;
    }
    {
        let mut processes = WXE_PROCESSES.lock();
        let process = processes.iter_mut().find(|p| p.pd == pd)?;
        process.workers.running.push(worker);
    }
    if !suspended {
        scheduler::wake_thread(tid);
    }
    Some(handle)
}

pub(super) fn resume(handle: u64) -> u64 {
    let Some(handles::Object::Worker(worker)) = handles::lookup(handle) else {
        return u32::MAX as u64;
    };
    if worker.suspended.swap(false, Ordering::AcqRel) {
        scheduler::wake_thread(worker.tid);
        1
    } else {
        0
    }
}

pub(super) fn exit_code(handle: u64, out: u64) -> u64 {
    let code = match handles::lookup(handle) {
        Some(handles::Object::Worker(worker)) => worker.status.load(Ordering::Acquire),
        Some(handles::Object::InitialThread(_)) => STILL_ACTIVE,
        _ if handle == NT_CURRENT_THREAD => STILL_ACTIVE,
        _ => return 0,
    };
    write_user_u32(out, code) as u64
}

pub(super) fn priority(op: u32, handle: u64, value: i32) -> u64 {
    let error = if op == GET_PRIORITY {
        i32::MAX as u64
    } else {
        0
    };
    let tid = match handles::lookup(handle) {
        Some(handles::Object::Worker(w)) => w.tid,
        Some(handles::Object::InitialThread(tid)) => tid,
        _ if handle == NT_CURRENT_THREAD => scheduler::current_tid(),
        _ => return error,
    };
    let Some(priority) = scheduler::thread_priority(tid) else {
        return error;
    };
    // Win32 reports the priority relative to the process priority class.
    if op == GET_PRIORITY {
        return (priority as i32 - NORMAL_PRIORITY as i32) as u32 as u64;
    }
    if !matches!(value, -15 | -2..=2 | 15) {
        return error;
    }
    scheduler::set_thread_priority(tid, (NORMAL_PRIORITY as i32 + value) as u8);
    1
}

pub(super) fn finish(status: u32) {
    let Some(pd) = current_process_pd() else {
        return;
    };
    let tid = scheduler::current_tid();
    let worker = {
        let mut processes = WXE_PROCESSES.lock();
        let Some(p) = processes.iter_mut().find(|p| p.pd == pd) else {
            return;
        };
        let running = &mut p.workers.running;
        let Some(index) = running.iter().position(|w| w.tid == tid) else {
            return;
        };
        running.swap_remove(index)
    };
    worker.status.store(status, Ordering::Release);
    handles::remove_tls(tid);
    worker.storage.release();
}
