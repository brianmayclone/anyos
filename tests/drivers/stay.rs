//! Which drivers of a visit load again after it.
//! rustc --edition 2021 --test tests/drivers/stay.rs -o /tmp/stay && /tmp/stay
extern crate alloc;
#[path = "../../drivers/module/stay.rs"]
mod stay;
#[path = "../../drivers/module/trial.rs"]
mod trial;
use stay::Kept;
use trial::{Entry, State, State::*};

fn kept(states: &[State]) -> Kept {
    let entry = |(i, &state): (usize, &State)| Entry { name: format!("d{i}"), sum: "a1".repeat(32), state, why: String::new() };
    Kept { list: states.iter().enumerate().map(entry).collect(), stops: 0 }
}
fn states(kept: &Kept) -> Vec<State> {
    kept.list.iter().map(|e| e.state).collect()
}
/// The next start, in which all that are on are tried and the computer stops.
fn stops(kept: &mut Kept) -> Vec<State> {
    kept.list.iter_mut().filter(|e| e.state == On).for_each(|e| e.state = Trial);
    *kept = Kept::parse(&kept.text());
    kept.after_start();
    states(kept)
}

#[test]
fn one_power_cut_blocks_nothing_and_the_third_stop_blocks_all() {
    let mut list = kept(&[On, On, On]);
    assert_eq!(stops(&mut list), [On, On, On]);
    assert_eq!(stops(&mut list), [On, On, Blocked]);
    assert_eq!(stops(&mut list), [Blocked, Blocked, Blocked]);
    assert!(list.list.iter().all(|e| !e.why.is_empty()));
    assert!(!list.after_start());
}

#[test]
fn a_single_driver_is_blocked_the_second_time() {
    let mut list = kept(&[On]);
    assert_eq!(stops(&mut list), [On]);
    assert_eq!(stops(&mut list), [Blocked]);
}

#[test]
fn a_start_that_proved_itself_forgives() {
    let mut list = kept(&[On]);
    stops(&mut list);
    list.stops = 0;
    assert_eq!(stops(&mut list), [On]);
}

#[test]
fn without_a_driver_on_trial_a_stop_counts_for_nothing() {
    let mut list = kept(&[On, Blocked, Offered]);
    assert!(!list.after_start());
    assert_eq!((states(&list), list.stops), (vec![On, Blocked, Offered], 0));
}

#[test]
fn nothing_stays_unless_the_person_agrees() {
    let mut list = kept(&[On, Offered]);
    list.decide(false, |_, _| true);
    assert_eq!(states(&list), [On]);
    let mut list = kept(&[On, Blocked, Offered]);
    list.decide(true, |old, new| old == "d1" && new == "d2");
    assert_eq!(states(&list), [On, On]);
    assert_eq!(list.list[1].name, "d2");
}

#[test]
fn damaged_files_load_nothing_wrong() {
    let mut whole = kept(&[On, Blocked]);
    whole.stops = 1;
    let text = whole.text();
    assert_eq!(Kept::parse(&text), whole);
    for end in 0..text.len() {
        let part = Kept::parse(&text[..end]);
        assert!(part.list.len() <= 1 && part.stops <= 1);
    }
}

#[test]
fn an_answer_counts_for_exactly_these_files() {
    let asked = kept(&[On, Offered, Offered]);
    let mut other = asked.clone();
    other.list[0].sum = "b2".repeat(32);
    assert_eq!(other.offered(), asked.offered());
    // The same names, but one file was exchanged after the question.
    other.list[2].sum = "b2".repeat(32);
    assert_ne!(other.offered(), asked.offered());
    let mut fewer = asked.clone();
    fewer.list.pop();
    assert_ne!(fewer.offered(), asked.offered());
    assert_eq!(kept(&[On]).offered(), "");
}
