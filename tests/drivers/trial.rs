//! What becomes of drivers that the owner of a computer installed.
//! rustc --edition 2021 --test tests/drivers/trial.rs -o /tmp/trial && /tmp/trial
extern crate alloc;
#[path = "../../drivers/module/trial.rs"]
mod trial;
use trial::*;

fn entry(name: &str, state: State) -> Entry {
    Entry { name: name.into(), sum: "a1".repeat(32), state, why: String::new() }
}

#[test]
fn survives_the_file() {
    let mut list = vec![entry("one", State::On), entry("two-2", State::Trial), entry("three", State::Blocked)];
    list[2].why = "init returned -5 there".into();
    assert_eq!(parse(&text(&list)), list);
    list[2].why = "two\nlines".into();
    assert_eq!(parse(&text(&list))[2].why, "two lines");
}

#[test]
fn damaged_files_load_nothing_wrong() {
    let whole = text(&[entry("one", State::On), entry("two", State::On)]);
    for end in 0..whole.len() {
        let list = parse(&whole[..end]);
        assert!(list.len() <= 1 && list.iter().all(|e| *e == entry("one", State::On)));
    }
    let sum = "a1".repeat(32);
    for bad in ["../x", "", "a b", "ä"] {
        assert!(parse(&format!("{bad} {sum} on \n")).is_empty());
    }
    assert!(parse(&format!("one {sum} maybe \n")).is_empty());
    assert!(parse("one 1234 on \n").is_empty());
    assert_eq!(parse(&format!("one {sum} blocked x\none {sum} on \n")).len(), 1);
}

#[test]
fn a_crash_blocks_everything_on_trial_for_good() {
    let mut list = vec![entry("a", State::Trial), entry("b", State::Trial), entry("c", State::On)];
    assert!(after_start(&mut list));
    assert_eq!(list.iter().map(|e| e.state).collect::<Vec<_>>(), [State::Blocked, State::Blocked, State::On]);
    assert!(!after_start(&mut list));
}

#[test]
fn the_end_of_a_trial() {
    let end = |outcome, leaving| {
        let mut entry = entry("a", State::Trial);
        finish(&mut entry, outcome, leaving);
        entry.state
    };
    for leaving in [false, true] {
        assert_eq!(end(Outcome::Running, leaving), State::On);
        assert_eq!(end(Outcome::Failed("x".into()), leaving), State::Blocked);
    }
    assert_eq!(end(Outcome::Starting, false), State::Blocked);
    assert_eq!(end(Outcome::Starting, true), State::On);
    let mut blocked = entry("a", State::Blocked);
    finish(&mut blocked, Outcome::Running, false);
    assert_eq!(blocked.state, State::Blocked);
}
