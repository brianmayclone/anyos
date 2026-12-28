//! Preserve the primary NIC's receive order across IRQ and syscall polling.
//!
//! The driver lock orders removal from the ring, but two CPUs processing
//! their own batches can still deliver later frames to TCP first. Hand off
//! each batch to a single dispatcher, with no locks held during delivery.
//!
//! The dispatcher can be the thread of a program, and such a thread may be
//! ended in the middle of a delivery. Its turn must not outlive it: no frame
//! but those of `neighbor_reply` would ever arrive again.

use super::ethernet;
use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::vec::Vec;

struct RxQueue {
    /// Thread that delivers the frames now
    dispatcher: Option<u32>,
    /// Threads that deliver frames of neighbors meanwhile
    helpers: Vec<u32>,
    /// When these threads were last known to be alive
    seen: u32,
    pending: Vec<Received>,
    /// Kept for its memory
    batch: Vec<Vec<u8>>,
}
/// A frame, and the adapter unless it was the preferred one
type Received = (Option<[u8; 6]>, Vec<u8>);

static RX: Spinlock<RxQueue> = Spinlock::new(RxQueue {
    dispatcher: None,
    helpers: Vec::new(),
    seen: 0,
    pending: Vec::new(),
    batch: Vec::new(),
});

// Keep the software backlog bounded like the VirtIO receive queue.
const MAX_PENDING: usize = 2048;

impl RxQueue {
    fn idle(&self) -> bool {
        self.dispatcher.is_none() && self.helpers.is_empty()
    }

    /// Take the turn from threads that have ended, ten times a second at most.
    /// Returns the dispatcher if it was one of them.
    fn drop_ended(&mut self, now: u32, ended: impl Fn(u32) -> bool) -> Option<u32> {
        if self.idle() || now.wrapping_sub(self.seen) < (timer_frequency_hz() / 10) as u32 {
            return None;
        }
        self.seen = now;
        self.helpers.retain(|tid| !ended(*tid));
        let gone = self.dispatcher.filter(|tid| ended(*tid));
        if gone.is_some() {
            self.dispatcher = None;
        }
        gone
    }

    fn drop_ended_threads(&mut self) -> Option<u32> {
        // Without a thread there is nothing to end. An interrupted thread
        // counts as running until its interrupt has returned.
        self.drop_ended(timer_current_ticks(), |tid| tid != 0 && scheduler::thread_is_gone(tid))
    }
}

fn report(ended: Option<u32>) {
    if let Some(tid) = ended {
        crate::serial_println!("  Network: thread {} ended while it delivered frames, others go on", tid);
    }
}

fn neighbor_reply(frame: &[u8]) -> bool {
    // ACK transmission can call arp::resolve or ndp::resolve, both of
    // which poll recursively. Their control traffic must still progress.
    matches!(frame.get(12..14), Some([0x08, 0x06]))
        || (matches!(frame.get(12..14), Some([0x86, 0xdd])) && frame.get(20) == Some(&58))
}

/// Returns whether there were frames.
pub(crate) fn poll_primary_rx() -> bool {
    let (mut packets, ended) = {
        let mut rx = RX.lock();
        let ended = rx.drop_ended_threads();
        if rx.idle() {
            crate::drivers::network::refresh_primary_identity();
        }
        let first = rx.pending.len();
        let RxQueue { pending, batch, .. } = &mut *rx;
        crate::drivers::network::poll_rx_into(batch);
        pending.extend(batch.drain(..).map(|frame| (None, frame)));
        crate::drivers::network::poll_others(|mac, frames| {
            pending.extend(frames.drain(..).map(|frame| (Some(mac), frame)));
        });
        // An ended dispatcher can leave frames behind.
        let nothing = if rx.dispatcher.is_some() { first == rx.pending.len() } else { rx.pending.is_empty() };
        if nothing {
            drop(rx);
            report(ended);
            return false;
        }
        // The lock keeps interrupts off, so this thread stays here.
        let me = scheduler::current_tid();
        if rx.idle() {
            rx.seen = timer_current_ticks();
        }
        if rx.dispatcher.is_some() {
            let control: Vec<_> = rx
                .pending
                .extract_if(first.., |(_, p)| neighbor_reply(p))
                .collect();
            rx.pending.truncate(MAX_PENDING);
            if control.is_empty() {
                return true;
            }
            rx.helpers.push(me);
            drop(rx);
            for (at, frame) in control {
                ethernet::handle_frame_at(&frame, at);
            }
            let mut rx = RX.lock();
            if let Some(at) = rx.helpers.iter().position(|tid| *tid == me) {
                rx.helpers.swap_remove(at);
            }
            return true;
        }
        rx.dispatcher = Some(me);
        (core::mem::take(&mut rx.pending), ended)
    };
    report(ended);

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

/// Hold the dispatcher idle throughout the network identity change.
pub(crate) fn switch_idle(f: impl FnOnce() -> bool) -> bool {
    let mut rx = RX.lock();
    let ended = rx.drop_ended_threads();
    let done = rx.idle() && rx.pending.is_empty() && f();
    drop(rx);
    report(ended);
    done
}

#[cfg(feature = "kunit")]
pub(crate) mod check {
    use super::*;
    use core::sync::atomic::{AtomicU32, Ordering};

    static HOLDER: AtomicU32 = AtomicU32::new(0);

    /// Takes the turn, as a dispatcher and as a helper, and keeps it.
    extern "C" fn hold() {
        {
            let mut rx = RX.lock();
            let me = scheduler::current_tid();
            rx.dispatcher = Some(me);
            rx.helpers.push(me);
            rx.seen = timer_current_ticks();
            // Too short for a frame, so nobody else handles it.
            rx.pending.push((None, alloc::vec![0; 8]));
            HOLDER.store(me, Ordering::Release);
        }
        loop {
            scheduler::sleep_until(timer_current_ticks().wrapping_add(1));
        }
    }

    fn wait(ticks: u32, done: impl Fn() -> bool) -> bool {
        let start = timer_current_ticks();
        while !done() {
            if timer_current_ticks().wrapping_sub(start) > ticks {
                return false;
            }
            scheduler::sleep_until(timer_current_ticks().wrapping_add(1));
        }
        true
    }

    /// A program ends while one of its threads delivers frames.
    pub(crate) fn ended_dispatcher(ctx: &mut crate::kunit::TestContext) {
        let second = timer_frequency_hz() as u32;
        scheduler::spawn(hold, 100, "kunit/net_hold");
        ctx.expect_true(wait(2 * second, || HOLDER.load(Ordering::Acquire) != 0), "the thread has the turn");
        let holder = HOLDER.load(Ordering::Acquire);
        let holds = || RX.lock().dispatcher == Some(holder);
        wait(second / 2, || {
            poll_primary_rx();
            !holds()
        });
        ctx.expect_true(holds(), "and keeps it as long as it lives");
        scheduler::kill_thread(holder);
        let free = wait(2 * second, || {
            poll_primary_rx();
            !holds()
        });
        ctx.expect_true(free, "others go on after its end");
        let rx = RX.lock();
        ctx.expect_true(!rx.helpers.contains(&holder), "it is no helper any more");
        ctx.expect_true(!rx.pending.iter().any(|(_, frame)| frame.len() == 8), "what it left is delivered");
    }
}
