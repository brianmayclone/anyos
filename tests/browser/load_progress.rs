#[path = "../../apps/surf/src/load_progress.rs"]
mod load_progress;

use load_progress::{Bar, LoadProgress, Stage, STEPS};

#[test]
fn follows_a_page_to_its_end_without_going_back() {
    let mut load = LoadProgress::default();
    assert_eq!(load.follow(0, 1, Stage::Document(0)), Some(Bar::Restart(STEPS[0])));
    assert_eq!(load.follow(10, 1, Stage::Document(0)), None);
    // A redirect starts a new connection.
    assert_eq!(load.follow(20, 1, Stage::Document(2)), Some(Bar::At(STEPS[2])));
    assert_eq!(load.follow(30, 1, Stage::Document(0)), None);
    let mut last = STEPS[2];
    // Scripts add further scripts while the page loads.
    for (at, stage) in [Stage::Parsing, Stage::Parts(4), Stage::Parts(2), Stage::Parts(9), Stage::Parts(1), Stage::Parts(0)].into_iter().enumerate() {
        match load.follow(40 + at as u32, 1, stage) {
            Some(Bar::At(value)) => { assert!(value > last && value < 1000); last = value; }
            None => {}
            other => panic!("{other:?}"),
        }
        assert!(load.loading());
    }
    assert_eq!(last, 950);
    assert_eq!(load.follow(60, 1, Stage::Usable), Some(Bar::Full));
    assert_eq!(load.follow(70, 1, Stage::Usable), None);
    // Pictures and advertisements may still arrive.
    assert_eq!(load.follow(80, 1, Stage::Parts(3)), None);
    assert!(!load.loading() && load.value().is_none());
}

#[test]
fn failures_and_other_navigations_end_cleanly() {
    let mut load = LoadProgress::default();
    load.follow(0, 7, Stage::Document(1));
    assert_eq!(load.follow(5, 7, Stage::Failed), Some(Bar::Gone));
    load.follow(10, 8, Stage::Parts(1));
    assert_eq!(load.follow(20, 9, Stage::Document(0)), Some(Bar::Restart(STEPS[0])));
    assert_eq!(load.follow(30, 10, Stage::Rest), Some(Bar::Gone));
    // A page that was there at once needs no bar.
    assert_eq!(load.follow(40, 11, Stage::Usable), None);
}

#[test]
fn a_page_that_gets_nowhere_loses_its_bar() {
    let mut load = LoadProgress::default();
    let start = u32::MAX - 100;
    load.follow(start, 3, Stage::Parts(2));
    assert_eq!(load.follow(start.wrapping_add(11_999), 3, Stage::Parts(2)), None);
    assert_eq!(load.follow(start.wrapping_add(12_000), 3, Stage::Parts(2)), Some(Bar::Gone));
    assert!(!load.loading());
    assert_eq!(load.follow(start.wrapping_add(20_000), 3, Stage::Usable), None);
    // The tab keeps its ring while the server is silent.
    let mut load = LoadProgress::default();
    load.follow(0, 4, Stage::Document(1));
    assert_eq!(load.follow(12_000, 4, Stage::Document(1)), Some(Bar::Gone));
    assert!(load.loading() && load.value().is_none());
    assert_eq!(load.follow(13_000, 4, Stage::Parsing), None);
    assert_eq!(load.follow(14_000, 4, Stage::Failed), None);
    assert!(!load.loading());
}

#[test]
fn replacing_a_load_resets_the_field_but_a_redirect_keeps_its_progress() {
    let mut load = LoadProgress::default();
    load.follow(0, 1, Stage::Parts(2));
    assert_eq!(load.follow(10, 1, Stage::Parts(1)), Some(Bar::At(700)));
    assert_eq!(load.follow(20, 2, Stage::Document(0)), Some(Bar::Restart(STEPS[0])));
    assert_eq!(load.follow(30, 2, Stage::Document(2)), Some(Bar::At(STEPS[2])));
    assert_eq!(load.follow(40, 2, Stage::Document(0)), None);
    assert_eq!(load.value(), Some(STEPS[2]));
    assert_eq!(load.follow(50, 2, Stage::Usable), Some(Bar::Full));
    // The full bar may still be moving when the next page starts.
    assert_eq!(load.follow(60, 3, Stage::Document(0)), Some(Bar::Restart(STEPS[0])));
}

#[test]
fn an_instant_page_does_not_inherit_the_previous_completion_animation() {
    let mut load = LoadProgress::default();
    load.follow(0, 1, Stage::Parts(2));
    load.follow(1, 1, Stage::Parts(1));
    assert_eq!(load.follow(2, 1, Stage::Usable), Some(Bar::Full));
    assert_eq!(load.follow(3, 2, Stage::Usable), None);
    assert_eq!(load.follow(4, 3, Stage::Document(0)), Some(Bar::Restart(STEPS[0])));
    assert_eq!(load.follow(5, 3, Stage::Document(0)), None);
}
