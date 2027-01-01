//! Limits for clipboard transfers and reads through the capped desktop API.
use alloc::vec::Vec;

pub const TEXT_BYTES: usize = 1024 * 1024;
pub const URI_BYTES: usize = 64 * 1024;
pub const SECRET: u32 = 3;

/// The desktop reports bytes copied, so a full buffer may be a prefix.
/// Retry only on saturation. Keep bytes and metadata from the same read,
/// even if another program replaces the clipboard between requests.
pub fn read_text<T>(mut read: impl FnMut(&mut [u8]) -> (u32, T)) -> (Vec<u8>, T) {
    let mut buf = alloc::vec![0; 64 * 1024];
    let (mut n, mut mark) = read(&mut buf);
    if n as usize == buf.len() {
        buf = alloc::vec![0; TEXT_BYTES];
        (n, mark) = read(&mut buf);
    }
    buf.truncate(n as usize);
    (buf, mark)
}
