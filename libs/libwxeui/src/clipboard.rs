//! Text or local file names on their way between a Windows program and the clipboard of anyOS.
//! A short-lived host carries one item in one direction.
use core::sync::atomic::{AtomicU32, AtomicU8, Ordering};

/// Maximum UTF-8 payload of this Windows transfer.
pub const TEXT_BYTES: usize = 1024 * 1024;
/// File lists keep the native URI list limit and their original region size.
pub const FILE_BYTES: usize = 64 * 1024;
pub const READ: u32 = 0;
pub const WRITE: u32 = 1;
/// Absolute native paths in UTF-8, each followed by a zero byte.
pub const READ_FILES: u32 = 2;
pub const WRITE_FILES: u32 = 3;

#[repr(C)]
pub struct Transfer<const N: usize> {
    /// One after the host has done its part.
    pub done: AtomicU32,
    len: AtomicU32,
    text: [AtomicU8; N],
}

impl<const N: usize> Transfer<N> {
    pub fn set(&self, text: &[u8]) -> bool {
        if text.len() > N {
            return false;
        }
        for (to, from) in self.text.iter().zip(text) {
            to.store(*from, Ordering::Relaxed);
        }
        self.len.store(text.len() as u32, Ordering::Release);
        true
    }

    /// Snapshot the length once, then copy only those bytes from shared memory.
    pub fn bytes(&self) -> Option<impl ExactSizeIterator<Item = u8> + '_> {
        let n = self.len.load(Ordering::Acquire) as usize;
        Some(self.text.get(..n)?.iter().map(|byte| byte.load(Ordering::Relaxed)))
    }

    /// The text, copied to the front of `buf`.
    pub fn get<'a>(&self, buf: &'a mut [u8]) -> Option<&'a [u8]> {
        let bytes = self.bytes()?;
        let to = buf.get_mut(..bytes.len())?;
        for (to, from) in to.iter_mut().zip(bytes) {
            *to = from;
        }
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_limit_and_rejected_replacement() {
        let item = Transfer::<4> {
            done: AtomicU32::new(0),
            len: AtomicU32::new(0),
            text: core::array::from_fn(|_| AtomicU8::new(0)),
        };
        let mut buf = [0; 4];
        assert_eq!(item.get(&mut buf), Some(&b""[..]));
        assert!(item.set("🐧".as_bytes()));
        assert!(!item.set(b"12345"));
        assert_eq!(item.get(&mut buf[..3]), None);
        assert_eq!(item.get(&mut buf), Some("🐧".as_bytes()));
        item.len.store(u32::MAX, Ordering::Release);
        assert!(item.bytes().is_none());
    }

    #[test]
    fn separate_wire_sizes() {
        assert_eq!(core::mem::size_of::<Transfer<TEXT_BYTES>>(), 8 + 1048576);
        assert_eq!(core::mem::size_of::<Transfer<FILE_BYTES>>(), 8 + 65536);
    }
}
