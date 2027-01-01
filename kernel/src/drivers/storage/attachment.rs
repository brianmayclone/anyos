// SPDX-License-Identifier: MIT
//! Identity of one registration, independent of the disk number's lifetime.
use core::sync::atomic::{AtomicU64, Ordering};

// Separate from the cache write generation: ordinary writes must never
// cancel another request. Changes are published under IO_OVERRIDES so a
// delayed request cannot select a handler installed after submission.
static ATTACHMENTS: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Attachment {
    pub(super) disk: u8,
    pub(super) generation: u64,
}

impl Attachment {
    pub(crate) fn capture(disk: u8) -> Self {
        let generation = if disk == 0 {
            0
        } else {
            ATTACHMENTS[disk as usize].load(Ordering::Acquire)
        };
        Self { disk, generation }
    }

    pub(crate) fn current_disk(self) -> Option<u8> {
        self.current().then_some(self.disk)
    }

    pub(crate) fn current(self) -> bool {
        self == Self::capture(self.disk)
    }
}

/// Called only while changing the handler list under IO_OVERRIDES.
pub(super) fn changed(disk: u8) {
    ATTACHMENTS[disk as usize].fetch_add(1, Ordering::Release);
}

impl Attachment {
    pub(crate) fn flush(self) -> bool {
        use crate::fs::blockcache::order;
        let written = order::before_flush(self.disk);
        if !self.current() || !super::flush_disk_now(self) {
            return false;
        }
        #[cfg(all(feature = "kunit", target_arch = "x86_64"))]
        let _ = crate::fs::exfat::links_test::flushed(self.disk);

        // Publish under the same lock as registration changes. No device
        // access here, only the generation check and an atomic counter update.
        let _handlers = (self.disk != 0).then(|| super::IO_OVERRIDES.lock());
        if !self.current() {
            return false;
        }
        order::after_flush(self.disk, written);
        true
    }
}
