// SPDX-License-Identifier: MIT
//! Host tests: marks for memory that drivers name for their cards.
extern crate alloc;
#[path = "../../../drivers/nt/wddm/cardlists.rs"]
mod cardlists;
use cardlists::{Marks, MOST};

#[test]
fn a_mark_goes_back_once_and_only_from_its_card() {
    let mut marks = Marks::new();
    let (a, b) = (marks.name(1).unwrap(), marks.name(1).unwrap());
    assert!(a != 0 && b != 0 && a != b);
    assert!(!marks.give_back(2, a), "another card");
    assert!(marks.give_back(1, a));
    assert!(!marks.give_back(1, a), "twice");
    assert!(!marks.give_back(1, 0));
    assert_ne!(marks.name(1).unwrap(), a, "a mark is not used again");
}
#[test]
fn an_ended_driver_leaves_nothing() {
    let mut marks = Marks::new();
    let left = marks.name(1).unwrap();
    let other = marks.name(2).unwrap();
    assert_eq!(marks.end(1), 1);
    assert_eq!(marks.end(1), 0);
    assert!(!marks.give_back(1, left));
    assert!(marks.give_back(2, other));
}
#[test]
fn a_card_cannot_use_up_the_room_of_another_one() {
    let mut marks = Marks::new();
    for _ in 0..MOST {
        assert!(marks.name(1).is_some());
    }
    assert!(marks.name(1).is_none());
    assert!(marks.name(2).is_some());
}
