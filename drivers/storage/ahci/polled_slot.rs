//! Additional ATA ports use a single command table and bounce buffer.
//! BlockDevice overrides can run in parallel with the async worker, so
//! the outer storage lock alone cannot protect either of those objects.

use core::sync::atomic::{AtomicBool, Ordering};

pub(super) struct PolledSlot {
    busy: AtomicBool,
    bounce: u64,
}

struct Lease<'a>(&'a AtomicBool);

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl PolledSlot {
    /// # Safety
    /// The caller must exclusively reserve a writable BOUNCE_BUF_SIZE mapping
    /// at this address for the slot's lifetime. All later uses of the command
    /// table and that mapping, including flush and retries, must use this slot.
    pub(super) unsafe fn new(bounce: u64) -> Self {
        Self {
            busy: AtomicBool::new(false),
            bounce,
        }
    }

    fn acquire(&self) -> Lease<'_> {
        let mut attempts = 0;
        loop {
            if !self.busy.load(Ordering::Relaxed)
                && self
                    .busy
                    .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
            {
                return Lease(&self.busy);
            }
            if crate::task::scheduler::current_tid() != 0 {
                crate::task::scheduler::contention_backoff(&mut attempts);
            } else {
                core::hint::spin_loop();
            }
        }
    }

    pub(super) fn read(&self, dst: &mut [u8], issue: impl FnOnce() -> bool) -> bool {
        if dst.len() > super::BOUNCE_BUF_SIZE {
            return false;
        }
        let _lease = self.acquire();
        if !issue() {
            return false;
        }
        // The hardware is done, but the next user cannot reuse this buffer
        // until we have copied the completed read into its destination.
        unsafe {
            core::ptr::copy_nonoverlapping(self.bounce as *const u8, dst.as_mut_ptr(), dst.len());
        }
        true
    }

    pub(super) fn write_checked(
        &self,
        src: &[u8],
        valid: impl FnOnce() -> bool,
        issue: impl FnOnce() -> bool,
    ) -> bool {
        if src.len() > super::BOUNCE_BUF_SIZE {
            return false;
        }
        let _lease = self.acquire();
        // A retired port may still have DMA in flight after a failed stop.
        if !valid() {
            return false;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), self.bounce as *mut u8, src.len());
        }
        issue()
    }

    pub(super) fn flush(&self, issue: impl FnOnce() -> bool) -> bool {
        let _lease = self.acquire();
        issue()
    }
}
