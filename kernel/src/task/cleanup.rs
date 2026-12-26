//! Fault and cascade exits queue work in the dying thread's own record.
//! SCHEDULER serializes enqueue and batch extraction. The reaper is the sole
//! consumer and closes resources outside the lock before reaping any records.

use crate::arch::hal::MAX_CPUS;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// Recovery changes the scheduler's current TID before switching CR3. Do not
// let the reaper consume the record until that CPU has left the address
// space and finished the per-process cleanup. No queue lock in fault context.
static SWITCHING_PD: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Retirement {
    cpu: usize,
    pub(crate) pd: u64,
}

impl Retirement {
    pub(crate) fn begin(cpu: usize, pd: u64) -> Self {
        debug_assert_ne!(pd, 0);
        SWITCHING_PD[cpu].store(pd, Ordering::Release);
        Self { cpu, pd }
    }

    pub(crate) fn switched(self) {
        let _ = SWITCHING_PD[self.cpu].compare_exchange(
            self.pd,
            0,
            Ordering::Release,
            Ordering::Relaxed,
        );
    }

    fn busy(self) -> bool {
        SWITCHING_PD[self.cpu].load(Ordering::Acquire) == self.pd
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cleanup {
    Resources,
    /// Only the last owner of a dying group receives its page directory.
    Cascade {
        destroy: Option<u64>,
    },
    /// Ended by another thread, which may end as well before it could do this.
    Killed {
        destroy: Option<u64>,
        code: u32,
        abi_tag: u32,
    },
    Exit {
        code: u32,
        abi_tag: u32,
        retire: Option<Retirement>,
    },
}

#[derive(Default)]
pub(crate) struct PendingCleanup(Option<Cleanup>);

// Only a hint to avoid taking SCHEDULER on every reaper tick. Work is stored
// in the thread records, so a burst can be as large as the thread population.
static PENDING: AtomicBool = AtomicBool::new(false);

impl PendingCleanup {
    pub(crate) fn request(&mut self, work: Cleanup) {
        // A sibling fault can race the group leader. Keep an existing exit
        // notification intact, even if a later request is resources-only.
        if self.0.is_none() || self.0 == Some(Cleanup::Resources) {
            self.0 = Some(work);
            PENDING.store(true, Ordering::Release);
        }
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.0.is_some()
    }
}

/// The reaper never removes a thread during a pass. New records can only
/// append, so the snapshot's end index stays valid across lock releases.
/// New requests behind the cursor set PENDING for the next pass.
pub(crate) struct Drain {
    cursor: usize,
    end: usize,
}

const BATCH: usize = 32;

impl Drain {
    pub(crate) fn begin() -> Option<Self> {
        // Reset the hint before the first locked scan. An enqueue racing
        // this swap either sets it again or is visible to that scan.
        PENDING.swap(false, Ordering::AcqRel).then(Self::whole)
    }

    pub(crate) fn whole() -> Self {
        Self { cursor: 0, end: usize::MAX }
    }

    pub(crate) fn done(&self) -> bool {
        self.cursor == self.end
    }

    /// The batch size limits stack use, never the number of waiting jobs.
    pub(crate) fn take_batch<T>(
        &mut self,
        records: &mut [T],
        slot: impl Fn(&mut T) -> (u32, &mut PendingCleanup),
    ) -> [Option<(u32, Cleanup)>; BATCH] {
        self.take_ready_batch(records, slot, |_| true)
    }

    /// Keep a killed thread pinned until its remote context switch
    /// completes. An unrelated ready item can still advance in this pass.
    pub(crate) fn take_ready_batch<T>(
        &mut self,
        records: &mut [T],
        slot: impl Fn(&mut T) -> (u32, &mut PendingCleanup),
        ready: impl Fn(&T) -> bool,
    ) -> [Option<(u32, Cleanup)>; BATCH] {
        let mut batch = [None; BATCH];
        self.end = self.end.min(records.len());
        let mut n = 0;
        for record in &mut records[self.cursor..self.end] {
            self.cursor += 1;
            let (tid, pending) = slot(record);
            let pending = if matches!(pending.0, Some(Cleanup::Cascade { .. } | Cleanup::Killed { .. })) {
                if !ready(record) {
                    PENDING.store(true, Ordering::Release);
                    continue;
                }
                slot(record).1
            } else {
                pending
            };
            if let Some(Cleanup::Exit {
                retire: Some(retire),
                ..
            }) = pending.0
            {
                if retire.busy() {
                    PENDING.store(true, Ordering::Release);
                    continue;
                }
            }
            if let Some(work) = pending.0.take() {
                batch[n] = Some((tid, work));
                n += 1;
                if n == BATCH {
                    break;
                }
            }
        }
        batch
    }
}
