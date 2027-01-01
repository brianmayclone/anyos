// SPDX-License-Identifier: MIT
//! Reports of a card: rustc --edition 2021 --test tests/drivers/nt/reports.rs
extern crate alloc;
#[path = "../../../drivers/nt/wddm/reports.rs"]
mod reports;
use reports::Waiting;

/// The engine of a card does not start while a report waits, and the control thread goes on
/// for a while. It may sleep then, also when the card reports more.
#[test]
fn without_an_engine_the_thread_sleeps() {
    let mut all = Waiting::new(4);
    all.want(true);
    all.add(1);
    assert!(all.any());
    all.want(false);
    assert!(!all.any());
    all.add(2);
    assert!(!all.any());
    // The next engine does not get what was meant for the one before.
    all.want(true);
    assert_eq!(all.take(), (None, 0));
    all.add(3);
    assert_eq!(all.take(), (Some(3), 0));
}

#[test]
fn in_order_and_never_more_than_fit() {
    let mut all = Waiting::new(2);
    all.want(true);
    (0..5).for_each(|i| all.add(i));
    assert_eq!(all.take(), (Some(0), 3));
    assert_eq!(all.take(), (Some(1), 0));
    assert_eq!(all.take(), (None, 0));
    assert!(!all.any());
}
