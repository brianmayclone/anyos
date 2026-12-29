//! Addresses that a DHCP server lends for a time
use crate::raw::{syscall2, SYS_NET_CONFIG};

/// What `keep_dhcp` did
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kept {
    Same,
    /// The address stays. Router, network or name server are different now.
    Changed,
    /// The address is gone, ask for a new one.
    Ended,
}
/// Renew the DHCP address of an adapter if it is time for that. Call it every
/// few seconds, not for a fixed address. Requires root.
pub fn keep_dhcp(generation: u64) -> Option<Kept> {
    let generation = generation.to_le_bytes();
    match syscall2(SYS_NET_CONFIG, 40, generation.as_ptr() as u64) {
        0 => Some(Kept::Same),
        1 => Some(Kept::Changed),
        2 => Some(Kept::Ended),
        _ => None,
    }
}
