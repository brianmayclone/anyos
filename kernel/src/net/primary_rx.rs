//! Preserve the primary NIC's receive order across IRQ and syscall polling.
//!
//! The driver lock orders removal from the ring, but two CPUs processing
//! their own batches can still deliver later frames to TCP first. Hand off
//! each batch to a single dispatcher, with no locks held during delivery.
//!
//! The dispatcher is whatever thread happened to poll. A thread that is ended
//! from outside never runs again, also in the middle of a batch. The receive
//! worker therefore takes the role back from ended threads.
//!
//! It can also be an interrupt, on top of any thread. While frames keep
//! coming, that CPU would do nothing else, not even count time. So whoever
//! polls delivers a limited number, and the worker goes on with the rest.
//!
//! An adapter can take long to hand out its frames. Only one CPU asks at a
//! time, and the others do not wait for it: they leave a note, and it asks
//! once more. The queue itself is only locked for moments. If somebody else
//! uses the adapter for long, such as to send, the worker asks it later.

use super::ethernet;
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler::{self, current_tid};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

struct RxQueue {
    /// Thread that delivers, or that an interrupt delivers on top of
    dispatcher: Option<u32>,
    /// The worker is the dispatcher, but has not begun yet.
    handed: bool,
    /// The same for replies of neighbours during a delivery
    control: Vec<u32>,
    pending: Vec<Received>,
}
/// Lists that are kept for their memory
struct Fetch {
    batch: Vec<Vec<u8>>,
    frames: Vec<Received>,
}
/// A frame, and the adapter unless it was the preferred one
type Received = (Option<[u8; 6]>, Vec<u8>);

static RX: Spinlock<RxQueue> = Spinlock::new(RxQueue {
    dispatcher: None,
    handed: false,
    control: Vec::new(),
    pending: Vec::new(),
});
/// Held while the adapters are asked, and until their frames are in the
/// queue, which keeps the order. Always taken before the queue. A thread
/// that holds it cannot be ended.
static FETCH: Spinlock<Fetch> = Spinlock::new(Fetch { batch: Vec::new(), frames: Vec::new() });
/// Somebody wanted to ask while another CPU did.
static AGAIN: AtomicBool = AtomicBool::new(false);
/// An adapter was in use for too long, and the worker has to ask it.
static LATER: AtomicBool = AtomicBool::new(false);
/// How often one caller asks again for others
const ROUNDS: usize = 4;

// Keep the software backlog bounded like the VirtIO receive queue.
const MAX_PENDING: usize = 2048;
/// Frames that somebody delivers who only happened to poll
const MOST: usize = 256;
/// The worker has other work now and then.
const MOST_OF_WORKER: usize = 4096;
/// Thread of the worker, 0 without one. Then nobody can take over.
static WORKER: AtomicU32 = AtomicU32::new(0);
/// An interrupt has brought frames.
static ANNOUNCED: AtomicBool = AtomicBool::new(false);

/// Whether an adapter tells by itself that frames have arrived. Otherwise
/// somebody has to look all the time.
pub(super) fn announced() -> bool {
    ANNOUNCED.load(Ordering::Relaxed)
}

/// Another adapter has to show first that it tells.
pub(crate) fn other_adapter() {
    ANNOUNCED.store(false, Ordering::Relaxed);
}

pub(super) fn become_worker() {
    WORKER.store(current_tid(), Ordering::Release);
}
/// Let the worker sleep until a tick, unless frames wait for it.
pub(super) fn rest(until: u32) {
    {
        let rx = RX.lock();
        if rx.handed || AGAIN.load(Ordering::SeqCst) {
            return;
        }
        let until = if LATER.load(Ordering::SeqCst) {
            crate::arch::hal::timer_current_ticks().wrapping_add(1)
        } else {
            until
        };
        // Still under the lock, so that nobody hands over in between.
        scheduler::prepare_to_block_until(until);
    }
    scheduler::schedule();
}

fn neighbor_reply(frame: &[u8]) -> bool {
    // ACK transmission can call arp::resolve or ndp::resolve, both of
    // which poll recursively. Their control traffic must still progress.
    matches!(frame.get(12..14), Some([0x08, 0x06]))
        || (matches!(frame.get(12..14), Some([0x86, 0xdd])) && frame.get(20) == Some(&58))
}

/// Returns whether an adapter had frames.
pub(crate) fn poll_primary_rx() -> bool {
    poll(false)
}
/// The same for the worker, which goes on with what others left. An interrupt
/// on top of it has the same thread, so the caller has to tell.
pub(super) fn poll_as_worker() -> bool {
    poll(true)
}
fn poll(as_worker: bool) -> bool {
    let mut found = false;
    for _ in 0..ROUNDS {
        // Before the attempt: whoever holds the lock now looks at it later.
        AGAIN.store(true, Ordering::SeqCst);
        found |= poll_once(as_worker);
        if found && !as_worker && !crate::arch::hal::interrupts_enabled() {
            ANNOUNCED.store(true, Ordering::Relaxed);
        }
        // Taken by us, and nobody came since, or somebody else asks now.
        if !AGAIN.load(Ordering::SeqCst) || FETCH.is_locked() {
            return found;
        }
    }
    wake_worker(as_worker);
    found
}
fn wake_worker(as_worker: bool) {
    let worker = WORKER.load(Ordering::Acquire);
    if worker != 0 && !as_worker && !scheduler::try_wake_thread(worker) {
        scheduler::deferred_wake(worker);
    }
}
fn poll_once(as_worker: bool) -> bool {
    let mut packets = {
        let mut fetch = FETCH.try_lock();
        if let Some(fetch) = &mut fetch {
            AGAIN.store(false, Ordering::SeqCst);
            {
                let rx = RX.lock();
                if (rx.dispatcher.is_none() || as_worker && rx.handed) && rx.control.is_empty() {
                    crate::drivers::network::refresh_primary_identity();
                }
            }
            let Fetch { batch, frames } = &mut **fetch;
            let mut all = crate::drivers::network::poll_rx_into(batch);
            frames.extend(batch.drain(..).map(|frame| (None, frame)));
            all &= crate::drivers::network::poll_others(|mac, more| {
                frames.extend(more.drain(..).map(|frame| (Some(mac), frame)));
            });
            if !LATER.swap(!all, Ordering::SeqCst) && !all {
                wake_worker(as_worker);
            }
        }
        let mut rx = RX.lock();
        if as_worker && core::mem::take(&mut rx.handed) {
            rx.dispatcher = None;
        }
        let first = rx.pending.len();
        if let Some(fetch) = &mut fetch {
            rx.pending.append(&mut fetch.frames);
        }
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
            drop(fetch);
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

    let worker = WORKER.load(Ordering::Acquire);
    let mut left = match worker {
        0 => usize::MAX,
        _ if as_worker => MOST_OF_WORKER,
        _ => MOST,
    };
    loop {
        let now = packets.len().min(left);
        for (at, frame) in packets.drain(..now) {
            ethernet::handle_frame_at(&frame, at);
        }
        left -= now;
        let mut rx = RX.lock();
        // Check for more work and relinquish ownership under the same lock.
        // An IRQ racing the last frame must either hand off or take over.
        if packets.is_empty() && rx.pending.is_empty() {
            rx.dispatcher = None;
            rx.pending = packets;
            return true;
        }
        if left == 0 {
            // These came first.
            packets.append(&mut rx.pending);
            rx.pending = packets;
            rx.dispatcher = Some(worker);
            rx.handed = true;
            drop(rx);
            wake_worker(as_worker);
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
    // Frames on their way to the queue belong to the present identity.
    let _fetch = FETCH.lock();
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

#[cfg(feature = "kunit")]
pub(crate) mod check {
    use super::*;
    use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
    use crate::task::scheduler;
    use core::sync::atomic::{AtomicU32, Ordering};

    static HOLDER: AtomicU32 = AtomicU32::new(0);

    /// Takes the turn, also for replies of neighbours, and keeps it.
    extern "C" fn hold() {
        {
            let mut rx = RX.lock();
            let me = current_tid();
            rx.dispatcher = Some(me);
            rx.control.push(me);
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
        // What the receive worker does, which may run beside this test.
        let turn = || {
            recover(scheduler::has_ended);
            poll_primary_rx();
        };
        wait(second / 2, || {
            turn();
            !holds()
        });
        ctx.expect_true(holds(), "and keeps it as long as it lives");
        scheduler::kill_thread(holder);
        let left = || RX.lock().pending.iter().any(|(_, frame)| frame.len() == 8);
        let free = wait(2 * second, || {
            turn();
            !holds() && !left()
        });
        ctx.expect_true(free, "others go on after its end and deliver what it left");
        ctx.expect_true(!RX.lock().control.contains(&holder), "it is no helper any more");
    }
}
