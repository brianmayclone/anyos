//! Text or local file names on their way between a Windows program and the clipboard of anyOS.
//! A short-lived host carries one item in one direction.
use core::sync::atomic::{AtomicU32, AtomicU8, Ordering};

/// Largest text in UTF-8, as much as the desktop accepts.
pub const TEXT_BYTES: usize = 65536;
pub const READ: u32 = 0;
pub const WRITE: u32 = 1;
/// Absolute native paths in UTF-8, each followed by a zero byte.
pub const READ_FILES: u32 = 2;
pub const WRITE_FILES: u32 = 3;

#[repr(C)]
pub struct Transfer {
    /// One after the host has done its part.
    pub done: AtomicU32,
    len: AtomicU32,
    text: [AtomicU8; TEXT_BYTES],
}

impl Transfer {
    pub fn set(&self, text: &[u8]) -> bool {
        if text.len() > TEXT_BYTES {
            return false;
        }
        for (to, from) in self.text.iter().zip(text) {
            to.store(*from, Ordering::Relaxed);
        }
        self.len.store(text.len() as u32, Ordering::Release);
        true
    }

    /// The text, copied to the front of `buf`.
    pub fn get<'a>(&self, buf: &'a mut [u8]) -> Option<&'a [u8]> {
        let n = self.len.load(Ordering::Acquire) as usize;
        let to = buf.get_mut(..n)?;
        for (to, from) in to.iter_mut().zip(self.text.get(..n)?) {
            *to = from.load(Ordering::Relaxed);
        }
        Some(to)
    }
}
