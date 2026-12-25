//! Where the memory of the guest lies.
//!
//! Up to 3 GiB begin at address zero. The rest begins at 4 GiB, because the
//! devices and the firmware need the addresses below. AVM keeps both parts in
//! one range of its own addresses, so that every guest address is an offset.
//! The gap between them only becomes real memory where somebody writes to it,
//! which a guest can do by pointing a device there. It gains nothing by that.
use alloc::vec::Vec;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
const LOW_MIB: u32 = 3072;
/// The kernel takes at most 4 GiB in one piece.
const PIECE: u64 = 2 * GIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    pub(super) low_mib: u32,
    pub(super) high_mib: u32,
}

impl Layout {
    pub(super) fn new(memory_mib: u32) -> Self {
        let low_mib = memory_mib.clamp(16, LOW_MIB);
        Self { low_mib, high_mib: memory_mib.saturating_sub(low_mib) }
    }

    pub(super) fn low(self) -> usize {
        (self.low_mib as u64 * MIB) as usize
    }

    /// Bytes from address zero to the end of the memory.
    pub(super) fn span(self) -> usize {
        match self.high_mib {
            0 => self.low(),
            high => (4 * GIB + high as u64 * MIB) as usize,
        }
    }

    /// Start and length of each piece of memory above 4 GiB.
    pub(super) fn high(self) -> Vec<(u64, u64)> {
        let bytes = self.high_mib as u64 * MIB;
        (0..bytes.div_ceil(PIECE))
            .map(|i| (4 * GIB + i * PIECE, PIECE.min(bytes - i * PIECE)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_machines_have_one_piece() {
        for memory in [128, 2048, 3072] {
            let layout = Layout::new(memory);
            assert_eq!(layout.span() as u64, memory as u64 * MIB);
            assert!(layout.high().is_empty());
        }
    }

    #[test]
    fn large_machines_leave_room_for_devices() {
        for memory in libavm::systems::MEMORY_MIB.step_by(512).filter(|m| *m > LOW_MIB) {
            let layout = Layout::new(memory);
            let high = layout.high();
            assert_eq!(high[0].0, 4 * GIB);
            assert!(high.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0));
            let sum: u64 = high.iter().map(|part| part.1).sum();
            assert_eq!(layout.low() as u64 + sum, memory as u64 * MIB);
            let (start, length) = high[high.len() - 1];
            assert_eq!(start + length, layout.span() as u64);
            // The slots after those of the devices, see `start_with_plan`.
            assert!(high.len() <= 27);
        }
    }
}
