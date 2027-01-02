// SPDX-License-Identifier: MIT
//! A driver can still complete new work while waiting for an older callback.
extern crate alloc;
#[path = "../../../drivers/nt/workers/active.rs"]
mod active;
use active::Active;

#[test]
fn completions_do_not_hide_an_older_callback() {
    let mut work = Active::new();
    work.begin(10, 100);
    for now in 101..1001 {
        work.begin(20, now);
        work.end(20);
    }
    assert_eq!(work.sample(1100), (1, 10, 1000));
    work.end(10);
    assert_eq!(work.sample(1200), (0, 0, 0));
}

#[test]
fn handles_a_full_pool_and_thread_reuse() {
    let mut work = Active::new();
    for thread in 1..=64 {
        work.begin(thread, 99 + thread as u64);
    }
    assert_eq!(work.sample(200), (64, 1, 100));
    work.end(1);
    work.begin(1, 200);
    assert_eq!(work.sample(201), (64, 2, 100));
    assert_eq!(work.sample(0), (64, 2, 0));
}
