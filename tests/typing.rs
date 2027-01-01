//! python3 tests/host_rust.py tests/typing.rs
#[path = "../system/compositor/compositor/src/desktop/typing.rs"]
mod typing;
use typing::Typing;

const A: u32 = 'a' as u32;
const ENTER: u32 = 10;

#[test]
fn the_first_key_after_a_program_ended_arrives() {
    let mut t = Typing::default();
    t.ended(7, 1000);
    assert!(t.passes(A, 0, 1000));
    // Another window got the last key.
    t.typed(3, A, 0, 1000);
    t.ended(7, 1010);
    assert!(t.passes(A, 0, 1020));
}

#[test]
fn the_rest_of_a_word_does_not_reach_the_next_window() {
    let mut t = Typing::default();
    t.typed(7, A, 0, 1000);
    t.ended(7, 1100);
    for now in [1150, 1600, 2100] {
        assert!(!t.passes(A, 1, now));
    }
    assert!(!t.passes(ENTER, 0, 2200), "Enter belongs to the word");
    assert!(t.passes(A, 0, 2800), "after a pause something new begins");
    assert!(t.passes(A, 0, 2801));
}

#[test]
fn a_completed_line_or_a_command_ends_the_word() {
    for (chr, mods) in [(ENTER, 0), (27, 0), ('q' as u32, 2), (0, 0)] {
        let mut t = Typing::default();
        t.typed(7, A, 0, 1000);
        t.typed(7, chr, mods, 1050);
        t.ended(7, 1060);
        assert!(t.passes(A, 0, 1070), "{chr} {mods}");
    }
    // AltGr writes characters.
    let mut t = Typing::default();
    t.typed(7, '@' as u32, 6, 1000);
    t.ended(7, 1060);
    assert!(!t.passes(A, 0, 1070));
}

#[test]
fn commands_pass_and_the_clock_may_wrap() {
    let mut t = Typing::default();
    t.typed(7, A, 0, u32::MAX - 100);
    t.ended(7, u32::MAX - 50);
    assert!(t.passes('c' as u32, 2, u32::MAX - 20));
    assert!(t.passes(0, 4, u32::MAX - 10));
    assert!(!t.passes(A, 0, 100));
    assert!(t.passes(A, 0, 700));
}
