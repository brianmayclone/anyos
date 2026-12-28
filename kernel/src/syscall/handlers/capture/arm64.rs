//! There is no recording on ARM64 yet. Every request is refused as if the user
//! had not allowed it.

pub(crate) fn control(_cmd: u32, _buffer: u64, _bytes: u32) -> u32 {
    u32::MAX
}

pub(super) fn usb_gain(_set: Option<u8>) -> Option<(u8, u8)> {
    None
}
