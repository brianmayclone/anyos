//! The search in the bag, and names that run through their cell.
extern crate alloc;
#[path = "../../apps/forger/src/ui/seek.rs"]
mod seek;
use seek::{glide, Seek, Show, MOST};

const THINGS: [(&str, &str, bool); 5] = [
    ("Bretter", "Holzstamm ", true),
    ("Leiter", "Bretter ", false),
    ("Türe", "Bretter ", true),
    ("Eisenbahnschiene", "Eisen Bretter ", false),
    ("Eisen", "Eisenerz Kohle ", true),
];

fn list(s: &mut Seek) -> Vec<usize> {
    s.follow(1, THINGS.len(), 0, |i| (THINGS[i].0.into(), THINGS[i].1.into(), THINGS[i].2));
    s.shown().to_vec()
}

fn typed(text: &str, show: Show) -> Vec<usize> {
    let mut s = Seek::default();
    s.show = show;
    text.chars().for_each(|c| s.write(c));
    list(&mut s)
}

#[test]
fn names_come_before_what_a_thing_is_made_of() {
    assert_eq!(typed("", Show::All), [0, 1, 2, 3, 4]);
    assert_eq!(typed("BRETT", Show::All), [0, 1, 2, 3]);
    assert_eq!(typed("eisen", Show::All), [3, 4]);
    assert_eq!(typed("TÜR", Show::All), [2]);
    assert_eq!(typed("brett eisen", Show::All), [3]);
    assert!(typed("xyz", Show::All).is_empty());
}

#[test]
fn only_what_is_ready_or_only_the_rest() {
    assert_eq!(typed("", Show::Ready), [0, 2, 4]);
    assert_eq!(typed("", Show::Missing), [1, 3]);
    assert_eq!(typed("brett", Show::Ready), [0, 2]);
}

#[test]
fn the_list_stands_still_while_things_are_made() {
    let mut s = Seek::default();
    s.show = Show::Ready;
    assert_eq!(list(&mut s), [0, 2, 4]);
    let nothing = |i: usize| (THINGS[i].0.to_string(), String::new(), false);
    assert!(!s.follow(1, 5, 9, nothing));
    assert_eq!(s.shown(), [0, 2, 4]);
    // Another page is another list, and so is the bag when it is opened again.
    assert!(s.follow(2, 5, 9, nothing));
    assert!(s.shown().is_empty());
    s.write('x');
    s.shut();
    assert!(s.text.is_empty() && s.show == Show::Ready);
    assert_eq!(list(&mut s), [0, 2, 4]);
}

#[test]
fn the_search_has_an_end_and_takes_no_control_keys() {
    let mut s = Seek::default();
    s.write('\u{8}');
    assert!(s.text.is_empty());
    (0..100).for_each(|_| s.write('ü'));
    assert_eq!(s.text.len(), MOST);
}

#[test]
fn a_long_name_is_seen_from_begin_to_end() {
    assert_eq!((glide(0, 50), glide(1400, 50)), (0, 0));
    let way: Vec<i32> = (0..4600).map(|ms| glide(ms, 50)).collect();
    assert_eq!(way.iter().max(), Some(&50));
    assert!(way.windows(2).all(|w| (0..=1).contains(&(w[1] - w[0]))));
    assert_eq!(glide(77, 0), 0);
}
