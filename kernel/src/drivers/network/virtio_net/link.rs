// SPDX-License-Identifier: MIT

//! The receive worker owns carrier reads. A reset must never race a read
//! or wait for a slow PCI transaction while the network locks are held.
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::*};

const DISABLED: u8 = 0;
const READY: u8 = 1;
const BUSY: u8 = 2;

pub(crate) struct Link {
    state: AtomicU8,
    up: AtomicBool,
    pending: AtomicBool,
    register: AtomicU64,
    last: AtomicU32,
}

pub(crate) struct Access<'a>(&'a Link);

impl Link {
    pub(crate) const fn new() -> Self {
        Self {
            state: AtomicU8::new(DISABLED),
            up: AtomicBool::new(false),
            pending: AtomicBool::new(false),
            register: AtomicU64::new(0),
            last: AtomicU32::new(0),
        }
    }

    pub(crate) fn up(&self) -> bool {
        self.up.load(Acquire)
    }

    pub(crate) fn interrupt(&self, isr: u8) {
        if isr & 2 != 0 {
            self.pending.store(true, Release);
        }
    }

    pub(crate) fn try_access(&self) -> Option<Access<'_>> {
        match self.state.swap(BUSY, AcqRel) {
            BUSY => None,
            _ => Some(Access(self)),
        }
    }

    /// Wait for a read that is under way. It takes one access to the device.
    pub(crate) fn access(&self) -> Option<Access<'_>> {
        for _ in 0..1 << 26 {
            if let Some(access) = self.try_access() {
                return Some(access);
            }
            core::hint::spin_loop();
        }
        None
    }

    /// Check once a second even on machines with silent interrupts.
    pub(crate) fn refresh(&self, now: u32, hz: u32, read: impl FnOnce(u64) -> u16) {
        if self.state.load(Relaxed) != READY
            || (!self.pending.load(Acquire) && now.wrapping_sub(self.last.load(Relaxed)) < hz)
        {
            return;
        }
        // A stale worker cannot claim a disabled register between stop and start.
        if self.state.compare_exchange(READY, BUSY, Acquire, Relaxed).is_err() {
            return;
        }
        let _access = Access(self);
        // An interrupt during the read must survive for the next round.
        self.pending.swap(false, AcqRel);
        self.up.store(carrier(read(self.register.load(Relaxed))), Release);
        self.last.store(now, Relaxed);
    }
}

fn carrier(status: u16) -> bool {
    status != u16::MAX && status & 1 != 0
}

impl Access<'_> {
    pub(crate) fn configure(&self, status_feature: bool, cfg: u64, read: impl FnOnce(u64) -> u16) {
        // Without VIRTIO_NET_F_STATUS the link is always up.
        let addr = if status_feature && cfg != 0 { cfg + 6 } else { 0 };
        let up = !status_feature || (addr != 0 && carrier(read(addr)));
        self.0.register.store(addr, Relaxed);
        self.0.up.store(up, Release);
        // Recheck after IRQ registration, including changes during probe.
        self.0.pending.store(true, Release);
    }

    pub(crate) fn disable(&self) {
        self.0.register.store(0, Relaxed);
        self.0.up.store(false, Release);
    }
}

impl Drop for Access<'_> {
    fn drop(&mut self) {
        let state = if self.0.register.load(Relaxed) == 0 { DISABLED } else { READY };
        self.0.state.store(state, Release);
    }
}
