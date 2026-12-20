//! Device addresses are observations, never the identity of a device.
use crate::address::Target;
use alloc::string::String;

pub const MAX_ADDRESSES: usize = 16;
#[derive(Clone, Debug)]
pub struct Address {
    pub target: Target,
    pub source: String,
    pub first: String,
    pub last: String,
    pub online: bool,
    /// Unknown unless the kernel explicitly supplies privacy-address status.
    pub temporary: Option<bool>,
    /// Monotonic session timestamp. Never persisted or restored as fresh.
    pub seen_ms: Option<u32>,
}
impl Address {
    pub fn observed(target: Target, source: &str, date: &str, now: u32) -> Self {
        Self {
            target,
            source: source.into(),
            first: date.into(),
            last: date.into(),
            online: false,
            temporary: None,
            seen_ms: Some(now),
        }
    }
    pub fn probeable(&self, now: u32) -> bool {
        self.seen_ms
            .map(|at| now.wrapping_sub(at) < 120_000)
            .unwrap_or(false)
    }
}

/// Never merge contacts by a hostname, prefix or an off-link router's MAC.
pub fn same_device(
    a_mac: [u8; 6],
    a_link: &str,
    b_mac: [u8; 6],
    b_link: &str,
    on_link: bool,
) -> bool {
    on_link
        && !a_link.is_empty()
        && a_link == b_link
        && a_mac == b_mac
        && a_mac != [0; 6]
        && a_mac[0] & 1 == 0
}
