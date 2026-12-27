//! Programs get pages of 4 KiB only. Whoever asks for a block of 2 MiB hears
//! no and takes single pages.

use super::*;

pub(crate) const SIZE: u64 = 1 << 21;
pub(crate) const PAGES: usize = ENTRIES_PER_TABLE;

pub(crate) fn take(_virt: VirtAddr, _end: u64) -> Option<PhysAddr> {
    None
}
pub(crate) fn release(_block: PhysAddr) {
    unreachable!("there are no blocks");
}
pub(crate) fn populate(_virt: VirtAddr, _end: u64, _flags: u64) -> bool {
    false
}
