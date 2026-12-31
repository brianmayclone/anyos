//! Mach-style preemptive scheduler with per-CPU multi-level priority queues.
//!
//! 128 priority levels (0–127, higher = more important) with O(1) bitmap-indexed
//! priority lookup. Idle CPUs steal movable work from per-CPU ready queues,
//! trying the busiest CPU first. Lazy FPU/SSE/AVX switching via CR0.TS avoids
//! saving/restoring XSAVE state (832 bytes with AVX, 2688 with AVX-512) on every context switch —
//! only threads that actually use FPU/SSE/AVX pay the cost.
//!
//! # Lock Hierarchy (acquire in this order — NEVER reverse)
//!
//! 1. `SCHEDULER`           — global scheduler state, thread list, run queues
//! 2. `DEFERRED_PD_DESTROY` — deferred page directory destruction queue
//! 3. `SHARED_REGIONS`      — IPC shared memory regions (ipc/shared_memory.rs)
//! 4. `VMA_REGISTRY`        — per-process virtual memory area tracking
//! 5. `VFS`                 — virtual filesystem layer
//! 6. `ALLOCATOR`           — physical frame allocator
//! 7. `HEAP_ALLOCATOR`      — kernel heap (acquired implicitly by alloc/dealloc)
//!
//! **Rules:**
//! - NEVER allocate (Box, Vec, etc.) while holding SCHEDULER — this acquires
//!   HEAP_ALLOCATOR, and under contention the spin can take 100+ ms.
//! - NEVER call `schedule()` while holding any lock above SCHEDULER.
//! - IRQ handlers must use `deferred_wake()` (lock-free) instead of
//!   `wake_thread()` to avoid acquiring SCHEDULER in interrupt context.
//! - `destroy_user_page_directory` acquires ALLOCATOR; call it OUTSIDE
//!   SCHEDULER (use deferred_pd_destroy queue).

// --- Submodules ---
mod accessors;
pub(crate) mod cascade;
mod debug_trace;
#[cfg(target_arch = "x86_64")]
pub(crate) mod desktop_watch;
mod rescue;
pub(crate) mod deferred;
mod diagnostics;
mod fd_table;
mod fork;
mod fpu;
mod job_control;
pub(crate) mod frost;
mod lifecycle;
#[cfg(target_arch = "x86_64")]
mod windows_end;
mod perm;
pub(crate) mod affinity;
mod tid_cache;
mod core_class;
pub(crate) mod pidfd;
mod priority;
pub(crate) mod resources;
mod run_queue;
#[cfg(feature = "kunit")]
pub(crate) mod scheduling_tests;
mod services;
mod signals;
mod spawn;
#[cfg(feature = "kunit")]
pub(crate) use spawn::outputs_test;
mod thread_config;
mod wait;

// Re-export all public API functions from submodules.
pub use accessors::*;
pub use debug_trace::*;
pub use diagnostics::*;
pub use fd_table::*;
pub use fork::*;
pub use fpu::*;
pub(crate) use job_control::CONTINUED as LINUX_CONTINUED;
pub use lifecycle::*;
#[cfg(target_arch = "x86_64")]
pub(crate) use windows_end::*;
pub use perm::*;
pub use priority::*;
pub use services::{end_linux_programs, release_services};
pub use signals::*;
pub use spawn::*;
pub use thread_config::*;
pub use wait::*;

use crate::arch::hal::MAX_CPUS;
use crate::memory::slab::{KBox, KmemCache};
use crate::sync::spinlock::Spinlock;
use crate::fs::fd_table::FdTable;
use alloc::sync::Arc;
use crate::task::context::CpuContext;
use crate::task::thread::{Thread, ThreadState};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use deferred::{process_deferred_thread_cleanup, DEFERRED_PD_DESTROY};
use run_queue::RunQueue;

pub(super) static THREAD_CACHE: Spinlock<KmemCache> = Spinlock::new(KmemCache::new(
    "task::Thread",
    core::mem::size_of::<Thread>(),
    core::mem::align_of::<Thread>(),
));

type ThreadBox = KBox<Thread>;

pub(super) fn alloc_thread_box(thread: Thread) -> Option<ThreadBox> {
    KBox::new_in(thread, &THREAD_CACHE)
}

#[cfg(target_arch = "aarch64")]
use crate::arch::arm64::exceptions::ExceptionFrame;

#[cfg(target_arch = "aarch64")]
extern "C" {
    fn arm64_resume_from_exception() -> !;
}

/// Number of discrete priority levels (Mach-style, like macOS).
const NUM_PRIORITIES: usize = 128;
const MAX_PRIORITY: u8 = (NUM_PRIORITIES - 1) as u8; // 127

/// Lowest valid kernel virtual address (architecture-specific higher-half base).
#[cfg(target_arch = "x86_64")]
pub(crate) const KERNEL_ADDR_MIN: u64 = 0xFFFF_FFFF_8000_0000;
#[cfg(target_arch = "aarch64")]
pub(crate) const KERNEL_ADDR_MIN: u64 = 0xFFFF_0000_8000_0000;

/// Whether a kernel stack may have this address.
#[inline]
pub(crate) fn is_stack_address(addr: u64) -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::memory::stacks::plausible(addr);
    #[cfg(target_arch = "aarch64")]
    return addr >= KERNEL_ADDR_MIN;
}

/// Valid kernel code PC range (architecture-specific).
#[cfg(target_arch = "x86_64")]
const KERNEL_PC_MIN: u64 = 0xFFFF_FFFF_8010_0000;
#[cfg(target_arch = "x86_64")]
const KERNEL_PC_MAX: u64 = 0xFFFF_FFFF_8200_0000;
#[cfg(target_arch = "aarch64")]
const KERNEL_PC_MIN: u64 = 0xFFFF_0000_8040_0000;
#[cfg(target_arch = "aarch64")]
const KERNEL_PC_MAX: u64 = 0xFFFF_0000_C000_0000;

/// Clamp priority to valid range [0, 127]. Prints a debug warning if clamped.
#[inline]
fn clamp_priority(priority: u8, context: &str) -> u8 {
    if priority > MAX_PRIORITY {
        crate::serial_verbose_println!(
            "  WARN: priority {} > {} clamped to {} ({})",
            priority,
            MAX_PRIORITY,
            MAX_PRIORITY,
            context
        );
        MAX_PRIORITY
    } else {
        priority
    }
}

// =============================================================================
// Global state
// =============================================================================

static SCHEDULER: Spinlock<Option<Scheduler>> = Spinlock::new(None);

// =============================================================================
// Per-CPU atomics (lock-free, read by ISR/panic handlers)
// =============================================================================

/// TID of the thread currently running on each CPU.
static PER_CPU_CURRENT_TID: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

// The request belongs to a thread. Cache only the bits for current CPUs so
// the normal syscall/IRQ return needs no scheduler lock. A kernel continuation
// can block, resume and migrate before it reaches a safe return boundary.
#[cfg(target_arch = "x86_64")]
static RETIRE_USER_CPUS: AtomicU64 = AtomicU64::new(0);

#[cfg(target_arch = "x86_64")]
#[inline]
pub(crate) fn stop_retired_user_thread() {
    // All callers are at a safe user boundary, outside any syscall locks.
    if user_retirement_requested() {
        // After IRQ EOI the last descriptor close may need completion IRQs.
        crate::arch::hal::enable_interrupts();
        crate::syscall::linux::release_robust_list();
        exit_current(0);
        loop {
            schedule();
        }
    }
}

/// Blocking syscalls must unwind their own resources before retirement.
#[inline]
pub(crate) fn user_retirement_requested() -> bool {
    #[cfg(not(target_arch = "x86_64"))]
    return false;
    #[cfg(target_arch = "x86_64")]
    {
        let mask = RETIRE_USER_CPUS.load(Ordering::Acquire);
        if mask == 0 || mask & (1 << crate::arch::hal::cpu_id()) == 0 {
            return false;
        }
        // Recheck the actual thread under the lock in case we migrated.
        let guard = SCHEDULER.lock();
        let cpu = crate::arch::hal::cpu_id();
        guard.as_ref().is_some_and(|s| s.current_idx(cpu)
            .is_some_and(|i| s.threads[i].retirement_requested()))
    }
}

// A user thread can be in a system call when the timer fires. Sample
// the saved CS before dispatch instead of inferring the mode from is_user.
#[cfg(target_arch = "x86_64")]
static TIMER_FROM_USER: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];

#[cfg(target_arch = "x86_64")]
pub(crate) fn record_timer_origin(user: bool) {
    if let Some(origin) = TIMER_FROM_USER.get(get_cpu_id()) {
        origin.store(user, Ordering::Relaxed);
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn current_cpu_times() -> Option<(u64, u64)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = &sched.threads[sched.current_idx(get_cpu_id())?];
    Some((thread.kernel_ticks as u64, thread.cpu_ticks.wrapping_sub(thread.kernel_ticks) as u64))
}

/// Creation, kernel and user ticks for this caller only. Keep the same
/// scheduler lock for sampling live, terminated and already reaped workers.
#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_cpu_times(process: bool) -> Option<(u64, u64, u64)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sample_windows_times(sched, sched.current_idx(get_cpu_id())?, process)
}

/// The same for any process, named by its first thread and address space.
#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_times_of(pid: u32, pd: u64) -> Option<(u64, u64, u64)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let idx = sched.find_idx(pid)?;
    let t = &sched.threads[idx];
    (t.page_directory.or(t.retiring_pd)?.as_u64() == pd).then(|| sample_windows_times(sched, idx, true))?
}

#[cfg(target_arch = "x86_64")]
fn sample_windows_times(sched: &Scheduler, idx: usize, process: bool) -> Option<(u64, u64, u64)> {
    let me = &sched.threads[idx];
    let pd = me.page_directory.or(me.retiring_pd)?;
    if !process {
        return Some((me.created_ticks, me.kernel_ticks as u64,
            me.cpu_ticks.wrapping_sub(me.kernel_ticks) as u64));
    }
    let (mut created, mut kernel, mut user) = (me.created_ticks, 0, 0);
    for t in &sched.threads {
        // A zombie can outlive its released and subsequently reused PD.
        if t.windows_generation != me.windows_generation || t.page_directory.or(t.retiring_pd) != Some(pd) {
            continue;
        }
        created = created.min(t.created_ticks);
        kernel += t.kernel_ticks as u64 + t.windows_retired_ticks.0;
        user += t.cpu_ticks.wrapping_sub(t.kernel_ticks) as u64 + t.windows_retired_ticks.1;
    }
    Some((created, kernel, user))
}

/// True when the current thread on this CPU is a user process.
static PER_CPU_IS_USER: [AtomicBool; MAX_CPUS] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; MAX_CPUS]
};

/// True when a non-idle thread is running on this CPU.
static PER_CPU_HAS_THREAD: [AtomicBool; MAX_CPUS] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; MAX_CPUS]
};

/// Per-CPU thread name cache for lock-free crash diagnostics.
static mut PER_CPU_THREAD_NAME: [[u8; 32]; MAX_CPUS] = [[0u8; 32]; MAX_CPUS];

/// Per-CPU kernel stack bounds for real-time overflow detection.
static PER_CPU_STACK_BOTTOM: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_CPUS]
};
static PER_CPU_STACK_TOP: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_CPUS]
};

/// Per-CPU idle thread stack top (set once during init, never changes).
/// Used by recovery paths as a safe fallback stack.
static PER_CPU_IDLE_STACK_TOP: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_CPUS]
};

/// Last syscall number executed on each CPU (lock-free crash diagnostics).
static PER_CPU_LAST_SYSCALL: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

/// ABI namespace for [`PER_CPU_LAST_SYSCALL`]: 0=anyOS, 1=Linux/LXE.
static PER_CPU_LAST_SYSCALL_ABI: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

/// ABI personality of the thread currently running on each CPU, stored as an
/// `AbiPersonality::event_tag()` (0=AnyOs, 1=LinuxX86_64, 2=WindowsX86_64, 3=WindowsI386, 4=LinuxI386, 6=MacX86_64).
///
/// Lock-free mirror of the running thread's `abi`, updated by
/// `update_per_cpu_name` at every context switch — the abi is a *required*
/// argument there, so the compiler guarantees every switch site keeps it in
/// sync (no stale-cache hazard). This lets `syscall_dispatch_64` read the ABI
/// to route Linux/Windows syscalls WITHOUT taking the global SCHEDULER lock on
/// the hottest path. A thread's abi is fixed for its lifetime except across
/// execve, which `set_thread_abi` mirrors here for the current CPU.
static PER_CPU_CURRENT_ABI: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

/// The TID the per-CPU ABI/rootfs cache is valid for. A lock-free reader trusts
/// the cached ABI only when this equals the lock-free running TID
/// (`PER_CPU_CURRENT_TID`). A transition that changed the running thread without
/// refreshing the cache is therefore *detected* (tag mismatch) and falls back to
/// the locked path instead of mis-dispatching under a stale ABI — the exact bug
/// that forced the earlier lock-free read to be reverted.
static PER_CPU_ABI_CACHE_TID: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

/// Per-CPU cache of the running thread's Linux rootfs prefix (the directory the
/// LXE personality chroots path translation into). Mirror of the running
/// thread's `linux_rootfs`, refreshed at every context switch alongside the ABI
/// cache (same compiler-enforced argument guarantee via `update_per_cpu_name`).
///
/// Linux path syscalls (open/stat/access/readlink/...) translate every path
/// against this prefix; ld.so alone probes ~10 paths per shared library per
/// process. Reading it lock-free keeps that hot path off the global SCHEDULER
/// lock. Only populated for Linux threads — for other ABIs the length is set to
/// 0 (no byte copy), and readers fall back to the default rootfs as before.
///
/// Each CPU only ever writes/reads its own slot (same-CPU, program order), so
/// the non-atomic byte buffer needs no cross-CPU synchronization; the companion
/// length is atomic purely so the read side has a single ordered handshake.
static mut PER_CPU_LINUX_ROOTFS: [[u8; 512]; MAX_CPUS] = [[0u8; 512]; MAX_CPUS];
static PER_CPU_LINUX_ROOTFS_LEN: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

#[cfg(target_arch = "aarch64")]
static ARM64_FIRST_USER_SWITCH_LOGGED: AtomicBool = AtomicBool::new(false);
#[cfg(target_arch = "aarch64")]
static ARM64_FIRST_USER_WAKE_LOGGED: AtomicBool = AtomicBool::new(false);
#[cfg(target_arch = "aarch64")]
static ARM64_FIRST_USER_PICK_LOGGED: AtomicBool = AtomicBool::new(false);

// --- Lazy FPU per-CPU state ---

/// TID whose FPU/SSE/AVX state is currently loaded in this CPU's registers.
/// 0 = no owner (default state after boot or after xsave/fxsave).
static PER_CPU_FPU_OWNER: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

/// Raw pointer to the current thread's FxState data buffer (64-byte aligned).
/// Set by schedule_inner, read by the #NM handler (lock-free).
static PER_CPU_FPU_PTR: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_CPUS]
};

/// Per-CPU scratch CpuContext used when the outgoing thread has been reaped
/// and we need to context_switch to idle but have no valid old_ctx to save into.
/// The saved state is discarded — we just need a writable CpuContext address.
static mut SCRATCH_CTX: [CpuContext; MAX_CPUS] = {
    #[cfg(target_arch = "x86_64")]
    const INIT: CpuContext = CpuContext {
        rax: 0,
        rbx: 0,
        rcx: 0,
        rdx: 0,
        rsi: 0,
        rdi: 0,
        rbp: 0,
        r8: 0,
        r9: 0,
        r10: 0,
        r11: 0,
        r12: 0,
        r13: 0,
        r14: 0,
        r15: 0,
        rsp: 0,
        rip: 0,
        rflags: 0,
        cr3: 0,
        save_complete: 1,
        canary: 0,
        checksum: 0,
    };
    #[cfg(target_arch = "aarch64")]
    const INIT: CpuContext = CpuContext {
        x: [0; 31],
        d: [0; 8],
        sp: 0,
        pc: 0,
        pstate: 0,
        ttbr0: 0,
        tpidr: 0,
        save_complete: 1,
        canary: 0,
        checksum: 0,
    };
    [INIT; MAX_CPUS]
};

/// Per-CPU scratch FPU buffer for the same reaped-outgoing-thread case.
/// Sized for XSAVE, aligned to 64 bytes for XSAVE requirement.
#[repr(C, align(64))]
struct AlignedFpuBuf([u8; crate::task::thread::FPU_STATE_SIZE]);
static mut SCRATCH_FPU: [AlignedFpuBuf; MAX_CPUS] = {
    const INIT: AlignedFpuBuf = AlignedFpuBuf([0u8; crate::task::thread::FPU_STATE_SIZE]);
    [INIT; MAX_CPUS]
};

// --- Deferred wake queue (IRQ-safe, lock-free) ---
// IRQ handlers that need to wake a thread store TIDs here (via atomic swap).
// The timer handler drains these every tick and calls wake_thread_inner under
// the SCHEDULER lock.  This avoids blocking `SCHEDULER.lock()` in IRQ context,
// which can cause RSP corruption when the IRQ handler stalls on a contended lock.

/// Number of deferred-wake slots. Must be a power of two for fast modulo.
const DEFERRED_WAKE_SLOTS: usize = 256;

/// Up to DEFERRED_WAKE_SLOTS deferred-wake TIDs (0 = empty slot).
/// 64 slots were still insufficient under extreme IRQ load with many concurrent
/// devices (keyboard + mouse + network + timer + disk + multiple pipes + audio).
/// 256 slots provide headroom for worst-case interrupt storms and prevent
/// lost wake-ups that could leave threads permanently stuck.
static DEFERRED_WAKE_TIDS: [AtomicU32; DEFERRED_WAKE_SLOTS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; DEFERRED_WAKE_SLOTS]
};

/// Set when an IRQ-deferred wake arrived while all slots were full. Rather than
/// clobber (and silently drop) a queued wake, the producer flags the overflow
/// here and the next drain recovers by waking all event-blocked threads.
static DEFERRED_WAKE_OVERFLOW: AtomicBool = AtomicBool::new(false);

/// Per-CPU bitmask of remote CPUs that a deferred-wake drain woke a thread onto
/// and that therefore need a reschedule IPI. Populated under the scheduler lock
/// by `drain_deferred_wakes`/`wake_all_event_blocked` (which otherwise ignore
/// `wake_thread_inner`'s needs-kick return), and flushed as resched IPIs right
/// after the lock is released in the schedule paths. This removes the previous
/// reliance on the target CPU's next timer tick to notice the woken thread —
/// the timer-tick wake backstop added up to ~1 ms latency to I/O-completion
/// wakes that fell back to the deferred path under lock contention.
static PER_CPU_PENDING_KICKS: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(0);
    [INIT; MAX_CPUS]
};

/// Send the deferred-wake reschedule IPIs accumulated for `cpu_id`. Must be
/// called AFTER the scheduler lock is released (the target's schedule_tick
/// takes the lock; sending while we hold it would make its try_lock fail and
/// drop the edge-triggered kick). Skips `cpu_id` itself — the local CPU is
/// already scheduling.
#[inline]
fn flush_pending_kicks(cpu_id: usize) {
    if cpu_id >= MAX_CPUS || PER_CPU_PENDING_KICKS[cpu_id].load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut mask = PER_CPU_PENDING_KICKS[cpu_id].swap(0, Ordering::AcqRel);
    mask &= !(1u64 << cpu_id);
    #[cfg(target_arch = "x86_64")]
    while mask != 0 {
        let target = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        crate::arch::x86::smp::resched_cpu(target);
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = mask;
}

/// Record that `target` (a `wake_thread_inner` needs-kick result) should get a
/// reschedule IPI once the lock is released. Called from the deferred-wake
/// drain, which runs under the lock on `cpu_id`.
#[inline]
fn record_pending_kick(cpu_id: usize, target: Option<usize>) {
    if let Some(t) = target {
        if cpu_id < MAX_CPUS && t < MAX_CPUS && cpu_id != t {
            PER_CPU_PENDING_KICKS[cpu_id].fetch_or(1u64 << t, Ordering::Relaxed);
        }
    }
}

/// Published after a producer fills a slot. The single consumer under
/// SCHEDULER clears this *before* scanning, so concurrent enqueues either
/// participate in this drain or leave the next drain armed.
static DEFERRED_WAKE_PENDING: AtomicBool = AtomicBool::new(false);

/// Threads in the ready queue of each CPU, readable without SCHEDULER.
static PER_CPU_QUEUED: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];

/// Next PIT tick at which the deferred maintenance thread should audit saved
/// contexts. Keeping this out of schedule_inner avoids a global thread scan in
/// the context-switch hot path.
static NEXT_CONTEXT_AUDIT_TICK: AtomicU32 = AtomicU32::new(0);

/// Next PIT tick at which deferred maintenance should rebalance stable CPU
/// affinities. Rebalancing is useful, but it is not required to pick the next
/// runnable thread.
static NEXT_REBALANCE_TICK: AtomicU32 = AtomicU32::new(0);

/// Fast-path marker for timed sleeps. Timer scheduling checks this before doing
/// the expensive blocked-thread scan.
static SLEEPER_WAKE_ARMED: AtomicBool = AtomicBool::new(false);
static NEXT_SLEEPER_WAKE_TICK: AtomicU32 = AtomicU32::new(0);

/// Round-robin cursor for picking the remote CPU that drains a deferred wake.
static DEFERRED_WAKE_KICK_RR: AtomicU32 = AtomicU32::new(0);
/// Tick of the last drain kick — limits kick IPIs to one per tick.
static DEFERRED_WAKE_LAST_KICK_TICK: AtomicU32 = AtomicU32::new(0);

/// Ask another CPU to run its scheduler now so a just-queued deferred wake is
/// drained immediately instead of waiting for the next 1 ms timer tick. This
/// bounds I/O completion latency: the AHCI/network IRQ path falls back to
/// deferred_wake exactly when the scheduler lock is contended, which is also
/// when the next tick may be far away for the sleeping waiter.
fn kick_remote_drain() {
    #[cfg(target_arch = "x86_64")]
    {
        let count = crate::arch::x86::smp::cpu_count() as usize;
        if count <= 1 {
            return;
        }
        // At most one kick per timer tick: the tick drains the queue anyway,
        // and an unthrottled IPI per deferred wake adds scheduler pressure
        // exactly when the system is already contended (deferred_wake fires
        // on the try_wake fallback path).
        let now = crate::arch::hal::timer_current_ticks();
        if DEFERRED_WAKE_LAST_KICK_TICK.swap(now, Ordering::Relaxed) == now {
            return;
        }
        let my = crate::arch::x86::smp::current_cpu_id() as usize;
        let next = DEFERRED_WAKE_KICK_RR.fetch_add(1, Ordering::Relaxed) as usize % count;
        let target = if next == my { (next + 1) % count } else { next };
        if target != my {
            crate::arch::x86::smp::resched_cpu(target);
        }
    }
}

/// Enqueue a TID for deferred wake (called from IRQ context, lock-free).
/// Saturation requests an event-waiter scan without evicting queued TIDs.
pub fn deferred_wake(tid: u32) {
    for slot in &DEFERRED_WAKE_TIDS {
        // Try to claim an empty slot (0 → tid).
        if slot
            .compare_exchange(0, tid, Ordering::Release, Ordering::Relaxed)
            .is_ok()
        {
            DEFERRED_WAKE_PENDING.store(true, Ordering::Release);
            kick_remote_drain();
            return;
        }
        // If this slot already holds our TID, no-op (avoid duplicate wakes).
        if slot.load(Ordering::Relaxed) == tid {
            return;
        }
    }
    // All slots full. Do NOT clobber a queued wake — overwriting a slot would
    // silently drop some other thread's wake and leave it Blocked forever (the
    // original lost-wakeup bug). Flag the overflow instead; the next drain
    // recovers by waking every event-blocked thread, each of which re-checks its
    // wait condition on resume.
    DEFERRED_WAKE_OVERFLOW.store(true, Ordering::Release);
}

#[derive(Clone, Copy)]
enum ContextAuditKind {
    Canary,
    Checksum,
}

#[derive(Clone, Copy)]
struct ContextAuditDiag {
    kind: ContextAuditKind,
    tid: u32,
    name: [u8; 32],
    name_len: usize,
    value: u64,
    expected: u64,
    ctx: u64,
}

#[inline]
fn thread_name_len(name: &[u8; 32]) -> usize {
    name.iter().position(|&b| b == 0).unwrap_or(name.len())
}

#[inline]
fn timer_tick_reached(now: u32, target: u32) -> bool {
    now.wrapping_sub(target) < 0x8000_0000
}

#[inline]
fn timer_tick_before(a: u32, b: u32) -> bool {
    a != b && b.wrapping_sub(a) < 0x8000_0000
}

fn periodic_maintenance_due(next_tick: &AtomicU32, now: u32, interval_ticks: u32) -> bool {
    let interval_ticks = interval_ticks.max(1);
    let target = next_tick.load(Ordering::Relaxed);
    if !timer_tick_reached(now, target) {
        return false;
    }
    next_tick
        .compare_exchange(
            target,
            now.wrapping_add(interval_ticks),
            Ordering::AcqRel,
            Ordering::Relaxed,
        )
        .is_ok()
}

pub(super) fn arm_sleeper(thread: &mut Thread, wake_at: u32) {
    thread.short_timeout = run_queue::short_timeout(crate::arch::hal::timer_current_ticks(), wake_at);
    thread.wake_at_tick = Some(wake_at);
    thread.short_wait = 0;
    thread.awaits_end = false;
    note_sleeper_deadline(wake_at);
}

fn note_sleeper_deadline(wake_at: u32) {
    loop {
        if !SLEEPER_WAKE_ARMED.load(Ordering::Acquire) {
            NEXT_SLEEPER_WAKE_TICK.store(wake_at, Ordering::Relaxed);
            SLEEPER_WAKE_ARMED.store(true, Ordering::Release);
            return;
        }

        let current = NEXT_SLEEPER_WAKE_TICK.load(Ordering::Relaxed);
        if !timer_tick_before(wake_at, current) {
            return;
        }

        if NEXT_SLEEPER_WAKE_TICK
            .compare_exchange(current, wake_at, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            return;
        }
    }
}

#[inline]
fn sleeper_deadline_due(now: u32) -> bool {
    SLEEPER_WAKE_ARMED.load(Ordering::Acquire)
        && timer_tick_reached(now, NEXT_SLEEPER_WAKE_TICK.load(Ordering::Relaxed))
}

fn publish_next_sleeper_deadline(next: Option<u32>) {
    if let Some(tick) = next {
        NEXT_SLEEPER_WAKE_TICK.store(tick, Ordering::Relaxed);
        SLEEPER_WAKE_ARMED.store(true, Ordering::Release);
    } else {
        SLEEPER_WAKE_ARMED.store(false, Ordering::Release);
    }
}

// --- Tick counters ---

static TOTAL_SCHED_TICKS: AtomicU32 = AtomicU32::new(0);
static IDLE_SCHED_TICKS: AtomicU32 = AtomicU32::new(0);
static ROUND_ROBIN_COUNTER: AtomicU32 = AtomicU32::new(0);

static PER_CPU_TOTAL: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};
static PER_CPU_IDLE: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};
/// Busy ticks accumulated while the scheduler lock was contended.
static PER_CPU_CONTENDED_BUSY: [AtomicU32; MAX_CPUS] = {
    const INIT: AtomicU32 = AtomicU32::new(0);
    [INIT; MAX_CPUS]
};

/// Subset of contended ticks that interrupted userspace. Keep the
/// original mode until the owning CPU can acquire the scheduler lock.
static CONTENDED_USER: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];

/// When local timers fire together, one failed try_lock can cost a full
/// time slice. On a busy CPU poll the owner read-only for a bounded time,
/// then make at most one more atomic attempt. Never wait for our own CPU.
#[inline]
fn timer_scheduler_lock(
    cpu: usize,
) -> Option<crate::sync::spinlock::SpinlockGuard<'static, Option<Scheduler>>> {
    if let Some(guard) = SCHEDULER.try_lock() {
        return Some(guard);
    }
    if !PER_CPU_HAS_THREAD[cpu].load(Ordering::Relaxed) || SCHEDULER.is_held_by_cpu(cpu as u32) {
        return None;
    }
    for _ in 0..48 {
        if !SCHEDULER.is_locked() {
            return SCHEDULER.try_lock();
        }
        core::hint::spin_loop();
    }
    None
}

/// A CPU without work got the call to fetch some. The caller often still
/// holds the scheduler, so wait for a moment. Giving up would leave the
/// work lying until the next interrupt.
fn wake_scheduler_lock(
    cpu: usize,
) -> Option<crate::sync::spinlock::SpinlockGuard<'static, Option<Scheduler>>> {
    if let Some(guard) = SCHEDULER.try_lock() {
        return Some(guard);
    }
    if PER_CPU_HAS_THREAD[cpu].load(Ordering::Relaxed) || SCHEDULER.is_held_by_cpu(cpu as u32) {
        return None;
    }
    for _ in 0..2000 {
        if !SCHEDULER.is_locked() {
            if let Some(guard) = SCHEDULER.try_lock() {
                return Some(guard);
            }
        }
        core::hint::spin_loop();
    }
    None
}

fn note_contended(cpu: usize, user: bool) {
    if user {
        CONTENDED_USER[cpu].fetch_add(1, Ordering::Relaxed);
    }
    PER_CPU_CONTENDED_BUSY[cpu].fetch_add(1, Ordering::Relaxed);
}

fn timer_from_user(cpu: usize) -> bool {
    #[cfg(target_arch = "x86_64")]
    { TIMER_FROM_USER[cpu].load(Ordering::Relaxed) }
    #[cfg(target_arch = "aarch64")]
    { let _ = cpu; false } // User IRQs use schedule_tick_from_user_irq.
}

/// Only the owning CPU writes its counters. Both dispatch paths drain them
/// with local interrupts disabled. Avoid dirtying a shared cache line on
/// every context switch when the preceding timer tick acquired the lock.
#[inline]
fn drain_missed(cpu: usize, outgoing: Option<&mut Thread>) {
    if PER_CPU_CONTENDED_BUSY[cpu].load(Ordering::Relaxed) == 0 {
        return;
    }
    let missed = PER_CPU_CONTENDED_BUSY[cpu].swap(0, Ordering::Relaxed);
    let user = CONTENDED_USER[cpu].swap(0, Ordering::Relaxed).min(missed);
    // Clear both counters together even if no live owner remains.
    let Some(thread) = outgoing else { return };
    let system = missed - user;
    thread.cpu_ticks = thread.cpu_ticks.wrapping_add(missed);
    #[cfg(target_arch = "x86_64")]
    { thread.kernel_ticks = thread.kernel_ticks.wrapping_add(system); }
    if let Some(groups) = &thread.linux_identity.devices {
        groups.cpu.group.throttled(missed);
        if user != 0 { groups.cpuacct.group.account(true, user); }
        if system != 0 { groups.cpuacct.group.account(false, system); }
    }
}

/// True when this CPU is inside schedule_inner (either timer or voluntary path).
/// Checked by the timer handler to prevent re-entrant schedule_tick() calls.
/// Without this, a timer firing during the voluntary schedule's try_lock loop
/// nests schedule_inner → context_switch, which can corrupt saved contexts
/// and cause deadlocks when the restored thread re-enters the try_lock loop.
static PER_CPU_IN_SCHEDULER: [AtomicBool; MAX_CPUS] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; MAX_CPUS]
};

// =============================================================================
// Per-CPU name cache helpers
// =============================================================================

/// Call with the scheduler lock held. Readers take no lock, so while another
/// thread renames the running one they may see a mix of both names.
#[inline]
fn store_per_cpu_name(cpu_id: usize, name: &[u8; 32]) {
    unsafe {
        let dst = core::ptr::addr_of_mut!(PER_CPU_THREAD_NAME[cpu_id]);
        core::ptr::write_volatile(dst, *name);
    }
}

#[inline]
fn update_per_cpu_name(
    cpu_id: usize,
    name: &[u8; 32],
    abi: crate::task::abi::AbiPersonality,
    linux_rootfs: &[u8; 512],
    fd_table: &Arc<Spinlock<FdTable>>,
) {
    store_per_cpu_name(cpu_id, name);
    store_per_cpu_abi(cpu_id, abi);
    store_per_cpu_linux_rootfs(cpu_id, abi, linux_rootfs);
    publish_per_cpu_fd_table(cpu_id, fd_table);
}

/// Per-CPU pointer to the SpinLock guarding the running thread's FD table.
/// Published at every context switch (update_per_cpu_name). The pointer
/// targets the lock INSIDE the running thread's `Arc<Spinlock<FdTable>>`,
/// whose heap address is stable (slab-allocated Thread + Arc). This lets FD
/// syscalls reach their table without the global scheduler lock.
static PER_CPU_FD_TABLE_PTR: [AtomicPtr<Spinlock<FdTable>>; MAX_CPUS] = {
    const INIT: AtomicPtr<Spinlock<FdTable>> = AtomicPtr::new(core::ptr::null_mut());
    [INIT; MAX_CPUS]
};

#[inline]
fn publish_per_cpu_fd_table(cpu_id: usize, fd_table: &Arc<Spinlock<FdTable>>) {
    if cpu_id < MAX_CPUS {
        PER_CPU_FD_TABLE_PTR[cpu_id].store(Arc::as_ptr(fd_table) as *mut _, Ordering::Release);
    }
}

/// Run `f` against the current thread's FD table without taking the global
/// scheduler lock. Returns `None` only before the first context switch on this
/// CPU (pointer still null).
///
/// SAFETY model: with interrupts disabled the calling thread cannot migrate or
/// be preempted, so the per-CPU pointer still describes *this* running thread,
/// whose `Arc<Spinlock<FdTable>>` is alive (a running thread is never reaped)
/// and stably addressed. We dereference only the published lock pointer and
/// never form a `&Thread`, so there is no aliasing with the `&mut Thread` the
/// scheduler may hold on another CPU. The FD spinlock then serializes against
/// the rare by-tid paths (fork install / exit cleanup), which take it after
/// the scheduler lock — no lock-order cycle since we acquire nothing else.
pub(super) fn with_current_fd_table<R>(f: impl FnOnce(&mut FdTable) -> R) -> Option<R> {
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let cpu_id = get_cpu_id();
    let ptr = if cpu_id < MAX_CPUS {
        PER_CPU_FD_TABLE_PTR[cpu_id].load(Ordering::Acquire)
    } else {
        core::ptr::null_mut()
    };
    let result = if ptr.is_null() {
        None
    } else {
        let lock: &Spinlock<FdTable> = unsafe { &*ptr };
        let mut guard = lock.lock();
        Some(f(&mut guard))
    };
    crate::arch::hal::restore_interrupt_state(flags);
    result
}

/// Lock-free write of the per-CPU ABI cache. Called from `update_per_cpu_name`
/// at every context switch, and from `set_thread_abi` when a running thread
/// changes its own ABI before the next switch.
#[inline]
pub(super) fn store_per_cpu_abi(cpu_id: usize, abi: crate::task::abi::AbiPersonality) {
    if cpu_id < MAX_CPUS {
        PER_CPU_CURRENT_ABI[cpu_id].store(abi.event_tag(), Ordering::Relaxed);
        // Tag the cache with the thread it now describes. Callers
        // (update_per_cpu_name at a switch, set_thread_abi for the running
        // thread) have already published the new PER_CPU_CURRENT_TID, so this is
        // the correct owner. Release pairs with the validated reader's Acquire so
        // the ABI store above is visible once the tag is.
        let tid = PER_CPU_CURRENT_TID[cpu_id].load(Ordering::Relaxed);
        PER_CPU_ABI_CACHE_TID[cpu_id].store(tid, Ordering::Release);
    }
}

/// Lock-free, TID-validated read of the running thread's ABI on `cpu_id`.
///
/// Returns `Some(abi)` only when the cache is provably valid for the thread
/// currently running on the CPU: the cache tag must equal the running TID, and
/// the running TID must be stable across the read (seqlock-style re-check, so a
/// context switch mid-read is detected). Otherwise returns `None` and the caller
/// must consult the locked scheduler. This is the safe replacement for the
/// reverted unconditional `load_per_cpu_abi`.
#[allow(dead_code)]
#[inline]
pub(super) fn load_per_cpu_abi_validated(
    cpu_id: usize,
) -> Option<crate::task::abi::AbiPersonality> {
    if cpu_id >= MAX_CPUS {
        return None;
    }
    let tid1 = PER_CPU_CURRENT_TID[cpu_id].load(Ordering::Acquire);
    if tid1 == 0 {
        return None; // idle / no thread — let the slow path decide
    }
    if PER_CPU_ABI_CACHE_TID[cpu_id].load(Ordering::Acquire) != tid1 {
        return None; // cache is for a different (older) thread
    }
    let abi = crate::task::abi::AbiPersonality::from_event_tag(
        PER_CPU_CURRENT_ABI[cpu_id].load(Ordering::Relaxed),
    );
    // Re-read the running TID: a switch during the read invalidates the value.
    if PER_CPU_CURRENT_TID[cpu_id].load(Ordering::Acquire) != tid1 {
        return None;
    }
    Some(abi)
}

/// kunit: the TID-validated ABI cache must return the cached ABI only when the
/// cache tag matches the running TID, and reject (None) a stale tag — the safety
/// property the reverted unconditional read lacked. Uses an unused high CPU slot
/// so it never perturbs a live CPU's scheduler state.
#[cfg(feature = "kunit")]
pub fn kunit_abi_cache_tid_validation() -> bool {
    use crate::task::abi::AbiPersonality;
    let cpu = MAX_CPUS - 1; // unused on the few-CPU test VM
    let saved_abi = PER_CPU_CURRENT_ABI[cpu].load(Ordering::Relaxed);
    let saved_tag = PER_CPU_ABI_CACHE_TID[cpu].load(Ordering::Relaxed);
    let saved_tid = PER_CPU_CURRENT_TID[cpu].load(Ordering::Relaxed);

    // Valid cache: tag == running tid -> hit, returns the cached ABI.
    PER_CPU_CURRENT_ABI[cpu].store(AbiPersonality::LinuxX86_64.event_tag(), Ordering::Relaxed);
    PER_CPU_CURRENT_TID[cpu].store(4242, Ordering::Relaxed);
    PER_CPU_ABI_CACHE_TID[cpu].store(4242, Ordering::Release);
    let hit = load_per_cpu_abi_validated(cpu);

    // Stale cache: running tid changed but the tag did not -> miss (None).
    PER_CPU_CURRENT_TID[cpu].store(4243, Ordering::Relaxed);
    let stale = load_per_cpu_abi_validated(cpu);

    // Idle (tid 0) never hits.
    PER_CPU_CURRENT_TID[cpu].store(0, Ordering::Relaxed);
    PER_CPU_ABI_CACHE_TID[cpu].store(0, Ordering::Release);
    let idle = load_per_cpu_abi_validated(cpu);

    // Restore the slot.
    PER_CPU_CURRENT_ABI[cpu].store(saved_abi, Ordering::Relaxed);
    PER_CPU_ABI_CACHE_TID[cpu].store(saved_tag, Ordering::Release);
    PER_CPU_CURRENT_TID[cpu].store(saved_tid, Ordering::Relaxed);

    hit == Some(AbiPersonality::LinuxX86_64) && stale.is_none() && idle.is_none()
}

/// Lock-free read of the ABI personality of the thread running on `cpu_id`.
///
/// CURRENTLY UNUSED: the lock-free read in `current_thread_abi` was reverted
/// because this cache is not refreshed on every thread-on-CPU transition (it can
/// go stale and mis-dispatch). Kept as the basis for a future robust version
/// that validates the cache against the lock-free running TID before trusting
/// it. Do not wire this back into `current_thread_abi` without that validation.
#[allow(dead_code)]
#[inline]
pub(super) fn load_per_cpu_abi(cpu_id: usize) -> crate::task::abi::AbiPersonality {
    if cpu_id < MAX_CPUS {
        crate::task::abi::AbiPersonality::from_event_tag(
            PER_CPU_CURRENT_ABI[cpu_id].load(Ordering::Relaxed),
        )
    } else {
        crate::task::abi::AbiPersonality::AnyOs
    }
}

/// Lock-free write of the per-CPU Linux rootfs cache. Copies the rootfs bytes
/// only for Linux threads (the only ABI that consults it); other ABIs just zero
/// the cached length, avoiding a 512-byte copy on every native context switch.
/// Called from `update_per_cpu_name` at every switch and from
/// `set_thread_linux_rootfs` when the running thread retargets its own rootfs.
#[inline]
pub(super) fn store_per_cpu_linux_rootfs(
    cpu_id: usize,
    abi: crate::task::abi::AbiPersonality,
    rootfs: &[u8; 512],
) {
    if cpu_id >= MAX_CPUS {
        return;
    }
    let len = if abi.is_linux() {
        let n = rootfs.iter().position(|&b| b == 0).unwrap_or(512);
        unsafe {
            let dst = core::ptr::addr_of_mut!(PER_CPU_LINUX_ROOTFS[cpu_id]);
            core::ptr::write_volatile(dst, *rootfs);
        }
        n as u32
    } else {
        0
    };
    PER_CPU_LINUX_ROOTFS_LEN[cpu_id].store(len, Ordering::Relaxed);
}

/// Lock-free read of the running thread's Linux rootfs into `buf`. Returns the
/// number of bytes written (0 if the current thread has no Linux rootfs).
///
/// Used by `current_thread_linux_rootfs` as its lock-free fast path: reading
/// under disabled interrupts pins the caller to the current CPU and the
/// thread running on it, so this per-CPU value is authoritative (the
/// staleness that motivated the earlier revert only applies to lock-free
/// reads with interrupts ENABLED, where a migration could intervene).
#[inline]
pub(super) fn load_per_cpu_linux_rootfs(cpu_id: usize, buf: &mut [u8]) -> usize {
    if cpu_id >= MAX_CPUS {
        return 0;
    }
    let len = PER_CPU_LINUX_ROOTFS_LEN[cpu_id].load(Ordering::Relaxed) as usize;
    let copy_len = len.min(buf.len()).min(512);
    if copy_len == 0 {
        return 0;
    }
    unsafe {
        let src = core::ptr::addr_of!(PER_CPU_LINUX_ROOTFS[cpu_id]) as *const u8;
        core::ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), copy_len);
    }
    copy_len
}

#[inline]
fn clear_per_cpu_name(cpu_id: usize) {
    unsafe {
        let dst = core::ptr::addr_of_mut!(PER_CPU_THREAD_NAME[cpu_id]);
        core::ptr::write_volatile(dst, [0u8; 32]);
    }
}

/// Read CPU ID (always accurate, even after migration).
fn get_cpu_id() -> usize {
    let c = crate::arch::hal::cpu_id();
    if c < MAX_CPUS {
        c
    } else {
        0
    }
}

// =============================================================================
// Scheduler core
// =============================================================================

/// Per-CPU scheduling state.
struct PerCpuState {
    /// TID of the thread currently executing on this CPU, or None if idle.
    current_tid: Option<u32>,
    /// Cached index into `threads` Vec for the current thread. O(1) lookup
    /// instead of O(n) find_idx on every accessor call. Validated by TID match.
    current_idx: Option<usize>,
    /// Multi-level priority queue of ready threads assigned to this CPU.
    run_queue: RunQueue,
}

/// Mach-style scheduler with per-CPU multi-level priority queues.
pub struct Scheduler {
    /// All threads known to the scheduler (any state).
    /// Slab-allocated for pointer stability across Vec resizes.
    threads: Vec<ThreadBox>,
    tid_cache: tid_cache::TidCache,
    /// Per-CPU state: current thread + priority queue.
    per_cpu: Vec<PerCpuState>,
    /// Per-CPU idle thread TIDs. Always valid — never reaped.
    idle_tid: [u32; MAX_CPUS],
}

/// What every CPU without work does. HLT ends with the next interrupt. While
/// the computer sleeps, MWAIT reaches deeper states where the CPU has them.
pub(crate) extern "C" fn idle_thread_entry() {
    #[cfg(target_arch = "x86_64")]
    {
        use crate::arch::x86::power::idle;
        let watch = 0u64;
        let monitor = crate::arch::hal::has_mwait();
        loop {
            let state = crate::arch::x86::power::quiet::enter_idle();
            idle::begin(if monitor { state } else { 0 });
            unsafe {
                if monitor && state != 0 {
                    // ECX bit 0: any interrupt ends the wait.
                    core::arch::asm!(
                        "monitor",
                        "mov eax, {state:e}",
                        "mov ecx, 1",
                        "sti",
                        "mwait",
                        state = in(reg) state,
                        inout("rax") &watch as *const u64 as u64 => _,
                        inout("rcx") 0u64 => _,
                        in("rdx") 0u64,
                        options(nostack),
                    );
                } else {
                    core::arch::asm!("sti; hlt", options(nostack));
                }
            }
            idle::resumed();
        }
    }

    #[cfg(target_arch = "aarch64")]
    {
        loop {
            crate::arch::hal::enable_interrupts();
            crate::arch::hal::halt();
        }
    }
}

impl Scheduler {
    #[inline]
    fn has_pinned_kernel_continuation(&self, idx: usize) -> bool {
        let t = &self.threads[idx];
        let pc = t.context.get_pc();
        let sp = t.context.get_sp();
        if !(pc >= KERNEL_PC_MIN && pc < KERNEL_PC_MAX && is_stack_address(sp)) {
            return false;
        }
        if t.is_user {
            let user_start =
                crate::task::loader::user_thread_trampoline as *const () as usize as u64;
            let thread_start =
                crate::task::loader::thread_create_trampoline as *const () as usize as u64;
            let fork_start =
                crate::task::loader::fork_child_trampoline as *const () as usize as u64;
            if pc == user_start || pc == thread_start || pc == fork_start {
                return false;
            }
        }
        true
    }

    #[inline]
    fn context_saved(&self, idx: usize) -> bool {
        Self::thread_context_saved(&self.threads[idx])
    }

    fn thread_context_saved(thread: &Thread) -> bool {
        // The aligned u64 is written outside SCHEDULER by assembly using a
        // release store (x86 TSO or ARM64 dmb ishst + str). All Rust-side
        // updates hold SCHEDULER, which also keeps the context alive here.
        let flag = core::ptr::addr_of!(thread.context.save_complete);
        unsafe { AtomicU64::from_ptr(flag.cast_mut()).load(Ordering::Acquire) == 1 }
    }

    fn new() -> Self {
        let mut per_cpu = Vec::with_capacity(MAX_CPUS);
        for _ in 0..MAX_CPUS {
            per_cpu.push(PerCpuState {
                current_tid: None,
                current_idx: None,
                run_queue: RunQueue::new(),
            });
        }

        let mut sched = Scheduler {
            threads: Vec::with_capacity(128),
            tid_cache: tid_cache::TidCache::new(),
            per_cpu,
            idle_tid: [0; MAX_CPUS],
        };

        // Create only the BSP idle thread here. AP idle threads are created
        // lazily by register_ap_idle() once the CPU actually comes online.
        sched.ensure_idle_thread(0);

        sched
    }

    /// Find a thread's index in the threads Vec by TID.
    /// O(1) via hash cache with linear probing (up to 4 probes), O(n) fallback.
    #[inline]
    fn find_idx(&self, tid: u32) -> Option<usize> {
        self.tid_cache.find(&self.threads, tid, |t| t.tid)
    }

    #[inline]
    fn thread_by_tid(&self, tid: u32) -> Option<&Thread> {
        let idx = self.find_idx(tid)?;
        Some(self.threads[idx].as_ref())
    }

    #[inline]
    fn thread_by_tid_mut(&mut self, tid: u32) -> Option<&mut Thread> {
        let idx = self.find_idx(tid)?;
        Some(self.threads[idx].as_mut())
    }

    /// Get index of the current thread on the given CPU.
    /// O(1) via cached index (validated by TID match), O(n) fallback.
    /// Eliminates redundant find_idx calls in the 38+ accessor functions.
    #[inline]
    fn current_idx(&self, cpu_id: usize) -> Option<usize> {
        if cpu_id >= self.per_cpu.len() {
            return None;
        }
        let tid = self.per_cpu[cpu_id].current_tid?;
        if let Some(cached) = self.per_cpu[cpu_id].current_idx {
            if cached < self.threads.len() && self.threads[cached].tid == tid {
                return Some(cached);
            }
        }
        // Cache miss — fall back to linear scan
        self.find_idx(tid)
    }

    /// Number of online CPUs (at least 1).
    #[inline]
    fn num_cpus(&self) -> usize {
        crate::arch::hal::cpu_count().min(MAX_CPUS).max(1)
    }

    /// True if `tid` is one of the permanent per-CPU idle thread IDs.
    ///
    /// Treat this table as the source of truth in destructive paths. If the
    /// Thread metadata is damaged, `is_idle` may be false even though the TID
    /// is still reserved as an idle thread.
    #[inline]
    pub(super) fn is_idle_tid(&self, tid: u32) -> bool {
        tid != 0 && self.idle_tid.iter().any(|&idle_tid| idle_tid == tid)
    }

    /// Ensure exactly one scheduler-owned idle thread exists for `cpu_id`.
    pub(super) fn ensure_idle_thread(&mut self, cpu_id: usize) -> usize {
        let cpu_id = if cpu_id < MAX_CPUS {
            cpu_id
        } else {
            crate::serial_verbose_println!(
                "  WARN: ensure_idle_thread: invalid CPU{}; using CPU0 idle",
                cpu_id
            );
            0
        };
        // CPU indices fit in two digits. Keep this path allocation-free
        // even during idle-thread recovery under the scheduler lock.
        let mut name = *b"idle/00";
        let len = if cpu_id < 10 {
            name[5] += cpu_id as u8;
            6
        } else {
            name[5] += (cpu_id / 10) as u8;
            name[6] += (cpu_id % 10) as u8;
            7
        };
        let wanted_name = core::str::from_utf8(&name[..len]).unwrap();
        let old_tid = self.idle_tid[cpu_id];
        if old_tid != 0 {
            if let Some(idx) = self.find_idx(old_tid) {
                if self.threads[idx].is_idle && self.threads[idx].name_str() == wanted_name {
                    self.threads[idx].last_cpu = cpu_id;
                    self.threads[idx].affinity_cpu = cpu_id;
                    return idx;
                }
                crate::serial_verbose_println!(
                    "  WARN: idle_tid[{}]={} points at non-idle/corrupt thread '{}'; rebuilding",
                    cpu_id,
                    old_tid,
                    self.threads[idx].name_str()
                );
                self.idle_tid[cpu_id] = 0;
            } else {
                self.remove_from_all_queues(old_tid);
            }
        }

        for idx in 0..self.threads.len() {
            if self.threads[idx].is_idle
                && self.threads[idx].name_str() == wanted_name
                && !self
                    .idle_tid
                    .iter()
                    .enumerate()
                    .any(|(cpu, &tid)| cpu != cpu_id && tid == self.threads[idx].tid)
            {
                let tid = self.threads[idx].tid;
                self.idle_tid[cpu_id] = tid;
                self.threads[idx].last_cpu = cpu_id;
                self.threads[idx].affinity_cpu = cpu_id;
                return idx;
            }
        }

        let mut thread = match Thread::new_idle(idle_thread_entry, wanted_name) {
            Some(thread) => thread,
            None => {
                // Reusing a different CPU's idle stack would corrupt both.
                panic!("failed to allocate idle thread '{}' kernel stack", wanted_name);
            }
        };
        thread.is_idle = true;
        thread.state.set(ThreadState::Ready);
        thread.last_cpu = cpu_id;
        thread.affinity_cpu = cpu_id;

        let tid = thread.tid;
        self.idle_tid[cpu_id] = tid;
        let thread = match alloc_thread_box(thread) {
            Some(thread) => thread,
            None => {
                self.idle_tid[cpu_id] = 0;
                // Reusing a different CPU's idle stack would corrupt both.
                panic!("failed to allocate idle thread '{}' object", wanted_name);
            }
        };
        self.threads.push(thread);
        let idx = self.threads.len() - 1;

        if old_tid != 0 {
            crate::serial_verbose_println!(
                "  WARN: recreated missing idle thread CPU{} old_tid={} new_tid={}",
                cpu_id,
                old_tid,
                tid
            );
        }

        idx
    }

    /// Scan saved contexts for canary/checksum damage.
    ///
    /// This is deliberately called by deferred maintenance instead of
    /// schedule_inner: it is a full thread-list scan and only produces
    /// diagnostics, so it must not lengthen every timer context switch.
    fn audit_context_integrity_once(&self) -> Option<ContextAuditDiag> {
        use crate::task::context::CANARY_MAGIC;

        for (idx, thread) in self.threads.iter().enumerate() {
            let t = thread.as_ref();
            if t.state == ThreadState::Running || t.is_idle || !self.context_saved(idx) {
                continue;
            }

            let name = t.name;
            let name_len = thread_name_len(&name);
            let ctx = &t.context as *const _ as u64;
            if t.context.canary != CANARY_MAGIC {
                return Some(ContextAuditDiag {
                    kind: ContextAuditKind::Canary,
                    tid: t.tid,
                    name,
                    name_len,
                    value: t.context.canary,
                    expected: CANARY_MAGIC,
                    ctx,
                });
            }

            let expected = t.context.compute_checksum();
            if t.context.checksum != expected {
                return Some(ContextAuditDiag {
                    kind: ContextAuditKind::Checksum,
                    tid: t.tid,
                    name,
                    name_len,
                    value: t.context.checksum,
                    expected,
                    ctx,
                });
            }
        }

        None
    }

    /// Periodically adjust stable CPU affinities when runnable work is skewed.
    ///
    /// The actual stealing path in pick_next keeps CPUs busy quickly; this slower
    /// maintenance pass prevents wakeups from continuing to prefer an overloaded
    /// CPU. Ready victims are moved to the new queue immediately.
    fn rebalance_affinity_once(&mut self) {
        let n_cpus = self.num_cpus();
        if n_cpus <= 1 {
            return;
        }

        let mut aff_count = [0u32; MAX_CPUS];
        for t in self.threads.iter() {
            if t.is_idle || self.is_idle_tid(t.tid) {
                continue;
            }
            match t.state.get() {
                ThreadState::Ready | ThreadState::Running => {
                    let c = t.affinity_cpu;
                    if c < n_cpus {
                        aff_count[c] += 1;
                    }
                }
                _ => {}
            }
        }

        let mut busiest_cpu = 0usize;
        let mut busiest_val = 0u32;
        let mut lightest_cpu = 0usize;
        let mut lightest_val = u32::MAX;
        for cpu in 0..n_cpus {
            if aff_count[cpu] > busiest_val {
                busiest_val = aff_count[cpu];
                busiest_cpu = cpu;
            }
            if aff_count[cpu] < lightest_val {
                lightest_val = aff_count[cpu];
                lightest_cpu = cpu;
            }
        }

        if busiest_cpu == lightest_cpu || busiest_val < lightest_val + 3 {
            return;
        }

        let mut victim_idx: Option<usize> = None;
        let mut victim_pri = 128u8;
        for (idx, t) in self.threads.iter().enumerate() {
            if t.is_idle || self.is_idle_tid(t.tid) || t.critical || t.affinity_cpu != busiest_cpu {
                continue;
            }
            if t.cpu_mask & (1 << lightest_cpu) != 0 && t.state == ThreadState::Ready && t.priority <= victim_pri && !self.migration_pinned(idx) {
                victim_idx = Some(idx);
                victim_pri = t.priority;
            }
        }

        if let Some(idx) = victim_idx {
            #[cfg(target_arch = "x86_64")]
            if crate::memory::numa::node_count() > 1 {
                lightest_cpu = Self::choose_lightest(n_cpus, 0, Some(busiest_cpu), |cpu| {
                    if self.threads[idx].cpu_mask & (1 << cpu) == 0 { usize::MAX } else { aff_count[cpu] as usize }
                }, |_| false);
            }
            let tid = self.threads[idx].tid;
            let priority = self.threads[idx].priority;
            self.threads[idx].affinity_cpu = lightest_cpu;
            self.remove_from_all_queues(tid);
            self.per_cpu[lightest_cpu].run_queue.enqueue(tid, priority);
        }
    }

    /// Wake timed sleepers that have reached their deadline and republish the
    /// earliest remaining sleep deadline for future timer ticks.
    fn wake_expired_sleepers(&mut self, current_tick: u32) {
        let mut next_sleep: Option<u32> = None;
        let cpu = get_cpu_id();

        for idx in 0..self.threads.len() {
            if self.threads[idx].state != ThreadState::Blocked {
                continue;
            }

            let wake_tick = match self.threads[idx].wake_at_tick {
                Some(tick) => tick,
                None => continue,
            };

            if self.threads[idx].is_user && frost::timers_wait() {
                continue; // `freeze(0)` looks at every deadline again
            }
            if timer_tick_reached(current_tick, wake_tick) {
                let target_cpu = self.ready_cpu_for_thread(idx);
                self.threads[idx].state.set(ThreadState::Ready);
                self.threads[idx].wake_at_tick = None;
                self.adopt_affinity_if_movable(idx, target_cpu);
                if target_cpu != cpu && self.per_cpu[target_cpu].run_queue.is_empty()
                    && (!self.threads[idx].batch || !self.running_work(target_cpu))
                {
                    record_pending_kick(cpu, Some(target_cpu));
                }
                self.enqueue_wake(idx, target_cpu, true);
            } else if next_sleep
                .map(|current_next| timer_tick_before(wake_tick, current_next))
                .unwrap_or(true)
            {
                next_sleep = Some(wake_tick);
            }
        }

        publish_next_sleeper_deadline(next_sleep);
    }

    #[inline]
    fn migration_pinned(&self, idx: usize) -> bool {
        !self.context_saved(idx) || self.has_pinned_kernel_continuation(idx)
    }

    /// Ready queue depth plus the non-idle thread currently executing there.
    ///
    /// The old balancer looked only at queued work.  A CPU running a hot thread
    /// with an empty ready queue therefore looked "idle", so fork/wake placement
    /// could stack more CPU-bound work onto it while another core slept.
    #[inline]
    fn effective_cpu_load(&self, cpu: usize) -> usize {
        // All callers already bounded cpu by num_cpus().
        self.per_cpu[cpu].run_queue.total_count() + self.running_work(cpu) as usize
    }

    #[inline]
    fn running_work(&self, cpu: usize) -> bool {
        self.current_idx(cpu).is_some_and(|idx| {
            let t = &self.threads[idx];
            !t.is_idle && self.idle_tid[cpu] != t.tid && t.state == ThreadState::Running
        })
    }

    /// Whether another thread of the same core has work. Both would share it.
    #[inline]
    fn core_shared(&self, cpu: usize) -> bool {
        let mut others = core_class::siblings(cpu);
        while others != 0 {
            let other = others.trailing_zeros() as usize;
            others &= others - 1;
            if other < self.num_cpus() && self.effective_cpu_load(other) != 0 {
                return true;
            }
        }
        false
    }

    /// Keep a thread near its previous CPU (or the spawning CPU for a
    /// new thread) when loads match. Among equal CPUs one with a core of its
    /// own comes first, `shared` tells. An idle one ends the scan at once.
    fn choose_lightest(
        n: usize,
        start: usize,
        origin: Option<usize>,
        load: impl Fn(usize) -> usize,
        shared: impl Fn(usize) -> bool,
    ) -> usize {
        const SHARED: u16 = 1 << 8;
        #[cfg(target_arch = "x86_64")]
        if crate::memory::numa::node_count() > 1 {
            use crate::memory::numa;
            let source = numa::cpu_node(origin.unwrap_or_else(get_cpu_id));
            return Self::by_load_and_distance(n, start, load, |cpu| {
                let target = numa::cpu_node(cpu);
                let far = if source == target { 0 } else { u16::from(numa::distance(source, target)) };
                far + if shared(cpu) { SHARED } else { 0 }
            });
        }
        Self::by_load_and_distance(n, start, load, |cpu| if shared(cpu) { SHARED } else { 0 })
    }

    fn by_load_and_distance(
        n: usize,
        start: usize,
        load: impl Fn(usize) -> usize,
        distance: impl Fn(usize) -> u16,
    ) -> usize {
        let mut best = start;
        let mut score = (usize::MAX, u16::MAX);
        for cpu in (start..n).chain(0..start) {
            let len = load(cpu);
            if len > score.0 || (len == score.0 && score.1 == 0) {
                continue;
            }
            let candidate = (len, distance(cpu));
            if candidate < score {
                best = cpu;
                score = candidate;
                if score == (0, 0) {
                    break;
                }
            }
        }
        best
    }

    fn least_loaded_cpu(&self, origin: Option<usize>) -> usize {
        let n = self.num_cpus();
        // Keep rotating among equally loaded, equally close CPUs.
        let start = ROUND_ROBIN_COUNTER.fetch_add(1, Ordering::Relaxed) as usize % n;
        Self::choose_lightest(n, start, origin, |cpu| self.effective_cpu_load(cpu),
            |cpu| self.core_shared(cpu))
    }

    fn allowed_cpu(&self, mask: u64, origin: usize) -> usize {
        if mask == u64::MAX { return self.least_loaded_cpu(Some(origin)); }
        if mask.is_power_of_two() { return mask.trailing_zeros() as usize; }
        let n = self.num_cpus();
        Self::choose_lightest(n, origin, Some(origin), |cpu| {
            if mask & (1 << cpu) == 0 { usize::MAX } else { self.effective_cpu_load(cpu) }
        }, |cpu| self.core_shared(cpu))
    }

    /// Short bursts between sleeps indicate event-driven display work.
    /// No executable names or persistent priority changes are involved.
    fn interactive(&self, idx: usize) -> bool {
        let t = &self.threads[idx];
        t.is_user && !t.batch && t.capabilities & crate::task::capabilities::CAP_DISPLAY != 0
            && t.cpu_ticks.wrapping_sub(t.wake_cpu_ticks) <= 1
    }

    fn enqueue_wake(&mut self, idx: usize, cpu: usize, timed: bool) {
        let interactive = self.interactive(idx);
        let t = &mut self.threads[idx];
        t.wake_cpu_ticks = t.cpu_ticks;
        t.woken_at = Some(crate::arch::hal::timer_current_ticks());
        // A real event may interrupt even a short timeout.
        let eligible = interactive && (!timed || !t.short_timeout);
        self.per_cpu[cpu].run_queue.enqueue_wake(t.tid, t.priority, eligible);
    }

    /// Pick the CPU for a thread that is becoming Ready.
    ///
    /// Kernel continuations stay on their last CPU.  Normal user threads keep
    /// their affinity when it is reasonably balanced, but can move to the
    /// lightest CPU when the preferred CPU is already loaded.
    fn ready_cpu_for_thread(&self, idx: usize) -> usize {
        let n = self.num_cpus();
        if self.migration_pinned(idx) {
            return self.continuation_cpu(idx);
        }

        let preferred = if self.threads[idx].affinity_cpu < n {
            self.threads[idx].affinity_cpu
        } else {
            0
        };
        let mask = self.threads[idx].cpu_mask;
        let class = core_class::preferred(self.threads[idx].batch, self.interactive(idx)) & mask;
        if class != 0 {
            return Self::choose_lightest(n, preferred, Some(preferred), |cpu| {
                core_class::score(cpu, mask, class, self.effective_cpu_load(cpu))
            }, |cpu| self.core_shared(cpu));
        }
        if mask & (1 << preferred) == 0 {
            return self.allowed_cpu(mask, preferred);
        }
        let preferred_load = self.effective_cpu_load(preferred);
        if preferred_load == 0 {
            return preferred;
        }

        let best = self.allowed_cpu(mask, preferred);
        let best_load = self.effective_cpu_load(best);
        if best_load == 0 || best_load + 1 < preferred_load {
            best
        } else {
            preferred
        }
    }

    /// Interrupted kernel stacks stay pinned. Only the current thread at
    /// the completed user boundary can move to make room for a busy peer.
    fn user_handoff_target(&self, cpu: usize, idx: usize) -> Option<usize> {
        let t = &self.threads[idx];
        if !t.is_user || t.state != ThreadState::Running {
            return None;
        }
        if t.cpu_mask & (1 << cpu) == 0 {
            return Some(self.allowed_cpu(t.cpu_mask, cpu));
        }
        if !(98..=102).contains(&t.priority) || t.cpu_mask.is_power_of_two()
            || t.cpu_ticks.wrapping_sub(t.wake_cpu_ticks) < 8
        {
            return None;
        }
        // Ignore transient wakeups and unrelated desktop services. A
        // sleeping sibling whose continuation has just become runnable
        // should have a chance to block again before we move its peer.
        let pd = t.page_directory?;
        self.per_cpu[cpu].run_queue.find_candidate(|tid| {
            let other = &self.threads[self.find_idx(tid)?];
            (other.state == ThreadState::Ready && other.is_user
                && other.page_directory == Some(pd)
                && other.cpu_ticks.wrapping_sub(other.wake_cpu_ticks) >= 2).then_some(())
        })?;
        let dest = self.allowed_cpu(t.cpu_mask, cpu);
        (dest != cpu && self.effective_cpu_load(dest) == 0).then_some(dest)
    }

    /// Where a thread that stopped inside the kernel goes on: on the same CPU.
    /// A worker only changes its own mask and sleeps right after it, when
    /// nothing on its stack belongs to the old CPU. Then it can move.
    fn continuation_cpu(&self, idx: usize) -> usize {
        let t = &self.threads[idx];
        let cpu = if t.last_cpu < self.num_cpus() { t.last_cpu } else { 0 };
        let mask = t.cpu_mask & (u64::MAX >> (64 - self.num_cpus().clamp(1, 64)));
        if t.is_user || mask == 0 || mask & (1 << cpu) != 0 || !self.context_saved(idx) {
            return cpu;
        }
        // The same answer every time, and not the same for every worker
        let nth = t.tid % mask.count_ones();
        (0..64).filter(|c| mask & (1 << c) != 0).nth(nth as usize).unwrap_or(cpu)
    }

    /// Pick a queue for a preempted thread.  If this CPU already has other
    /// ready work, moving the outgoing thread to a genuinely lighter CPU keeps
    /// all cores busy instead of round-robining several hot threads locally.
    fn preempt_requeue_cpu(&self, current_cpu: usize, idx: usize) -> usize {
        let n = self.num_cpus();
        if current_cpu >= n || self.migration_pinned(idx) {
            return current_cpu.min(n.saturating_sub(1));
        }

        let local_backlog = self.per_cpu[current_cpu].run_queue.total_count();
        let mask = self.threads[idx].cpu_mask;
        if local_backlog == 0 && mask & (1 << current_cpu) != 0 {
            return current_cpu;
        }

        // Start on the current CPU, so an equal load cannot displace it.
        Self::choose_lightest(n, current_cpu, Some(current_cpu), |cpu| {
            if mask & (1 << cpu) == 0 { usize::MAX } else if cpu == current_cpu { local_backlog } else { self.effective_cpu_load(cpu) }
        }, |cpu| cpu != current_cpu && self.core_shared(cpu))
    }

    #[inline]
    fn adopt_affinity_if_movable(&mut self, idx: usize, cpu: usize) {
        if cpu < self.num_cpus()
            && !self.threads[idx].is_idle
            && !self.is_idle_tid(self.threads[idx].tid)
            && !self.migration_pinned(idx)
        {
            self.threads[idx].affinity_cpu = cpu;
        }
    }

    /// Add a thread to the scheduler and enqueue on the least-loaded CPU.
    /// Sets both `last_cpu` and `affinity_cpu` to the selected CPU.
    ///
    /// Accepts a pre-allocated `ThreadBox` so object-cache allocation happens
    /// **before** the caller acquires the SCHEDULER lock — preventing
    /// ALLOCATOR contention from holding SCHEDULER for 100-400 ms during
    /// fork storms (clone_pd + thousands of free_frame calls contend the
    /// ALLOCATOR lock; object allocation inside SCHEDULER would block there).
    fn add_thread(&mut self, mut thread: ThreadBox) -> u32 {
        let tid = thread.tid;
        let cpu = self.least_loaded_cpu(None);
        let pri = thread.priority;
        thread.last_cpu = cpu;
        thread.affinity_cpu = cpu;
        self.threads.push(thread);
        self.per_cpu[cpu].run_queue.enqueue(tid, pri);
        tid
    }

    /// Add a thread in Blocked state without putting it in any ready queue.
    /// Sets `affinity_cpu` to the least-loaded CPU so the first wake goes there.
    ///
    /// See [`add_thread`] — pre-allocation avoids allocator contention inside the lock.
    fn add_thread_blocked(&mut self, mut thread: ThreadBox) -> u32 {
        let tid = thread.tid;
        thread.state.set(ThreadState::Blocked);
        if let Some(i) = self.current_idx(get_cpu_id()) {
            let parent = &self.threads[i];
            if parent.is_user && (thread.is_user
                || thread.context.get_pc() == crate::task::loader::user_thread_trampoline as *const () as usize as u64
                || thread.context.get_pc() == crate::task::loader::fork_child_trampoline as *const () as usize as u64
                || thread.context.get_pc() == crate::task::loader::thread_create_trampoline as *const () as usize as u64)
            {
                thread.process_mask = parent.process_mask;
                thread.cpu_mask = if parent.abi.is_linux() { parent.cpu_mask } else { parent.process_mask };
            }
        }
        let cpu = self.allowed_cpu(thread.cpu_mask, get_cpu_id());
        thread.last_cpu = cpu;
        thread.affinity_cpu = cpu;
        self.threads.push(thread);
        tid
    }

    /// Remove a TID from ALL per-CPU ready queues.
    fn remove_from_all_queues(&mut self, tid: u32) {
        for cpu in 0..MAX_CPUS {
            self.per_cpu[cpu].run_queue.remove(tid);
        }
    }

    /// True if any CPU still appears to reference the given kernel stack.
    ///
    /// We intentionally check more than `current_tid`:
    /// - per-CPU cached stack bounds used by fault diagnostics
    /// - the active TSS/SYSCALL kernel stack pointer programmed for that CPU
    ///
    /// Crashes in the browser path strongly suggest we sometimes reap a thread
    /// after it is no longer "current" in scheduler bookkeeping but while some
    /// CPU still has stack metadata or a return path pointing at that stack.
    #[inline]
    fn stack_still_referenced_on_any_cpu(
        &self,
        tid: u32,
        stack_bottom: u64,
        stack_top: u64,
    ) -> bool {
        for cpu in 0..MAX_CPUS {
            if self.per_cpu[cpu].current_tid == Some(tid) {
                return true;
            }
            if PER_CPU_CURRENT_TID[cpu].load(Ordering::Acquire) == tid {
                return true;
            }

            let cached_bottom = PER_CPU_STACK_BOTTOM[cpu].load(Ordering::Relaxed);
            let cached_top = PER_CPU_STACK_TOP[cpu].load(Ordering::Relaxed);
            if cached_bottom == stack_bottom || cached_top == stack_top {
                return true;
            }
            if cached_top >= stack_bottom && cached_top <= stack_top {
                return true;
            }
            if cached_bottom >= stack_bottom && cached_bottom <= stack_top {
                return true;
            }

            let tss_rsp0 = crate::arch::hal::get_kernel_stack_for_cpu(cpu);
            if tss_rsp0 >= stack_bottom && tss_rsp0 <= stack_top {
                return true;
            }
        }
        false
    }

    /// Reap terminated threads whose exit code has been consumed or auto-reaped.
    ///
    /// Returns up to 32 reaped `ThreadBox` objects so the reaper can drop
    /// them **outside** the SCHEDULER lock and outside IRQ/scheduler context.
    /// Dropping `ThreadBox` runs the thread destructor and returns the object to
    /// the slab cache.
    fn reap_terminated(&mut self) -> [Option<ThreadBox>; 32] {
        let mut reaped: [Option<ThreadBox>; 32] = Default::default();
        let mut reap_count = 0usize;
        let current_tick = crate::arch::hal::timer_current_ticks();
        let mut i = 0;
        while i < self.threads.len() {
            if self.threads[i].is_idle || self.is_idle_tid(self.threads[i].tid) {
                i += 1;
                continue;
            }
            if self.threads[i].state == ThreadState::Terminated {
                // Don't reap while context_switch.asm is still saving registers
                if self.threads[i].cleanup.is_pending() || !self.context_saved(i) {
                    i += 1;
                    continue;
                }
                // Grace period for any in-flight context_switch. Once waitpid
                // consumed a user thread's status, only the conservative stack
                // reference checks below need more time before dropping it.
                // A program can end while it waits, all at once when a whole
                // tree of processes is killed. Nobody reads the status then.
                let waited_for = self.threads[i]
                    .exit_waiter_tid
                    .is_some_and(|waiter| self.find_idx(waiter).is_some());
                // Nobody reads the status of a Windows or Linux worker here. Programs
                // that start a thread for every small job would fill the kernel
                // heap with dead stacks.
                let worker = self.threads[i].pd_shared
                    && !waited_for
                    && (self.threads[i].abi.is_linux() || matches!(
                        self.threads[i].abi,
                        crate::task::abi::AbiPersonality::WindowsX86_64
                            | crate::task::abi::AbiPersonality::WindowsI386
                    ));
                let consumed = self.threads[i].exit_code.is_none()
                    || worker
                    || (self.threads[i].unwatched_helper && !waited_for);
                let min_reap_delay_ms = if consumed {
                    100
                } else if self.threads[i].is_user {
                    1_000
                } else {
                    250
                };
                let min_elapsed = self.threads[i]
                    .terminated_at_tick
                    .map(|t| current_tick.wrapping_sub(t) > min_reap_delay_ms)
                    .unwrap_or(false);
                if !min_elapsed {
                    i += 1;
                    continue;
                }
                let auto_reap_delay_ms = if self.threads[i].is_user { 5_000 } else { 200 };
                // Linux wait semantics require a dead child to remain as a
                // waitable zombie until its parent consumes the exit status.
                // Orphans and detached in-process threads have no stable owner
                // that will reap them, so do not retain their 2 MiB kernel stack
                // forever. Specific waitpid(tid) still has the grace period below.
                let parent_tid = self.threads[i].parent_tid;
                let parent_gone = parent_tid != 0 && self.find_idx(parent_tid).is_none();
                let detached_process_thread =
                    self.threads[i].pd_shared && !waited_for;
                let auto_reap = (parent_tid == 0 || parent_gone || detached_process_thread)
                    && !waited_for
                    && (!self.threads[i].retain_exit_status
                        || parent_gone
                        || detached_process_thread)
                    && self.threads[i]
                        .terminated_at_tick
                        .map(|t| current_tick.wrapping_sub(t) > auto_reap_delay_ms)
                        .unwrap_or(false);
                if consumed || auto_reap {
                    if reap_count >= reaped.len() {
                        break;
                    }
                    let tid = self.threads[i].tid;
                    let stack_bottom = self.threads[i].kernel_stack_bottom();
                    let stack_top = self.threads[i].kernel_stack_top();

                    // Be conservative: if any CPU still appears to have this
                    // stack installed or cached, keep the zombie around.
                    if self.stack_still_referenced_on_any_cpu(tid, stack_bottom, stack_top) {
                        i += 1;
                        continue;
                    }

                    self.remove_from_all_queues(tid);
                    // swap_remove RETURNS the ThreadBox — do NOT let it drop here.
                    // We collect it and drop it after releasing the SCHEDULER lock
                    // in deferred_reaper_thread.
                    let thread = self.threads.swap_remove(i);
                    #[cfg(target_arch = "x86_64")]
                    if thread.abi == crate::task::abi::AbiPersonality::WindowsX86_64 && thread.pd_shared {
                        if let Some(pd) = thread.retiring_pd.or(thread.page_directory) {
                            if let Some(leader) = self.threads.iter_mut().find(|t| {
                                t.page_directory == Some(pd) && !t.pd_shared
                                    && t.windows_generation == thread.windows_generation
                            }) {
                                leader.windows_retired_ticks.0 += thread.kernel_ticks as u64;
                                leader.windows_retired_ticks.1 +=
                                    thread.cpu_ticks.wrapping_sub(thread.kernel_ticks) as u64;
                            }
                        }
                    }
                    // Maintain current_idx caches: swap_remove moved the
                    // last element into position i.
                    let moved_from = self.threads.len();
                    if i < self.threads.len() {
                        for cpu in 0..MAX_CPUS {
                            if self.per_cpu[cpu].current_idx == Some(moved_from) {
                                self.per_cpu[cpu].current_idx = Some(i);
                            }
                        }
                    }
                    self.tid_cache.swap_removed(tid, self.threads.get(i).map(|t| t.tid), i);
                    reaped[reap_count] = Some(thread);
                    reap_count += 1;
                    // Don't increment — check swapped-in element
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        reaped
    }

    /// Local work first. A queue of pinned continuations can be the busiest
    /// one. In that case check the other CPUs for movable work as well.
    fn pick_next(&mut self, cpu_id: usize) -> Option<u32> {
        if let Some(tid) = self.pick_eligible(cpu_id) {
            return Some(tid);
        }
        let n = self.num_cpus();
        let mut busiest = cpu_id;
        let mut most = 0;
        for cpu in 0..n {
            if cpu != cpu_id {
                let count = self.per_cpu[cpu].run_queue.steal_load();
                if count > most {
                    most = count;
                    busiest = cpu;
                }
            }
        }
        if most == 0 {
            return None;
        }
        for offset in 0..n {
            let victim = (busiest + offset) % n;
            if victim != cpu_id && self.per_cpu[victim].run_queue.steal_load() != 0 {
                if let Some(tid) = self.pick_from_queue(victim, cpu_id) {
                    return Some(tid);
                }
            }
        }
        None
    }

    fn pick_eligible(&mut self, cpu: usize) -> Option<u32> {
        self.pick_from_queue(cpu, cpu)
    }

    fn pick_from_queue(&mut self, cpu: usize, dest: usize) -> Option<u32> {
        let stealing = cpu != dest;
        enum Action {
            Run,
            Move(usize, u8),
            Discard,
        }
        loop {
            let mut local_only = stealing;
            let candidate = self.per_cpu[cpu].run_queue.find_candidate(|tid| {
                let Some(idx) = self.find_idx(tid) else { return Some(Action::Discard) };
                let thread = &self.threads[idx];
                if thread.state != ThreadState::Ready {
                    return Some(Action::Discard);
                }
                // Assembly can still be writing PC and SP. Never inspect a
                // partially saved context or rotate it ahead of other work.
                if !self.context_saved(idx) {
                    // Assembly can finish saving without a new enqueue.
                    local_only = false;
                    return None;
                }
                let pinned = self.has_pinned_kernel_continuation(idx);
                if pinned {
                    let owner = self.continuation_cpu(idx);
                    if owner != cpu {
                        return Some(Action::Move(owner, thread.priority));
                    }
                    if stealing {
                        return None;
                    }
                }
                // Affinity and budget exclusions can change while queued.
                local_only = false;
                if !pinned && thread.cpu_mask & (1 << dest) == 0 {
                    if stealing { return None; }
                    return Some(Action::Move(self.allowed_cpu(thread.cpu_mask, cpu), thread.priority));
                }
                if frost::held(thread)
                    || thread.linux_identity.devices.as_ref().is_some_and(|m| m.cpu.group.throttled(0))
                {
                    return None;
                }
                // Do not race an idle owner's wake IPI for its only new
                // worker. A thief can otherwise start a whole worker pool
                // on the spawning CPU before the target gets its first tick.
                // Keep this check after pinned and affinity repairs. The
                // candidate is movable again as soon as the owner gets busy.
                if stealing && self.per_cpu[cpu].run_queue.total_count() == 1
                    && !self.running_work(cpu)
                {
                    return None;
                }
                Some(Action::Run)
            });
            let Some((priority, offset, action)) = candidate else {
                if local_only {
                    self.per_cpu[cpu].run_queue.mark_local_only();
                }
                return None;
            };
            let tid = self.per_cpu[cpu].run_queue.take_candidate(priority, offset)?;
            match action {
                Action::Run => {
                    self.per_cpu[cpu].run_queue.record_dispatch(priority);
                    return Some(tid);
                }
                Action::Move(owner, priority) => self.per_cpu[owner].run_queue.enqueue(tid, priority),
                Action::Discard => {}
            }
        }
    }

    /// Choose a replacement before marking the currently executing context
    /// unsaved. A lone runnable task should stay on its CPU across yields
    /// and timer ticks. Blocking and termination must still switch to idle.
    fn select_for_switch(
        &mut self,
        cpu: usize,
        outgoing: Option<usize>,
        corrupt: &mut Option<RejectedContext>,
        source: ScheduleSource,
    ) -> Option<usize> {
        let mut running = None;
        if let Some(idx) = outgoing.filter(|&idx| !self.threads[idx].is_idle) {
            if self.threads[idx].state == ThreadState::Ready {
                // A wake raced prepare_to_block_current() before the switch.
                // Retire that ready entry while we still own this context.
                self.remove_from_all_queues(self.threads[idx].tid);
                self.threads[idx].state.set(ThreadState::Running);
                self.threads[idx].context.save_complete = 1;
            }
            if self.threads[idx].state == ThreadState::Running {
                if frost::stops(&mut self.threads[idx], cpu, source)
                    || self.threads[idx].linux_identity.devices.as_ref().is_some_and(|m| m.cpu.group.throttled(0))
                {
                    // A throttled task must relinquish even a lone CPU.
                    // Publish it unsaved until the normal switch completes.
                    let t = &mut self.threads[idx];
                    t.context.save_complete = 0;
                    t.state.set(ThreadState::Ready);
                    t.last_cpu = cpu;
                    self.per_cpu[cpu].run_queue.enqueue(t.tid, t.priority);
                } else {
                    running = Some(idx);
                }
            } else {
                self.threads[idx].context.save_complete = 0;
            }
        }

        // Check before publishing any incoming TID, stack, TLS or FPU
        // pointer. A rejected candidate must never leave the old live stack
        // on a ready queue or resume a blocked thread in the idle identity.
        let next = loop {
            let tid = if running.is_some() {
                // Leave remote work to its local CPU and idle thieves.
                self.pick_eligible(cpu)
            } else {
                self.pick_next(cpu)
            }?;
            let idx = self.find_idx(tid)?;
            let t = &mut self.threads[idx];
            let ctx = &t.context;
            let reason = if !is_stack_address(t.kernel_stack_top()) {
                "KSTACK_BAD"
            } else if ctx.canary != crate::task::context::CANARY_MAGIC {
                "CANARY_DEAD"
            } else if ctx.checksum != ctx.compute_checksum() {
                "CHECKSUM_FAIL"
            } else if !(KERNEL_PC_MIN..KERNEL_PC_MAX).contains(&ctx.get_pc())
                || !is_stack_address(ctx.get_sp())
            {
                "RANGE_BAD"
            } else {
                break idx;
            };
            // Snapshot while the scheduler lock keeps the thread alive.
            // Serial output happens after unlocking and may race the reaper.
            *corrupt = Some(RejectedContext {
                reason,
                tid,
                address: ctx as *const CpuContext as u64,
                context: *ctx,
            });
            t.state.set(ThreadState::Terminated);
            t.exit_code = Some(139);
            t.terminated_at_tick = Some(crate::arch::hal::timer_current_ticks());
        };

        if let Some(idx) = running {
            let t = &mut self.threads[idx];
            t.context.save_complete = 0;
            t.state.set(ThreadState::Ready);
            t.last_cpu = cpu;
            // A pair of above-normal SwitchToThread callers can otherwise
            // select one another forever while their dependency stays ready.
            // Yield just this queue position. The thread retains its priority
            // for queries, timer preemption and the next ordinary wake.
            let priority = if source == ScheduleSource::PeerYield {
                t.priority.min(crate::task::abi::NORMAL_USER_PRIORITY)
            } else {
                t.priority
            };
            self.per_cpu[cpu].run_queue.enqueue(t.tid, priority);
        }
        Some(next)
    }

    /// Wake a blocked thread, enqueuing on its stable `affinity_cpu`.
    ///
    /// Returns the target CPU if a remote reschedule IPI should be sent after
    /// releasing the scheduler lock.
    fn wake_thread_inner(&mut self, tid: u32) -> Option<usize> {
        if let Some(idx) = self.find_idx(tid) {
            let t = &self.threads[idx];
            if t.worker_start.preparing() || (t.worker_start == crate::task::thread::WorkerStart::Suspended
                && !t.retirement_requested())
            {
                return None;
            }
            if self.threads[idx].state == ThreadState::Blocked {
                self.threads[idx].state.set(ThreadState::Ready);
                self.threads[idx].wake_at_tick = None;
                let target = self.ready_cpu_for_thread(idx);
                self.adopt_affinity_if_movable(idx, target);
                let current_cpu = get_cpu_id();
                // Batch workers join the same fair rotation at their current
                // priority. Wake idle CPUs promptly, but let a busy CPU reach
                // its next scheduling point without a reschedule interrupt.
                let needs_kick = (target != current_cpu || self.per_cpu[target].run_queue.is_empty())
                    && (!self.threads[idx].batch || !self.running_work(target));
                self.enqueue_wake(idx, target, false);
                #[cfg(target_arch = "aarch64")]
                if self.threads[idx].is_user
                    && !ARM64_FIRST_USER_WAKE_LOGGED.swap(true, Ordering::Relaxed)
                {
                    crate::serial_verbose_println!(
                        "[ARM64] wake tid={} '{}' target_cpu={} pc={:#x} sp={:#x} state={:?}",
                        tid,
                        self.threads[idx].name_str(),
                        target,
                        self.threads[idx].context.get_pc(),
                        self.threads[idx].context.get_sp(),
                        self.threads[idx].state,
                    );
                }
                return if needs_kick { Some(target) } else { None };
            }
        }
        None
    }

    /// Drain IRQ-deferred wakes. Fast path skips the slot scan when nothing is
    /// pending. On overflow (an IRQ wake arrived while all slots were full) the
    /// overflowing TID was deliberately NOT stored; instead the overflow flag
    /// was set, and we recover here by waking every event-blocked thread. Each
    /// re-checks its wait condition on resume (the condition-recheck contract,
    /// e.g. `ipc::anon_pipe`), so over-waking is safe and no wake is ever lost.
    fn drain_deferred_wakes(&mut self) {
        let cpu_id = get_cpu_id();
        if DEFERRED_WAKE_PENDING.load(Ordering::Acquire) {
            DEFERRED_WAKE_PENDING.swap(false, Ordering::AcqRel);
            for slot in &DEFERRED_WAKE_TIDS {
                if slot.load(Ordering::Relaxed) == 0 {
                    continue;
                }
                let tid = slot.swap(0, Ordering::Acquire);
                if tid != 0 {
                    let kick = self.wake_thread_inner(tid);
                    record_pending_kick(cpu_id, kick);
                }
            }
        }
        if DEFERRED_WAKE_OVERFLOW.load(Ordering::Acquire)
            && DEFERRED_WAKE_OVERFLOW.swap(false, Ordering::Acquire)
        {
            self.wake_all_event_blocked();
        }
        if crate::task::thread::take_end() {
            self.wake_for_end(|kick| record_pending_kick(cpu_id, kick));
        }
    }

    /// Wake the threads that wait for the end of others.
    fn wake_for_end(&mut self, mut kick: impl FnMut(Option<usize>)) {
        for idx in 0..self.threads.len() {
            let thread = &self.threads[idx];
            if thread.awaits_end && thread.state == ThreadState::Blocked && thread.wake_at_tick.is_some() {
                let tid = thread.tid;
                kick(self.wake_thread_inner(tid));
            }
        }
    }

    /// Wake every event-blocked thread (Blocked with no timer deadline). Used
    /// only as the rare deferred-wake overflow recovery. Timed sleepers
    /// (`wake_at_tick` set) are left alone — their own timer wakes them.
    fn wake_all_event_blocked(&mut self) {
        let cpu_id = get_cpu_id();
        let n = self.threads.len();
        for idx in 0..n {
            if self.threads[idx].state == ThreadState::Blocked
                && self.threads[idx].wake_at_tick.is_none()
            {
                let tid = self.threads[idx].tid;
                let kick = self.wake_thread_inner(tid);
                record_pending_kick(cpu_id, kick);
            }
        }
    }
}

/// kunit: an IRQ-deferred wake that overflows the slot array must NOT clobber a
/// queued wake (the original lost-wakeup bug) — it must set the overflow flag
/// instead so the drain's recovery path still wakes the dropped thread. Runs
/// with interrupts disabled and saves/restores the live queue so it cannot
/// perturb real pending wakes.
#[cfg(feature = "kunit")]
pub fn kunit_deferred_wake_no_clobber_on_overflow() -> bool {
    let flags = crate::arch::hal::save_and_disable_interrupts();
    let mut saved = [0u32; DEFERRED_WAKE_SLOTS];
    for (i, slot) in DEFERRED_WAKE_TIDS.iter().enumerate() {
        saved[i] = slot.load(Ordering::Relaxed);
    }
    let saved_pending = DEFERRED_WAKE_PENDING.load(Ordering::Relaxed);
    let saved_overflow = DEFERRED_WAKE_OVERFLOW.load(Ordering::Relaxed);

    // Start from an empty queue.
    for slot in &DEFERRED_WAKE_TIDS {
        slot.store(0, Ordering::Relaxed);
    }
    DEFERRED_WAKE_PENDING.store(false, Ordering::Relaxed);
    DEFERRED_WAKE_OVERFLOW.store(false, Ordering::Relaxed);

    // Fill every slot with a distinct fake TID.
    for i in 0..DEFERRED_WAKE_SLOTS {
        deferred_wake((i as u32) + 1);
    }
    let mut snap = [0u32; DEFERRED_WAKE_SLOTS];
    for (i, slot) in DEFERRED_WAKE_TIDS.iter().enumerate() {
        snap[i] = slot.load(Ordering::Relaxed);
    }
    // One more wake must overflow (all slots are full).
    deferred_wake(0xFFFF_FFFE);

    // Invariants: no queued slot was clobbered, the overflow flag is set, and
    // all 256 distinct fake TIDs are still present (none lost).
    let mut unchanged = true;
    for (i, slot) in DEFERRED_WAKE_TIDS.iter().enumerate() {
        if slot.load(Ordering::Relaxed) != snap[i] {
            unchanged = false;
        }
    }
    let overflow_set = DEFERRED_WAKE_OVERFLOW.load(Ordering::Relaxed);
    let mut all_present = true;
    for t in 1..=(DEFERRED_WAKE_SLOTS as u32) {
        if !snap.iter().any(|&v| v == t) {
            all_present = false;
        }
    }

    // Restore the live state exactly.
    for (i, slot) in DEFERRED_WAKE_TIDS.iter().enumerate() {
        slot.store(saved[i], Ordering::Relaxed);
    }
    DEFERRED_WAKE_PENDING.store(saved_pending, Ordering::Relaxed);
    DEFERRED_WAKE_OVERFLOW.store(saved_overflow, Ordering::Relaxed);
    crate::arch::hal::restore_interrupt_state(flags);

    unchanged && overflow_set && all_present
}

#[cfg(feature = "kunit")]
fn kunit_make_pinned_user_thread(
    state: ThreadState,
    last_cpu: usize,
    affinity_cpu: usize,
) -> ThreadBox {
    extern "C" fn never_run() {}

    let thread =
        Thread::new(never_run, 42, "kunit/pinned-cont").expect("kunit thread allocation failed");
    let mut thread = alloc_thread_box(thread).expect("kunit thread object allocation failed");
    thread.is_user = true;
    thread.state.set(state);
    thread.last_cpu = last_cpu;
    thread.affinity_cpu = affinity_cpu;
    let stack_top = thread.kernel_stack_top();
    thread.context.set_pc(schedule as *const () as u64);
    thread.context.set_sp(stack_top - 64);
    thread.context.save_complete = 1;
    thread.context.checksum = thread.context.compute_checksum();
    thread
}

#[cfg(feature = "kunit")]
fn kunit_make_movable_user_thread(
    state: ThreadState,
    last_cpu: usize,
    affinity_cpu: usize,
) -> ThreadBox {
    extern "C" fn never_run() {}

    let thread =
        Thread::new(never_run, 42, "kunit/movable").expect("kunit thread allocation failed");
    let mut thread = alloc_thread_box(thread).expect("kunit thread object allocation failed");
    thread.is_user = true;
    thread.state.set(state);
    thread.last_cpu = last_cpu;
    thread.affinity_cpu = affinity_cpu;
    let stack_top = thread.kernel_stack_top();
    thread
        .context
        .set_pc(crate::task::loader::user_thread_trampoline as *const () as u64);
    thread.context.set_sp(stack_top - 64);
    thread.context.save_complete = 1;
    thread.context.checksum = thread.context.compute_checksum();
    thread
}

#[cfg(feature = "kunit")]
pub fn kunit_pinned_continuation_wake_targets_last_cpu() -> bool {
    let mut sched = Scheduler::new();
    if sched.num_cpus() < 2 {
        return true;
    }

    let last_cpu = 0usize;
    let affinity_cpu = 1usize;
    let thread = kunit_make_pinned_user_thread(ThreadState::Blocked, last_cpu, affinity_cpu);
    let tid = thread.tid;
    sched.threads.push(thread);

    let _ = sched.wake_thread_inner(tid);

    let affinity_pick = sched.pick_eligible(affinity_cpu);
    let last_pick = sched.pick_eligible(last_cpu);

    affinity_pick.is_none() && last_pick == Some(tid)
}

#[cfg(feature = "kunit")]
pub fn kunit_pinned_continuation_not_stolen() -> bool {
    let mut sched = Scheduler::new();
    if sched.num_cpus() < 2 {
        return true;
    }

    let last_cpu = 0usize;
    let wrong_cpu = 1usize;
    let thread = kunit_make_pinned_user_thread(ThreadState::Ready, last_cpu, wrong_cpu);
    let tid = thread.tid;
    sched.threads.push(thread);
    sched.per_cpu[wrong_cpu].run_queue.enqueue(tid, 42);

    let stolen = sched.pick_next(last_cpu);
    let repaired_pick = sched.pick_eligible(last_cpu);
    let wrong_pick = sched.pick_eligible(wrong_cpu);

    stolen.is_none() && repaired_pick == Some(tid) && wrong_pick.is_none()
}

#[cfg(feature = "kunit")]
pub fn kunit_steal_only_surplus_work() -> bool {
    let mut sched = Scheduler::new();
    // Use two private slots directly. Early boot may still report only
    // the BSP when these tests run. No live AP is needed.

    let first = kunit_make_movable_user_thread(ThreadState::Ready, 0, 0);
    let first_tid = first.tid;
    sched.threads.push(first);
    sched.per_cpu[0].run_queue.enqueue(first_tid, 42);
    if sched.pick_from_queue(0, 1).is_some() {
        return false;
    }

    // The failed steal must not cache this movable queue as pinned.
    // Once the owner has a running task the same entry is surplus.
    let running = kunit_make_movable_user_thread(ThreadState::Running, 0, 0);
    let tid = running.tid;
    sched.threads.push(running);
    sched.per_cpu[0].current_tid = Some(tid);
    sched.per_cpu[0].current_idx = sched.find_idx(tid);
    if sched.pick_from_queue(0, 1) != Some(first_tid) {
        return false;
    }

    sched.per_cpu[0].current_tid = None;
    sched.per_cpu[0].current_idx = None;
    let second = kunit_make_movable_user_thread(ThreadState::Ready, 0, 0);
    let second_tid = second.tid;
    sched.threads.push(second);
    sched.per_cpu[0].run_queue.enqueue(first_tid, 42);
    sched.per_cpu[0].run_queue.enqueue(second_tid, 42);
    sched.pick_from_queue(0, 1) == Some(first_tid)
        && sched.pick_from_queue(0, 1).is_none()
        && sched.pick_eligible(0) == Some(second_tid)
}

#[cfg(feature = "kunit")]
pub fn kunit_least_loaded_counts_running_thread() -> bool {
    let mut sched = Scheduler::new();
    if sched.num_cpus() < 2 {
        return true;
    }

    let running = kunit_make_movable_user_thread(ThreadState::Running, 0, 0);
    let tid = running.tid;
    sched.threads.push(running);
    sched.per_cpu[0].current_tid = Some(tid);
    sched.per_cpu[0].current_idx = sched.find_idx(tid);

    sched.least_loaded_cpu(None) != 0
}

#[cfg(feature = "kunit")]
pub fn kunit_preempt_requeue_uses_lighter_cpu() -> bool {
    let mut sched = Scheduler::new();
    if sched.num_cpus() < 2 {
        return true;
    }

    let running = kunit_make_movable_user_thread(ThreadState::Running, 0, 0);
    let running_idx = sched.threads.len();
    sched.threads.push(running);

    let queued = kunit_make_movable_user_thread(ThreadState::Ready, 0, 0);
    let queued_tid = queued.tid;
    sched.threads.push(queued);
    sched.per_cpu[0].run_queue.enqueue(queued_tid, 42);

    sched.preempt_requeue_cpu(0, running_idx) != 0
}

#[cfg(feature = "kunit")]
fn kunit_count_tid_in_runqueues(sched: &Scheduler, tid: u32) -> usize {
    let mut count = 0usize;
    for cpu in 0..sched.num_cpus() {
        count += sched.per_cpu[cpu].run_queue.count_tid(tid);
    }
    count
}

#[cfg(feature = "kunit")]
pub fn kunit_runqueue_state_invariants_hold() -> bool {
    let mut sched = Scheduler::new();

    let ready = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let ready_tid = ready.tid;
    sched.threads.push(ready);
    let _ = sched.wake_thread_inner(ready_tid);

    let blocked = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let blocked_tid = blocked.tid;
    sched.threads.push(blocked);

    let running = kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
    let running_tid = running.tid;
    sched.threads.push(running);

    let terminated = kunit_make_pinned_user_thread(ThreadState::Terminated, 0, 0);
    let terminated_tid = terminated.tid;
    sched.threads.push(terminated);

    kunit_count_tid_in_runqueues(&sched, ready_tid) == 1
        && kunit_count_tid_in_runqueues(&sched, blocked_tid) == 0
        && kunit_count_tid_in_runqueues(&sched, running_tid) == 0
        && kunit_count_tid_in_runqueues(&sched, terminated_tid) == 0
}

#[cfg(feature = "kunit")]
pub fn kunit_batch_wake_policy() -> bool {
    for (batch, busy) in [(true, true), (true, false), (false, true)] {
        let mut sched = Scheduler::new();
        let running = kunit_make_pinned_user_thread(ThreadState::Running, 0, 0);
        let running_tid = running.tid;
        if !busy {
            sched.idle_tid[0] = running_tid;
        }
        sched.threads.push(running);
        sched.per_cpu[0].current_tid = Some(running_tid);
        sched.per_cpu[0].current_idx = sched.find_idx(running_tid);
        let mut worker = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
        worker.batch = batch;
        let tid = worker.tid;
        sched.threads.push(worker);
        let kick = sched.wake_thread_inner(tid);
        if kick.is_some() != (!batch || !busy)
            || kunit_count_tid_in_runqueues(&sched, tid) != 1
        {
            return false;
        }
    }
    true
}

#[cfg(feature = "kunit")]
pub fn kunit_wake_thread_does_not_duplicate_ready_tid() -> bool {
    let mut sched = Scheduler::new();

    let thread = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let tid = thread.tid;
    sched.threads.push(thread);

    let _ = sched.wake_thread_inner(tid);
    let _ = sched.wake_thread_inner(tid);

    kunit_count_tid_in_runqueues(&sched, tid) == 1
        && sched
            .find_idx(tid)
            .map(|idx| sched.threads[idx].state == ThreadState::Ready)
            .unwrap_or(false)
}

#[cfg(feature = "kunit")]
pub fn kunit_save_incomplete_thread_is_not_picked() -> bool {
    let mut sched = Scheduler::new();

    let mut thread = kunit_make_pinned_user_thread(ThreadState::Ready, 0, 0);
    thread.context.save_complete = 0;
    let tid = thread.tid;
    sched.threads.push(thread);
    sched.per_cpu[0].run_queue.enqueue(tid, 42);

    let picked = sched.pick_eligible(0);

    picked.is_none()
        && kunit_count_tid_in_runqueues(&sched, tid) == 1
        && sched
            .find_idx(tid)
            .map(|idx| sched.threads[idx].state == ThreadState::Ready)
            .unwrap_or(false)
}

#[cfg(feature = "kunit")]
pub fn kunit_reaper_keeps_referenced_kernel_stack() -> bool {
    let mut sched = Scheduler::new();
    let current_tick = crate::arch::hal::timer_current_ticks();

    let mut thread = kunit_make_pinned_user_thread(ThreadState::Terminated, 0, 0);
    thread.exit_code = None;
    thread.terminated_at_tick = Some(current_tick.wrapping_sub(2_000));
    thread.context.save_complete = 1;

    let tid = thread.tid;
    let stack_bottom = thread.kernel_stack_bottom();
    let stack_top = thread.kernel_stack_top();
    sched.threads.push(thread);

    let old_bottom = PER_CPU_STACK_BOTTOM[0].swap(stack_bottom, Ordering::SeqCst);
    let old_top = PER_CPU_STACK_TOP[0].swap(stack_top, Ordering::SeqCst);

    let reaped = sched.reap_terminated();
    let still_present = sched.find_idx(tid).is_some();
    let any_reaped = reaped.iter().any(|slot| slot.is_some());

    PER_CPU_STACK_BOTTOM[0].store(old_bottom, Ordering::SeqCst);
    PER_CPU_STACK_TOP[0].store(old_top, Ordering::SeqCst);

    still_present && !any_reaped
}

/// An ended helper goes at once although its parent lives, other children stay.
#[cfg(feature = "kunit")]
pub fn kunit_reaper_frees_unwatched_helper() -> bool {
    let mut sched = Scheduler::new();
    let current_tick = crate::arch::hal::timer_current_ticks();
    let parent = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let mut children = [0; 2];
    for (i, tid) in children.iter_mut().enumerate() {
        let mut child = kunit_make_pinned_user_thread(ThreadState::Terminated, 0, 0);
        child.exit_code = Some(0);
        child.parent_tid = parent.tid;
        child.unwatched_helper = i == 1;
        child.terminated_at_tick = Some(current_tick.wrapping_sub(500));
        child.context.save_complete = 1;
        *tid = child.tid;
        sched.threads.push(child);
    }
    sched.threads.push(parent);
    let reaped = sched.reap_terminated();
    reaped.iter().flatten().count() == 1
        && sched.find_idx(children[0]).is_some()
        && sched.find_idx(children[1]).is_none()
}

/// A helper started by a worker thread ends with the process, not the thread.
#[cfg(feature = "kunit")]
pub fn kunit_helper_outlives_worker() -> bool {
    let mut sched = Scheduler::new();
    let mut leader = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let mut worker = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let mut helper = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let pd = crate::memory::address::PhysAddr::new(0x12_3000);
    leader.page_directory = Some(pd);
    worker.page_directory = Some(pd);
    worker.pd_shared = true;
    helper.page_directory = Some(crate::memory::address::PhysAddr::new(0x45_6000));
    helper.parent_tid = worker.tid;
    let (leader_tid, worker_tid, helper_tid) = (leader.tid, worker.tid, helper.tid);
    for thread in [leader, worker, helper] {
        sched.threads.push(thread);
    }
    sched.adopt_helper(helper_tid);
    let alive = |s: &Scheduler| {
        s.find_idx(helper_tid).is_some_and(|i| s.threads[i].state != ThreadState::Terminated)
    };
    let (Some(leader), Some(worker)) = (sched.find_idx(leader_tid), sched.find_idx(worker_tid)) else {
        return false;
    };
    sched.terminate_children(worker, 1);
    let survives = alive(&sched);
    sched.terminate_children(leader, 2);
    let ends = !alive(&sched);
    // The page directories are made up; nothing may free them.
    for thread in sched.threads.iter_mut() {
        thread.page_directory = None;
        thread.retiring_pd = None;
    }
    survives && ends
}

/// The status of a program stays for a living waiter only.
#[cfg(feature = "kunit")]
pub fn kunit_reaper_ignores_ended_waiter() -> bool {
    let mut sched = Scheduler::new();
    let current_tick = crate::arch::hal::timer_current_ticks();
    let waiter = kunit_make_pinned_user_thread(ThreadState::Blocked, 0, 0);
    let mut thread = kunit_make_pinned_user_thread(ThreadState::Terminated, 0, 0);
    thread.exit_code = Some(9);
    thread.exit_waiter_tid = Some(waiter.tid);
    thread.terminated_at_tick = Some(current_tick.wrapping_sub(6_000));
    thread.context.save_complete = 1;
    let (tid, waiter_tid) = (thread.tid, waiter.tid);
    sched.threads.push(waiter);
    sched.threads.push(thread);

    let first = sched.reap_terminated();
    let kept = first.iter().all(|slot| slot.is_none()) && sched.find_idx(tid).is_some();
    let Some(idx) = sched.find_idx(waiter_tid) else { return false };
    let ended = sched.threads.swap_remove(idx);
    sched.tid_cache.swap_removed(waiter_tid, sched.threads.get(idx).map(|t| t.tid), idx);
    drop(ended);
    let second = sched.reap_terminated();
    kept && second.iter().flatten().count() == 1 && sched.find_idx(tid).is_none()
}

#[cfg(feature = "kunit")]
pub fn kunit_reaper_keeps_atomic_current_tid() -> bool {
    let mut sched = Scheduler::new();
    let current_tick = crate::arch::hal::timer_current_ticks();

    let mut thread = kunit_make_pinned_user_thread(ThreadState::Terminated, 0, 0);
    thread.exit_code = None;
    thread.terminated_at_tick = Some(current_tick.wrapping_sub(2_000));
    thread.context.save_complete = 1;

    let tid = thread.tid;
    sched.threads.push(thread);

    let old_current = PER_CPU_CURRENT_TID[0].swap(tid, Ordering::SeqCst);

    let reaped = sched.reap_terminated();
    let still_present = sched.find_idx(tid).is_some();
    let any_reaped = reaped.iter().any(|slot| slot.is_some());

    PER_CPU_CURRENT_TID[0].store(old_current, Ordering::SeqCst);

    still_present && !any_reaped
}

// =============================================================================
// Public API — Init
// =============================================================================

/// Initialize the global scheduler.
pub fn init() {
    #[cfg(all(target_arch = "x86_64", not(test)))]
    core_class::detect(0);
    let mut sched = SCHEDULER.lock();
    *sched = Some(Scheduler::new());
    if let Some(s) = sched.as_mut() {
        for (cpu, queued) in s.per_cpu.iter_mut().zip(&PER_CPU_QUEUED) {
            cpu.run_queue.publish(queued);
        }
        let idx = s.ensure_idle_thread(0);
        let idle_tid = s.idle_tid[0];
        s.per_cpu[0].current_tid = Some(idle_tid);
        s.per_cpu[0].current_idx = Some(idx);
        s.threads[idx].state.set(ThreadState::Running);
    }
    crate::serial_verbose_println!(
        "[OK] Mach scheduler initialized ({} priority levels, {} CPUs max, lazy FPU)",
        NUM_PRIORITIES,
        MAX_CPUS,
    );
}

// =============================================================================
// Public API — Tick counters
// =============================================================================

pub fn total_sched_ticks() -> u32 {
    TOTAL_SCHED_TICKS.load(Ordering::Relaxed)
}
pub fn idle_sched_ticks() -> u32 {
    IDLE_SCHED_TICKS.load(Ordering::Relaxed)
}

pub fn per_cpu_total_ticks(cpu: usize) -> u32 {
    if cpu < MAX_CPUS {
        PER_CPU_TOTAL[cpu].load(Ordering::Relaxed)
    } else {
        0
    }
}

pub fn per_cpu_idle_ticks(cpu: usize) -> u32 {
    if cpu < MAX_CPUS {
        PER_CPU_IDLE[cpu].load(Ordering::Relaxed)
    } else {
        0
    }
}

// =============================================================================
// Scheduling
// =============================================================================

/// Called from the timer interrupt for preemptive scheduling.
/// Returns false (and does nothing) if this CPU is already inside schedule_inner,
/// preventing re-entrant scheduling that causes context corruption and deadlocks.
pub fn schedule_tick() -> bool {
    let cpu_id = crate::arch::hal::cpu_id();
    if cpu_id >= MAX_CPUS {
        TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    if PER_CPU_IN_SCHEDULER[cpu_id].load(Ordering::Acquire) {
        // Already in scheduler — just count the tick for timekeeping accuracy
        TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
        PER_CPU_TOTAL[cpu_id].fetch_add(1, Ordering::Relaxed);
        if !PER_CPU_HAS_THREAD[cpu_id].load(Ordering::Relaxed) {
            IDLE_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
            PER_CPU_IDLE[cpu_id].fetch_add(1, Ordering::Relaxed);
        } else {
            note_contended(cpu_id, timer_from_user(cpu_id));
        }
        return false;
    }
    schedule_inner(ScheduleSource::Timer);
    true
}

/// Eight CPUs, two on each core: load decides, then a core of its own, and
/// only then the place where the search starts.
#[cfg(feature = "kunit")]
pub fn kunit_whole_cores_first() -> bool {
    let pick = |load: [usize; 8], start: usize| {
        Scheduler::choose_lightest(8, start, Some(0), |c| load[c], |c| load[c ^ 1] != 0)
    };
    pick([0; 8], 3) == 3
        && pick([1, 0, 0, 0, 0, 0, 0, 0], 1) == 2
        && pick([1, 0, 1, 0, 1, 0, 0, 0], 0) == 6
        && pick([1, 0, 1, 0, 1, 0, 1, 0], 0) == 1
        && pick([1, 1, 1, 1, 1, 1, 2, 0], 0) == 7
        && pick([2, 2, 1, 0, 2, 2, 2, 2], 4) == 3
}

/// Time that an idle CPU has spent between two timer interrupts.
#[cfg(target_arch = "x86_64")]
pub(crate) fn account_idle(cpu: usize, ticks: u32) {
    for count in [&TOTAL_SCHED_TICKS, &IDLE_SCHED_TICKS, &PER_CPU_TOTAL[cpu], &PER_CPU_IDLE[cpu]] {
        count.fetch_add(ticks, Ordering::Relaxed);
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn cpu_idle(cpu: usize) -> bool {
    !PER_CPU_HAS_THREAD[cpu].load(Ordering::Relaxed)
}

/// A remote wakeup requests a scheduling decision, not a CPU time sample.
/// Only an idle CPU waits for the scheduler lock, and only briefly.
#[cfg(target_arch = "x86_64")]
pub(crate) fn schedule_from_ipi() {
    let cpu = crate::arch::hal::cpu_id();
    if cpu < MAX_CPUS && !PER_CPU_IN_SCHEDULER[cpu].load(Ordering::Acquire) {
        schedule_inner(ScheduleSource::Ipi);
    }
}

#[cfg(target_arch = "aarch64")]
fn save_user_irq_context(thread: &mut Thread, frame_ptr: *mut ExceptionFrame) {
    let frame = unsafe { &*frame_ptr };
    thread.context.x = frame.x;
    thread.context.sp = frame_ptr as u64;
    thread.context.pc = arm64_resume_from_exception as usize as u64;
    thread.context.pstate = frame.spsr_el1;
    thread.context.ttbr0 = crate::arch::hal::current_page_table();
    thread.context.tpidr = frame.tpidr_el0;
    thread.context.x[30] = arm64_resume_from_exception as usize as u64;
    thread.context.save_complete = 1;
    thread.context.canary = crate::task::context::CANARY_MAGIC;
    thread.context.checksum = thread.context.compute_checksum();
}

/// ARM64 timer preemption for EL0 threads.
///
/// The interrupted user register state lives in the exception frame on the
/// current kernel stack, so we must preserve that frame and resume it later via
/// `arm64_resume_from_exception` instead of saving the live EL1 scheduler stack
/// into the thread's CpuContext.
#[cfg(target_arch = "aarch64")]
pub fn schedule_tick_from_user_irq(frame_ptr: *mut ExceptionFrame) {
    let cpu_id = crate::arch::hal::cpu_id();
    if cpu_id >= MAX_CPUS {
        TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if PER_CPU_IN_SCHEDULER[cpu_id].load(Ordering::Acquire) {
        TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
        PER_CPU_TOTAL[cpu_id].fetch_add(1, Ordering::Relaxed);
        if !PER_CPU_HAS_THREAD[cpu_id].load(Ordering::Relaxed) {
            IDLE_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
            PER_CPU_IDLE[cpu_id].fetch_add(1, Ordering::Relaxed);
        } else {
            note_contended(cpu_id, true);
        }
        return;
    }

    PER_CPU_IN_SCHEDULER[cpu_id].store(true, Ordering::Release);

    TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
    PER_CPU_TOTAL[cpu_id].fetch_add(1, Ordering::Relaxed);

    let mut guard = match timer_scheduler_lock(cpu_id) {
        Some(s) => s,
        None => {
            if !PER_CPU_HAS_THREAD[cpu_id].load(Ordering::Relaxed) {
                IDLE_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
                PER_CPU_IDLE[cpu_id].fetch_add(1, Ordering::Relaxed);
            } else {
                note_contended(cpu_id, true);
            }
            PER_CPU_IN_SCHEDULER[cpu_id].store(false, Ordering::Release);
            return;
        }
    };

    let mut switch_info: Option<(
        *mut CpuContext,
        *const CpuContext,
        *mut u8,
        *const u8,
        u32,
        u32,
    )> = None;
    {
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => {
                PER_CPU_IN_SCHEDULER[cpu_id].store(false, Ordering::Release);
                return;
            }
        };

        sched.drain_deferred_wakes();

        let current_tick = crate::arch::hal::timer_current_ticks();
        if sleeper_deadline_due(current_tick) {
            sched.wake_expired_sleepers(current_tick);
        }

        let idle_idx = sched.ensure_idle_thread(cpu_id);
        let idle_tid = sched.idle_tid[cpu_id];
        let outgoing_tid = sched.per_cpu[cpu_id].current_tid;
        let outgoing_idx = outgoing_tid.and_then(|t| sched.find_idx(t));
        let outgoing_is_idle = outgoing_tid == Some(idle_tid);

        drain_missed(cpu_id, outgoing_idx.filter(|_| !outgoing_is_idle)
            .map(|idx| sched.threads[idx].as_mut()));

        if outgoing_is_idle {
            IDLE_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
            PER_CPU_IDLE[cpu_id].fetch_add(1, Ordering::Relaxed);
        } else if let Some(idx) = outgoing_idx {
            if sched.threads[idx].state == ThreadState::Running {
                sched.threads[idx].cpu_ticks = sched.threads[idx].cpu_ticks.wrapping_add(1);
                if let Some(groups) = &sched.threads[idx].linux_identity.devices {
                    groups.cpu.group.throttled(1);
                    groups.cpuacct.group.account(true, 1);
                }
                save_user_irq_context(&mut sched.threads[idx], frame_ptr);
                sched.threads[idx].state.set(ThreadState::Ready);
                sched.threads[idx].last_cpu = cpu_id;
                let pri = sched.threads[idx].priority;
                let target_cpu = sched.preempt_requeue_cpu(cpu_id, idx);
                sched.adopt_affinity_if_movable(idx, target_cpu);
                sched.per_cpu[target_cpu]
                    .run_queue
                    .enqueue(outgoing_tid.unwrap_or(0), pri);
            }
        }

        if let Some(next_tid) = sched.pick_next(cpu_id) {
            if next_tid == outgoing_tid.unwrap_or(0) {
                if let Some(idx) = sched.find_idx(next_tid) {
                    sched.threads[idx].state.set(ThreadState::Running);
                    sched.per_cpu[cpu_id].current_tid = Some(next_tid);
                    sched.per_cpu[cpu_id].current_idx = Some(idx);
                    PER_CPU_HAS_THREAD[cpu_id].store(true, Ordering::Relaxed);
                    PER_CPU_CURRENT_TID[cpu_id].store(next_tid, Ordering::Relaxed);
                    PER_CPU_IS_USER[cpu_id].store(sched.threads[idx].is_user, Ordering::Relaxed);
                    update_per_cpu_name(
                        cpu_id,
                        &sched.threads[idx].name,
                        sched.threads[idx].abi,
                        &sched.threads[idx].linux_rootfs,
                        &sched.threads[idx].fd_table,
                    );
                    let kstack_top = sched.threads[idx].kernel_stack_top();
                    crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, kstack_top);
                    PER_CPU_STACK_BOTTOM[cpu_id]
                        .store(sched.threads[idx].kernel_stack_bottom(), Ordering::Relaxed);
                    PER_CPU_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);
                    PER_CPU_FPU_PTR[cpu_id].store(
                        sched.threads[idx].fpu_state.data.as_ptr() as u64,
                        Ordering::Relaxed,
                    );
                }
            } else if let Some(next_idx) = sched.find_idx(next_tid) {
                let kstack_top = sched.threads[next_idx].kernel_stack_top();
                let kstack_bottom = sched.threads[next_idx].kernel_stack_bottom();
                sched.per_cpu[cpu_id].current_tid = Some(next_tid);
                sched.per_cpu[cpu_id].current_idx = Some(next_idx);
                sched.threads[next_idx].state.set(ThreadState::Running);
                sched.threads[next_idx].last_cpu = cpu_id;
                sched.adopt_affinity_if_movable(next_idx, cpu_id);
                PER_CPU_HAS_THREAD[cpu_id]
                    .store(!sched.threads[next_idx].is_idle, Ordering::Relaxed);
                PER_CPU_CURRENT_TID[cpu_id].store(next_tid, Ordering::Relaxed);
                PER_CPU_IS_USER[cpu_id].store(sched.threads[next_idx].is_user, Ordering::Relaxed);
                update_per_cpu_name(
                    cpu_id,
                    &sched.threads[next_idx].name,
                    sched.threads[next_idx].abi,
                    &sched.threads[next_idx].linux_rootfs,
                    &sched.threads[next_idx].fd_table,
                );
                crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, kstack_top);
                PER_CPU_STACK_BOTTOM[cpu_id].store(kstack_bottom, Ordering::Relaxed);
                PER_CPU_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);
                PER_CPU_FPU_PTR[cpu_id].store(
                    sched.threads[next_idx].fpu_state.data.as_ptr() as u64,
                    Ordering::Relaxed,
                );

                let old_ctx = unsafe { &mut SCRATCH_CTX[cpu_id] as *mut CpuContext };
                let old_fpu = if let Some(idx) = outgoing_idx {
                    sched.threads[idx].fpu_state.data.as_mut_ptr()
                } else {
                    unsafe { SCRATCH_FPU[cpu_id].0.as_mut_ptr() }
                };
                let new_ctx = &sched.threads[next_idx].context as *const CpuContext;
                let new_fpu = sched.threads[next_idx].fpu_state.data.as_ptr();
                switch_info = Some((
                    old_ctx,
                    new_ctx,
                    old_fpu,
                    new_fpu,
                    outgoing_tid.unwrap_or(idle_tid),
                    next_tid,
                ));
            }
        } else {
            let idle_kstack_top = sched.threads[idle_idx].kernel_stack_top();
            sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
            sched.per_cpu[cpu_id].current_idx = Some(idle_idx);
            sched.threads[idle_idx].state.set(ThreadState::Running);
            PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
            PER_CPU_IS_USER[cpu_id].store(false, Ordering::Relaxed);
            PER_CPU_CURRENT_TID[cpu_id].store(idle_tid, Ordering::Relaxed);
            update_per_cpu_name(
                cpu_id,
                &sched.threads[idle_idx].name,
                sched.threads[idle_idx].abi,
                &sched.threads[idle_idx].linux_rootfs,
                &sched.threads[idle_idx].fd_table,
            );
            crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, idle_kstack_top);
            PER_CPU_STACK_BOTTOM[cpu_id].store(
                sched.threads[idle_idx].kernel_stack_bottom(),
                Ordering::Relaxed,
            );
            PER_CPU_STACK_TOP[cpu_id].store(idle_kstack_top, Ordering::Relaxed);
            PER_CPU_FPU_PTR[cpu_id].store(
                sched.threads[idle_idx].fpu_state.data.as_ptr() as u64,
                Ordering::Relaxed,
            );

            if outgoing_tid != Some(idle_tid) {
                let old_ctx = unsafe { &mut SCRATCH_CTX[cpu_id] as *mut CpuContext };
                let idle_ctx = &sched.threads[idle_idx].context as *const CpuContext;
                let old_fpu = if let Some(idx) = outgoing_idx {
                    sched.threads[idx].fpu_state.data.as_mut_ptr()
                } else {
                    unsafe { SCRATCH_FPU[cpu_id].0.as_mut_ptr() }
                };
                let new_fpu = sched.threads[idle_idx].fpu_state.data.as_ptr();
                switch_info = Some((
                    old_ctx,
                    idle_ctx,
                    old_fpu,
                    new_fpu,
                    outgoing_tid.unwrap_or(idle_tid),
                    idle_tid,
                ));
            }
        }
        affinity::publish(cpu_id, sched.current_idx(cpu_id).map(|i| &*sched.threads[i]));
        thread_config::publish_driver_thread(cpu_id, sched.current_idx(cpu_id).map(|i| &*sched.threads[i]));
    }

    guard.release_no_irq_restore();

    // Deliver deferred-wake reschedule IPIs now that the lock is dropped
    // (still IRQs-off, so get_cpu_id() is stable). Sending while holding the
    // lock would make the target's schedule_tick try_lock fail and drop the kick.
    flush_pending_kicks(get_cpu_id());

    if let Some((old_ctx, new_ctx, old_fpu, _new_fpu, outgoing_tid, _next_tid)) = switch_info {
        let fpu_owner = PER_CPU_FPU_OWNER[cpu_id].load(Ordering::Relaxed);
        if fpu_owner != 0 && fpu_owner == outgoing_tid {
            crate::arch::hal::fpu_save_switch(old_fpu);
            PER_CPU_FPU_OWNER[cpu_id].store(0, Ordering::Relaxed);
        }
        crate::arch::hal::fpu_set_trap();
        #[cfg(target_arch = "x86_64")]
        {
            // Lazy PCID invalidation: another CPU unmapped pages in this
            // address space while it was off-CPU here. Flush before the
            // no-flush CR3 load lets stale entries back in.
            let page_table = unsafe { (*new_ctx).get_page_table() };
            crate::task::debug::watch::switch(cpu_id, outgoing_tid, page_table);
            if crate::arch::x86::smp::pcid_take_pending_flush(cpu_id, page_table) {
                crate::arch::x86::smp::pcid_flush_local(page_table);
            }
        }
        PER_CPU_IN_SCHEDULER[cpu_id].store(false, Ordering::Release);
        unsafe {
            crate::task::context::context_switch(old_ctx, new_ctx);
        }
    }

    PER_CPU_IN_SCHEDULER[cpu_id].store(false, Ordering::Release);
}

/// Voluntary yield: reschedule without incrementing CPU accounting counters.
pub fn schedule() {
    schedule_inner(ScheduleSource::Voluntary);
}

/// Report the actual handoff from this voluntary scheduling decision.
/// Timer preemption before or after it must not affect the result.
///
/// Programs that wait in a loop call this many thousand times a second, mostly
/// while nobody else wants this CPU. Then the lock is not needed: such a yield
/// only looks at the own queue. A CPU number that is outdated because the
/// thread moved does no harm, the loop asks again.
pub(crate) fn yield_to_ready() -> bool {
    let cpu = get_cpu_id();
    if cpu < MAX_CPUS && nothing_to_yield_to(&PER_CPU_QUEUED[cpu], crate::arch::hal::timer_current_ticks()) {
        return false;
    }
    schedule_inner(ScheduleSource::PeerYield)
}

fn nothing_to_yield_to(queued: &AtomicU32, now: u32) -> bool {
    queued.load(Ordering::Acquire) == 0
        && !DEFERRED_WAKE_PENDING.load(Ordering::Acquire)
        && !sleeper_deadline_due(now)
}

fn pd_still_referenced(sched: &Scheduler, pd: crate::memory::address::PhysAddr) -> bool {
    sched.threads.iter().enumerate().any(|(idx, thread)| {
        // Even a sleeping sibling owns the PD until its last kernel
        // continuation has returned and it detaches under SCHEDULER.
        thread.page_directory == Some(pd)
            || (thread.retiring_pd == Some(pd)
                && (thread.state != ThreadState::Terminated
                    || !sched.context_saved(idx)
                    || sched.per_cpu.iter().any(|cpu| cpu.current_tid == Some(thread.tid))
                    || PER_CPU_CURRENT_TID.iter().any(|tid| tid.load(Ordering::Acquire) == thread.tid)))
    })
}

fn drain_deferred_scheduler_work() {
    let pds = DEFERRED_PD_DESTROY.lock().drain();
    // After the list was taken: what a program left comes before its address
    // space here, and a new process may get the same one.
    crate::syscall::windows::release_remains();
    for (pd, tid) in pds {
        // exit_group can run on a worker while the leader is still executing
        // on another CPU. The scheduler publishes the next TID before the
        // assembly switch loads CR3 and publishes save_complete.
        let active = {
            let guard = SCHEDULER.lock();
            guard.as_ref().is_none_or(|sched| pd_still_referenced(sched, pd))
        };
        if active {
            DEFERRED_PD_DESTROY.lock().push(pd, tid);
            deferred::handled();
            continue;
        }
        // VMA and swap records are keyed by this physical address. Remove
        // them before the allocator can hand the same frame to a new process.
        crate::memory::vma::destroy_process(pd);
        crate::memory::virtual_mem::destroy_user_page_directory(pd);
        deferred::handled();
    }

    // Only this reaper drops terminated thread records. Process bounded
    // batches outside SCHEDULER, while the records still own their FD tables.
    if let Some(mut drain) = crate::task::cleanup::Drain::begin() {
        while !drain.done() {
            let batch = {
                let mut guard = SCHEDULER.lock();
                let Some(sched) = guard.as_mut() else { return };
                let cpus = &sched.per_cpu;
                drain.take_ready_batch(
                    &mut sched.threads,
                    |t| (t.tid, &mut t.cleanup),
                    |t| Scheduler::thread_context_saved(t)
                        && !cpus.iter().any(|cpu| cpu.current_tid == Some(t.tid))
                        && !PER_CPU_CURRENT_TID.iter().any(|tid| tid.load(Ordering::Acquire) == t.tid),
                )
            };
            for (tid, work) in batch.into_iter().flatten() {
                process_deferred_thread_cleanup(tid, work);
            }
        }
    }
}

fn reap_terminated_threads() {
    let reaped = {
        let mut guard = SCHEDULER.lock();
        match guard.as_mut() {
            Some(sched) => sched.reap_terminated(),
            None => return,
        }
    };
    drop(reaped);
}

fn run_deferred_scheduler_maintenance() {
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u32;
    let now = crate::arch::hal::timer_current_ticks();
    let audit_due = periodic_maintenance_due(&NEXT_CONTEXT_AUDIT_TICK, now, (hz / 10).max(1));
    let rebalance_due = periodic_maintenance_due(&NEXT_REBALANCE_TICK, now, hz);

    if !audit_due && !rebalance_due {
        return;
    }

    let audit_diag = {
        let mut guard = SCHEDULER.lock();
        let sched = match guard.as_mut() {
            Some(sched) => sched,
            None => return,
        };

        let audit_diag = if audit_due {
            sched.audit_context_integrity_once()
        } else {
            None
        };

        if rebalance_due {
            sched.rebalance_affinity_once();
        }

        audit_diag
    };

    #[cfg(target_arch = "x86_64")]
    if rebalance_due {
        crate::arch::x86::power::idle::report();
    }

    if let Some(diag) = audit_diag {
        let name = core::str::from_utf8(&diag.name[..diag.name_len]).unwrap_or("???");
        match diag.kind {
            ContextAuditKind::Canary => {
                crate::serial_verbose_println!(
                    "!CANARY DEAD: TID={} '{}' canary={:#018x} expect={:#018x} ctx={:#x}",
                    diag.tid,
                    name,
                    diag.value,
                    diag.expected,
                    diag.ctx,
                );
            }
            ContextAuditKind::Checksum => {
                crate::serial_verbose_println!(
                    "!CHECKSUM FAIL: TID={} '{}' chk={:#018x} expect={:#018x} ctx={:#x}",
                    diag.tid,
                    name,
                    diag.value,
                    diag.expected,
                    diag.ctx,
                );
            }
        }
    }
}

pub extern "C" fn deferred_reaper_thread() {
    crate::serial_verbose_println!("  deferred_reaper started");
    loop {
        let hz = crate::arch::hal::timer_frequency_hz().max(1) as u32;
        let sleep_ticks = (hz / 100).max(1);
        let wake_at = crate::arch::hal::timer_current_ticks().wrapping_add(sleep_ticks);
        sleep_until(wake_at);
        crate::net::tcp::check_retransmissions();
        drain_deferred_scheduler_work();
        run_deferred_scheduler_maintenance();
        reap_terminated_threads();
    }
}

struct RejectedContext {
    reason: &'static str,
    tid: u32,
    address: u64,
    context: CpuContext,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScheduleSource {
    Affinity,
    PeerYield,
    Voluntary,
    Timer,
    #[cfg(target_arch = "x86_64")]
    Ipi,
}

fn schedule_inner(source: ScheduleSource) -> bool {
    let from_irq = !matches!(
        source,
        ScheduleSource::Voluntary | ScheduleSource::PeerYield | ScheduleSource::Affinity
    );
    let from_timer = source == ScheduleSource::Timer;
    // Read CPU ID and set in-scheduler flag atomically w.r.t. timer interrupts.
    // Inside an IRQ handler IF is already 0.
    // For voluntary calls, we MUST briefly disable interrupts to
    // prevent a timer from firing between get_cpu_id() and the flag store.
    // Without this, the timer can preempt, migrate the thread to CPU B, and
    // the thread resumes setting PER_CPU_IN_SCHEDULER[A] (stale) — permanently
    // blocking scheduling on CPU A.
    let saved_flags: u64;
    if !from_irq {
        saved_flags = crate::arch::hal::save_and_disable_interrupts();
    } else {
        saved_flags = 0; // unused — IF already 0 in timer path
    }

    let cpu_id_early = get_cpu_id();
    if cpu_id_early >= MAX_CPUS {
        if from_timer {
            TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
        } else if !from_irq {
            crate::arch::hal::restore_interrupt_state(saved_flags);
        }
        return false;
    }

    // Mark this CPU as inside the scheduler to prevent timer nesting.
    PER_CPU_IN_SCHEDULER[cpu_id_early].store(true, Ordering::Release);

    // IMPORTANT: Do NOT restore interrupts here for the voluntary path!
    // Re-enabling interrupts before the scheduler lock is acquired creates a
    // race window where a timer IRQ can preempt this CPU and migrate the
    // current thread to a different CPU — while it's still executing on its
    // original kernel stack.  The new CPU's PERCPU.kernel_rsp gets updated to
    // this stack, and a subsequent SYSCALL on that CPU would load the same
    // kernel stack, causing two threads to share one stack → corruption.
    // Interrupts stay disabled until the lock is held (the spin loop below
    // is safe: the lock holder is on a *different* CPU and doesn't need our
    // timer to release it).

    // Tick counters (timer path only)
    if from_timer {
        TOTAL_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
        PER_CPU_TOTAL[cpu_id_early].fetch_add(1, Ordering::Relaxed);
    }

    // Fast generation check only; MSR-based telemetry is sampled below on timer ticks.
    crate::arch::hal::sync_cpu_power_profile_on_current_cpu();
    if from_timer {
        crate::arch::hal::sample_cpu_frequency_on_current_cpu_if_due();
    }

    // Lock acquisition: try_lock for IRQs (non-blocking), spin for voluntary
    crate::sched_diag::set(
        cpu_id_early,
        if from_irq {
            crate::sched_diag::PHASE_SCHEDULE_TIMER
        } else {
            crate::sched_diag::PHASE_SCHEDULE_VOLUNTARY
        },
    );
    let mut guard = if from_irq {
        let attempt = if from_timer {
            timer_scheduler_lock(cpu_id_early)
        } else {
            wake_scheduler_lock(cpu_id_early)
        };
        match attempt {
            Some(s) => s,
            None => {
                rescue::passed(cpu_id_early, true);
                if from_timer {
                    if !PER_CPU_HAS_THREAD[cpu_id_early].load(Ordering::Relaxed) {
                        IDLE_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
                        PER_CPU_IDLE[cpu_id_early].fetch_add(1, Ordering::Relaxed);
                    } else {
                        note_contended(cpu_id_early, timer_from_user(cpu_id_early));
                    }
                }
                PER_CPU_IN_SCHEDULER[cpu_id_early].store(false, Ordering::Release);
                return false;
            }
        }
    } else {
        // Voluntary schedule: keep interrupts disabled until the scheduler
        // lock is held. This frame is live while the outgoing thread may
        // already be marked blocked with an unsaved context; allowing an IRQ
        // here can reuse the same kernel stack and corrupt saved registers.
        // IF is already clear. The lock's read-only polling path preserves
        // that state and avoids an atomic write on each failed attempt.
        SCHEDULER.lock()
    };

    // Interrupts stayed disabled throughout lock acquisition.
    let cpu_id = cpu_id_early;
    // Extract context switch parameters under the lock
    let switched_to_ready;
    let switch_info: Option<(
        *mut CpuContext,
        *const CpuContext,
        *mut u8,
        *const u8,
        u32,
        u32,
    )>;
    let mut corrupt_diag = None;
    {
        let sched = match guard.as_mut() {
            Some(s) => s,
            None => {
                guard.release_no_irq_restore();
                PER_CPU_IN_SCHEDULER[cpu_id].store(false, Ordering::Release);
                if !from_irq {
                    crate::arch::hal::restore_interrupt_state(saved_flags);
                }
                return false;
            }
        };

        rescue::passed(cpu_id, false);
        // Before this pass queues new work: that has not waited yet.
        if from_timer && cpu_id == 0 {
            sched.rescue();
        }
        // Drain deferred wakes (IRQ handlers store TIDs here lock-free).
        // Fast path: skip the 256-slot scan when no wakes are pending.
        sched.drain_deferred_wakes();

        let current_tick = crate::arch::hal::timer_current_ticks();
        if sleeper_deadline_due(current_tick) {
            sched.wake_expired_sleepers(current_tick);
        }

        // --- Cache commonly-used indices (eliminates 10+ redundant find_idx calls) ---
        let idle_idx = sched.ensure_idle_thread(cpu_id);
        let idle_tid = sched.idle_tid[cpu_id];
        let outgoing_tid = sched.per_cpu[cpu_id].current_tid;
        let outgoing_is_idle = outgoing_tid == Some(idle_tid);
        let outgoing_idx = if outgoing_is_idle {
            Some(idle_idx)
        } else {
            sched.current_idx(cpu_id)
        };

        // Drain contended-busy ticks
        drain_missed(cpu_id, outgoing_idx.filter(|_| !outgoing_is_idle)
            .map(|idx| sched.threads[idx].as_mut()));

        // CPU tick accounting
        if from_timer {
            if outgoing_is_idle {
                IDLE_SCHED_TICKS.fetch_add(1, Ordering::Relaxed);
                PER_CPU_IDLE[cpu_id].fetch_add(1, Ordering::Relaxed);
            } else if let Some(idx) = outgoing_idx {
                if sched.threads[idx].state == ThreadState::Running {
                    sched.threads[idx].cpu_ticks = sched.threads[idx].cpu_ticks.wrapping_add(1);
                    let user = timer_from_user(cpu_id);
                    if let Some(groups) = &sched.threads[idx].linux_identity.devices {
                        groups.cpu.group.throttled(1);
                        groups.cpuacct.group.account(user, 1);
                    }
                    #[cfg(target_arch = "x86_64")]
                    if !user {
                        sched.threads[idx].kernel_ticks = sched.threads[idx].kernel_ticks.wrapping_add(1);
                    }
                }
            }
        }

        // Only a completed syscall/IRQ can hand its continuation to
        // another core. Assembly publishes save_complete after saving
        // the stack and FPU. The destination owns the continuation.
        let mut selecting = outgoing_idx;
        if source == ScheduleSource::Affinity {
            if let Some(idx) = outgoing_idx {
                if let Some(dest) = sched.user_handoff_target(cpu_id, idx) {
                    selecting = None;
                    let t = &mut sched.threads[idx];
                    t.last_cpu = dest;
                    t.affinity_cpu = dest;
                    t.context.save_complete = 0;
                    t.state.set(ThreadState::Ready);
                    sched.per_cpu[dest].run_queue.enqueue(t.tid, t.priority);
                    record_pending_kick(cpu_id, Some(dest));
                }
            }
        }
        let next_idx = sched.select_for_switch(cpu_id, selecting, &mut corrupt_diag, source);
        switch_info = if let Some(next_idx) = next_idx {
            let next_tid = sched.threads[next_idx].tid;
            let kstack_top = sched.threads[next_idx].kernel_stack_top();
            let kstack_bottom = sched.threads[next_idx].kernel_stack_bottom();

            // Commit: update per-CPU state
            sched.per_cpu[cpu_id].current_tid = Some(next_tid);
            sched.per_cpu[cpu_id].current_idx = Some(next_idx);
            sched.threads[next_idx].state.set(ThreadState::Running);
            sched.threads[next_idx].frozen = false;
            sched.threads[next_idx].woken_at = None;
            if outgoing_is_idle {
                let starts = &mut sched.threads[next_idx].idle_starts;
                *starts = starts.wrapping_add(1);
            }
            sched.threads[next_idx].last_cpu = cpu_id;
            sched.adopt_affinity_if_movable(next_idx, cpu_id);

            #[cfg(target_arch = "x86_64")]
            crate::arch::x86::power::quiet::busy(cpu_id);
            #[cfg(target_arch = "x86_64")]
            if outgoing_is_idle {
                // Perhaps no timer ran while all processors were idle.
                crate::syscall::windows::processor::refresh_shared_data();
            }
            PER_CPU_HAS_THREAD[cpu_id].store(true, Ordering::Relaxed);
            PER_CPU_CURRENT_TID[cpu_id].store(next_tid, Ordering::Relaxed);
            PER_CPU_IS_USER[cpu_id]
                .store(sched.threads[next_idx].is_user, Ordering::Relaxed);
            update_per_cpu_name(
                cpu_id,
                &sched.threads[next_idx].name,
                sched.threads[next_idx].abi,
                &sched.threads[next_idx].linux_rootfs,
                &sched.threads[next_idx].fd_table,
            );

            // Update TSS.RSP0 and SYSCALL kernel RSP
            crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, kstack_top);
            PER_CPU_STACK_BOTTOM[cpu_id].store(kstack_bottom, Ordering::Relaxed);
            PER_CPU_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);

            // Store FPU pointer for lazy #NM handler
            PER_CPU_FPU_PTR[cpu_id].store(
                sched.threads[next_idx].fpu_state.data.as_ptr() as u64,
                Ordering::Relaxed,
            );

            if outgoing_tid == Some(next_tid) {
                // Same thread — no switch needed
                sched.threads[next_idx].context.save_complete = 1;
                None
            } else if let Some(prev_idx) = outgoing_idx {
                #[cfg(target_arch = "aarch64")]
                if sched.threads[next_idx].is_user
                    && !ARM64_FIRST_USER_SWITCH_LOGGED.swap(true, Ordering::Relaxed)
                {
                    crate::serial_verbose_println!(
                        "[ARM64] switch {}:{} -> {}:{} pc={:#x} sp={:#x} ttbr0={:#x}",
                        sched.threads[prev_idx].tid,
                        sched.threads[prev_idx].name_str(),
                        sched.threads[next_idx].tid,
                        sched.threads[next_idx].name_str(),
                        sched.threads[next_idx].context.get_pc(),
                        sched.threads[next_idx].context.get_sp(),
                        sched.threads[next_idx].context.get_page_table(),
                    );
                }
                // Use cached outgoing_idx (same thread, avoids redundant find_idx)
                let prev_tid = outgoing_tid.unwrap_or(0);
                let old_ctx = &mut sched.threads[prev_idx].context as *mut CpuContext;
                let new_ctx = &sched.threads[next_idx].context as *const CpuContext;
                let old_fpu = sched.threads[prev_idx].fpu_state.data.as_mut_ptr();
                let new_fpu = sched.threads[next_idx].fpu_state.data.as_ptr();
                Some((old_ctx, new_ctx, old_fpu, new_fpu, prev_tid, next_tid))
            } else {
                #[cfg(target_arch = "aarch64")]
                if sched.threads[next_idx].is_user
                    && !ARM64_FIRST_USER_SWITCH_LOGGED.swap(true, Ordering::Relaxed)
                {
                    crate::serial_verbose_println!(
                        "[ARM64] switch idle/scratch -> {}:{} pc={:#x} sp={:#x} ttbr0={:#x}",
                        sched.threads[next_idx].tid,
                        sched.threads[next_idx].name_str(),
                        sched.threads[next_idx].context.get_pc(),
                        sched.threads[next_idx].context.get_sp(),
                        sched.threads[next_idx].context.get_page_table(),
                    );
                }
                let new_ctx = &sched.threads[next_idx].context as *const CpuContext;
                let new_fpu = sched.threads[next_idx].fpu_state.data.as_ptr();
                if outgoing_tid.is_some() && !outgoing_is_idle {
                    crate::serial_verbose_println!(
                        "!REAPED-CURRENT: CPU{} tid={} -> {} while ready work exists",
                        cpu_id,
                        outgoing_tid.unwrap_or(0),
                        next_tid,
                    );
                    let scratch_ctx =
                        unsafe { &mut SCRATCH_CTX[cpu_id] as *mut CpuContext };
                    let scratch_fpu = unsafe { SCRATCH_FPU[cpu_id].0.as_mut_ptr() };
                    Some((
                        scratch_ctx,
                        new_ctx,
                        scratch_fpu,
                        new_fpu,
                        idle_tid,
                        next_tid,
                    ))
                } else {
                    // No previous non-idle thread: switch from the idle context.
                    let old_ctx = &mut sched.threads[idle_idx].context as *mut CpuContext;
                    let old_fpu = sched.threads[idle_idx].fpu_state.data.as_mut_ptr();
                    Some((old_ctx, new_ctx, old_fpu, new_fpu, idle_tid, next_tid))
                }
            }
        } else {
            // No suitable replacement. A running thread can keep the CPU.
            // NOTE: Do NOT increment IDLE_SCHED_TICKS here — the per-tick
            // accounting at lines 812-824 above already counted this tick
            // as idle (if current==idle) or busy (if current was Running).
            // Double-counting idle ticks causes idle > total, making the
            // Activity Monitor show 0% CPU load permanently.

            // If current thread is no longer runnable, switch to idle
            if let Some(current_tid) = outgoing_tid {
                if let Some(idx) = outgoing_idx {
                    if sched.threads[idx].state != ThreadState::Running {
                        sched.threads[idx].context.save_complete = 0;
                        sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
                        sched.per_cpu[cpu_id].current_idx = Some(idle_idx);
                        sched.threads[idle_idx].state.set(ThreadState::Running);
                        PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
                        PER_CPU_IS_USER[cpu_id].store(false, Ordering::Relaxed);
                        PER_CPU_CURRENT_TID[cpu_id].store(idle_tid, Ordering::Relaxed);
                        update_per_cpu_name(
                            cpu_id,
                            &sched.threads[idle_idx].name,
                            sched.threads[idle_idx].abi,
                            &sched.threads[idle_idx].linux_rootfs,
                            &sched.threads[idle_idx].fd_table,
                        );
                        let idle_kstack_top = sched.threads[idle_idx].kernel_stack_top();
                        crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, idle_kstack_top);
                        PER_CPU_STACK_BOTTOM[cpu_id].store(
                            sched.threads[idle_idx].kernel_stack_bottom(),
                            Ordering::Relaxed,
                        );
                        PER_CPU_STACK_TOP[cpu_id].store(idle_kstack_top, Ordering::Relaxed);
                        PER_CPU_FPU_PTR[cpu_id].store(
                            sched.threads[idle_idx].fpu_state.data.as_ptr() as u64,
                            Ordering::Relaxed,
                        );
                        let old_ctx = &mut sched.threads[idx].context as *mut CpuContext;
                        let idle_ctx = &sched.threads[idle_idx].context as *const CpuContext;
                        let old_fpu = sched.threads[idx].fpu_state.data.as_mut_ptr();
                        let new_fpu = sched.threads[idle_idx].fpu_state.data.as_ptr();
                        Some((old_ctx, idle_ctx, old_fpu, new_fpu, current_tid, idle_tid))
                    } else {
                        if !sched.threads[idx].is_idle {
                            sched.threads[idx].context.save_complete = 1;
                        }
                        None
                    }
                } else {
                    // Current thread reaped — MUST context_switch to idle.
                    crate::serial_verbose_println!(
                        "!REAPED-CURRENT: CPU{} tid={} → idle, switching via scratch ctx",
                        cpu_id,
                        current_tid,
                    );
                    sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
                    sched.per_cpu[cpu_id].current_idx = Some(idle_idx);
                    PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
                    PER_CPU_IS_USER[cpu_id].store(false, Ordering::Relaxed);
                    PER_CPU_CURRENT_TID[cpu_id].store(idle_tid, Ordering::Relaxed);
                    update_per_cpu_name(
                        cpu_id,
                        &sched.threads[idle_idx].name,
                        sched.threads[idle_idx].abi,
                        &sched.threads[idle_idx].linux_rootfs,
                        &sched.threads[idle_idx].fd_table,
                    );
                    let idle_kstack_top = sched.threads[idle_idx].kernel_stack_top();
                    crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, idle_kstack_top);
                    PER_CPU_STACK_BOTTOM[cpu_id].store(
                        sched.threads[idle_idx].kernel_stack_bottom(),
                        Ordering::Relaxed,
                    );
                    PER_CPU_STACK_TOP[cpu_id].store(idle_kstack_top, Ordering::Relaxed);
                    PER_CPU_FPU_PTR[cpu_id].store(
                        sched.threads[idle_idx].fpu_state.data.as_ptr() as u64,
                        Ordering::Relaxed,
                    );
                    let scratch_ctx = unsafe { &mut SCRATCH_CTX[cpu_id] as *mut CpuContext };
                    let idle_ctx = &sched.threads[idle_idx].context as *const CpuContext;
                    let scratch_fpu = unsafe { SCRATCH_FPU[cpu_id].0.as_mut_ptr() };
                    let new_fpu = sched.threads[idle_idx].fpu_state.data.as_ptr();
                    Some((
                        scratch_ctx,
                        idle_ctx,
                        scratch_fpu,
                        new_fpu,
                        idle_tid,
                        idle_tid,
                    ))
                }
            } else {
                sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
                sched.per_cpu[cpu_id].current_idx = Some(idle_idx);
                PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
                let idle_kstack_top = sched.threads[idle_idx].kernel_stack_top();
                crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, idle_kstack_top);
                None
            }
        };
        switched_to_ready = switch_info.is_some_and(|(_, _, _, _, prev, next)| {
            next != idle_tid && next != prev
        });
        if switch_info.is_some() || source == ScheduleSource::Affinity {
            affinity::publish(cpu_id, sched.current_idx(cpu_id).map(|i| &*sched.threads[i]));
            thread_config::publish_driver_thread(cpu_id, sched.current_idx(cpu_id).map(|i| &*sched.threads[i]));
        }
        // At most one balance check per 32 timer ticks per CPU. Never
        // migrate an in-progress kernel continuation on a timer tick.
        #[cfg(target_arch = "x86_64")]
        if from_timer && PER_CPU_TOTAL[cpu_id].load(Ordering::Relaxed) % 32 == 0
            && !sched.per_cpu[cpu_id].run_queue.is_empty()
            && sched.current_idx(cpu_id).and_then(|i| sched.user_handoff_target(cpu_id, i)).is_some()
        {
            affinity::request_balance(cpu_id);
        }
        #[cfg(target_arch = "x86_64")]
        if switch_info.is_some() {
            let bit = 1u64 << cpu_id;
            let requested = sched.per_cpu[cpu_id].current_idx
                .is_some_and(|i| sched.threads[i].retirement_requested());
            if requested {
                RETIRE_USER_CPUS.fetch_or(bit, Ordering::Release);
            } else if RETIRE_USER_CPUS.load(Ordering::Relaxed) & bit != 0 {
                RETIRE_USER_CPUS.fetch_and(!bit, Ordering::Release);
            }
        }
    } // sched borrow ends here

    // Snapshot incoming TLS before releasing SCHEDULER. The outgoing CPU
    // must not reacquire that lock twice while running with interrupts off
    // and a context that assembly has not saved yet.
    #[cfg(target_arch = "x86_64")]
    let (fs_base, gs_base, compat_fs, i386_tls, domain) = if switch_info.is_some() {
        let sched = guard.as_ref().unwrap();
        sched.current_idx(cpu_id).map_or((0, 0, false, false, 0), |idx| {
            let thread = &sched.threads[idx];
            (thread.linux_fs_base, thread.user_gs_base,
             thread.abi == crate::task::abi::AbiPersonality::WindowsI386,
             thread.abi == crate::task::abi::AbiPersonality::LinuxI386,
             thread.page_directory.map_or(0, |pd| crate::arch::x86::speculation::domain(
                 thread.uid,
                 !thread.limits.process.is_none() || thread.linux_identity.filters.is_some(),
                 pd.as_u64(),
             )))
        })
    } else {
        (0, 0, false, false, 0)
    };

    // Release lock WITHOUT restoring IF — keeps interrupts disabled through context_switch
    guard.release_no_irq_restore();

    // Deliver deferred-wake reschedule IPIs now that the lock is dropped
    // (still IRQs-off, so get_cpu_id() is stable). Sending while holding the
    // lock would make the target's schedule_tick try_lock fail and drop the kick.
    flush_pending_kicks(get_cpu_id());

    // Verbose diagnostics AFTER lock released (serial I/O is slow, ~3ms/char at 115200)
    if let Some(rejected) = corrupt_diag {
        unsafe {
            let ctx = &rejected.context;
            crate::serial_verbose_println!(
                "!{}: TID={} ctx={:#x} canary={:#018x} chk={:#018x} expect={:#018x}",
                rejected.reason,
                rejected.tid,
                rejected.address,
                ctx.canary,
                ctx.checksum,
                ctx.compute_checksum(),
            );
            let p = ctx as *const CpuContext as *const u64;
            #[cfg(target_arch = "x86_64")]
            {
                let names = [
                    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "r8 ", "r9 ", "r10", "r11",
                    "r12", "r13", "r14", "r15", "rsp", "rip", "rfl", "cr3", "sav", "can", "chk",
                ];
                for i in 0..22 {
                    crate::serial_verbose_println!(
                        "  [{}] {} = {:#018x}",
                        i * 8,
                        names[i],
                        *p.add(i)
                    );
                }
            }
            #[cfg(target_arch = "aarch64")]
            {
                // Dump x0-x30 + sp + pc + pstate + ttbr0 + tpidr + sav + can + chk
                for i in 0..31 {
                    crate::serial_verbose_println!("  [{}] x{} = {:#018x}", i * 8, i, *p.add(i));
                }
                let names = ["sp ", "pc ", "pst", "tt0", "tpi", "sav", "can", "chk"];
                for i in 0..8 {
                    crate::serial_verbose_println!(
                        "  [{}] {} = {:#018x}",
                        (31 + i) * 8,
                        names[i],
                        *p.add(31 + i)
                    );
                }
            }
        }
    }

    // Context switch with lock released, interrupts still disabled
    if let Some((old_ctx, new_ctx, old_fpu, _new_fpu, outgoing_tid, _next_tid)) = switch_info {
        // --- Lazy FPU: save outgoing thread's state if this CPU owns it ---
        let fpu_owner = PER_CPU_FPU_OWNER[cpu_id].load(Ordering::Relaxed);
        if fpu_owner != 0 && fpu_owner == outgoing_tid {
            crate::arch::hal::fpu_save_switch(old_fpu);
            PER_CPU_FPU_OWNER[cpu_id].store(0, Ordering::Relaxed);
        }

        // Set FPU trap — next FPU/SSE instruction triggers lazy restore
        crate::arch::hal::fpu_set_trap();

        #[cfg(target_arch = "x86_64")]
        unsafe {
            // Compatibility mode also requires a usable FS selector. A previous
            // 64-bit process may have left FS null on this CPU.
            if compat_fs {
                core::arch::asm!("mov fs, ax", in("ax") 0x23u16, options(nostack, preserves_flags));
            }
            if i386_tls {
                crate::arch::x86::gdt::install_user_tls(cpu_id, gs_base as u32);
            } else {
                crate::arch::x86::gdt::restore_kernel_gdt(cpu_id);
            }
            crate::arch::x86::speculation::enter(cpu_id, domain);
            crate::arch::x86::power::wrmsr(0xC000_0100, fs_base);
            // The ring-3 return SWAPGS restores the incoming thread's TEB
            // or i386 TLS from KERNEL_GS_BASE.
            crate::arch::x86::power::wrmsr(0xC000_0102, gs_base);
        }

        #[cfg(target_arch = "x86_64")]
        {
            // Lazy PCID invalidation: another CPU unmapped pages in this
            // address space while it was off-CPU here. Flush before the
            // no-flush CR3 load lets stale entries back in.
            let page_table = unsafe { (*new_ctx).get_page_table() };
            crate::task::debug::watch::switch(cpu_id, outgoing_tid, page_table);
            if crate::arch::x86::smp::pcid_take_pending_flush(cpu_id, page_table) {
                crate::arch::x86::smp::pcid_flush_local(page_table);
            }
        }
        // Clear in-scheduler flag BEFORE context_switch. Interrupts are disabled
        // (release_no_irq_restore kept IF=0), so no timer can fire between the
        // clear and the switch. This is CRITICAL because if the new thread is
        // starting for the first time (RIP = entry point, not inside schedule_inner),
        // it will never reach the post-switch cleanup code below.
        PER_CPU_IN_SCHEDULER[cpu_id].store(false, Ordering::Release);

        unsafe {
            crate::task::context::context_switch(old_ctx, new_ctx);
        }
    }

    // Also clear after context_switch for the no-switch path (switch_info was None).
    // After context_switch we may be on a different CPU, so re-read cpu_id.
    let cpu_id_exit = get_cpu_id();
    if cpu_id_exit < MAX_CPUS {
        PER_CPU_IN_SCHEDULER[cpu_id_exit].store(false, Ordering::Release);
    }

    // Voluntary scheduling must preserve the caller's IRQ state.
    //
    // SYSCALL clears IF on entry, but `syscall_fast_entry` re-enables IRQs
    // before calling the Rust dispatcher. If a user/LXE syscall blocks in
    // `sleep_until()` or yields during IO contention, returning here with IF
    // still cleared leaves the rest of that syscall running non-preemptibly.
    // Heavy IO then starves timer IRQs, AHCI completions, watchdog output, and
    // the compositor. The live user return frame is already safe for nested IRQs:
    // normal syscall handling runs with IRQs enabled on the same kernel stack.
    //
    // Timer and IPI scheduling enter from an IRQ frame and must let the
    // interrupt epilogue restore the original IF state.
    if !from_irq {
        crate::arch::hal::restore_interrupt_state(saved_flags);
    }
    switched_to_ready
}

// =============================================================================
// Entry points
// =============================================================================

/// Enter the scheduler loop (called from kernel_main, becomes BSP idle thread).
pub fn run() -> ! {
    {
        let guard = SCHEDULER.lock();
        if let Some(sched) = guard.as_ref() {
            let idle_tid = sched.idle_tid[0];
            if let Some(idx) = sched.find_idx(idle_tid) {
                let kstack_top = sched.threads[idx].kernel_stack_top();
                let kstack_bottom = sched.threads[idx].kernel_stack_bottom();
                crate::arch::hal::set_kernel_stack_for_cpu(0, kstack_top);
                PER_CPU_CURRENT_TID[0].store(idle_tid, Ordering::Relaxed);
                PER_CPU_HAS_THREAD[0].store(false, Ordering::Relaxed);
                PER_CPU_STACK_BOTTOM[0].store(kstack_bottom, Ordering::Relaxed);
                PER_CPU_STACK_TOP[0].store(kstack_top, Ordering::Relaxed);
                PER_CPU_IDLE_STACK_TOP[0].store(kstack_top, Ordering::Relaxed);
                update_per_cpu_name(
                    0,
                    &sched.threads[idx].name,
                    sched.threads[idx].abi,
                    &sched.threads[idx].linux_rootfs,
                    &sched.threads[idx].fd_table,
                );
            }
        }
    }
    {
        let guard = SCHEDULER.lock();
        if let Some(sched) = guard.as_ref() {
            if let Some(t) = sched.threads.first() {
                t.print_layout_diagnostics();
            }
        }
    }
    crate::arch::hal::enable_interrupts();
    idle_thread_entry();
    unreachable!()
}

/// Register the idle thread for an AP.
pub fn register_ap_idle(cpu_id: usize) {
    #[cfg(all(target_arch = "x86_64", not(test)))]
    if cpu_id < MAX_CPUS { core_class::detect(cpu_id); }
    if cpu_id >= MAX_CPUS {
        crate::serial_verbose_println!(
            "  WARN: ignoring AP idle registration for CPU{} (max {})",
            cpu_id,
            MAX_CPUS
        );
        return;
    }
    crate::debug_println!(
        "  [Sched] register_ap_idle: cpu={} acquiring scheduler lock",
        cpu_id
    );
    let mut guard = SCHEDULER.lock();
    crate::debug_println!("  [Sched] register_ap_idle: cpu={} lock acquired", cpu_id);
    if let Some(sched) = guard.as_mut() {
        let idx = sched.ensure_idle_thread(cpu_id);
        let idle_tid = sched.idle_tid[cpu_id];
        sched.per_cpu[cpu_id].current_tid = Some(idle_tid);
        sched.per_cpu[cpu_id].current_idx = Some(idx);
        sched.threads[idx].state.set(ThreadState::Running);
        let kstack_top = sched.threads[idx].kernel_stack_top();
        let kstack_bottom = sched.threads[idx].kernel_stack_bottom();
        crate::debug_println!(
            "  [Sched] register_ap_idle: cpu={} kstack=[{:#x}..{:#x}]",
            cpu_id,
            kstack_bottom,
            kstack_top
        );
        crate::arch::hal::set_kernel_stack_for_cpu(cpu_id, kstack_top);
        PER_CPU_CURRENT_TID[cpu_id].store(idle_tid, Ordering::Relaxed);
        PER_CPU_HAS_THREAD[cpu_id].store(false, Ordering::Relaxed);
        PER_CPU_STACK_BOTTOM[cpu_id].store(kstack_bottom, Ordering::Relaxed);
        PER_CPU_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);
        PER_CPU_IDLE_STACK_TOP[cpu_id].store(kstack_top, Ordering::Relaxed);
        update_per_cpu_name(
            cpu_id,
            &sched.threads[idx].name,
            sched.threads[idx].abi,
            &sched.threads[idx].linux_rootfs,
            &sched.threads[idx].fd_table,
        );
    } else {
        crate::debug_println!(
            "  [Sched] register_ap_idle: cpu={} ERROR: scheduler not initialized!",
            cpu_id
        );
    }
    crate::serial_verbose_println!("  SMP: CPU{} idle thread registered", cpu_id);
    crate::debug_println!(
        "  [Sched] register_ap_idle: cpu={} done, releasing lock",
        cpu_id
    );
}
