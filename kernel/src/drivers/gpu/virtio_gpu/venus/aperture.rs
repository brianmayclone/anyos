//! Process-owned runs in the HOST3D window. All operations hold the GPU lock.
//! Reserve slot zero for kernel diagnostics and never move a published mapping.
const SLOT: u64 = 16 << 20;
// Preserve the existing per-client allowance on small BARs. On larger
// windows a single process can own at most half the tracked slots.
const BASE_ALLOWANCE: u32 = 16;

#[derive(Default)]
pub(super) struct Aperture {
    owned: u128,
    tails: alloc::vec::Vec<(u64, u64)>,
}

impl Aperture {
    pub(super) fn reserve(&mut self, busy: &mut u128, bytes: u64, size: u64) -> Option<u64> {
        // Keep a single run within one quarter of the process allowance.
        let max_run = if bytes >= 1 << 30 { 128 << 20 } else { 64 << 20 };
        if size == 0 || size > max_run || size % 4096 != 0 {
            return None;
        }
        for (next, end) in &mut self.tails {
            if *end - *next >= size {
                let offset = *next;
                *next += size;
                return Some(offset);
            }
        }
        let count = size.div_ceil(SLOT) as u32;
        let slots = (bytes / SLOT).min(u128::BITS as u64) as u32;
        let allowance = (slots / 2).max(BASE_ALLOWANCE);
        if self.owned.count_ones() + count > allowance {
            return None;
        }
        for start in 1..=slots.checked_sub(count)? {
            let mask = ((1u128 << count) - 1) << start;
            if *busy & mask != 0 {
                continue;
            }
            *busy |= mask;
            self.owned |= mask;
            let offset = start as u64 * SLOT;
            if size < count as u64 * SLOT {
                self.tails
                    .push((offset + size, offset + count as u64 * SLOT));
            }
            return Some(offset);
        }
        None
    }

    /// Only call after successful teardown of every resource and its context.
    pub(super) fn release(self, busy: &mut u128) {
        *busy &= !self.owned;
    }
}
