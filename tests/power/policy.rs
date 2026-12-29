// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/power/policy.rs

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PowerProfile {
    PowerSaver,
    Balanced,
    Performance,
}

#[path = "../../kernel/src/arch/x86/power/policy.rs"]
mod policy;

use policy::{source, Level, Policy};
use PowerProfile::*;

fn samples(p: &mut Policy, count: usize, load: u32) {
    for _ in 0..count {
        p.update(Some(load), None);
    }
}

fn profiles(p: &Policy, mains: PowerProfile, battery: PowerProfile) {
    assert_eq!(p.effective(Balanced, 1), mains);
    assert_eq!(p.effective(Balanced, 2), battery);
    for on_battery in 0..=2 {
        assert_eq!(p.effective(PowerSaver, on_battery), PowerSaver);
        assert_eq!(p.effective(Performance, on_battery), Performance);
    }
}

#[test]
fn saving_on_battery_requires_ten_idle_samples_and_ends_immediately_at_25_percent() {
    let mut p = Policy::new();
    profiles(&p, Balanced, Balanced);
    samples(&mut p, 9, 0);
    samples(&mut p, 1, 11);
    samples(&mut p, 9, 10);
    profiles(&p, Balanced, Balanced);
    samples(&mut p, 1, 10);
    profiles(&p, Balanced, PowerSaver);
    samples(&mut p, 1, 24);
    profiles(&p, Balanced, PowerSaver);
    samples(&mut p, 1, 25);
    profiles(&p, Balanced, Balanced);
}

#[test]
fn sustained_load_boosts_only_on_mains_and_releases_after_five_low_samples() {
    let mut p = Policy::new();
    samples(&mut p, 2, 100);
    samples(&mut p, 1, 74);
    samples(&mut p, 2, 75);
    profiles(&p, Balanced, Balanced);
    samples(&mut p, 1, 75);
    profiles(&p, Performance, Balanced);
    samples(&mut p, 4, 50);
    samples(&mut p, 1, 51);
    samples(&mut p, 4, 50);
    profiles(&p, Performance, Balanced);
    samples(&mut p, 1, 50);
    profiles(&p, Balanced, Balanced);
}

#[test]
fn missing_load_breaks_streaks_but_preserves_the_current_state() {
    let mut p = Policy::new();
    samples(&mut p, 9, 10);
    p.update(None, None);
    samples(&mut p, 1, 10);
    profiles(&p, Balanced, Balanced);
    samples(&mut p, 9, 10);
    p.update(None, None);
    profiles(&p, Balanced, PowerSaver);
    samples(&mut p, 2, 75);
    p.update(None, None);
    samples(&mut p, 1, 75);
    profiles(&p, Balanced, Balanced);
    samples(&mut p, 2, 75);
    profiles(&p, Performance, Balanced);
    samples(&mut p, 4, 50);
    p.update(None, None);
    samples(&mut p, 1, 50);
    profiles(&p, Performance, Balanced);
    samples(&mut p, 4, 50);
    profiles(&p, Balanced, Balanced);
}

#[test]
fn heat_only_takes_back_the_extra_speed_until_a_confirmed_cool_sample() {
    let mut p = Policy::new();
    samples(&mut p, 3, 100);
    p.update(None, Some(899));
    profiles(&p, Performance, Balanced);
    for temp in [Some(900), None, Some(801)] {
        p.update(None, temp);
        profiles(&p, Balanced, Balanced);
    }
    p.update(None, Some(800));
    profiles(&p, Performance, Balanced);
}

#[test]
fn source_needs_confirmed_mains_or_a_valid_discharging_battery() {
    assert_eq!(source(2, None, false), 0);
    for state in 0..=7 {
        assert_eq!(source(0, Some([1, 1, 0, state, 0]), false), if state & 1 == 1 { 2 } else { 0 });
        assert_eq!(source(0, Some([1, 1, 1, state, 0]), false), 1);
        assert_eq!(source(0, Some([1, 1, u32::MAX, state, 0]), false), 0);
    }
    for invalid in [8, 9, u32::MAX] {
        assert_eq!(source(0, Some([1, 1, 0, invalid, 0]), false), 0);
        assert_eq!(source(0, Some([1, 1, 1, invalid, 0]), false), 1);
    }
}


#[test]
fn battery_operation_survives_missing_readings_only() {
    let missing = Some([1, u32::MAX, u32::MAX, u32::MAX, u32::MAX]);
    assert_eq!(source(2, missing, false), 2);
    assert_eq!(source(1, missing, false), 0);
    assert_eq!(source(0, missing, false), 0);
    // Charging without a reported adapter, and a confirmed adapter
    assert_eq!(source(2, Some([1, 1, 0, 2, 0]), false), 0);
    assert_eq!(source(2, Some([1, 1, 1, 0, 0]), false), 1);
}

#[test]
fn a_desktop_without_a_battery_runs_on_mains() {
    let unread = Some([1, u32::MAX, u32::MAX, u32::MAX, u32::MAX]);
    for slots in [0, 1] {
        let none = Some([slots, 0, u32::MAX, u32::MAX, u32::MAX]);
        assert_eq!(source(0, none, true), 1);
        assert_eq!(source(0, none, false), 0);
    }
    for desktop in [false, true] {
        assert_eq!(source(0, None, desktop), 0, "nothing read yet");
        // With a battery, only its readings count.
        assert_eq!(source(0, unread, desktop), 0);
        assert_eq!(source(2, unread, desktop), 2);
        assert_eq!(source(1, Some([1, 1, 0, 1, 90]), desktop), 2);
        assert_eq!(source(1, Some([1, 0, 0, u32::MAX, u32::MAX]), desktop), 0, "an adapter without power");
    }
    let kinds: Vec<u8> = (0..=u8::MAX).filter(|p| policy::desktop(*p)).collect();
    assert_eq!(kinds, [1, 3, 4, 5, 7]);
}

#[test]
fn a_fixed_clock_is_low_only_while_nothing_happens() {
    let mut p = Policy::new();
    let all = |p: &Policy| [PowerSaver, Balanced, Performance].map(|w| [0, 1, 2].map(|s| p.level(w, s)));
    use Level::*;
    assert_eq!(all(&p), [[Base; 3], [Top, Top, Base], [Top; 3]]);
    samples(&mut p, 10, 0);
    assert_eq!(all(&p), [[Low; 3], [Top, Top, Low], [Top; 3]]);
    samples(&mut p, 1, 25);
    assert_eq!(all(&p), [[Base; 3], [Top, Top, Base], [Top; 3]]);
    samples(&mut p, 3, 100);
    assert_eq!(all(&p), [[Base; 3], [Top; 3], [Top; 3]]);
    p.update(Some(100), Some(900));
    assert_eq!(all(&p), [[Base; 3], [Base; 3], [Top; 3]]);
}

#[test]
fn heat_is_reported_only_where_it_makes_a_difference() {
    let mut p = Policy::new();
    p.update(Some(100), Some(950));
    assert!(!p.limited(Balanced, 1, false));
    assert!(p.limited(Balanced, 1, true));
    assert!(!p.limited(Balanced, 2, true), "base clock anyway");
    samples(&mut p, 2, 100);
    assert!(p.limited(Balanced, 1, false) && p.limited(Balanced, 2, true));
    assert!(!p.limited(Balanced, 2, false));
    for profile in [PowerSaver, Performance] {
        assert!(!p.limited(profile, 1, false) && !p.limited(profile, 1, true));
    }
}

#[test]
fn unknown_supply_never_requests_a_boost() {
    let mut p = Policy::new();
    samples(&mut p, 3, 100);
    assert_eq!(p.effective(Balanced, 0), Balanced);
    assert_eq!(p.effective(Balanced, 1), Performance);
    assert_eq!(p.effective(Balanced, 2), Balanced);
    // At rest, only certain mains keep the full speed.
    samples(&mut p, 10, 5);
    assert_eq!([0, 1, 2].map(|source| p.effective(Balanced, source)), [PowerSaver, Balanced, PowerSaver]);
}

#[test]
fn choose_the_busiest_valid_cpu_across_wrap() {
    use policy::usage;
    let base = (u32::MAX - 49, u32::MAX - 19);
    assert_eq!(usage(base, (50, 5), 100), Some(75));
    assert_eq!(usage(base, base, 100), None);
    assert_eq!(usage((0, 0), (49, 0), 100), None);
    assert_eq!(usage((0, 0), (100, 101), 100), None);
    let mut load = None;
    for sample in [(100, 90), (100, 18), (0, 0), (100, 74)] {
        load = load.max(usage((0, 0), sample, 100));
    }
    assert_eq!(load, Some(82));
}
