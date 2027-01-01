//! python3 tests/host_rust.py tests/typing.rs
extern crate alloc;
#[path = "../system/compositor/compositor/src/desktop/typing.rs"]
mod typing;
use typing::Typing;

const A: u32 = 'a' as u32;
const ENTER: u32 = 13;
const SHIFT_KEY: u32 = 0x2A;

fn signed_in() -> Typing {
    let mut t = Typing::default();
    t.restart(true);
    t
}

/// A word is begun in window 7.
fn begun() -> Typing {
    let mut t = signed_in();
    t.typed(7, 30, A, 0, 1000);
    t
}

#[test]
fn the_first_key_after_a_program_ended_arrives() {
    let mut t = signed_in();
    t.ended(7, 1000);
    assert!(t.passes(30, A, 0, 1000));
    // Another window got the last key.
    t.typed(3, 30, A, 0, 1000);
    t.ended(7, 1010);
    assert!(t.passes(31, A, 0, 1020));
}

#[test]
fn the_rest_of_a_word_does_not_reach_the_next_window() {
    let mut t = begun();
    t.ended(7, 1100);
    for now in [1150, 1600, 2100] {
        assert!(!t.passes(31, A, 1, now));
    }
    assert!(!t.passes(28, ENTER, 0, 2200), "Enter belongs to the word");
    assert!(t.passes(32, A, 0, 2800), "after a pause something new begins");
    assert!(t.passes(33, A, 0, 2801));
}

#[test]
fn capitals_and_corrections_do_not_end_a_word() {
    // Shift, AltGr, caps lock and arrows have no character.
    for (key, mods) in [(SHIFT_KEY, 1), (0x138, 16), (0x3A, 8), (0x14B, 0)] {
        let mut t = begun();
        t.typed(7, key, 0, mods, 1500);
        t.ended(7, 1510);
        assert!(!t.passes(46, 'C' as u32, 1, 2000), "{key:x}");
    }
    // Backspace, Tab and Delete
    for chr in [8, 9, 127] {
        let mut t = begun();
        t.typed(7, 14, chr, 0, 1050);
        t.ended(7, 1060);
        assert!(!t.passes(46, A, 0, 1070), "{chr}");
    }
    // Shift alone begins no word.
    let mut t = signed_in();
    t.typed(7, SHIFT_KEY, 0, 1, 1000);
    t.ended(7, 1010);
    assert!(t.passes(46, 'C' as u32, 1, 1020));
}

#[test]
fn shift_keeps_a_cut_word_going() {
    let mut t = begun();
    t.ended(7, 1100);
    assert!(t.passes(SHIFT_KEY, 0, 1, 1500));
    assert!(!t.passes(46, 'C' as u32, 1, 2000));
}

#[test]
fn a_completed_line_or_a_command_ends_the_word() {
    for (chr, mods) in [(ENTER, 0), (10, 0), (27, 0), ('q' as u32, 2)] {
        let mut t = begun();
        t.typed(7, 16, chr, mods, 1050);
        t.ended(7, 1060);
        assert!(t.passes(31, A, 0, 1070), "{chr} {mods}");
    }
    // AltGr writes characters, also as Ctrl and Alt.
    for mods in [6, 16, 18] {
        let mut t = signed_in();
        t.typed(7, 16, '@' as u32, mods, 1000);
        t.ended(7, 1060);
        assert!(!t.passes(31, A, 0, 1070), "{mods}");
    }
}

#[test]
fn a_dropped_key_is_released_unseen() {
    let mut t = begun();
    t.ended(7, 1100);
    assert!(!t.passes(31, A, 0, 1200));
    // Both long after the pause: one the old window got, one nobody got.
    assert!(!t.released(30));
    assert!(!t.released(31));
    assert!(t.passes(31, A, 0, 5000));
    t.typed(3, 31, A, 0, 5000);
    assert!(t.released(31));
    assert!(t.released(SHIFT_KEY));
}

#[test]
fn a_key_that_stays_down_does_not_begin_something_new() {
    let mut t = signed_in();
    t.typed(7, 28, ENTER, 0, 1000);
    t.ended(7, 1100);
    assert!(!t.passes(28, ENTER, 0, 1500));
    assert!(!t.passes(28, ENTER, 0, 1530));
    assert!(t.passes(31, A, 0, 1540), "another key arrives");
    assert!(!t.released(28));
    assert!(t.passes(28, ENTER, 0, 1600));
}

#[test]
fn a_lost_release_does_not_block_a_key() {
    let mut t = begun();
    t.ended(7, 1100);
    assert!(t.passes(30, A, 0, 1700));
    for key in 100..200 {
        t.typed(3, key, A, 0, 2000);
    }
    assert!(t.released(199));
}

#[test]
fn commands_pass_and_the_clock_may_wrap() {
    let mut t = signed_in();
    t.typed(7, 30, A, 0, u32::MAX - 100);
    t.ended(7, u32::MAX - 50);
    assert!(t.passes(46, 'c' as u32, 2, u32::MAX - 20));
    assert!(!t.passes(31, A, 0, 100));
    assert!(t.passes(31 + 1, A, 0, 700));
}

#[test]
fn signing_out_lifts_the_block() {
    let mut t = begun();
    t.ended(7, 1100);
    assert!(!t.passes(31, A, 0, 1150));
    t.restart(false);
    // The sign-in screen gets every key at once, also one that is still down.
    assert!(t.passes(31, A, 0, 1160));
    assert!(t.released(31) && t.released(30));
    // It closes in the middle of a word: nothing is kept for the session.
    t.typed(9, 32, A, 0, 1200);
    t.ended(9, 1210);
    assert!(t.passes(33, A, 0, 1220));
    t.restart(true);
    assert!(t.passes(33, A, 0, 1230) && t.released(32));
}
