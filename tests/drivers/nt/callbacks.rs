// SPDX-License-Identifier: MIT
//! Host tests of the callback objects for Windows drivers.
extern crate alloc;
#[path = "../../../drivers/nt/callbacks.rs"]
mod callbacks;
use callbacks::{Routine, Table};

const NAME: &str = "\\Callback\\Own";

/// What runs when the object is notified
fn called(t: &mut Table, owner: usize, object: u64) -> Vec<Routine> {
    let all = t.routines(owner, object);
    all.into_iter().filter_map(|id| t.begin(id, 1).inspect(|_| t.done(id, 1))).collect()
}

#[test]
fn a_name_is_made_only_on_wish() {
    let mut t = Table::new();
    assert_eq!(t.open(1, NAME, false, true), None);
    assert_eq!(t.open(1, "", true, true), None);
    let made = t.open(1, NAME, true, true).unwrap();
    assert_eq!(t.open(1, "\\callback\\OWN", false, false), Some(made));
    assert_ne!(t.open(1, "\\Callback\\Other", true, true), Some(made));
}
#[test]
fn routines_are_called_in_order_until_they_end() {
    let mut t = Table::new();
    let object = t.open(1, NAME, true, true).unwrap();
    let first = t.register(1, object, (10, 100)).unwrap();
    let second = t.register(1, object, (20, 200)).unwrap();
    assert_eq!(called(&mut t, 1, object), [(10, 100), (20, 200)]);
    t.end(1, first);
    t.end(1, first);
    assert_eq!(called(&mut t, 1, object), [(20, 200)]);
    t.end(1, second);
    assert!(t.routines(1, object).is_empty());
}
#[test]
fn an_object_for_one_routine_takes_one() {
    let mut t = Table::new();
    let object = t.open(1, NAME, true, false).unwrap();
    let only = t.register(1, object, (10, 0)).unwrap();
    assert_eq!(t.register(1, object, (20, 0)), None);
    t.end(1, only);
    assert!(t.register(1, object, (20, 0)).is_some());
    assert_eq!(t.register(1, object, (0, 0)), None);
}
#[test]
fn drivers_do_not_reach_each_other() {
    let mut t = Table::new();
    let object = t.open(1, NAME, true, true).unwrap();
    let id = t.register(1, object, (10, 0)).unwrap();
    let other = t.open(2, NAME, true, true).unwrap();
    assert_ne!(object, other);
    assert_eq!(t.register(2, object, (20, 0)), None);
    assert!(t.routines(2, object).is_empty());
    t.end(2, id);
    assert_eq!(called(&mut t, 1, object), [(10, 0)]);
}
#[test]
fn wrong_addresses_and_too_many_names_are_refused() {
    let mut t = Table::new();
    let object = t.open(1, NAME, true, true).unwrap();
    for wrong in [0, object + 1, object + 16, u64::MAX] {
        assert_eq!(t.register(1, wrong, (10, 0)), None);
        assert!(t.routines(1, wrong).is_empty());
    }
    assert_eq!((0..100).filter(|n| t.open(1, &format!("{n}"), true, true).is_some()).count(), 63);
    assert!(t.open(2, NAME, true, true).is_some());
}
#[test]
fn a_routine_that_runs_elsewhere_is_waited_for() {
    let mut t = Table::new();
    let object = t.open(1, NAME, true, true).unwrap();
    let first = t.register(1, object, (10, 0)).unwrap();
    let second = t.register(1, object, (20, 0)).unwrap();
    let all = t.routines(1, object);
    assert_eq!(t.begin(first, 7), Some((10, 0)));
    t.end(1, first);
    t.end(1, second);
    assert!(t.busy(first, 8), "another thread has to wait");
    assert!(!t.busy(first, 7), "a routine may end itself");
    assert!(!t.busy(second, 8));
    assert_eq!(t.begin(all[1], 7), None, "it ended before its turn came");
    t.done(first, 7);
    assert!(!t.busy(first, 8));
}
