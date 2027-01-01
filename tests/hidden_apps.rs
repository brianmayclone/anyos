// SPDX-License-Identifier: MIT
//! Which windows stay out of sight while a program is hidden
extern crate alloc;
#[path = "../system/compositor/compositor/src/desktop/hidden_apps.rs"]
mod hidden_apps;
use hidden_apps::HiddenApps;

#[test]
fn later_windows_stay_away_until_the_program_is_shown() {
    let mut apps = HiddenApps::default();
    apps.hide(7, vec![1]);
    assert!(apps.quiet(7) && !apps.quiet(8) && !apps.quiet(0));
    apps.add(7, 2);
    apps.add(7, 2);
    assert_eq!(apps.show(7), Some(vec![1, 2]));
    assert!(!apps.quiet(7) && apps.is_empty());
    assert_eq!(apps.show(7), None);
}

#[test]
fn a_program_without_a_window_can_be_hidden() {
    let mut apps = HiddenApps::default();
    apps.hide(7, vec![]);
    apps.add(7, 3);
    apps.add(8, 4);
    assert_eq!(apps.show(7), Some(vec![3]));
    assert_eq!(apps.show(8), None);
}

#[test]
fn its_symbol_answers_and_the_other_windows_still_come_back() {
    let mut apps = HiddenApps::default();
    apps.hide(7, vec![1]);
    apps.answer(7);
    assert!(!apps.quiet(7));
    apps.hide(7, vec![2]);
    assert!(apps.quiet(7));
    assert_eq!(apps.show(7), Some(vec![1, 2]));
}

#[test]
fn closing_the_last_window_preserves_hide_until_process_exit() {
    let mut apps = HiddenApps::default();
    apps.hide(7, vec![1]);
    apps.closed(7, 1);
    assert!(apps.quiet(7));
    apps.add(7, 2);
    apps.closed(8, 2);
    assert_eq!(apps.show(7), Some(vec![2]));
    assert!(!apps.quiet(7));
}

#[test]
fn restoring_the_desktop_clears_all_owners() {
    let mut apps = HiddenApps::default();
    apps.hide(7, vec![]);
    apps.hide(8, vec![1]);
    apps.answer(8);
    assert_eq!(apps.owners().collect::<Vec<_>>(), vec![7, 8]);
    apps.clear();
    assert!(apps.is_empty());
    assert_eq!(apps.show(8), None);
}
