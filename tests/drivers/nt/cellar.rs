// SPDX-License-Identifier: MIT
//! Memory of drivers that have ended: rustc --edition 2021 --test tests/drivers/nt/cellar.rs
extern crate alloc;
#[path = "../../../drivers/nt/cellar.rs"]
mod cellar;
use cellar::{Cellar, LARGE};

const PLACE: u64 = 0x1000;

#[test]
fn the_next_start_gets_the_same_blocks() {
    let mut all = Cellar::new();
    for start in 0..12 {
        for i in 1..=3 {
            match all.take(PLACE, i * LARGE) {
                Some(block) => assert!(start != 0 && block == i << 20),
                None => {
                    assert_eq!(start, 0);
                    all.given(PLACE, i << 20, i * LARGE);
                }
            }
        }
        assert_eq!(all.take(PLACE, LARGE), None);
        assert_eq!(all.ended(PLACE), [(1 << 20, LARGE), (2 << 20, 2 * LARGE), (3 << 20, 3 * LARGE)]);
    }
}

#[test]
fn others_never_get_them() {
    let mut all = Cellar::new();
    all.given(PLACE, 1 << 20, LARGE);
    assert_eq!(all.take(PLACE, LARGE), None, "still in use");
    all.ended(PLACE);
    assert_eq!(all.take(PLACE + 1, LARGE), None, "another driver");
    assert_eq!(all.take(PLACE, LARGE + 1), None, "another size");
    assert!(!all.freed(1 << 20), "freed by nobody while it waits");
    assert_eq!(all.take(PLACE, LARGE), Some(1 << 20));
    assert!(all.freed(1 << 20), "its new owner can");
    assert!(all.ended(PLACE).is_empty());
}

#[test]
fn what_the_driver_frees_is_gone() {
    let mut all = Cellar::new();
    all.given(PLACE, 1 << 20, LARGE);
    assert!(all.freed(1 << 20));
    assert!(all.freed(5 << 20), "one that was never in the book");
    assert!(all.ended(PLACE).is_empty());
    assert_eq!(all.take(PLACE, LARGE), None);
}
