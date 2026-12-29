//! Fetches frames from adapters that do not announce them.
//!
//! Programs fetch frames while they use the network. In between, a frame for
//! somebody else, such as a ping from outside, waited for the next program
//! unless the interrupt of the adapter arrived. Some adapters have none, and
//! on computers without the old interrupt lines the others can be silent too.
use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
use super::primary_rx::{become_worker, poll_as_worker, rest};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// How often to look: seldom, and often for a while after a frame that nobody
/// had announced.
struct Pace {
    /// Rounds left at the quick pace
    quick: u32,
}

/// Milliseconds between two looks
const SELDOM: u64 = 50;
const OFTEN: u64 = 10;
/// Two seconds
const QUICK_ROUNDS: u32 = 200;

impl Pace {
    fn next(&mut self, found: bool) -> u64 {
        self.quick = if found { QUICK_ROUNDS } else { self.quick.saturating_sub(1) };
        if self.quick > 0 { OFTEN } else { SELDOM }
    }
}

/// The worker has found frames lately that nobody had announced.
static FOUND: AtomicBool = AtomicBool::new(false);

/// Whether a program may sleep until its data arrives. With an adapter that
/// does not announce frames it has to look for them itself, as the worker
/// looks too seldom for a fast connection.
pub(crate) fn wakes() -> bool {
    super::primary_rx::announced() && !FOUND.load(Relaxed)
}

pub extern "C" fn run() {
    let mut pace = Pace { quick: 0 };
    let mut links = timer_current_ticks();
    become_worker();
    loop {
        let taken = super::recover(crate::task::scheduler::has_ended);
        if taken != 0 {
            super::health::TAKEN_BACK.fetch_add(taken as u32, Relaxed);
            crate::serial_println!("  Network: a program ended while it received, reception goes on");
        }
        let found = poll_as_worker();
        let now = timer_current_ticks();
        if now.wrapping_sub(links) >= (timer_frequency_hz() / 10) as u32 {
            links = now;
            #[cfg(target_arch = "x86_64")]
            crate::drivers::network::virtio_net::refresh_link(now, timer_frequency_hz() as u32);
            crate::drivers::network::refresh_links();
            #[cfg(target_arch = "x86_64")]
            crate::drivers::network::tend((u64::from(now) * 1000 / timer_frequency_hz()) as u32);
        }
        // Acknowledgements and repeated segments are due as well.
        super::maintain(&super::namespace::current());
        let pause = pace.next(found);
        FOUND.store(pace.quick > 0, Relaxed);
        let ticks = (pause * timer_frequency_hz() / 1000).max(1);
        rest(timer_current_ticks().wrapping_add(ticks as u32));
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    let mut pace = Pace { quick: 0 };
    ctx.expect_true(pace.next(false) == SELDOM, "seldom while nothing arrives");
    ctx.expect_true(pace.next(true) == OFTEN, "often after a frame");
    let quick = (0..QUICK_ROUNDS * 2).take_while(|_| pace.next(false) == OFTEN).count();
    ctx.expect_true(quick as u32 == QUICK_ROUNDS - 1, "for two seconds");
    ctx.expect_true(pace.next(false) == SELDOM, "then seldom again");
}
