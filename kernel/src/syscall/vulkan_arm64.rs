//! Vulkan on ARM64: not available yet. The graphics service needs a driver
//! for a card or its renderer in the image, and this platform has neither.
//! Programs learn it the same way as on a computer without the service.

/// Zero means unavailable, see vulkan.rs.
pub(super) fn call(_: [u64; 6]) -> u64 {
    0
}
