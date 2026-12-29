//! A caller of a file system in user space sleeps without a time limit. The
//! answer may come at any moment, also between its last look and its sleep.
//! That gap is too short to meet it here for sure, the test passes without the
//! common lock too. It covers the exchange itself and the end of a session.
use crate::arch::hal;
use crate::fs::fuse::{FuseSession, PendingReply};
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::{sync::Arc, vec};
use core::sync::atomic::{AtomicU32, Ordering};

pub static SUITE: TestSuite = TestSuite {
    name: "fuse",
    cases: &[TestCase { name: "answers_wake_the_caller", run: answers_wake_the_caller }],
};

const ROUNDS: u32 = 4000;
/// Ticks without a new request after which the caller counts as stuck
const PATIENCE: u32 = 2000;
static SESSION: Spinlock<Option<Arc<FuseSession>>> = Spinlock::new(None);
static HEARD: AtomicU32 = AtomicU32::new(0);

extern "C" fn caller() {
    let session = SESSION.lock().clone();
    if let Some(session) = session {
        for round in 0..ROUNDS {
            let body = round.to_le_bytes().to_vec();
            if session.enqueue_and_wait(body.clone()) != Ok(body) {
                break;
            }
            HEARD.fetch_add(1, Ordering::AcqRel);
        }
        // Nobody answers this one. The end of the session has to wake it.
        if session.enqueue_and_wait(vec![0]).is_err() {
            HEARD.fetch_add(1, Ordering::AcqRel);
        }
    }
    scheduler::exit_current(0);
}

fn answers_wake_the_caller(ctx: &mut TestContext) {
    let session = Arc::new(FuseSession::new());
    *SESSION.lock() = Some(session.clone());
    scheduler::spawn(caller, 100, "kunit-fuse");
    let now = hal::timer_current_ticks;
    let mut since = now();
    let mut answered = 0;
    while answered < ROUNDS && now().wrapping_sub(since) < PATIENCE {
        let Some(request) = session.pop_request() else {
            // The caller may need this processor.
            if now().wrapping_sub(since) > 1 {
                scheduler::sleep_until(now().wrapping_add(1));
            }
            core::hint::spin_loop();
            continue;
        };
        // Move the answer across the way of the caller into its sleep.
        for _ in 0..answered % 512 {
            core::hint::spin_loop();
        }
        let _ = session.deliver_reply(PendingReply { unique: request.unique, body: request.body });
        answered += 1;
        since = now();
    }
    let waits = |heard| {
        let start = now();
        while HEARD.load(Ordering::Acquire) < heard && now().wrapping_sub(start) < PATIENCE {
            scheduler::sleep_until(now().wrapping_add(2));
        }
        HEARD.load(Ordering::Acquire)
    };
    ctx.expect_eq(waits(ROUNDS), ROUNDS, "each answer wakes the caller");
    scheduler::sleep_until(now().wrapping_add(20));
    session.close();
    ctx.expect_eq(waits(ROUNDS + 1), ROUNDS + 1, "the end of the session wakes the caller");
    *SESSION.lock() = None;
}
