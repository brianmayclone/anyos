// SPDX-License-Identifier: MIT
//! Places of driver images: rustc --edition 2021 --test tests/drivers/nt/places.rs
extern crate alloc;
#[path = "../../../drivers/nt/places.rs"]
mod places;
use places::{Places, Refused, Rest, MOST_LEFT, SMALL};

const CARD: places::Card = (1, 0, 0);
const OTHER: places::Card = (2, 0, 0);
const FILE: places::Hash = [1; 32];
const NEWER: places::Hash = [2; 32];
const LARGE: usize = SMALL / 2;
const GOOD: Rest = Rest { unloaded: true, broken: false, threads: 0, quiet: true, reset: false };

fn ended(all: &mut Places, at: u64, rest: Rest) {
    if all.end(at, &rest).is_some() {
        all.free(at);
    }
}

#[test]
fn twelve_starts_at_one_place() {
    let (mut all, mut next) = (Places::new(), 0);
    for i in 0..12 {
        let got = all.take(CARD, &FILE, 100, || { next += 1; Some(next) });
        assert_eq!(got, Ok((1, i != 0)));
        ended(&mut all, 1, GOOD);
    }
    assert_eq!((next, all.left(CARD)), (1, 0));
}

#[test]
fn only_the_same_file_on_the_same_card() {
    let mut all = Places::new();
    all.take(CARD, &FILE, 100, || Some(1)).unwrap();
    ended(&mut all, 1, GOOD);
    assert_eq!(all.take(CARD, &NEWER, 100, || Some(2)), Ok((2, false)));
    assert_eq!(all.take(OTHER, &FILE, 100, || Some(3)), Ok((3, false)));
    assert_eq!(all.take(CARD, &FILE, 101, || Some(4)), Ok((4, false)));
    assert_eq!(all.take(CARD, &FILE, 100, || Some(5)), Ok((1, true)));
}

#[test]
fn a_place_in_use_is_given_once() {
    let mut all = Places::new();
    all.take(CARD, &FILE, 100, || Some(1)).unwrap();
    assert_eq!(all.take(CARD, &FILE, 100, || Some(2)), Ok((2, false)));
    assert_eq!(all.end(1, &GOOD), Some(100));
    // Its memory is still there.
    assert_eq!(all.take(CARD, &FILE, 100, || Some(3)), Ok((3, false)));
    assert_eq!(all.end(1, &GOOD), None);
    all.free(2);
    assert_eq!(all.take(CARD, &FILE, 100, || Some(4)), Ok((4, false)));
}

#[test]
fn whatever_may_still_run_keeps_its_image() {
    for rest in [
        Rest { unloaded: false, ..GOOD }, Rest { broken: true, ..GOOD }, Rest { threads: 1, ..GOOD },
        Rest { quiet: false, ..GOOD },
    ] {
        let mut all = Places::new();
        for i in 0..MOST_LEFT as u64 {
            assert_eq!(all.take(CARD, &FILE, LARGE, || Some(i)), Ok((i, false)));
            assert_eq!(all.end(i, &rest), None);
        }
        assert_eq!(all.take(CARD, &FILE, LARGE, || unreachable!()), Err(Refused::Left));
        assert_eq!(all.take(CARD, &NEWER, LARGE, || unreachable!()), Err(Refused::Left));
        assert_eq!(all.take(OTHER, &FILE, LARGE, || Some(9)), Ok((9, false)));
    }
}

#[test]
fn one_that_was_cut_off_leaves_a_place_if_its_card_was_reset() {
    let cut = Rest { unloaded: false, broken: true, reset: true, ..GOOD };
    let mut all = Places::new();
    for i in 0..12 {
        assert_eq!(all.take(CARD, &FILE, LARGE, || Some(1)), Ok((1, i != 0)));
        ended(&mut all, 1, cut);
    }
    for rest in [Rest { threads: 1, ..cut }, Rest { quiet: false, ..cut }] {
        assert_eq!(all.take(CARD, &FILE, LARGE, || unreachable!()), Ok((1, true)));
        assert_eq!(all.end(1, &rest), None);
        all.free(1);
    }
}

#[test]
fn small_ones_count_by_their_size() {
    let mut all = Places::new();
    for i in 0..17 {
        assert_eq!(all.take(CARD, &FILE, 1 << 20, || Some(i)), Ok((i, false)));
        assert_eq!(all.end(i, &Rest::default()), None);
    }
    assert_eq!(all.take(CARD, &FILE, 1 << 20, || unreachable!()), Err(Refused::Left));
}

#[test]
fn no_address_left() {
    let mut all = Places::new();
    assert_eq!(all.take(CARD, &FILE, 100, || None), Err(Refused::Full));
    assert_eq!(all.take(CARD, &FILE, 100, || Some(1)), Ok((1, false)));
}
