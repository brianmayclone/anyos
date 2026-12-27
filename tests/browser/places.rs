extern crate alloc;

#[path = "../../apps/surf/src/places.rs"]
mod places;

use places::Places;

/// Two pages, the first one left at 900.
fn two_pages() -> Places {
    let mut places = Places::default();
    places.added(0);
    places.show(Some(0), false, 0, 0);
    places.leave(Some(900));
    places.added(1);
    places.show(Some(1), false, 0, 0);
    places
}

#[test]
fn a_new_page_stays_at_its_top() {
    let mut places = two_pages();
    assert!(!places.waiting());
    assert_eq!(places.step(0, 5000, 10), None);
}

#[test]
fn going_back_returns_once_the_page_is_long_enough() {
    let mut places = two_pages();
    places.leave(Some(40));
    places.show(Some(0), true, 0, 100);
    assert_eq!(places.step(0, 300, 150), None);
    assert_eq!(places.step(0, 2000, 200), Some(900));
    assert!(!places.waiting());
    // And forward again.
    places.leave(Some(900));
    places.show(Some(1), true, 0, 300);
    assert_eq!(places.step(0, 2000, 350), Some(40));
}

#[test]
fn a_page_that_became_shorter_ends_at_its_bottom() {
    let mut places = two_pages();
    places.show(Some(0), true, 0, 100);
    assert_eq!(places.step(0, 300, 8099), None);
    assert_eq!(places.step(0, 300, 8100), Some(300));
}

#[test]
fn whoever_scrolls_meanwhile_is_not_pulled_away() {
    let mut places = two_pages();
    places.show(Some(0), true, 0, 100);
    assert_eq!(places.step(120, 2000, 200), None);
    assert!(!places.waiting());
}

#[test]
fn a_place_not_reached_yet_is_kept() {
    let mut places = two_pages();
    places.show(Some(0), true, 0, 100);
    places.leave(Some(0));
    places.show(Some(0), true, 0, 200);
    assert_eq!(places.step(0, 2000, 250), Some(900));
}

#[test]
fn pages_that_restore_themselves_are_left_alone() {
    let mut places = two_pages();
    places.leave(None);
    places.show(Some(1), true, 0, 100);
    assert!(!places.waiting());
}

#[test]
fn a_new_entry_drops_the_ones_behind_it() {
    let mut places = two_pages();
    places.leave(Some(70));
    places.show(Some(0), true, 0, 0);
    places.leave(Some(10));
    places.added(1);
    places.show(Some(1), true, 0, 0);
    assert!(!places.waiting());
}
