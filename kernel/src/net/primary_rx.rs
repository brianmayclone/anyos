//! Preserve the primary NIC's receive order across IRQ and syscall polling.
//!
//! The driver lock orders removal from the ring, but two CPUs processing
//! their own batches can still deliver later frames to TCP first. Hand off
//! each batch to a single dispatcher, with no locks held during delivery.
//!
//! The dispatcher is whatever thread happened to poll. A thread that is ended
//! from outside never runs again, also in the middle of a batch. The receive
//! worker therefore takes the role back from ended threads.

use super::ethernet;
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler::current_tid;
use alloc::vec::Vec;

struct RxQueue {
    /// Thread that delivers, or that an interrupt delivers on top of
    dispatcher: Option<u32>,
    /// The same for replies of neighbours during a delivery
    control: Vec<u32>,
    pending: Vec<Received>,
    /// Kept for its memory
    batch: Vec<Vec<u8>>,
}
/// A frame, and the adapter unless it was the preferred one
type Received = (Option<[u8; 6]>, Vec<u8>);

static RX: Spinlock<RxQueue> = Spinlock::new(RxQueue {
    dispatcher: None,
    control: Vec::new(),
    pending: Vec::new(),
    batch: Vec::new(),
});

// Keep the software backlog bounded like the VirtIO receive queue.
const MAX_PENDING: usize = 2048;

fn neighbor_reply(frame: &[u8]) -> bool {
    // ACK transmission can call arp::resolve or ndp::resolve, both of
    // which poll recursively. Their control traffic must still progress.
    matches!(frame.get(12..14), Some([0x08, 0x06]))
        || (matches!(frame.get(12..14), Some([0x86, 0xdd])) && frame.get(20) == Some(&58))
}

/// Returns whether an adapter had frames.
pub(crate) fn poll_primary_rx() -> bool {
    let mut packets = {
        let mut rx = RX.lock();
        if rx.dispatcher.is_none() && rx.control.is_empty() {
            crate::drivers::network::refresh_primary_identity();
        }
        let first = rx.pending.len();
        let RxQueue { pending, batch, .. } = &mut *rx;
        crate::drivers::network::poll_rx_into(batch);
        pending.extend(batch.drain(..).map(|frame| (None, frame)));
        crate::drivers::network::poll_others(|mac, frames| {
            pending.extend(frames.drain(..).map(|frame| (Some(mac), frame)));
        });
        // Frames can be left from a dispatcher that has ended.
        if first == rx.pending.len() && (first == 0 || rx.dispatcher.is_some()) {
            return false;
        }
        let me = current_tid();
        if rx.dispatcher.is_some() {
            let control: Vec<_> = rx
                .pending
                .extract_if(first.., |(_, p)| neighbor_reply(p))
                .collect();
            rx.pending.truncate(MAX_PENDING);
            rx.control.push(me);
            drop(rx);
            for (at, frame) in control {
                ethernet::handle_frame_at(&frame, at);
            }
            let mut rx = RX.lock();
            if let Some(at) = rx.control.iter().position(|tid| *tid == me) {
                rx.control.swap_remove(at);
            }
            return true;
        }
        rx.dispatcher = Some(me);
        core::mem::take(&mut rx.pending)
    };

    loop {
        for (at, frame) in packets.drain(..) {
            ethernet::handle_frame_at(&frame, at);
        }
        let mut rx = RX.lock();
        // Check for more work and relinquish ownership under the same lock.
        // An IRQ racing the last frame must either hand off or take over.
        if rx.pending.is_empty() {
            rx.dispatcher = None;
            rx.pending = packets;
            return true;
        }
        core::mem::swap(&mut packets, &mut rx.pending);
    }
}

/// Whether somebody delivers, and how many frames wait for it.
pub(super) fn state() -> (bool, usize) {
    let rx = RX.lock();
    (rx.dispatcher.is_some(), rx.pending.len())
}

/// Hold the dispatcher idle throughout the network identity change.
pub(crate) fn switch_idle(f: impl FnOnce() -> bool) -> bool {
    let rx = RX.lock();
    if rx.dispatcher.is_some() || !rx.control.is_empty() || !rx.pending.is_empty() {
        return false;
    }
    f()
}

/// Take the delivery back from threads that ended in the middle of it.
/// Returns how many there were.
pub(crate) fn recover(ended: impl Fn(u32) -> bool) -> usize {
    // Ask without the lock: `ended` takes the one of the scheduler.
    let busy: Vec<u32> = {
        let rx = RX.lock();
        rx.dispatcher.iter().chain(&rx.control).copied().collect()
    };
    let gone: Vec<u32> = busy.into_iter().filter(|tid| ended(*tid)).collect();
    if gone.is_empty() {
        return 0;
    }
    // An ended thread cannot have begun another delivery in the meantime.
    let mut rx = RX.lock();
    if rx.dispatcher.is_some_and(|tid| gone.contains(&tid)) {
        rx.dispatcher = None;
    }
    rx.control.retain(|tid| !gone.contains(tid));
    gone.len()
}
