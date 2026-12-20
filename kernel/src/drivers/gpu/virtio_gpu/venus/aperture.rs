//! Process-owned runs in the HOST3D window. All operations hold the GPU lock.
//! Reserve slot zero for kernel diagnostics and never move a published mapping.
const SLOT: u64 = 16 << 20;
const MAX_SLOTS: u32 = 16;

#[derive(Default)]
pub(super) struct Aperture {
    owned: u32,
    tails: alloc::vec::Vec<(u64, u64)>,
}

impl Aperture {
    pub(super) fn reserve(&mut self, busy: &mut u32, bytes: u64, size: u64) -> Option<u64> {
        if size == 0 || size > 64 << 20 || size % 4096 != 0 {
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
        if self.owned.count_ones() + count > MAX_SLOTS {
            return None;
        }
        let slots = (bytes / SLOT).min(32) as u32;
        for start in 1..=slots.checked_sub(count)? {
            let mask = ((1u32 << count) - 1) << start;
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
    pub(super) fn release(self, busy: &mut u32) {
        *busy &= !self.owned;
    }
}
