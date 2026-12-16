//! Preserve the primary NIC's receive order across IRQ and syscall polling.
//!
//! The driver lock orders removal from the ring, but two CPUs processing
//! their own batches can still deliver later frames to TCP first. Hand off
//! each batch to a single dispatcher, with no locks held during delivery.

use super::ethernet;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

struct RxQueue {
    active: bool,
    pending: Vec<Vec<u8>>,
}

static RX: Spinlock<RxQueue> = Spinlock::new(RxQueue {
    active: false,
    pending: Vec::new(),
});

// Keep the software backlog bounded like the VirtIO receive queue.
const MAX_PENDING: usize = 2048;

fn neighbor_reply(frame: &[u8]) -> bool {
    // ACK transmission can call arp::resolve or ndp::resolve, both of
    // which poll recursively. Their control traffic must still progress.
    matches!(frame.get(12..14), Some([0x08, 0x06]))
        || (matches!(frame.get(12..14), Some([0x86, 0xdd]))
            && frame.get(20) == Some(&58))
}

pub(crate) fn poll_primary_rx() {
    let mut packets = {
        let mut rx = RX.lock();
        let first = rx.pending.len();
        crate::drivers::network::poll_rx_into(&mut rx.pending);
        if first == rx.pending.len() {
            return;
        }
        if rx.active {
            let control: Vec<_> = rx.pending.extract_if(first.., |p| neighbor_reply(p)).collect();
            rx.pending.truncate(MAX_PENDING);
            drop(rx);
            for frame in control {
                ethernet::handle_frame(&frame);
            }
            return;
        }
        rx.active = true;
        core::mem::take(&mut rx.pending)
    };

    loop {
        for frame in packets.drain(..) {
            ethernet::handle_frame(&frame);
        }
        let mut rx = RX.lock();
        // Check for more work and relinquish ownership under the same lock.
        // An IRQ racing the last frame must either hand off or take over.
        if rx.pending.is_empty() {
            rx.active = false;
            rx.pending = packets;
            return;
        }
        core::mem::swap(&mut packets, &mut rx.pending);
    }
}
