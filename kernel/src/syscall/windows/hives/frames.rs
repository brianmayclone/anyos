//! Memory for the pages of the registry: whole frames, not the kernel heap
use crate::memory::{address::PhysAddr, physical, physmap};
use core::ops::{Deref, DerefMut};
use libregstore::{Bytes, Memory};

pub(super) struct Frames;
pub(super) struct Frame(PhysAddr, *mut Bytes);
// SAFETY: a frame has one owner, and its address holds on every processor.
unsafe impl Send for Frame {}

/// With less free memory than this, 128 MiB, the files give some back. That is
/// before the kernel lets other caches go, at 96 MiB, and long before it moves
/// programs to the disk.
const SHORT: usize = 32 * 1024;
/// With less than this, 16 MiB, they keep only what they cannot do without.
const NONE_LEFT: usize = 4 * 1024;

/// The most pages of one file at this moment, apart from its own limit. 2 MiB
/// have room for the longest value.
pub(super) fn share() -> usize {
    match physical::free_frames() {
        free if free < NONE_LEFT => 32,
        free if free < SHORT => 512,
        _ => usize::MAX,
    }
}

impl Memory for Frames {
    type Frame = Frame;
    fn frame(&self, held: usize) -> Option<Frame> {
        // Programs come first. A file does with less.
        if held >= share() {
            return None;
        }
        // The lowest memory is for those who can use no other.
        let at = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
        let Some(ptr) = physmap::phys_to_virt(at) else {
            physical::free_frame(at);
            return None;
        };
        // SAFETY: the frame was just taken and is mapped as a whole.
        unsafe { ptr.write_bytes(0, 4096) };
        Some(Frame(at, ptr.cast()))
    }
}
impl Deref for Frame {
    type Target = Bytes;
    // SAFETY: valid until the drop, borrowed like the frame itself
    fn deref(&self) -> &Bytes { unsafe { &*self.1 } }
}
impl DerefMut for Frame {
    // SAFETY: as above
    fn deref_mut(&mut self) -> &mut Bytes { unsafe { &mut *self.1 } }
}
impl Drop for Frame {
    fn drop(&mut self) { physical::free_frame(self.0) }
}
