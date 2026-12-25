//! Process-owned runs in the HOST3D window. All operations hold the GPU lock.
//! Reserve slot zero for kernel diagnostics and never move a published mapping.
const MIN_SLOT: u64 = 16 << 20;
// Preserve the existing per-client allowance on small BARs. On larger
// windows a single process can own at most half the tracked slots.
const BASE_ALLOWANCE: u32 = 16;

/// The negotiated window is fixed for the device lifetime. Keep the bitmap
/// bounded and double the granularity on 4 and 8 GiB BARs.
fn slot_size(bytes: u64) -> u64 {
    match bytes >> 30 {
        0..=3 => MIN_SLOT,
        4..=7 => MIN_SLOT * 2,
        _ => MIN_SLOT * 4,
    }
}

#[derive(Default)]
pub(super) struct Aperture {
    owned: u128,
    /// Unused parts of the owned slots, in order and never touching.
    free: alloc::vec::Vec<(u64, u64)>,
}

impl Aperture {
    /// The longest run, a quarter of what a process may have.
    pub(super) fn longest(bytes: u64) -> u64 {
        (bytes / 8).clamp(64 << 20, 256 << 20)
    }

    pub(super) fn reserve(&mut self, busy: &mut u128, bytes: u64, size: u64) -> Option<u64> {
        if size == 0 || size > Self::longest(bytes) || size % 4096 != 0 {
            return None;
        }
        if let Some(i) = self.free.iter().position(|(start, end)| end - start >= size) {
            let offset = self.free[i].0;
            self.free[i].0 += size;
            if self.free[i].0 == self.free[i].1 {
                self.free.remove(i);
            }
            return Some(offset);
        }
        let slot = slot_size(bytes);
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
                self.insert(offset + size, offset + count as u64 * slot);
            }
            return Some(offset);
        }
        None
    }

    /// Take back a run from `reserve`. Only call once no translation and no
    /// resource refers to it. Slots without any use go back to all programs.
    pub(super) fn give_back(&mut self, busy: &mut u128, bytes: u64, offset: u64, size: u64) {
        let slot = slot_size(bytes);
        let i = self.insert(offset, offset + size);
        let (start, end) = self.free[i];
        let (first, last) = (start.div_ceil(slot), end / slot);
        if first >= last {
            return;
        }
        for n in first..last {
            *busy &= !(1 << n);
            self.owned &= !(1 << n);
        }
        let rest = [(start, first * slot), (last * slot, end)];
        self.free.splice(i..=i, rest.into_iter().filter(|(start, end)| start < end));
    }

    /// Returns the place of the part that now contains the new one.
    fn insert(&mut self, mut start: u64, mut end: u64) -> usize {
        let i = self.free.partition_point(|part| part.1 < start);
        let mut next = i;
        while let Some(&(from, to)) = self.free.get(next).filter(|part| part.0 <= end) {
            (start, end) = (start.min(from), end.max(to));
            next += 1;
        }
        self.free.splice(i..next, [(start, end)]);
        i
    }

    /// Only call after successful teardown of every resource and its context.
    pub(super) fn release(self, busy: &mut u128) {
        *busy &= !self.owned;
    }
}
