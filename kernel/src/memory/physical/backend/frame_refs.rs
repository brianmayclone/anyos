//! How many entries share a frame, for the RAM that boot.S maps.

use core::sync::atomic::AtomicU8;

/// The first frame of RAM on the `virt` machine of QEMU.
const FIRST: usize = 0x4000_0000 / crate::memory::FRAME_SIZE;
/// boot.S maps 1 GiB.
const FRAMES: usize = 0x4000_0000 / crate::memory::FRAME_SIZE;

static REFS: [AtomicU8; FRAMES] = [const { AtomicU8::new(0) }; FRAMES];

/// The count of a frame. None for a frame that cannot be shared.
pub(in crate::memory) fn cow_slot(frame: usize) -> Option<&'static AtomicU8> {
    REFS.get(frame.checked_sub(FIRST)?)
}
