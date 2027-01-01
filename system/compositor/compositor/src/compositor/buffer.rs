//! Primary compositor storage. VirtIO exposes normal guest RAM, scanned out
//! only on a transfer command. Other drivers can expose live MMIO, where
//! blending in place would tear and reads can be prohibitively expensive.

use alloc::{vec, vec::Vec};
use core::ops::{Deref, DerefMut};

pub(crate) enum BackBuffer {
    Owned(Vec<u32>),
    Scanout { ptr: *mut u32, len: usize },
}

impl BackBuffer {
    /// The compositor owns the kernel mapping for the lifetime of this mode.
    /// The mapping is never passed to the heap allocator or freed by Drop.
    pub(super) unsafe fn new(
        ptr: *mut u32,
        width: u32,
        height: u32,
        pitch: u32,
        rotation: u8,
    ) -> Self {
        let len = width as usize * height as usize;
        if rotation == 0
            && !ptr.is_null()
            && width.checked_mul(4) == Some(pitch)
            && pitch
                .checked_mul(height)
                .is_some_and(anyos_std::ipc::gpu_direct_scanout)
        {
            Self::Scanout { ptr, len }
        } else {
            Self::Owned(vec![0; len])
        }
    }

    /// A delayed worker may invalidate the whole frame. Keep the last
    /// published canvas untouched until every region is complete.
    pub(super) fn stage(&mut self) -> bool {
        if self.direct() {
            let mut pixels = Vec::new();
            if pixels.try_reserve_exact(self.len()).is_err() {
                return false;
            }
            pixels.extend_from_slice(self);
            *self = Self::Owned(pixels);
        }
        true
    }

    pub(crate) fn direct(&self) -> bool {
        matches!(self, Self::Scanout { .. })
    }
}

impl Deref for BackBuffer {
    type Target = [u32];

    fn deref(&self) -> &[u32] {
        match self {
            Self::Owned(pixels) => pixels,
            Self::Scanout { ptr, len } => unsafe { core::slice::from_raw_parts(*ptr, *len) },
        }
    }
}

impl DerefMut for BackBuffer {
    fn deref_mut(&mut self) -> &mut [u32] {
        match self {
            Self::Owned(pixels) => pixels,
            Self::Scanout { ptr, len } => unsafe { core::slice::from_raw_parts_mut(*ptr, *len) },
        }
    }
}

#[cfg(test)]
#[test]
fn staged_frame_stays_private_until_flush() {
    let mut visible = [11, 12, 13, 14];
    let mut buffer = BackBuffer::Scanout { ptr: visible.as_mut_ptr(), len: visible.len() };
    assert!(buffer.stage());
    assert_eq!(&*buffer, &visible);
    buffer[2] = 40;
    assert!(buffer.stage());
    assert_eq!(visible[2], 13);
    assert_eq!(buffer[2], 40);
}
