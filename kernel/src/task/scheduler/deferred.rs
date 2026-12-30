//! Deferred fault/teardown queues.
//!
//! `kill_thread` must not call `destroy_user_page_directory` while holding
//! the scheduler lock — page-table walks and hundreds of `free_frame` calls
//! take milliseconds, causing SPIN TIMEOUT on other CPUs.

use crate::memory::address::PhysAddr;
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicU32, Ordering};

/// Address spaces that wait for their release, or are being released.
static ENDED: AtomicU32 = AtomicU32::new(0);

#[cfg(target_arch = "x86_64")]
pub(crate) fn ended_spaces() -> u32 {
    ENDED.load(Ordering::Acquire)
}

/// Deferred page-directory destruction queue.
///
/// ## tid semantics
/// * `tid != 0`: thread was still running on another CPU at kill time;
///   `cleanup_process(tid)` must run with the dying CR3 before destroy.
/// * `tid == 0`: `cleanup_process` already ran in `kill_thread`; just destroy.
pub(super) struct DeferredPdQueue {
    // Never destroy a PD synchronously from a queue-full path. Remote
    // CPUs may still be using it. Keep the common fault path allocation-free.
    entries: [Option<(PhysAddr, u32)>; 64],
    overflow: alloc::vec::Vec<(PhysAddr, u32)>,
}

impl DeferredPdQueue {
    pub(super) const fn new() -> Self {
        Self { entries: [None; 64], overflow: alloc::vec::Vec::new() }
    }

    pub(super) fn push(&mut self, pd: PhysAddr, tid: u32) {
        ENDED.fetch_add(1, Ordering::AcqRel);
        if let Some(slot) = self.entries.iter_mut().find(|e| e.is_none()) {
            *slot = Some((pd, tid));
        } else {
            self.overflow.push((pd, tid));
        }
    }

    /// Call `handled` for each of them, also if it had to be put back.
    pub(super) fn drain(&mut self) -> impl Iterator<Item = (PhysAddr, u32)> + use<> {
        let old = core::mem::replace(self, Self::new());
        old.entries.into_iter().flatten().chain(old.overflow)
    }
}

pub(super) fn handled() {
    ENDED.fetch_sub(1, Ordering::AcqRel);
}

pub(super) static DEFERRED_PD_DESTROY: Spinlock<DeferredPdQueue> =
    Spinlock::new(DeferredPdQueue::new());

/// Run only on the reaper thread. Fault recovery must never call VFS,
/// TCP or the event bus directly while unwinding a broken context.
pub(super) fn process_deferred_thread_cleanup(tid: u32, work: crate::task::cleanup::Cleanup) {
    super::lifecycle::cleanup_thread_resources(tid);
    use crate::task::cleanup::Cleanup;
    if let Cleanup::Cascade { destroy: Some(pd) } | Cleanup::Killed { destroy: Some(pd), .. } = work {
        crate::syscall::windows::cleanup_process(pd);
        crate::task::env::cleanup(pd);
        // Final destruction still checks every sibling's saved context.
        DEFERRED_PD_DESTROY.lock().push(PhysAddr::new(pd), tid);
    }
    if let Cleanup::Exit { retire: Some(retirement), .. } = work {
        // The reaper will check all remaining users on its next pass.
        DEFERRED_PD_DESTROY.lock().push(PhysAddr::new(retirement.pd), tid);
    }
    if let Cleanup::Exit { code, abi_tag, .. } | Cleanup::Killed { code, abi_tag, .. } = work {
        crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
            crate::ipc::event_bus::EVT_PROCESS_EXITED,
            tid,
            code,
            abi_tag,
            0,
        ));
    }
}
