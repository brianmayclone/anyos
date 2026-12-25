//! Shared calculations for 32-bit color DMA. A transfer is never silently
//! truncated. Staging stripes contain whole rows, including the last one.

pub const MAX_SURFACE_BYTES: usize = 4096 * 2160 * 4;

/// A texture arrives in pieces of this size. The device is free for the
/// desktop in between, and the kernel never holds the whole texture.
pub const PIECE_BYTES: usize = 1 << 20;

pub fn staging_candidates(free_pages: usize) -> &'static [usize] {
    if free_pages >= 1 << 18 {
        &[2048, 1024, 512, 128, 16]
    } else {
        &[512, 128, 16]
    }
}

pub fn color_bytes(width: u32, height: u32, capacity: usize) -> Option<usize> {
    image_bytes(width, height, 4, capacity)
}

pub fn image_bytes(width: u32, height: u32, texel: usize, capacity: usize) -> Option<usize> {
    let len = (width as usize)
        .checked_mul(texel)?
        .checked_mul(height as usize)?;
    (len != 0 && len <= capacity && len <= MAX_SURFACE_BYTES).then_some(len)
}

pub fn stripe_layout(
    width: u32,
    height: u32,
    len: usize,
    staging: usize,
) -> Option<(usize, usize)> {
    stripe_layout_for(width, height, 4, len, staging)
}

pub fn stripe_layout_for(
    width: u32, height: u32, texel: usize, len: usize, staging: usize,
) -> Option<(usize, usize)> {
    let bytes = image_bytes(width, height, texel, len)?;
    let stride = bytes / height as usize;
    let rows = (staging / stride).min(height as usize);
    (rows > 0).then_some((stride, rows))
}

/// Up to two resident CPU readback buffers (normally compositor + active
/// client). Keep memory bounded independently of the number of contexts.
/// Buffers stay private to their page directory until retirement. The
/// transfer code still clears device staging and must fill every row.
pub struct Readbacks {
    slots: [Option<(u64, alloc::vec::Vec<u8>)>; 2],
}

impl Readbacks {
    pub const fn new() -> Self {
        Self {
            slots: [None, None],
        }
    }

    pub fn take(&mut self, owner: u64) -> Option<alloc::vec::Vec<u8>> {
        let slot = self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|(id, _)| *id == owner))?;
        slot.take().map(|(_, bytes)| bytes)
    }

    /// Return displaced storage for disposal *after* releasing the lock.
    pub fn put(&mut self, owner: u64, bytes: alloc::vec::Vec<u8>) -> Option<alloc::vec::Vec<u8>> {
        if owner == 0 || bytes.capacity() > 8 * 1024 * 1024 {
            return Some(bytes);
        }
        let displaced = self.take(owner);
        if self.slots[0].is_some() {
            self.slots.swap(0, 1);
        }
        let old = self.slots[0].replace((owner, bytes));
        debug_assert!(old.is_none() || displaced.is_none());
        old.map(|(_, bytes)| bytes).or(displaced)
    }
}
