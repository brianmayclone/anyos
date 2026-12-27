// SPDX-License-Identifier: MIT
//! Small reservations of Windows programs get all their pages at once.
//!
//! Compilers and heaps take 64 KiB, fill them and give them back, thousands of
//! times. One page fault instead of sixteen saves most of that work.

use super::*;
use crate::memory::vma;

/// The first access to a page. False if this page still needs one of its own.
pub(super) fn fault(pd: PhysAddr, page: VirtAddr) -> bool {
    if !blocks::plenty() {
        return false;
    }
    let mapped = vma::with_small(pd, page.as_u64(), |base, end, protection| {
        let flags = user_flags(protection);
        let saved = lock_page_table_mutation();
        let own = demand_page_locked(page, flags, None);
        let mut count = i32::from(own == Some(true));
        if count != 0 {
            count += (base..end).step_by(FRAME_SIZE)
                .filter(|&at| at != page.as_u64())
                .map_while(|at| demand_page_locked(VirtAddr::new(at), flags, None))
                .filter(|&new| new)
                .count() as i32;
        }
        unlock_page_table_mutation(saved);
        own.map(|_| count)
    });
    if let Some(count) = mapped {
        crate::task::scheduler::adjust_current_user_pages(count);
    }
    mapped.is_some()
}
