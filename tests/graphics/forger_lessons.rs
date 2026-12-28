//! The introduction of Forger and its list of keys, without a window.
#![allow(dead_code)]
#[path = "../../apps/forger/src/keys.rs"]
mod keys;
#[path = "../../apps/forger/src/lessons.rs"]
mod lessons;

use lessons::{Deed, Lessons, Pose, ALL, LESSONS};

const START: Pose = Pose { place: [0.5, 70.0, 0.5], gaze: [0.0, 0.0], slot: 0 };

fn next(l: &Lessons) -> Option<Deed> {
    l.next().map(|(_, l)| l.deed)
}

#[test]
fn somebody_new_learns_one_thing_after_the_other() {
    let mut l = Lessons::new(0);
    let mut pose = START;
    assert_eq!(next(&l), Some(Deed::Look));
    l.watch(pose);
    for _ in 0..40 {
        pose.gaze[0] += 0.05;
        l.watch(pose);
    }
    assert_eq!(next(&l), Some(Deed::Walk));
    for _ in 0..100 {
        pose.place[2] -= 0.07;
        l.watch(pose);
    }
    assert_eq!(next(&l), Some(Deed::Jump));
    assert!(l.did(Deed::Jump, 1.0));
    assert!(!l.did(Deed::Jump, 1.0), "a held key is one jump");
    assert_eq!(next(&l), Some(Deed::Dig));
    assert!(l.did(Deed::Dig, 1.0));
    pose.slot = 3;
    assert!(l.watch(pose));
    assert!(l.did(Deed::Put, 1.0));
    assert!(l.did(Deed::Supplies, 1.0));
    assert_eq!(next(&l), Some(Deed::Keys));
    assert!(l.did(Deed::Keys, 1.0));
    assert_eq!((next(&l), l.done), (None, ALL));
}

#[test]
fn what_was_done_early_is_not_asked_again() {
    let mut l = Lessons::new(0);
    assert!(l.did(Deed::Supplies, 1.0) && !l.did(Deed::Supplies, 1.0));
    for deed in [Deed::Look, Deed::Walk, Deed::Jump, Deed::Dig, Deed::Choose, Deed::Put] {
        l.did(deed, 10.0);
    }
    assert_eq!(next(&l), Some(Deed::Keys));
    // Kept over the end of the game.
    assert_eq!(next(&Lessons::new(l.done)), Some(Deed::Keys));
}

#[test]
fn a_rescue_is_no_walk_and_standing_teaches_nothing() {
    let mut l = Lessons::new(0);
    l.watch(START);
    l.watch(Pose { place: [300.0, 90.0, -80.0], gaze: [6.2, 0.0], ..START });
    l.watch(START);
    for _ in 0..1000 {
        l.watch(START);
    }
    assert_eq!((next(&l), l.done), (Some(Deed::Look), 0));
}

#[test]
fn every_step_has_its_own_bit_and_every_text_a_translation() {
    assert_eq!(LESSONS.len(), 8);
    let texts = std::fs::read_to_string("sysroot/System/translations/de.json").unwrap();
    let known = |text: &str| assert!(texts.contains(&format!("\"{text}\": ")), "no German for {text:?}");
    let plain = |key: &&&str| key.len() > 3 && !key.starts_with('1');
    for l in &LESSONS {
        known(l.name);
        known(l.hint);
        l.keys.iter().filter(plain).for_each(|k| known(k));
    }
    for group in keys::COLUMNS.iter().copied().flatten() {
        known(group.name);
        for line in group.lines {
            known(line.does);
            line.keys.iter().filter(plain).for_each(|k| known(k));
        }
    }
}

#[test]
fn fingers_have_words_of_their_own_for_every_step() {
    let touch = include_str!("../../apps/forger/src/touch/words.rs");
    let words = touch.split("const WORDS").nth(1).and_then(|t| t.split("];").next()).expect("the list of words");
    for lesson in &LESSONS {
        assert!(words.contains(&format!("    ({:?}, ", lesson.hint)), "touch/words.rs has nothing for: {}", lesson.hint);
    }
}
