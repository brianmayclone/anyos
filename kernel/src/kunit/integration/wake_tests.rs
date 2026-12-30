//! Many threads that sleep for one message. Senders wake them while they hold
//! the lock of the event bus or pipe, so with interrupts off: all have to come
//! back, and the time must stay far below a tick for as many as a desktop has.
use crate::arch::{hal, x86::pit::rdtsc};
use crate::ipc::event_bus::{self as bus, EventData, WaitStatus, KERNEL};
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::scheduler;
use core::sync::atomic::{AtomicU32, Ordering};

pub static SUITE: TestSuite = TestSuite {
    name: "wake",
    cases: &[TestCase { name: "bus_wakes_all_sleepers", run: bus_wakes_all_sleepers }],
};

const SLEEPERS: u32 = 64;
const ROUNDS: u32 = 5;
static HEARD: AtomicU32 = AtomicU32::new(0);
static ENDED: AtomicU32 = AtomicU32::new(0);

fn channel() -> u32 {
    bus::channel_create(b"kunit-sleepers")
}

fn soon() -> u32 {
    hal::timer_current_ticks().wrapping_add(5000)
}

extern "C" fn sleeper() {
    let (channel, tid) = (channel(), scheduler::current_tid());
    let sub = bus::channel_subscribe(channel, 0, KERNEL, false);
    for _ in 0..ROUNDS {
        // Without a wake-up the time limit ends the round and nothing is heard.
        if matches!(bus::channel_register_waiter_and_block(channel, sub, KERNEL, tid, soon()), WaitStatus::Blocked) {
            scheduler::schedule();
        }
        bus::channel_finish_wait(channel, sub, KERNEL, tid);
        if bus::channel_poll(channel, sub, KERNEL).is_some() {
            HEARD.fetch_add(1, Ordering::AcqRel);
        }
    }
    bus::channel_unsubscribe(channel, sub, KERNEL);
    ENDED.fetch_add(1, Ordering::AcqRel);
    scheduler::exit_current(0);
}

/// Give the others up to three seconds, less than their own time limit.
fn reaches(count: impl Fn() -> u32, wanted: u32) -> bool {
    let start = hal::timer_current_ticks();
    while count() < wanted {
        if hal::timer_current_ticks().wrapping_sub(start) > 3000 {
            return false;
        }
        scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(2));
    }
    true
}

fn bus_wakes_all_sleepers(ctx: &mut TestContext) {
    for _ in 0..SLEEPERS {
        scheduler::spawn(sleeper, 100, "kunit-sleeper");
    }
    let channel = channel();
    let mut took = [0u64; ROUNDS as usize];
    for (round, took) in took.iter_mut().enumerate() {
        // Registered under the lock of the bus, and marked as blocked with it.
        ctx.expect_true(reaches(|| bus::channel_sleepers(channel) as u32, SLEEPERS), "all of them sleep");
        let start = rdtsc();
        bus::channel_emit(channel, KERNEL, EventData::new(bus::EVT_CUSTOM, round as u32, 0, 0, 0));
        *took = rdtsc().wrapping_sub(start);
        ctx.expect_true(reaches(|| HEARD.load(Ordering::Acquire), SLEEPERS * (round as u32 + 1)), "one message wakes all of them");
    }
    took.sort_unstable();
    let us = |cycles: u64| cycles.saturating_mul(1_000_000) / crate::arch::x86::pit::tsc_hz().max(1);
    crate::serial_println!("[kunit] one message to {} sleepers: best {} us, median {} us, worst {} us",
        SLEEPERS, us(took[0]), us(took[took.len() / 2]), us(took[took.len() - 1]));
    ctx.expect_true(reaches(|| ENDED.load(Ordering::Acquire), SLEEPERS), "all sleepers have ended");
}
