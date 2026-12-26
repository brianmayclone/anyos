//! Memory for the pages of the registry: whole frames, not the kernel heap
use crate::memory::{address::PhysAddr, physical, physmap};
use core::ops::{Deref, DerefMut};
use libregstore::{Bytes, Memory};

pub(super) struct Frames;
pub(super) struct Frame(PhysAddr, *mut Bytes);
// SAFETY: a frame has one owner, and its address holds on every processor.
unsafe impl Send for Frame {}

impl Memory for Frames {
    type Frame = Frame;
    fn frame(&self) -> Option<Frame> {
        // Leave some memory for programs. The caller does with less.
        if physical::free_frames() < 4096 {
            return None;
        }
        let at = physical::alloc_frame()?;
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
