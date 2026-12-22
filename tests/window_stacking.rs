extern crate alloc;
#[path = "../system/compositor/compositor/src/desktop/stacking.rs"]
mod stacking;
use stacking::raise_order;

#[test]
fn a_window_without_dialogs_rises_alone() {
    assert_eq!(raise_order(&[(1, 0), (2, 0), (3, 2)], 1), [1]);
}

#[test]
fn a_dialog_brings_its_owner_along_but_no_other_program() {
    assert_eq!(raise_order(&[(1, 0), (2, 0), (3, 1)], 3), [1, 3]);
    assert_eq!(raise_order(&[(1, 0), (3, 1), (2, 0)], 1), [1, 3]);
}

#[test]
fn nested_dialogs_stay_above_their_owner() {
    assert_eq!(raise_order(&[(4, 3), (3, 1), (1, 0)], 1), [1, 3, 4]);
    assert_eq!(raise_order(&[(1, 0), (3, 1), (4, 1)], 3), [1, 4, 3]);
}

#[test]
fn unknown_owners_and_cycles_do_not_hang() {
    assert_eq!(raise_order(&[(2, 9)], 2), [2]);
    assert!(raise_order(&[(1, 2), (2, 1)], 1).contains(&1));
}
