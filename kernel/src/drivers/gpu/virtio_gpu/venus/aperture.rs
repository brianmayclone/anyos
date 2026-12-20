//! Process-owned runs in the HOST3D window. All operations hold the GPU lock.
//! Reserve slot zero for kernel diagnostics and never move a published mapping.
const MIN_SLOT: u64 = 16 << 20;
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
        let max_run = (bytes / 8).clamp(64 << 20, 256 << 20);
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
        // The negotiated window is fixed for the device lifetime. Keep the
        // bitmap bounded and double the granularity on 4 and 8 GiB BARs.
        let slot = match bytes >> 30 {
            0..=3 => MIN_SLOT,
            4..=7 => MIN_SLOT * 2,
            _ => MIN_SLOT * 4,
        };
        let count = size.div_ceil(slot) as u32;
        let slots = (bytes / slot).min(u128::BITS as u64) as u32;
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
            let offset = start as u64 * slot;
            if size < count as u64 * slot {
                self.tails
                    .push((offset + size, offset + count as u64 * slot));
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
