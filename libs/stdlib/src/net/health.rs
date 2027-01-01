//! What the kernel knows about a network that stopped.
use crate::raw::{syscall2, SYS_NET_CONFIG};
use alloc::vec::Vec;

/// Counters and times of the network, to find out why it stopped. Times are
/// in milliseconds, `None` when it never happened.
pub struct Health {
    pub received: u32,
    pub received_ago: Option<u32>,
    pub sent: u32,
    pub sent_ago: Option<u32>,
    pub not_sent: u32,
    /// Somebody delivers received frames at this moment
    pub delivering: bool,
    /// Frames that wait for that
    pub waiting: u32,
    /// How often a program ended while it delivered
    pub taken_back: u32,
    pub neighbors: u32,
    /// Last sign of life of the router
    pub router_ago: Option<u32>,
    pub lease_ago: Option<u32>,
    pub lease_failures: u32,
    /// Adapters whose driver reports any numbers
    pub chips: Vec<ChipHealth>,
}
pub struct ChipHealth {
    /// Low half of the generation in `adapters()`
    pub generation: u32,
    pub interrupts: u32,
    /// Received frames that nobody has fetched
    pub unread: u32,
    /// Frames that wait to be sent
    pub unsent: u32,
    /// State, allowed events and command, in the words of the chip
    pub registers: [u32; 3],
}
pub fn health() -> Option<Health> {
    let mut buf = [0u8; 80 * 4];
    if syscall2(SYS_NET_CONFIG, 39, buf.as_mut_ptr() as u64) != 0 {
        return None;
    }
    let mut w = [0u32; 80];
    for (word, bytes) in w.iter_mut().zip(buf.chunks_exact(4)) {
        *word = u32::from_le_bytes(bytes.try_into().unwrap());
    }
    let ago = |ms: u32| (ms != u32::MAX).then_some(ms);
    (w[0] == 2).then(|| Health {
        received: w[1],
        received_ago: ago(w[2]),
        sent: w[3],
        sent_ago: ago(w[4]),
        not_sent: w[5],
        delivering: w[6] != 0,
        waiting: w[7],
        taken_back: w[8],
        neighbors: w[9],
        router_ago: ago(w[10]),
        lease_ago: ago(w[11]),
        lease_failures: w[12],
        chips: w[16..]
            .chunks_exact(8)
            .filter(|r| r[0] != 0)
            .map(|r| ChipHealth {
                generation: r[7],
                interrupts: r[1],
                unread: r[2],
                unsent: r[3],
                registers: [r[4], r[5], r[6]],
            })
            .collect(),
    })
}
