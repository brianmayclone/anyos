//! Thread info / diagnostics, lock management, and I/O accounting.

use super::{get_cpu_id, SCHEDULER};
use crate::task::thread::ThreadState;
use alloc::vec::Vec;

/// Approximate user memory charged to all threads sharing the caller's page table.
pub(crate) fn current_address_space_pages() -> u64 {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return 0 };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return 0 };
    let Some(pd) = sched.threads[idx].page_directory else { return 0 };
    sched.threads.iter()
        .filter(|t| t.page_directory == Some(pd) && t.state != ThreadState::Terminated)
        .map(|t| u64::from(t.user_pages))
        .sum()
}

/// Count live tasks without building the bounded, name-bearing ps snapshot.
pub(crate) fn live_task_count() -> usize {
    let guard = SCHEDULER.lock();
    guard.as_ref().map_or(0, |sched| sched.threads.iter().filter(|thread| {
        thread.tid != 0 && !thread.is_idle && thread.state != ThreadState::Terminated
    }).count())
}

/// Threads that ended the rest of a CPU: ID, last CPU, and how often.
#[cfg(target_arch = "x86_64")]
pub(crate) fn idle_starts() -> Vec<(u32, usize, u32)> {
    let mut found = Vec::new();
    loop {
        let needed = {
            let guard = SCHEDULER.lock();
            let Some(sched) = guard.as_ref() else { return found };
            // Nothing may allocate under the lock.
            if found.capacity() >= sched.threads.len() {
                found.extend(sched.threads.iter()
                    .filter(|t| !t.is_idle && t.idle_starts != 0)
                    .map(|t| (t.tid, t.last_cpu, t.idle_starts)));
                return found;
            }
            sched.threads.len()
        };
        found.reserve(needed + 16);
    }
}

/// Snapshot of a thread's state for the `ps` / sysinfo syscall.
pub struct ThreadInfo {
    pub tid: u32,
    pub priority: u8,
    pub state: &'static str,
    pub name: alloc::string::String,
    pub args: alloc::string::String,
    pub created_ticks: u64,
    pub cpu_ticks: u32,
    pub arch_mode: u8,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub net_tx_bytes: u64,
    pub net_rx_bytes: u64,
    pub user_pages: u32,
    pub uid: u16,
    pub gid: u16,
    pub parent_tid: u32,
    pub pd_shared: bool,
    /// Runs a program. Kernel workers have no memory of their own to run in.
    pub is_program: bool,
}

/// List all live threads (lock-free heap allocation pattern).
pub fn list_threads() -> Vec<ThreadInfo> {
    struct ThreadSnap {
        tid: u32,
        priority: u8,
        state: u8,
        arch_mode: u8,
        created_ticks: u64,
        cpu_ticks: u32,
        io_read_bytes: u64,
        io_write_bytes: u64,
        net_tx_bytes: u64,
        net_rx_bytes: u64,
        user_pages: u32,
        name: [u8; 32],
        name_len: u8,
        args: [u8; 256],
        args_len: u16,
        uid: u16,
        gid: u16,
        parent_tid: u32,
        pd_shared: bool,
        is_program: bool,
    }
    // Memory is reserved before taking the lock, nothing may allocate under it.
    let mut buf: Vec<ThreadSnap> = Vec::new();
    loop {
        let needed = SCHEDULER.lock().as_ref().map_or(0, |sched| sched.threads.len());
        buf.reserve(needed + 16);
        let guard = SCHEDULER.lock();
        if let Some(sched) = guard.as_ref() {
            if sched.threads.len() > buf.capacity() {
                continue; // many threads started in between
            }
            let online_cpus = crate::arch::hal::cpu_count().min(super::MAX_CPUS);
            for thread in &sched.threads {
                if thread.tid == 0 {
                    continue;
                }
                if thread.state == ThreadState::Terminated {
                    continue;
                }
                if thread.is_idle && !sched.idle_tid[..online_cpus].contains(&thread.tid) {
                    continue;
                }
                let name_str = thread.name_str();
                if name_str.is_empty() {
                    continue;
                }
                let state_num = match thread.state.get() {
                    ThreadState::Ready | ThreadState::Running | ThreadState::Blocked if thread.linux_stopped => 4,
                    ThreadState::Ready => 0u8,
                    ThreadState::Running => 1,
                    ThreadState::Blocked => 2,
                    ThreadState::Terminated => unreachable!(),
                    ThreadState::Stopped => 4,
                };
                let len = name_str.len().min(32);
                let mut name_buf = [0u8; 32];
                name_buf[..len].copy_from_slice(&name_str.as_bytes()[..len]);
                let args = thread.args.as_deref().unwrap_or("");
                let args_len = args.floor_char_boundary(256);
                let mut args_buf = [0u8; 256];
                args_buf[..args_len].copy_from_slice(&args.as_bytes()[..args_len]);
                // Linux programs have a zero byte after each argument.
                let args_len = args.as_bytes()[..args_len].iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                args_buf[..args_len].iter_mut().filter(|b| **b == 0).for_each(|b| *b = b' ');
                buf.push(ThreadSnap {
                    tid: thread.tid,
                    priority: thread.priority,
                    state: state_num,
                    arch_mode: 0, // reserved (always 0 since 32-bit user removed)
                    created_ticks: thread.created_ticks,
                    cpu_ticks: thread.cpu_ticks,
                    io_read_bytes: thread.io_read_bytes,
                    io_write_bytes: thread.io_write_bytes,
                    net_tx_bytes: thread.net_tx_bytes,
                    net_rx_bytes: thread.net_rx_bytes,
                    user_pages: thread.user_pages,
                    name: name_buf,
                    name_len: len as u8,
                    args: args_buf,
                    args_len: args_len as u16,
                    uid: thread.uid,
                    gid: thread.gid,
                    parent_tid: thread.parent_tid,
                    pd_shared: thread.pd_shared,
                    is_program: thread.page_directory.is_some(),
                });
            }
        }
        break;
    }

    let mut result = Vec::with_capacity(buf.len());
    for snap in &buf {
        result.push(ThreadInfo {
            tid: snap.tid,
            priority: snap.priority,
            state: match snap.state {
                0 => "ready",
                1 => "running",
                2 => "blocked",
                4 => "stopped",
                _ => "blocked",
            },
            name: alloc::string::String::from(
                core::str::from_utf8(&snap.name[..snap.name_len as usize]).unwrap_or("?"),
            ),
            args: alloc::string::String::from(
                core::str::from_utf8(&snap.args[..snap.args_len as usize]).unwrap_or(""),
            ),
            created_ticks: snap.created_ticks,
            cpu_ticks: snap.cpu_ticks,
            arch_mode: snap.arch_mode,
            io_read_bytes: snap.io_read_bytes,
            io_write_bytes: snap.io_write_bytes,
            net_tx_bytes: snap.net_tx_bytes,
            net_rx_bytes: snap.net_rx_bytes,
            user_pages: snap.user_pages,
            uid: snap.uid,
            gid: snap.gid,
            parent_tid: snap.parent_tid,
            pd_shared: snap.pd_shared,
            is_program: snap.is_program,
        });
    }
    result
}

// =============================================================================
// Lock management
// =============================================================================

pub fn is_scheduler_locked_by_cpu(cpu: u32) -> bool {
    SCHEDULER.is_held_by_cpu(cpu)
}
pub fn is_scheduler_locked() -> bool {
    SCHEDULER.is_locked()
}

/// # Safety
/// Must only be called when `is_scheduler_locked_by_cpu(cpu)` returns true.
pub unsafe fn force_unlock_scheduler() {
    SCHEDULER.force_unlock();
    crate::serial_verbose_println!("  RECOVERED: force-released scheduler lock");
}

// =============================================================================
// I/O accounting
// =============================================================================

pub fn record_io_read(bytes: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].io_read_bytes += bytes;
        }
    }
}

pub fn record_net_tx(bytes: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].net_tx_bytes += bytes;
        }
    }
}

pub fn record_net_rx(bytes: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].net_rx_bytes += bytes;
        }
    }
}

pub fn record_io_write(bytes: u64) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            sched.threads[idx].io_write_bytes += bytes;
        }
    }
}

pub fn adjust_thread_user_pages(tid: u32, delta: i32) {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
            if delta >= 0 {
                thread.user_pages = thread.user_pages.saturating_add(delta as u32);
            } else {
                thread.user_pages = thread.user_pages.saturating_sub((-delta) as u32);
            }
        }
    }
}

/// Count pages that another process added to or took from this address space.
pub(crate) fn adjust_space_user_pages(pd: crate::memory::address::PhysAddr, delta: i32) {
    let mut guard = SCHEDULER.lock();
    let thread = guard.as_mut().and_then(|s| {
        s.threads.iter_mut().find(|t| t.page_directory == Some(pd) && t.state != ThreadState::Terminated)
    });
    if let Some(thread) = thread {
        thread.user_pages = thread.user_pages.saturating_add_signed(delta);
    }
}

pub fn adjust_current_user_pages(delta: i32) {
    let mut guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.current_idx(cpu_id) {
            if delta >= 0 {
                sched.threads[idx].user_pages =
                    sched.threads[idx].user_pages.saturating_add(delta as u32);
            } else {
                sched.threads[idx].user_pages = sched.threads[idx]
                    .user_pages
                    .saturating_sub((-delta) as u32);
            }
        }
    }
}
