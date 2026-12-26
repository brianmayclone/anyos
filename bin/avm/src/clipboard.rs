//! Text of the clipboard between AVM and its manager, behind the transport of
//! files in the display region: one slot for each direction. The writer fills
//! a slot only while it is empty, the reader empties it.
use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

/// Longest text in bytes
pub const LIMIT: usize = libavm::CLIPBOARD_LIMIT;
const OFFSET: usize = (crate::transfer::SIZE + 63) & !63;
const SLOT: usize = 4 + LIMIT;
pub const SIZE: usize = OFFSET + 2 * SLOT;

const EMPTY: u32 = 0;

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Way {
    ToGuest,
    FromGuest,
}

/// The caller owns a mapping of at least SIZE bytes throughout use. It starts
/// with zeros, which means empty.
pub struct Clipboard(*mut u8);

#[allow(dead_code)]
impl Clipboard {
    pub unsafe fn new(base: *mut u8) -> Self {
        Self(base.add(OFFSET))
    }

    fn slot(&self, way: Way) -> (&AtomicU32, *mut u8) {
        // SAFETY: both slots lie in the mapping, and OFFSET and SLOT are aligned.
        unsafe {
            let slot = self.0.add(way as usize * SLOT);
            (AtomicU32::from_ptr(slot.cast()), slot.add(4))
        }
    }

    /// False if the other side has not taken the last text yet.
    pub fn put(&self, way: Way, text: &str) -> bool {
        let (length, data) = self.slot(way);
        if text.is_empty() || text.len() > LIMIT || length.load(Ordering::Acquire) != EMPTY {
            return false;
        }
        unsafe { core::ptr::copy_nonoverlapping(text.as_ptr(), data, text.len()) };
        length.store(text.len() as u32, Ordering::Release);
        true
    }

    pub fn take(&self, way: Way) -> Option<String> {
        let (length, data) = self.slot(way);
        let bytes = length.load(Ordering::Acquire) as usize;
        if bytes == EMPTY as usize {
            return None;
        }
        let mut text = alloc::vec![0; bytes.min(LIMIT)];
        unsafe { core::ptr::copy_nonoverlapping(data, text.as_mut_ptr(), text.len()) };
        length.store(EMPTY, Ordering::Release);
        String::from_utf8(text).ok()
    }
}
